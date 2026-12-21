use crate::{Lexicon, spell::match_case};

const MAX_ROMANIZED: f32 = 0.25;

const REPEATS_OK: &[&str] = &["that", "had", "very", "so", "no", "ha", "bye"];

const MODALS: &[&str] = &["could", "should", "would", "must", "might"];

const CONSONANT_SOUND: &[&str] = &[
    "uni", "use", "usu", "usa", "ura", "ure", "uti", "eu", "one", "once", "ewe", "ubiq",
];

const AGREEMENT: &[(&[&str], &str, &str)] = &[
    (&["he", "she", "it"], "have", "has"),
    (&["he", "she", "it"], "are", "is"),
    (&["he", "she", "it"], "do", "does"),
    (&["he", "she", "it"], "don't", "doesn't"),
    (&["i"], "is", "am"),
    (&["i"], "are", "am"),
    (&["i"], "has", "have"),
    (&["i"], "does", "do"),
    (&["i"], "doesn't", "don't"),
    (&["you", "we", "they"], "is", "are"),
    (&["you", "we", "they"], "was", "were"),
    (&["you", "we", "they"], "has", "have"),
    (&["you", "we", "they"], "does", "do"),
    (&["you", "we", "they"], "doesn't", "don't"),
];

const CLAUSE_OPENERS: &[&str] = &[
    "and", "but", "so", "because", "that", "when", "if", "then", "while", "since", "though",
];

const SILENT_H: &[&str] = &["hour", "honest", "honor", "honour", "heir"];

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

            if let Some(((prev_start, _), subject)) = prev
                && let Some(verb) = agreeing(&subject.to_lowercase(), &lower)
                && opens_clause(sentence, &words, i - 1, prev_start)
            {
                fixes.push(Fix {
                    start,
                    end,
                    replacement: match_case(word, verb),
                    message: format!("\"{subject} {word}\" is \"{subject} {verb}\""),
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

fn agreeing(subject: &str, verb: &str) -> Option<&'static str> {
    AGREEMENT
        .iter()
        .find(|(subjects, wrong, _)| *wrong == verb && subjects.contains(&subject))
        .map(|(_, _, right)| *right)
}

fn opens_clause(sentence: &str, words: &[(usize, usize)], at: usize, start: usize) -> bool {
    let Some(&(before_start, before_end)) = at.checked_sub(1).and_then(|b| words.get(b)) else {
        return true;
    };
    sentence[before_end..start].contains([',', ';', ':', '.', '!', '?'])
        || CLAUSE_OPENERS.contains(&sentence[before_start..before_end].to_lowercase().as_str())
}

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
        assert_eq!(
            fixed("Apprently it was but but fine."),
            "Apprently it was but fine."
        );
    }

    #[test]
    fn makes_a_verb_agree_with_its_pronoun() {
        assert_eq!(fixed("He have a new car."), "He has a new car.");
        assert_eq!(
            fixed("They was late, and it don't matter."),
            "They were late, and it doesn't matter."
        );
        assert_eq!(
            fixed("I is ready but she are not."),
            "I am ready but she is not."
        );
    }

    #[test]
    fn leaves_questions_and_objects_alone() {
        for ok in [
            "Does he have a car?",
            "Let it have a rest.",
            "What do they do?",
            "I made them do it.",
        ] {
            assert_eq!(Grammar::default().check(ok), Vec::new(), "{ok}");
        }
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
