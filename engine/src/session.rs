use std::{
    collections::HashSet,
    path::Path,
    sync::{Arc, RwLock},
};

use crate::{
    charlm::CharLm,
    dictionary::Dictionary,
    edit,
    model::Model,
    model::Suggestion,
    predict,
    settings::{Behaviour, Settings},
    spell::Speller,
    store::Store,
    tokenize::{is_word, tokenize},
};

struct Held {
    start: usize,
    word: String,

    waited: u8,
}

const HOLD_WORDS: u8 = 2;

const SHOWN: usize = 5;

const SAVE_EVERY: u32 = 10;

const MIN_AUTOCORRECT_LEN: usize = 4;

#[derive(PartialEq)]
enum Last {
    Typing,
    Backspace,
    Applied,
}

pub struct SuggestJob {
    model: Arc<RwLock<Model>>,
    lm: Arc<CharLm>,
    line: String,
    k: usize,
    tuning: Settings,
}

impl SuggestJob {
    pub fn run(&self) -> Vec<Suggestion> {
        if self.tuning.emoji
            && let Some((_, query)) = crate::emoji::trigger(&self.line)
        {
            return crate::emoji::search(query, self.tuning.suggestions)
                .into_iter()
                .map(|e| Suggestion {
                    text: e.to_string(),
                    score: 0.0,
                })
                .collect();
        }

        predict::suggest(
            &self.model.read().expect("model lock"),
            &self.lm,
            &self.line,
            self.k + 4,
        )
        .into_iter()
        .filter(|s| self.tuning.allows(&s.text))
        .take(self.k)
        .chain(self.emoji())
        .collect()
    }

    fn emoji(&self) -> impl Iterator<Item = Suggestion> {
        let word = predict::typed_prefix(&self.line);
        let found: &[&str] = if self.tuning.emoji {
            crate::emoji::for_word(word)
        } else {
            &[]
        };
        found
            .iter()
            .take(self.tuning.suggestions)
            .map(|e| Suggestion {
                text: e.to_string(),
                score: 0.0,
            })
    }
}

pub struct Session {
    model: Arc<RwLock<Model>>,
    lm: Arc<CharLm>,
    store: Store,
    speller: Speller,
    known: HashSet<String>,

    declined: HashSet<String>,
    text: String,
    history: Vec<String>,

    committed: usize,
    last: Option<Last>,

    fixed_from: Option<(String, String)>,

    dictionary: Option<Dictionary>,
    autocorrect_on: bool,
    tuning: Settings,
    learning_on: bool,
    held: Option<Held>,
    unsaved: u32,
}

