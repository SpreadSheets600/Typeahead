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
}
