//! Deterministic normalization of source text into the words a voice reads.
//!
//! ADR-0001 §9.3 enumerates what a normalizer handles. This module implements
//! its first two categories — Unicode, and whitespace and punctuation suitable
//! for speech — and the precedence the rest will join: an exact lexicon rule
//! is consulted before any generic one. Numbers, units, acronyms, identifiers,
//! and URLs are **not** handled and pass through as written; their rule table
//! waits on the signature `E3-S2-INTERFACE-CHANGE-001` §Limits describes.
//!
//! # Why normalizing twice equals normalizing once
//!
//! The output is a `spoken_text`, which is a synthesis-key input under
//! ADR-0001 §12.5, so text that moved on a second pass would be a second
//! identity for the same words. Every word of the output is either a lexicon's
//! spoken form, which [`crate::Lexicon::from_json`] refuses when any rule would
//! rewrite it, or a word no rule matched *after* the generic rule ran. A new
//! generic rule keeps the property by being idempotent itself and by running
//! inside [`speak_word`], ahead of that second lookup.

use unicode_normalization::UnicodeNormalization;

use crate::Lexicon;

/// The em dash, which a voice reads as the pause a comma already spells.
const EM_DASH: char = '\u{2014}';

/// Returns `text` as a voice should read it.
///
/// Total: every input has an output, and nothing is dropped that is not
/// whitespace or a dash standing for a pause.
pub fn normalize_speech(text: &str, lexicon: &Lexicon) -> String {
    let words: Vec<String> = normalize_characters(text)
        .split(' ')
        .map(|word| speak_word(word, lexicon))
        .collect();
    words.join(" ")
}

/// Speaks one word: the exact rule if there is one, else the generic rule.
///
/// The lexicon is consulted twice. First on the word as written, so an exact
/// rule wins over the generic one; then on each word the generic rule produced,
/// so a token it uncovered is still spoken the way the project says.
fn speak_word(word: &str, lexicon: &Lexicon) -> String {
    if let Some(spoken) = lexicon.speak(word) {
        return spoken;
    }
    let words: Vec<String> = speak_dashes(word)
        .split(' ')
        .map(|word| lexicon.speak(word).unwrap_or_else(|| word.to_owned()))
        .collect();
    words.join(" ")
}

/// Settles the encoding, whitespace, and quotation marks of `text`.
///
/// NFC and never NFKC: the compatibility forms fold `x²` into `x2`, which
/// changes a technical meaning, and ADR-0001 §9.2 forbids that. Composition
/// runs first because it can itself produce whitespace and punctuation.
pub(crate) fn normalize_characters(text: &str) -> String {
    let mut settled = String::with_capacity(text.len());
    for character in text.nfc() {
        match character {
            '\u{2018}' | '\u{2019}' => settled.push('\''),
            '\u{201c}' | '\u{201d}' => settled.push('"'),
            '\u{2026}' => settled.push_str("..."),
            other => settled.push(other),
        }
    }
    let words: Vec<&str> = settled.split_whitespace().collect();
    // Space around a dash carries nothing the dash does not, so both spellings
    // become the one that `speak_dashes` and a lexicon source see.
    words
        .join(" ")
        .replace(" \u{2014}", "\u{2014}")
        .replace("\u{2014} ", "\u{2014}")
}

