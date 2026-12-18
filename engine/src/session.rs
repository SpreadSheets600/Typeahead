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

/// A word the sentence could not decide on yet, kept so it can be judged again once the words after it are typed.
struct Held {
    start: usize,
    word: String,
    /// Words typed after it that were not enough to decide.
    waited: u8,
}

/// How many following words a held word waits for before it is left as typed.
const HOLD_WORDS: u8 = 2;
/// The most words the strip can show; `accept` counts from the same list.
const SHOWN: usize = 5;
/// Save to disk after this many learned lines.
const SAVE_EVERY: u32 = 10;
/// Shorter words are too ambiguous to autocorrect without the sentence; it has to decide.
const MIN_AUTOCORRECT_LEN: usize = 4;

#[derive(PartialEq)]
enum Last {
    Typing,
    Backspace,
    Applied,
}

/// Suggestions for one line, computed away from the session (see `Session::suggestion_job`).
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
            return crate::emoji::search(query, SHOWN)
                .into_iter()
                .map(|e| Suggestion {
                    text: e.to_string(),
                    score: 0.0,
                })
                .collect();
        }
        // A few extra, because switched-off languages are dropped.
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

    /// The emoji for the word being typed, after the word suggestions.
    fn emoji(&self) -> impl Iterator<Item = Suggestion> {
        let word = predict::typed_prefix(&self.line);
        let found: &[&str] = if self.tuning.emoji {
            crate::emoji::for_word(word)
        } else {
            &[]
        };
        found.iter().take(2).map(|e| Suggestion {
            text: e.to_string(),
            score: 0.0,
        })
    }
}

/// An editing session: the text buffer plus autocomplete, autocorrect, undo and learning.
/// The UI only forwards keys to this and renders `text()` and `suggestions()`.
// shortcut: the cursor is always at the end of the text, add real cursor movement when the editor needs it.
pub struct Session {
    model: Arc<RwLock<Model>>,
    lm: Arc<CharLm>,
    store: Store,
    speller: Speller,
    known: HashSet<String>,
    // shortcut: not saved, so after a restart an undone slip such as "thats" is fixed again until undone again.
    declined: HashSet<String>,
    text: String,
    history: Vec<String>,
    /// Text before this byte offset has already been learned.
    committed: usize,
    last: Option<Last>,
    /// The word as typed and what it became, while that correction is still the last thing that happened.
    fixed_from: Option<(String, String)>,
    /// Words you took back, kept in a file shared with the tray app.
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

    // shortcut: the speller index is built once here and not rebuilt as you teach it, so words learned this run are never corrected but also never offered as corrections until restart.
    pub fn new(model: Model, store: Store) -> Self {
        let vocab = model.vocab();
        Self {
            known: vocab.keys().cloned().collect(),
            declined: HashSet::new(),
            speller: Speller::new(vocab),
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

    /// Keeps the words you take back in `dictionary`, and treats the ones already in it as yours.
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
            self.speller = Speller::new(self.model.read().expect("model lock").vocab());
        }
        self.declined
            .extend(dictionary.words().into_iter().map(String::from));
        self.dictionary = Some(dictionary);
        self
    }

    /// How much it changes and offers on its own, and which languages it suggests in.
    pub fn set_tuning(&mut self, settings: &Settings) {
        self.tuning = settings.clone();
    }

    pub fn set_autocorrect(&mut self, on: bool) {
        self.autocorrect_on = on;
    }

    /// Off, finished lines are no longer learned from.
    pub fn set_learning(&mut self, on: bool) {
        self.learning_on = on;
    }

    /// The word you just finished when it is new to the model and was left as typed, so it can be offered to your words.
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

    /// Makes `word` yours: never corrected, and suggested from now on.
    pub fn add_word(&mut self, word: &str) {
        self.adopt(word);
    }

    /// What autocorrect just changed, as (the word you typed, the word it became), until the next key.
    pub fn last_correction(&self) -> Option<(&str, &str)> {
        let (original, fixed) = self.fixed_from.as_ref()?;
        (self.last == Some(Last::Applied)).then_some((original.as_str(), fixed.as_str()))
    }

    /// Words you took back from autocorrect, in order.
    pub fn adopted_words(&self) -> Vec<&str> {
        self.dictionary
            .as_ref()
            .map_or_else(Vec::new, Dictionary::words)
    }

    /// Stops protecting an adopted word. (What the model already learned from it stays until you clear personal data.)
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

