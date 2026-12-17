//! The project lexicon: exact tokens and how each one is spoken.
//!
//! ADR-0001 §9.3: "The lexicon wins over generic rules. Conflicting exact rules
//! fail validation rather than choosing silently." This module owns the
//! document, its refusals, and the lookup; [`crate::normalize_speech`] owns
//! when the lookup runs relative to the generic rules.
//!
//! A rule names one whitespace-free token. It matches a whole word, after
//! setting aside the punctuation a sentence wraps around one, and never part
//! of a word: a rule for `C` must not rewrite `C++`.
//!
//! `E3-S2-INTERFACE-CHANGE-001` §The lexicon format records the document and
//! names this module in return.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::{
    SchemaVersion, SchemaVersionError,
    normalize::{normalize_characters, settle_dashes},
    schema::check_declared_version,
};

/// Layout version this build reads for a lexicon document.
pub const LEXICON_SCHEMA_VERSION: SchemaVersion = SchemaVersion::new(1, 0);

/// Largest lexicon document accepted, in UTF-8 bytes.
///
/// Mirrors `docs/architecture/WALKING-SKELETON.md` §Provisional resource
/// ceilings, which names this constant in return.
pub const MAX_LEXICON_JSON_BYTES: usize = 1024 * 1024;

/// Longest spoken form one rule may carry, in UTF-8 bytes.
///
/// A short token repeated through a source block multiplies this, so it bounds
/// what normalization may allocate before the segment limit is checked.
/// Mirrored in the same table as [`MAX_LEXICON_JSON_BYTES`].
pub(crate) const MAX_SPOKEN_FORM_BYTES: usize = 1024;

/// Punctuation a sentence may put in front of a token.
pub(crate) const OPENING: [char; 5] = ['(', '[', '{', '"', '\''];

/// Punctuation a sentence may put after a token.
pub(crate) const CLOSING: [char; 11] = [')', ']', '}', '"', '\'', '.', ',', ';', ':', '!', '?'];

/// A lexicon document as it is written on disk and before validation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct LexiconDocument {
    /// Required here and judged by [`check_declared_version`] before the parse.
    #[serde(rename = "schema_version")]
    _schema_version: SchemaVersion,
    /// A list rather than an object, so a repeated token survives the parse
    /// and can be refused.
    rules: Vec<LexiconRule>,
}

/// One exact token and its spoken form, as authored.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct LexiconRule {
    source: String,
    spoken: String,
}

/// Where an author finds one rule, without being shown its text.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RuleLocation {
    /// A zero-based position in the lexicon document's `rules`.
    #[error("lexicon rule /rules/{0}")]
    Lexicon(usize),
    /// One entry of a `pronounce` block in the source document.
    ///
    /// Counted over the block's non-blank lines, from one.
    #[error("entry {entry} of the pronounce block at byte {offset}")]
    Directive {
        /// Where the block starts in the source document.
        offset: usize,
        /// Which entry of the block.
        entry: usize,
    },
}

/// A validated set of exact spoken forms, empty by default.
#[derive(Clone, Debug, Default)]
pub struct Lexicon {
    /// Every rule by its source token, already character-normalized.
    rules: BTreeMap<String, SpokenRule>,
}

/// One validated spoken form, and where its author wrote it.
#[derive(Clone, Debug)]
struct SpokenRule {
    spoken: String,
    location: RuleLocation,
}

