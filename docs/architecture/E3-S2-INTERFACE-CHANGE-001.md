# E3-S2 Interface Change 001 — Speech normalization and the project lexicon

## Identification

- Record ID: `E3-S2-INTERFACE-CHANGE-001`
- Status: **Accepted, 2026-12-16.** §Approval records each role's decision. The change was
  implemented before it was signed; the signature makes the surface effective.
- Contract owner: T-AUTHORING
- Engineering owner: Engineering owner
- Affected-track reviewers: T-AUTHORING, T-CORE, T-CLI
- Accepted ADR, if architectural: none. ADR-0001 §9.3 names the handling categories and the
  lexicon's precedence; this record declares what ships of that.

This record covers the first of E3-S2's three branches. The golden harness and its approval
command, and the §9.3 rule corpus, amend it when they land, and **each amendment needs its own
signature**: §Approval covers only what is written outside an amendment.

## Version and compatibility

| Surface | Class | Effect |
|---|---|---|
| Project lexicon, `1.0` | New contract | Unknown fields refused; a higher major or newer minor refused through `SchemaVersion::accepted_by` |
| `study-tts lesson compile --lexicon <path>` | Compatible patch | One optional argument, ADR-0001 §7.4 level 1. Without it only generic rules apply |
| `study-tts-core` API | Compatible extension, one source-breaking field | Adds `Lexicon`, `LexiconError`, `LEXICON_SCHEMA_VERSION`, `MAX_LEXICON_JSON_BYTES`, `normalize_speech`, `CompileError::Lexicon`, and `CompileError::NormalizedTextTooLong`. `CompileRequest` gains a required `lexicon` field, so an in-tree constructor is a compile error until it states one |
| `study-tts-runtime` API | Compatible extension | Adds `load_lexicon` |
| Lesson schema `3.1` | Unchanged | No published schema moves |

A lexicon refusal is a `BuildError::Compile`, so it exits `2`, invalid input, and no exit class or
routing row moves.

### The lexicon format

`crates/study-tts-core/src/lexicon.rs` implements this section and names it in return.

```json
{
  "schema_version": "1.0",
  "rules": [{ "source": "kubectl", "spoken": "cube control" }]
}
```

- `source` is one exact, case-sensitive token with no whitespace. It matches a whole word once the
  punctuation around it is set aside, so `(kubectl).` matches and `C` does not match `C++`.
- Two rules for one token are refused, even when they agree. Sources are compared after character
  normalization, so two encodings of one word are one token.
- A spoken form holding a token that some rule would rewrite is refused. `HTTP` spoken as
  `HTTP status` would grow each time a text was normalized, and `spoken_text` is a synthesis-key
  input. A rule that speaks its token as written is allowed, and shields it from generic rules.
- Refusals locate a rule by position, as `/rules/<n>`, and never quote it.

No JSON Schema is published for this document, and the freeze charter lists its version under
§Deliberately not frozen. Freezing it would be a separate decision.

### What the normalizer does

`crates/study-tts-core/src/normalize.rs` implements this list, in this order.

1. Unicode NFC. NFKC is forbidden: it folds `x²` into `x2`, which changes meaning.
2. Every run of whitespace becomes one space.
3. Curly quotation marks become straight ones, and `…` becomes `...`.
4. Each word is looked up in the lexicon.
5. In a word no rule names, an em dash becomes a comma, or nothing but a space after punctuation
   that already pauses. The resulting words are looked up once more.

An en dash is untouched, because it usually spells a range and ranges are the rule corpus's.

### The expansion refusal

A block that fits the 64 KiB `spoken_text` limit as written and not once normalized is refused by
`CompileError::NormalizedTextTooLong`, carrying both lengths. It is never shortened, which §9.2
forbids, and splitting it is E3-S4's.

### The dependency

`unicode-normalization 0.1.25` (MIT OR Apache-2.0), chosen by the project owner on 2026-10-17, and
its one dependency `tinyvec 1.13.3` (Zlib OR Apache-2.0 OR MIT). `std` has no Unicode
normalization. On 2026-12-16 `cargo deny check` reported
advisories, bans, licenses, and sources ok. It first failed on six advisories and three yanked
crates that predate this change, none against either new crate. They were cleared by a lockfile-only
update: `pulldown-cmark 0.13.6`, `rustix 1.1.6`, `serde` and its two companions `1.0.230`, and
`serde_json 1.0.157`.

