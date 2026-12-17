//! `study-tts`, the authoring command line.
//!
//! `DELIVERY-PLAN.md` E1-S5 gives this binary two jobs: scaffold a lesson an
//! author can edit, and tell them whether the document they edited is one this
//! build will render. Every decision behind both lives in `study-tts-runtime`.
//! What is here is argument parsing and the rendering of a refusal — no
//! filesystem durability, no validation, and no second opinion about either.
//!
//! `docs/operations/AUTHORING.md` documents the loop these two commands open.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use study_tts_core::{
    ApprovalDisposition, CompileError, CompileRequest, DeliveryStyle, LessonDiagnostic,
    MAX_TAKES_JSON_BYTES, ManifestDigest, REQUIRED_PRODUCTION_GATES, ReleaseClaim, ReleaseError,
    SegmentRole, SpeakerDeclaration, UrlPolicy, ValidatedTakes, VoiceUse,
};
use study_tts_runtime::{
    ApprovalRequest, BuildError, BuildRequest, BuildResult, DurableStateError,
    FileSystemCachePublisher, FileSystemJobRepository, FileSystemPackageWriter,
    HardwareEnvironmentId, JobRepository, PreviewServiceBundle, PublicationError, ResumeRequest,
    WorkerConfiguration, WorkerTtsExecutor, accept_current_takes, approve_preview,
    build_preview_with_services, compile_source, current_run_report, diagnose, live_cache_keys,
    load_lesson, load_lexicon, prune_candidates, resume_preview_with_services,
    retained_lesson_path, scaffold_lesson,
};

mod exit;
mod output;
mod progress;
mod recovery;

use exit::ExitClass;
use output::CommandOutput;

/// The services a preview build runs against on this machine.
///
/// Statics rather than four locals per command: all three are unit structs with
/// no state to own, and the two build paths bound them identically — one
/// spelling of "the real filesystem" more than there should be. The reporting
/// decorator stays a local because it carries `quiet`, which is per-invocation.
static JOBS: FileSystemJobRepository = FileSystemJobRepository;
static CACHE: FileSystemCachePublisher = FileSystemCachePublisher;
static PACKAGES: FileSystemPackageWriter = FileSystemPackageWriter;

/// What this build spawns when nothing on the command line names a binary.
///
/// Resolved from `PATH` by `tools::inspect`, which records the binary that
/// answered rather than the name requested. Named here so a future `--ffmpeg`
/// or `--ffprobe` has one place to override instead of four.
const FFMPEG: &str = "ffmpeg";
const FFPROBE: &str = "ffprobe";

/// Turns reviewed technical lessons into study-guide audio.
#[derive(Debug, Parser)]
#[command(name = "study-tts", version, about, long_about = None)]
struct Cli {
    /// Emit one structured record instead of prose.
    ///
    /// Global rather than per-command: ADR-0001 §7.3 says "every command
    /// supports human-readable output and `--json`", and a flag declared once
    /// cannot be forgotten on the eleventh command.
    #[arg(long, global = true)]
    json: bool,

    /// The command to run.
    #[command(subcommand)]
    command: Command,
}

