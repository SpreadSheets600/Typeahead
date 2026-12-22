use std::{collections::HashMap, sync::LazyLock};

pub static TOKENS: LazyLock<Tokens> = LazyLock::new(Tokens::bundled);

const MAX_WORD_CHARS: usize = 100;

pub struct Tokens {
    ids: HashMap<&'static str, i64>,
    pub list: Vec<&'static str>,
    pub unk: i64,
    pub cls: i64,
    pub sep: i64,
    pub mask: i64,
}

impl Tokens {
    fn bundled() -> Self {
        let list: Vec<&str> = include_str!("../assets/vocab.txt").lines().collect();
        let ids: HashMap<&str, i64> = list
            .iter()
            .enumerate()
            .map(|(i, t)| (*t, i as i64))
            .collect();
        let (unk, cls, sep, mask) = (ids["[UNK]"], ids["[CLS]"], ids["[SEP]"], ids["[MASK]"]);
        Self {
            ids,
            list,
            unk,
            cls,
            sep,
            mask,
        }
    }

    pub fn pieces(&self, text: &str) -> Vec<i64> {
        let lower = text.to_lowercase();
        let mut out = Vec::new();
        for word in words(&lower) {
            self.word_pieces(word, &mut out);
        }
        out
    }

    fn word_pieces(&self, word: &str, out: &mut Vec<i64>) {
        if word.chars().count() > MAX_WORD_CHARS {
            out.push(self.unk);
            return;
        }
        let (mut start, mut found) = (0, Vec::new());
        while start < word.len() {
            let mut end = word.len();
            let id = loop {
                let piece = &word[start..end];
                let key = if start == 0 {
                    piece.to_string()
                } else {
                    format!("##{piece}")
                };
                if let Some(&id) = self.ids.get(key.as_str()) {
                    break Some(id);
                }
                match piece.char_indices().last() {
                    Some((i, _)) if i > 0 => end = start + i,
                    _ => break None,
                }
            };
            let Some(id) = id else {
                out.push(self.unk);
                return;
            };
            found.push(id);
            start = end;
        }
        out.extend(found);
    }
}

fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_alphanumeric() {
            start.get_or_insert(i);
            continue;
        }
        if let Some(s) = start.take() {
            out.push(&text[s..i]);
        }
        if !c.is_whitespace() {
            out.push(&text[i..i + c.len_utf8()]);
        }
    }
    if let Some(s) = start {
        out.push(&text[s..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_text_like_bert() {
        assert_eq!(words("it's fine, ok"), ["it", "'", "s", "fine", ",", "ok"]);
        let pieces = TOKENS.pieces("networks");
        assert!(!pieces.is_empty() && !pieces.contains(&TOKENS.unk));
    }
}