impl Session {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let store = Store::open(path)?;
        let model = store.load()?;
        Ok(Self::new(model, store))
    }

    pub fn new(model: Model, store: Store) -> Self {
        let vocab = model.vocab();
        Self {
            known: vocab.keys().cloned().collect(),
            declined: HashSet::new(),
            speller: Speller::bundled(vocab),
            lm: Arc::new(CharLm::bundled()),
            model: Arc::new(RwLock::new(model)),
            store,
            text: String::new(),
            history: Vec::new(),
            committed: 0,
            last: None,
            fixed_from: None,
            dictionary: None,
            autocorrect_on: true,
            tuning: Settings::default(),
            learning_on: true,
            held: None,
            unsaved: 0,
        }
    }

    pub fn with_dictionary(mut self, dictionary: Dictionary) -> Self {
        let unseen: Vec<&str> = dictionary
            .words()
            .into_iter()
            .filter(|w| !self.known.contains(*w))
            .collect();
        if !unseen.is_empty() {
            self.model
                .write()
                .expect("model lock")
                .learn(&unseen.join("\n"));
            self.known.extend(unseen.iter().map(|w| w.to_string()));
            self.speller = Speller::bundled(self.model.read().expect("model lock").vocab());
        }
        self.declined
            .extend(dictionary.words().into_iter().map(String::from));
        self.dictionary = Some(dictionary);
        self
    }

    pub fn set_tuning(&mut self, settings: &Settings) {
        self.tuning = settings.clone();
    }

    pub fn set_autocorrect(&mut self, on: bool) {
        self.autocorrect_on = on;
    }

    pub fn set_learning(&mut self, on: bool) {
        self.learning_on = on;
    }

    pub fn unknown_word(&self) -> Option<String> {
        let rest = self
            .text
            .strip_suffix(|c: char| !c.is_alphanumeric() && c != '\'')?;
        let word = predict::typed_prefix(rest);
        let plain = word.chars().count() >= 3
            && word.chars().all(|c| c.is_alphabetic() || c == '\'')
            && !word.chars().skip(1).any(char::is_uppercase);
        (plain && !self.known.contains(&word.to_lowercase())).then(|| word.to_string())
    }

    pub fn add_word(&mut self, word: &str) {
        self.adopt(word);
    }

    pub fn last_correction(&self) -> Option<(&str, &str)> {
        let (original, fixed) = self.fixed_from.as_ref()?;
        (self.last == Some(Last::Applied)).then_some((original.as_str(), fixed.as_str()))
    }

    pub fn adopted_words(&self) -> Vec<&str> {
        self.dictionary
            .as_ref()
            .map_or_else(Vec::new, Dictionary::words)
    }

    pub fn forget(&mut self, word: &str) {
        let Some(dictionary) = self.dictionary.as_mut() else {
            return;
        };
        let keep: Vec<String> = dictionary
            .words()
            .into_iter()
            .filter(|w| !w.eq_ignore_ascii_case(word))
            .map(String::from)
            .collect();
        if let Err(e) = dictionary.replace(keep) {
            eprintln!("could not save the dictionary: {e}");
        }
        self.declined.remove(&word.to_lowercase());
    }

    pub fn import(&mut self, text: &str) -> usize {
        let words: Vec<String> = tokenize(text)
            .into_iter()
            .filter(|t| is_word(t))
            .map(|t| t.to_lowercase())
            .collect();
        self.model.write().expect("model lock").learn(text);
        self.known.extend(words.iter().cloned());
        self.speller = Speller::bundled(self.model.read().expect("model lock").vocab());
        self.save();
        words.len()
    }

    pub fn clear_personal(&mut self) {
        self.model.write().expect("model lock").clear();
        crate::base::seed_bundled(&mut self.model.write().expect("model lock"));
        if let Some(dictionary) = self.dictionary.as_mut()
            && let Err(e) = dictionary.replace(Vec::new())
        {
            eprintln!("could not save the dictionary: {e}");
        }
        let vocab = self.model.read().expect("model lock").vocab();
        self.known = vocab.keys().cloned().collect();
        self.speller = Speller::bundled(vocab);
        self.declined.clear();
        self.text.clear();
        self.history.clear();
        self.committed = 0;
        self.fixed_from = None;
        self.held = None;
        self.last = None;
        self.save();
    }

    pub fn suggestion_job(&self, k: usize) -> SuggestJob {
        let line_start = self.text.rfind('\n').map_or(0, |i| i + 1);
        SuggestJob {
            model: self.model.clone(),
            lm: self.lm.clone(),
            line: self.text[line_start..].to_string(),
            k,
            tuning: self.tuning.clone(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn vocab_size(&self) -> usize {
        self.known.len()
    }

    pub fn suggestions(&self, k: usize) -> Vec<Suggestion> {
        self.suggestion_job(k).run()
    }

    fn snapshot(&mut self) {
        self.history.push(self.text.clone());
    }

    pub fn insert(&mut self, s: &str) {
        let Some(first) = s.chars().next() else {
            return;
        };
        let starts_word = first.is_alphanumeric() && !self.text.ends_with(char::is_alphanumeric);
        if starts_word || s.chars().count() > 1 {
            self.snapshot();
        }
        let ends_sentence = matches!(first, ' ' | '.' | ',' | '!' | '?' | ';' | ':');
        let fixed_from = if ends_sentence && s.chars().count() == 1 {
            let rechecked = self.recheck_held();
            self.autocorrect().or(rechecked)
        } else {
            None
        };
        let corrected = fixed_from.is_some();
        self.fixed_from = fixed_from;
        self.text.push_str(s);
        self.last = Some(if corrected {
            Last::Applied
        } else {
            Last::Typing
        });
    }

    fn autocorrect(&mut self) -> Option<(String, String)> {
        if !self.autocorrect_on {
            return None;
        }
        if !self.text.ends_with(char::is_alphanumeric) {
            return None;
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
        let lower = word.to_lowercase();
        let skip = word.chars().any(|c| c.is_ascii_digit())
            || word.chars().skip(1).any(char::is_uppercase)
            || (word.starts_with(char::is_uppercase) && !at_sentence_start);
        if skip {
            return None;
        }

        let slip = if self.declined.contains(&lower) {
            None
        } else {
            self.speller.slip(word)
        };
        if slip.is_none()
            && (word.chars().count() < predict::MIN_CONTEXT_LEN || self.known.contains(&lower))
        {
            return None;
        }

        let careful = self.tuning.behaviour == Behaviour::Careful;
        let fixed = slip
            .or_else(|| {
                (!careful)
                    .then(|| {
                        predict::best_in_context(
                            &self.speller,
                            &self.lm,
                            &self.model.read().expect("model lock"),
                            word,
                            before,
                        )
                    })
                    .flatten()
            })
            .or_else(|| self.speller.squeeze(word))
            .or_else(|| {
                (!careful && word.chars().count() >= MIN_AUTOCORRECT_LEN)
                    .then(|| self.confident(word))
                    .flatten()
            })
            .or_else(|| {
                (self.tuning.behaviour == Behaviour::Eager
                    && word.chars().count() >= MIN_AUTOCORRECT_LEN)
                    .then(|| self.speller.correct(&lower))
                    .flatten()
            })
            .filter(|fixed| self.tuning.allows(fixed) && !crate::lang::is_rare(fixed));
        let Some(fixed) = fixed else {
            self.held = Some(Held {
                start: word_start,
                word: word.to_string(),
                waited: 0,
            });
            return None;
        };
        let original = word.to_string();
        self.snapshot();
        self.text.truncate(word_start);
        self.text.push_str(&fixed);
        Some((original, fixed))
    }

    fn confident(&self, word: &str) -> Option<String> {
        let lower = word.to_lowercase();
        let fixed = self.speller.correct_confident(&lower)?;
        if !word.starts_with(char::is_uppercase) {
            return Some(fixed);
        }
        let mut chars = fixed.chars();
        let first = chars.next()?;
        Some(first.to_uppercase().chain(chars).collect())
    }

    fn recheck_held(&mut self) -> Option<(String, String)> {
        let mut held = self.held.take()?;
        let end = held.start + held.word.len();
        if held.start < self.committed || self.text.get(held.start..end) != Some(held.word.as_str())
        {
            return None;
        }
        let right = &self.text[end..];
        if !right.contains(char::is_alphanumeric) || right.contains('\n') {
            self.held = Some(held);
            return None;
        }
        let left = self.text[..held.start].trim_end();
        let Some(fixed) =
            predict::best_with_right(&self.speller, &self.lm, &held.word, left, right)
        else {
            held.waited += 1;
            if held.waited < HOLD_WORDS {
                self.held = Some(held);
            }
            return None;
        };
        self.snapshot();
        self.text.replace_range(held.start..end, &fixed);
        Some((held.word, fixed))
    }

    fn adopt(&mut self, word: &str) {
        self.known.insert(word.to_lowercase());
        self.declined.insert(word.to_lowercase());
        self.model.write().expect("model lock").learn(word);
        self.speller = Speller::bundled(self.model.read().expect("model lock").vocab());
        if let Some(dictionary) = self.dictionary.as_mut()
            && let Err(e) = dictionary.add(word)
        {
            eprintln!("could not save the dictionary: {e}");
        }
        self.unsaved += 1;
    }

    pub fn backspace(&mut self) {
        if self.last == Some(Last::Applied) {
            self.undo();
            if let Some((word, _)) = self.fixed_from.take() {
                self.adopt(&word);
            }
            return;
        }
        if self.last != Some(Last::Backspace) {
            self.snapshot();
        }
        if self.text.len() > self.committed {
            self.text.pop();
        }
        self.last = Some(Last::Backspace);
    }

    pub fn accept(&mut self, n: usize) -> bool {
        let Some(s) = self.suggestions(SHOWN).into_iter().nth(n) else {
            return false;
        };
        self.snapshot();
        let line_start = self.text.rfind('\n').map_or(0, |i| i + 1);
        self.text = match crate::emoji::trigger(&self.text[line_start..]) {
            Some((at, _)) if crate::emoji::is_emoji(&s.text) => {
                format!("{}{}", &self.text[..line_start + at], s.text)
            }
            _ => edit::accept(&self.text, &s.text),
        };
        self.fixed_from = None;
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

    pub fn newline(&mut self) {
        self.snapshot();
        self.autocorrect();
        self.fixed_from = None;
        self.held = None;
        self.text.push('\n');
        self.learn_pending();
        self.last = None;
    }

    fn learn_pending(&mut self) {
        let pending = self.text[self.committed..].to_string();
        self.committed = self.text.len();
        if pending.trim().is_empty() || !self.learning_on {
            return;
        }
        self.known.extend(
            tokenize(&pending)
                .into_iter()
                .filter(|t| is_word(t))
                .map(|t| t.to_lowercase()),
        );
        self.model.write().expect("model lock").learn(&pending);
        self.unsaved += 1;
        if self.unsaved >= SAVE_EVERY {
            self.save();
        }
    }

    pub fn save(&mut self) {
        self.learn_pending_if_dirty();
        if let Err(e) = self.store.save(&self.model.read().expect("model lock")) {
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