/// Why a lexicon document was refused.
///
/// Rules are located by a [`RuleLocation`] and never quoted, for the reason
/// [`crate::CompileError`] gives. The remedy owner for every variant is the
/// author of the document that location names.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum LexiconError {
    /// The input exceeds the envelope within which parsing is allowed.
    #[error(
        "lexicon JSON exceeds the provisional {max_bytes}-byte limit; its author must shorten it"
    )]
    JsonTooLarge {
        /// Largest lexicon document this build accepts.
        max_bytes: usize,
    },
    /// The bytes are not JSON, or not the shape this version declares.
    ///
    /// The position alone, because `serde_json`'s own message quotes the value
    /// it refused.
    #[error(
        "lexicon is not a valid lexicon document at line {line}, column {column}; its author must \
         write `schema_version` and `rules`, each rule holding only `source` and `spoken`"
    )]
    InvalidJson {
        /// One-based line of the refusal.
        line: usize,
        /// One-based column of the refusal.
        column: usize,
    },
    /// This build does not know that version and will not guess.
    #[error("lexicon schema version is unusable: {0}")]
    UnsupportedSchema(#[from] SchemaVersionError),
    /// The source is not one token the lookup could ever match.
    #[error(
        "{rule} has an unusable source; its author must write one token with \
         no whitespace, no opening bracket or quote, and more than punctuation"
    )]
    InvalidSource {
        /// Where to find the rule.
        rule: RuleLocation,
    },
    /// The spoken form holds nothing a voice could read.
    #[error(
        "{rule} has a spoken form with no letter or digit; its author must \
         write the words to speak"
    )]
    UnspeakableForm {
        /// Where to find the rule.
        rule: RuleLocation,
    },
    /// The spoken form exceeds its fixed ceiling.
    #[error(
        "{rule} has a {bytes}-byte spoken form, exceeding the provisional \
         {max_bytes}-byte limit; its author must shorten it"
    )]
    SpokenFormTooLong {
        /// Where to find the rule.
        rule: RuleLocation,
        /// UTF-8 bytes the spoken form holds.
        bytes: usize,
        /// Largest accepted spoken form.
        max_bytes: usize,
    },
    /// Two rules name one token, so which applies would be a silent choice.
    #[error(
        "{first} and {second} name the same source token; ADR-0001 \
         §9.3 refuses conflicting exact rules, so the author must leave one"
    )]
    ConflictingRules {
        /// Where to find the earlier rule.
        first: RuleLocation,
        /// Where to find the rule that repeats it.
        second: RuleLocation,
    },
    /// A spoken form holds a token another rule, or its own, would rewrite.
    ///
    /// Normalizing already normalized text would then change it again, and a
    /// lesson's `spoken_text` would depend on how many times it was compiled.
    #[error(
        "{rule} has a spoken form that {rewritten_by} would \
         rewrite, so normalizing twice would not match normalizing once; the author must spell \
         the spoken form without that rule's source token"
    )]
    RewrittenSpokenForm {
        /// Where to find the rule whose spoken form is unstable.
        rule: RuleLocation,
        /// Where to find the rule that would rewrite it.
        rewritten_by: RuleLocation,
    },
    /// A spoken form holds something a generic speech rule would change.
    #[error(
        "{rule} has a spoken form that the English speech rules would change, so normalizing \
         twice would not match normalizing once; its author must write it out in words"
    )]
    GenericallyRewrittenForm {
        /// Where to find the rule whose spoken form is unstable.
        rule: RuleLocation,
    },
}

