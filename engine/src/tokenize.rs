/// Start-of-sentence marker used as n-gram context.
pub const BOS: &str = "<s>";

/// Punctuation worth predicting; markdown and code symbols are dropped.
const PROSE_PUNCT: &str = ".,!?;:()\"-";

/// Splits text into words (keeping case and inner apostrophes) and single punctuation tokens.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        if !c.is_alphanumeric() {
            if PROSE_PUNCT.contains(c) {
                tokens.push(c.to_string());
            }
            continue;
        }
        let mut word = String::from(c);
        while let Some(&n) = chars.peek() {
            if n.is_alphanumeric() {
                word.push(n);
                chars.next();
                continue;
            }
            let mut ahead = chars.clone();
            ahead.next();
            let apostrophe_in_word = n == '\'' && ahead.next().is_some_and(char::is_alphanumeric);
            if !apostrophe_in_word {
                break;
            }
            word.push(n);
            chars.next();
        }
        tokens.push(word);
    }
    tokens
}

/// Prepends BOS and re-inserts it after every sentence terminator.
pub fn with_boundaries(tokens: &[String]) -> Vec<String> {
    let mut seq = vec![BOS.to_string()];
    for t in tokens {
        seq.push(t.clone());
        if matches!(t.as_str(), "." | "!" | "?") {
            seq.push(BOS.to_string());
        }
    }
    seq
}

pub fn is_word(token: &str) -> bool {
    token.chars().next().is_some_and(char::is_alphanumeric)
}
