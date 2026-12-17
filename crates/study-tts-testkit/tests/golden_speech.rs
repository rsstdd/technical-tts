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

/// Finding drift reports it and leaves the approved file alone.
///
/// The wrong implementation this rejects refreshes the corpus as it compares,
/// so a regression is approved by the run that should have caught it. The
/// corpus is a copy, because the approved one has no drift to find.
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
    let directory = tempfile::TempDir::new().expect("create a workspace");
    let path = directory.path().join("corpus.json");
    fs::write(&path, DRIFTED).expect("write the drifted copy");

    let read = fs::read_to_string(&path).expect("read the drifted copy");
    let review = review_golden_speech(&read).expect("the copy is well formed");

    assert_eq!(
        review.diff,
        "rust: \"a — b\"\n  - \"a dash b\"\n  + \"a, b\"\n\
         rust: \"never approved\"\n  - null\n  + \"never approved\"\n"
    );
    assert_eq!(
        fs::read_to_string(&path).expect("read it again"),
        DRIFTED,
        "a comparison writes nothing"
    );
}

/// A corpus the harness cannot read is refused, not passed as empty.
#[test]
fn t3_e3_a_malformed_golden_corpus_is_refused() {
    for malformed in [
        "{}",
        r#"{"lexicon": {"schema_version": "1.0", "rules": []}, "cases": []}"#,
        r#"{"lexicon": {"schema_version": "1.0", "rules": []}, "cases": {"rust": {}}}"#,
        r#"{"lexicon": {"schema_version": "1.0", "rules": []}, "cases": {"rust": []}}"#,
        r#"{"lexicon": {"schema_version": "1.0", "rules": []}, "cases": {"rust": [{}]}}"#,
        r#"{"lexicon": {"schema_version": "9.0", "rules": []},
            "cases": {"rust": [{"source": "a"}]}}"#,
    ] {
        assert!(review_golden_speech(malformed).is_err(), "{malformed}");
    }
}
