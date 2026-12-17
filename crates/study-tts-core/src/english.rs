//! The generic speech rules, every one of which produces English words.
//!
//! `E3-S2-INTERFACE-CHANGE-001` §Amendment 4 is the rule table and names this
//! module in return. A rule is added there, and signed, before it is added
//! here.
//!
//! Each rule answers `None` for anything it does not fully recognize, and the
//! text is then left as written. Saying part of an expression would put words
//! in front of a listener that the author never reviewed as a whole.
//!
//! # Why a second pass changes nothing
//!
//! URLs and lexicon words are settled first, so every rule sees the text a
//! second pass would. Each rule then consumes what made it match — digits,
//! brackets, capitals inside a word, dots between names — and writes plain
//! words. A bracketed expression is read whole or left whole, because speaking
//! one part could let a second pass read the rest.

use crate::{Lexicon, lexicon::CLOSING, lexicon::OPENING};

/// What is said for a URL in a lesson's prose.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum UrlPolicy {
    /// The host alone, as `example dot com`.
    #[default]
    Domain,
    /// The host, introduced as a link.
    Describe,
    /// Nothing.
    Omit,
}

/// Longest expression a rule reads, in UTF-8 bytes.
///
/// Bounds the work one block can ask for, and the depth nested brackets can
/// reach. Nothing longer could be followed by ear.
const MAX_EXPRESSION_BYTES: usize = 256;

/// Marks a voice already pauses at.
pub(crate) const PAUSES: [char; 6] = ['.', ',', ';', ':', '!', '?'];

/// Acronyms spelled letter by letter.
///
/// Closed because capitals alone do not say how a word is read: `SELECT` is a
/// word, and people disagree about `SQL`.
const SPELLED: [&str; 24] = [
    "API", "AWS", "CLI", "CPU", "CSS", "DNS", "GPU", "HTML", "HTTP", "HTTPS", "IP", "OS", "SDK",
    "SSH", "SSL", "TCP", "TLS", "TTS", "UDP", "UI", "URL", "UUID", "VM", "XML",
];

/// Functions whose argument is an index, which their source never says.
const INDEXED: [&str; 3] = ["charCodeAt", "charAt", "codePointAt"];

/// Units read after a number, with their singular.
///
/// Both micro signs, because NFC keeps them distinct.
const UNITS: [(&str, &str); 15] = [
    ("ns", "nanosecond"),
    ("\u{b5}s", "microsecond"),
    ("\u{3bc}s", "microsecond"),
    ("ms", "millisecond"),
    ("KB", "kilobyte"),
    ("MB", "megabyte"),
    ("GB", "gigabyte"),
    ("TB", "terabyte"),
    ("KiB", "kibibyte"),
    ("MiB", "mebibyte"),
    ("GiB", "gibibyte"),
    ("Hz", "hertz"),
    ("kHz", "kilohertz"),
    ("MHz", "megahertz"),
    ("GHz", "gigahertz"),
];

/// Operators read when they stand alone.
const SYMBOLS: [(&str, &str); 7] = [
    ("=", "equals"),
    ("==", "equals"),
    ("!=", "not equal to"),
    ("+", "plus"),
    ("\u{d7}", "times"),
    ("<=", "less than or equal to"),
    (">=", "greater than or equal to"),
];

/// The generic rules, with the exact ones they give way to.
pub(crate) struct English<'a> {
    pub(crate) lexicon: &'a Lexicon,
    pub(crate) urls: UrlPolicy,
}