/// The command groups this build implements.
#[derive(Debug, Subcommand)]
enum Command {
    /// Author and check lesson documents.
    #[command(subcommand)]
    Lesson(LessonCommand),
    /// Publish a lesson for production. Always refused; see `DELIVERY-PLAN.md`
    /// §11.
    Publish {
        /// The lesson whose preview an operator wanted published.
        lesson_id: String,
    },
    /// Inspect and reclaim the synthesis cache.
    #[command(subcommand)]
    Cache(CacheCommand),
    /// Render a lesson into a private-preview package.
    ///
    /// `--retake` re-synthesizes named segments of *this* lesson at a chosen
    /// take, which is what `BuildRequest::retakes` takes. `retake` is the
    /// same operation addressed by job rather than by lesson path, rendering
    /// the copy that job retained; use whichever names what you have.
    Render {
        /// The lesson document to render.
        lesson: PathBuf,
        /// The governed workspace to build beneath.
        #[arg(long)]
        workspace: PathBuf,
        #[command(flatten)]
        roots: WorkerRoots,
        /// Re-synthesize one segment at a named take, repeatable as
        /// `<segment-id>=<take>`.
        #[arg(long = "retake", value_parser = parse_retake)]
        retakes: Vec<(String, u32)>,
    },
    /// Re-synthesize named segments of a job at a different take.
    ///
    /// ADR-0001 §7.3's command, with one departure: §7.3 spells
    /// `--segment seg-0042` and this takes `--segment seg-0042=<take>`. A
    /// take is a synthesis-key input, so "the next one" would have to be
    /// discovered from the job's plan, and a retake that chose its own number
    /// could not be repeated by spelling it. The lesson comes from the job's
    /// own retained copy — the bytes the build validated and kept — so an
    /// operator names a job rather than re-finding the document they rendered
    /// from.
    ///
    /// Not `resume`. `pipeline.rs`'s invariant A-1 makes resume replay the
    /// retained plan and discover no takes, because "a rediscovering resume
    /// would degrade a retake to take zero with nothing reporting it". A
    /// retake needs a new plan, which is what a build produces.
    Retake {
        /// The job whose retained lesson to re-render.
        job_id: String,
        /// The governed workspace holding `jobs/`.
        #[arg(long)]
        workspace: PathBuf,
        #[command(flatten)]
        roots: WorkerRoots,
        /// `<segment-id>=<take>`, repeatable.
        #[arg(long = "segment", value_parser = parse_retake, required = true)]
        segments: Vec<(String, u32)>,
    },
    /// Resume a job that was interrupted.
    Resume {
        /// The job to resume.
        job_id: String,
        /// The governed workspace the job lives beneath.
        #[arg(long)]
        workspace: PathBuf,
        #[command(flatten)]
        roots: WorkerRoots,
    },
    /// Report what this machine can and cannot do.
    Doctor {
        /// The governed workspace durable state would live beneath.
        #[arg(long)]
        workspace: PathBuf,
        /// Governed model root, to verify its declared artifacts.
        ///
        /// Optional, and its absence is reported rather than skipped: a check
        /// that said nothing would read like one that passed.
        #[arg(long)]
        model_root: Option<PathBuf>,
        /// Root holding `worker/`, to verify the bundle and read the launcher.
        #[arg(long)]
        bundle_root: Option<PathBuf>,
        /// Governed voice-profile root, to verify every profile's records.
        #[arg(long)]
        voice_root: Option<PathBuf>,
    },
    /// Accept the current package's takes as an explicit selection.
    #[command(subcommand)]
    Takes(TakesCommand),
    /// Record a listening decision about a published package.
    ///
    /// This records a judgment already made against
    /// `docs/operations/PREVIEW-REVIEW-CHECKLIST.md`. ADR-0001 §17.5 makes the
    /// listening itself a human act, and no command can stand in for it.
    Review {
        /// The governed workspace holding `previews/`.
        #[arg(long)]
        workspace: PathBuf,
        /// The lesson whose package was reviewed.
        #[arg(long)]
        lesson_id: String,
        /// BLAKE3 of the reviewed `manifest.json`, which names its directory.
        #[arg(long, value_parser = parse_manifest_digest)]
        manifest: ManifestDigest,
        /// Who listened.
        #[arg(long)]
        reviewer: String,
        /// The role they signed in.
        #[arg(long)]
        reviewer_role: String,
        /// Hardware and room they listened on.
        #[arg(long)]
        playback_environment: String,
        /// What the reviewer decided. No default: a decision is durable, and a
        /// mistyped one must stop rather than record the opposite of what a
        /// reviewer meant.
        #[arg(long, value_enum)]
        disposition: Disposition,
    },
    /// Report the measurements the current package sealed.
    Report {
        /// The governed workspace holding `previews/`.
        #[arg(long)]
        workspace: PathBuf,
        /// The lesson whose current package to read.
        lesson_id: String,
    },
    /// Report what a job's durable record says about it.
    Inspect {
        /// The governed workspace holding `jobs/`.
        #[arg(long)]
        workspace: PathBuf,
        /// The job to read.
        job_id: String,
    },
}

/// What can be done to a take selection.
#[derive(Debug, Subcommand)]
enum TakesCommand {
    /// Write the current package's selections where a later build will read
    /// them.
    ///
    /// ADR-0001 §7.3 spells a segment-scoped `takes accept <job-id> --segment
    /// seg-0042`. That narrowing is **not provided**: a takes document carries
    /// one selection per segment and `ValidatedTakes` refuses a partial one,
    /// so accepting a single segment could only produce a document this build
    /// would reject. Narrowing needs the other selections to come from
    /// somewhere, which is a decision this story does not make.
    Accept {
        /// The governed workspace holding `previews/`.
        #[arg(long)]
        workspace: PathBuf,
        /// The lesson whose current package to accept.
        #[arg(long)]
        lesson_id: String,
        /// Where to write the document. A later build reads
        /// `<lesson-stem>.takes.json` beside the lesson.
        #[arg(long)]
        out: PathBuf,
    },
}

/// What can be done to the cache.
#[derive(Debug, Subcommand)]
enum CacheCommand {
    /// Report how many cache entries a retention root keeps alive.
    Verify {
        /// The governed workspace holding `cache/` and `previews/`.
        #[arg(long)]
        workspace: PathBuf,

        /// Accepted takes documents whose selected artifacts are retention
        /// roots, per ADR-0001 §12.2.
        #[arg(long = "takes")]
        takes: Vec<PathBuf>,
    },
    /// Report the cache entries no retention root refers to.
    ///
    /// Reports only. `AGENTS.md` §Ask first puts deleting a cache entry behind
    /// the operator, and E2-S5 task 6 makes that the default rather than an
    /// option: a command that deleted unless told otherwise would put an
    /// irreversible act behind a forgotten flag.
    Prune {
        /// The governed workspace holding `cache/` and `previews/`.
        #[arg(long)]
        workspace: PathBuf,

        /// Accepted takes documents whose selected artifacts must be kept.
        ///
        /// ADR-0001 §12.2 makes an accepted takes selection a retention root.
        /// Without one, every entry it alone keeps alive is reported as a
        /// candidate, which is safe to read and would not be safe to delete.
        #[arg(long = "takes")]
        takes: Vec<PathBuf>,

        /// Report what would be deleted and delete nothing. The default, and
        /// accepted explicitly because ADR-0001 §7.3 spells the command that
        /// way.
        #[arg(long)]
        dry_run: bool,
    },
}