    /// Learns from existing writing (notes, emails); returns how many words it contained.
    pub fn import(&mut self, text: &str) -> usize {
        let words: Vec<String> = tokenize(text)
            .into_iter()
            .filter(|t| is_word(t))
            .map(|t| t.to_lowercase())
            .collect();
        self.model.write().expect("model lock").learn(text);
        self.known.extend(words.iter().cloned());
        self.speller = Speller::new(self.model.read().expect("model lock").vocab());
        self.save();
        words.len()
    }

    /// Forgets everything personal: learned words, the adopted list and the text on screen. The generic base stays.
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
        self.speller = Speller::new(vocab);
        self.declined.clear();
        self.text.clear();
        self.history.clear();
        self.committed = 0;
        self.fixed_from = None;
        self.held = None;
        self.last = None;
        self.save();
    }

    /// The same suggestions as `suggestions(k)`, as work that can run on another thread so typing never waits for it.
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
        let fixed_from = if ends_sentence && s.chars().count() == 1 {
            // An earlier undecided word first: the word just finished may now settle it.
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

    /// Corrects the word just finished; returns the word as it was typed when it was changed.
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
        // A well-known slip ("thats", "im") is fixed even though the vocabulary holds the word, unless you took it back.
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
        // The sentence decides first. Without it only the safest fixes apply (a repeated letter, one clear edit), the same
        // as the Windows app: guessing by frequency alone mangles words of your own ("korbo" is not "porno").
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

    /// The one clear one-edit fix of a word, also at the start of a sentence where it is capitalised.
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

    /// Judges the held word again with the words typed since; returns it as typed when it was changed.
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

    /// You took a correction back, so the word is yours: it is never corrected again and is suggested from now on.
    fn adopt(&mut self, word: &str) {
        self.known.insert(word.to_lowercase());
        self.declined.insert(word.to_lowercase());
        self.model.write().expect("model lock").learn(word);
        self.speller = Speller::new(self.model.read().expect("model lock").vocab());
        if let Some(dictionary) = self.dictionary.as_mut()
            && let Err(e) = dictionary.add(word)
        {
            eprintln!("could not save the dictionary: {e}");
        }
        self.unsaved += 1;
    }

    /// Backspace deletes a character, or reverts the correction/suggestion just applied.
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

    /// Accepts the nth (0-based) suggestion.
    pub fn accept(&mut self, n: usize) -> bool {
        // The same list the strip shows, so an emoji's place does not depend on how many words are asked for.
        let Some(s) = self.suggestions(SHOWN).into_iter().nth(n) else {
            return false;
        };
        self.snapshot();
        let line_start = self.text.rfind('\n').map_or(0, |i| i + 1);
        self.text = match crate::emoji::trigger(&self.text[line_start..]) {
            // The whole `;name` goes, not just its last word.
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

    /// Ends the line: corrects the last word, then learns the line.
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

    /// Learns whatever is still pending and writes everything to disk. Call on exit.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base;

    fn db(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("typeahead-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    fn session(path: &Path) -> Session {
        let mut model = Model::default();
        base::seed_bundled(&mut model);
        Session::new(model, Store::open(path).unwrap())
    }

    fn type_str(s: &mut Session, text: &str) {
        for c in text.chars() {
            s.insert(&c.to_string());
        }
    }

    fn suggested(s: &Session) -> Vec<String> {
        s.suggestions(5).into_iter().map(|x| x.text).collect()
    }

    #[test]
    fn undoing_a_correction_keeps_the_word_and_suggests_it() {
        let path = db("undo-keeps");
        let mut s = session(&path);
        type_str(&mut s, "we sat at the tabel ");
        assert_eq!(s.text(), "we sat at the table ");
        s.backspace();
        assert_eq!(s.text(), "we sat at the tabel");
        // The same word is not corrected a second time.
        type_str(&mut s, " ");
        assert_eq!(s.text(), "we sat at the tabel ");
        s.newline();
        type_str(&mut s, "we sat at the tab");
        assert!(
            suggested(&s).contains(&"tabel".to_string()),
            "{:?}",
            suggested(&s)
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_adopted_word_survives_a_restart() {
        let path = db("restart");
        {
            let mut s = session(&path);
            type_str(&mut s, "we sat at the tabel ");
            s.backspace();
            s.save();
        }
        let mut s = Session::open(&path).unwrap();
        type_str(&mut s, "we sat at the tabel ");
        assert_eq!(s.text(), "we sat at the tabel ");
        type_str(&mut s, "tab");
        assert!(suggested(&s).contains(&"tabel".to_string()));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn accepting_a_suggestion_does_not_adopt_anything() {
        let path = db("accept");
        let mut s = session(&path);
        type_str(&mut s, "we sat at the tabel ");
        type_str(&mut s, "th");
        assert!(s.accept(0));
        s.backspace();
        s.newline();
        type_str(&mut s, "we sat at the tabel ");
        assert!(
            s.text().ends_with("the table "),
            "tabel was never taken back: {:?}",
            s.text()
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn the_sentence_fixes_short_words_but_leaves_unclear_ones() {
        let path = db("short");
        for (typed, fixed) in [
            ("a lot eof people ", "a lot of people "),
            ("give it to teh man ", "give it to the man "),
            ("so tui ", "so tui "),
            ("there is no sdo ", "there is no sdo "),
        ] {
            let mut s = session(&path);
            type_str(&mut s, typed);
            assert_eq!(s.text(), fixed);
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_word_the_sentence_could_not_decide_is_fixed_when_the_next_word_arrives() {
        let path = db("right-context");
        for (typed, fixed) in [
            ("eof the best ", "of the best "),
            ("eof people ", "of people "),
            ("lte me know ", "let me know "),
        ] {
            let mut s = session(&path);
            type_str(&mut s, typed);
            assert_eq!(s.text(), fixed);
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn words_with_no_english_neighbour_are_left_alone() {
        let path = db("right-bengali");
        for typed in ["ami bhalobashi korbo ", "ami korbo jabo "] {
            let mut s = session(&path);
            type_str(&mut s, typed);
            assert_eq!(s.text(), typed);
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn taking_back_a_late_fix_adopts_the_word() {
        let path = db("right-undo");
        let mut s = session(&path);
        type_str(&mut s, "eof the ");
        assert_eq!(s.text(), "of the ");
        s.backspace();
        assert_eq!(s.text(), "eof the");
        type_str(&mut s, " ");
        assert_eq!(s.text(), "eof the ", "eof is yours now");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn repeated_letters_are_squeezed_but_your_words_are_not_guessed_at() {
        let path = db("squeeze");
        for (typed, fixed) in [
            ("he is a gooood man ", "he is a good man "),
            ("well helllo there ", "well hello there "),
            ("ami bhalobashi korbo ", "ami bhalobashi korbo "),
        ] {
            let mut s = session(&path);
            type_str(&mut s, typed);
            assert_eq!(s.text(), fixed);
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn hinglish_and_banglish_are_known_words() {
        let path = db("romanized");
        for typed in [
            "tui kemon acho ",
            "amar bhalo lagche ",
            "ami tomake bhalobashi ",
            "yaar kya haal hai ",
            "mujhe kuch nahi pata ",
        ] {
            let mut s = session(&path);
            type_str(&mut s, typed);
            assert_eq!(s.text(), typed);
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn common_slips_and_missing_apostrophes_are_fixed() {
        let path = db("slips");
        for (typed, fixed) in [
            ("weve met tommorow ", "we've met tomorrow "),
            ("i think thats realy true ", "I think that's really true "),
            ("im comming ofcourse ", "I'm coming of course "),
        ] {
            let mut s = session(&path);
            type_str(&mut s, typed);
            assert_eq!(s.text(), fixed);
        }
        let _ = std::fs::remove_file(path);
    }

    fn dictionary(name: &str) -> Dictionary {
        let path =
            std::env::temp_dir().join(format!("typeahead-{name}-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Dictionary::at(path)
    }

    #[test]
    fn the_last_correction_is_reported_until_the_next_key() {
        let path = db("last-correction");
        let mut s = session(&path);
        assert_eq!(s.last_correction(), None);
        type_str(&mut s, "we sat at the tabel ");
        assert_eq!(s.last_correction(), Some(("tabel", "table")));
        type_str(&mut s, "a");
        assert_eq!(s.last_correction(), None);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn taking_a_correction_back_lists_the_word_and_forgetting_removes_it() {
        let path = db("adopted-list");
        let mut s = session(&path).with_dictionary(dictionary("adopted-list"));
        type_str(&mut s, "we sat at the tabel ");
        s.backspace();
        assert_eq!(s.adopted_words(), ["tabel"]);
        s.forget("Tabel");
        assert!(s.adopted_words().is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn importing_teaches_words_and_clearing_forgets_them() {
        let path = db("import-clear");
        let mut s = session(&path).with_dictionary(dictionary("import-clear"));
        assert_eq!(s.import("zorblat zorblat quuxify"), 3);
        type_str(&mut s, "zorb");
        assert!(s.suggestions(3).iter().any(|x| x.text == "zorblat"));
        s.clear_personal();
        assert_eq!(s.text(), "");
        type_str(&mut s, "zorb");
        assert!(!s.suggestions(3).iter().any(|x| x.text == "zorblat"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn switches_stop_autocorrect_and_learning() {
        let path = db("switches");
        let mut s = session(&path);
        s.set_autocorrect(false);
        type_str(&mut s, "the tabel ");
        assert_eq!(s.text(), "the tabel ");
        s.set_learning(false);
        type_str(&mut s, "zorblat ");
        s.newline();
        type_str(&mut s, "zorb");
        assert!(!s.suggestions(3).iter().any(|x| x.text == "zorblat"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_unknown_word_can_be_added() {
        let path = db("unknown-word");
        let mut s = session(&path);
        s.set_autocorrect(false);
        type_str(&mut s, "ami zorblat ");
        assert_eq!(s.unknown_word().as_deref(), Some("zorblat"));
        s.add_word("zorblat");
        assert_eq!(s.unknown_word(), None);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_suggestion_job_gives_the_same_answer_on_another_thread() {
        let path = db("job");
        let mut s = session(&path);
        type_str(&mut s, "see you tomo");
        let job = s.suggestion_job(3);
        let from_thread = std::thread::spawn(move || job.run()).join().unwrap();
        assert_eq!(from_thread, s.suggestions(3));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn rare_hinglish_and_banglish_words_are_known_and_suggested() {
        let path = db("rare");
        let mut s = session(&path);
        let (hi, bn) = ("kyaa", "abohattoya");
        for word in [hi, bn] {
            type_str(&mut s, &format!("{word} "));
            assert!(
                s.text().ends_with(&format!("{word} ")),
                "{word} was changed to {:?}",
                s.text()
            );
        }
        type_str(&mut s, "abohatt");
        assert!(
            suggested(&s).contains(&bn.to_string()),
            "{:?}",
            suggested(&s)
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn english_stays_first_and_a_switched_off_language_is_dropped() {
        let path = db("langs");
        let mut s = session(&path);
        type_str(&mut s, "tumh");
        assert!(suggested(&s).iter().any(|w| crate::lang::is_romanized(w)));
        let off = Settings {
            hinglish: false,
            banglish: false,
            ..Settings::default()
        };
        s.set_tuning(&off);
        assert!(suggested(&s).iter().all(|w| !crate::lang::is_romanized(w)));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn careful_only_fixes_known_slips_and_eager_fixes_more() {
        let path = db("behaviour");
        let mut s = session(&path);
        s.set_tuning(&Settings {
            behaviour: Behaviour::Careful,
            ..Settings::default()
        });
        type_str(&mut s, "we went to the markat ");
        assert!(s.text().contains("markat"), "{:?}", s.text());
        s.set_tuning(&Settings {
            behaviour: Behaviour::Eager,
            ..Settings::default()
        });
        type_str(&mut s, "and the markat ");
        assert!(s.text().ends_with("market "), "{:?}", s.text());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn taking_a_fix_back_teaches_the_word() {
        let path = db("undo-teaches");
        let mut s = session(&path);
        type_str(&mut s, "we said chaloo ");
        s.backspace();
        type_str(&mut s, " ");
        assert!(s.text().ends_with("chaloo "), "{:?}", s.text());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_emoji_is_offered_after_the_words_and_replaces_the_word() {
        let path = db("emoji");
        let mut s = session(&path);
        type_str(&mut s, "that was so lol");
        let offered = suggested(&s);
        assert_eq!(
            offered.last().map(String::as_str),
            Some("🤣"),
            "{offered:?}"
        );
        let at = offered.iter().position(|w| w == "😂").unwrap();
        assert!(s.accept(at));
        assert_eq!(s.text(), "that was so 😂");
        s.set_tuning(&Settings {
            emoji: false,
            ..Settings::default()
        });
        type_str(&mut s, " lol");
        assert!(suggested(&s).iter().all(|w| w.is_ascii()));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn semicolon_and_a_name_searches_emoji_and_replaces_all_of_it() {
        let path = db("emoji-search");
        let mut s = session(&path);
        type_str(&mut s, "so sad ;crying face");
        assert_eq!(suggested(&s)[0], "😢");
        assert!(s.accept(0));
        assert_eq!(s.text(), "so sad 😢");
        let _ = std::fs::remove_file(path);
    }
}