impl English<'_> {
    /// Speaks text whose characters and dashes are already settled.
    pub(crate) fn speak(&self, text: &str) -> String {
        self.read(&self.settle_exact_words(text))
    }

    /// Applies the rules to text whose exact words are already in place.
    ///
    /// Arguments come back here and not to [`Self::speak`]: a lexicon rule
    /// that speaks `T` as `f(T)` would otherwise expand forever.
    fn read(&self, text: &str) -> String {
        let words: Vec<&str> = text.split(' ').collect();
        let mut spoken: Vec<String> = Vec::with_capacity(words.len());
        let mut next = 0;
        while next < words.len() {
            let (read, said) = self.speak_next(&words[next..]);
            next += read;
            spoken.push(said);
        }
        spoken.join(" ")
    }

    /// Replaces every word the lexicon names, and every URL.
    fn settle_exact_words(&self, text: &str) -> String {
        let mut settled: Vec<String> = Vec::new();
        // An opening bracket or quote whose URL was omitted.
        let mut pending = String::new();
        for word in text.split(' ') {
            let said = if let Some(exact) = self.lexicon.speak(word) {
                exact
            } else if let Some(url) = Url::find(word) {
                if self.urls == UrlPolicy::Omit && url.stands_alone() {
                    let (opening, closing) = url.without_its_wrapping();
                    pending.push_str(&opening);
                    if pending.is_empty()
                        && let Some(last) = settled.last_mut()
                    {
                        close_after_omission(last, &closing);
                        *last = self.settle_lexicon_words(last);
                    }
                    continue;
                }
                // Without its URL, the word may be one the lexicon names.
                self.settle_lexicon_words(&self.settle_urls(word))
            } else {
                word.to_owned()
            };
            settled.push(std::mem::take(&mut pending) + &said);
        }
        settled.join(" ")
    }

    /// Replaces every URL in a word by what the policy says for it.
    fn settle_urls(&self, word: &str) -> String {
        let (mut said, mut rest) = (String::new(), word);
        while let Some(url) = Url::find(rest) {
            said.push_str(url.before);
            rest = url.after;
            match self.urls {
                UrlPolicy::Domain => {
                    let host = url.spoken_host();
                    said.push_str(&self.exact_words(host.as_deref().unwrap_or("a link")));
                }
                UrlPolicy::Describe => {
                    let host = url.spoken_host().map(|host| format!(" to {host}"));
                    let described = format!("a link{}", host.unwrap_or_default());
                    said.push_str(&self.exact_words(&described));
                }
                // The comma after an omitted first argument separates nothing.
                UrlPolicy::Omit if said.ends_with(OPENING) => {
                    rest = rest.trim_start_matches(',');
                }
                UrlPolicy::Omit => {}
            }
        }
        said + rest
    }

    /// Speaks the next word or phrase, and says how many words it read.
    fn speak_next(&self, words: &[&str]) -> (usize, String) {
        let word = words[0];
        if let Some(exact) = self.lexicon.speak(word) {
            return (1, exact);
        }
        if let Some(said) = self.pair(words) {
            return (2, said);
        }
        let reach = bracket_reach(words).unwrap_or(1);
        let expression = words[..reach].join(" ");
        let said = self.wrapped(&expression, |token| self.token(token));
        (reach, said.unwrap_or(expression))
    }

    /// Two words that are read together, unless the lexicon names either.
    fn pair(&self, words: &[&str]) -> Option<String> {
        let &[first, second, ..] = words else {
            return None;
        };
        if self.lexicon.speak(second).is_some() {
            return None;
        }
        let bare = first.trim_start_matches(OPENING);
        let opening = &first[..first.len() - bare.len()];
        let said = self.wrapped(second, |token| {
            if bare == "HTTP" {
                Some(format!("H T T P status {}", status_code(token)?))
            } else {
                measured(bare, token)
            }
        })?;
        Some(format!("{opening}{said}"))
    }

    /// Applies `rule` to the word inside a sentence's punctuation.
    ///
    /// The longest token first, as the lexicon does, because a closing bracket
    /// may belong to the token.
    fn wrapped(&self, word: &str, rule: impl Fn(&str) -> Option<String>) -> Option<String> {
        if word.len() > MAX_EXPRESSION_BYTES {
            return None;
        }
        let unopened = word.trim_start_matches(OPENING);
        let opening = &word[..word.len() - unopened.len()];
        let mut token = unopened;
        loop {
            if let Some(said) = rule(token) {
                let closing = &unopened[token.len()..];
                return Some(opening.to_owned() + &self.exact_words(&(said + closing)));
            }
            token = token.strip_suffix(CLOSING)?;
        }
    }

    /// Gives the lexicon, then the name rules, their say over a rule's output.
    ///
    /// A rule may pass letters through, as `m×nURLs` does, and those letters
    /// may be a name that a second pass would split.
    fn exact_words(&self, said: &str) -> String {
        let words: Vec<String> = said
            .split(' ')
            .map(|word| {
                let name = word.trim_end_matches(CLOSING);
                match self.compound(name) {
                    Some(said) if self.lexicon.speak(word).is_none() => {
                        self.settle_lexicon_words(&(said + &word[name.len()..]))
                    }
                    _ => self.settle_lexicon_words(word),
                }
            })
            .collect();
        words.join(" ")
    }

    fn settle_lexicon_words(&self, said: &str) -> String {
        let words: Vec<String> = said
            .split(' ')
            .map(|word| self.lexicon.speak(word).unwrap_or_else(|| word.to_owned()))
            .collect();
        words.join(" ")
    }

    /// Speaks one token, which holds spaces only inside its brackets.
    fn token(&self, token: &str) -> Option<String> {
        symbol(token)
            .or_else(|| number(token))
            .or_else(|| {
                token
                    .strip_suffix('%')
                    .and_then(amount)
                    .map(|n| n + " percent")
            })
            .or_else(|| attached_unit(token))
            .or_else(|| date(token))
            .or_else(|| range(token))
            .or_else(|| version(token))
            .or_else(|| address(token))
            .or_else(|| power(token))
            .or_else(|| dimensions(token))
            .or_else(|| self.bracketed(token))
            .or_else(|| self.compound(token))
            .or_else(|| self.numbered_kebab(token))
            .or_else(|| self.scoped_package(token))
    }

    /// Speaks a name followed by one bracketed group, which may hold spaces.
    fn bracketed(&self, token: &str) -> Option<String> {
        let (head, open, inner) = split_bracketed(token)?;
        match open {
            '<' => self.generic(head, inner),
            _ if head.ends_with('!') => {
                let name = self.name(&head[..head.len() - 1])?;
                self.with_arguments(format!("{name} macro"), "with", inner)
            }
            '(' => self
                .function(head, inner)
                .or_else(|| self.call(head, inner)),
            _ => None,
        }
    }

    /// Big O, and a function named by one letter.
    fn function(&self, head: &str, inner: &str) -> Option<String> {
        let letter = head.trim_start_matches(|c: char| c.is_ascii_digit());
        if letter.chars().count() != 1 || !letter.chars().all(char::is_alphabetic) {
            return None;
        }
        let inner = self.mathematics(inner)?;
        if head == "O" {
            return Some(format!("order {inner}"));
        }
        let said = format!("{letter} of {inner}");
        match &head[..head.len() - letter.len()] {
            "" => Some(said),
            count => Some(format!("{} {said}", quantity(count)?)),
        }
    }

    /// Reads an expression of names, numbers, and operators.
    fn mathematics(&self, expression: &str) -> Option<String> {
        let terms: Option<Vec<String>> = expression
            .split(' ')
            .map(|term| {
                let halves: Option<Vec<String>> =
                    term.split('/').map(|half| self.term(half)).collect();
                halves.map(|halves| halves.join(" over "))
            })
            .collect();
        terms.map(|terms| terms.join(" "))
    }

    fn term(&self, term: &str) -> Option<String> {
        if let Some(exact) = self.lexicon.speak(term) {
            return Some(exact);
        }
        symbol(term)
            .or_else(|| number(term))
            .or_else(|| power(term))
            .or_else(|| {
                let (head, open, inner) = split_bracketed(term)?;
                (open == '(').then(|| self.function(head, inner))?
            })
            .or_else(|| is_letters(term).then(|| term.to_owned()))
            .or_else(|| sum(term))
    }

    fn call(&self, head: &str, inner: &str) -> Option<String> {
        // `word(s)` is an English plural, not a call.
        if matches!(inner, "s" | "es") && is_letters(head) {
            return None;
        }
        let name = self.name(head)?;
        let last = head.rsplit(['.', ':']).next().unwrap_or(head);
        let introduction = if INDEXED.contains(&last) {
            "with index"
        } else {
            "with"
        };
        self.with_arguments(name, introduction, inner)
    }

    fn with_arguments(&self, name: String, introduction: &str, inner: &str) -> Option<String> {
        if inner.is_empty() {
            return Some(name);
        }
        let arguments: Option<Vec<String>> = split_arguments(inner)
            .into_iter()
            .map(|argument| match argument.trim() {
                "" => None,
                "*" => Some("star".to_owned()),
                argument => Some(self.read(argument)).filter(|said| is_plain(said)),
            })
            .collect();
        Some(format!("{name}, {introduction} {}", arguments?.join(", ")))
    }

    fn generic(&self, head: &str, inner: &str) -> Option<String> {
        if !head.starts_with(char::is_uppercase) {
            return None;
        }
        let name = self.name(head)?;
        let arguments: Option<Vec<String>> = split_arguments(inner)
            .into_iter()
            .map(|argument| {
                let argument = argument.trim();
                self.lexicon.speak(argument).or_else(|| {
                    split_bracketed(argument)
                        .filter(|&(_, open, _)| open == '<')
                        .and_then(|(head, _, inner)| self.generic(head, inner))
                        .or_else(|| self.name(argument))
                })
            })
            .collect();
        // A `Result` holds one or the other; every other generic holds all.
        let joint = if head == "Result" { " or " } else { " and " };
        Some(format!("{name} of {}", arguments?.join(joint)))
    }

    /// A name in code, kept as written when it is a single word.
    fn name(&self, name: &str) -> Option<String> {
        self.compound(name)
            .or_else(|| version(name))
            .or_else(|| is_word(name).then(|| name.to_owned()))
    }

    /// A name built from several words, or a spelled acronym.
    fn compound(&self, token: &str) -> Option<String> {
        if is_degree(token) {
            return None;
        }
        if token.contains("::") {
            return self.members(token.split("::").collect(), " ");
        }
        if token.contains('.') {
            let parts: Vec<&str> = token.split('.').collect();
            // `e.g` and `U.S` are abbreviations.
            if parts.iter().all(|part| part.chars().count() == 1) {
                return None;
            }
            return self.members(parts, " dot ");
        }
        if token.contains('_') {
            return is_identifier(token).then(|| self.member(token));
        }
        if !is_word(token) {
            return None;
        }
        spelled(token).or_else(|| {
            let has_humps = humps(token).len() > 1
                && token.contains(char::is_lowercase)
                && !is_plural_of_capitals(token)
                && !UNITS.iter().any(|(unit, _)| *unit == token);
            has_humps.then(|| self.member(token))
        })
    }

    fn members(&self, parts: Vec<&str>, joint: &str) -> Option<String> {
        let said: Option<Vec<String>> = parts
            .into_iter()
            .map(|part| is_identifier(part).then(|| self.member(part)))
            .collect();
        said.map(|said| said.join(joint))
    }

    /// One identifier as lowercase words, with its acronyms spelled.
    fn member(&self, identifier: &str) -> String {
        let snake = identifier.contains('_');
        let words: Vec<String> = identifier
            .split('_')
            .flat_map(|part| {
                // Capitals in `MAX_SIZE` are a convention, not an acronym.
                if snake && !part.contains(char::is_lowercase) {
                    vec![part]
                } else {
                    humps(part)
                }
            })
            .map(|word| {
                self.lexicon
                    .speak(word)
                    .or_else(|| spelled(word))
                    .or_else(|| integer(word))
                    .or_else(|| attached_unit(word))
                    .or_else(|| version(word))
                    .unwrap_or_else(|| {
                        let acronym =
                            word.chars().count() > 1 && word.chars().all(char::is_uppercase);
                        if acronym && !snake {
                            word.to_owned()
                        } else {
                            word.to_lowercase()
                        }
                    })
            })
            .collect();
        words.join(" ")
    }

    /// `us-east-1`, but never `1-10`, `n-1`, or `n-k-1`, which may subtract.
    fn numbered_kebab(&self, token: &str) -> Option<String> {
        let parts: Vec<&str> = token.split('-').collect();
        let variable = |part: &&str| is_letters(part) && part.chars().count() == 1;
        let readable = parts.len() > 2
            && !parts.iter().any(variable)
            && parts[0].starts_with(char::is_alphabetic)
            && parts.iter().all(|part| is_alphanumeric(part))
            && parts.iter().any(|part| is_digits(part));
        if !readable {
            return None;
        }
        let said: Option<Vec<String>> = parts
            .into_iter()
            .map(|part| {
                if is_digits(part) {
                    return integer(part);
                }
                let exact = self.lexicon.speak(part);
                exact.or_else(|| Some(self.token(part).unwrap_or_else(|| part.to_owned())))
            })
            .collect();
        said.map(|said| said.join(" "))
    }

    fn scoped_package(&self, token: &str) -> Option<String> {
        let (scope, package) = token.strip_prefix('@')?.split_once('/')?;
        let part = |part: &str| {
            let plain = !part.is_empty()
                && part.starts_with(|c: char| c.is_ascii_lowercase())
                && part.ends_with(|c: char| c.is_ascii_alphanumeric())
                && part
                    .split('-')
                    .all(|word| !word.is_empty() && word.chars().all(is_package_character));
            if !plain {
                return None;
            }
            self.compound(part)
                .or_else(|| self.numbered_kebab(part))
                .or_else(|| (!part.contains(['.', '_'])).then(|| part.to_owned()))
        };
        Some(format!("at {} slash {}", part(scope)?, part(package)?))
    }
}