impl Command {
    /// How the operator spelled this command, for the record it produces.
    ///
    /// A `match` rather than a derive: the envelope's `command` field is read
    /// by whoever parses `--json`, so the spelling is part of what this
    /// binary promises and should change only deliberately.
    const fn name(&self) -> &'static str {
        match self {
            Self::Lesson(LessonCommand::New { .. }) => "lesson new",
            Self::Lesson(LessonCommand::Validate { .. }) => "lesson validate",
            Self::Lesson(LessonCommand::Compile { .. }) => "lesson compile",
            Self::Publish { .. } => "publish",
            Self::Cache(CacheCommand::Prune { .. }) => "cache prune",
            Self::Cache(CacheCommand::Verify { .. }) => "cache verify",
            Self::Takes(TakesCommand::Accept { .. }) => "takes accept",
            Self::Doctor { .. } => "doctor",
            Self::Inspect { .. } => "inspect",
            Self::Report { .. } => "report",
            Self::Review { .. } => "review",
            Self::Render { .. } => "render",
            Self::Resume { .. } => "resume",
            Self::Retake { .. } => "retake",
        }
    }
}

/// Where the governed worker, model, and voice roots live.
///
/// Flattened into each command that synthesises rather than declared globally:
/// `report`, `inspect`, and `review` never launch a worker, and an argument
/// they would refuse to use should not appear in their help.
#[derive(Debug, clap::Args)]
struct WorkerRoots {
    /// Root holding `worker/`, whose bundle identity feeds every synthesis key.
    #[arg(long)]
    bundle_root: PathBuf,
    /// Governed model root, checked against its acquisition record.
    #[arg(long)]
    model_root: PathBuf,
    /// Governed voice-profile root.
    #[arg(long)]
    voice_root: PathBuf,
    /// The qualified machine this render runs on, recorded in the run report.
    ///
    /// `docs/operations/REFERENCE-ENVIRONMENT.md` records the value for the
    /// reference machine. Accepted ADR-0002's waiver retains it, and
    /// `HardwareEnvironmentId` refuses anything path-shaped, so a directory
    /// name cannot become provenance.
    #[arg(long, value_parser = parse_hardware_environment)]
    hardware_environment: HardwareEnvironmentId,
}

/// What can be done to a lesson document.
#[derive(Debug, Subcommand)]
enum LessonCommand {
    /// Write a new lesson scaffold that already validates.
    New {
        /// The stable lesson identity stored in the lesson document.
        lesson_id: String,
        /// Where to write the scaffold; an existing file is never replaced.
        #[arg(long)]
        out: PathBuf,
    },
    /// Check a lesson document the way the build that renders it will.
    Validate {
        /// The lesson document to check.
        path: PathBuf,
    },
    /// Compile a Markdown source document into a draft lesson.
    ///
    /// ADR-0001 §7.3's `lesson compile`. Every segment it writes is
    /// `review_status: draft`, because a compiler has performed no review and
    /// §8.2 keeps unreviewed material out of a production build — an author
    /// reads the result, assigns real roles, and approves what they have read.
    ///
    /// The options below are ADR-0001 §7.4 precedence level 1. Levels 2
    /// through 4 — lesson profile, project configuration, user configuration —
    /// are implemented nowhere in this build, so what Markdown cannot carry is
    /// named here or takes a documented default.
    Compile {
        /// The Markdown document to compile.
        source: PathBuf,
        /// Where to write the lesson; an existing file is never replaced.
        #[arg(long)]
        out: PathBuf,
        /// The stable lesson identity, which also names its output directory.
        #[arg(long)]
        lesson_id: String,
        /// BCP 47 language tag for the compiled lesson.
        #[arg(long, default_value = "en")]
        language: String,
        /// A speaker and the voice profile it binds, as `<name>=<profile>`.
        ///
        /// Repeatable, in the shape `--retake <segment-id>=<take>` already
        /// takes. No default: a voice profile reaches every synthesis key
        /// under ADR-0001 §12.5, so a compiler that chose one would be
        /// choosing a voice.
        #[arg(long = "speaker", value_parser = parse_speaker, required = true)]
        speakers: Vec<(String, String)>,
        /// Which declared speaker compiled segments are assigned to.
        ///
        /// Defaults to the only one when exactly one is declared, because
        /// naming it twice is noise.
        #[arg(long)]
        voice: Option<String>,
        /// Project lexicon giving exact tokens their spoken forms.
        ///
        /// Without one, only the generic speech rules apply.
        #[arg(long)]
        lexicon: Option<PathBuf>,
        /// What is said for a URL in an English lesson.
        ///
        /// Other languages read URLs as written, because every generic speech
        /// rule produces English words.
        #[arg(long, value_enum, default_value = "domain")]
        urls: Urls,
    },
}

/// Parses one `--speaker <name>=<voice-profile>` pair at argument time.
fn parse_speaker(value: &str) -> Result<(String, String), String> {
    let (name, profile) = value
        .split_once('=')
        .ok_or_else(|| format!("`--speaker` takes `<name>=<voice-profile>`, got `{value}`"))?;
    if name.is_empty() || profile.is_empty() {
        return Err(format!(
            "`--speaker` needs a name and a voice profile, got `{value}`"
        ));
    }
    Ok((name.to_owned(), profile.to_owned()))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let name = cli.command.name();
    match run(cli.command, cli.json) {
        Ok(report) => {
            if cli.json {
                println!("{}", CommandOutput::succeeded(name, report).to_json());
            } else {
                println!("{report}");
            }
            ExitCode::SUCCESS
        }
        // The exit code names what kind of failure this was, so a caller can
        // tell a lesson it should fix from a tool it should install.
        // [`ExitClass::of`] is the mapping and ADR-0001 §7.3 is its vocabulary.
        Err(refusal) => {
            if cli.json {
                // The refusal alone. A structured reader gets the command from
                // `recovery_command`, and repeating it inside `message` would
                // give two places for one answer to drift.
                let record = CommandOutput::refused(name, &refusal, describe_refusal(&refusal));
                println!("{}", record.to_json());
            } else {
                eprintln!("{}", describe(&refusal));
            }
            ExitClass::of(&refusal).code()
        }
    }
}