## Impact

- **Synthesis identities:** the input list does not move. A lesson compiled after this change may
  carry different `spoken_text` and so derive different keys. A lesson already on disk is not
  rewritten, so no cache entry is invalidated or stranded.
- **No normalizer version enters the key.** The key already holds the normalizer's output; a
  version would invalidate audio whose words did not change.
- **Verification, plan, takes, and package identities; published schemas:** none move.
- **Fakes, shared suites, fixtures:** unchanged.

## Delivery and recovery

- **Migration:** none.
- **Rollback:** revert the change and remove two entries from `Cargo.lock`. Compiled lessons stay
  valid.
- **Mapped tests:** `t1_e3_conflicting_exact_rules_are_rejected`,
  `t1_e3_exact_lexicon_rule_wins_over_generic_rule`, and `t2_e3_normalization_is_idempotent` from
  `DELIVERY-PLAN.md` §E3-S2, plus
  `t1_e3_normalization_that_exceeds_the_spoken_limit_names_the_expansion`,
  `t4_e3_compile_speaks_the_project_lexicon`, and
  `t4_e3_a_conflicting_lexicon_is_refused_without_writing`.

## Limits

- **The §9.3 rule corpus is not here.** Numbers, versions, ranges, units, acronyms, identifiers,
  and URLs pass through as written. The corpus is drafted into this record and implemented only
  once that amendment is signed.
- **`charCodeAt(0)`'s two readings are undecided.** §9.3 distinguishes them by context, and lesson
  `3.1` has no field that carries it. Decided 2026-12-17; see
  §Decision for the rule corpus.
- **A lexicon source cannot hold a space,** so `O(n log n)` cannot be one exact rule.
- **A `pronounce` directive was recorded and never applied** when this was accepted. §Amendment 1
  closes that.
- **A listening review is owed before E3-S2 closes,** because this changes what is spoken. No audio
  has been rendered from compiled material, so none has been performed.

## Approval

Ross Todd holds every role listed, which `docs/governance/PROJECT-EXECUTION-CHARTER.md` permits for
a personal project.

| Role | Decision sought | Status |
|---|---|---|
| Project owner | Accept `--lexicon` as published surface and the normalizer's five steps | Accepted — Ross Todd, 2026-12-16 |
| Contract owner (T-AUTHORING) | Accept the lexicon format `1.0` and its refusals | Accepted — Ross Todd, 2026-12-16 |
| Contract owner (T-CORE) | Accept the new API and that no identity input moves | Accepted — Ross Todd, 2026-12-16 |
| Contract owner (T-CLI) | Accept the optional argument and exit class `2` for a refusal | Accepted — Ross Todd, 2026-12-16 |
| Engineering owner | Accept the dependency and the limits above | Accepted — Ross Todd, 2026-12-16 |

**Effective version and date:** lexicon `1.0`, `study-tts lesson compile --lexicon`, and the API
above are effective 2026-12-16.

## Amendment 1 — What a `pronounce` block means

- Status: **Accepted, 2026-12-16**, and effective that day. §Approval of Amendment 1 records each
  role's decision.

`E3-S1-INTERFACE-CHANGE-001` §3 defined the fence and left its contents to E3-S2. Until now a block
was recorded and did nothing, with no diagnostic, so an author could believe a pronunciation was
fixed when it was not.

````markdown
```pronounce
kubectl = cube control
```
````

`crates/study-tts-core/src/markdown.rs::with_directives` implements this section and names it in
return.

| Question | Reading |
|---|---|
| Syntax | One `token = spoken form` entry per line, split at the first ` = `. The spaces are required, so `a==b = a equals b` is unambiguous. Blank lines are skipped |
| Scope | The whole document, wherever the block sits, including inside a list item or quotation |
| Same token as another rule | Refused as `LexiconError::ConflictingRules`, whether the other rule is the project lexicon's or the document's own. A document cannot override the project |
| Malformed entry | Refused as `CompileError::MalformedDirective` |

An entry is otherwise an ordinary lexicon rule: the same token rules, whole-word matching, length
limit, and refusal of a spoken form some rule would rewrite.

### What else moves

- **`RuleLocation` is new public API,** and the location fields of `LexiconError` carry it in place
  of a bare index, because a rule may now come from either document. A directive is located by its
  block's byte offset and its entry number.
