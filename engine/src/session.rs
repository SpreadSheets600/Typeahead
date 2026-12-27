use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::{
    Context, Grammar, Lexicon, Reader, Speller,
    learn::Learned,
    phrases::{Before, Phrase},
    reader::Mark,
    spell::{distance, edits1, is_swap, match_case, slip, wrong_consonant},
    tongue::{Tongue, Tongues},
};

const SEPARATORS: &str = " ,!?;:";
const CLOSERS: &str = ".)";
const SENTENCE_ENDS: &str = ".!?";
const OPENERS: &str = "(\"[{\u{201c}\u{2018}";

const MIN_PREFIX: usize = 2;

const REAL_WORD_GAIN: f32 = 8.0;

const OFFER_WORDS: usize = 3;

const CONFUSABLE_GAIN: f32 = 5.0;

const HAND_FIX_RATIO: u64 = 1000;

const CONFUSABLE: &[&[&str]] = &[
    &["their", "there", "they're"],
    &["your", "you're"],
    &["its", "it's"],
    &["then", "than"],
    &["to", "too"],
    &["were", "where", "we're"],
    &["whose", "who's"],
    &["affect", "effect"],
    &["lose", "loose"],
    &["accept", "except"],
    &["quiet", "quite"],
    &["weather", "whether"],
    &["is", "are"],
    &["was", "were"],
    &["has", "have"],
    &["does", "do"],
    &["advice", "advise"],
    &["passed", "past"],
    &["peace", "piece"],
    &["hear", "here"],
    &["knew", "new"],
    &["week", "weak"],
    &["whole", "hole"],
];

const MIN_DOUBT: f32 = 0.1;

const STRONG_DOUBT: f32 = 0.6;

const READINGS: usize = 4;

const PERSONAL_WEIGHT: f32 = 0.5;

const STRAY_CAPITALS: &[&str] = &[
    "the",
    "of",
    "and",
    "to",
    "in",
    "for",
    "is",
    "on",
    "that",
    "by",
    "this",
    "with",
    "you",
    "it",
    "not",
    "or",
    "be",
    "are",
    "from",
    "at",
    "as",
    "your",
    "all",
    "have",
    "an",
    "was",
    "we",
    "can",
    "about",
    "if",
    "my",
    "has",
    "but",
    "our",
    "do",
    "no",
    "they",
    "he",
    "up",
    "what",
    "which",
    "their",
    "out",
    "any",
    "there",
    "see",
    "only",
    "so",
    "his",
    "when",
    "here",
    "who",
    "also",
    "now",
    "get",
    "am",
    "been",
    "would",
    "how",
    "were",
    "me",
    "some",
    "these",
    "its",
    "like",
    "than",
    "them",
    "should",
    "her",
    "such",
    "then",
    "where",
    "she",
    "very",
    "need",
    "many",
    "said",
    "does",
    "could",
    "must",
    "did",
    "because",
    "those",
    "want",
    "even",
    "being",
    "much",
    "both",
    "while",
    "going",
    "think",
    "since",
    "why",
    "still",
    "every",
    "just",
    "know",
    "make",
    "take",
    "into",
    "over",
    "after",
    "before",
    "through",
    "each",
    "again",
    "really",
    "something",
    "nothing",
    "anything",
    "thing",
    "things",
    "got",
    "doing",
    "having",
    "getting",
    "making",
    "saying",
    "trying",
    "looking",
    "coming",
    "working",
    "thinking",
    "tense",
];

const COMPLETIONS: usize = 8;

#[derive(Debug, PartialEq)]
pub struct Fix {
    pub erase: usize,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Care {
    Careful,
    #[default]
    Balanced,
    Eager,
}

const EAGER_EASING: f32 = 2.0;

const TYPO_WEIGHT: f32 = 4.5;

const WORD_BONUS: f32 = 4.5;

const INSTANT_TYPO: f32 = 5.5;

const INSTANT_BONUS: f32 = 3.5;

const UNKNOWN: f32 = -14.0;

const UNKNOWN_LETTER: f32 = -1.3;

struct Decision {
    from: usize,
    text: String,
    typed: String,
}

impl Care {
    fn bar(self) -> (f32, f32) {
        match self {
            Care::Careful => (3.5, -11.0),
            Care::Balanced => (2.5, -13.5),
            Care::Eager => (1.5, -17.0),
        }
    }

