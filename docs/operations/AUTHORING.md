# Authoring a Lesson

This is the loop `study-tts` supports today: **scaffold → edit → review → validate → preview**.
It covers only what the build implements. Where a step is still done by hand, this document says
so rather than describing a command that does not exist.

The two commands are `study-tts lesson new` and `study-tts lesson validate`. Both are
`crates/study-tts-cli/src/main.rs`, and both call `study-tts-runtime` for every decision:
`scaffold_lesson` in `crates/study-tts-runtime/src/authoring.rs` writes the scaffold, and
`load_lesson` in `crates/study-tts-runtime/src/pipeline.rs` checks a document — the same function
`build_preview` uses, so a lesson this guide calls valid is one a render accepts.

## 1. Scaffold

```
study-tts lesson new <lesson-id> --out <path>
```

Starting from Markdown instead? `study-tts lesson compile` is the other way in, and §1b below
says what it does and does not give you. The rest of this guide applies to both: a compiled
lesson is a draft you edit, review, and approve exactly as a scaffolded one is.

The lesson ID is the lesson's stable identity and also names its output directory, so it must be
a portable identifier: letters, digits, `_`, `-`, and `.`, starting with anything but a dot. A
space is refused, and refused *before* anything is written.

What the scaffold contains, and why:

| Field | Value | Why this and not something else |
|---|---|---|
| `$schema`, `schema_version` | The current published lesson schema | So an editor with JSON Schema support checks the document as you type |
| `title` | The lesson ID | A fabricated prose title would be lesson content this build wrote and you never reviewed |
| `language` | `en` | An ADR-0001 §12.5 synthesis-key input, so it cannot be left to a default |
| `speakers` | One `instructor`, bound to `owner-fallback-v1` | `docs/adr/deviations/ADR-0001-D003-single-instructor-fallback.md` selects the single-instructor configuration and forbids relabelling the owner profile as a second speaker. `SCAFFOLD_VOICE_PROFILE` in `crates/study-tts-runtime/src/authoring.rs` is the code end of that decision |
| `segments` | `seg-0001` explanation, `seg-0002` recall prompt, `seg-0003` answer | ADR-0001 §3.4's default study sequence, reduced to the shortest run that exercises a role invariant |
| `pause_after_ms` | 400, 2000, 600 | The recall prompt's 2 000 ms sits inside the 1 500–4 000 ms response interval ADR-0001 §8.2 and §13.2 bound |
| `style` | `calm_explanatory` | The one style the worker declares and ADR-0001 §13.4 has a frozen loudness reference for |
| `editorial` | `true` | The placeholder lines are this build's own words, and ADR-0001 §8.2 lets a segment cite nothing only when it is marked editorial |
| `review_status` | `approved` | So the scaffold renders as written and you can hear the shape before you write a lesson |

Two consequences of that last row are yours to carry, because no tool enforces them:

- **The placeholder text is not content.** Every `display_text` and `spoken_text` line says
  "Replace this line with…". A scaffold rendered unchanged is a demonstration, never a lesson.
- **`approved` on a scaffolded segment records nothing.** It is a starting value that makes the
  render path work. The moment you edit a segment, §3 applies.

The command never replaces a file. If the destination exists it refuses and leaves both files
alone; parent directories are not created, because choosing where a lesson lives is not a
decision this command should make for you. The scaffold is written owner-readable only (`0600`),
through the same durable publication the rest of the build uses — staged, synchronized, renamed
into place, and the directory synchronized after.

## 1b. Compile from Markdown

```
study-tts lesson compile <source.md> --out <lesson.json> --lesson-id <id> \
    --speaker <name>=<voice-profile> [--lexicon <lexicon.json>] \
    [--urls domain|describe|omit]
```

ADR-0001 §9.2 bounds what this does: it is deterministic and it invents nothing. Headings, prose,
list items, quotations, fenced code, inline code, links, tables, and pronunciation directives are
parsed structurally, every block gets a `block-NNN` reference, and each prose block becomes one
segment citing the block it came from. The document's own digest is recorded in `source`, so a
reference names a position in a document you can identify.

What it does **not** do, and why each matters to you:

- **It does not read everything aloud well.** Numbers, units, common acronyms, names in code, and
  URLs are spoken in words, as the next section describes. Whole function signatures, SQL
  statements, and ARNs are left as written. Write those in `spoken_text` by hand.
