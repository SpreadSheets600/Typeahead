use std::{collections::HashSet, path::Path};

use crate::{
    charlm::CharLm,
    edit,
    model::Model,
    model::Suggestion,
    predict,
    spell::Speller,
    store::Store,
    tokenize::{is_word, tokenize},
};

/// Save to disk after this many learned lines.
const SAVE_EVERY: u32 = 10;
/// Shorter words are too ambiguous to autocorrect safely.
const MIN_AUTOCORRECT_LEN: usize = 4;

#[derive(PartialEq)]
enum Last {
    Typing,
    Backspace,
    Applied,
}

/// An editing session: the text buffer plus autocomplete, autocorrect, undo and learning.
/// The UI only forwards keys to this and renders `text()` and `suggestions()`.
// shortcut: the cursor is always at the end of the text, add real cursor movement when the editor needs it.
pub struct Session {
    model: Model,
    lm: CharLm,
    store: Store,
    speller: Speller,
    known: HashSet<String>,
    text: String,
    history: Vec<String>,
    /// Text before this byte offset has already been learned.
    committed: usize,
    last: Option<Last>,
    unsaved: u32,
}

impl Session {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let store = Store::open(path)?;
        let model = store.load()?;
        Ok(Self::new(model, store))
    }

    // shortcut: the speller index is built once here and not rebuilt as you teach it, so words learned this run are never corrected but also never offered as corrections until restart.
    pub fn new(model: Model, store: Store) -> Self {
        let vocab = model.vocab();
        Self {
            known: vocab.keys().cloned().collect(),
            speller: Speller::new(vocab),
            lm: CharLm::bundled(),
            model,
            store,
            text: String::new(),
            history: Vec::new(),
            committed: 0,
            last: None,
            unsaved: 0,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn vocab_size(&self) -> usize {
        self.known.len()
    }

    pub fn suggestions(&self, k: usize) -> Vec<Suggestion> {
        let line_start = self.text.rfind('\n').map_or(0, |i| i + 1);
        predict::suggest(&self.model, &self.lm, &self.text[line_start..], k)
    }

    fn snapshot(&mut self) {
        self.history.push(self.text.clone());
    }

    /// Types text. A space or punctuation after a misspelled word corrects it (backspace right after reverts).
    pub fn insert(&mut self, s: &str) {
        let Some(first) = s.chars().next() else {
            return;
        };
        let starts_word = first.is_alphanumeric() && !self.text.ends_with(char::is_alphanumeric);
        if starts_word || s.chars().count() > 1 {
            self.snapshot();
        }
        let ends_sentence = matches!(first, ' ' | '.' | ',' | '!' | '?' | ';' | ':');
        let corrected = ends_sentence && s.chars().count() == 1 && self.autocorrect();
        self.text.push_str(s);
        self.last = Some(if corrected {
            Last::Applied
        } else {
            Last::Typing
        });
    }

    fn autocorrect(&mut self) -> bool {
        if !self.text.ends_with(char::is_alphanumeric) {
            return false;
        }
        let word_start = self
            .text
            .rfind(|c: char| !c.is_alphanumeric() && c != '\'')
            .map_or(0, |i| {
                i + self.text[i..].chars().next().map_or(1, char::len_utf8)
            });
        let word = &self.text[word_start..];
        let before = self.text[..word_start].trim_end();
        let at_sentence_start = before.is_empty() || before.ends_with(['.', '!', '?']);
        let skip = word.chars().count() < MIN_AUTOCORRECT_LEN
            || word.chars().any(|c| c.is_ascii_digit())
            || word.chars().skip(1).any(char::is_uppercase)
            || (word.starts_with(char::is_uppercase) && !at_sentence_start)
            || self.known.contains(&word.to_lowercase());
        if skip {
            return false;
        }
        let fixed = predict::best_in_context(&self.speller, &self.lm, word, before)
            .or_else(|| self.speller.correct(word));
        let Some(fixed) = fixed else {
            return false;
        };
        self.snapshot();
        self.text.truncate(word_start);
        self.text.push_str(&fixed);
        true
    }

    /// Backspace deletes a character, or reverts the correction/suggestion just applied.
    pub fn backspace(&mut self) {
        if self.last == Some(Last::Applied) {
            return self.undo();
        }
        if self.last != Some(Last::Backspace) {
            self.snapshot();
        }
        if self.text.len() > self.committed {
            self.text.pop();
        }
        self.last = Some(Last::Backspace);
    }

    /// Accepts the nth (0-based) suggestion.
    pub fn accept(&mut self, n: usize) -> bool {
        let Some(s) = self.suggestions(n + 1).into_iter().nth(n) else {
            return false;
        };
        self.snapshot();
        self.text = edit::accept(&self.text, &s.text);
        self.last = Some(Last::Applied);
        true
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.history.pop() {
            self.text = prev;
            self.committed = self.committed.min(self.text.len());
            self.last = None;
        }
    }

    /// Ends the line: corrects the last word, then learns the line.
    pub fn newline(&mut self) {
        self.snapshot();
        self.autocorrect();
        self.text.push('\n');
        self.learn_pending();
        self.last = None;
    }

    fn learn_pending(&mut self) {
        let pending = self.text[self.committed..].to_string();
        self.committed = self.text.len();
        if pending.trim().is_empty() {
            return;
        }
        self.known.extend(
            tokenize(&pending)
                .into_iter()
                .filter(|t| is_word(t))
                .map(|t| t.to_lowercase()),
        );
        self.model.learn(&pending);
        self.unsaved += 1;
        if self.unsaved >= SAVE_EVERY {
            self.save();
        }
    }

    /// Learns whatever is still pending and writes everything to disk. Call on exit.
    pub fn save(&mut self) {
        self.learn_pending_if_dirty();
        if let Err(e) = self.store.save(&self.model) {
            eprintln!("could not save: {e}");
        }
        self.unsaved = 0;
    }

    fn learn_pending_if_dirty(&mut self) {
        if self.text.len() > self.committed {
            self.learn_pending();
        }
    }
}
