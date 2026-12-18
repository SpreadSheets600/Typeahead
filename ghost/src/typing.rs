//! What is being typed in the foreground app, and the suggestions to offer for it. No OS code here.

use std::collections::HashSet;

use engine::{
    Model, Speller,
    charlm::CharLm,
    dictionary::Dictionary,
    emoji, grammar,
    predict::{self, typed_prefix},
    settings::{Behaviour, Settings},
};

/// Starts a shortcut name: `;email` then a space inserts the email address from the settings.
const SHORTCUT: char = ';';

/// Typing this finishes a word, so the word before it is checked.
const SEPARATORS: &str = " ,!?;:";

/// A change to make in the app: delete `erase` characters before the caret, then type `text`.
pub struct Fix {
    pub erase: usize,
    pub text: String,
}

/// The last correction, kept only until the next key so Backspace right after it can take it back.
struct Undo {
    /// The text the fix replaced and what it was replaced by; these can span the word before the one just finished.
    original: String,
    fixed: String,
    /// The word to adopt as yours when the fix is taken back (spelling fixes). Grammar and capital fixes are only remembered.
    taught: Option<String>,
}

/// One entry of the strip: `text` replaces the last `replaces` typed characters (0 means it continues what is typed).
struct Offer {
    text: String,
    replaces: usize,
}

/// What the strip offered at one moment and what you ended up with; learned when the line is.
struct Choice {
    offered: Vec<String>,
    chosen: String,
}

pub struct Typing {
    model: Model,
    lm: CharLm,
    speller: Speller,
    dictionary: Dictionary,
    undo: Option<Undo>,
    /// Grammar and capital fixes you took back, so the same text isn't fixed again.
    declined: HashSet<String>,
    /// Nothing has been typed since Enter, so the next word starts a paragraph.
    fresh: bool,
    line: String,
    /// The completions last shown, with the line they were for, so finishing the word can tell what was skipped.
    shown: Option<(String, Vec<String>)>,
    choices: Vec<Choice>,
}

