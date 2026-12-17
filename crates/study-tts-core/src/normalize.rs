//! Deterministic normalization of source text into the words a voice reads.
//!
//! ADR-0001 §9.3 enumerates what a normalizer handles. This module settles
//! Unicode, whitespace, and punctuation in any language, gives an exact lexicon
//! rule its precedence over every generic one, and hands what is left to
//! [`crate::english`] when the lesson is in English.
//!
//! # Why normalizing twice equals normalizing once
//!
//! The output is a `spoken_text`, which is a synthesis-key input under
//! ADR-0001 §12.5, so text that moved on a second pass would be a second
//! identity for the same words. Every word of the output is a lexicon's spoken
//! form, which [`SpeechRules::new`] refuses when any rule would change it, or
//! the output of a generic rule, which leaves nothing for a rule to match.

use unicode_normalization::UnicodeNormalization;

use crate::{
    LanguageTag, Lexicon, LexiconError, UrlPolicy,
    english::{English, PAUSES, brackets_balance},
};

/// The em dash, which a voice reads as the pause a comma already spells.
const EM_DASH: char = '\u{2014}';

/// Everything that decides how text is spoken, checked to be stable.
#[derive(Clone, Debug)]
pub struct SpeechRules {
    lexicon: Lexicon,
    urls: UrlPolicy,
    /// Whether the generic rules apply. Each of them writes English words.
    english: bool,
}

impl SpeechRules {
    /// Combines a lexicon with the generic rules `language` allows.
    ///
    /// `urls` has no effect outside English, where no generic rule runs.
    ///
    /// # Errors
    ///
    /// [`LexiconError::GenericallyRewrittenForm`] when a generic rule would
    /// change a spoken form the lexicon holds. Speaking it anyway would make
    /// the result depend on how often the text was normalized, and exempting it
    /// would do the same.
    pub fn new(lexicon: Lexicon, language: &str, urls: UrlPolicy) -> Result<Self, LexiconError> {
        let english = language
            .parse::<LanguageTag>()
            .is_ok_and(|tag| tag.primary() == "en");
        let rules = Self {
            lexicon,
            urls,
            english,
        };
        for (location, spoken) in rules.lexicon.spoken_forms() {
            let unshielded = spoken
                .split(' ')
                .filter(|word| rules.lexicon.speak(word).is_none());
            let changed = normalize_speech(spoken, &rules) != spoken
                || (rules.english && !brackets_balance(unshielded));
            if changed {
                return Err(LexiconError::GenericallyRewrittenForm { rule: location });
            }
        }
        Ok(rules)
    }
}

/// Returns `text` as a voice should read it.
///
/// Total: every input has an output. Nothing is dropped that is not whitespace,
/// a dash standing for a pause, or a URL under [`UrlPolicy::Omit`].
pub fn normalize_speech(text: &str, rules: &SpeechRules) -> String {
    let settled = settle_dashes(&normalize_characters(text), &rules.lexicon);
    if rules.english {
        let english = English {
            lexicon: &rules.lexicon,
            urls: rules.urls,
        };
        return english.speak(&settled);
    }
    let words: Vec<String> = settled
        .split(' ')
        .map(|word| rules.lexicon.speak(word).unwrap_or_else(|| word.to_owned()))
        .collect();
    words.join(" ")
}

