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

        names.sort_by_key(|(name, _)| name.len());
        names
    })
}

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

pub fn is_emoji(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| !c.is_ascii() && !c.is_alphanumeric())
}
