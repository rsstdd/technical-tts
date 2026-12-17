//! Compares the normalizer with the golden technical-speech corpus.
//!
//! ADR-0001 §17.5: "Golden updates use an explicit review command and readable
//! diff. Ordinary tests never rewrite expected output." Nothing here writes a
//! file. `examples/golden-speech.rs` holds the only write, and no test runs it.
//!
//! `E3-S2-INTERFACE-CHANGE-001` §Amendment 3 records the corpus and the command
//! and names this module in return.

use std::error::Error;

use serde_json::Value;
use study_tts_core::{Lexicon, SpeechRules, UrlPolicy, normalize_speech};

/// Where the approved corpus lives.
///
/// Outside `fixtures/`, whose files each pin a digest in
/// `docs/testing/TEST-DATA-MANIFEST.md`: every approval would move that too.
pub const GOLDEN_SPEECH_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../study-tts-core/tests/golden/technical-speech.json"
);

/// What the normalizer says now, against what the corpus approved.
#[derive(Debug)]
pub struct GoldenSpeechReview {
    /// The subjects the corpus holds cases for, sorted.
    pub subjects: Vec<String>,
    /// Each case whose speech changed, with both spoken forms.
    pub diff: String,
    /// The corpus as approving this build's speech would write it.
    pub current: String,
}

/// Speaks every case in `corpus` and reports what differs from its approval.
///
/// A case with no `spoken` yet is reported as `null`, so an author adds one by
/// writing only its `source`.
///
/// # Errors
///
/// When `corpus` is not JSON, its lexicon is refused, or a subject or case is
/// missing what it needs. An empty subject is refused, because it would pass
/// while checking nothing.
pub fn review_golden_speech(corpus: &str) -> Result<GoldenSpeechReview, Box<dyn Error>> {
    let mut document: Value = serde_json::from_str(corpus)?;
    let lexicon = Lexicon::from_json(document["lexicon"].to_string().as_bytes())?;
    let rules = SpeechRules::new(lexicon, "en", UrlPolicy::Domain)?;
    let cases = document["cases"]
        .as_object_mut()
        .ok_or("the corpus needs a `cases` object")?;

    let mut diff = String::new();
    for (subject, cases) in cases.iter_mut() {
        let cases = cases
            .as_array_mut()
            .filter(|cases| !cases.is_empty())
            .ok_or_else(|| format!("subject `{subject}` needs a list of cases"))?;
        for case in cases {
            let source = case["source"]
                .as_str()
                .ok_or_else(|| format!("a case under `{subject}` needs a `source`"))?
                .to_owned();
            let spoken = Value::from(normalize_speech(&source, &rules));
            if case["spoken"] != spoken {
                diff.push_str(&format!(
                    "{subject}: \"{source}\"\n  - {}\n  + {spoken}\n",
                    case["spoken"]
                ));
                case["spoken"] = spoken;
            }
        }
    }

    Ok(GoldenSpeechReview {
        subjects: cases.keys().cloned().collect(),
        diff,
        current: serde_json::to_string_pretty(&document)? + "\n",
    })
}