/// Runs one command, returning what to tell the author on success.
fn run(command: Command, quiet: bool) -> Result<String, BuildError> {
    match command {
        Command::Lesson(lesson) => run_lesson(lesson),
        Command::Publish { .. } => Err(refuse_publication()),
        Command::Cache(cache) => run_cache(cache),
        Command::Doctor {
            workspace,
            model_root,
            bundle_root,
            voice_root,
        } => {
            let model = model_root.map(|root| workspace_root(&root)).transpose()?;
            let bundle = bundle_root.map(|root| workspace_root(&root)).transpose()?;
            let voice = voice_root.map(|root| workspace_root(&root)).transpose()?;
            run_doctor(
                &workspace_root(&workspace)?,
                model.as_deref(),
                bundle.as_deref(),
                voice.as_deref(),
            )
        }
        Command::Takes(TakesCommand::Accept {
            workspace,
            lesson_id,
            out,
        }) => accept_takes(&workspace_root(&workspace)?, &lesson_id, &out),
        Command::Inspect { workspace, job_id } => {
            inspect_job(&workspace_root(&workspace)?, &job_id)
        }
        Command::Report {
            workspace,
            lesson_id,
        } => report_run(&workspace_root(&workspace)?, &lesson_id),
        Command::Review {
            workspace,
            lesson_id,
            manifest,
            reviewer,
            reviewer_role,
            playback_environment,
            disposition,
        } => record_review(
            &workspace_root(&workspace)?,
            &lesson_id,
            &manifest,
            &reviewer,
            &reviewer_role,
            &playback_environment,
            disposition.into(),
        ),
        Command::Render {
            lesson,
            workspace,
            roots,
            retakes,
        } => render_lesson(
            &lesson,
            &workspace_root(&workspace)?,
            &roots,
            retakes,
            quiet,
        ),
        Command::Resume {
            job_id,
            workspace,
            roots,
        } => resume_job(&job_id, &workspace_root(&workspace)?, &roots, quiet),
        Command::Retake {
            job_id,
            workspace,
            roots,
            segments,
        } => {
            let workspace = workspace_root(&workspace)?;
            // The retained lesson, not a path the operator re-supplies: the
            // bytes the build validated are the ones a retake must re-render,
            // and `resume` verifies that copy's digest for the same reason.
            // Located by the repository that wrote it, so the layout and the
            // containment of `jobs/` stay in one place.
            let lesson = retained_lesson_path(&workspace, &job_id)?.ok_or_else(|| {
                BuildError::from(DurableStateError::NoJobToRetake {
                    job_id: job_id.clone(),
                })
            })?;
            render_lesson(&lesson, &workspace, &roots, segments, quiet)
        }
    }
}

/// Parses one `--retake <segment-id>=<take>` pair at argument time.
fn parse_retake(value: &str) -> Result<(String, u32), String> {
    let (segment_id, take) = value
        .split_once('=')
        .ok_or_else(|| format!("`--retake` takes `<segment-id>=<take>`, got `{value}`"))?;
    let take = take
        .parse()
        .map_err(|_| format!("`{take}` is not a take number"))?;
    Ok((segment_id.to_owned(), take))
}

/// Parses the qualified-machine label at argument time.
fn parse_hardware_environment(value: &str) -> Result<HardwareEnvironmentId, String> {
    HardwareEnvironmentId::parse(value).map_err(|error| error.to_string())
}

/// Starts the worker every synthesising command needs.
///
/// Every gate a build passes runs here rather than at the call site: the bundle
/// is identified, the model's bytes are verified, and the voice is resolved at
/// [`VoiceUse::PrivateSynthesis`] — a preview renders a lesson, not a voice
/// qualification. `WorkerConfiguration::for_bundle` owns all three, which is
/// why this function is four lines and not forty.
fn start_worker(
    workspace: &Path,
    roots: &WorkerRoots,
    quiet: bool,
) -> Result<WorkerTtsExecutor, BuildError> {
    // Model loading is the longest silence a build has, and it happens here
    // rather than in the pipeline — `WorkerTtsExecutor::start` spans the spawn
    // and the `initialize` exchange that loads the model, so the stage port
    // never sees it.
    if !quiet {
        eprintln!("  loading the model");
    }
    let configuration = WorkerConfiguration::for_bundle(
        &workspace_root(&roots.bundle_root)?,
        &workspace_root(&roots.model_root)?,
        &workspace_root(&roots.voice_root)?,
        workspace,
        VoiceUse::PrivateSynthesis,
        roots.hardware_environment.clone(),
    )?;
    WorkerTtsExecutor::start(&configuration)
}