- **Every segment is `draft`.** A compiler has reviewed nothing. `study-tts lesson validate` will
  therefore **refuse** a freshly compiled lesson, naming `review_status` — that refusal is
  expected, and §3 and §4 are the work it is pointing at.
- **Headings are not spoken.** The first one becomes the lesson's `title`; the rest are recorded
  and silent.
- **Fenced code is not spoken.** It is preserved as its own block and traceable. If a listener
  needs it, explain it in prose.
- **Roles and styles are uniform.** Every segment arrives `explanation` and `calm_explanatory`,
  because no Markdown structure implies which of the seventeen roles a passage is. Assigning the
  real ones is §3's work and is the main reason a compiled lesson still needs you.
- **An existing `--out` is never replaced.** Compile to a new name and diff, or move your edited
  lesson aside first.

`display_text` stays as you wrote it, and `spoken_text` is what a voice reads. In every language,
the compiler settles Unicode, whitespace, and quotation marks, and turns an em dash into a comma.
In an English lesson (`en` or `en-*`) it also says technical text in words:

| You write | A voice reads |
|---|---|
| `HTTP 429` | H T T P status four twenty-nine |
| `64 KiB` | sixty-four kibibytes |
| `O(n log n)` | order n log n |
| `Result<T, E>` | Result of T or E |
| `status.phase` | status dot phase |

`docs/architecture/E3-S2-INTERFACE-CHANGE-001.md` §Amendment 4 lists every rule and every acronym
that is spelled out. Anything else in capitals, such as `SQL`, stays as written. Four digits from
`1900` to `2099` are read as a year, so give a port such as `1995` a lexicon entry. Give one to a
version such as `3.10` too, because without a `v` it is read as a decimal, "three point one zero".
A subtraction such as `n-1` is left as written unless it is inside a formula, where `T(n-1)` is
"T of n minus one".

`--urls` decides what an English lesson says for `https://example.com/docs`:

- `domain`, the default: "example dot com".
- `describe`: "a link to example dot com".
- `omit`: nothing. A block that holds only URLs is refused, because it would have nothing to say.

The choice covers every `http` and `https` URL, including one inside code.

A **lexicon** gives exact tokens their spoken forms, and wins over every generic rule:

```json
{
  "schema_version": "1.0",
  "rules": [{ "source": "kubectl", "spoken": "cube control" }]
}
```

A `source` is one case-sensitive token with no spaces. It matches whole words only, with or
without sentence punctuation around them. Compilation refuses two rules for one token, and a
spoken form that contains a token some rule rewrites: `HTTP` cannot be spoken as `HTTP status`,
but `H T T P status` is fine. In an English lesson, write a spoken form out in words: one that a rule
above would change, such as `port 80`, is refused. To keep a token from the rules, give it a lexicon
entry that speaks it as written. A refusal names the rule by position, counting from `/rules/0`. If a
block fits the 64 KiB spoken limit as written but not once its tokens are expanded, compilation
refuses it and gives you both lengths. `docs/architecture/E3-S2-INTERFACE-CHANGE-001.md` records
the format.

To fix a pronunciation for one document only, write it in the Markdown:

````markdown
```pronounce
kubectl = cube control
```
````

Put one entry on each line, with a space on both sides of the `=`. The block is never spoken, and
its entries apply to the whole document wherever it sits. They follow the same rules as a lexicon's,
and an entry may not repeat a token the lexicon already defines. A malformed entry is refused, and
the refusal names the block's byte offset and the entry's number.

A table is linearized row-major with each cell named by its column — `Source: charCodeAt(0),
Context: API memorization, Spoken result: char code at, with index zero.` A cell with no value is
refused rather than read as a column name followed by silence, and so is a table with a header and
no rows, whose words would otherwise be lost.
`docs/architecture/E3-S1-INTERFACE-CHANGE-001.md` records that policy and the directive syntax.

## 2. Edit

Edit the JSON directly. The rules that are not obvious from the schema:

- **Segment IDs are stable.** A segment ID is part of the synthesis cache key's addressing and is
  what a takes document names to select a retake. Renaming `seg-0002` does not rename a segment;
  it deletes one and adds another, discarding whatever was recorded against the old identity.
  Insert `seg-0002a` between two segments rather than renumbering the ones after it.