impl Lexicon {
    /// Parses and validates one lexicon document.
    ///
    /// # Errors
    ///
    /// [`LexiconError::JsonTooLarge`] past [`MAX_LEXICON_JSON_BYTES`],
    /// [`LexiconError::UnsupportedSchema`] for a version this build does not
    /// read, [`LexiconError::InvalidJson`] for any other shape,
    /// [`LexiconError::InvalidSource`], [`LexiconError::UnspeakableForm`], and
    /// [`LexiconError::SpokenFormTooLong`] for one unusable rule,
    /// [`LexiconError::ConflictingRules`] when two rules name one token, and
    /// [`LexiconError::RewrittenSpokenForm`] when a spoken form is not stable
    /// under the lexicon's own rules.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use study_tts_core::{Lexicon, SpeechRules, UrlPolicy, normalize_speech};
    ///
    /// let lexicon = Lexicon::from_json(
    ///     br#"{"schema_version": "1.0",
    ///          "rules": [{"source": "kubectl", "spoken": "cube control"}]}"#,
    /// )?;
    /// let rules = SpeechRules::new(lexicon, "en", UrlPolicy::Domain)?;
    ///
    /// assert_eq!(
    ///     normalize_speech("Run (kubectl).", &rules),
    ///     "Run (cube control)."
    /// );
    /// # Ok::<(), study_tts_core::LexiconError>(())
    /// ```
    pub fn from_json(bytes: &[u8]) -> Result<Self, LexiconError> {
        if bytes.len() > MAX_LEXICON_JSON_BYTES {
            return Err(LexiconError::JsonTooLarge {
                max_bytes: MAX_LEXICON_JSON_BYTES,
            });
        }
        check_declared_version(bytes, LEXICON_SCHEMA_VERSION)?;
        let document: LexiconDocument =
            serde_json::from_slice(bytes).map_err(|error| LexiconError::InvalidJson {
                line: error.line(),
                column: error.column(),
            })?;

        let mut lexicon = Self::default();
        for (rule, LexiconRule { source, spoken }) in document.rules.iter().enumerate() {
            lexicon.add(RuleLocation::Lexicon(rule), source, spoken)?;
        }
        lexicon.settle()?;
        Ok(lexicon)
    }

    /// Adds one exact rule.
    ///
    /// The caller runs [`Self::settle`] once every rule is in,
    /// because a later rule can rewrite an earlier one's spoken form.
    pub(crate) fn add(
        &mut self,
        location: RuleLocation,
        source: &str,
        spoken: &str,
    ) -> Result<(), LexiconError> {
        // Normalized before it is compared or stored: text is normalized
        // before the lookup, so any other spelling could never match.
        let source = normalize_characters(source);
        if bare_token(&source).is_empty() || source.starts_with(OPENING) || source.contains(' ') {
            return Err(LexiconError::InvalidSource { rule: location });
        }
        if let Some(first) = self.rules.get(&source) {
            return Err(LexiconError::ConflictingRules {
                first: first.location,
                second: location,
            });
        }
        let spoken = speakable_form(location, spoken)?;
        self.rules.insert(source, SpokenRule { spoken, location });
        Ok(())
    }

    /// Settles dashes in every spoken form, then refuses an unstable one.
    ///
    /// Dashes wait until every rule is known, because a token shielded by one
    /// rule is kept inside another's spoken form.
    pub(crate) fn settle(&mut self) -> Result<(), LexiconError> {
        let settled: Vec<(String, String)> = self
            .rules
            .iter()
            .map(|(source, rule)| (source.clone(), settle_dashes(&rule.spoken, self)))
            .collect();
        for (source, spoken) in settled {
            if let Some(rule) = self.rules.get_mut(&source) {
                rule.spoken = spoken;
            }
        }
        self.refuse_rewritten_forms()
    }

    /// Every spoken form, with where its author wrote it.
    pub(crate) fn spoken_forms(&self) -> impl Iterator<Item = (RuleLocation, &str)> {
        self.rules
            .values()
            .map(|rule| (rule.location, rule.spoken.as_str()))
    }

    /// Refuses a spoken form holding a word that some rule would rewrite.
    ///
    /// Words are compared without their punctuation, because the sentence
    /// around a replaced token adds its own: a spoken `e.g` before a full stop
    /// becomes the token `e.g.`. A rule that speaks its token as written
    /// rewrites nothing, so it is exempt, which is how an author keeps a token
    /// from a generic rule.
    fn refuse_rewritten_forms(&self) -> Result<(), LexiconError> {
        let rewriting: BTreeMap<&str, RuleLocation> = self
            .rules
            .iter()
            .filter(|(source, rule)| **source != rule.spoken)
            .map(|(source, rule)| (bare_token(source), rule.location))
            .collect();
        for rule in self.rules.values() {
            for word in rule.spoken.split(' ') {
                if let Some(&rewritten_by) = rewriting.get(bare_token(word)) {
                    return Err(LexiconError::RewrittenSpokenForm {
                        rule: rule.location,
                        rewritten_by,
                    });
                }
            }
        }
        Ok(())
    }