/// Renders one lesson into a package.
fn render_lesson(
    lesson: &Path,
    workspace: &Path,
    roots: &WorkerRoots,
    retakes: Vec<(String, u32)>,
    quiet: bool,
) -> Result<String, BuildError> {
    let executor = start_worker(workspace, roots, quiet)?;
    let reporting = progress::ReportingJobs::new(&JOBS, quiet);
    let result = build_preview_with_services(
        BuildRequest {
            lesson_path: lesson.to_path_buf(),
            workspace: workspace.to_path_buf(),
            ffmpeg_executable: PathBuf::from(FFMPEG),
            ffprobe_executable: PathBuf::from(FFPROBE),
            voice_profile_root: workspace_root(&roots.voice_root)?,
            retakes: retakes.into_iter().collect(),
        },
        PreviewServiceBundle {
            executor: &executor,
            cache: &CACHE,
            packages: &PACKAGES,
            jobs: &reporting,
        },
    )?;
    Ok(describe_package(&result))
}

/// Resumes an interrupted job.
fn resume_job(
    job_id: &str,
    workspace: &Path,
    roots: &WorkerRoots,
    quiet: bool,
) -> Result<String, BuildError> {
    let executor = start_worker(workspace, roots, quiet)?;
    let reporting = progress::ReportingJobs::new(&JOBS, quiet);
    let result = resume_preview_with_services(
        ResumeRequest {
            job_id: job_id.to_owned(),
            workspace: workspace.to_path_buf(),
            ffmpeg_executable: PathBuf::from(FFMPEG),
            ffprobe_executable: PathBuf::from(FFPROBE),
            voice_profile_root: workspace_root(&roots.voice_root)?,
        },
        PreviewServiceBundle {
            executor: &executor,
            cache: &CACHE,
            packages: &PACKAGES,
            jobs: &reporting,
        },
    )?;
    Ok(describe_package(&result))
}

/// Names what a build published, and where.
///
/// The package directory is named by its own manifest digest, so naming the
/// directory names the identity — there is nothing to print twice.
fn describe_package(result: &BuildResult) -> String {
    [
        format!("package: {}", result.package_dir.display()),
        format!("  master: {}", result.master_wav.display()),
        format!("  manifest: {}", result.manifest.display()),
    ]
    .join("\n")
}

/// Records a listening decision beside the package it judges.
///
/// Both the decision and the digest are already validated: `clap` refuses an
/// unknown disposition and a malformed digest before this runs, which is the
/// earliest authoritative boundary for an argument and keeps a wrong value
/// from reaching the governed root at all.
fn record_review(
    workspace: &Path,
    lesson_id: &str,
    digest: &ManifestDigest,
    reviewer: &str,
    reviewer_role: &str,
    playback_environment: &str,
    decision: ApprovalDisposition,
) -> Result<String, BuildError> {
    let record = approve_preview(
        workspace,
        &ApprovalRequest {
            lesson_id,
            manifest_blake3: digest,
            reviewer,
            reviewer_role,
            playback_environment,
            disposition: decision,
        },
    )?;
    Ok(format!(
        "recorded {:?} for `{}` package {}",
        record.disposition,
        record.lesson_id,
        record.manifest_blake3.as_str()
    ))
}

/// Reports what the current package's sealed run report measured.
///
/// The six measures accepted ADR-0002 retains while its waiver stands, plus
/// the completion state. Not every field the report holds: ADR-0001 §14 says
/// "human terminal output remains concise", and the document itself is beside
/// the package for a reader who wants all of it.
fn report_run(workspace: &Path, lesson_id: &str) -> Result<String, BuildError> {
    let Some(report) = current_run_report(workspace, lesson_id)? else {
        return Ok(format!("no current package for `{lesson_id}`"));
    };
    Ok([
        format!("lesson: {}", report.lesson_id),
        format!("  job: {}", report.job_id),
        format!("  completion: {:?}", report.completion),
        format!("  wall: {} us", report.wall_micros),
        format!("  worker bundle: {}", report.worker_bundle_hash.as_str()),
        format!("  hardware: {}", report.hardware_environment_id.as_str()),
        format!("  segments: {}", report.segments.len()),
    ]
    .join("\n"))
}

/// What is said for a URL, as an operator spells it on the command line.
///
/// A CLI-local mirror of [`UrlPolicy`], for the reason [`Disposition`] gives.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
enum Urls {
    /// The host alone: "example dot com".
    Domain,
    /// The host, introduced: "a link to example dot com".
    Describe,
    /// Nothing; refused when a block holds only URLs.
    Omit,
}

impl From<Urls> for UrlPolicy {
    fn from(urls: Urls) -> Self {
        match urls {
            Urls::Domain => Self::Domain,
            Urls::Describe => Self::Describe,
            Urls::Omit => Self::Omit,
        }
    }
}

/// What a reviewer decided, as an operator spells it on the command line.
///
/// A CLI-local mirror of [`ApprovalDisposition`] rather than a `ValueEnum`
/// derived on the core type: argument vocabulary is this crate's concern, and
/// deriving it there would put a `clap` dependency in the crate that owns
/// durable domain decisions. [`From`] is the one place the two spellings meet,
/// and it is exhaustive, so a third disposition cannot be silently untypeable.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
enum Disposition {
    /// The reviewer accepted this package.
    Accepted,
    /// The reviewer rejected it.
    Rejected,
}