impl Typing {
    pub fn new(mut model: Model, dictionary: Dictionary) -> Self {
        // Your words are suggested too: teach the model any it hasn't seen (one learn call, so it counts as one sighting).
        let known = model.vocab();
        let unseen: Vec<&str> = dictionary
            .words()
            .into_iter()
            .filter(|w| !known.contains_key(*w))
            .collect();
        if !unseen.is_empty() {
            model.learn(&unseen.join("\n"));
        }
        Self {
            speller: Speller::new(model.vocab()),
            model,
            lm: CharLm::bundled(),
            dictionary,
            undo: None,
            declined: HashSet::new(),
            fresh: false,
            line: String::new(),
            shown: None,
            choices: Vec::new(),
        }
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn push(&mut self, c: char) {
        self.undo = None;
        let shown = self.shown.take();
        let word = typed_prefix(&self.line);
        let finished = SEPARATORS.contains(c) && !word.is_empty();
        if let Some((_, offered)) = shown.filter(|(line, _)| finished && *line == self.line) {
            self.choices.push(Choice {
                offered,
                chosen: word.to_string(),
            });
        }
        self.line.push(c);
    }

    /// Call right after `push` of a word separator: replaces `;name` with the shortcut's text from the settings.
    pub fn expand(&mut self, settings: &Settings) -> Option<Fix> {
        let sep = self
            .line
            .chars()
            .last()
            .filter(|c| SEPARATORS.contains(*c))?;
        let before = &self.line[..self.line.len() - sep.len_utf8()];
        let name = typed_prefix(before);
        let trigger = before[..before.len() - name.len()].strip_suffix(SHORTCUT)?;
        if name.is_empty() || !trigger.chars().last().is_none_or(char::is_whitespace) {
            return None;
        }
        let text = format!("{}{sep}", settings.shortcut(name)?);
        let erase = name.chars().count() + 2;
        self.line.truncate(trigger.len());
        self.line.push_str(&text);
        self.undo = None;
        Some(Fix { erase, text })
    }

    /// Call right after `push` of a word separator: fixes the word before it (a clear slip), then the grammar and
    /// capitals around it, as far as `settings` allow.
    pub fn autocorrect(&mut self, settings: &Settings) -> Option<Fix> {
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
        let left = &before[..start];
        let spelled = settings
            .autocorrect
            .then(|| self.spelling_fix(word, left, settings))
            .flatten();
        let current = format!("{left}{}", spelled.as_deref().unwrap_or(word));
        let tidy = grammar::fix(&current, settings.grammar, settings.capitalise, self.fresh);
        let (cut, fixed) = match tidy {
            Some(t) => (t.start, t.text),
            None => (start, spelled.clone()?),
        };
        let original = before[cut..].to_string();
        let already_declined =
            spelled.is_none() && self.declined.contains(&original.to_lowercase());
        if fixed == original || already_declined {
            return None;
        }
        let erase = original.chars().count() + 1;
        let taught = spelled.map(|_| word.to_string());
        self.line.truncate(cut);
        self.line.push_str(&fixed);
        self.line.push(sep);
        let text = format!("{fixed}{sep}");
        self.undo = Some(Undo {
            original,
            fixed,
            taught,
        });
        Some(Fix { erase, text })
    }

    /// A known slip wins; otherwise the sentence decides, and plain frequency only when context can't.
    fn spelling_fix(&self, word: &str, left: &str, settings: &Settings) -> Option<String> {
        let slip = self.speller.slip(word);
        if settings.behaviour == Behaviour::Careful {
            return slip;
        }
        slip.or_else(|| predict::best_in_context(&self.speller, &self.lm, &self.model, word, left))
            .or_else(|| self.speller.correct_confident(word))
            .or_else(|| {
                (settings.behaviour == Behaviour::Eager && word.chars().count() >= 4)
                    .then(|| self.speller.correct(word))
                    .flatten()
            })
            .filter(|fixed| settings.allows(fixed) && !engine::lang::is_rare(fixed))
    }

    /// Backspace pressed. Right after a correction it takes the correction back and remembers the word as yours,
    /// otherwise it just deletes a character.
    pub fn backspace(&mut self) -> Option<Fix> {
        let undo = self.undo.take();
        self.line.pop();
        let Undo {
            original,
            fixed,
            taught,
        } = undo?;
        self.line.truncate(self.line.len() - fixed.len());
        self.line.push_str(&original);
        self.forgive(&original, taught);
        Some(Fix {
            erase: fixed.chars().count(),
            text: original,
        })
    }

    /// The word you typed, while the correction that replaced it can still be taken back.
    pub fn last_fix(&self) -> Option<&str> {
        let undo = self.undo.as_ref()?;
        Some(undo.taught.as_deref().unwrap_or(&undo.original))
    }

    /// Takes the last correction back from the strip (the separator after it is still in the app), keeping your word.
    pub fn undo_correction(&mut self) -> Option<Fix> {
        let Undo {
            original,
            fixed,
            taught,
        } = self.undo.take()?;
        let sep = self.line.pop()?;
        self.line.truncate(self.line.len() - fixed.len());
        self.line.push_str(&original);
        self.line.push(sep);
        self.forgive(&original, taught);
        Some(Fix {
            erase: fixed.chars().count() + 1,
            text: format!("{original}{sep}"),
        })
    }

    /// Taking a fix back says the text is yours: a word goes to your dictionary and is suggested from now on, other fixes
    /// are just not made again.
    fn forgive(&mut self, original: &str, taught: Option<String>) {
        match taught {
            Some(word) => {
                if let Err(e) = self.dictionary.add(&word) {
                    eprintln!("could not save the dictionary: {e}");
                }
                self.model.learn(&word);
                self.refresh_vocabulary();
            }
            None => {
                self.declined.insert(original.to_lowercase());
            }
        }
    }

    /// Words learned since startup count as known from now on.
    pub fn refresh_vocabulary(&mut self) {
        self.speller = Speller::new(self.model.vocab());
    }

    /// The caret moved or the app changed: what was typed no longer leads into the next keystroke.
    pub fn reset(&mut self) {
        self.undo = None;
        self.shown = None;
        self.choices.clear();
        self.line.clear();
        self.fresh = false;
    }

    /// Enter pressed: learns the finished line (if `learn`) and starts a new one.
    pub fn enter(&mut self, learn: bool) {
        self.undo = None;
        let choices = std::mem::take(&mut self.choices);
        if learn {
            for Choice { offered, chosen } in choices {
                self.model.record_choice(&offered, &chosen);
            }
            if !self.line.trim().is_empty() {
                self.model.learn(&self.line);
                self.refresh_vocabulary();
            }
        }
        self.shown = None;
        self.line.clear();
        self.fresh = true;
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_empty()
    }

    /// The word being typed right now (empty after a space).
    pub fn typed_word(&self) -> &str {
        typed_prefix(&self.line)
    }

    /// Words to offer for the strip, best first. Empty when nothing is worth showing.
    pub fn suggestions(&mut self, settings: &Settings) -> Vec<String> {
        let offers = self.offers(settings);
        let completing = !typed_prefix(&self.line).is_empty()
            && offers
                .iter()
                .all(|o| o.replaces == 0 || emoji::is_emoji(&o.text));
        self.shown = (completing && !offers.is_empty()).then(|| {
            (
                self.line.clone(),
                offers.iter().map(|o| o.text.clone()).collect(),
            )
        });
        offers.into_iter().map(|o| o.text).collect()
    }

    fn offers(&self, settings: &Settings) -> Vec<Offer> {
        // `;crying face` is an emoji search, unless it starts one of your own shortcuts.
        if settings.emoji
            && let Some((at, query)) = emoji::trigger(&self.line)
            && query
                .split_whitespace()
                .next()
                .is_none_or(|name| settings.shortcut(name).is_none())
        {
            let replaces = self.line[at..].chars().count();
            return emoji::search(query, 5)
                .into_iter()
                .map(|e| Offer {
                    text: e.to_string(),
                    replaces,
                })
                .collect();
        }
        let prefix = typed_prefix(&self.line);
        let typing_word = prefix.chars().count() >= settings.min_letters;
        let next_word = settings.next_word
            && prefix.is_empty()
            && self.line.ends_with(' ')
            && self
                .model
                .suggest(&self.line, 1)
                .first()
                .is_some_and(|s| s.score >= settings.behaviour.next_word_confidence());
        if !typing_word && !next_word {
            return Vec::new();
        }
        let completions: Vec<Offer> =
            // A few extra, because switched-off languages are dropped below.
            predict::suggest(&self.model, &self.lm, &self.line, settings.suggestions + 4)
                .into_iter()
                .filter(|s| settings.allows(&s.text))
                .take(settings.suggestions)
                .map(|s| Offer {
                    text: s.text,
                    replaces: 0,
                })
                .collect();
        // Nothing continues the typed letters and it is not a word we know: offer spellings instead (Android-style).
        let misspelt = completions.is_empty()
            && prefix.chars().count() >= predict::MIN_OFFER_LEN
            && !self.dictionary.contains(prefix)
            && !self.speller.knows(prefix);
        let mut offers = if misspelt {
            self.spelling_offers(prefix, settings.suggestions)
        } else {
            completions
        };
        // An emoji for the word just typed comes last, so Tab still takes the first word.
        if settings.emoji {
            let replaces = prefix.chars().count();
            offers.extend(emoji::for_word(prefix).iter().take(2).map(|e| Offer {
                text: e.to_string(),
                replaces,
            }));
        }
        offers
    }

    fn spelling_offers(&self, word: &str, n: usize) -> Vec<Offer> {
        let left = &self.line[..self.line.len() - word.len()];
        let capital = word.chars().next().is_some_and(char::is_uppercase);
        predict::ranked_spellings(&self.speller, &self.lm, word, left, 2, 8)
            .into_iter()
            .take(n)
            .map(|(text, _)| Offer {
                text: if capital { capitalise(&text) } else { text },
                replaces: word.chars().count(),
            })
            .collect()
    }

    /// Takes suggestion `index`: what to delete and type in the app (a word gets a trailing space).
    pub fn accept(&mut self, index: usize, settings: &Settings) -> Option<Fix> {
        self.undo = None;
        let offers = self.offers(settings);
        let offered: Vec<String> = offers
            .iter()
            .map(|o| o.text.clone())
            .filter(|t| !emoji::is_emoji(t))
            .collect();
        let offer = offers.into_iter().nth(index)?;
        let typed = typed_prefix(&self.line);
        let (erase, keep, mut text) = if offer.replaces > 0 {
            // `replaces` characters go from the end of the line (a typed word, or a whole `;name`).
            let cut = self
                .line
                .char_indices()
                .rev()
                .nth(offer.replaces - 1)
                .map_or(0, |(i, _)| i);
            (offer.replaces, cut, offer.text)
        } else {
            let rest = offer.text.chars().skip(typed.chars().count()).collect();
            (0, self.line.len(), rest)
        };
        if text.is_empty() {
            return None;
        }
        if text.ends_with(char::is_alphanumeric) {
            text.push(' ');
        }
        if offer.replaces == 0 {
            self.choices.push(Choice {
                chosen: offered[index].clone(),
                offered,
            });
        }
        self.shown = None;
        self.line.truncate(keep);
        self.line.push_str(&text);
        Some(Fix { erase, text })
    }
}

fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The part of the top suggestion still to be typed: the rest of the word, or the whole next word after a space.
pub fn ghost_text(top: &str, typed: &str) -> Option<String> {
    let rest = if typed.is_empty() {
        top
    } else {
        let head = top.get(..typed.len())?;
        if !head.eq_ignore_ascii_case(typed) {
            return None;
        }
        &top[typed.len()..]
    };
    (!rest.is_empty()).then(|| rest.to_string())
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
        assert_eq!(t.accept(0, &s).map(|f| f.text).as_deref(), Some("rrow "));
        // Right after accepting, the next word is offered.
        assert_eq!(t.suggestions(&s).first().map(String::as_str), Some("at"));
    }