- **`spoken_text` is what is synthesized; `display_text` is what a reviewer reads.** Only the
  first reaches a cache key. Keep them the same unless the spoken form genuinely differs — an
  expanded abbreviation, a spelled-out symbol — and then make the difference deliberate.
- **Every segment either cites source material in `source_refs` or sets `editorial: true`.**
  ADR-0001 §8.2 admits no third option. `editorial` means the words are the author's own, not
  that the citation is pending.
- **A recall prompt must leave a response interval**, between 1 500 and 4 000 ms. The two
  refusals are separate on purpose: one is answered by lengthening the pause, the other by
  shortening it.

## 3. Review

- **An edited segment returns to `needs_review`.** Change the text and change the status in the
  same edit. `approved` means a person read that text and approved *it*; leaving the status
  behind while the text moves makes the field a claim about a segment that no longer exists.
- **Approval comes after review, and from a person.** No command in this build sets
  `review_status`, and none should: `crates/study-tts-core/src/lesson.rs` refuses synthesis of an
  unapproved segment precisely so that approval cannot be an accident.
- `docs/operations/REVIEW-AND-ACCEPT-CYCLE.md` governs the wider cycle this sits inside.

## 4. Validate

```
study-tts lesson validate <path>
```

Success prints `valid lesson: <path>` and exits zero. A refusal writes nothing to stdout, exits
nonzero, and names where the problem is:

```
refused `lessons/my-lesson.json`
  field: /segments/1/pause_after_ms
  segment: seg-0002
  reason: segment `seg-0002` is a recall prompt with a 900 ms pause, leaving less than the 1500 ms response interval ADR-0001 §8.2 requires
```

`field` is an RFC 6901 JSON Pointer; a whole-document refusal has no pointer and prints none.
`segment` is there because a pointer names a *position*, and a segment that moved is still found
by its identity.

Diagnostics never quote your lesson text. `docs/governance/RIGHTS-DATA-ARTIFACT-POLICY.md`
§Storage and access excludes spoken text from diagnostics, so the pointer and the segment ID are
how you find the offending value — the refusal will not read it back to you.

## 5. Preview

There is no product render command. `DELIVERY-PLAN.md` E1-S5 covers authoring only, and inventing
a `study-tts render` here would publish a surface a later story has to keep. To hear a lesson,
use the instrument that produced the reviewed G1 package:

```
cargo run --package study-tts-testkit --example package-render \
  --bundle-root <worker bundle> \
  --model-root <governed model root> \
  --voice-root <governed voice root> \
  --lesson <your lesson> \
  --output-root <a path that does not exist>
```

It drives your lesson through `build_preview` with the real worker attached — the path a
production build takes, rather than a harness that assembles its own package — and prints the
BLAKE3 of each of the seven artifacts it wrote. The roots are governed, so they are named on the
command line and never defaulted into a committed file; `--output-root` must not already exist,
so a rerender cannot overwrite the package a review was taken against.

## The worked example

`fixtures/lessons/e1-s4-three-segment.json` is the reviewed three-segment lesson the G1 package
was rendered and listened to from. Read it as the example of a finished lesson: three segments
with an explanation, a recall prompt, and its answer; real `source_refs`; a `source` block
recording what it was compiled from; and learning objectives.

It is a registered fixture. `docs/testing/TEST-DATA-MANIFEST.md` records it and
`evidence/gates/g1/e1-s4/e1-s4-minimal-package-generation-v1.md` cites the package rendered from
it, so copy it to start a lesson of your own and leave the fixture itself alone — editing it
changes what an accepted evidence record refers to.

## What this guide does not cover

Parent-directory creation and interactive prompting.

Three things this section used to exclude now exist, and this paragraph is corrected rather than
left standing. `study-tts render` and the rest of the product surface landed with E2-S5, which
also published `--json` on every command and the ADR-0001 §7.3 exit classes — a refusal exits `2`
through `8` by what kind of failure it was, not `1`, and
`docs/architecture/E2-S5-INTERFACE-CHANGE-001.md` carries the table. Markdown compilation landed
with E3-S1 and is §1b above.

Still absent: protected terms and length-driven segmentation, which are E3-S3 and E3-S4. A compiled lesson is a draft, and the
reading of it is yours.
