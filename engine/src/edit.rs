use std::ops::Range;

use crate::{spell::Speller, tokenize::is_word};

/// Byte ranges of words, excluding surrounding apostrophes used as quotes.
fn word_spans(text: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        let in_word = c.is_alphanumeric() || c == '\'';
        match (in_word, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                spans.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    spans
        .into_iter()
        .filter_map(|r| {
            let w = &text[r.clone()];
            let trimmed = w.trim_start_matches('\'');
            let lead = w.len() - trimmed.len();
            let trimmed = trimmed.trim_end_matches('\'');
            (!trimmed.is_empty()).then(|| r.start + lead..r.start + lead + trimmed.len())
        })
        .collect()
}

/// Applies an accepted suggestion: replaces the word being typed, or appends after finished text.
pub fn accept(before: &str, suggestion: &str) -> String {
    let keep = if before.ends_with(char::is_alphanumeric) {
        word_spans(before).last().map_or(before.len(), |r| r.start)
    } else {
        before.len()
    };
    let space = if is_word(suggestion) { " " } else { "" };
    format!("{}{suggestion}{space}", &before[..keep])
}

pub fn correct_text(speller: &Speller, text: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    for span in word_spans(text) {
        out.push_str(&text[last..span.start]);
        let word = &text[span.clone()];
        out.push_str(&speller.correct(word).unwrap_or_else(|| word.to_string()));
        last = span.end;
    }
    out.push_str(&text[last..]);
    out
}

/// Corrects only the last word of `before`; None if nothing changes.
pub fn fix_last_word(speller: &Speller, before: &str) -> Option<String> {
    let span = word_spans(before).pop()?;
    let fixed = speller.correct(&before[span.clone()])?;
    Some(format!(
        "{}{fixed}{}",
        &before[..span.start],
        &before[span.end..]
    ))
}