    fn grammar_bar(self) -> f32 {
        match self {
            Care::Careful => 0.95,
            Care::Balanced => 0.85,
            Care::Eager => 0.7,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Options {
    pub spelling: bool,
    pub grammar: bool,
    pub learn: bool,
    pub care: Care,
}

#[derive(Clone, Debug)]
pub struct Offer {
    pub text: String,
    pub changed: Vec<Range<usize>>,
}

struct Offered {
    start: usize,
    typed: String,
    offer: Offer,
    words: Vec<String>,
    fixed_words: HashMap<String, String>,
}

struct Undo {
    before: String,
    after: String,
    words: Vec<String>,
}

struct Spot {
    word: String,
    prev_at: usize,
    before: Option<(String, String)>,
    refixed: bool,
}

pub struct Session {
    speller: Speller,
    grammar: Grammar,
    lexicon: Lexicon,
    context: Option<Context>,
    reader: Option<Reader>,
    learned: Learned,
    line: String,
    screen: String,
    offered: Option<Offered>,
    undo: Option<Undo>,
    erased: Option<(usize, String)>,
    shortcuts: HashMap<String, String>,
    fixed_words: HashMap<String, String>,
    kept: HashSet<String>,
    spoke: Tongues,
}

impl Session {
    pub fn new(learned: Learned) -> Self {
        let mut speller = Speller::new(Lexicon::bundled());
        speller.habits = learned.habits();
        Self {
            speller,
            grammar: Grammar::default(),
            lexicon: Lexicon::bundled(),
            context: Context::bundled()
                .inspect_err(|e| eprintln!("no sentence model: {e}"))
                .ok(),
            reader: Reader::bundled()
                .inspect_err(|e| eprintln!("no reader model: {e}"))
                .ok(),
            learned,
            line: String::new(),
            screen: String::new(),
            offered: None,
            undo: None,
            erased: None,
            shortcuts: HashMap::new(),
            fixed_words: HashMap::new(),
            kept: HashSet::new(),
            spoke: Tongues::default(),
        }
    }

    pub fn set_shortcuts(&mut self, shortcuts: HashMap<String, String>) {
        self.shortcuts = shortcuts;
    }

    pub fn learned(&mut self) -> &mut Learned {
        &mut self.learned
    }

    pub fn push(&mut self, c: char, options: Options) {
        self.screen.push(c);
        self.line.push(c);
        let Some((line, typed)) = self.fixed_line(c, options) else {
            return;
        };
        self.undo = None;
        if line != self.line {
            self.change(line, typed.into_iter().collect());
        }
    }

    fn change(&mut self, line: String, words: Vec<String>) {
        let before = std::mem::replace(&mut self.line, line);
        self.undo = Some(Undo {
            before,
            after: self.line.clone(),
            words,
        });
    }

    pub fn pending(&self) -> Option<Fix> {
        (self.line != self.screen).then(|| diff(&self.screen, &self.line))
    }

    pub fn commit(&mut self) {
        self.screen.clone_from(&self.line);
    }

    pub fn check(&mut self, options: Options) {
        self.offered = self.checked(options);
    }

    fn checked(&mut self, options: Options) -> Option<Offered> {
        let whole = &self.line[..self.line.len() - self.typed_word().len()];
        let body = whole
            .trim_end_matches(|c: char| c.is_whitespace() || SENTENCE_ENDS.contains(c))
            .len();
        let ender = whole[body..].chars().next().unwrap_or(' ');
        let ends = SENTENCE_ENDS.contains(ender);
        let start = sentence_start(&whole[..body]);
        let start = start + whole[start..body].len() - whole[start..body].trim_start().len();
        let typed = whole[start..body].to_string();
        if words(&typed).len() < OFFER_WORDS || !self.tongues(&typed).english() {
            return None;
        }

        let known = self.fixed_words.clone();
        let mut line = format!("{}{ender}", &whole[..body]);
        let mut changed = Vec::new();
        if options.spelling {
            (line, changed) = self.second_pass(line, options.care);
        }
        if options.grammar {
            let grammar;
            (line, grammar) = self.with_grammar(line, ends, options.care);
            changed.extend(grammar);
        }
        let fixed_words = std::mem::replace(&mut self.fixed_words, known);
        let text = line.strip_suffix(ender).unwrap_or(&line)[start..].to_string();
        (!text.eq_ignore_ascii_case(&typed)).then(|| Offered {
            start,
            offer: Offer {
                changed: changed_words(&typed, &text),
                text,
            },
            typed,
            words: changed,
            fixed_words,
        })
    }

    pub fn offer(&self) -> Option<&Offer> {
        let offered = self.offered.as_ref()?;
        self.line
            .get(offered.start..)?
            .starts_with(&offered.typed)
            .then_some(&offered.offer)
    }

    pub fn take_offer(&mut self, learn: bool) {
        if self.offer().is_none() {
            return;
        }
        if let Some(offered) = self.offered.take() {
            let (old, new) = (words(&offered.typed), words(&offered.offer.text));
            if learn && old.len() == new.len() {
                for (old, new) in old.iter().zip(&new).filter(|(old, new)| old != new) {
                    if self.speller.fixable(old) && self.speller.knows(new) {
                        self.learned.accepted(old, new);
                    }
                }
            }
            let mut line = self.line.clone();
            let end = offered.start + offered.typed.len();
            line.replace_range(offered.start..end, &offered.offer.text);
            self.fixed_words = offered.fixed_words;
            self.change(line, offered.words);
        }
    }

    pub fn backspace(&mut self) {
        self.undo = None;
        let removed = self.screen.pop();
        self.line.clone_from(&self.screen);
        if self
            .erased
            .as_ref()
            .is_some_and(|(at, _)| self.line.len() < *at)
        {
            self.erased = None;
        }
        let word = last_word(&self.line);
        if self.erased.is_none()
            && removed.is_some_and(|c| !c.is_alphanumeric())
            && !word.is_empty()
        {
            self.erased = Some((self.line.len() - word.len(), word.to_string()));
        }
    }

    pub fn can_undo(&self) -> bool {
        self.undo
            .as_ref()
            .is_some_and(|undo| undo.after == self.line)
    }

    fn rejected(&mut self, word: &str) {
        if self.speller.fixable(word) {
            self.learned.undone(word);
        } else {
            self.learned.reverted(word);
        }
    }

    pub fn undo_fix(&mut self, learn: bool) {
        let Some(undo) = self.undo.take() else { return };
        let Some(typed_after) = self.line.strip_prefix(&undo.after) else {
            return;
        };
        self.line = undo.before + typed_after;
        if let [word] = undo.words.as_slice()
            && learn
        {
            self.rejected(&word.to_lowercase());
        }
        self.kept
            .extend(undo.words.iter().map(|w| w.to_lowercase()));
    }

    pub fn enter(&mut self, learn: bool) {
        if learn {
            for (meant, typed) in &self.fixed_words {
                if !self.kept.contains(&typed.to_lowercase()) {
                    self.learned.slipped(typed, meant);
                }
            }
            self.speller.habits = self.learned.habits();
            let words = words(&self.line);
            for w in &words {
                if !self.speller.knows(w) {
                    self.learned.used(w);
                }
            }
            self.learned.wrote(&words);
        }
        self.spoke = self.tongues(&self.line).carried();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.line.clear();
        self.screen.clear();
        self.offered = None;
        self.undo = None;
        self.erased = None;
        self.fixed_words.clear();
        self.kept.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_empty()
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.learned.save()
    }

    pub fn typed_word(&self) -> &str {
        last_word(&self.line)
    }

    pub fn last_fix(&self) -> Option<&str> {
        let undo = self.undo.as_ref()?;
        undo.words.first().map(String::as_str)
    }

    pub fn suggestions(&mut self, k: usize) -> Vec<String> {
        let typed = self.typed_word().to_string();
        let mut found = if typed.is_empty() {
            let before = self.line.trim_end();
            if before.len() == self.line.len() || !before.ends_with(char::is_alphabetic) {
                return Vec::new();
            }
            let prev = last_word(before).to_lowercase();
            let earlier = before[..before.len() - last_word(before).len()].trim_end();
            let two_back = last_word(earlier).to_lowercase();
            let two_back = (!two_back.is_empty() && earlier.ends_with(char::is_alphabetic))
                .then_some(two_back.as_str());
            let mut found = self.learned.next_words(two_back, &prev);
            if let Some(context) = &mut self.context {
                found.extend(context.next_words(&self.line, k).unwrap_or_default());
            }
            found.extend(self.lexicon.next_words(&prev, k));
            found
        } else {
            let prefix = typed.to_lowercase();
            if prefix.chars().count() < MIN_PREFIX {
                return Vec::new();
            }
            let mut found = self.learned.completions(&prefix);
            let mut bundled = self.lexicon.completions(&prefix, COMPLETIONS);
            bundled.retain(|w| *w != prefix);
            let left = &self.line[..self.line.len() - typed.len()];
            if let Some(context) = &mut self.context
                && bundled.len() > 1
            {
                let words: Vec<&str> = bundled.iter().map(String::as_str).collect();
                if let Ok(fit) = context.score(left, &words, "") {
                    let mut ranked: Vec<(f32, String)> = fit.into_iter().zip(bundled).collect();
                    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
                    bundled = ranked.into_iter().map(|(_, w)| w).collect();
                }
            }
            found.extend(bundled);
            if !self.tongues(left).english() {
                found.extend(self.lexicon.romanized_completions(&prefix, k));
            }
            found.retain(|w| *w != prefix);
            found.iter().map(|w| match_case(&typed, w)).collect()
        };
        let mut seen = std::collections::HashSet::new();
        found.retain(|w| seen.insert(w.clone()));
        found.truncate(k);
        found
    }

    pub fn accept(&mut self, index: usize, k: usize) {
        if let Some(chosen) = self.suggestions(k).into_iter().nth(index) {
            self.line
                .truncate(self.line.len() - self.typed_word().len());
            self.line.push_str(&chosen);
            self.line.push(' ');
            self.undo = None;
        }
    }

    fn tongues(&self, text: &str) -> Tongues {
        self.spoke.after(&words(text), &self.lexicon)
    }

    fn fixed_line(&mut self, c: char, options: Options) -> Option<(String, Option<String>)> {
        if !SEPARATORS.contains(c) && !CLOSERS.contains(c) {
            return None;
        }
        let current = self.line.clone();
        let before = &current[..current.len() - c.len_utf8()];
        // The m key is next to the comma, and one press often hits both.
        if options.spelling
            && let Some(head) = before.strip_suffix(",m")
            && last_word(head).len() > 1
        {
            return Some((format!("{head},{c}"), None));
        }
        let (mut start, mut typed) = (before.len() - last_word(before).len(), None);
        if let Some(head) = before[..start].strip_suffix(';')
            && head.chars().last().is_none_or(char::is_whitespace)
            && let Some(text) = self.shortcuts.get(&before[start..].to_lowercase())
        {
            return Some((format!("{head}{text}{c}"), None));
        }
        if let Some(head) = before[..start].strip_suffix(';')
            && let Some(fixed) = self.apostrophe(last_word(head), &before[start..])
        {
            start = head.len() - last_word(head).len();
            typed = Some(fixed);
        }
        let word = &before[start..];
        let left = &before[..start];
        if let Some((at, old)) = self.erased.take()
            && at == start
        {
            if self
                .fixed_words
                .get(&old.to_lowercase())
                .map(String::as_str)
                == Some(word)
            {
                self.kept.insert(word.to_lowercase());
                if options.learn {
                    self.rejected(&word.to_lowercase());
                }
            } else if options.learn {
                self.learn_hand_fix(&old, word);
            }
        }
        let after_space = left
            .chars()
            .last()
            .is_none_or(|p| p.is_whitespace() || OPENERS.contains(p));
        let pronoun_letter = CLOSERS.contains(c) && word.eq_ignore_ascii_case("i");
        let sentence_start = starts_sentence(left);
        let mut line = current.clone();
        let mut changed = None;
        if options.spelling
            && !word.is_empty()
            && after_space
            && !pronoun_letter
            && !self.keeps(&word.to_lowercase())
        {
            let tongues = self.tongues(left);
            let english = tongues.english();
            let sure = typed
                .or_else(|| {
                    let fix = self.learned.fix_of(&word.to_lowercase())?;
                    Some(match_case(word, fix))
                })
                .or_else(|| {
                    english
                        .then(|| self.stray_capital(left, word, sentence_start))
                        .flatten()
                })
                .or_else(|| {
                    let half = word.len() <= 2 && self.after_a_typo(left);
                    (english && !half)
                        .then(|| self.sure_fix(word, sentence_start))
                        .flatten()
                });
            if let Some(fixed) = sure {
                if !fixed.eq_ignore_ascii_case(word) {
                    self.fixed_words
                        .insert(fixed.to_lowercase(), word.to_string());
                }
                line = format!("{left}{fixed}{c}");
                changed = Some(word.to_string());
            } else if let Some(decision) = self.instant(left, word, tongues, options.care) {
                line = format!("{}{}{c}", &left[..decision.from], decision.text);
                changed = Some(decision.typed);
            }
        }
        Some((line, changed))
    }

    fn stray_capital(&self, left: &str, word: &str, sentence_start: bool) -> Option<String> {
        let lower = word.to_lowercase();
        let stray = capitalised(word)
            && !sentence_start
            && last_word(left.trim_end()).starts_with(char::is_lowercase)
            && STRAY_CAPITALS.contains(&lower.as_str());
        stray.then_some(lower)
    }

    fn after_a_typo(&self, left: &str) -> bool {
        let prev = last_word(left.trim_end()).to_lowercase();
        let typed = self.fixed_words.get(&prev).unwrap_or(&prev);
        self.speller.fixable(typed)
    }

    fn sure_fix(&self, word: &str, sentence_start: bool) -> Option<String> {
        if sentence_start && capitalised(word) && word.len() > 1 {
            let fixed = self.speller.sure(&word.to_lowercase())?;
            return Some(match_case(word, &fixed));
        }
        self.speller.sure(word)
    }

    fn spot(&self, left: &str, typed: &str) -> Option<Spot> {
        let plain = |word: &str, left: &str| {
            let word = if word == "I" || capitalised(word) && starts_sentence(left) {
                word.to_lowercase()
            } else {
                word.to_string()
            };
            (!word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase())).then_some(word)
        };
        let word = plain(typed, left)?;
        let head = left.strip_suffix(' ').unwrap_or_default();
        let prev = last_word(head);
        let prev_at = head.len() - prev.len();
        let apart = head[..prev_at]
            .chars()
            .last()
            .is_none_or(|c| c.is_whitespace() || OPENERS.contains(c));
        let prev_typed = self
            .fixed_words
            .get(&prev.to_lowercase())
            .map_or(prev, String::as_str);
        let before = plain(prev_typed, &head[..prev_at])
            .filter(|p| apart && !self.keeps(p))
            .map(|p| (p, prev.to_lowercase()));
        Some(Spot {
            word,
            prev_at,
            before,
            refixed: prev_typed != prev,
        })
    }

    fn foreign(&self, word: &str) -> bool {
        self.lexicon.english(word).is_none() && self.lexicon.romanized(word).is_some()
    }

    fn common_foreign(&self, word: &str) -> bool {
        self.foreign(word) && self.lexicon.commonly_romanized(word)
    }

    fn instant(
        &mut self,
        left: &str,
        typed: &str,
        tongues: Tongues,
        care: Care,
    ) -> Option<Decision> {
        if !tongues.english() {
            return self.romanized_fix(left, typed, tongues.romanized()?, care);
        }
        let mut spot = self.spot(left, typed)?;
        if let Some((_, prev)) = &spot.before
            && let Some(joined) = slip(&format!("{prev} {}", spot.word))
        {
            return Some(Decision {
                from: spot.prev_at,
                text: match_case(&left[spot.prev_at..], &joined),
                typed: prev.clone(),
            });
        }
        let strange =
            self.speller.fixable(&spot.word) && (spot.word.len() > 1 || spot.before.is_none());
        let before_strange = spot
            .before
            .as_ref()
            .is_some_and(|(typed, _)| self.speller.fixable(typed));
        if before_strange {
            let found = self.instant_choice(left, typed, &spot, strange, tongues, care);
            if found.is_some() || !strange {
                return found;
            }
            spot.before = None;
        }
        strange
            .then(|| self.instant_choice(left, typed, &spot, true, tongues, care))
            .flatten()
    }

    fn romanized_fix(
        &mut self,
        left: &str,
        typed: &str,
        tongue: Tongue,
        care: Care,
    ) -> Option<Decision> {
        let plain = typed.len() >= 4 && typed.bytes().all(|b| b.is_ascii_lowercase());
        if !plain || self.speller.knows(typed) {
            return None;
        }
        let letters: Vec<char> = typed.chars().collect();
        let mut ranked: Vec<(f32, String)> = edits1(typed)
            .into_iter()
            .filter(|c| is_swap(&letters, c) || wrong_consonant(&letters, c))
            .filter_map(|c| {
                let share = self.lexicon.share(tongue, &c)?.ln();
                let personal = (1.0 + self.learned.usage(&c) as f32).ln();
                let cost = self.speller.cost(typed, &c);
                Some((share - INSTANT_TYPO * cost + PERSONAL_WEIGHT * personal, c))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        let as_is = UNKNOWN + UNKNOWN_LETTER * typed.len() as f32;
        let next = ranked.get(1).map_or(as_is, |(score, _)| score.max(as_is));
        let (score, text) = ranked.into_iter().next()?;
        if score - next < care.bar().0 {
            return None;
        }
        self.fixed_words.insert(text.clone(), typed.to_string());
        Some(Decision {
            from: left.len(),
            text,
            typed: typed.to_string(),
        })
    }

    fn instant_choice(
        &mut self,
        left: &str,
        typed: &str,
        spot: &Spot,
        strange: bool,
        tongues: Tongues,
        care: Care,
    ) -> Option<Decision> {
        let speller = &self.speller;
        let around = spot.before.as_ref().map(|(typed, now)| Before {
            typed,
            now: Some(now.as_str()).filter(|now| speller.knows(now)),
        });
        let phrases = speller.phrases(around, &spot.word, strange);
        let from = spot.before.as_ref().map_or(left.len(), |_| spot.prev_at);
        let context = left[..from].strip_suffix(' ').unwrap_or_default();
        let context = last_word(context).to_lowercase();
        let before = spot.before.as_ref();
        let slots = 1 + usize::from(before.is_some());
        let as_is: Vec<&str> = before
            .map(|(_, now)| now.as_str())
            .into_iter()
            .chain([spot.word.as_str()])
            .collect();
        let fit = |words: &[&str]| -> f32 {
            let mut prev = Some(context.as_str()).filter(|w| !w.is_empty());
            let mut sum = 0.0;
            for &word in words {
                let english = speller
                    .log_probability(word, prev)
                    .unwrap_or_else(|| UNKNOWN + UNKNOWN_LETTER * word.len() as f32);
                let romanized = as_is
                    .contains(&word)
                    .then(|| tongues.log_chance(&self.lexicon, word))
                    .flatten();
                sum += romanized.map_or(english, |romanized| english.max(romanized));
                prev = Some(word);
            }
            sum
        };
        let slipped = before.map_or(0.0, |(typed, now)| speller.cost(typed, now));
        let as_is = fit(&as_is) - INSTANT_TYPO * slipped;
        let fits: Vec<f32> = phrases
            .iter()
            .map(|p| fit(&p.words.iter().map(String::as_str).collect::<Vec<_>>()))
            .collect();
        let (margin, _) = care.bar();
        let (score, phrase) =
            self.clearest(fits, phrases, slots, (INSTANT_TYPO, INSTANT_BONUS), margin)?;
        if score - as_is < margin {
            return None;
        }
        self.decision(left, typed, spot, strange, phrase)
    }

    fn clearest(
        &self,
        fits: Vec<f32>,
        phrases: Vec<Phrase>,
        slots: usize,
        (typo, bonus): (f32, f32),
        margin: f32,
    ) -> Option<(f32, Phrase)> {
        let mut ranked: Vec<(f32, Phrase)> = fits
            .into_iter()
            .zip(phrases)
            .map(|(fit, phrase)| {
                let personal: f32 = phrase
                    .words
                    .iter()
                    .map(|w| (1.0 + self.learned.usage(w) as f32).ln())
                    .sum();
                let more_words = phrase.words.len() as f32 - slots as f32;
                let score =
                    fit - typo * phrase.cost + bonus * more_words + PERSONAL_WEIGHT * personal;
                (score, phrase)
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        let next = ranked.get(1).map(|(score, _)| *score);
        let best = ranked.into_iter().next()?;
        next.is_none_or(|next| best.0 - next >= margin)
            .then_some(best)
    }

    fn decide(
        &mut self,
        left: &str,
        typed: &str,
        now: &str,
        right: &str,
        care: Care,
    ) -> Option<Decision> {
        let spot = self.spot(left, typed)?;
        let next = words(right).into_iter().next().unwrap_or_default();
        let prev = last_word(left.trim_end()).to_lowercase();
        if self.foreign(&next) || self.foreign(&prev) || self.common_foreign(&spot.word) {
            return None;
        }
        let (word, before) = (&spot.word, &spot.before);
        let unknown = self.speller.fixable(word);
        let before_known = before
            .as_ref()
            .is_some_and(|(typed, _)| !self.speller.fixable(typed));
        let seen = format!("{left}{typed}{right}");
        let word_wrong =
            (word.len() > 1 || before.is_none()) && self.wrong(&seen, left.len(), unknown, care);
        let before_wrong = before.is_some()
            && (spot.refixed || self.wrong(&seen, spot.prev_at, !before_known, care));
        if !word_wrong && !before_wrong {
            return None;
        }

        let around = before.as_ref().map(|(typed, now)| Before {
            typed,
            now: (spot.refixed || !(before_wrong && before_known))
                .then_some(now.as_str())
                .filter(|now| self.speller.knows(now)),
        });
        let phrases = self.speller.phrases(around, word, word_wrong);
        let from = before.as_ref().map_or(left.len(), |_| spot.prev_at);
        let options: Vec<Vec<&str>> = phrases
            .iter()
            .map(|p| p.words.iter().map(String::as_str).collect())
            .collect();
        let context = self.context.as_mut()?;
        let fits = context.score_phrases(&left[..from], &options, right).ok()?;
        let slots = 1 + usize::from(before.is_some());
        let (margin, floor) = care.bar();
        let (score, phrase) =
            self.clearest(fits, phrases, slots, (TYPO_WEIGHT, WORD_BONUS), margin)?;
        if score < floor * slots as f32 {
            return None;
        }
        self.decision(left, now, &spot, word_wrong, phrase)
            .map(|decision| Decision {
                typed: if word_wrong {
                    typed.to_string()
                } else {
                    decision.typed
                },
                ..decision
            })
    }

    fn decision(
        &mut self,
        left: &str,
        now: &str,
        spot: &Spot,
        word_wrong: bool,
        phrase: Phrase,
    ) -> Option<Decision> {
        let before = spot.before.as_ref();
        let from = before.map_or(left.len(), |_| spot.prev_at);
        let first = left[from..].chars().chain(now.chars()).next();
        let capital = first.filter(|c| *c != 'I' || starts_sentence(&left[..from]));
        let spoken: Vec<&str> = phrase
            .words
            .iter()
            .map(|w| if w == "i" { "I" } else { w })
            .collect();
        let text = match_case(
            &capital.map(String::from).unwrap_or_default(),
            &spoken.join(" "),
        );
        if text == format!("{}{now}", &left[from..]) {
            return None;
        }
        if phrase.words.len() == 1 + usize::from(before.is_some()) && !phrase.moved {
            let pieces = before
                .map(|(typed, _)| typed)
                .into_iter()
                .chain([&spot.word]);
            for (typed, fixed) in pieces.zip(&phrase.words) {
                if typed != fixed && distance(typed.as_bytes(), fixed.as_bytes()) <= 2 {
                    self.fixed_words.insert(fixed.clone(), typed.clone());
                }
            }
        }
        Some(Decision {
            from,
            text,
            typed: match before {
                Some((prev, _)) if !word_wrong => prev.clone(),
                _ => now.to_string(),
            },
        })
    }

    fn learn_hand_fix(&mut self, old: &str, new: &str) {
        let (old, new) = (old.to_lowercase(), new.to_lowercase());
        let known = self.speller.knows(&new) || self.learned.knows(&new);
        let common = |w: &str| self.lexicon.english(w).unwrap_or(0);
        if old != new
            && known
            && distance(old.as_bytes(), new.as_bytes()) <= 2
            && common(&old).saturating_mul(HAND_FIX_RATIO) < common(&new)
        {
            self.learned.fixed(&old, &new);
            self.learned.slipped(&old, &new);
        }
    }

    fn real_word_fix(
        &mut self,
        line: &str,
        left: &str,
        care: Care,
    ) -> Option<(usize, String, String)> {
        if care == Care::Careful {
            return None;
        }
        let trimmed = left.trim_end();
        let word = last_word(trimmed);
        let at = trimmed.len() - word.len();
        let after_space = trimmed[..at].chars().last().is_none_or(char::is_whitespace);
        let lower = word.to_lowercase();
        if word.is_empty() || word.contains('\'') || !after_space || self.keeps(&lower) {
            return None;
        }
        let confusable: Vec<String> = CONFUSABLE
            .iter()
            .filter(|set| set.contains(&lower.as_str()))
            .flat_map(|set| set.iter().filter(|w| **w != lower).map(|w| w.to_string()))
            .collect();
        let plain = word.len() >= 3 && word.bytes().all(|b| b.is_ascii_lowercase());
        let (alternatives, needed) = if !confusable.is_empty() {
            (confusable, CONFUSABLE_GAIN)
        } else if plain && self.lexicon.english(&lower).is_some() {
            (self.speller.slips_of(word), REAL_WORD_GAIN)
        } else {
            return None;
        };
        if alternatives.is_empty() || !self.doubts(line, at, |mark| mark.keep <= 1.0 - MIN_DOUBT) {
            return None;
        }
        let context = self.context.as_mut()?;
        let mut words = vec![lower.as_str()];
        words.extend(alternatives.iter().map(String::as_str));
        let fit = context
            .score(&line[..at], &words, &line[at + word.len()..])
            .ok()?;
        let (best, gain) = fit[1..]
            .iter()
            .enumerate()
            .map(|(i, f)| (i, f - fit[0]))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        let needed = needed
            - if care == Care::Eager {
                EAGER_EASING
            } else {
                0.0
            };
        (gain >= needed).then(|| (at, word.to_string(), match_case(word, &alternatives[best])))
    }

    fn apostrophe(&self, head: &str, tail: &str) -> Option<String> {
        let lower = head.to_lowercase();
        if head.is_empty() || !head.chars().all(char::is_alphabetic) {
            return None;
        }
        if tail == "s" && self.lexicon.english(&lower).is_some() {
            return Some(format!("{head}'s"));
        }
        let joined = format!("{head}{tail}");
        self.speller.fix(&joined, None).filter(|fixed| {
            fixed.contains('\'') && fixed.eq_ignore_ascii_case(&format!("{head}'{tail}"))
        })
    }

    fn wrong(&mut self, line: &str, at: usize, unknown: bool, care: Care) -> bool {
        if unknown {
            self.doubts(line, at, |mark| mark.keep <= 1.0 - MIN_DOUBT)
        } else {
            care != Care::Careful
                && self.reader.is_some()
                && self.doubts(line, at, |mark| mark.wrong_word >= STRONG_DOUBT)
        }
    }

    fn doubts(&mut self, line: &str, at: usize, enough: impl Fn(&Mark) -> bool) -> bool {
        let Some(reader) = &mut self.reader else {
            return true;
        };
        let start = sentence_start(&line[..at]);
        reader
            .marks(&line[start..])
            .ok()
            .and_then(|marks| marks.iter().find(|mark| mark.start + start == at))
            .is_none_or(enough)
    }

    fn keeps(&self, word: &str) -> bool {
        self.kept.contains(word) || self.learned.knows(word) || slang(word)
    }

    fn second_pass(&mut self, mut line: String, care: Care) -> (String, Vec<String>) {
        let mut changed = Vec::new();
        let mut body = line.len() - line.chars().last().map_or(0, char::len_utf8);
        let mut at = sentence_start(&line[..body]);
        while let Some((start, end)) = next_word(&line[..body], at) {
            at = end;
            let word = line[start..end].to_string();
            let left = &line[..start];
            let after_space = left
                .chars()
                .last()
                .is_none_or(|p| p.is_whitespace() || OPENERS.contains(p));
            if !after_space || self.keeps(&word.to_lowercase()) {
                continue;
            }
            let typed = self
                .fixed_words
                .get(&word.to_lowercase())
                .cloned()
                .unwrap_or_else(|| word.clone());
            let (from, text, typed) = if let Some(d) =
                self.decide(left, &typed, &word, &line[end..], care)
            {
                (d.from, d.text, d.typed)
            } else if let Some((from, typed, meant)) = self.real_word_fix(&line, &line[..end], care)
            {
                (from, meant, typed)
            } else {
                continue;
            };
            line.replace_range(from..end, &text);
            at = from + text.len();
            body = body + at - end;
            changed.push(typed);
        }
        (line, changed)
    }

    fn with_grammar(&mut self, line: String, capitals: bool, care: Care) -> (String, Vec<String>) {
        let end = line.len() - line.chars().last().map_or(0, char::len_utf8);
        let start = sentence_start(&line[..end]);
        let (mut sentence, mut changed) = (line[start..].to_string(), Vec::new());
        for _ in 0..READINGS {
            let mut edits = self.rule_edits(&sentence, capitals);
            if edits.is_empty() {
                edits = self.reader_edits(&sentence, care);
            }
            if edits.is_empty() {
                break;
            }
            for (start, end, text) in edits.into_iter().rev() {
                let old = sentence[start..end].trim();
                if !old.eq_ignore_ascii_case(&text) {
                    changed.push(old.to_string());
                }
                sentence.replace_range(start..end, &text);
            }
        }
        changed.reverse();
        (format!("{}{sentence}", &line[..start]), changed)
    }

    fn rule_edits(&mut self, sentence: &str, capitals: bool) -> Vec<(usize, usize, String)> {
        let mut fixes = self.grammar.check(sentence);
        fixes.retain(|fix| {
            let old = &sentence[fix.start..fix.end];
            !self.kept.contains(&old.trim().to_lowercase())
                && (capitals || !fix.replacement.eq_ignore_ascii_case(old))
        });
        fixes
            .into_iter()
            .map(|fix| (fix.start, fix.end, fix.replacement))
            .collect()
    }

    fn reader_edits(&mut self, sentence: &str, care: Care) -> Vec<(usize, usize, String)> {
        if !self.grammar.mostly_english(sentence) {
            return Vec::new();
        }
        let Some(edits) = self.reader.as_mut().and_then(|r| r.edits(sentence).ok()) else {
            return Vec::new();
        };
        edits
            .into_iter()
            .filter(|edit| {
                let old = sentence[edit.start..edit.end].trim();
                let name = old != "I"
                    && old.starts_with(char::is_uppercase)
                    && !sentence[..edit.start].trim().is_empty();
                edit.sure >= care.grammar_bar()
                    && !name
                    && !self.keeps(&old.to_lowercase())
                    && !self.common_foreign(&old.to_lowercase())
            })
            .map(|edit| (edit.start, edit.end, edit.text))
            .collect()
    }
}

fn slang(word: &str) -> bool {
    include_str!("../assets/slang.txt")
        .lines()
        .any(|line| line.split('\t').next() == Some(word))
}

fn sentence_start(text: &str) -> usize {
    text.rfind(|c| SENTENCE_ENDS.contains(c))
        .map_or(0, |i| i + 1)
}

fn capitalised(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(char::is_uppercase) && chars.all(char::is_lowercase)
}

fn starts_sentence(left: &str) -> bool {
    left.trim_end().is_empty() || left.trim_end().ends_with(['.', '!', '?'])
}

fn next_word(text: &str, from: usize) -> Option<(usize, usize)> {
    let part = |c: char| c.is_alphanumeric() || c == '\'';
    let start = from + text[from..].find(part)?;
    let end = text[start..]
        .find(|c| !part(c))
        .map_or(text.len(), |len| start + len);
    Some((start, end))
}

fn last_word(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '\'')
        .last()
        .map_or(text.len(), |(i, _)| i);
    &text[start..]
}

fn words(line: &str) -> Vec<String> {
    line.split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn changed_words(from: &str, to: &str) -> Vec<Range<usize>> {
    let old: Vec<&str> = from.split_whitespace().collect();
    let new: Vec<&str> = to.split_whitespace().collect();
    let mut same = vec![vec![0usize; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            same[i][j] = if old[i] == new[j] {
                same[i + 1][j + 1] + 1
            } else {
                same[i + 1][j].max(same[i][j + 1])
            };
        }
    }
    let (mut i, mut changed) = (0, Vec::new());
    for (j, word) in new.iter().enumerate() {
        while i < old.len() && old[i] != *word && same[i + 1][j] == same[i][j] {
            i += 1;
        }
        if i < old.len() && old[i] == *word {
            i += 1;
        } else {
            let start = word.as_ptr() as usize - to.as_ptr() as usize;
            changed.push(start..start + word.len());
        }
    }
    changed
}

fn diff(from: &str, to: &str) -> Fix {
    let same = from
        .chars()
        .zip(to.chars())
        .take_while(|(a, b)| a == b)
        .count();
    Fix {
        erase: from.chars().count() - same,
        text: to.chars().skip(same).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Options = Options {
        spelling: true,
        grammar: true,
        learn: true,
        care: Care::Balanced,
    };

    fn typed(session: &mut Session, text: &str) -> String {
        let mut screen: Vec<char> = Vec::new();
        for c in text.chars() {
            screen.push(c);
            session.push(c, ALL);
            if let Some(fix) = session.pending() {
                screen.truncate(screen.len() - fix.erase);
                screen.extend(fix.text.chars());
                session.commit();
            }
        }
        screen.into_iter().collect()
    }

    #[test]
    fn fixes_spelling_as_words_end_and_grammar_as_sentences_end() {
        let mut session = Session::new(Learned::default());
        assert_eq!(typed(&mut session, "teh dog "), "the dog ");
        session.reset();
        assert_eq!(
            typed(&mut session, "Apprently it;s fine. "),
            "Apparently it's fine. "
        );
        session.reset();
        assert_eq!(typed(&mut session, "I don;t know "), "I don't know ");
    }

    #[test]
    fn shows_better_grammar_and_leaves_the_text_alone_until_it_is_taken() {
        let mut session = Session::new(Learned::default());
        assert_eq!(typed(&mut session, "I ate a apple."), "I ate a apple.");
        session.check(ALL);
        let offer = session.offer().unwrap();
        assert_eq!(offer.text, "I ate an apple");
        assert_eq!(offer.changed, [6..8]);
        typed(&mut session, " It");
        session.take_offer(true);
        assert_eq!(session.line, "I ate an apple. It");
        assert!(session.offer().is_none());
    }

    #[test]
    fn a_fix_that_comes_late_lands_with_the_next_key() {
        let mut session = Session::new(Learned::default());
        for c in "teh d".chars() {
            session.push(c, ALL);
        }
        assert_eq!(session.pending(), Some(diff("teh d", "the d")));
        session.commit();
        assert_eq!(session.pending(), None);
    }

    #[test]
    fn expands_text_shortcuts() {
        let mut session = Session::new(Learned::default());
        session.set_shortcuts(HashMap::from([("name".into(), "Suhamaiti".into())]));
        assert_eq!(typed(&mut session, "I am ;name "), "I am Suhamaiti ");
        session.reset();
        assert_eq!(typed(&mut session, "it;s ;other "), "it's ;other ");
    }

    fn pause(session: &mut Session) -> String {
        session.check(ALL);
        session.take_offer(true);
        session.commit();
        session.line.clone()
    }

    #[test]
    fn puts_a_slipped_space_back_and_keeps_it_there() {
        for (slipped, wanted) in [
            (
                "we can merge it into main a dmake a release ",
                "we can merge it into main and make a release ",
            ),
            (
                "a small neurtal network can help ",
                "a small neural network can help ",
            ),
            (
                "I got it brom the shop and it is nt bad.",
                "I got it from the shop and it is not bad.",
            ),
            (
                "are there any food sources fort hese vitamins ",
                "are there any food sources for these vitamins ",
            ),
            (
                "i am looking forn ew sunglasses ",
                "I am looking for new sunglasses ",
            ),
            ("the best wayt o prepare it ", "the best way to prepare it "),
            ("How ever it is an other day ", "However it is another day "),
            (
                "try a bigger model,m but slowly ",
                "try a bigger model, but slowly ",
            ),
            (
                "what i sthe largest mountain in the world ",
                "what is the largest mountain in the world ",
            ),
        ] {
            let mut session = Session::new(Learned::default());
            typed(&mut session, slipped);
            assert_eq!(pause(&mut session), wanted);
        }
    }

    #[test]
    fn checks_the_sentence_on_a_pause_but_not_the_unfinished_word() {
        let mut session = Session::new(Learned::default());
        typed(&mut session, "a small neurtal network can hel");
        assert_eq!(pause(&mut session), "a small neural network can hel");
        session.check(ALL);
        assert!(session.offer().is_none());
    }

    #[test]
    fn fixes_grammar_on_a_pause_without_adding_a_capital() {
        let mut session = Session::new(Learned::default());
        typed(&mut session, "he have a car ");
        assert_eq!(pause(&mut session), "he has a car ");
    }

    #[test]
    fn does_what_the_readme_says() {
        let mut wrong = Vec::new();
        for (slipped, wanted) in [
            (
                "i wsa thinkin gwe shuold of went their yesterday ",
                "I was thinking we should have gone there yesterday ",
            ),
            ("i lik eit a lot ", "I like it a lot "),
            ("i got it form the shop ", "I got it from the shop "),
            (
                "she have two cat and is look for a new house ",
                "she has two cats and is looking for a new house ",
            ),
        ] {
            let mut session = Session::new(Learned::default());
            typed(&mut session, slipped);
            let got = pause(&mut session);
            if got != wanted {
                wrong.push(got);
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn fixes_a_word_in_the_language_being_written() {
        let mut session = Session::new(Learned::default());
        for (text, wanted) in [
            ("tumi keomn acho ", "tumi kemon acho "),
            (
                "mujhe lagta hai kal milet hain ",
                "mujhe lagta hai kal milte hain ",
            ),
            ("the train is alte today ", "the train is late today "),
        ] {
            assert_eq!(typed(&mut session, text), wanted);
        }
    }

    #[test]
    fn leaves_slang_alone() {
        for line in ["gg well played ", "ima head out now "] {
            let mut session = Session::new(Learned::default());
            typed(&mut session, line);
            assert_eq!(pause(&mut session), line);
        }
    }

    #[test]
    fn a_fix_taken_back_stays_that_way() {
        let mut session = Session::new(Learned::default());
        assert_eq!(typed(&mut session, "teh "), "the ");
        assert!(session.can_undo());
        session.undo_fix(true);
        assert_eq!(session.pending(), Some(diff("the ", "teh ")));
        session.commit();
        typed(&mut session, "dog ran ");
        assert_eq!(pause(&mut session), "teh dog ran ");
        session.reset();
        assert_eq!(typed(&mut session, "teh "), "teh ");
    }

    #[test]
    fn a_fix_can_be_undone_only_until_the_next_key() {
        let mut session = Session::new(Learned::default());
        typed(&mut session, "teh c");
        assert!(!session.can_undo());
    }

    #[test]
    fn remembers_an_unknown_word_fixed_from_the_window() {
        let mut session = Session::new(Learned::default());
        session.line = "he have qzrt ".into();
        session.offered = Some(Offered {
            start: 0,
            typed: "he have qzrt".into(),
            offer: Offer {
                text: "he has quart".into(),
                changed: Vec::new(),
            },
            words: Vec::new(),
            fixed_words: HashMap::new(),
        });
        session.take_offer(true);
        assert_eq!(session.learned.fix_of("qzrt"), Some("quart"));
        assert_eq!(session.learned.fix_of("have"), None);
    }

    #[test]
    fn a_word_typed_again_after_its_fix_is_left_alone() {
        let mut session = Session::new(Learned::default());
        assert_eq!(typed(&mut session, "teh "), "the ");
        for _ in 0..4 {
            session.backspace();
        }
        assert_eq!(session.pending(), None);
        assert_eq!(typed(&mut session, "teh "), "teh ");
    }

    #[test]
    fn learns_a_typo_you_fix_by_hand_twice() {
        let mut session = Session::new(Learned::default());
        for _ in 0..2 {
            session.reset();
            assert_eq!(typed(&mut session, "ort "), "ort ");
            for _ in 0..4 {
                session.backspace();
            }
            assert_eq!(typed(&mut session, "or "), "or ");
        }
        session.reset();
        assert_eq!(typed(&mut session, "ort "), "or ");
        for _ in 0..2 {
            session.reset();
            typed(&mut session, "cat ");
            for _ in 0..4 {
                session.backspace();
            }
            typed(&mut session, "car ");
        }
        session.reset();
        assert_eq!(typed(&mut session, "cat "), "cat ");
    }

    #[test]
    fn suggests_completions_and_next_words() {
        let mut session = Session::new(Learned::default());
        typed(&mut session, "th");
        let done = session.suggestions(3);
        assert!(
            !done.is_empty() && done.iter().all(|w| w.starts_with("th")),
            "{done:?}"
        );
        session.accept(0, 3);
        assert_eq!(session.line, format!("{} ", done[0]));
        assert_eq!(session.typed_word(), "");
        session.reset();
        typed(&mut session, "thank ");
        assert!(!session.suggestions(3).is_empty());
    }

    #[test]
    fn learns_your_pairs_first() {
        let mut session = Session::new(Learned::default());
        typed(&mut session, "thank goodness");
        session.enter(true);
        typed(&mut session, "thank ");
        assert_eq!(
            session.suggestions(3).first().map(String::as_str),
            Some("goodness")
        );
    }

    #[test]
    fn diffs_from_where_the_text_differs() {
        assert_eq!(
            diff("a teh ", "a the "),
            Fix {
                erase: 3,
                text: "he ".into()
            }
        );
    }
}