/// Replaces each em dash inside a word with the pause it stands for.
///
/// A comma, unless the clause before it already ends in punctuation that
/// pauses. A word that is only dashes is kept, because removing it could leave
/// a segment with nothing to speak.
fn speak_dashes(word: &str) -> String {
    let mut spoken = String::with_capacity(word.len());
    for clause in word.split(EM_DASH).filter(|clause| !clause.is_empty()) {
        if !spoken.is_empty() {
            if !spoken.ends_with(['.', ',', ';', ':', '!', '?']) {
                spoken.push(',');
            }
            spoken.push(' ');
        }
        spoken.push_str(clause);
    }
    if spoken.is_empty() {
        word.to_owned()
    } else {
        spoken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a lexicon from `(source, spoken)` pairs, if they are usable.
    fn lexicon(rules: &[(&str, &str)]) -> Option<Lexicon> {
        let rules: Vec<_> = rules
            .iter()
            .map(|(source, spoken)| serde_json::json!({"source": source, "spoken": spoken}))
            .collect();
        let document = serde_json::json!({"schema_version": "1.0", "rules": rules});
        Lexicon::from_json(document.to_string().as_bytes()).ok()
    }

    /// An exact rule beats the generic rule that would rewrite its token.
    ///
    /// The first assertion is what makes the second mean anything: without a
    /// generic rule acting on the same token there is no precedence to prove.
    /// The wrong implementation this rejects runs the generic rule first, so
    /// the exact token no longer exists by the time the lexicon is consulted.
    #[test]
    fn t1_e3_exact_lexicon_rule_wins_over_generic_rule() {
        const TEXT: &str = "A cost\u{2014}benefit table.";
        let exact = lexicon(&[("cost\u{2014}benefit", "cost benefit")]).expect("a usable rule");

        assert_eq!(
            normalize_speech(TEXT, &Lexicon::default()),
            "A cost, benefit table.",
            "the generic rule acts on this token"
        );
        assert_eq!(
            normalize_speech(TEXT, &exact),
            "A cost benefit table.",
            "the exact rule wins"
        );
    }

    /// A rule that speaks its token as written keeps it from generic rules.
    ///
    /// `E3-S2-INTERFACE-CHANGE-001` §The lexicon format. The wrong
    /// implementation this rejects runs the generic rule over the spoken form
    /// while loading it, so the shield is rewritten before it is ever used.
    #[test]
    fn t1_e3_a_rule_speaking_its_token_as_written_shields_it() {
        const TOKEN: &str = "cost\u{2014}benefit";
        let shield = lexicon(&[(TOKEN, TOKEN)]).expect("a usable rule");

        let spoken = normalize_speech("A (cost \u{2014} benefit) table.", &shield);

        assert_eq!(spoken, "A (cost\u{2014}benefit) table.");
        assert_eq!(normalize_speech(&spoken, &shield), spoken);
    }

    /// Characters settle on one spelling, read against ADR-0001 §9.3's first
    /// two categories.
    ///
    /// The `ﬁ` and `²` rows are the compatibility characters NFKC would fold:
    /// `E3-S2-INTERFACE-CHANGE-001` forbids that, because it changes meaning.
    #[test]
    fn t1_e3_unicode_whitespace_and_punctuation_are_made_speakable() {
        const CASES: [(&str, &str); 14] = [
            ("cafe\u{301}", "caf\u{e9}"),
            ("\u{fb01}le x\u{b2}", "\u{fb01}le x\u{b2}"),
            (" a \t\r\n b\u{a0}c ", "a b c"),
            ("\u{201c}it\u{2019}s\u{201d}", "\"it's\""),
            ("wait\u{2026}", "wait..."),
            ("cost \u{2014} benefit", "cost, benefit"),
            ("cost\u{2014}benefit", "cost, benefit"),
            ("Done.\u{2014}Next", "Done. Next"),
            ("\u{2014}Knuth", "Knuth"),
            ("trailing\u{2014}", "trailing"),
            ("\u{2014}", "\u{2014}"),
            ("1\u{2013}2", "1\u{2013}2"),
            ("HTTP 429 --flag", "HTTP 429 --flag"),
            ("", ""),
        ];

        for (text, expected) in CASES {
            assert_eq!(
                normalize_speech(text, &Lexicon::default()),
                expected,
                "text {text:?}"
            );
        }
    }

    /// A token the generic rule uncovers still reaches its exact rule.
    #[test]
    fn t1_e3_a_token_beside_a_dash_still_reaches_its_lexicon_rule() {
        let exact = lexicon(&[("kubectl", "cube control")]).expect("a usable rule");

        assert_eq!(
            normalize_speech("Use kubectl \u{2014} always.", &exact),
            "Use cube control, always."
        );
    }

    /// Normalizing normalized text changes nothing, for any usable lexicon.
    ///
    /// Both the text and the lexicon are generated, because a fixed lexicon of
    /// well-behaved rules would prove the property only for itself. The seed is
    /// fixed, so a failure is reproducible.
    #[test]
    fn t2_e3_normalization_is_idempotent() {
        const SEED: u64 = 0x5EED_E352;
        const DOCUMENTS: usize = 20_000;
        /// What a rule may name, with ADR-0001 §9.3's examples among them.
        const TOKENS: [&str; 10] = [
            "a",
            "C",
            "e",
            "e.g",
            "HTTP",
            "429",
            "=",
            "charCodeAt(0)",
            "1..=10",
            "Result<T, E>",
        ];
        /// What can touch a token: wrappers, dashes, whitespace, and marks that
        /// compose with the character before them.
        const MARKS: [&str; 20] = [
            " ", " ", " ", " ", "\t", "\u{a0}", "\u{2002}", "\u{2014}", "\u{2014}", "\u{2013}",
            "\u{2026}", "\u{201c}", "\u{2019}", "(", ")", "'", ".", ",", "\u{301}", "\u{338}",
        ];

        let mut state = SEED;
        let mut next = move |bound: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(state >> 33).unwrap_or(0) % bound
        };
        let mut compose = |tokens: usize, marks: usize| -> String {
            let mut text = String::new();
            for _ in 0..=next(tokens) {
                text.push_str(TOKENS[next(TOKENS.len())]);
                for _ in 0..next(marks) {
                    text.push_str(MARKS[next(MARKS.len())]);
                }
            }
            text
        };

        let (mut lexicons, mut generic_acted, mut exact_acted) = (0, 0, 0);
        for document in 0..DOCUMENTS {
            let mut rules = [
                (compose(2, 2), compose(3, 3)),
                (compose(1, 2), compose(3, 3)),
            ];
            // A rule that speaks its token as written, which two independent
            // draws would almost never produce.
            if document % 4 == 0 {
                rules[0].1 = rules[0].0.clone();
            }
            let text = compose(8, 4);
            let generated = lexicon(&rules.each_ref().map(|(a, b)| (a.as_str(), b.as_str())));
            lexicons += usize::from(generated.is_some());
            let exact = generated.unwrap_or_default();

            let once = normalize_speech(&text, &exact);

            assert_eq!(
                normalize_speech(&once, &exact),
                once,
                "document {document} (seed {SEED:#x}): text {text:?}, rules {rules:?}"
            );
            let without_rules = normalize_speech(&text, &Lexicon::default());
            generic_acted += usize::from(without_rules != text);
            exact_acted += usize::from(once != without_rules);
        }

        // Without this an identity function passes.
        assert!(
            lexicons > 500 && generic_acted > 500 && exact_acted > 500,
            "the generator must reach every path: {lexicons} usable lexicons, \
             {generic_acted} texts the generic rules changed, {exact_acted} the lexicon changed"
        );
    }
}