- **Code inside a list item or quotation is no longer spoken.** The parser folded a nested code
  block, `pronounce` blocks included, into its container's text, against ADR-0001 §9.2 and
  `E3-S1-INTERFACE-CHANGE-001` §Limits. It is now its own block, as top-level code already was. A
  container holding only code emits no segment.
- **Compatibility.** A source document with a malformed or conflicting `pronounce` block compiled
  before and is now refused. One with nested code compiles to different text and, because the code
  is now a block, different `block-NNN` references. Lessons already on disk are not rewritten.
- **Identities, published schemas, the lexicon format `1.0`, and exit classes:** none move.

**Tests:** `t1_e3_a_pronounce_directive_speaks_throughout_its_document`,
`t1_e3_a_directive_that_contradicts_another_rule_is_refused`,
`t1_e3_a_malformed_directive_is_refused_not_ignored`,
`t1_e3_nested_code_is_never_merged_into_its_container`,
`t1_e3_a_container_of_only_code_emits_no_segment`, and
`t4_e3_a_malformed_directive_is_refused_without_writing`.

### Approval of Amendment 1

| Role | Decision sought | Status |
|---|---|---|
| Project owner | Accept the four readings as written, and that some documents are newly refused | Accepted — Ross Todd, 2026-12-16 |
| Contract owner (T-AUTHORING) | Accept the entry syntax | Accepted — Ross Todd, 2026-12-16 |
| Contract owner (T-CORE) | Accept `RuleLocation` and the nested-code correction | Accepted — Ross Todd, 2026-12-16 |

### Corrections after approval

Directed by the project owner on 2026-12-16, after the amendment was signed. Both concern blocks
folded into one list item or quotation, and neither rewrites anything on disk; `display_text` and
`spoken_text` of a recompiled document can differ, as can its segments and `block-NNN` references.

- **Folded blocks are separated by one space.** `One.` and `Two.` were compiled as `One.Two.`
  `t1_e3_blocks_inside_one_container_are_separated_by_one_space` covers it.
- **A nested container no longer ends the one holding it.** The first inner list item closed the
  outer one, so later inner items became segments of their own and text after them could be dropped
  without a refusal. An outer list item is now one segment holding everything inside it.
  `t1_e3_a_nested_container_does_not_end_the_one_holding_it` covers it. Splitting a long one is
  E3-S4's.

## Amendment 2 — Tables with no rows, and which empty blocks are skipped

- Status: **Accepted, 2026-12-17**, and effective that day. §Approval of Amendment 2 records each
  role's decision. The change was implemented before it was signed.

`crates/study-tts-core/src/markdown.rs` implements this table, in `BlockBuilder::end` and
`holds_only_code`, and names it in return.

| Document holds | Before this story | Now |
|---|---|---|
| A table with a header and no rows | An empty segment, refused later by the lesson gate; or, inside a container with prose, nothing at all | Refused at compilation as `CompileError::UnsupportedStructure`, naming `table with no rows`. A header is spoken only beside a cell, so its words would be lost |
| An empty list item or quotation holding code | The code, read aloud as prose | No segment, as Amendment 1 says |
| Any other empty block, such as a link with no label | An empty segment, refused later by the lesson gate | Unchanged |

An interim build skipped every empty block, so the first and third rows passed validation with the
block missing. No release carried it.

- **Compatibility.** A rowless table standing alone compiled to a draft that could not validate,
  and is now refused earlier. One inside a list item or quotation that also held prose did
  validate, with the header's words silently missing; that document is newly refused. Lessons
  already on disk are not rewritten.
- **API, identities, published schemas, the lexicon format `1.0`, and exit classes:** none move.

**Tests:** `t1_e3_a_table_with_no_rows_is_refused`,
`t1_e3_an_empty_block_without_code_is_not_skipped`, and
`t1_e3_a_container_of_only_code_emits_no_segment`.

**A correction that needs no decision.** §The lexicon format already says a rule that speaks its
token as written shields it from generic rules. The code rewrote the shield while loading it, and
now does not; `t1_e3_a_rule_speaking_its_token_as_written_shields_it` covers it.

**A limit on shielding.** A shield protects its token in a document's text, not inside another
rule's spoken form. With `cost—benefit` shielded and `CBA` spoken as `a cost—benefit view`, `CBA`
is read "a cost, benefit view". Only the em dash rule can do this today. The rule corpus would
extend it to every generic rule, so its amendment must settle whether authored spoken forms are
exempt.

### Approval of Amendment 2

