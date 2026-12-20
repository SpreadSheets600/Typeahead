use crate::predict::typed_prefix;

const YOURE: &[&str] = &[
    "welcome", "going", "doing", "being", "not", "so", "very", "right", "wrong", "gonna",
    "getting", "coming", "always", "a", "an", "the",
];

const ITS: &[&str] = &[
    "a", "an", "the", "not", "been", "going", "very", "so", "just", "also", "okay", "ok", "fine",
    "true", "about", "all", "my", "our", "what", "because", "never", "really", "too", "now",
];

const THEYRE: &[&str] = &["going", "gonna", "coming", "getting", "doing"];
const THERE_BE: &[&str] = &["is", "are", "was", "were"];
const PLURAL_SUBJECTS: &[&str] = &["we", "they", "you"];
const SINGULAR_SUBJECTS: &[&str] = &["he", "she", "it"];

const NOT_DOUBLED: &[&str] = &[
    "the", "a", "an", "to", "of", "and", "in", "is", "it", "for", "on", "at", "my", "with", "but",
    "or", "so", "be", "was", "are", "as", "by", "from", "you", "we", "they", "this", "if",
];
const COMPARATIVES: &[&str] = &[
    "more", "less", "better", "worse", "rather", "bigger", "smaller", "faster", "larger",
    "greater", "higher", "lower",
];
/// Shell and tool commands that are not English words. Words like "cat" or "type" are left out:
/// they are real words and must still be capitalised at the start of a sentence.
const COMMANDS: &[&str] = &[
    "cd",
    "ls",
    "pwd",
    "rm",
    "mv",
    "cp",
    "mkdir",
    "rmdir",
    "git",
    "gh",
    "npm",
    "npx",
    "pnpm",
    "yarn",
    "bun",
    "cargo",
    "rustc",
    "rustup",
    "pip",
    "pip3",
    "python",
    "python3",
    "node",
    "deno",
    "docker",
    "kubectl",
    "sudo",
    "apt",
    "brew",
    "curl",
    "wget",
    "ssh",
    "scp",
    "grep",
    "sed",
    "awk",
    "chmod",
    "chown",
    "cls",
    "ipconfig",
    "winget",
    "vim",
    "nvim",
    "nano",
    "uv",
    "ruff",
    "tmux",
    "ffmpeg",
    "adb",
    "wsl",
    "powershell",
    "cmd",
    "tar",
    "unzip",
];

pub fn is_command(word: &str) -> bool {
    COMMANDS.contains(&word.to_lowercase().as_str())
}

const WHETHER_AFTER: &[&str] = &["see", "know", "ask", "wonder", "decide", "unsure", "check"];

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
        _ if w == "weather" && WHETHER_AFTER.contains(&p.as_str()) => Some(text(&p, "whether")),
        _ if w == "then" && COMPARATIVES.contains(&p.as_str()) => Some(text(&p, "than")),
        "there" | "their" if THEYRE.contains(&w.as_str()) => Some(text("they're", word)),
        "their" if THERE_BE.contains(&w.as_str()) => Some(text("there", word)),
        "to" if w == "much" || w == "many" => Some(text("too", word)),
        "suppose" if w == "to" => Some(text("supposed", word)),
        _ if PLURAL_SUBJECTS.contains(&p.as_str()) => {
            let verb = match w.as_str() {
                "was" => "were",
                "is" => "are",
                "has" => "have",
                _ => return None,
            };
            Some(text(&p, verb))
        }
        _ if SINGULAR_SUBJECTS.contains(&p.as_str()) && w == "don't" => Some(text(&p, "doesn't")),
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
    let lower_start = word.starts_with(char::is_lowercase) && !is_command(word);
    (capitalise_starts && lower_start && starts_sentence(left, fresh)).then(|| Fix {
        start,
        text: capitalise(word),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(before: &str) -> Option<String> {
        fix(before, true, false, false).map(|f| format!("{}{}", &before[..f.start], f.text))
    }

    #[test]
    fn fixes_confusables_and_agreement() {
        let cases = [
            ("their going", "they're going"),
            ("their are", "there are"),
            ("to much", "too much"),
            ("see weather", "see whether"),
            ("suppose to", "supposed to"),
            ("they was", "they were"),
            ("You is", "You are"),
            ("she don't", "she doesn't"),
            ("your the", "you're the"),
            ("its about", "it's about"),
            ("was was", "was"),
        ];
        for (typed, want) in cases {
            assert_eq!(fixed(typed).as_deref(), Some(want), "{typed}");
        }
    }

    #[test]
    fn leaves_valid_text_alone() {
        for typed in [
            "they were",
            "he don",
            "we are",
            "to be",
            "their car",
            "should he have",
        ] {
            assert_eq!(fixed(typed), None, "{typed}");
        }
    }

    #[test]
    fn capitalises_a_sentence_start_but_not_a_command() {
        assert_eq!(
            fix("hello", false, true, true).map(|f| f.text).as_deref(),
            Some("Hello")
        );
        for command in ["cd", "git", "ls", "sudo", "npm"] {
            assert!(fix(command, false, true, true).is_none(), "{command}");
        }
    }
}
