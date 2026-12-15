//! What is being typed in the foreground app, and the suggestions to offer for it. No OS code here.

use engine::{
    Model, Speller,
    charlm::CharLm,
    dictionary::Dictionary,
    predict::{self, typed_prefix},
    settings::Settings,
};

/// A next-word guess (nothing typed yet) is only shown when the n-gram model is this sure of it.
const NEXT_WORD_CONFIDENCE: f64 = 0.25;

/// Typing this finishes a word, so the word before it is checked.
const SEPARATORS: &str = " ,!?;:";

/// A change to make in the app: delete `erase` characters before the caret, then type `text`.
pub struct Fix {
    pub erase: usize,
    pub text: String,
}

/// The last correction, kept only until the next key so Backspace right after it can take it back.
struct Undo {
    original: String,
    fixed: String,
}

pub struct Typing {
    model: Model,
    lm: CharLm,
    speller: Speller,
    dictionary: Dictionary,
    undo: Option<Undo>,
    line: String,
}

impl Typing {
    pub fn new(model: Model, dictionary: Dictionary) -> Self {
        Self {
            speller: Speller::new(model.vocab()),
            model,
            lm: CharLm::bundled(),
            dictionary,
            undo: None,
            line: String::new(),
        }
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn push(&mut self, c: char) {
        self.undo = None;
        self.line.push(c);
    }

    /// Call right after `push` of a word separator: fixes the word before it if it is a clear slip.
    pub fn autocorrect(&mut self) -> Option<Fix> {
        let sep = self
            .line
            .chars()
            .last()
            .filter(|c| SEPARATORS.contains(*c))?;
        let before = &self.line[..self.line.len() - sep.len_utf8()];
        let word = typed_prefix(before);
        let start = before.len() - word.len();
        // Not inside an address, tag, path or number.
        let after_space = before[..start]
            .chars()
            .last()
            .is_none_or(|c| c.is_whitespace() || "(\"".contains(c));
        if word.is_empty() || !after_space || self.dictionary.contains(word) {
            return None;
        }
        let fixed = self.speller.correct_confident(word)?;
        let original = word.to_string();
        let erase = original.chars().count() + 1;
        self.line.truncate(start);
        self.line.push_str(&fixed);
        self.line.push(sep);
        let text = format!("{fixed}{sep}");
        self.undo = Some(Undo { original, fixed });
        Some(Fix { erase, text })
    }

    /// Backspace pressed. Right after a correction it takes the correction back and remembers the word as yours,
    /// otherwise it just deletes a character.
    pub fn backspace(&mut self) -> Option<Fix> {
        let undo = self.undo.take();
        self.line.pop();
        let Undo { original, fixed } = undo?;
        self.line.truncate(self.line.len() - fixed.len());
        self.line.push_str(&original);
        if let Err(e) = self.dictionary.add(&original) {
            eprintln!("could not save the dictionary: {e}");
        }
        Some(Fix {
            erase: fixed.chars().count(),
            text: original,
        })
    }

    /// Words learned since startup count as known from now on.
    pub fn refresh_vocabulary(&mut self) {
        self.speller = Speller::new(self.model.vocab());
    }

    /// The caret moved or the app changed: what was typed no longer leads into the next keystroke.
    pub fn reset(&mut self) {
        self.undo = None;
        self.line.clear();
    }

    /// Enter pressed: learns the finished line (if `learn`) and starts a new one.
    pub fn enter(&mut self, learn: bool) {
        self.undo = None;
        if learn && !self.line.trim().is_empty() {
            self.model.learn(&self.line);
            self.refresh_vocabulary();
        }
        self.line.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_empty()
    }

    /// The word being typed right now (empty after a space).
    pub fn typed_word(&self) -> &str {
        typed_prefix(&self.line)
    }

    /// Words to offer for the strip, best first. Empty when nothing is worth showing.
    pub fn suggestions(&self, settings: &Settings) -> Vec<String> {
        let prefix = typed_prefix(&self.line);
        let typing_word = prefix.chars().count() >= settings.min_letters;
        let next_word = settings.next_word
            && prefix.is_empty()
            && self.line.ends_with(' ')
            && self
                .model
                .suggest(&self.line, 1)
                .first()
                .is_some_and(|s| s.score >= NEXT_WORD_CONFIDENCE);
        if !typing_word && !next_word {
            return Vec::new();
        }
        predict::suggest(&self.model, &self.lm, &self.line, settings.suggestions)
            .into_iter()
            .map(|s| s.text)
            .collect()
    }

    /// Takes suggestion `index`: returns what to type into the app (a word gets a trailing space).
    pub fn accept(&mut self, index: usize, settings: &Settings) -> Option<String> {
        self.undo = None;
        let word = self.suggestions(settings).into_iter().nth(index)?;
        let mut rest: String = word
            .chars()
            .skip(typed_prefix(&self.line).chars().count())
            .collect();
        if rest.is_empty() {
            return None;
        }
        if rest.ends_with(char::is_alphanumeric) {
            rest.push(' ');
        }
        self.line.push_str(&rest);
        Some(rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typing() -> Typing {
        let mut m = Model::default();
        for _ in 0..3 {
            m.learn("thanks so much for your help. see you tomorrow at the meeting.");
        }
        let path = std::env::temp_dir().join(format!(
            "typeahead-test-{}-{:?}.txt",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        Typing::new(m, Dictionary::at(path))
    }

    fn type_str(t: &mut Typing, s: &str) {
        s.chars().for_each(|c| t.push(c));
    }

    #[test]
    fn completes_the_word_being_typed() {
        let (mut t, s) = (typing(), Settings::default());
        type_str(&mut t, "see you tomo");
        assert_eq!(
            t.suggestions(&s).first().map(String::as_str),
            Some("tomorrow")
        );
        assert_eq!(t.accept(0, &s).as_deref(), Some("rrow "));
        // Right after accepting, the next word is offered.
        assert_eq!(t.suggestions(&s).first().map(String::as_str), Some("at"));
    }

    #[test]
    fn stays_quiet_below_the_minimum_letters_and_after_reset() {
        let (mut t, mut s) = (typing(), Settings::default());
        type_str(&mut t, "see you t");
        assert!(t.suggestions(&s).is_empty());
        s.min_letters = 1;
        assert!(!t.suggestions(&s).is_empty());
        t.reset();
        assert!(t.is_empty());
    }

    #[test]
    fn offers_a_confident_next_word_unless_turned_off() {
        let (mut t, mut s) = (typing(), Settings::default());
        type_str(&mut t, "thanks so much for ");
        assert_eq!(t.suggestions(&s).first().map(String::as_str), Some("your"));
        s.next_word = false;
        assert!(t.suggestions(&s).is_empty());
    }

    #[test]
    fn shows_at_most_the_requested_number() {
        let (mut t, mut s) = (typing(), Settings::default());
        s.min_letters = 1;
        s.suggestions = 2;
        type_str(&mut t, "t");
        assert_eq!(t.suggestions(&s).len(), 2);
    }

    #[test]
    fn enter_learns_only_when_allowed() {
        let (mut t, s) = (typing(), Settings::default());
        type_str(&mut t, "zebra crossing");
        t.enter(false);
        type_str(&mut t, "zebr");
        assert!(t.suggestions(&s).is_empty());
        type_str(&mut t, "a crossing");
        t.enter(true);
        type_str(&mut t, "zebr");
        assert_eq!(t.suggestions(&s).first().map(String::as_str), Some("zebra"));
    }

    #[test]
    fn fixes_a_slip_when_the_word_is_finished() {
        let mut t = typing();
        type_str(&mut t, "so cna");
        t.push(' ');
        let fix = t.autocorrect().expect("cna is a known slip");
        assert_eq!((fix.erase, fix.text.as_str()), (4, "can "));
    }

    #[test]
    fn leaves_unknown_but_unclear_words_alone() {
        let mut t = typing();
        type_str(&mut t, "so korbo");
        t.push(' ');
        assert!(t.autocorrect().is_none());
    }

    #[test]
    fn backspace_after_a_fix_restores_the_word_and_it_is_never_fixed_again() {
        let mut t = typing();
        type_str(&mut t, "so cna");
        t.push(' ');
        t.autocorrect().unwrap();
        let undo = t.backspace().expect("undo right after the fix");
        assert_eq!((undo.erase, undo.text.as_str()), (3, "cna"));
        t.push(' ');
        assert!(
            t.autocorrect().is_none(),
            "the loop: it must not fix it again"
        );
    }

    #[test]
    fn only_the_first_backspace_after_a_fix_undoes_it() {
        let mut t = typing();
        type_str(&mut t, "so cna");
        t.push(' ');
        t.autocorrect().unwrap();
        t.push('x');
        assert!(t.backspace().is_none());
    }
}
