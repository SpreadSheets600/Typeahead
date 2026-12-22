use std::collections::{HashMap, HashSet};

use crate::{
    Context, Grammar, Lexicon, Reader, Speller,
    learn::Learned,
    phrases::Before,
    reader::Mark,
    spell::{distance, match_case},
};

const SEPARATORS: &str = " ,!?;:";
const CLOSERS: &str = ".)";
const SENTENCE_ENDS: &str = ".!?";
const OPENERS: &str = "(\"[{\u{201c}\u{2018}";

const MIN_PREFIX: usize = 2;

const REAL_WORD_GAIN: f32 = 8.0;

const ENTER_WORDS: usize = 3;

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

struct Proposal {
    target: String,
    words: Vec<String>,
    grammar: Vec<String>,
}

struct Undo {
    before: String,
    words: Vec<String>,
    grammar: Vec<String>,
}

pub struct Session {
    speller: Speller,
    grammar: Grammar,
    lexicon: Lexicon,
    context: Option<Context>,
    reader: Option<Reader>,
    learned: Learned,
    line: String,
    proposed: Option<Proposal>,
    undo: Option<Undo>,
    erased: Option<(usize, String)>,
    shortcuts: HashMap<String, String>,
    fixed_words: HashMap<String, String>,
    kept: HashSet<String>,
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
            proposed: None,
            undo: None,
            erased: None,
            shortcuts: HashMap::new(),
            fixed_words: HashMap::new(),
            kept: HashSet::new(),
        }
    }

    pub fn set_shortcuts(&mut self, shortcuts: HashMap<String, String>) {
        self.shortcuts = shortcuts;
    }

    pub fn learned(&mut self) -> &mut Learned {
        &mut self.learned
    }

    pub fn push(&mut self, c: char, options: Options) -> Option<Fix> {
        self.proposed = None;
        self.undo = None;
        self.line.push(c);
        let proposal = self.fixed_line(c, options)?;
        let fix = diff(&self.line, &proposal.target);
        self.proposed = Some(proposal);
        Some(fix)
    }

    pub fn settle(&mut self, options: Options) -> Option<Fix> {
        self.proposed = None;
        let (body, unfinished) = self
            .line
            .split_at(self.line.len() - self.typed_word().len());
        if body.trim().is_empty() {
            return None;
        }
        let (mut body, unfinished) = (body.to_string(), unfinished.to_string());
        let (mut words, mut grammar) = (Vec::new(), Vec::new());
        if options.spelling {
            (body, words) = self.second_pass(body, options.care);
        }
        if options.grammar {
            (body, grammar) = self.with_grammar(body, false, options.care);
        }
        let target = body + &unfinished;
        if target == self.line {
            return None;
        }
        let fix = diff(&self.line, &target);
        self.erased = None;
        self.proposed = Some(Proposal {
            target,
            words,
            grammar,
        });
        Some(fix)
    }

    pub fn finish(&mut self, options: Options) -> Option<Fix> {
        if words(&self.line).len() < ENTER_WORDS {
            return None;
        }
        let typed = self.line.clone();
        let unfinished = !self.typed_word().is_empty();
        if unfinished && self.push(' ', options).is_some() {
            self.commit();
        }
        if self.settle(options).is_some() {
            self.commit();
        }
        if unfinished {
            self.line.pop();
        }
        (self.line != typed).then(|| diff(&typed, &self.line))
    }

    pub fn commit(&mut self) {
        if let Some(proposal) = self.proposed.take() {
            self.undo = Some(Undo {
                before: std::mem::replace(&mut self.line, proposal.target),
                words: proposal.words,
                grammar: proposal.grammar,
            });
        }
    }

    pub fn drop_fix(&mut self) {
        self.proposed = None;
    }

    pub fn backspace(&mut self) -> Option<Fix> {
        self.proposed = None;
        let removed = self.line.pop();
        if let Some(fix) = self.take_back(true) {
            return Some(fix);
        }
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
        None
    }

    pub fn undo_fix(&mut self) -> Option<Fix> {
        self.take_back(false)
    }

    fn take_back(&mut self, drop_last: bool) -> Option<Fix> {
        let undo = self.undo.take()?;
        if let [word] = undo.words.as_slice() {
            self.learned.reverted(word);
        }
        self.kept.extend(
            undo.words
                .iter()
                .chain(&undo.grammar)
                .map(|w| w.to_lowercase()),
        );
        let mut target = undo.before;
        if drop_last {
            target.pop();
        }
        let fix = diff(&self.line, &target);
        self.line = target;
        Some(fix)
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
        self.reset();
    }

    pub fn reset(&mut self) {
        self.line.clear();
        self.proposed = None;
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
        undo.words
            .first()
            .or(undo.grammar.first())
            .map(String::as_str)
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
            if self.after_romanized() {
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

    pub fn accept(&mut self, index: usize, k: usize) -> Option<Fix> {
        let chosen = self.suggestions(k).into_iter().nth(index)?;
        let typed = self.typed_word().len();
        let target = format!("{}{chosen} ", &self.line[..self.line.len() - typed]);
        let fix = diff(&self.line, &target);
        self.line = target;
        self.undo = None;
        Some(fix)
    }

    fn after_romanized(&self) -> bool {
        let before = &self.line[..self.line.len() - self.typed_word().len()];
        let prev = last_word(before.trim_end()).to_lowercase();
        !prev.is_empty() && self.lexicon.romanized(&prev).is_some()
    }

    fn fixed_line(&mut self, c: char, options: Options) -> Option<Proposal> {
        let ends_sentence = SENTENCE_ENDS.contains(c);
        if !SEPARATORS.contains(c) && !CLOSERS.contains(c) && !ends_sentence {
            return None;
        }
        let current = self.line.clone();
        let before = &current[..current.len() - c.len_utf8()];
        let (mut start, mut typed) = (before.len() - last_word(before).len(), None);
        if let Some(head) = before[..start].strip_suffix(';')
            && head.chars().last().is_none_or(char::is_whitespace)
            && let Some(text) = self.shortcuts.get(&before[start..].to_lowercase())
        {
            return Some(Proposal {
                target: format!("{head}{text}{c}"),
                words: Vec::new(),
                grammar: Vec::new(),
            });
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
            && options.learn
            && at == start
        {
            self.learn_hand_fix(&old, word);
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
            let sure = typed
                .or_else(|| {
                    let fix = self.learned.fix_of(&word.to_lowercase())?;
                    Some(match_case(word, fix))
                })
                .or_else(|| self.stray_capital(left, word, sentence_start))
                .or_else(|| {
                    let half = word.len() <= 2 && self.after_a_typo(left);
                    (!half)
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
            } else if let Some(decision) = self.decide(left, word, word, "", options.care) {
                line = format!("{}{}{c}", &left[..decision.from], decision.text);
                changed = Some(decision.typed);
            }
        }
        if options.spelling
            && let Some((at, typo, meant)) = self.real_word_fix(&line, left, options.care)
        {
            line = format!("{}{meant}{}", &line[..at], &line[at + typo.len()..]);
            changed = changed.or(Some(typo));
        }
        let before_prev = left.trim_end();
        let before_prev = &before_prev[..before_prev.len() - last_word(before_prev).len()];
        if options.spelling
            && !before_prev.trim().is_empty()
            && let Some((at, typo, meant)) = self.real_word_fix(&line, before_prev, options.care)
        {
            line = format!("{}{meant}{}", &line[..at], &line[at + typo.len()..]);
            changed = changed.or(Some(typo));
        }
        if options.spelling && ends_sentence {
            (line, _) = self.second_pass(line, options.care);
        }
        let mut grammar = Vec::new();
        if options.grammar && ends_sentence {
            (line, grammar) = self.with_grammar(line, true, options.care);
        }
        (line != self.line).then(|| Proposal {
            target: line,
            words: changed.into_iter().collect(),
            grammar,
        })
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

    fn decide(
        &mut self,
        left: &str,
        typed: &str,
        now: &str,
        right: &str,
        care: Care,
    ) -> Option<Decision> {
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
        let refixed = prev_typed != prev;

        let foreign =
            |w: &str| self.lexicon.english(w).is_none() && self.lexicon.romanized(w).is_some();
        let next = words(right).into_iter().next().unwrap_or_default();
        if foreign(&next) || foreign(&prev.to_lowercase()) {
            return None;
        }
        let unknown = self.speller.fixable(&word);
        let before_known = before
            .as_ref()
            .is_some_and(|(typed, _)| !self.speller.fixable(typed));
        let seen = format!("{left}{typed}{right}");
        let word_wrong =
            (word.len() > 1 || before.is_none()) && self.wrong(&seen, left.len(), unknown, care);
        let before_wrong =
            before.is_some() && (refixed || self.wrong(&seen, prev_at, !before_known, care));
        if !word_wrong && !before_wrong {
            return None;
        }

        let around = before.as_ref().map(|(typed, now)| Before {
            typed,
            now: (refixed || !(before_wrong && before_known))
                .then_some(now.as_str())
                .filter(|now| self.speller.knows(now)),
        });
        let phrases = self.speller.phrases(around, &word, word_wrong);
        let from = if before.is_some() {
            prev_at
        } else {
            left.len()
        };
        let options: Vec<Vec<&str>> = phrases
            .iter()
            .map(|p| p.words.iter().map(String::as_str).collect())
            .collect();
        let Some(context) = &mut self.context else {
            let prev = before.as_ref().map(|(_, now)| now.as_str());
            let fixed = self.speller.fix(&word, prev)?;
            return Some(Decision {
                from: left.len(),
                text: match_case(typed, &fixed),
                typed: typed.to_string(),
            });
        };
        let fit = context.score_phrases(&left[..from], &options, right).ok()?;
        let slots = 1 + usize::from(before.is_some());
        let mut ranked: Vec<(f32, &Vec<&str>, bool)> = fit
            .into_iter()
            .zip(&phrases)
            .zip(&options)
            .map(|((fit, phrase), words)| {
                let personal: f32 = words
                    .iter()
                    .map(|w| (1.0 + self.learned.usage(w) as f32).ln())
                    .sum();
                let more_words = words.len() as f32 - slots as f32;
                let score = fit - TYPO_WEIGHT * phrase.cost
                    + WORD_BONUS * more_words
                    + PERSONAL_WEIGHT * personal;
                (score, words, phrase.moved)
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (score, words, moved) = ranked.first()?;
        let (margin, floor) = care.bar();
        let clear = ranked
            .get(1)
            .is_none_or(|(next, ..)| score - next >= margin);
        if !clear || *score < floor * slots as f32 {
            return None;
        }

        let first = left[from..].chars().chain(now.chars()).next();
        let capital = first.filter(|c| *c != 'I' || starts_sentence(&left[..from]));
        let spoken: Vec<&str> = words
            .iter()
            .map(|w| if *w == "i" { "I" } else { w })
            .collect();
        let text = match_case(
            &capital.map(String::from).unwrap_or_default(),
            &spoken.join(" "),
        );
        if text == format!("{}{now}", &left[from..]) {
            return None;
        }
        if words.len() == slots && !moved {
            let pieces = before.iter().map(|(typed, _)| typed).chain([&word]);
            for (typed, fixed) in pieces.zip(words.iter()) {
                if typed != fixed && distance(typed.as_bytes(), fixed.as_bytes()) <= 2 {
                    self.fixed_words.insert(fixed.to_string(), typed.clone());
                }
            }
        }
        Some(Decision {
            from,
            text,
            typed: match before {
                Some((prev, _)) if !word_wrong => prev,
                _ => typed.to_string(),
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
        if word.is_empty()
            || word.contains('\'')
            || !after_space
            || self.keeps(&lower)
            || do_be(&lower, &line[at + word.len()..])
        {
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
                    && !do_be(old, &sentence[edit.end..])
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

fn do_be(word: &str, right: &str) -> bool {
    word == "do" && right.starts_with(" be ")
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
            if let Some(fix) = session.push(c, ALL) {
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
        session.reset();
        assert_eq!(typed(&mut session, "I ate a apple."), "I ate an apple.");
    }

    #[test]
    fn expands_text_shortcuts() {
        let mut session = Session::new(Learned::default());
        session.set_shortcuts(HashMap::from([("name".into(), "Suhamaiti".into())]));
        assert_eq!(typed(&mut session, "I am ;name "), "I am Suhamaiti ");
        session.reset();
        assert_eq!(typed(&mut session, "it;s ;other "), "it's ;other ");
    }

    #[test]
    fn rethinks_a_fix_once_the_words_after_it_are_typed() {
        let mut session = Session::new(Learned::default());
        assert_eq!(
            typed(&mut session, "a small neurtal network can help."),
            "A small neural network can help."
        );
    }

    #[test]
    fn fixes_a_wrong_first_letter_when_the_sentence_is_sure() {
        let mut session = Session::new(Learned::default());
        assert_eq!(
            typed(&mut session, "I got it brom the shop and it is nt bad."),
            "I got it from the shop and it is not bad."
        );
    }

    #[test]
    fn moves_a_space_typed_one_letter_early() {
        let mut session = Session::new(Learned::default());
        assert_eq!(
            typed(&mut session, "we can merge it into main a dmake a release "),
            "we can merge it into main and make a release "
        );
    }

    fn pause(session: &mut Session) -> String {
        if session.settle(ALL).is_some() {
            session.commit();
        }
        session.line.clone()
    }

    #[test]
    fn puts_a_slipped_space_back_and_keeps_it_there() {
        for (slipped, wanted) in [
            (
                "are there any food sources fort hese vitamins ",
                "are there any food sources for these vitamins ",
            ),
            (
                "i am looking forn ew sunglasses ",
                "I am looking for new sunglasses ",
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
        assert_eq!(session.settle(ALL), None);
    }

    #[test]
    fn checks_the_last_word_and_the_sentence_on_enter() {
        for (line, wanted) in [
            ("he have a crazy idae", "he has a crazy idea"),
            ("we should go home", "we should go home"),
        ] {
            let mut session = Session::new(Learned::default());
            let mut screen: Vec<char> = typed(&mut session, line).chars().collect();
            if let Some(fix) = session.finish(ALL) {
                screen.truncate(screen.len() - fix.erase);
                screen.extend(fix.text.chars());
            }
            assert_eq!(screen.into_iter().collect::<String>(), session.line);
            assert_eq!(session.line, wanted);
        }
    }

    #[test]
    fn leaves_a_search_box_alone_on_enter() {
        let mut session = Session::new(Learned::default());
        typed(&mut session, "githb");
        assert_eq!(session.finish(ALL), None);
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
    fn leaves_slang_alone() {
        for line in [
            "gg well played ",
            "ima head out now ",
            "it do be like that ",
        ] {
            let mut session = Session::new(Learned::default());
            typed(&mut session, line);
            assert_eq!(pause(&mut session), line);
        }
    }

    #[test]
    fn a_fix_taken_back_stays_that_way() {
        let mut session = Session::new(Learned::default());
        assert_eq!(typed(&mut session, "teh "), "the ");
        assert!(session.undo_fix().is_some());
        typed(&mut session, "dog ran ");
        assert_eq!(pause(&mut session), "teh dog ran ");
    }

    #[test]
    fn checks_the_sentence_again_when_it_ends() {
        let mut session = Session::new(Learned::default());
        assert_eq!(
            typed(&mut session, "I want to go their."),
            "I want to go there."
        );
    }

    #[test]
    fn backspace_takes_a_fix_back_and_twice_makes_the_word_yours() {
        let mut session = Session::new(Learned::default());
        for _ in 0..2 {
            session.reset();
            assert_eq!(typed(&mut session, "teh "), "the ");
            assert_eq!(session.last_fix(), Some("teh"));
            assert_eq!(
                session.backspace(),
                Some(Fix {
                    erase: 2,
                    text: "eh".into()
                })
            );
        }
        session.reset();
        assert_eq!(typed(&mut session, "teh "), "teh ");
    }

    #[test]
    fn learns_a_typo_you_fix_by_hand_twice() {
        let mut session = Session::new(Learned::default());
        for _ in 0..2 {
            session.reset();
            assert_eq!(typed(&mut session, "ort "), "ort ");
            for _ in 0..4 {
                assert_eq!(session.backspace(), None);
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
        let fix = session.accept(0, 3).unwrap();
        assert!(fix.erase <= 2 && fix.text.ends_with(' '), "{fix:?}");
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
