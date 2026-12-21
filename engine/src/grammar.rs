//! Grammar slips in a finished sentence, from harper-core's rules. Spelling is left to `Speller`
//! and style advice is dropped: only plain mistakes are reported.
use harper_core::{
    Dialect, Document,
    linting::{Lint, LintGroup, LintKind, Linter, Suggestion},
    spell::FstDictionary,
};

use crate::Lexicon;

/// From this share of Hindi or Bengali words up, a sentence is taken as Hinglish or Banglish and
/// left alone, so it is never "corrected" into broken English. Unknown words, often typos, do not
/// count against English.
const MAX_ROMANIZED: f32 = 0.25;

/// One fix: replace bytes `start..end` of the sentence with `replacement`.
#[derive(Debug, PartialEq)]
pub struct Fix {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
    pub message: String,
}

pub struct Grammar {
    linter: LintGroup,
    lexicon: Lexicon,
}

impl Default for Grammar {
    fn default() -> Self {
        Self {
            linter: LintGroup::new_curated(FstDictionary::curated(), Dialect::Indian),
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
        let chars: Vec<char> = sentence.chars().collect();
        let mut lints: Vec<Lint> = self
            .linter
            .lint(&Document::new_plain_english_curated(sentence))
            .into_iter()
            .filter(|lint| is_mistake(lint.lint_kind))
            .collect();
        lints.sort_by_key(|lint| (lint.span.start, lint.priority));

        let byte = |at: usize| chars[..at].iter().map(|c| c.len_utf8()).sum::<usize>();
        let mut fixes: Vec<Fix> = Vec::new();
        for lint in lints {
            let (start, end) = (byte(lint.span.start), byte(lint.span.end));
            if fixes.last().is_some_and(|last| start < last.end) {
                continue;
            }
            let Some(suggestion) = lint.suggestions.first() else {
                continue;
            };
            let replacement = match suggestion {
                Suggestion::ReplaceWith(text) => text.iter().collect(),
                Suggestion::Remove => String::new(),
                Suggestion::InsertAfter(text) => {
                    format!(
                        "{}{}",
                        &sentence[start..end],
                        text.iter().collect::<String>()
                    )
                }
            };
            fixes.push(Fix {
                start,
                end,
                replacement,
                message: lint.message,
            });
        }
        fixes
    }

    fn mostly_english(&self, sentence: &str) -> bool {
        let words: Vec<String> = sentence
            .split(|c: char| !c.is_alphabetic() && c != '\'')
            .filter(|w| w.chars().any(char::is_alphabetic))
            .map(str::to_lowercase)
            .collect();
        let romanized = words
            .iter()
            .filter(|w| self.lexicon.romanized(w).is_some())
            .count();
        !words.is_empty() && (romanized as f32) < MAX_ROMANIZED * words.len() as f32
    }
}

/// Everything but spelling, which `Speller` owns, and advice that is not a mistake. Harper
/// files some plain mistakes, like "a apple", as `Miscellaneous`, so those stay.
fn is_mistake(kind: LintKind) -> bool {
    !matches!(
        kind,
        LintKind::Spelling
            | LintKind::Style
            | LintKind::Enhancement
            | LintKind::Readability
            | LintKind::Redundancy
            | LintKind::Regionalism
            | LintKind::Formatting
    )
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
        assert_ne!(fixed("This is is a test."), "This is is a test.");
        // Typos must not make a sentence look like Hinglish.
        assert_ne!(
            fixed("Apprently it was but but fine."),
            "Apprently it was but but fine."
        );
    }

    #[test]
    fn leaves_correct_english_alone() {
        let ok = "I went to the market yesterday and bought some vegetables.";
        assert_eq!(Grammar::default().check(ok), Vec::new());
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