| Role | Decision sought | Status |
|---|---|---|
| Project owner | Accept that a table with no rows is refused at compilation, including in documents that used to validate | Accepted — Ross Todd, 2026-12-17 |
| Contract owner (T-CORE) | Accept reusing `CompileError::UnsupportedStructure`, and that only a container of code is skipped | Accepted — Ross Todd, 2026-12-17 |

## Amendment 3 — The golden corpus and its approval command

- Status: **Accepted, 2026-12-17**, and effective that day. §Approval of Amendment 3 records each
  role's decision. The change was implemented before it was signed.

ADR-0001 §17.5 requires a reviewed corpus, an explicit review command with a readable diff, and
tests that never rewrite expected output. `crates/study-tts-testkit/src/golden_speech.rs`
implements this amendment and names it in return.

| Question | Decision |
|---|---|
| Where the corpus lives | `crates/study-tts-core/tests/golden/technical-speech.json`, outside `fixtures/`, whose files each pin a digest that every approval would move. One row in `docs/testing/TEST-DATA-MANIFEST.md` covers it |
| What it holds | One lexicon, and cases under the nine subjects §17.5 lists. Each case is a `source` and its approved `spoken` |
| How drift is reported | Each changed case with its subject, its source, and both spoken forms. The test also compares the whole file, so a change of layout fails too |
| How it is reviewed | `cargo run --package study-tts-testkit --example golden-speech` prints the diff, writes nothing, and fails if there is any |
| How it is approved | The same command with `-- --approve`. No environment variable grants it, and the code the tests call has no write in it |
| What an approval owes | `docs/testing/TEST-STRATEGY.md` §Failure policy asks for a reviewed reason and a before/after artifact. The reason goes in the commit that changes the corpus, and that commit's diff is the artifact |

The command belongs to this repository and not to `study-tts`, as `generate-schemas` does: the
corpus exists only in a checkout, so a published subcommand would offer its users nothing.

**What approval means today.** The corpus records what the normalizer says, not what it should
finally say. The §9.3 rules do not exist yet, so 24 of the 31 cases are spoken as written,
`HTTP 429` among them. They are here so that the rule corpus arrives as a diff a reviewer can read
case by case. Signing this amendment does not approve those 24 as good speech.

- **Interfaces, identities, published schemas, the lexicon format `1.0`, and dependencies:** none
  move. `study-tts-testkit` gains API, and production crates use it only from tests.
- **Rollback:** revert the change. Nothing at run time reads the corpus.

**Tests:** `t3_e3_golden_technical_corpus_matches_approved_output` and
`t3_e3_ordinary_test_run_never_rewrites_golden_output` from `DELIVERY-PLAN.md` §E3-S2, plus
`t3_e3_a_malformed_golden_corpus_is_refused`.

### Approval of Amendment 3

| Role | Decision sought | Status |
|---|---|---|
| Project owner | Accept the corpus with its four lexicon pronunciations, its location, and what approving it means today | Accepted — Ross Todd, 2026-12-17 |
| Engineering owner | Accept a repository-only command in place of a `study-tts` subcommand | Accepted — Ross Todd, 2026-12-17 |

## Amendment 4 — The §9.3 rule corpus

- Status: **Accepted, 2026-12-17**, and effective that day. §Approval of Amendment 4 records each
  role's decision, made before any rule was implemented.

It closes the first two bullets of §Limits and the question §Amendment 3 left about approval: once
these rules land, the golden corpus holds the speech this amendment names.

### The decisions

| Question | Decision |
|---|---|
| Where "index" in `charCodeAt(0)` comes from | A reviewed list of functions whose argument is an index: `charCodeAt`, `charAt`, `codePointAt`. The word is not in the source text, so a person approves it here and the compiler adds nothing of its own. Every other call says "with" |
| A spoken form that a generic rule would change | Refused when the lexicon loads or the `pronounce` block is read, naming the rule's location. `REST` spoken as `HTTP style` must be written `H T T P style`. Exempting it would let a second normalization change the text. A token shielded by its own rule is allowed inside another's spoken form, which closes the limit §Amendment 2 records. Em dashes and quotation marks are still tidied, not refused |
| Which acronyms are spelled | A closed list: API, AWS, CLI, CPU, CSS, DNS, GPU, HTML, HTTP, HTTPS, IP, OS, SDK, SSH, SSL, TCP, TLS, TTS, UDP, UI, URL, UUID, VM, XML. A plural `s` is kept, so `URLs` is "U R Ls". A rule on capitals alone would spell `SELECT` and `NOT` |
| How a URL is spoken | `--urls` on `lesson compile`: `domain`, the default, says "example dot com"; `describe` says "a link to example dot com"; `omit` says nothing, and is refused if the block is left with nothing to say |
| Which languages | `en` and `en-*` only, because every rule produces English words. Other languages keep steps 1 through 5 of §What the normalizer does |