    /// The word with its token replaced, or `None` when no rule names it.
    ///
    /// Closing punctuation is set aside one character at a time, longest token
    /// first, because some of it may belong to the token: `charCodeAt(0)).`
    /// holds a rule for `charCodeAt(0)`, and `e.g.,` one for `e.g.`.
    pub(crate) fn speak(&self, word: &str) -> Option<String> {
        let unopened = word.trim_start_matches(OPENING);
        let opening = &word[..word.len() - unopened.len()];
        let mut token = unopened;
        loop {
            if let Some(SpokenRule { spoken, .. }) = self.rules.get(token) {
                let closing = &unopened[token.len()..];
                return Some(format!("{opening}{spoken}{closing}"));
            }
            token = token.strip_suffix(CLOSING)?;
        }
    }
}

/// The word without any punctuation a sentence could have put around it.
fn bare_token(word: &str) -> &str {
    word.trim_start_matches(OPENING).trim_end_matches(CLOSING)
}

/// Settles the characters of one spoken form and refuses one no voice could
/// read.
fn speakable_form(rule: RuleLocation, spoken: &str) -> Result<String, LexiconError> {
    let spoken = normalize_characters(spoken);
    if !spoken.contains(char::is_alphanumeric) {
        return Err(LexiconError::UnspeakableForm { rule });
    }
    if spoken.len() > MAX_SPOKEN_FORM_BYTES {
        return Err(LexiconError::SpokenFormTooLong {
            rule,
            bytes: spoken.len(),
            max_bytes: MAX_SPOKEN_FORM_BYTES,
        });
    }
    Ok(spoken)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a document from `(source, spoken)` pairs.
    fn document(rules: &[(&str, &str)]) -> Vec<u8> {
        let rules: Vec<_> = rules
            .iter()
            .map(|(source, spoken)| serde_json::json!({"source": source, "spoken": spoken}))
            .collect();
        serde_json::to_vec(&serde_json::json!({"schema_version": "1.0", "rules": rules}))
            .expect("a JSON value serializes")
    }

    /// Two rules for one token are refused, whatever they say.
    ///
    /// The wrong implementation this rejects collects the rules into a map,
    /// which keeps the last one. The second case spells one token in two
    /// Unicode encodings, which a byte comparison of the sources would accept
    /// and the normalized text would then match ambiguously.
    #[test]
    fn t1_e3_conflicting_exact_rules_are_rejected() {
        const CASES: [(&str, &str); 2] = [("kubectl", "kubectl"), ("caf\u{e9}", "cafe\u{301}")];

        for (first, second) in CASES {
            let refusal = Lexicon::from_json(&document(&[
                (first, "one reading"),
                ("unrelated", "another token"),
                (second, "a second reading"),
            ]))
            .expect_err("two rules for one token must not resolve silently");

            assert_eq!(
                refusal,
                LexiconError::ConflictingRules {
                    first: RuleLocation::Lexicon(0),
                    second: RuleLocation::Lexicon(2)
                },
                "sources {first:?} and {second:?}"
            );
        }
    }

    /// Every other unusable document has its own refusal.
    #[test]
    fn t1_e3_each_unusable_lexicon_has_a_distinct_refusal() {
        let invalid_source = LexiconError::InvalidSource {
            rule: RuleLocation::Lexicon(0),
        };
        let unspeakable = LexiconError::UnspeakableForm {
            rule: RuleLocation::Lexicon(0),
        };
        let too_long = "a".repeat(MAX_SPOKEN_FORM_BYTES + 1);
        let cases: [(&[(&str, &str)], LexiconError); 9] = [
            (&[("", "words")], invalid_source.clone()),
            (&[("two words", "words")], invalid_source.clone()),
            (&[("two\u{a0}words", "words")], invalid_source.clone()),
            (&[("(token", "words")], invalid_source.clone()),
            (&[("...", "words")], invalid_source),
            (&[("token", "")], unspeakable.clone()),
            (&[("token", " \u{2014} ")], unspeakable),
            (
                &[("token", &too_long)],
                LexiconError::SpokenFormTooLong {
                    rule: RuleLocation::Lexicon(0),
                    bytes: MAX_SPOKEN_FORM_BYTES + 1,
                    max_bytes: MAX_SPOKEN_FORM_BYTES,
                },
            ),
            (
                &[("status", "state"), ("HTTP", "H T T P (status)")],
                LexiconError::RewrittenSpokenForm {
                    rule: RuleLocation::Lexicon(1),
                    rewritten_by: RuleLocation::Lexicon(0),
                },
            ),
        ];

        for (rules, expected) in cases {
            let refusal = Lexicon::from_json(&document(rules)).expect_err("the rule is unusable");
            assert_eq!(refusal, expected, "rules {rules:?}");
        }
    }

    /// The document boundary refuses what this version does not declare.
    #[test]
    fn t1_e3_a_lexicon_outside_its_declared_version_is_refused() {
        let oversized = vec![b' '; MAX_LEXICON_JSON_BYTES + 1];
        assert_eq!(
            Lexicon::from_json(&oversized).expect_err("over the ceiling"),
            LexiconError::JsonTooLarge {
                max_bytes: MAX_LEXICON_JSON_BYTES
            }
        );

        // The unknown field shows the version is judged before the shape.
        for declared in ["1.1", "2.0"] {
            let future =
                format!(r#"{{"schema_version": "{declared}", "rules": [], "later_field": 1}}"#);
            assert!(
                matches!(
                    Lexicon::from_json(future.as_bytes()),
                    Err(LexiconError::UnsupportedSchema(_))
                ),
                "version {declared} is not this build's"
            );
        }

        const SECRET: &str = "authored-text-nobody-may-log";
        for malformed in [
            r#"{"rules": []}"#.to_owned(),
            format!(r#"{{"schema_version": "1.0", "rules": [], "{SECRET}": 1}}"#),
            format!(r#"{{"schema_version": "1.0", "rules": "{SECRET}"}}"#),
            format!(
                r#"{{"schema_version": "1.0",
                    "rules": [{{"source": "a", "spoken": "b", "{SECRET}": 1}}]}}"#
            ),
        ] {
            let refusal =
                Lexicon::from_json(malformed.as_bytes()).expect_err("the shape is refused");
            assert!(
                matches!(refusal, LexiconError::InvalidJson { .. }),
                "got {refusal:?} for {malformed}"
            );
            assert!(
                !refusal.to_string().contains(SECRET),
                "a refusal must not quote the document: {refusal}"
            );
        }
    }

    /// A rule matches its whole token and nothing that merely contains it.
    #[test]
    fn t1_e3_a_lexicon_rule_matches_only_its_whole_token() {
        let lexicon = Lexicon::from_json(&document(&[
            ("C", "see"),
            ("charCodeAt(0)", "char code at, with index zero"),
            ("e.g.", "for example"),
        ]))
        .expect("the rules are usable");
        const CASES: [(&str, Option<&str>); 8] = [
            ("C", Some("see")),
            ("(\"C\"),", Some("(\"see\"),")),
            ("C++", None),
            ("CC", None),
            ("c", None),
            ("(charCodeAt(0)).", Some("(char code at, with index zero).")),
            ("charCodeAt", None),
            ("e.g.,", Some("for example,")),
        ];

        for (word, expected) in CASES {
            assert_eq!(lexicon.speak(word).as_deref(), expected, "word {word:?}");
        }
    }
}