    #[test]
    fn taking_a_suggestion_counts_for_it_and_skipping_it_counts_against_it() {
        let s = Settings::default();
        let mut t = typing();
        type_str(&mut t, "see you tom");
        t.suggestions(&s);
        t.accept(0, &s);
        t.enter(true);
        assert!(t.model().feedback("tomorrow") > 0.0);

        let mut t = typing();
        type_str(&mut t, "see you tom");
        t.suggestions(&s);
        type_str(&mut t, " ");
        t.enter(true);
        assert!(t.model().feedback("tomorrow") < 0.0);
        assert!(t.model().feedback("tom") > 0.0);
    }

    #[test]
    fn choices_are_not_recorded_when_learning_is_off() {
        let s = Settings::default();
        let mut t = typing();
        type_str(&mut t, "see you tom");
        t.suggestions(&s);
        t.accept(0, &s);
        t.enter(false);
        assert_eq!(t.model().feedback("tomorrow"), 0.0);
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
        let fix = t
            .autocorrect(&Settings::default())
            .expect("cna is a known slip");
        assert_eq!((fix.erase, fix.text.as_str()), (4, "can "));
    }

    #[test]
    fn leaves_unknown_but_unclear_words_alone() {
        let mut t = typing();
        type_str(&mut t, "so korbo");
        t.push(' ');
        assert!(t.autocorrect(&Settings::default()).is_none());
    }