/// The first URL in a word, and the text on each side of it.
struct Url<'a> {
    before: &'a str,
    /// Everything between the scheme and the path, credentials included.
    authority: &'a str,
    after: &'a str,
}

impl<'a> Url<'a> {
    /// Finds a URL anywhere in `word`, because code and prose both wrap them.
    fn find(word: &'a str) -> Option<Self> {
        word.char_indices().find_map(|(start, _)| {
            let (before, url) = word.split_at(start);
            let rest = &url[scheme_length(url)?..];
            let (rest, after) = rest.split_at(address_length(before, rest));
            let authority = rest.split(['/', '?', '#']).next()?;
            // `https://` alone names a scheme and not a place.
            (!authority.is_empty()).then_some(Self {
                before,
                authority,
                after,
            })
        })
    }

    /// The host in words, or `None` when it has no readable name.
    ///
    /// Credentials before an `@` must never reach a listener.
    fn spoken_host(&self) -> Option<String> {
        let host = self.authority.rsplit('@').next()?;
        let host = host.split(':').next()?.to_lowercase();
        spoken_host(host.strip_prefix("www.").unwrap_or(&host))
    }

    /// Whether only a sentence's punctuation surrounds the URL.
    fn stands_alone(&self) -> bool {
        self.before.chars().all(|c| OPENING.contains(&c))
            && self.after.chars().all(|c| CLOSING.contains(&c))
    }

    /// The punctuation left once the URL and what enclosed it are gone.
    fn without_its_wrapping(&self) -> (String, String) {
        let (mut opening, mut closing) = (self.before.to_owned(), self.after.to_owned());
        while let Some(open) = opening.chars().next_back() {
            let Some(index) = closing.find(closer_of(open)) else {
                break;
            };
            opening.pop();
            closing.remove(index);
        }
        (opening, closing)
    }
}

/// The length of an HTTP scheme that starts `text`, in either case.
fn scheme_length(text: &str) -> Option<usize> {
    ["https://", "http://"].into_iter().find_map(|scheme| {
        let start = text.get(..scheme.len())?;
        start.eq_ignore_ascii_case(scheme).then_some(scheme.len())
    })
}

