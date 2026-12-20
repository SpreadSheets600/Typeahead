use std::collections::HashSet;

use engine::{
    Model, Speller,
    charlm::CharLm,
    corrections::Corrections,
    dictionary::Dictionary,
    emoji, grammar,
    ledger::{self, Ledger},
    predict::{self, typed_prefix},
    settings::{Behaviour, Settings},
    spell::{distance, match_case},
};

const WATCHED: usize = 6;

const MIN_LETTERS: usize = 2;

/// Words that are easily swapped for each other. Only pairs the character model can tell apart
/// from the words before alone: "is their" and "I saw there" are valid, so those are left out.
const CONFUSABLE: &[(&str, &str)] = &[("then", "than"), ("were", "where")];

/// How many nats better the other word must fit the sentence so far before it replaces one the
/// user typed, about 55 times as likely.
const CONFUSABLE_GAIN: f32 = 4.0;

const SHORTCUT: char = ';';
const SEPARATORS: &str = " ,!?;:";
const CLOSERS: &str = ".)";
const OPENERS: &str = "(\"[{\u{201c}\u{2018}";

pub struct Fix {
    pub erase: usize,
    pub text: String,
}

struct Undo {
    fixed: String,
    original: String,
    taught: Option<String>,
    learned: Option<String>,
}

struct Watch {
    word: String,
    start: usize,
    editing: bool,
}

struct Offer {
    text: String,
    replaces: usize,
}

struct Choice {
    offered: Vec<String>,
    chosen: String,
}

pub struct Typing {
    model: Model,
    lm: CharLm,
    speller: Speller,
    dictionary: Dictionary,
    corrections: Corrections,
    ledger: Ledger,
    watches: Vec<Watch>,
    undo: Option<Undo>,
    declined: HashSet<String>,
    fresh: bool,
    line: String,
    shown: Option<(String, Vec<String>)>,
    choices: Vec<Choice>,
}