    #[test]
    fn backspace_after_a_fix_restores_the_word_and_it_is_never_fixed_again() {
        let mut t = typing();
        type_str(&mut t, "so cna");
        t.push(' ');
        t.autocorrect(&Settings::default()).unwrap();
        let undo = t.backspace().expect("undo right after the fix");
        assert_eq!((undo.erase, undo.text.as_str()), (3, "cna"));
        t.push(' ');
        assert!(
            t.autocorrect(&Settings::default()).is_none(),
            "the loop: it must not fix it again"
        );
    }

    #[test]
    fn only_the_first_backspace_after_a_fix_undoes_it() {
        let mut t = typing();
        type_str(&mut t, "so cna");
        t.push(' ');
        t.autocorrect(&Settings::default()).unwrap();
        t.push('x');
        assert!(t.backspace().is_none());
    }

    #[test]
    fn the_sentence_beats_plain_frequency_when_fixing_a_typo() {
        let mut m = Model::default();
        for _ in 0..8 {
            m.learn("it works fine.");
        }
        m.learn("we use words every day.");
        let dictionary = || Dictionary::at(std::env::temp_dir().join("typeahead-context-test.txt"));
        let mut t = Typing::new(m, dictionary());
        type_str(&mut t, "the dictionary lists many workds");
        t.push(' ');
        let fix = t
            .autocorrect(&Settings::default())
            .expect("workds is a typo");
        assert_eq!(fix.text, "words ");
    }

    #[test]
    fn offers_spellings_when_nothing_completes_the_word() {
        let mut m = Model::default();
        m.learn("we use words and works every day.");
        let mut t = Typing::new(
            m,
            Dictionary::at(std::env::temp_dir().join("typeahead-offers-test.txt")),
        );
        let s = Settings::default();
        type_str(&mut t, "small workds");
        let offers = t.suggestions(&s);
        assert!(
            offers.contains(&"words".to_string()) && offers.contains(&"works".to_string()),
            "{offers:?}"
        );
        let index = offers.iter().position(|w| w == "words").unwrap();
        let fix = t.accept(index, &s).unwrap();
        assert_eq!((fix.erase, fix.text.as_str()), (6, "words "));
    }

    #[test]
    fn dictionary_words_are_suggested() {
        let path = std::env::temp_dir().join("typeahead-dictionary-suggest-test.txt");
        let _ = std::fs::remove_file(&path);
        let mut dictionary = Dictionary::at(path);
        dictionary.add("korbo").unwrap();
        let mut t = Typing::new(Model::default(), dictionary);
        type_str(&mut t, "ami kor");
        assert!(
            t.suggestions(&Settings::default())
                .contains(&"korbo".to_string())
        );
    }