impl From<Disposition> for ApprovalDisposition {
    fn from(disposition: Disposition) -> Self {
        match disposition {
            Disposition::Accepted => Self::Accepted,
            Disposition::Rejected => Self::Rejected,
        }
    }
}

/// Parses a manifest digest at argument time.
///
/// `clap` renders the message, so a mistyped package is refused before the
/// command runs rather than from inside the governed root — validation at the
/// earliest authoritative boundary, which is what `crates/AGENTS.md` asks for.
fn parse_manifest_digest(value: &str) -> Result<ManifestDigest, String> {
    ManifestDigest::try_from(value.to_owned())
        .map_err(|error| format!("not a manifest digest: {error}"))
}

/// Resolves a workspace an operator typed into one the runtime can contain.
///
/// `managed::` measures containment against the root it is given, so a relative
/// root makes every path beneath it look like an escape. `package-render`
/// absolutizes for the same reason, one layer up, and the operator gets to keep
/// typing `--workspace .`.
///
/// # Errors
///
/// [`study_tts_runtime::IoError::FileSystem`] when the current directory
/// cannot be read, which is the only way `absolute` fails for a path this has
/// already accepted as an argument.
fn workspace_root(workspace: &Path) -> Result<PathBuf, BuildError> {
    std::path::absolute(workspace).map_err(|source| {
        study_tts_runtime::IoError::FileSystem {
            path: workspace.to_path_buf(),
            source,
        }
        .into()
    })
}

/// Reports what this machine can do, and what could not be checked.
///
/// Every finding is printed, including the blocked ones. A report that listed
/// only what it could check would let a reader mistake an unrun check for a
/// passing one, which is what ADR-0001 §14's enumeration exists to prevent.
///
/// A refused check is reported, not raised: `doctor` exists to describe a bad
/// environment rather than to fail in one, and an operator running it has
/// already been refused by something else.
fn run_doctor(
    workspace: &Path,
    model_root: Option<&Path>,
    bundle_root: Option<&Path>,
    voice_root: Option<&Path>,
) -> Result<String, BuildError> {
    let findings = diagnose(workspace, model_root, bundle_root, voice_root)?;
    let refused = findings
        .iter()
        .filter(|finding| matches!(finding.verdict, study_tts_runtime::Verdict::Refused(_)))
        .count();

    let mut lines = vec![format!("environment for `{}`:", workspace.display())];
    lines.extend(findings.iter().map(ToString::to_string));
    lines.push(match refused {
        0 => "nothing refused; blocked checks are named above".to_owned(),
        1 => "1 check refused".to_owned(),
        many => format!("{many} checks refused"),
    });
    Ok(lines.join("\n"))
}

/// Accepts the current package's takes, making the selection explicit.
///
/// The first operation in this project that can produce an explicit take
/// selection. Every package built so far records `take_selection_source`
/// `implicit`, which both M2 evidence records name as what keeps a production
/// claim unavailable.
fn accept_takes(workspace: &Path, lesson_id: &str, out: &Path) -> Result<String, BuildError> {
    let destination = workspace_root(out)?;
    match accept_current_takes(workspace, lesson_id, &destination)? {
        Some(document) => Ok(format!(
            "accepted {} selection{} for `{lesson_id}`: {}",
            document.selections.len(),
            if document.selections.len() == 1 {
                ""
            } else {
                "s"
            },
            destination.display()
        )),
        None => Ok(format!("no current package for `{lesson_id}` to accept")),
    }
}

/// Reports what a job's durable record says, and nothing it does not hold.
///
/// A read, not a claim: `JobRepository::load` returns `None` for a job this
/// workspace never owned, and saying so is the honest answer rather than an
/// empty record that reads like a job with nothing in it.
fn inspect_job(workspace: &Path, job_id: &str) -> Result<String, BuildError> {
    let Some(document) = FileSystemJobRepository.load(workspace, job_id)? else {
        return Ok(format!("no job `{job_id}` in this workspace"));
    };
    Ok([
        format!("job: {}", document.job_id),
        format!("  state: {:?}", document.state),
        format!(
            "  last successful state: {:?}",
            document.last_successful_state
        ),
        format!("  build attempt: {}", document.build_attempt),
        format!("  plan hash: {}", document.plan_hash.as_str()),
    ]
    .join("\n"))
}

/// Runs one cache command.
fn run_cache(command: CacheCommand) -> Result<String, BuildError> {
    match command {
        CacheCommand::Verify { workspace, takes } => {
            let accepted = load_accepted_takes(&takes)?;
            let live = live_cache_keys(&workspace_root(&workspace)?, &accepted)?;
            Ok(format!(
                "{} cache {} referenced by a retention root",
                live.len(),
                if live.len() == 1 {
                    "entry is"
                } else {
                    "entries are"
                }
            ))
        }
        CacheCommand::Prune {
            workspace,
            takes,
            dry_run: _,
        } => {
            // `dry_run` is read and discarded: this command has one behavior
            // and the flag exists so ADR-0001 §7.3's spelling is accepted
            // rather than refused. The destructive mode is issue #94's, by
            // project-owner decision recorded in `DELIVERY-PLAN.md` §E2-S5.
            let accepted = load_accepted_takes(&takes)?;
            let candidates = prune_candidates(&workspace_root(&workspace)?, &accepted)?;
            if candidates.is_empty() {
                return Ok("no cache entry is unreferenced".to_owned());
            }
            let mut lines = vec![format!(
                "{} cache {} unreferenced; nothing was deleted:",
                candidates.len(),
                if candidates.len() == 1 {
                    "entry is"
                } else {
                    "entries are"
                }
            )];
            lines.extend(
                candidates
                    .iter()
                    .map(|candidate| format!("  - {}", candidate.cache_key.as_str())),
            );
            Ok(lines.join("\n"))
        }
    }
}

