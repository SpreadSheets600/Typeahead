//! What is being typed in the foreground app, and the ghost text to offer for it. No OS code here.

use engine::{
    Model, Suggestion,
    charlm::CharLm,
    predict::{self, typed_prefix},
};

/// Completing a word starts after this many typed letters.
const MIN_PREFIX: usize = 2;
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

    fn top(&self) -> Option<Suggestion> {
        let prefix = typed_prefix(&self.line);
        let typing_word = prefix.chars().count() >= MIN_PREFIX;
        let next_word = prefix.is_empty()
            && self.line.ends_with(' ')
            && self
                .model
                .suggest(&self.line, 1)
                .first()
                .is_some_and(|s| s.score >= NEXT_WORD_CONFIDENCE);
        if !typing_word && !next_word {
            return None;
        }
        predict::suggest(&self.model, &self.lm, &self.line, 1)
            .into_iter()
            .next()
    }

    /// The text to show after the caret.
    pub fn ghost(&self) -> Option<String> {
        let top = self.top()?;
        let rest: String = top
            .text
            .chars()
            .skip(typed_prefix(&self.line).chars().count())
            .collect();
        (!rest.is_empty()).then_some(rest)
    }

    /// Takes the ghost text: returns what to type into the app (a word gets a trailing space).
    pub fn accept(&mut self) -> Option<String> {
        let mut rest = self.ghost()?;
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
        let mut t = typing();
        type_str(&mut t, "see you tomo");
        assert_eq!(t.ghost().as_deref(), Some("rrow"));
        assert_eq!(t.accept().as_deref(), Some("rrow "));
        // Right after accepting, the next word is offered.
        assert_eq!(t.ghost().as_deref(), Some("at"));
    }

    #[test]
    fn stays_quiet_for_one_letter_and_after_reset() {
        let mut t = typing();
        type_str(&mut t, "see you t");
        assert_eq!(t.ghost(), None);
        t.reset();
        assert!(t.is_empty());
    }

    #[test]
    fn offers_a_confident_next_word() {
        let mut t = typing();
        type_str(&mut t, "thanks so much for ");
        assert_eq!(t.ghost().as_deref(), Some("your"));
    }

    #[test]
    fn enter_learns_only_when_allowed() {
        let mut t = typing();
        type_str(&mut t, "zebra crossing");
        t.enter(false);
        type_str(&mut t, "zebr");
        assert_eq!(t.ghost(), None);
        type_str(&mut t, "a crossing");
        t.enter(true);
        type_str(&mut t, "zebr");
        assert_eq!(t.ghost().as_deref(), Some("a"));
    }
}