    #[test]
    fn an_undone_word_is_suggested_afterwards() {
        let mut t = typing();
        type_str(&mut t, "so cna");
        t.push(' ');
        t.autocorrect(&Settings::default()).unwrap();
        t.backspace().unwrap();
        t.reset();
        type_str(&mut t, "cn");
        assert!(
            t.suggestions(&Settings::default())
                .contains(&"cna".to_string())
        );
    }

    #[test]
    fn a_shortcut_expands_when_finished_with_a_space() {
        let mut t = typing();
        let mut s = Settings::default();
        s.shortcuts.insert("email".into(), "me@example.com".into());
        type_str(&mut t, "mail me at ;email");
        t.push(' ');
        let fix = t.expand(&s).expect("known shortcut");
        assert_eq!((fix.erase, fix.text.as_str()), (7, "me@example.com "));
        type_str(&mut t, "or a;email");
        t.push(' ');
        assert!(t.expand(&s).is_none(), "only at the start of a word");
    }

    #[test]
    fn a_new_sentence_gets_a_capital_and_a_before_a_vowel_gets_an() {
        let (mut t, s) = (typing(), Settings::default());
        type_str(&mut t, "it works. so");
        t.push(' ');
        let fix = t.autocorrect(&s).expect("sentence start");
        assert_eq!((fix.erase, fix.text.as_str()), (3, "So "));
        type_str(&mut t, "i ate a apple");
        t.push(' ');
        let fix = t.autocorrect(&s).expect("a before a vowel");
        assert_eq!((fix.erase, fix.text.as_str()), (8, "an apple "));
    }

    #[test]
    fn the_first_word_after_enter_is_capitalised_but_not_after_a_click() {
        let (mut t, s) = (typing(), Settings::default());
        t.enter(false);
        type_str(&mut t, "hello");
        t.push(' ');
        assert_eq!(t.autocorrect(&s).map(|f| f.text).as_deref(), Some("Hello "));
        t.reset();
        type_str(&mut t, "hello");
        t.push(' ');
        assert!(t.autocorrect(&s).is_none());
    }

    #[test]
    fn taking_back_a_grammar_fix_does_not_adopt_a_word_and_is_not_repeated() {
        let (mut t, s) = (typing(), Settings::default());
        type_str(&mut t, "your welcome");
        t.push(' ');
        assert!(t.autocorrect(&s).is_some());
        let undo = t.backspace().expect("undo");
        assert_eq!(undo.text, "your welcome");
        type_str(&mut t, " ");
        assert!(t.autocorrect(&s).is_none());
    }

    #[test]
    fn grammar_and_capitals_can_be_switched_off() {
        let mut t = typing();
        let s = Settings {
            grammar: false,
            capitalise: false,
            ..Settings::default()
        };
        type_str(&mut t, "it works. so a apple");
        t.push(' ');
        assert!(t.autocorrect(&s).is_none());
    }

    #[test]
    fn the_strip_can_take_a_correction_back() {
        let (mut t, s) = (typing(), Settings::default());
        type_str(&mut t, "cna");
        t.push(' ');
        t.autocorrect(&s).expect("cna is a known slip");
        assert_eq!(t.last_fix(), Some("cna"));
        let fix = t.undo_correction().expect("a correction to take back");
        assert_eq!((fix.erase, fix.text.as_str()), (4, "cna "));
        assert_eq!(t.last_fix(), None);
        t.push(' ');
        assert!(t.autocorrect(&s).is_none(), "cna is yours now");
    }

    #[test]
    fn ghost_text_is_what_is_left_to_type() {
        assert_eq!(ghost_text("tomorrow", "tomo").as_deref(), Some("rrow"));
        assert_eq!(ghost_text("Tomorrow", "tomo").as_deref(), Some("rrow"));
        assert_eq!(ghost_text("table", "tabel"), None);
        assert_eq!(ghost_text("table", "table"), None);
        assert_eq!(ghost_text("you", "").as_deref(), Some("you"));
    }

    #[test]
    fn semicolon_and_a_name_offers_emoji_and_replaces_all_of_it() {
        let (mut t, s) = (typing(), Settings::default());
        type_str(&mut t, "so sad ;crying face");
        assert_eq!(t.suggestions(&s)[0], "😢");
        let fix = t.accept(0, &s).expect("an emoji to type");
        assert_eq!((fix.erase, fix.text.as_str()), (12, "😢"));
        assert_eq!(t.line, "so sad 😢");
    }
}