impl Typing {
    pub fn new(mut model: Model, dictionary: Dictionary, corrections: Corrections) -> Self {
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
            speller: Speller::bundled(model.vocab()),
            model,
            lm: CharLm::bundled(),
            dictionary,
            corrections,
            ledger: Ledger::default(),
            watches: Vec::new(),
            undo: None,
            declined: HashSet::new(),
            fresh: false,
            line: String::new(),
            shown: None,
            choices: Vec::new(),
        }
    }

    pub fn with_ledger(mut self, ledger: Ledger) -> Self {
        self.ledger = ledger;
        self
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn push(&mut self, c: char) {
        let c = if c == '\u{2019}' { '\'' } else { c };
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

    pub fn autocorrect(&mut self, settings: &Settings) -> Option<Fix> {
        let finished = self.finished_word();
        let fix = self.fix_word(settings);
        if let Some((word, start)) = finished {
            self.track(word, start, fix.is_none(), settings);
        }
        fix
    }

    fn finished_word(&self) -> Option<(String, usize)> {
        let sep = self
            .line
            .chars()
            .last()
            .filter(|c| SEPARATORS.contains(*c))?;
        let before = &self.line[..self.line.len() - sep.len_utf8()];
        let word = typed_prefix(before);
        let start = before.len() - word.len();
        let after_space = before[..start]
            .chars()
            .last()
            .is_none_or(|c| c.is_whitespace() || OPENERS.contains(c));
        (!word.is_empty() && after_space).then(|| (word.to_string(), start))
    }

    fn track(&mut self, word: String, start: usize, untouched: bool, settings: &Settings) {
        let edited = self
            .watches
            .iter()
            .find(|w| w.start == start && w.editing)
            .map(|w| w.word.clone());
        if let Some(old) = edited
            && untouched
            && settings.learns()
            && self.is_manual_fix(&old, &word)
        {
            let real_word = self.speller.knows(&old);
            if let Err(e) = self.corrections.learn(&old, &word, real_word) {
                eprintln!("could not save the corrections: {e}");
            }
        }
        self.watches.retain(|w| w.start < start);
        if untouched {
            self.watches.push(Watch {
                word,
                start,
                editing: false,
            });
            let extra = self.watches.len().saturating_sub(WATCHED);
            self.watches.drain(..extra);
        }
    }

    fn is_manual_fix(&self, old: &str, new: &str) -> bool {
        let (old, new) = (old.to_lowercase(), new.to_lowercase());
        let plain = |w: &str| w.chars().all(char::is_alphabetic);
        let apart = distance(&old, &new);
        let near = if old.chars().count() <= 3 { 1 } else { 2 };
        old != new
            && plain(&old)
            && plain(&new)
            && (1..=near).contains(&apart)
            && self.speller.knows(&new)
    }

    fn fix_word(&mut self, settings: &Settings) -> Option<Fix> {
        let sep = self
            .line
            .chars()
            .last()
            .filter(|c| SEPARATORS.contains(*c) || CLOSERS.contains(*c))?;
        let before = &self.line[..self.line.len() - sep.len_utf8()];
        let word = typed_prefix(before);
        let start = before.len() - word.len();

        let after_space = before[..start]
            .chars()
            .last()
            .is_none_or(|c| c.is_whitespace() || OPENERS.contains(c));
        if word.is_empty() || !after_space || grammar::is_command(word) {
            return None;
        }
        // "i.e." and "(i)" are not the pronoun, so "i" never fires on a closer.
        let slip_only = CLOSERS.contains(sep);
        if slip_only
            && (!settings.fixes_spelling()
                || word.eq_ignore_ascii_case("i")
                || self.speller.slip(word).is_none())
        {
            return None;
        }
        let learned = (settings.fixes_spelling() && settings.learns())
            .then(|| {
                self.corrections
                    .get(word)
                    .map(|meant| match_case(word, meant))
            })
            .flatten();
        if learned.is_none() && self.dictionary.contains(word) && self.speller.slip(word).is_none()
        {
            return None;
        }

        let left = &before[..start];
        let spelled = learned.clone().or_else(|| {
            settings
                .fixes_spelling()
                .then(|| self.spelling_fix(word, left, settings))
                .flatten()
        });
        let spelled = spelled.or_else(|| {
            (settings.fixes_grammar() && settings.behaviour != Behaviour::Careful)
                .then(|| self.confusable_fix(word, left))
                .flatten()
        });
        let current = format!("{left}{}", spelled.as_deref().unwrap_or(word));
        let tidy = grammar::fix(
            &current,
            settings.fixes_grammar(),
            settings.capitalises(),
            self.fresh,
        );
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
        let taught = (spelled.is_some() && learned.is_none() && self.speller.slip(word).is_none())
            .then(|| word.to_string());
        let learned = learned.map(|_| word.to_string());

        self.line.truncate(cut);
        self.line.push_str(&fixed);
        self.line.push(sep);

        let text = format!("{fixed}{sep}");
        self.undo = Some(Undo {
            original,
            fixed,
            taught,
            learned,
        });
        Some(Fix { erase, text })
    }

    fn confusable_fix(&self, word: &str, left: &str) -> Option<String> {
        if !word.chars().all(char::is_lowercase) || left.split_whitespace().count() < 2 {
            return None;
        }
        let alt = CONFUSABLE.iter().find_map(|&(a, b)| match word {
            w if w == a => Some(b),
            w if w == b => Some(a),
            _ => None,
        })?;
        let context = self.lm.context(left);
        let gain = context.score(&format!("{alt} ")) - context.score(&format!("{word} "));
        (gain >= CONFUSABLE_GAIN).then(|| alt.to_string())
    }

    fn spelling_fix(&self, word: &str, left: &str, settings: &Settings) -> Option<String> {
        let slip = self.speller.slip(word);
        if settings.behaviour == Behaviour::Careful {
            return slip;
        }
        slip.or_else(|| {
            predict::best_in_context(&self.speller, &self.lm, &self.model, word, left)
                .or_else(|| self.speller.correct_confident(word))
                .or_else(|| {
                    (settings.behaviour == Behaviour::Eager && word.chars().count() >= 4)
                        .then(|| {
                            self.speller
                                .split(word)
                                .or_else(|| self.speller.correct(word))
                        })
                        .flatten()
                })
                // English comes first: a typo is never turned into a Hindi or Bengali word.
                .filter(|fixed| !engine::lang::is_romanized(fixed) && !engine::lang::is_rare(fixed))
        })
    }

    pub fn backspace(&mut self) -> Option<Fix> {
        let undo = self.undo.take();
        self.line.pop();
        self.note_backspace();
        let Undo {
            original,
            fixed,
            taught,
            learned,
        } = undo?;
        self.line.truncate(self.line.len() - fixed.len());
        self.line.push_str(&original);
        self.forgive(&original, taught, learned, false);
        Some(Fix {
            erase: fixed.chars().count(),
            text: original,
        })
    }

    /// Takes a fix back before it reached the screen: the line goes back to what was typed,
    /// and nothing is learned from it.
    pub fn drop_fix(&mut self) {
        let Some(Undo {
            original, fixed, ..
        }) = self.undo.take()
        else {
            return;
        };
        let sep = self.line.pop().expect("a fix ends with its separator");
        self.line.truncate(self.line.len() - fixed.len());
        self.line.push_str(&original);
        self.line.push(sep);
    }

    pub fn last_fix(&self) -> Option<&str> {
        let undo = self.undo.as_ref()?;
        Some(undo.taught.as_deref().unwrap_or(&undo.original))
    }

    pub fn undo_correction(&mut self) -> Option<Fix> {
        let Undo {
            original,
            fixed,
            taught,
            learned,
        } = self.undo.take()?;
        let sep = self.line.pop()?;
        self.line.truncate(self.line.len() - fixed.len());
        self.line.push_str(&original);
        self.line.push(sep);
        self.forgive(&original, taught, learned, true);
        Some(Fix {
            erase: fixed.chars().count() + 1,
            text: format!("{original}{sep}"),
        })
    }

    fn note_backspace(&mut self) {
        let end = self.line.len();
        self.watches.retain(|w| w.start <= end);
        for watch in &mut self.watches {
            watch.editing |= end <= watch.start + watch.word.len();
        }
    }

    fn forgive(
        &mut self,
        original: &str,
        taught: Option<String>,
        learned: Option<String>,
        explicit: bool,
    ) {
        if let Some(typed) = learned
            && let Err(e) = self.corrections.forget(&typed)
        {
            eprintln!("could not save the corrections: {e}");
        }
        let first_undo = self.declined.insert(original.to_lowercase());
        match taught {
            Some(word) if explicit || !first_undo => {
                if let Err(e) = self.dictionary.add(&word) {
                    eprintln!("could not save the dictionary: {e}");
                }
                self.model.learn(&word);
                self.refresh_vocabulary();
            }
            _ => {}
        }
    }

    pub fn refresh_vocabulary(&mut self) {
        self.speller = Speller::bundled(self.model.vocab());
    }

    pub fn reset(&mut self) {
        self.undo = None;
        self.shown = None;
        self.choices.clear();
        self.line.clear();
        self.watches.clear();
        self.fresh = false;
    }

    pub fn enter(&mut self, learn: bool) {
        self.undo = None;
        let choices = std::mem::take(&mut self.choices);
        if learn {
            for Choice { offered, chosen } in choices {
                self.model.record_choice(&offered, &chosen);
            }
            if !self.line.trim().is_empty() {
                let text = self.vetted(&self.line.clone());
                self.model.learn(&text);
                self.refresh_vocabulary();
            }
        }
        self.shown = None;
        self.line.clear();
        self.fresh = true;
    }

    /// The line with every unproven new word cut out (the text around it is kept, as separate
    /// lines), so a slip left in a line is not learned as a word.
    fn vetted(&mut self, line: &str) -> String {
        let today = ledger::today();
        self.ledger.expire(today);
        let (mut kept, mut part) = (Vec::new(), Vec::new());
        for token in line.split_whitespace() {
            let word = token.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
            let new = !word.is_empty()
                && word.chars().all(|c| c.is_alphabetic() || c == '\'')
                && !self.speller.knows(word)
                && !self.dictionary.contains(word);
            if new && !self.ledger.note(word, today) {
                kept.push(part.join(" "));
                part.clear();
            } else {
                part.push(token);
            }
        }
        kept.push(part.join(" "));
        if let Err(e) = self.ledger.save() {
            eprintln!("could not save the pending words: {e}");
        }
        kept.join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_empty()
    }

    pub fn typed_word(&self) -> &str {
        typed_prefix(&self.line)
    }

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
        if settings.emoji
            && let Some((at, query)) = emoji::trigger(&self.line)
            && query
                .split_whitespace()
                .next()
                .is_none_or(|name| settings.shortcut(name).is_none())
        {
            let replaces = self.line[at..].chars().count();
            return emoji::search(query, settings.suggestions)
                .into_iter()
                .map(|e| Offer {
                    text: e.to_string(),
                    replaces,
                })
                .collect();
        }
        let prefix = typed_prefix(&self.line);
        let typing_word = prefix.chars().count() >= MIN_LETTERS;
        let next_word = settings.complete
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
        let completions: Vec<Offer> = if settings.complete {
            predict::suggest(&self.model, &self.lm, &self.line, settings.suggestions + 4)
                .into_iter()
                .filter(|s| settings.allows(&s.text))
                .take(settings.suggestions)
                .map(|s| Offer {
                    text: s.text,
                    replaces: 0,
                })
                .collect()
        } else {
            Vec::new()
        };

        let misspelt = completions.is_empty()
            && prefix.chars().count() >= predict::MIN_OFFER_LEN
            && !self.dictionary.contains(prefix)
            && !self.speller.knows(prefix);
        let mut offers = if misspelt {
            self.spelling_offers(prefix, settings.suggestions)
        } else {
            completions
        };

        if settings.emoji {
            let replaces = prefix.chars().count();
            offers.extend(
                emoji::for_word(prefix)
                    .iter()
                    .take(settings.suggestions)
                    .map(|e| Offer {
                        text: e.to_string(),
                        replaces,
                    }),
            );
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

#[cfg(test)]
mod tests {
    use super::*;

    fn typing(dir: &str) -> Typing {
        let dir = std::env::temp_dir().join(format!("typeahead-test-{dir}"));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join("dictionary.txt"));
        let _ = std::fs::remove_file(dir.join("corrections.txt"));
        Typing::new(
            Model::default(),
            Dictionary::at(dir.join("dictionary.txt")),
            Corrections::at(dir.join("corrections.txt")),
        )
    }

    fn bundled(dir: &str) -> Typing {
        let mut typing = typing(dir);
        let mut model = Model::default();
        engine::base::seed_bundled(&mut model);
        typing.model = model;
        typing.refresh_vocabulary();
        typing
    }

    fn type_text(typing: &mut Typing, settings: &Settings, text: &str) -> Option<Fix> {
        let mut fix = None;
        for c in text.chars() {
            typing.push(c);
            fix = typing
                .expand(settings)
                .or_else(|| typing.autocorrect(settings));
        }
        fix
    }

    #[test]
    fn capitalises_i_even_after_backspacing_the_fix() {
        let (settings, mut typing) = (Settings::default(), typing("backspace"));
        let fix = type_text(&mut typing, &settings, "i ").expect("i is fixed");
        assert_eq!(fix.text, "I ");
        for _ in 0..3 {
            typing.backspace().expect("the fix is taken back");
            assert_eq!(typing.line, "i");
            let fix = type_text(&mut typing, &settings, " ").expect("i is fixed again");
            assert_eq!(fix.text, "I ");
        }
    }

    #[test]
    fn heals_a_dictionary_that_already_holds_i() {
        let (settings, mut typing) = (Settings::default(), typing("healed"));
        typing.dictionary.add("i").unwrap();
        assert_eq!(type_text(&mut typing, &settings, "i ").unwrap().text, "I ");
    }

    #[test]
    fn fixes_slips_before_a_period_or_bracket_but_not_i() {
        let (settings, mut typing) = (Settings::default(), typing("closers"));
        assert_eq!(
            type_text(&mut typing, &settings, "ok teh.").unwrap().text,
            "the."
        );
        assert!(type_text(&mut typing, &settings, " (i.").is_none());
        assert!(type_text(&mut typing, &settings, " github.").is_none());
    }

    #[test]
    fn fixes_a_curly_apostrophe_contraction() {
        let (settings, mut typing) = (Settings::default(), typing("curly"));
        let fix = type_text(&mut typing, &settings, "i\u{2019}m ").unwrap();
        assert_eq!(fix.text, "I'm ");
    }

    #[test]
    fn keeps_a_word_only_after_it_is_undone_twice() {
        let (settings, mut typing) = (Settings::default(), typing("twice"));
        typing.model.learn("important important important");
        typing.refresh_vocabulary();
        type_text(&mut typing, &settings, "importnat ").unwrap();
        typing.backspace().unwrap();
        assert!(!typing.dictionary.contains("importnat"));
        typing.push(' ');
        typing.autocorrect(&settings).unwrap();
        typing.backspace().unwrap();
        assert!(typing.dictionary.contains("importnat"));
    }

    #[test]
    fn a_dropped_fix_leaves_what_was_typed_and_teaches_nothing() {
        let (settings, mut typing) = (Settings::default(), typing("dropped"));
        type_text(&mut typing, &settings, "ok teh ").expect("teh is fixed");
        assert_eq!(typing.line, "ok the ");
        typing.drop_fix();
        assert_eq!(typing.line, "ok teh ");
        assert!(typing.last_fix().is_none());
        assert!(!typing.dictionary.contains("teh"));
    }

    #[test]
    fn english_comes_first_and_swapped_small_words_are_fixed() {
        let mut typing = bundled("bundled");
        let settings = Settings::default();
        let fixes = |typing: &mut Typing, text: &str| -> Vec<String> {
            typing.reset();
            let mut out = Vec::new();
            for c in text.chars() {
                typing.push(c);
                let fix = typing
                    .expand(&settings)
                    .or_else(|| typing.autocorrect(&settings));
                out.extend(fix.map(|f| f.text));
            }
            out
        };
        assert!(fixes(&mut typing, "kemon aschis lol").is_empty());
        assert_eq!(fixes(&mut typing, "i need ot test"), ["I ", "to "]);
        assert_eq!(
            fixes(&mut typing, "we see weather ti is"),
            ["see whether ", "it "]
        );
    }

    #[test]
    fn a_new_word_is_only_learned_after_repeated_use() {
        let mut typing = typing("ledger");
        let line = "we met ettos today";
        for _ in 0..5 {
            assert!(!typing.vetted(line).contains("ettos"));
        }
        assert!(typing.vetted(line).contains("ettos"));
    }

    #[test]
    fn fixes_a_confused_word_the_sentence_clearly_rules_out() {
        let (settings, mut typing) = (Settings::default(), bundled("confusable"));
        let fix = type_text(&mut typing, &settings, "ok they where ").expect("where is fixed");
        assert_eq!(fix.text, "were ");
        assert!(type_text(&mut typing, &settings, "ok I know where ").is_none());
    }
}
