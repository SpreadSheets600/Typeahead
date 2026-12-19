use std::collections::HashSet;

use engine::{
    Model,
    charlm::CharLm,
    correct::Corrector,
    corrections::Corrections,
    dictionary::Dictionary,
    emoji, grammar,
    predict::{self, typed_prefix},
    settings::Settings,
    spell::{distance, match_case},
};

const WATCHED: usize = 6;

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
    corrector: Corrector,
    dictionary: Dictionary,
    corrections: Corrections,
    watches: Vec<Watch>,
    previous: Option<(String, usize)>,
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
            corrector: Corrector::bundled(),
            model,
            lm: CharLm::bundled(),
            dictionary,
            corrections,
            watches: Vec::new(),
            previous: None,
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
        let previous = finished.as_ref().and_then(|_| self.previous.take());
        let paired = previous.and_then(|p| self.fix_pair(settings, p));
        let fix = match paired {
            Some(_) => None,
            None => self.fix_word(settings),
        };
        if let Some((word, start)) = finished {
            // A two-word fix moves the last word, so it is found again in the new line.
            let start = match paired {
                Some(_) => self.line.trim_end().rfind(' ').map_or(0, |i| i + 1),
                None => start,
            };
            self.previous = Some((word.clone(), start));
            self.track(word, start, fix.is_none() && paired.is_none(), settings);
        }
        paired.or(fix)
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
            && settings.learn_fixes
            && self.is_manual_fix(&old, &word)
        {
            let real_word = self.corrector.knows(&old);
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
            && self.corrector.knows(&new)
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
        if word.is_empty() || !after_space {
            return None;
        }
        // "i.e." and "(i)" are not the pronoun, so "i" never fires on a closer.
        let slip_only = CLOSERS.contains(sep);
        if slip_only
            && (!settings.autocorrect
                || word.eq_ignore_ascii_case("i")
                || self
                    .spelling_fix(word, &before[..start], sep, settings)
                    .is_none())
        {
            return None;
        }
        let learned = (settings.autocorrect && settings.learn_fixes)
            .then(|| {
                self.corrections
                    .get(word)
                    .map(|meant| match_case(word, meant))
            })
            .flatten();
        let case_fix = self.corrector.case_fix(word);
        if learned.is_none() && self.dictionary.contains(word) && case_fix.is_none() {
            return None;
        }

        let left = &before[..start];
        let spelled = learned.clone().or_else(|| {
            settings
                .autocorrect
                .then(|| self.spelling_fix(word, left, sep, settings))
                .flatten()
        });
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
        let taught = (spelled.is_some() && learned.is_none() && case_fix.is_none())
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

    fn spelling_fix(
        &self,
        word: &str,
        left: &str,
        sep: char,
        settings: &Settings,
    ) -> Option<String> {
        // Hindi or Bengali in English letters needs the same extra evidence as a real English word.
        let romanized = engine::lang::is_romanized(word) && settings.allows(word);
        let margin = settings.behaviour.fix_margin()
            + if romanized {
                self.corrector.channel.real_word
            } else {
                0.0
            };
        self.corrector
            .correct(&self.lm, left, word, &sep.to_string(), margin)
    }

    /// Once a word is finished, looks at it together with the one before: "focusm ore", "den cet".
    fn fix_pair(
        &mut self,
        settings: &Settings,
        (first, first_start): (String, usize),
    ) -> Option<Fix> {
        let sep = self
            .line
            .chars()
            .last()
            .filter(|c| SEPARATORS.contains(*c))?;
        let before = &self.line[..self.line.len() - sep.len_utf8()];
        let word = typed_prefix(before);
        let start = before.len() - word.len();
        let between = before.get(first_start..start)?;
        let shown = between.strip_suffix(' ')?;
        let adjacent = !shown.is_empty()
            && !shown.contains(char::is_whitespace)
            && distance(&shown.to_lowercase(), &first.to_lowercase()) <= 2;
        if !settings.autocorrect || word.is_empty() || !adjacent || self.dictionary.contains(word) {
            return None;
        }
        let left = &before[..first_start];
        let margin = settings.behaviour.fix_margin();
        let fixed = self.corrector.correct_pair(
            &self.lm,
            left,
            (&first, shown),
            word,
            &sep.to_string(),
            margin,
        )?;
        let original = before[first_start..].to_string();
        Some(self.replace_from(first_start, fixed, original, sep))
    }

    fn replace_from(&mut self, cut: usize, fixed: String, original: String, sep: char) -> Fix {
        let erase = original.chars().count() + 1;
        self.line.truncate(cut);
        self.line.push_str(&fixed);
        self.line.push(sep);
        let text = format!("{fixed}{sep}");
        self.undo = Some(Undo {
            original,
            fixed,
            taught: None,
            learned: None,
        });
        Fix { erase, text }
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
            }
            _ => {}
        }
    }

    pub fn reset(&mut self) {
        self.undo = None;
        self.shown = None;
        self.choices.clear();
        self.line.clear();
        self.watches.clear();
        self.previous = None;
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
                self.model.learn(&self.line);
            }
        }
        self.shown = None;
        self.line.clear();
        self.previous = None;
        self.fresh = true;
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
        let typing_word = prefix.chars().count() >= settings.min_letters;
        let next_word = settings.complete
            && settings.next_word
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
            && !self.corrector.knows(prefix);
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
        self.corrector
            .suggest(&self.lm, left, word, n)
            .into_iter()
            .map(|text| Offer {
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
            type_text(&mut typing, &settings, "see you tomorow.")
                .unwrap()
                .text,
            "tomorrow."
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
        type_text(&mut typing, &settings, "importnat ").unwrap();
        typing.backspace().unwrap();
        assert!(!typing.dictionary.contains("importnat"));
        typing.push(' ');
        typing.autocorrect(&settings).unwrap();
        typing.backspace().unwrap();
        assert!(typing.dictionary.contains("importnat"));
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_lowercase).collect()
    }

    fn common(a: &[String], b: &[String]) -> usize {
        let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
        for i in 1..=a.len() {
            for j in 1..=b.len() {
                d[i][j] = if a[i - 1] == b[j - 1] {
                    d[i - 1][j - 1] + 1
                } else {
                    d[i - 1][j].max(d[i][j - 1])
                };
            }
        }
        d[a.len()][b.len()]
    }

    /// Types real sentences with real slips and counts, word by word, what comes out right.
    #[test]
    fn spelling_eval() {
        let settings = Settings::default();
        let (mut before, mut after, mut total, mut broken) = (0, 0, 0, 0);
        let mut report = String::new();
        for line in include_str!("../tests/typos.tsv").lines() {
            let (typed, meant) = line.split_once('\t').unwrap();
            let mut typing = typing("eval");
            let mut fixes = Vec::new();
            for c in format!("{typed} ").chars() {
                typing.push(c);
                if let Some(fix) = typing.autocorrect(&settings) {
                    fixes.push(format!("-{} {:?}", fix.erase, fix.text));
                }
            }
            let (got, want, raw) = (words(&typing.line), words(meant), words(typed));
            let right = common(&got, &want);
            before += common(&raw, &want);
            after += right;
            total += want.len();
            if typed == meant {
                broken += want.len() - right;
            }
            if right < want.len() {
                report.push_str(&format!(
                    "  {}\n    {}\n",
                    typing.line.trim_end(),
                    fixes.join(" ")
                ));
            }
        }
        let summary = format!(
            "words right: {before}/{total} as typed, {after}/{total} after fixes; clean words broken: {broken}\n{report}"
        );
        // 299 of 337 words are right as typed; the corrector gets 326 and must not slip back or break a word.
        assert!(after >= 326 && broken == 0, "{summary}");
    }
}
