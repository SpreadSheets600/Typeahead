//! Small, safe grammar and capitalisation fixes made when a word is finished. Each rule only fires on a clear case, and
//! a fix is a tail replacement: `before[start..]` becomes `text`.

use crate::predict::typed_prefix;

/// "your welcome" -> "you're welcome": words that follow "you're" and never follow the possessive "your".
const YOURE: &[&str] = &[
    "welcome", "going", "doing", "being", "not", "so", "very", "right", "wrong", "gonna",
    "getting", "coming", "always",
];
/// Same for "it's" and "its".
const ITS: &[&str] = &[
    "a", "the", "not", "been", "going", "very", "so", "just", "also", "okay", "ok", "fine", "true",
    "been",
];
/// Words that are never meant twice in a row ("had had" and "that that" can be, so they are left alone).
const NOT_DOUBLED: &[&str] = &[
    "the", "a", "an", "to", "of", "and", "in", "is", "it", "for", "on", "at", "my", "with", "but",
    "or", "so", "be",
];
const COMPARATIVES: &[&str] = &[
    "more", "less", "better", "worse", "rather", "bigger", "smaller", "faster", "larger",
    "greater", "higher", "lower",
];
const MODALS: &[&str] = &["could", "should", "would", "must", "might"];
/// Written with a consonant but said with a vowel ("an hour"), and the other way round ("a one-off").
const SILENT_H: &[&str] = &["hour", "honest", "honor", "honour", "heir"];
const CONSONANT_SOUND: &[&str] = &["one", "once", "eu"];

pub struct Fix {
    /// Byte offset in `before` where the replaced text starts.
    pub start: usize,
    pub text: String,
}

fn plain(word: &str) -> bool {
    word.chars().count() >= 2 && word.chars().all(|c| c.is_lowercase() || c == '\'')
}

fn with_case_of(model: &str, word: &str) -> String {
    if model.starts_with(char::is_uppercase) {
        capitalise(word)
    } else {
        word.to_string()
    }
}

pub fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// "a" or "an" for what is said next, or None when the first letter doesn't settle it ("u" words, acronyms).
fn article_for(word: &str) -> Option<&'static str> {
    if SILENT_H.iter().any(|h| word.starts_with(h)) {
        return Some("an");
    }
    if CONSONANT_SOUND.iter().any(|c| word.starts_with(c)) {
        return Some("a");
    }
    match word.chars().next()? {
        'a' | 'e' | 'i' | 'o' => Some("an"),
        'u' | 'x' | 'h' | 'l' | 'm' | 'n' | 'r' | 's' | 'f' => None,
        _ => Some("a"),
    }
}

/// The rule that applies to the finished `word` given the word before it, as the text `prev word` should become.
fn pair_fix(prev: &str, word: &str) -> Option<String> {
    let (p, w) = (prev.to_lowercase(), word.to_lowercase());
    if !plain(&w) {
        return None;
    }
    let text = |first: &str, second: &str| format!("{} {second}", with_case_of(prev, first));
    match p.as_str() {
        "a" | "an" => {
            let article = article_for(&w)?;
            (article != p).then(|| text(article, word))
        }
        "your" if YOURE.contains(&w.as_str()) => Some(text("you're", word)),
        "its" if ITS.contains(&w.as_str()) => Some(text("it's", word)),
        _ if p == w && NOT_DOUBLED.contains(&w.as_str()) => Some(prev.to_string()),
        _ if w == "of" && MODALS.contains(&p.as_str()) => Some(text(&p, "have")),
        _ if w == "then" && COMPARATIVES.contains(&p.as_str()) => Some(text(&p, "than")),
        _ => None,
    }
}

/// A word that starts a sentence: after . ! or ? (but not an abbreviation or an ellipsis), or first in a fresh paragraph.
fn starts_sentence(left: &str, fresh: bool) -> bool {
    let trimmed = left.trim_end();
    if trimmed.is_empty() {
        return fresh && left.is_empty();
    }
    if trimmed.len() == left.len() || !trimmed.ends_with(['.', '!', '?']) || trimmed.ends_with("..")
    {
        return false;
    }
    let last = trimmed.rsplit(char::is_whitespace).next().unwrap_or("");
    let inner = &last[..last.len() - 1];
    !(inner.contains('.')
        || matches!(
            last,
            "mr." | "mrs." | "ms." | "dr." | "vs." | "etc." | "no." | "st."
        ))
}