/// Replaces em dashes with pauses in every word `lexicon` does not name.
pub(crate) fn settle_dashes(text: &str, lexicon: &Lexicon) -> String {
    let words: Vec<String> = text
        .split(' ')
        .map(|word| match lexicon.speak(word) {
            Some(_) => word.to_owned(),
            None => speak_dashes(word),
        })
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
            if !spoken.ends_with(PAUSES) {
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

    /// The rules of an English lesson, if its lexicon is usable.
    fn english(rules: &[(&str, &str)]) -> Option<SpeechRules> {
        SpeechRules::new(lexicon(rules)?, "en", UrlPolicy::Domain).ok()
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
        let exact = english(&[("cost\u{2014}benefit", "cost benefit")]).expect("a usable rule");

        assert_eq!(
            normalize_speech(TEXT, &english(&[]).expect("no rules")),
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
        let shield = english(&[(TOKEN, TOKEN)]).expect("a usable rule");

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

        // Not English, so that only the rules every language shares apply.
        let generic = SpeechRules::new(Lexicon::default(), "fr", UrlPolicy::Domain)
            .expect("an empty lexicon is stable");
        for (text, expected) in CASES {
            assert_eq!(normalize_speech(text, &generic), expected, "text {text:?}");
        }
    }

    /// A token the generic rule uncovers still reaches its exact rule.
    #[test]
    fn t1_e3_a_token_beside_a_dash_still_reaches_its_lexicon_rule() {
        let exact = english(&[("kubectl", "cube control")]).expect("a usable rule");

        assert_eq!(
            normalize_speech("Use kubectl \u{2014} always.", &exact),
            "Use cube control, always."
        );
    }

    /// A spoken form that a generic rule would change is refused by location.
    ///
    /// `E3-S2-INTERFACE-CHANGE-001` §Amendment 4, second decision. The last
    /// two are kept: a shield protects a token inside another rule's form, and
    /// a dash is tidied rather than refused.
    #[test]
    fn t1_e3_a_spoken_form_a_generic_rule_would_change_is_refused() {
        let refusal = |rules: &[(&str, &str)], language: &str| {
            let exact = lexicon(rules).expect("the lexicon alone is usable");
            SpeechRules::new(exact, language, UrlPolicy::Domain).err()
        };
        for spoken in ["HTTP style", "port 80", "f(x)", "open f(x"] {
            assert_eq!(
                refusal(&[("other", "words"), ("REST", spoken)], "en-US"),
                Some(LexiconError::GenericallyRewrittenForm {
                    rule: crate::RuleLocation::Lexicon(1)
                }),
                "spoken {spoken:?}"
            );
            assert_eq!(refusal(&[("REST", spoken)], "fr"), None, "{spoken:?}");
        }
        assert_eq!(
            refusal(&[("HTTP", "HTTP"), ("REST", "HTTP style")], "en"),
            None
        );
        assert_eq!(refusal(&[("REST", "rest \u{2014} style")], "en"), None);
    }

    /// A rule whose spoken form calls its own token is refused, not expanded.
    ///
    /// The wrong implementation this rejects overflows the stack.
    #[test]
    fn t1_e3_a_rule_that_calls_itself_is_refused() {
        let recursive = lexicon(&[("T", "f(T)")]).expect("the lexicon alone is usable");

        assert_eq!(
            SpeechRules::new(recursive, "en", UrlPolicy::Domain).err(),
            Some(LexiconError::GenericallyRewrittenForm {
                rule: crate::RuleLocation::Lexicon(0)
            })
        );
    }

    /// A word the lexicon names is found once the URL stuck to it is gone.
    ///
    /// Inside `a[0 … 1]`, which no rule reads, nothing later would find it.
    #[test]
    fn t1_e3_a_word_freed_from_a_url_still_reaches_its_lexicon_rule() {
        let rules = lexicon(&[("kubectl", "cube control")])
            .and_then(|exact| SpeechRules::new(exact, "en", UrlPolicy::Omit).ok())
            .expect("a usable rule");

        assert_eq!(
            normalize_speech("a[0 kubectl,https://a.io/x 1]", &rules),
            "a[0 cube control, 1]"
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
        const DOCUMENTS: usize = 8_000;
        /// What a rule may name, with ADR-0001 §9.3's examples among them.
        const TOKENS: [&str; 46] = [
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
            "one",
            "log",
            "T",
            "URLs",
            "-1",
            "1,000",
            "1995",
            "2026-12-17",
            "1.2.3-beta.1",
            "192.0.2.1",
            "v",
            "^",
            "ms",
            "5%",
            "x\u{b2}",
            "m\u{d7}n",
            "O(n",
            "2T(n/2)",
            "f(a,",
            "f(",
            "std::fs",
            "serde_json",
            "us-east-1",
            "parseHTTP",
            "IPv4",
            "f(n-1",
            "n-k-1",
            "O(2n)",
            "v3.10",
            "1\u{2013}10",
            "x=HTTPS://a_b.io/c)",
            "vec![1,",
            "<",
            "@types/node",
            "https://a.io/b?c",
            "Map<K,",
        ];
        /// What can touch a token: wrappers, dashes, whitespace, and marks that
        /// compose with the character before them.
        const MARKS: [&str; 24] = [
            " ", " ", " ", " ", "\t", "\u{a0}", "\u{2002}", "\u{2014}", "\u{2014}", "\u{2013}",
            "\u{2026}", "\u{201c}", "\u{2019}", "(", ")", "'", ".", ",", "\u{301}", "\u{338}", "]",
            ">", "-", "_",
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
            // Most composed forms are refused for what a generic rule would
            // change, so some rules are written the way an author must.
            if document % 2 == 0 {
                rules[1] = (
                    TOKENS[document / 2 % TOKENS.len()].to_owned(),
                    "plain words".to_owned(),
                );
            }
            // A rule that speaks its token as written, which two independent
            // draws would almost never produce.
            if document % 4 == 0 {
                rules[0].1 = rules[0].0.clone();
            }
            let mut text = compose(8, 4);
            if document % 2 == 0 {
                text.push(' ');
                text.push_str(&rules[1].0);
            }
            let urls = [UrlPolicy::Domain, UrlPolicy::Describe, UrlPolicy::Omit][document % 3];
            let generated = lexicon(&rules.each_ref().map(|(a, b)| (a.as_str(), b.as_str())))
                .and_then(|lexicon| SpeechRules::new(lexicon, "en", urls).ok());
            lexicons += usize::from(generated.is_some());
            let generic = SpeechRules::new(Lexicon::default(), "en", urls)
                .expect("an empty lexicon is stable");
            let exact = generated.unwrap_or_else(|| generic.clone());

            let once = normalize_speech(&text, &exact);

            assert_eq!(
                normalize_speech(&once, &exact),
                once,
                "document {document} (seed {SEED:#x}): text {text:?}, rules {rules:?}"
            );
            let without_rules = normalize_speech(&text, &generic);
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