/// How much of `rest` belongs to the URL that `before` leads into.
///
/// A URL may hold brackets and quotes of its own, so only one that closes
/// something in `before` ends it. Punctuation at its end is the sentence's.
fn address_length(before: &str, rest: &str) -> usize {
    let quote = before.chars().next_back().filter(|c| *c == '\'');
    let mut open: Vec<char> = Vec::new();
    let end = rest.char_indices().find(|&(index, character)| {
        match character {
            '"' | '<' | '>' | '`' => return true,
            '(' | '[' | '{' => open.push(closer_of(character)),
            ')' | ']' | '}' if open.last() == Some(&character) => {
                open.pop();
            }
            ')' | ']' | '}' => {
                return before.chars().any(|c| closer_of(c) == character);
            }
            ',' => return scheme_length(&rest[index + 1..]).is_some(),
            _ => return Some(character) == quote,
        }
        false
    });
    let mut url = end.map_or(rest, |(end, _)| &rest[..end]);
    while let Some(last) = url.chars().next_back().filter(|c| CLOSING.contains(c)) {
        let balanced = OPENING.into_iter().any(|opener| {
            opener != last
                && closer_of(opener) == last
                && url.matches(opener).count() >= url.matches(last).count()
        });
        if balanced {
            break;
        }
        url = &url[..url.len() - last.len_utf8()];
    }
    url.len()
}

/// What closes an opening bracket; a quotation mark closes itself.
fn closer_of(opener: char) -> char {
    match opener {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        other => other,
    }
}

/// Speaks a host, and answers `None` when a label is empty or unreadable.
fn spoken_host(host: &str) -> Option<String> {
    if let Some(address) = address(host) {
        return Some(address);
    }
    let labels: Option<Vec<String>> = host
        .split('.')
        .map(|label| {
            let parts: Option<Vec<String>> = label
                .split(['-', '_'])
                .map(|part| integer(part).or_else(|| is_alphanumeric(part).then(|| part.into())))
                .collect();
            parts.map(|parts| parts.join(" "))
        })
        .collect();
    labels.map(|labels| labels.join(" dot "))
}

/// Adds what followed an omitted URL to the word before it.
fn close_after_omission(last: &mut String, closing: &str) {
    if closing.starts_with(PAUSES) {
        let paused = last.ends_with(PAUSES);
        last.push_str(if paused {
            closing.trim_start_matches(PAUSES)
        } else {
            closing
        });
    } else if !closing.is_empty() {
        // `(foo, <url>)` held a list that ends one item earlier now.
        last.truncate(last.trim_end_matches(',').len());
        last.push_str(closing);
    }
}

