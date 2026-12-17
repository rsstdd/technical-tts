//! The golden technical-speech corpus, compared and never written.

use std::fs;

use study_tts_testkit::{GOLDEN_SPEECH_PATH, review_golden_speech};

/// ADR-0001 §17.5's nine subjects, in the order their keys sort.
const SUBJECTS: [&str; 9] = [
    "algorithms",
    "ambiguous_acronyms",
    "cloud_identifiers",
    "javascript",
    "mixed_prose_and_code",
    "networking",
    "rust",
    "sql",
    "versions_and_packages",
];

/// The normalizer still says what a person approved, for every subject.
#[test]
fn t3_e3_golden_technical_corpus_matches_approved_output() {
    let corpus = fs::read_to_string(GOLDEN_SPEECH_PATH).expect("the corpus is readable");

    let review = review_golden_speech(&corpus).expect("the corpus is well formed");

    assert_eq!(review.subjects, SUBJECTS, "ADR-0001 §17.5 lists nine");
    assert!(
        review.current == corpus,
        "speech differs from the approved corpus; review it with `cargo run --package \
         study-tts-testkit --example golden-speech`, and approve it there if it is right\n{}",
        review.diff
    );
}

/// Finding drift reports it and leaves the approved corpus alone.
///
/// The wrong implementation this rejects refreshes the corpus as it compares,
/// so a regression is approved by the run that should have caught it. The
/// comparison is given drifted text and no path, so the approved corpus is the
/// only file it could write, and is the one checked.
#[test]
fn t3_e3_ordinary_test_run_never_rewrites_golden_output() {
    const DRIFTED: &str = r#"{
        "lexicon": {"schema_version": "1.0", "rules": []},
        "cases": {"rust": [
            {"source": "a — b", "spoken": "a dash b"},
            {"source": "unchanged", "spoken": "unchanged"},
            {"source": "never approved"}
        ]}
    }"#;
    let approved = fs::read(GOLDEN_SPEECH_PATH).expect("the corpus is readable");

    let review = review_golden_speech(DRIFTED).expect("the text is well formed");

    assert_eq!(
        review.diff,
        "rust: \"a — b\"\n  - \"a dash b\"\n  + \"a, b\"\n\
         rust: \"never approved\"\n  - null\n  + \"never approved\"\n"
    );
    assert!(
        fs::read(GOLDEN_SPEECH_PATH).expect("the corpus is still readable") == approved,
        "a comparison rewrote the approved corpus; restore it from Git"
    );
}

/// A corpus the harness cannot read is refused for what is wrong with it.
#[test]
fn t3_e3_a_malformed_golden_corpus_is_refused() {
    const CASES: [(&str, &str); 6] = [
        ("{}", "lexicon is not a valid lexicon document"),
        (
            r#"{"lexicon": {"schema_version": "9.0", "rules": []}}"#,
            "lexicon schema version is unusable",
        ),
        (
            r#"{"lexicon": {"schema_version": "1.0", "rules": []}, "cases": []}"#,
            "the corpus needs a `cases` object",
        ),
        (
            r#"{"lexicon": {"schema_version": "1.0", "rules": []}, "cases": {"rust": {}}}"#,
            "subject `rust` needs a list of cases",
        ),
        (
            r#"{"lexicon": {"schema_version": "1.0", "rules": []}, "cases": {"rust": []}}"#,
            "subject `rust` needs a list of cases",
        ),
        (
            r#"{"lexicon": {"schema_version": "1.0", "rules": []}, "cases": {"rust": [{}]}}"#,
            "a case under `rust` needs a `source`",
        ),
    ];

    for (malformed, expected) in CASES {
        let refusal = review_golden_speech(malformed).expect_err("the corpus is malformed");
        assert!(
            refusal.to_string().starts_with(expected),
            "{malformed} gave: {refusal}"
        );
    }
}
