//! Grammar slips in a finished sentence that rules catch on their own: "a apple", "the the",
//! "could of", and a lowercase first word. Words confused with each other (their/there,
//! your/you're, is/are) need the whole sentence, so the session checks those with the sentence
//! model as you type.
use crate::{Lexicon, spell::match_case};

/// From this share of Hindi or Bengali words up, a sentence is taken as Hinglish or Banglish and
/// left alone, so it is never "corrected" into broken English. Unknown words, often typos, do not
/// count against English.
const MAX_ROMANIZED: f32 = 0.25;

/// Words that are fine twice in a row: "that that", "had had".
const REPEATS_OK: &[&str] = &["that", "had", "very", "so", "no", "ha", "bye"];

const MODALS: &[&str] = &["could", "should", "would", "must", "might"];

/// Words that start with a vowel letter but a consonant sound take "a": "a university".
const CONSONANT_SOUND: &[&str] = &[
    "uni", "use", "usu", "usa", "ura", "ure", "uti", "eu", "one", "once", "ewe", "ubiq",
];

/// Words that start with a silent h take "an": "an hour".
const SILENT_H: &[&str] = &["hour", "honest", "honor", "honour", "heir"];

/// One fix: replace bytes `start..end` of the sentence with `replacement`.
#[derive(Debug, PartialEq)]
pub struct Fix {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
    pub message: String,
}

pub struct Grammar {
    lexicon: Lexicon,
}

impl Default for Grammar {
    fn default() -> Self {
        Self {
            lexicon: Lexicon::bundled(),
        }
    }
}

impl Grammar {
    /// The fixes for a finished sentence, in order and never overlapping.
    pub fn check(&mut self, sentence: &str) -> Vec<Fix> {
        if !self.mostly_english(sentence) {
            return Vec::new();
        }
        let words = spans(sentence);
        let mut fixes = Vec::new();
        for (i, &(start, end)) in words.iter().enumerate() {
            let word = &sentence[start..end];
            let lower = word.to_lowercase();
            let prev = i
                .checked_sub(1)
                .map(|p| (words[p], &sentence[words[p].0..words[p].1]));
            let next = words.get(i + 1).map(|&(s, e)| &sentence[s..e]);

            if let Some(((_, prev_end), prev)) = prev
                && prev.eq_ignore_ascii_case(word)
                && sentence[prev_end..start].trim().is_empty()
                && !REPEATS_OK.contains(&lower.as_str())
            {
                fixes.push(Fix {
                    start: prev_end,
                    end,
                    replacement: String::new(),
                    message: format!("\"{word}\" is repeated"),
                });
                continue;
            }
            let after_modal =
                prev.is_some_and(|(_, p)| MODALS.contains(&p.to_lowercase().as_str()));
            if lower == "of" && after_modal {
                fixes.push(Fix {
                    start,
                    end,
                    replacement: match_case(word, "have"),
                    message: "\"could of\" is \"could have\"".into(),
                });
                continue;
            }

            let mut fixed = word.to_string();
            if matches!(lower.as_str(), "a" | "an")
                && let Some(next) = next
                && next.starts_with(|c: char| c.is_ascii_lowercase())
                && !matches!(next, "a" | "an")
            {
                fixed = match_case(word, article_for(next));
            }
            let lowercase_start = i == 0
                && word.bytes().all(|b| b.is_ascii_lowercase())
                && sentence[..start].trim().is_empty()
                && self.lexicon.english(word).is_some();
            if lowercase_start {
                fixed = match_case("A", &fixed);
            }
            if fixed != word {
                fixes.push(Fix {
                    start,
                    end,
                    replacement: fixed,
                    message: "article or capital".into(),
                });
            }
        }
        fixes
    }

    fn mostly_english(&self, sentence: &str) -> bool {
        let words: Vec<String> = spans(sentence)
            .into_iter()
            .map(|(s, e)| sentence[s..e].to_lowercase())
            .collect();
        let romanized = words
            .iter()
            .filter(|w| self.lexicon.romanized(w).is_some())
            .count();
        !words.is_empty() && (romanized as f32) < MAX_ROMANIZED * words.len() as f32
    }
}

/// "a" or "an" for the word after it, by its first sound.
fn article_for(next: &str) -> &'static str {
    let lower = next.to_lowercase();
    let starts = |list: &[&str]| list.iter().any(|p| lower.starts_with(p));
    if starts(SILENT_H) {
        "an"
    } else if starts(CONSONANT_SOUND) {
        "a"
    } else if lower.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    }
}

/// Byte ranges of the words in `text`: letters, with apostrophes inside a word.
fn spans(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_alphabetic() || (c == '\'' && start.is_some()) {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            out.push((s, i));
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(sentence: &str) -> String {
        let mut out = sentence.to_string();
        for fix in Grammar::default().check(sentence).iter().rev() {
            out.replace_range(fix.start..fix.end, &fix.replacement);
        }
        out
    }

    #[test]
    fn fixes_plain_grammar_slips() {
        assert_eq!(fixed("I ate a apple today."), "I ate an apple today.");
        assert_eq!(fixed("This is is a test."), "This is a test.");
        assert_eq!(fixed("You could of asked."), "You could have asked.");
        assert_eq!(
            fixed("it was an university, not a hour."),
            "It was a university, not an hour."
        );
        // Typos must not make a sentence look like Hinglish.
        assert_eq!(
            fixed("Apprently it was but but fine."),
            "Apprently it was but fine."
        );
    }

    #[test]
    fn leaves_correct_english_alone() {
        let ok = "I went to the market yesterday and bought some vegetables.";
        assert_eq!(Grammar::default().check(ok), Vec::new());
        assert_eq!(Grammar::default().check("That that is fine."), Vec::new());
    }

    #[test]
    fn leaves_hinglish_and_banglish_alone() {
        for line in [
            "kal main office jaunga yaar, bahut kaam hai.",
            "ami kal bari jabo, tumi ki korcho?",
        ] {
            assert_eq!(Grammar::default().check(line), Vec::new(), "{line}");
        }
    }
}
