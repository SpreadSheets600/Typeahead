//! What is being typed in the foreground app, and the suggestions to offer for it. No OS code here.

use engine::{
    Model,
    charlm::CharLm,
    predict::{self, typed_prefix},
    settings::Settings,
};

/// A next-word guess (nothing typed yet) is only shown when the n-gram model is this sure of it.
const NEXT_WORD_CONFIDENCE: f64 = 0.25;

pub struct Typing {
    model: Model,
    lm: CharLm,
    line: String,
}

impl Typing {
    pub fn new(model: Model) -> Self {
        Self {
            model,
            lm: CharLm::bundled(),
            line: String::new(),
        }
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn push(&mut self, c: char) {
        self.line.push(c);
    }

    pub fn backspace(&mut self) {
        self.line.pop();
    }

    /// The caret moved or the app changed: what was typed no longer leads into the next keystroke.
    pub fn reset(&mut self) {
        self.line.clear();
    }

    /// Enter pressed: learns the finished line (if `learn`) and starts a new one.
    pub fn enter(&mut self, learn: bool) {
        if learn && !self.line.trim().is_empty() {
            self.model.learn(&self.line);
        }
        self.line.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_empty()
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
        Typing::new(m)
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
}