/// Refuses publication, and says what production would have required.
///
/// `DELIVERY-PLAN.md` §11 settles that `publish` writes nothing in version 1.0
/// and that the refusal is the whole of its behavior. The refusal itself is
/// the runtime's — [`ReleaseClaim::validate_as_production`] returns
/// `PrivateProfileCannotClaimProduction` for anything that is not already a
/// production release, and it stays correct once the gates exist, because a
/// preview is not the artifact that earned them.
///
/// The gate list is added by [`describe`] rather than here, so that every
/// refusal this binary reports is printed in exactly one place.
fn refuse_publication() -> BuildError {
    BuildError::from(
        ReleaseClaim::private_preview()
            .validate_as_production()
            .expect_err("a private preview is never a production release"),
    )
}

/// Runs one lesson command, returning what to tell the author on success.
fn run_lesson(lesson: LessonCommand) -> Result<String, BuildError> {
    match lesson {
        LessonCommand::New { lesson_id, out } => {
            scaffold_lesson(&lesson_id, &out)?;
            Ok(format!("created lesson scaffold: {}", out.display()))
        }
        LessonCommand::Validate { path } => {
            load_lesson(&path)?;
            Ok(format!("valid lesson: {}", path.display()))
        }
        LessonCommand::Compile {
            source,
            out,
            lesson_id,
            language,
            speakers,
            voice,
            lexicon,
            urls,
        } => {
            let (speakers, speaker) = resolve_speakers(&speakers, voice)?;
            let lexicon = lexicon
                .as_deref()
                .map(load_lexicon)
                .transpose()?
                .unwrap_or_default();
            compile_source(
                &source,
                &out,
                CompileRequest {
                    lesson_id,
                    language,
                    speakers,
                    speaker,
                    // ADR-0001 §7.4 level 5, "compiled safe default", and
                    // uniform on purpose: no Markdown structure implies a role,
                    // so a per-block guess would invent review metadata.
                    role: SegmentRole::Explanation,
                    style: DeliveryStyle::CalmExplanatory,
                    pause_after_ms: COMPILED_PAUSE_AFTER_MS,
                    lexicon,
                    urls: urls.into(),
                },
            )?;
            Ok(format!("compiled draft lesson: {}", out.display()))
        }
    }
}

/// Silence written after each compiled segment, ADR-0001 §7.4 level 5.
///
/// The value the committed lesson fixtures use, so compiled material pauses
/// the way reviewed material does. An author overrides it per segment by
/// editing the draft.
const COMPILED_PAUSE_AFTER_MS: u32 = 75;

/// Resolves the declared speakers and the one compiled segments use.
fn resolve_speakers(
    speakers: &[(String, String)],
    voice: Option<String>,
) -> Result<(BTreeMap<String, SpeakerDeclaration>, String), BuildError> {
    // Inserted one at a time rather than collected: a `BTreeMap` built from an
    // iterator keeps the last binding for a repeated key, and `study-tts-core`
    // refuses exactly that in a lesson document: `DuplicateSpeaker` says a
    // repeated declaration "lets the voice this speaker is rendered with
    // depend on which binding a parser keeps rather than on which one a
    // reviewer approved". Collecting here would reintroduce it one layer
    // above the document, where no document exists yet to be refused.
    let mut declared: BTreeMap<String, SpeakerDeclaration> = BTreeMap::new();
    for (name, profile) in speakers {
        let binding = SpeakerDeclaration {
            voice_profile: profile.clone(),
        };
        if declared.insert(name.clone(), binding).is_some() {
            return Err(BuildError::Compile(Box::new(
                CompileError::SpeakerDeclaredTwice {
                    speaker: name.clone(),
                },
            )));
        }
    }

    let speaker = match voice {
        Some(named) => named,
        None if declared.len() == 1 => declared
            .keys()
            .next()
            .expect("a map of length one has a key")
            .clone(),
        // Named rather than borrowed from `IoError`: nothing failed to read,
        // and reporting an argument problem as one told the operator their
        // document was unreadable when it was not.
        None => {
            return Err(BuildError::Compile(Box::new(
                CompileError::SpeakerNotChosen {
                    count: declared.len(),
                },
            )));
        }
    };

    Ok((declared, speaker))
}

/// Reads every accepted takes document a prune must treat as a retention root.
///
/// Bounded before the parse, in the discipline `rust-production` states and
/// `pipeline.rs` already applies to the same document: a file read into memory
/// to discover it was too large has already cost what the ceiling exists to
/// refuse.
fn load_accepted_takes(paths: &[PathBuf]) -> Result<Vec<ValidatedTakes>, BuildError> {
    paths
        .iter()
        .map(|path| {
            let bytes = std::fs::read(path).map_err(|source| {
                BuildError::from(study_tts_runtime::IoError::ReadFile {
                    path: path.clone(),
                    source,
                })
            })?;
            if bytes.len() > MAX_TAKES_JSON_BYTES {
                return Err(BuildError::Takes(Box::new(
                    study_tts_core::TakesError::TakesJsonTooLarge {
                        max_bytes: MAX_TAKES_JSON_BYTES,
                    },
                )));
            }
            ValidatedTakes::from_json(&bytes).map_err(|error| BuildError::Takes(Box::new(error)))
        })
        .collect()
}