/// How many words a bracket opened inside the first one needs to close.
///
/// `None` when nothing is opened there, or when it never closes.
fn bracket_reach(words: &[&str]) -> Option<usize> {
    let first = words[0].trim_start_matches(OPENING);
    let (_, open) = first.char_indices().find(|&(index, c)| match c {
        '(' | '[' | '{' => index > 0,
        // Only a type is generic: `a<b` compares.
        '<' => index > 0 && first.starts_with(char::is_uppercase),
        _ => false,
    })?;
    let mut depth = 0_usize;
    for (index, word) in words.iter().enumerate() {
        for character in if index == 0 { first } else { word }.chars() {
            match character {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                '<' if open == '<' => depth += 1,
                '>' if open == '<' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if depth == 0 {
            return Some(index + 1);
        }
    }
    None
}

/// Whether every bracket in `words` is closed in the same words.
///
/// A spoken form that fails this would be read differently in a sentence that
/// closed the bracket for it.
pub(crate) fn brackets_balance<'a>(words: impl Iterator<Item = &'a str>) -> bool {
    let mut depths = [0_usize; 4];
    for word in words {
        for (index, character) in word.char_indices() {
            let angle_starts_word = index == 0 && matches!(character, '<' | '>');
            if angle_starts_word {
                continue;
            }
            if let Some(kind) = "([{<".find(character) {
                depths[kind] += 1;
            } else if let Some(kind) = ")]}>".find(character) {
                let Some(depth) = depths[kind].checked_sub(1) else {
                    return false;
                };
                depths[kind] = depth;
            }
        }
    }
    depths == [0; 4]
}

/// Splits `head(inner)` when the first bracket closes at the very end.
fn split_bracketed(token: &str) -> Option<(&str, char, &str)> {
    let start = token.find(['(', '[', '{', '<'])?;
    let open = token[start..].chars().next()?;
    let close = if open == '<' { '>' } else { closer_of(open) };
    let inner = token[start + 1..].strip_suffix(close)?;
    let mut depth = 0_usize;
    for character in inner.chars() {
        if character == open {
            depth += 1;
        } else if character == close {
            depth = depth.checked_sub(1)?;
        }
    }
    (start > 0 && depth == 0).then_some((&token[..start], open, inner))
}

/// Splits at the commas no bracket encloses.
fn split_arguments(inner: &str) -> Vec<&str> {
    let (mut arguments, mut start, mut depth) = (Vec::new(), 0, 0_usize);
    for (index, character) in inner.char_indices() {
        match character {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                arguments.push(&inner[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    arguments.push(&inner[start..]);
    arguments
}

/// Splits a word where its capitals start a new one, as in `charCode`.
fn humps(word: &str) -> Vec<&str> {
    let characters: Vec<(usize, char)> = word.char_indices().collect();
    let (mut humps, mut start) = (Vec::new(), 0);
    for (position, &(index, character)) in characters.iter().enumerate().skip(1) {
        let before = characters[position - 1].1;
        let after = characters.get(position + 1).map(|&(_, after)| after);
        if character.is_uppercase()
            && (!before.is_uppercase() || after.is_some_and(char::is_lowercase))
        {
            humps.push(&word[start..index]);
            start = index;
        }
    }
    humps.push(&word[start..]);
    humps
}

/// `APIs` as `A P Is`, and `None` for anything outside the closed list.
///
/// `IPv4` and `IPv6` are here because a split at their capitals says "i pv4".
fn spelled(word: &str) -> Option<String> {
    match word {
        "IPv4" => return Some("I P version four".to_owned()),
        "IPv6" => return Some("I P version six".to_owned()),
        _ => {}
    }
    let (acronym, plural) = match word.strip_suffix('s') {
        Some(acronym) => (acronym, "s"),
        None => (word, ""),
    };
    SPELLED.contains(&acronym).then(|| {
        let letters: Vec<String> = acronym.chars().map(String::from).collect();
        letters.join(" ") + plural
    })
}

fn symbol(token: &str) -> Option<String> {
    let &(_, said) = SYMBOLS.iter().find(|(symbol, _)| *symbol == token)?;
    Some(said.to_owned())
}

/// A number standing alone, where four digits may be a year.
fn number(token: &str) -> Option<String> {
    integer(token).or_else(|| quantity(token))
}

/// A number that counts something, so never a year.
fn quantity(token: &str) -> Option<String> {
    if let Some(positive) = token.strip_prefix('-') {
        return unsigned(positive).map(|said| format!("minus {said}"));
    }
    unsigned(token)
}

fn unsigned(token: &str) -> Option<String> {
    if let Some((whole, fraction)) = token.split_once('.') {
        return Some(format!("{} point {}", unsigned(whole)?, digits(fraction)?));
    }
    let mut groups = token.split(',');
    let first = groups.next()?;
    let mut whole = first.to_owned();
    for group in groups {
        if group.len() != 3 || first.len() > 3 {
            return None;
        }
        whole.push_str(group);
    }
    count(&whole)
}

/// A whole number, read as a year when it looks like a recent one.
fn integer(token: &str) -> Option<String> {
    let said = count(token)?;
    match token.parse() {
        Ok(year @ 1900..=2099) if token.len() == 4 => Some(spoken_year(year)),
        _ => Some(said),
    }
}

/// Whole digits as a cardinal, or digit by digit after a leading zero.
fn count(token: &str) -> Option<String> {
    if !is_digits(token) || token.len() > 15 {
        return None;
    }
    if token.len() > 1 && token.starts_with('0') {
        return digits(token);
    }
    token.parse().ok().map(cardinal)
}

fn digits(token: &str) -> Option<String> {
    let said: Option<Vec<String>> = token
        .chars()
        .map(|digit| digit.to_digit(10).map(|digit| cardinal(digit.into())))
        .collect();
    said.filter(|said| !said.is_empty())
        .map(|said| said.join(" "))
}

fn cardinal(number: u64) -> String {
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    const SCALES: [(u64, &str); 5] = [
        (1_000_000_000_000, "trillion"),
        (1_000_000_000, "billion"),
        (1_000_000, "million"),
        (1_000, "thousand"),
        (100, "hundred"),
    ];
    for (scale, name) in SCALES {
        if number >= scale {
            let leading = format!("{} {name}", cardinal(number / scale));
            return match number % scale {
                0 => leading,
                rest => format!("{leading} {}", cardinal(rest)),
            };
        }
    }
    if let Some(small) = SMALL.get(number as usize) {
        return (*small).to_owned();
    }
    let tens = TENS[(number / 10) as usize];
    match number % 10 {
        0 => tens.to_owned(),
        unit => format!("{tens}-{}", SMALL[unit as usize]),
    }
}

fn spoken_year(year: u64) -> String {
    match year {
        2000..=2009 => cardinal(year),
        _ => in_pairs(year),
    }
}

/// `1905` as `nineteen oh five`, and `429` as `four twenty-nine`.
fn in_pairs(number: u64) -> String {
    let leading = cardinal(number / 100);
    match number % 100 {
        0 => format!("{leading} hundred"),
        rest @ 1..=9 => format!("{leading} oh {}", cardinal(rest)),
        rest => format!("{leading} {}", cardinal(rest)),
    }
}

fn status_code(token: &str) -> Option<String> {
    let code = token.parse().ok().filter(|_| is_digits(token))?;
    (100..600).contains(&code).then(|| in_pairs(code))
}

/// A number with the unit after it, singular for exactly one.
fn measured(number: &str, unit: &str) -> Option<String> {
    let &(_, name) = UNITS.iter().find(|(symbol, _)| *symbol == unit)?;
    let said = amount(number)?;
    let plural = if number == "1" || name.ends_with("hertz") {
        ""
    } else {
        "s"
    };
    Some(format!("{said} {name}{plural}"))
}

/// A number, or an en-dash range of them, that a unit or percent follows.
fn amount(token: &str) -> Option<String> {
    match token.split_once('\u{2013}') {
        Some((from, to)) => Some(format!("{} to {}", unsigned(from)?, unsigned(to)?)),
        None => quantity(token),
    }
}

fn attached_unit(token: &str) -> Option<String> {
    let (number, unit) = token.split_at(token.find(char::is_alphabetic)?);
    measured(number, unit)
}

/// An ISO date that exists, in the years spoken as years.
fn date(token: &str) -> Option<String> {
    const MONTHS: [(&str, u64); 12] = [
        ("January", 31),
        ("February", 29),
        ("March", 31),
        ("April", 30),
        ("May", 31),
        ("June", 30),
        ("July", 31),
        ("August", 31),
        ("September", 30),
        ("October", 31),
        ("November", 30),
        ("December", 31),
    ];
    let parts: Vec<&str> = token.split('-').collect();
    let &[year, month, day] = parts.as_slice() else {
        return None;
    };
    let widths = [year.len(), month.len(), day.len()] == [4, 2, 2];
    if !widths || !parts.iter().all(|part| is_digits(part)) {
        return None;
    }
    let (year, month, day): (u64, usize, u64) =
        (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    let &(name, longest) = MONTHS.get(month.checked_sub(1)?)?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let longest = if month == 2 && !leap { 28 } else { longest };
    let exists = (1900..2100).contains(&year) && (1..=longest).contains(&day);
    exists.then(|| format!("{name} {}, {}", ordinal(day), spoken_year(year)))
}

/// The ordinal of a day of the month.
fn ordinal(day: u64) -> String {
    let said = cardinal(day);
    let (leading, last) = match said.rsplit_once('-') {
        Some((tens, unit)) => (format!("{tens}-"), unit.to_owned()),
        None => (String::new(), said),
    };
    let last = match last.as_str() {
        "one" => "first".to_owned(),
        "two" => "second".to_owned(),
        "three" => "third".to_owned(),
        "five" => "fifth".to_owned(),
        "eight" => "eighth".to_owned(),
        "nine" => "ninth".to_owned(),
        "twelve" => "twelfth".to_owned(),
        tens if tens.ends_with('y') => format!("{}ieth", &tens[..tens.len() - 1]),
        other => format!("{other}th"),
    };
    leading + &last
}

fn range(token: &str) -> Option<String> {
    if let Some((from, to)) = token.split_once('\u{2013}') {
        return Some(format!("{} to {}", integer(from)?, integer(to)?));
    }
    let (from, to) = token.split_once("..")?;
    let (to, inclusive) = match to.strip_prefix('=') {
        Some(to) => (to, true),
        None => (to, false),
    };
    // `wait..what` is prose with a missing dot.
    if number(from).is_none() && number(to).is_none() {
        return None;
    }
    let end = |end: &str| number(end).or_else(|| is_letters(end).then(|| end.to_owned()));
    let (from, to) = (end(from)?, end(to)?);
    Some(if inclusive {
        format!("the inclusive range from {from} through {to}")
    } else {
        format!("the range from {from} up to but not including {to}")
    })
}

fn version(token: &str) -> Option<String> {
    const PREFIXES: [(char, &str); 3] = [('v', "version"), ('^', "caret"), ('~', "tilde")];
    for (prefix, said) in PREFIXES {
        if let Some(rest) = token.strip_prefix(prefix) {
            let number = release(rest, 2).or_else(|| {
                let unsigned_number = rest.starts_with(|c: char| c.is_ascii_digit());
                // `~5` says approximately five.
                (unsigned_number && (prefix != '~' || rest.contains('.')))
                    .then(|| quantity(rest))?
            });
            return number.map(|number| format!("{said} {number}"));
        }
    }
    release(token, 3)
}

/// A version of `fewest` to three parts, and any pre-release after it.
///
/// Two parts are a version only after a prefix: `3.10` alone may be a decimal.
fn release(token: &str, fewest: usize) -> Option<String> {
    let (core, pre_release) = match token.split_once('-') {
        Some((core, pre_release)) => (core, Some(pre_release)),
        None => (token, None),
    };
    let parts: Option<Vec<String>> = core.split('.').map(count).collect();
    let core = parts
        .filter(|parts| (fewest..=3).contains(&parts.len()))?
        .join(" point ");
    let Some(pre_release) = pre_release else {
        return Some(core);
    };
    let parts: Option<Vec<String>> = pre_release
        .split('.')
        .map(|part| count(part).or_else(|| is_letters(part).then(|| part.to_owned())))
        .collect();
    Some(format!("{core}, {}", parts?.join(" ")))
}

/// An IPv4 address.
fn address(token: &str) -> Option<String> {
    let address: std::net::Ipv4Addr = token.parse().ok()?;
    Some(
        address
            .octets()
            .map(|octet| cardinal(octet.into()))
            .join(" dot "),
    )
}

fn power(token: &str) -> Option<String> {
    let (base, said) = [('\u{b2}', "squared"), ('\u{b3}', "cubed")]
        .into_iter()
        .find_map(|(mark, said)| token.strip_suffix(mark).map(|base| (base, said)))?;
    Some(format!("{} {said}", quantity_or_letters(base)?))
}

fn dimensions(token: &str) -> Option<String> {
    if !token.contains('\u{d7}') {
        return None;
    }
    let sides: Option<Vec<String>> = token.split('\u{d7}').map(quantity_or_letters).collect();
    sides.map(|sides| sides.join(" by "))
}

/// `n-1` and `n-k+1` as arithmetic, which only a formula's brackets prove.
///
/// Outside them `n-1` is left as written, and `well-known` is never a sum.
fn sum(term: &str) -> Option<String> {
    let mut said = String::new();
    let mut operand = 0;
    for (index, sign) in term.match_indices(['-', '+']) {
        let word = if sign == "-" { "minus" } else { "plus" };
        said += &format!("{} {word} ", factor(&term[operand..index])?);
        operand = index + 1;
    }
    Some(said + &factor(&term[operand..])?)
}

/// A number, or one letter with a count or a power, as in `2n²`.
fn factor(token: &str) -> Option<String> {
    let letters = token.trim_start_matches(|c: char| c.is_ascii_digit());
    let count = &token[..token.len() - letters.len()];
    if letters.is_empty() {
        return quantity(count);
    }
    let base = letters.trim_end_matches(['\u{b2}', '\u{b3}']);
    if base.chars().count() != 1 || !is_letters(base) {
        return None;
    }
    let said = power(letters).or_else(|| (base == letters).then(|| letters.to_owned()))?;
    match count {
        "" => Some(said),
        count => Some(format!("{} {said}", quantity(count)?)),
    }
}

fn quantity_or_letters(token: &str) -> Option<String> {
    quantity(token).or_else(|| is_letters(token).then(|| token.to_owned()))
}

fn is_digits(token: &str) -> bool {
    !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_letters(token: &str) -> bool {
    !token.is_empty() && token.chars().all(char::is_alphabetic)
}

/// Letters and ASCII digits, so `²` is never mistaken for part of a name.
fn is_alphanumeric(token: &str) -> bool {
    !token.is_empty()
        && token
            .chars()
            .all(|c| c.is_alphabetic() || c.is_ascii_digit())
}

/// Letters and digits, starting with a letter.
fn is_word(token: &str) -> bool {
    is_alphanumeric(token) && token.starts_with(char::is_alphabetic)
}

/// Words joined by underscores.
fn is_identifier(token: &str) -> bool {
    token.starts_with(char::is_alphabetic) && token.split('_').all(is_alphanumeric)
}

/// `Ph.D`, `M.Sc`, and `PhD`, which a voice already reads as a degree.
///
/// Dotted degrees are short capitalized parts, at least one a single letter.
/// `Math.E` has a longer part, so it stays a name.
fn is_degree(token: &str) -> bool {
    let singular = token.strip_suffix('s').unwrap_or(token);
    if singular == "PhD" {
        return true;
    }
    let parts: Vec<&str> = singular.trim_end_matches('.').split('.').collect();
    parts.len() > 1
        && parts.iter().any(|part| part.chars().count() == 1)
        && parts.iter().all(|part| {
            is_letters(part) && part.chars().count() <= 3 && part.starts_with(char::is_uppercase)
        })
}

/// `IDs`, whose last capital does not start a word.
fn is_plural_of_capitals(token: &str) -> bool {
    token
        .strip_suffix('s')
        .is_some_and(|capitals| capitals.chars().all(|c| !c.is_lowercase()))
}

fn is_package_character(character: char) -> bool {
    character.is_ascii_lowercase() || character.is_ascii_digit() || matches!(character, '.' | '_')
}

/// Whether an argument was understood all the way through.
fn is_plain(said: &str) -> bool {
    said.contains(char::is_alphanumeric)
        && said
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '\'' | '"' | '-' | ',' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Speaks `text` with no lexicon and the default URL policy.
    fn speak(text: &str) -> String {
        English {
            lexicon: &Lexicon::default(),
            urls: UrlPolicy::Domain,
        }
        .speak(text)
    }

    fn assert_spoken(cases: &[(&str, &str)]) {
        for (source, expected) in cases {
            assert_eq!(speak(source), *expected, "source {source:?}");
        }
    }

    /// `E3-S2-INTERFACE-CHANGE-001` §Amendment 4, "Numbers, versions, and
    /// ranges", then the boundaries of those rules.
    #[test]
    fn t1_e3_numbers_versions_and_ranges_are_spoken_as_approved() {
        assert_spoken(&[
            ("443", "four hundred forty-three"),
            ("1,000", "one thousand"),
            ("-1", "minus one"),
            ("007", "zero zero seven"),
            ("1.3", "one point three"),
            ("1.0.157", "one point zero point one hundred fifty-seven"),
            ("v1.2", "version one point two"),
            ("^2.0", "caret two point zero"),
            ("~2.0", "tilde two point zero"),
            ("1.2.3-beta.1", "one point two point three, beta one"),
            (
                "192.0.2.1",
                "one hundred ninety-two dot zero dot two dot one",
            ),
            ("1995", "nineteen ninety-five"),
            ("2026", "twenty twenty-six"),
            ("2026-12-17", "December seventeenth, twenty twenty-six"),
            ("1..=10", "the inclusive range from one through ten"),
            ("0..10", "the range from zero up to but not including ten"),
            ("1\u{2013}10", "one to ten"),
        ]);
        assert_spoken(&[
            ("(5), 0.", "(five), zero."),
            ("3.14", "three point one four"),
            (
                "1,234,567",
                "one million two hundred thirty-four thousand five hundred sixty-seven",
            ),
            (
                "1900 1905 2000 2005 2100",
                "nineteen hundred nineteen oh five two thousand two thousand five two \
                 thousand one hundred",
            ),
            ("2024-02-29", "February twenty-ninth, twenty twenty-four"),
            ("2026-03-30", "March thirtieth, twenty twenty-six"),
            ("0..n", "the range from zero up to but not including n"),
            ("2026-02-29 2026-13-01", "2026-02-29 2026-13-01"),
            (
                "1-10 1,00 999.0.2.1 1st ~5 wait..what",
                "1-10 1,00 999.0.2.1 1st ~5 wait..what",
            ),
            ("1234567890123456", "1234567890123456"),
        ]);
    }

    /// §Amendment 4, "Units, symbols, and equations", then their boundaries.
    #[test]
    fn t1_e3_units_symbols_and_equations_are_spoken_as_approved() {
        assert_spoken(&[
            ("64 KiB", "sixty-four kibibytes"),
            ("10ms", "ten milliseconds"),
            ("1 ms", "one millisecond"),
            ("5%", "five percent"),
            ("x\u{b2}", "x squared"),
            ("x\u{b3}", "x cubed"),
            ("a = b", "a equals b"),
            ("a == b", "a equals b"),
            ("a != b", "a not equal to b"),
            ("a + b", "a plus b"),
            ("a \u{d7} b", "a times b"),
            ("a <= b", "a less than or equal to b"),
            ("a >= b", "a greater than or equal to b"),
            ("m\u{d7}n", "m by n"),
            ("O(n log n)", "order n log n"),
            ("O(1)", "order one"),
            ("T(n)", "T of n"),
            ("2T(n/2)", "two T of n over two"),
        ]);
        assert_spoken(&[
            ("(2000 MB).", "(two thousand megabytes)."),
            ("3 GHz, 5\u{3bc}s", "three gigahertz, five microseconds"),
            ("O(n\u{b2}).", "order n squared."),
            ("5 m 10 s kHz", "five m ten s kHz"),
            ("O(n^2)", "O(n^2)"),
        ]);
    }

    /// §Amendment 4, "Names and code", then their boundaries.
    #[test]
    fn t1_e3_names_and_code_are_spoken_as_approved() {
        assert_spoken(&[
            ("charCode", "char code"),
            ("AuthoredLesson", "authored lesson"),
            ("serde_json", "serde json"),
            ("MAX_SIZE", "max size"),
            ("us-east-1", "us east one"),
            ("status.phase", "status dot phase"),
            ("Cargo.toml", "cargo dot toml"),
            ("std::fs", "std fs"),
            ("parse_source()", "parse source"),
            ("Promise.all(tasks)", "promise dot all, with tasks"),
            ("charCodeAt(0)", "char code at, with index zero"),
            ("Result<T, E>", "Result of T or E"),
            ("HashMap<K, V>", "hash map of K and V"),
            ("vec![1, 2, 3]", "vec macro, with one, two, three"),
            ("@types/node", "at types slash node"),
            ("HTTP 429", "H T T P status four twenty-nine"),
            ("HTTP 404", "H T T P status four oh four"),
            ("HTTP 500", "H T T P status five hundred"),
            ("URLs", "U R Ls"),
        ]);
        // §Amendment 5.
        assert_spoken(&[
            ("IPv4", "I P version four"),
            ("(IPv6).", "(I P version six)."),
        ]);
        assert_spoken(&[
            ("sleep(5).", "sleep, with five."),
            ("s.charCodeAt(i)", "s dot char code at, with index i"),
            ("Vec<HashMap<K, V>>", "Vec of hash map of K and V"),
            ("f(g(x), HTTP)", "f, with g of x, H T T P"),
            (
                "HTTP_PORT parseJSON macOS",
                "H T T P port parse JSON mac O S",
            ),
            (
                "well-known e.g. word(s) IDs SQL NOT",
                "well-known e.g. word(s) IDs SQL NOT",
            ),
            ("Vec<&'a str> f({}) a::", "Vec<&'a str> f({}) a::"),
        ]);
    }

    /// §Amendment 6: a hyphen is never dropped where it may subtract.
    #[test]
    fn t1_e3_a_subtraction_is_never_spoken_as_a_name() {
        assert_spoken(&[
            ("T(n-1) + 1", "T of n minus one plus one"),
            ("O(n-k-1)", "order n minus k minus one"),
            ("f(n+1)", "f of n plus one"),
            ("O(2n), O(2n\u{b2})", "order two n, order two n squared"),
            ("n-1 len-1 n-k-1", "n-1 len-1 n-k-1"),
            ("UTF-8 GPT-4", "UTF-8 GPT-4"),
            ("us-east-1", "us east one"),
            ("f(well-known)", "f, with well-known"),
        ]);
    }

    /// §Amendment 6: after `v`, `^`, or `~` each part is a whole number.
    #[test]
    fn t1_e3_a_prefixed_version_reads_each_part_as_a_number() {
        assert_spoken(&[
            ("v3.10", "version three point ten"),
            ("^3.10 ~3.10", "caret three point ten tilde three point ten"),
            ("v3.10-beta", "version three point ten, beta"),
            ("3.10", "three point one zero"),
            ("v2", "version two"),
        ]);
    }

    /// §Amendment 6: a unit after a range is spoken, and its ends are never
    /// years.
    #[test]
    fn t1_e3_a_range_keeps_its_unit() {
        assert_spoken(&[
            ("1\u{2013}10 ms", "one to ten milliseconds"),
            ("1\u{2013}10ms", "one to ten milliseconds"),
            ("10\u{2013}20%", "ten to twenty percent"),
            (
                "2000\u{2013}3000 MB",
                "two thousand to three thousand megabytes",
            ),
            ("1-10 ms", "1-10 ms"),
        ]);
    }

    /// Each limit, on both of its sides.
    #[test]
    fn t1_e3_each_limit_holds_at_its_boundary() {
        assert_spoken(&[
            ("HTTP 99", "H T T P ninety-nine"),
            ("HTTP 100", "H T T P status one hundred"),
            ("HTTP 599", "H T T P status five ninety-nine"),
            ("HTTP 600", "H T T P six hundred"),
            ("1899-12-31", "1899-12-31"),
            ("1900-01-01", "January first, nineteen hundred"),
            ("2099-12-31", "December thirty-first, twenty ninety-nine"),
            ("2100-01-01", "2100-01-01"),
        ]);
        let longest = "a".repeat(MAX_EXPRESSION_BYTES - "f(b, )".len());
        assert_eq!(
            speak(&format!("f(b, {longest})")),
            format!("f, with b, {longest}")
        );
        let too_long = format!("f(b, {longest}a)");
        assert_eq!(speak(&too_long), too_long);
    }

    /// §Amendment 6: a URL is found wherever it sits, under every policy, and
    /// nothing past its host is ever spoken.
    #[test]
    fn t1_e3_a_url_inside_other_text_follows_the_policy() {
        /// The source, then its speech under `domain`, `describe`, and `omit`.
        const CASES: [[&str; 4]; 9] = [
            [
                "fetch(https://user:pw@a.io/p?token=abc).",
                "fetch, with a dot io.",
                "fetch, with a link to a dot io.",
                "fetch.",
            ],
            [
                "fetch(https://a.io/p).then(x)",
                "fetch(a dot io).then(x)",
                "fetch(a link to a dot io).then(x)",
                "fetch().then(x)",
            ],
            [
                "get(https://a.io, x)",
                "get, with a dot io, x",
                "get, with a link to a dot io, x",
                "get, with x",
            ],
            [
                "get(x, https://a.io)",
                "get, with x, a dot io",
                "get, with x, a link to a dot io",
                "get, with x",
            ],
            [
                "url:https://a.io/x?k=v end",
                "url:a dot io end",
                "url:a link to a dot io end",
                "url: end",
            ],
            [
                "see HTTPS://A.io/x",
                "see a dot io",
                "see a link to a dot io",
                "see",
            ],
            [
                "see https://my_host.io/a?token=abc",
                "see my host dot io",
                "see a link to my host dot io",
                "see",
            ],
            [
                "see https://[::1]:80/x?token=abc",
                "see a link",
                "see a link",
                "see",
            ],
            [
                "see the https:// prefix",
                "see the https:// prefix",
                "see the https:// prefix",
                "see the https:// prefix",
            ],
        ];
        for [source, expected @ ..] in CASES {
            let policies = [UrlPolicy::Domain, UrlPolicy::Describe, UrlPolicy::Omit];
            for (urls, expected) in policies.into_iter().zip(expected) {
                let lexicon = &Lexicon::default();
                let said = English { lexicon, urls }.speak(source);
                assert_eq!(said, expected, "{urls:?} of {source:?}");
            }
        }
    }

    /// Omitting a URL leaves the punctuation around it whole.
    #[test]
    fn t1_e3_an_omitted_url_leaves_no_stray_punctuation() {
        for (source, expected) in [
            ("Read \"https://a.io,\" she said.", "Read, she said."),
            ("(See https://a.io, https://b.io)", "(See)"),
            ("(See https://a.io/x_(y).)", "(See.)"),
            ("Use x (https://a.io), then y.", "Use x, then y."),
            ("\"https://a.io is good\"", "\"is good\""),
        ] {
            let (lexicon, urls) = (&Lexicon::default(), UrlPolicy::Omit);
            assert_eq!(
                English { lexicon, urls }.speak(source),
                expected,
                "source {source:?}"
            );
        }
    }

    /// §Amendment 6: a degree is left as written, and a short member of a
    /// longer name is still spoken.
    #[test]
    fn t1_e3_an_academic_degree_is_not_read_as_a_name() {
        assert_spoken(&[
            ("A Ph.D. student,", "A Ph.D. student,"),
            ("(Ph.D.), Ph.D", "(Ph.D.), Ph.D"),
            ("Ph.D.s Ph.Ds PhD PhDs", "Ph.D.s Ph.Ds PhD PhDs"),
            ("M.Sc. B.Sc. Ed.D.", "M.Sc. B.Sc. Ed.D."),
            ("Math.E", "math dot e"),
            ("Foo.Bar", "foo dot bar"),
            ("os.Sc", "os dot sc"),
        ]);
    }

    /// A URL speaks its host, and never its path, query, or credentials.
    #[test]
    fn t1_e3_a_url_speaks_only_its_host() {
        assert_spoken(&[
            ("https://example.com/docs?page=2", "example dot com"),
            ("(https://www.a-1.io/x_(y)).", "(a one dot io)."),
            ("http://localhost:8080/", "localhost"),
            (
                "http://127.0.0.1",
                "one hundred twenty-seven dot zero dot zero dot one",
            ),
            ("https://user:secret@example.com", "example dot com"),
        ]);
    }

    /// Every cardinal shape, against words written out by hand.
    #[test]
    fn t1_e3_cardinals_are_spoken_in_words() {
        const CASES: [(u64, &str); 8] = [
            (0, "zero"),
            (19, "nineteen"),
            (20, "twenty"),
            (21, "twenty-one"),
            (100, "one hundred"),
            (1_001, "one thousand one"),
            (1_000_000, "one million"),
            (
                999_999_999_999_999,
                "nine hundred ninety-nine trillion nine hundred ninety-nine billion nine \
                 hundred ninety-nine million nine hundred ninety-nine thousand nine hundred \
                 ninety-nine",
            ),
        ];
        for (number, expected) in CASES {
            assert_eq!(cardinal(number), expected);
        }
    }
}