### The rules

An exact lexicon rule always wins. A rule spanning several words does not fire if the lexicon names
any of them.

#### Numbers, versions, and ranges

| Rule | Source | Spoken |
|---|---|---|
| Whole number | `443` | four hundred forty-three |
| Grouped number | `1,000` | one thousand |
| Negative number | `-1` | minus one |
| Leading zero | `007` | zero zero seven |
| Decimal or two-part version | `1.3` | one point three |
| Three-part version | `1.0.157` | one point zero point one hundred fifty-seven |
| Version prefix | `v1.2`, `^2.0`, `~2.0` | version one point two, caret two point zero, tilde two point zero |
| Pre-release | `1.2.3-beta.1` | one point two point three, beta one |
| IPv4 address | `192.0.2.1` | one hundred ninety-two dot zero dot two dot one |
| Year, 1900 to 2099 with no comma | `1995`, `2026` | nineteen ninety-five, twenty twenty-six |
| ISO date | `2026-12-17` | December seventeenth, twenty twenty-six |
| Inclusive range | `1..=10` | the inclusive range from one through ten |
| Exclusive range | `0..10` | the range from zero up to but not including ten |
| En dash between numbers | `1–10` | one to ten |

A port such as `1995` would also be read as a year. It is still understandable, and a lexicon entry
overrides it. `1-10` with a hyphen is left as written, because it may be a subtraction.

#### Units, symbols, and equations

| Rule | Source | Spoken |
|---|---|---|
| Unit after a number | `64 KiB`, `10ms`, `1 ms` | sixty-four kibibytes, ten milliseconds, one millisecond |
| Percent | `5%` | five percent |
| Power | `x²`, `x³` | x squared, x cubed |
| Standing alone | `=` `==` `!=` `+` `×` `<=` `>=` | equals, equals, not equal to, plus, times, less than or equal to, greater than or equal to |
| `×` inside a word | `m×n` | m by n |
| Big O | `O(n log n)`, `O(1)` | order n log n, order one |
| One-letter function | `T(n)`, `2T(n/2)` | T of n, two T of n over two |

Units: ns, µs, ms, KB, MB, GB, TB, KiB, MiB, GiB, Hz, kHz, MHz, GHz. `m`, `s`, `h`, and `B` are left
out because each has other common meanings.

#### Names and code

| Rule | Source | Spoken |
|---|---|---|
| camelCase, PascalCase | `charCode`, `AuthoredLesson` | char code, authored lesson |
| snake_case | `serde_json`, `MAX_SIZE` | serde json, max size |
| kebab-case holding a number | `us-east-1` | us east one |
| Dotted name | `status.phase`, `Cargo.toml` | status dot phase, cargo dot toml |
| Rust path | `std::fs` | std fs |
| Call with no arguments | `parse_source()` | parse source |
| Call with arguments | `Promise.all(tasks)` | promise dot all, with tasks |
| Index function | `charCodeAt(0)` | char code at, with index zero |
| `Result` | `Result<T, E>` | Result of T or E |
| Any other generic | `HashMap<K, V>` | hash map of K and V |
| Macro | `vec![1, 2, 3]` | vec macro, with one, two, three |
| Scoped package | `@types/node` | at types slash node |
| HTTP and a status code | `HTTP 429`, `HTTP 404`, `HTTP 500` | H T T P status four twenty-nine, four oh four, five hundred |

Hyphenated words without a number, such as `well-known`, are left as written. `e.g.` and `i.e.` are
not dotted names.

### What the golden corpus becomes

Twenty-two of the 31 cases change, to exactly these words.