/// Renders one refusal for the person who has to act on it.
///
/// Only a lesson refusal is reshaped, and only because
/// [`LessonDiagnostic`]'s own `Display` cannot know that a reader sitting in an
/// editor wants the segment identity as well as the JSON Pointer: the pointer
/// names a position, and a segment that moved is still found by its identity.
/// Every other refusal already names its artifact, its invariant, and its
/// remedy owner, so restating it here would only give the two spellings room to
/// disagree.
fn describe(error: &BuildError) -> String {
    let described = describe_refusal(error);
    match recovery::command_for(error) {
        Some(command) => format!("{described}\n  try: {command}"),
        None => described,
    }
}

/// The refusal itself, before any recovery advice is appended.
fn describe_refusal(error: &BuildError) -> String {
    match error {
        BuildError::Lesson(diagnostic) => describe_lesson(diagnostic),
        BuildError::Publication(PublicationError::Release(
            ReleaseError::PrivateProfileCannotClaimProduction,
        )) => describe_refused_publication(error),
        other => other.to_string(),
    }
}

/// States the refusal, then what a production claim would have required.
///
/// The runtime's refusal names a claim; an operator also needs to know what
/// claim they could ever make, and [`REQUIRED_PRODUCTION_GATES`] is that
/// answer. It is composed here rather than carried in the error because which
/// gates are outstanding is presentation — the refusal is identical whether
/// twelve are missing or none, since a preview is not the artifact that earns
/// them. `DELIVERY-PLAN.md` §11 settles that.
fn describe_refused_publication(error: &BuildError) -> String {
    let mut lines = vec![
        error.to_string(),
        "production requires evidence for every gate below, and a preview holds none:".to_owned(),
    ];
    lines.extend(
        REQUIRED_PRODUCTION_GATES
            .iter()
            .map(|gate| format!("  - {gate}")),
    );
    lines.join("\n")
}

/// Locates a lesson refusal by document, field path, and segment.
///
/// The lines are what an author edits, in the order they narrow: which file,
/// which field of it, which segment that field belongs to, and only then what
/// was wrong. `docs/governance/RIGHTS-DATA-ARTIFACT-POLICY.md` §Storage and
/// access excludes spoken text from diagnostics, which is why the offending
/// value is never among them — the pointer is how the author finds it.
fn describe_lesson(diagnostic: &LessonDiagnostic) -> String {
    let mut lines = vec![format!("refused `{}`", diagnostic.document())];
    if !diagnostic.field_path().is_empty() {
        lines.push(format!("  field: {}", diagnostic.field_path()));
    }
    if let Some(segment) = diagnostic.segment_id() {
        lines.push(format!("  segment: {segment}"));
    }
    lines.push(format!("  reason: {}", diagnostic.error()));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use study_tts_core::ValidatedLesson;

    use super::*;

    const DOCUMENT: &str = "lessons/e1-s5.json";

    /// A lesson whose one recall prompt leaves `pause_after_ms` of silence.
    fn lesson_with_pause(pause_after_ms: u32) -> Vec<u8> {
        format!(
            r#"{{
              "schema_version": "3.1",
              "lesson_id": "e1-s5-diagnostic",
              "title": "e1-s5-diagnostic",
              "language": "en",
              "speakers": {{ "instructor": {{ "voice_profile": "owner-fallback-v1" }} }},
              "segments": [
                {{
                  "id": "seg-0001",
                  "speaker": "instructor",
                  "role": "recall_prompt",
                  "source_refs": [],
                  "display_text": "A prompt.",
                  "spoken_text": "A prompt.",
                  "style": "calm_explanatory",
                  "pause_after_ms": {pause_after_ms},
                  "review_status": "approved",
                  "editorial": true
                }}
              ]
            }}"#
        )
        .into_bytes()
    }

    #[test]
    fn t1_e1_validation_error_names_the_offending_field_path() {
        let refusal = ValidatedLesson::from_json(DOCUMENT, &lesson_with_pause(10))
            .expect_err("a recall prompt leaving 10 ms is refused");

        let rendered = describe(&BuildError::Lesson(refusal));

        assert!(
            rendered.contains(&format!("refused `{DOCUMENT}`")),
            "the refusal names the document it read: {rendered}"
        );
        assert!(
            rendered.contains("  field: /segments/0/pause_after_ms"),
            "the refusal names the RFC 6901 pointer to the offending field: {rendered}"
        );
        assert!(
            rendered.contains("  segment: seg-0001"),
            "the refusal names the segment the field belongs to: {rendered}"
        );
    }

    #[test]
    fn t1_e1_a_refusal_about_a_whole_document_names_no_field_path() {
        let refusal = ValidatedLesson::from_json(DOCUMENT, b"{")
            .expect_err("bytes that are not JSON are refused");

        let rendered = describe(&BuildError::Lesson(refusal));

        assert!(
            !rendered.contains("  field:"),
            "RFC 6901's empty pointer is said by saying nothing: {rendered}"
        );
        assert!(
            !rendered.contains("  segment:"),
            "a whole-document refusal belongs to no segment: {rendered}"
        );
    }
}
