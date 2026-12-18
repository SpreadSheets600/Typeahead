//! Emoji for words: type `lol` and 😂 is offered next to the word suggestions.

use std::{collections::HashMap, sync::OnceLock};

fn table() -> &'static HashMap<&'static str, Vec<&'static str>> {
    static TABLE: OnceLock<HashMap<&'static str, Vec<&'static str>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("../assets/emoji.txt")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(word, emoji)| (word, emoji.split(' ').collect()))
            .collect()
    })
}

/// The emoji for a word, best first (empty for most words).
pub fn for_word(word: &str) -> &'static [&'static str] {
    table()
        .get(word.to_lowercase().as_str())
        .map_or(&[], Vec::as_slice)
}

fn names() -> &'static Vec<(&'static str, &'static str)> {
    static NAMES: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<(&str, &str)> = include_str!("../assets/emoji_names.txt")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        // Shortest names first, so `;cry` finds the plain crying face before the loud one.
        names.sort_by_key(|(name, _)| name.len());
        names
    })
}

/// The `;query` being typed at the end of `line`, as (byte index of the `;`, the query): a `;` that starts the line or a
/// word, then a name such as `crying face`. Anything else (`a;b`, `;)`, `; x`) is not one.
pub fn trigger(line: &str) -> Option<(usize, &str)> {
    let at = line.rfind(';')?;
    let query = &line[at + 1..];
    let starts_word = line[..at].chars().last().is_none_or(char::is_whitespace);
    let plain = query
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '\'');
    let named = query.starts_with(|c: char| c.is_ascii_alphanumeric());
    (starts_word && plain && named && query.len() <= 30).then_some((at, query.trim_end()))
}

/// Emoji whose name has every word of the query as the start of one of its words (or whose keyword is the query), best first.
pub fn search(query: &str, limit: usize) -> Vec<&'static str> {
    let query = query.to_lowercase();
    let wanted: Vec<&str> = query.split_whitespace().collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<&'static str> = for_word(&query).to_vec();
    for (name, glyph) in names() {
        let words: Vec<&str> = name.split([' ', '-']).collect();
        if wanted
            .iter()
            .all(|w| words.iter().any(|n| n.starts_with(w)))
            && !found.contains(glyph)
        {
            found.push(glyph);
        }
    }
    found.truncate(limit);
    found
}

/// True for an offered emoji, as opposed to a word.
pub fn is_emoji(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| !c.is_ascii() && !c.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_have_emoji_and_most_do_not() {
        assert_eq!(for_word("lol")[0], "😂");
        assert_eq!(for_word("LOL")[0], "😂");
        assert!(for_word("table").is_empty());
        assert!(is_emoji("😂") && !is_emoji("lol") && !is_emoji("é"));
    }

    #[test]
    fn a_semicolon_name_finds_emoji_by_name() {
        assert_eq!(trigger("so ;crying fa"), Some((3, "crying fa")));
        assert_eq!(trigger(";lol "), Some((0, "lol")));
        for not in ["a;b", "wow ;)", "; x", "note: yes;", "plain text"] {
            assert_eq!(trigger(not), None, "{not}");
        }
        assert_eq!(search("crying face", 3)[0], "😢");
        assert_eq!(search("lol", 3)[0], "😂");
        assert!(search("zzzz", 3).is_empty());
    }
}