| Source | Spoken |
|---|---|
| Merge sort runs in O(n log n) time. | Merge sort runs in order n log n time. |
| T(n) = 2T(n/2) + n | T of n equals two T of n over two plus n |
| Multiply an m×n matrix by an n×p matrix. | Multiply an m by n matrix by an n by p matrix. |
| x² + y² = r² | x squared plus y squared equals r squared |
| us-east-1 | us east one |
| charCodeAt(0) | char code at, with index zero |
| Object.prototype.hasOwnProperty | object dot prototype dot has own property |
| await Promise.all(tasks) | await promise dot all, with tasks |
| Run kubectl get pods, then read status.phase. | Run cube control get pods, then read status dot phase. |
| Call parse_source() — it returns Result<T, E>. | Call parse source, it returns Result of T or E. |
| HTTP 429 | H T T P status four twenty-nine |
| TLS 1.3 on port 443 | T L S one point three on port four hundred forty-three |
| A DNS query for example.com returned 192.0.2.1. | A D N S query for example dot com returned one hundred ninety-two dot zero dot two dot one. |
| https://example.com/docs?page=2 | example dot com |
| Result<T, E> | Result of T or E |
| 1..=10 | the inclusive range from one through ten |
| vec![1, 2, 3] | vec macro, with one, two, three |
| SELECT name FROM users WHERE id = 1; | SELECT name FROM users WHERE id equals one; |
| COUNT(*) | COUNT, with star |
| 1.2.3-beta.1 | one point two point three, beta one |
| serde_json 1.0.157 | serde json one point zero point one hundred fifty-seven |
| @types/node ^20.0.0 | at types slash node caret twenty point zero point zero |

Nine stay as they are. Six already read acceptably: the three lexicon cases, "Azure's westeurope
region", the event-loop sentence, and `impl Iterator for Counter`. Three do not:

- `arn:aws:s3:::example-bucket`
- `fn longest<'a>(x: &'a str) -> &'a str`
- `BEGIN ISOLATION LEVEL READ COMMITTED; then COMMIT;`

Whole signatures, SQL statements, and ARNs have no reading a rule can choose well. The author
writes those in `spoken_text`. E3-S3 adds the warning that points them out.

### What moves

| Surface | Class | Effect |
|---|---|---|
| `study-tts lesson compile --urls` | Compatible patch | One optional argument with a default |
| `study-tts-core` API | Source-breaking | `normalize_speech` and `CompileRequest` must be given the language and URL policy. `LexiconError` gains a refusal for a spoken form a rule would change, and `CompileError` one for a block that omission empties |
| Project lexicon `1.0` | Unchanged format, narrower acceptance | Some documents accepted before are refused, as the second decision says |

- **Identities:** the synthesis-key inputs do not move. A recompiled document may carry different
  `spoken_text` and so derive a different key. Lessons on disk are not rewritten.
- **Published schemas and dependencies:** none move.
- **Length:** more text expands, so more blocks can meet §The expansion refusal. Splitting them is
  E3-S4's.
- **Rollback:** revert the change. Compiled lessons stay valid.
- **Tests:** `t2_e3_normalization_is_idempotent` must hold with every rule active, and
  `t3_e3_golden_technical_corpus_matches_approved_output` must hold the words above.
- **The listening review is still owed,** and these rules are what it listens to.

### Approval of Amendment 4

| Role | Decision sought | Status |
|---|---|---|
| Project owner | Accept the five decisions and the spoken wording | Accepted — Ross Todd, 2026-12-17 |
| Contract owner (T-AUTHORING) | Accept that a spoken form a rule would change is refused | Accepted — Ross Todd, 2026-12-17 |
| Contract owner (T-CORE) | Accept the source-breaking API and that no identity input moves | Accepted — Ross Todd, 2026-12-17 |
| Contract owner (T-CLI) | Accept `--urls` and its default | Accepted — Ross Todd, 2026-12-17 |

## Amendment 5 — What building the rules showed

- Status: **Accepted, 2026-12-17**, and effective that day. §Approval of Amendment 5 records each
  role's decision.

The rules live in `crates/study-tts-core/src/english.rs`, which names §Amendment 4 in return.
Building them found one sentence of Amendment 4 that cannot hold, and three details it left out.

| Subject | What Amendment 4 says | Decision |
|---|---|---|
| A bracketed rule over a word the lexicon names | "A rule spanning several words does not fire if the lexicon names any of them" | The lexicon's word is spoken as the lexicon says, and the rule reads around it. With `log` spoken as `logarithm`, `O(n log n)` is "order n logarithm n" |
| A spoken form whose brackets do not close, such as `f(x` | Refused if a generic rule would change it | Refused too in an English lesson, because a sentence that closes the bracket would let a rule change it |
| An expression a rule cannot read in full, or one over 256 bytes | Not stated | Left as written, every word between its brackets included, apart from words the lexicon names |
| `IPv4` and `IPv6` | Split at their capitals, which says "i pv4" | "I P version four" and "I P version six" |

