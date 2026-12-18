use crate::predict::typed_prefix;

const YOURE: &[&str] = &[
    "welcome", "going", "doing", "being", "not", "so", "very", "right", "wrong", "gonna",
    "getting", "coming", "always",
];

const ITS: &[&str] = &[
    "a", "the", "not", "been", "going", "very", "so", "just", "also", "okay", "ok", "fine", "true",
    "been",
];

const NOT_DOUBLED: &[&str] = &[
    "the", "a", "an", "to", "of", "and", "in", "is", "it", "for", "on", "at", "my", "with", "but",
    "or", "so", "be",
];
const COMPARATIVES: &[&str] = &[
    "more", "less", "better", "worse", "rather", "bigger", "smaller", "faster", "larger",
    "greater", "higher", "lower",
];
const MODALS: &[&str] = &["could", "should", "would", "must", "might"];

const SILENT_H: &[&str] = &["hour", "honest", "honor", "honour", "heir"];
const CONSONANT_SOUND: &[&str] = &["one", "once", "eu"];

pub struct Fix {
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