/// What to change now that the word at the end of `before` is finished. `fresh` says the text before it is known to
/// start a paragraph (right after Enter), so the first word of it is a sentence start too.
pub fn fix(before: &str, grammar: bool, capitalise_starts: bool, fresh: bool) -> Option<Fix> {
    let word = typed_prefix(before);
    let start = before.len() - word.len();
    if word.is_empty() || !word.chars().all(|c| c.is_alphabetic() || c == '\'') {
        return None;
    }
    let left = &before[..start];
    if grammar && left.ends_with(' ') {
        let head = left.trim_end();
        let prev = typed_prefix(head);
        let prev_start = head.len() - prev.len();
        let clean_start = head[..prev_start]
            .chars()
            .last()
            .is_none_or(|c| c.is_whitespace());
        let word_like = prev.chars().all(|c| c.is_alphabetic() || c == '\'');
        if let Some(text) = (!prev.is_empty() && clean_start && word_like)
            .then(|| pair_fix(prev, word))
            .flatten()
        {
            let text = if capitalise_starts && starts_sentence(&head[..prev_start], fresh) {
                capitalise(&text)
            } else {
                text
            };
            return Some(Fix {
                start: prev_start,
                text,
            });
        }
    }
    let lower_start = word.starts_with(char::is_lowercase);
    (capitalise_starts && lower_start && starts_sentence(left, fresh)).then(|| Fix {
        start,
        text: capitalise(word),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text after the fix, for the finished last word of `before`.
    fn apply(before: &str) -> String {
        match fix(before, true, true, false) {
            Some(f) => format!("{}{}", &before[..f.start], f.text),
            None => before.to_string(),
        }
    }

    #[test]
    fn a_and_an_follow_the_sound() {
        assert_eq!(apply("it is a apple"), "it is an apple");
        assert_eq!(apply("it is an dog"), "it is a dog");
        assert_eq!(apply("wait an hour"), "wait an hour");
        assert_eq!(apply("wait a hour"), "wait an hour");
        assert_eq!(apply("a university"), "a university");
        assert_eq!(apply("an MBA"), "an MBA");
    }

    #[test]
    fn possessives_and_contractions() {
        assert_eq!(apply("your welcome"), "you're welcome");
        assert_eq!(apply("its not"), "it's not");
        assert_eq!(apply("your name"), "your name");
        assert_eq!(apply("its name"), "its name");
    }

    #[test]
    fn doubled_words_and_could_of() {
        assert_eq!(apply("go to the the"), "go to the");
        assert_eq!(apply("that that"), "that that");
        assert_eq!(apply("i could of"), "i could have");
        assert_eq!(apply("better then"), "better than");
        assert_eq!(apply("and then"), "and then");
    }

    #[test]
    fn sentences_start_with_a_capital() {
        assert_eq!(apply("it works. so"), "it works. So");
        assert_eq!(apply("really? yes"), "really? Yes");
        assert_eq!(apply("see e.g. this"), "see e.g. this");
        assert_eq!(apply("wait... ok"), "wait... ok");
        assert_eq!(apply("version 1.2 beta"), "version 1.2 beta");
        assert_eq!(apply("hello"), "hello");
        assert_eq!(apply("it works.so"), "it works.so");
        assert_eq!(apply("it works. and a apple"), "it works. and an apple");
    }

    #[test]
    fn a_new_paragraph_starts_with_a_capital() {
        let f = fix("hello", true, true, true).unwrap();
        assert_eq!((f.start, f.text.as_str()), (0, "Hello"));
        assert!(fix("hello", true, true, false).is_none());
    }

    #[test]
    fn each_part_can_be_switched_off() {
        assert!(fix("a apple", false, true, false).is_none());
        assert!(fix("it works. so", true, false, false).is_none());
    }
}