The first row is forced. If the rule held back, the text would become `O(n logarithm n)`, which no
longer holds a word the lexicon names, so a second normalization would read it. That breaks
`t2_e3_normalization_is_idempotent`. The sentence still holds for a number and its unit, and for
`HTTP` and its status code.

None of the four changes a golden case, a published format, or an identity input.

### Approval of Amendment 5

| Role | Decision sought | Status |
|---|---|---|
| Project owner | Accept the four rows | Accepted — Ross Todd, 2026-12-17 |
| Contract owner (T-AUTHORING) | Accept the second refusal | Accepted — Ross Todd, 2026-12-17 |
| Contract owner (T-CORE) | Accept the first row in place of Amendment 4's sentence | Accepted — Ross Todd, 2026-12-17 |

## Amendment 6 — What the review of the rules found

- Status: **Accepted, 2026-12-17**, and effective that day. §Approval of Amendment 6 records each
  role's decision.

Reviewing the rules against real technical prose found readings that changed or lost meaning. Each
row replaces what Amendment 4 says for that source.

| Subject | Before | Decision |
|---|---|---|
| A hyphen before a number: `n-1`, `len-1`, `n-k-1` | "n one", which drops the subtraction | Left as written. Kebab-case is split only with three or more parts, none a single letter, so `us-east-1` is still "us east one" and `UTF-8` is left as written |
| Arithmetic in Big O or a one-letter function: `T(n-1)`, `O(2n)` | "T, with n one"; "O, with 2n" | "T of n minus one"; "order two n" |
| A two-part version after `v`, `^`, or `~`: `v3.10` | "version three point one zero" | "version three point ten". A bare `3.10` may be a decimal, so it keeps "three point one zero" unless the lexicon names it |
| A range with a unit or percent: `1–10 ms`, `10–20%` | "one to ten ms"; left as written | "one to ten milliseconds"; "ten to twenty percent" |
| Academic degrees: `Ph.D.`, `M.Sc.`, `PhD`, and plurals | "ph dot d."; "ph d" | Left as written, as `e.g.` is |

A URL now follows `--urls` wherever it sits: inside code, with an uppercase scheme, or with an
underscore in its host. Before, each was read out in full under every policy, its query and
credentials included. A URL whose host has no readable name, such as an IPv6 address, is "a link"
under `domain` and `describe`.

Two limits remain:

- A subtraction of three or more whole words, such as `total-offset-1`, has the shape of
  `us-east-1` and is read as a name.
- A dotted degree is recognized by shape: parts of at most three letters, each starting with a
  capital, at least one a single letter. A name in code with that shape, such as `Foo.X`, is left
  as written too.

Two golden cases are added, which makes 33. None of the 31 before them moves.

| Source | Spoken |
|---|---|
| T(n) = T(n-1) + 1 | T of n equals T of n minus one plus one |
| Call fetch(https://example.com/docs?page=2) first. | Call fetch, with example dot com first. |

No published format, dependency, or identity input moves.

### Approval of Amendment 6

| Role | Decision sought | Status |
|---|---|---|
| Project owner | Accept the readings and the two limits | Accepted — Ross Todd, 2026-12-17 |
| Contract owner (T-AUTHORING) | Accept that `--urls` reaches every HTTP URL | Accepted — Ross Todd, 2026-12-17 |
| Contract owner (T-CORE) | Accept these rules in place of Amendment 4's | Accepted — Ross Todd, 2026-12-17 |

## Decision for the rule corpus

Made by the project owner on 2026-12-17. It directs the corpus amendment and implements nothing;
the rule itself still needs that amendment's signature.

**A code token is read literally by default.** `charCodeAt(0)` becomes "char code at, with index
zero". The conceptual reading, "get the character's numeric code", states what the function does,
which ADR-0001 §9.2 forbids a compiler from adding, so its author writes it:

- for a whole document, in a `pronounce` entry;
- for one occurrence, in `spoken_text`, which a recompilation does not carry over.

A token needing both readings stays out of the project lexicon, because a document cannot override
a project rule. Lesson `3.1` gains no context field. If both readings often meet in one document,
markup on each occurrence is the next step, as its own interface change.
