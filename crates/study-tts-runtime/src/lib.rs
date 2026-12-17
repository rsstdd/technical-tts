//! Builds one lesson into a private preview: gating, planning, synthesis
//! caching, assembly, encoding, and the manifest that records what was
//! produced.
//!
//! Every gate runs before any tool or synthesis work, so a refusal names the
//! policy that refused rather than the first thing that happened to break.

mod approval;
mod assembly;
mod audio_edges;
mod authoring;
mod cache;
mod cache_port;
mod distinct_map;
mod doctor;
mod durable;
mod error;
mod export;
mod job_events;
mod job_repository;
mod locking;
mod managed;
mod manifest;
mod model_gate;
mod package_port;
mod pipeline;
mod preview;
mod process;
mod prune;
mod run_report;
mod schemas;
mod synthesis;
mod takes_accept;
mod timeline;
mod tools;
mod voice_gate;
mod worker_bundle;
mod worker_client;
mod worker_environment;
mod worker_executor;
mod worker_launcher;
mod worker_protocol;

pub use approval::{ApprovalRequest, approve_preview, approved_package, publish_preview_release};
pub use audio_edges::{
    CalibrationSource, EdgeConditioning, JoinContinuity, JoinSide, JoinTolerance,
    MAX_SEGMENT_AUDIO_MS, MAX_TRANSITION_RAMP_MS, ProvisionalCalibration, REQUIRED_EDGE_SILENCE_MS,
    SilenceThreshold, assess_join, condition_edges, measure_edge_silence, samples_for,
};
pub use authoring::{SCAFFOLD_VOICE_PROFILE, compile_source, load_lexicon, scaffold_lesson};
pub use cache::ValidatedCachedArtifact;
pub use cache_port::{
    CACHE_PUBLICATION_CONTRACT_VERSION, CachePublisher, CacheResolveRequest,
    FileSystemCachePublisher, StagedAudioProducer,
};
pub use doctor::{Finding, Verdict, diagnose};
pub use error::{
    AudioError, AudioFault, BuildError, BuildErrorClass, CacheEntryFault, CacheError,
    ConditioningContradiction, DurableStateError, EnvironmentMismatch, IoError, ManagedPathError,
    ModelArtifactError, PackageArtifactMismatch, PublicationError, RemedyAdvice, RemedyOwner,
    RightsError, RuntimeIdentityMismatch, ToolError, ToolInvocation, ToolOperation,
    ToolOutputStream, VoiceProfileError, WorkerBundleError, WorkerLockfileErrorReason,
    WorkerLockfileLocus, WorkerRequirementFault,
};
pub use job_events::BuildStage;
pub use job_repository::{
    FileSystemJobRepository, JobOwnership, JobRepository, retained_lesson_path,
};
pub use model_gate::{
    DECLARED_MODEL_ARTIFACTS, DeclaredArtifact, PINNED_MODEL_REVISION, ProvenModel,
    model_artifacts_hash, verify_model_artifacts,
};
pub use package_port::{
    FileSystemPackageWriter, PACKAGE_WRITER_CONTRACT_VERSION, PackageDisposition,
    PackagePreflightRequest, PackagePrepareRequest, PackagePublication, PackageTimings,
    PackageWriteFailure, PackageWriteOutcome, PackageWriteRequest, PackageWriter,
    PreparedPackageWriter,
};
pub use pipeline::{
    BuildRequest, BuildResult, PreviewServiceBundle, ResumeRequest, build_preview,
    build_preview_with_services, load_lesson, normalize_master_output, publish, resume_preview,
    resume_preview_with_services, validate_m4a_output, validate_production_manifest,
};
pub use preview::current_run_report;
pub use prune::{PruneCandidate, live_cache_keys, prune_candidates};
pub use run_report::{
    Aggregation, CacheOutcome, DeclaredThreadBudget, Fidelity, FieldSemantics,
    HardwareEnvironmentId, JoinFinding, MAX_RUN_REPORT_JSON_BYTES, MalformedHardwareEnvironmentId,
    Measured, MeasuredProcess, MeasurementClock, MeasurementUnit, RUN_REPORT_LAYOUT_VERSION,
    RUN_REPORT_SCHEMA_STEM, RUN_REPORT_SCHEMA_VERSION, ReportCompletion, ReportField,
    RunEnvironment, RunReport, RunReportLayout, RunReportSegment, RunResources, SynthesisTotals,
    Unavailable, WorkerThreadBudget, WorstSegment, milli_real_time_factor,
};
pub use schemas::{
    MANIFEST_SCHEMA_VERSION, PUBLISHED_SCHEMAS, PublishedSchema, SCHEMA_DIRECTORY,
    WORKER_PROTOCOL_SCHEMA_VERSION,
};
pub use synthesis::{
    BackendDescriptor, BackendError, BackendValidationError, DriftedIdentity, ExecutorEnvironment,
    ExecutorMeasurements, SynthesisReport, SynthesisRequest, TTS_EXECUTOR_CONTRACT_VERSION,
    TtsExecutor, validate_executor_request,
};
pub use takes_accept::accept_current_takes;
pub use voice_gate::{admit_voice_root, resolve_voice_conditioning};
pub use worker_bundle::{
    BUNDLE_MANIFEST_PATH, BUNDLE_MANIFEST_SCHEMA_VERSION, BundleManifest, DeclaredStartupModule,
    MAX_BUNDLE_INPUT_BYTES, PythonRuntimeIdentity, REQUIRED_BUNDLE_INPUTS, REQUIRED_IMPORT_ROOT,
    StartupModuleName, WORKER_BUNDLE_IDENTITY_VERSION, WORKER_ENTRY_MODULE, WORKER_ENTRYPOINT_PATH,
    WORKER_LAUNCHER_PATH, WORKER_LOCKFILE_PATH, WORKER_PACKAGE_ROOT, WORKER_PROTOCOL_SCHEMA_PATH,
    WORKER_REQUIREMENTS_PATH, WorkerBundle,
};
pub use worker_environment::WORKER_INTERPRETER_PATH;
pub use worker_executor::{
    PROTOCOL_FAKE_BUNDLE_HASH, PROTOCOL_FAKE_MODEL_ARTIFACTS_HASH, WORKER_INITIALIZE_DEADLINE,
    WORKER_REQUEST_DEADLINE, WorkerConfiguration, WorkerTtsExecutor,
};
pub use worker_launcher::{LAUNCHER_SCHEMA_VERSION, THREAD_ENVIRONMENT, WorkerLauncher};
pub use worker_protocol::{
    InitializeParameters, MAX_WORKER_FRAME_BYTES, MAX_WORKER_REQUEST_ID_BYTES, TraceContext,
    WORKER_PROTOCOL_EXTENSION_VERSION, WORKER_PROTOCOL_VERSION, WorkerCapabilities,
    WorkerFailureCode, WorkerFrame, WorkerFrameError, WorkerInitializationIdentities,
    WorkerRequestFrame, WorkerResponseFrame, WorkerSynthesisParameters, parse_worker_request,
    parse_worker_response,
};

/// Re-exported at the root so every module keeps constructing these the same
/// way, rather than half of them reaching into `error` directly.
pub(crate) use error::{audio_error, io_error};
