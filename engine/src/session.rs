//! The typing pipeline: it mirrors the line being typed, proposes fixes as words and sentences
//! end, offers completions and next words, and learns from finished lines. The app sends it
//! keys and applies the fixes; nothing here touches the screen.
use std::collections::HashMap;

use crate::{
    Context, Grammar, Lexicon, Speller,
    learn::Learned,
    spell::{distance, match_case},
};

const SEPARATORS: &str = " ,!?;:";
const CLOSERS: &str = ".)";
const SENTENCE_ENDS: &str = ".!?";
const OPENERS: &str = "(\"[{\u{201c}\u{2018}";

/// Letters typed before completions are offered.
const MIN_PREFIX: usize = 2;

/// How many nats better a slip of a real word must fit the sentence before it replaces the word
/// you typed ("three are" to "there are"): about 3000 times as likely, so correct words stay.
const REAL_WORD_GAIN: f32 = 8.0;

/// How many nats better a commonly confused word must fit ("their going" to "they're going"):
/// about 150 times as likely. Lower than for any slip, because these mix-ups are common.
const CONFUSABLE_GAIN: f32 = 5.0;

/// How much more common a word must be than the one you erased for it to be learned as that
/// one's fix: "ot" to "to" is learned, a change of mind like "cat" to "car" is not.
const HAND_FIX_RATIO: u64 = 1000;

/// Words often typed for each other.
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

/// How much your own use of a word counts when ranking spelling fixes.
const PERSONAL_WEIGHT: f32 = 0.5;

/// Completions looked up before the sentence model ranks them.
const COMPLETIONS: usize = 8;

/// Erase `erase` characters before the caret, then type `text`.
#[derive(Debug, PartialEq)]
pub struct Fix {
    pub erase: usize,
    pub text: String,
}

/// How readily real words are replaced.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Care {
    /// Only typos: a real word you typed is never replaced.
    Careful,
    #[default]
    Balanced,
    /// Also real words that fit the sentence somewhat less clearly.
    Eager,
}

/// How many nats lower Eager sets the bar for replacing a real word.
const EAGER_EASING: f32 = 2.0;

/// What to fix, from the settings.
#[derive(Clone, Copy)]
pub struct Options {
    pub spelling: bool,
    pub grammar: bool,
    /// Learn the typos you fix by hand.
    pub learn: bool,
    pub care: Care,
}

struct Undo {
    /// The line as typed, before the fix.
    before: String,
    /// The word the speller changed, if it did.
    word: Option<String>,
}

pub struct Session {
    speller: Speller,
    grammar: Grammar,
    lexicon: Lexicon,
    /// The sentence model; without it the engine works from word frequencies alone.
    context: Option<Context>,
    learned: Learned,
    line: String,
    proposed: Option<(String, Option<String>)>,
    undo: Option<Undo>,
    /// A finished word you backspaced into, and where it starts: what you type there instead
    /// may be its fix.
    erased: Option<(usize, String)>,
    /// Text shortcuts: ";name" and a space becomes the text.
    shortcuts: HashMap<String, String>,
}

impl Session {
    pub fn new(learned: Learned) -> Self {
        Self {
            speller: Speller::new(Lexicon::bundled()),
            grammar: Grammar::default(),
            lexicon: Lexicon::bundled(),
            context: Context::bundled()
                .inspect_err(|e| eprintln!("no sentence model: {e}"))
                .ok(),
            learned,
            line: String::new(),
            proposed: None,
            undo: None,
            erased: None,
            shortcuts: HashMap::new(),
        }
    }

    /// The text shortcuts, by lowercase name without the ";".
    pub fn set_shortcuts(&mut self, shortcuts: HashMap<String, String>) {
        self.shortcuts = shortcuts;
    }

    /// What was learned, for changes made in the settings.
    pub fn learned(&mut self) -> &mut Learned {
        &mut self.learned
    }

    /// A typed character. Returns a fix to apply now; follow it with `commit` once applied, or
    /// `drop_fix` when it could not be.
    pub fn push(&mut self, c: char, options: Options) -> Option<Fix> {
        self.proposed = None;
        self.undo = None;
        self.line.push(c);
        let (target, word) = self.fixed_line(c, options)?;
        let fix = diff(&self.line, &target);
        self.proposed = Some((target, word));
        Some(fix)
    }

    /// The fix from the last `push` was applied on screen.
    pub fn commit(&mut self) {
        if let Some((target, word)) = self.proposed.take() {
            let before = std::mem::replace(&mut self.line, target);
            self.undo = Some(Undo { before, word });
        }
    }

    /// The fix from the last `push` was not applied.
    pub fn drop_fix(&mut self) {
        self.proposed = None;
    }

    /// Backspace, which the app has already applied. Right after a fix it returns the fix that
    /// puts back what was typed; taking back the same word's fix twice makes the word yours.
    pub fn backspace(&mut self) -> Option<Fix> {
        self.proposed = None;
        let removed = self.line.pop();
        // The backspace removed the fix's last character, so the typed one goes too.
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

    /// Put back what was typed before the last fix, as when "keep" is clicked on the strip.
    pub fn undo_fix(&mut self) -> Option<Fix> {
        self.take_back(false)
    }

    fn take_back(&mut self, drop_last: bool) -> Option<Fix> {
        let undo = self.undo.take()?;
        if let Some(word) = &undo.word {
            self.learned.reverted(word);
        }
        let mut target = undo.before;
        if drop_last {
            target.pop();
        }
        let fix = diff(&self.line, &target);
        self.line = target;
        Some(fix)
    }

    /// The line is finished. With `learn`, its words and pairs are learned.
    pub fn enter(&mut self, learn: bool) {
        if learn {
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

    /// The caret moved somewhere unknown: forget the line.
    pub fn reset(&mut self) {
        self.line.clear();
        self.proposed = None;
        self.undo = None;
        self.erased = None;
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_empty()
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.learned.save()
    }

    /// The word being typed, or "" between words.
    pub fn typed_word(&self) -> &str {
        last_word(&self.line)
    }

    /// The word as typed before the last fix, while Backspace can still take the fix back.
    pub fn last_fix(&self) -> Option<&str> {
        self.undo.as_ref()?.word.as_deref()
    }

    /// Up to `k` completions of the word being typed, or the next words after a finished one.
    /// Your own words and pairs come first.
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
            // The sentence picks among the common completions: "I would like to dr" -> "drink".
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

    /// Take suggestion `index`: the word being typed is replaced, or the word is added, with a
    /// space after it.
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

    /// The line with the word or sentence that `c` just ended fixed, and the word the speller
    /// changed, or `None` when nothing changes.
    fn fixed_line(&mut self, c: char, options: Options) -> Option<(String, Option<String>)> {
        let ends_sentence = SENTENCE_ENDS.contains(c);
        if !SEPARATORS.contains(c) && !CLOSERS.contains(c) && !ends_sentence {
            return None;
        }
        // A copy, so the checks below can borrow the session mutably.
        let current = self.line.clone();
        let before = &current[..current.len() - c.len_utf8()];
        let (mut start, mut typed) = (before.len() - last_word(before).len(), None);
        if let Some(head) = before[..start].strip_suffix(';')
            && head.chars().last().is_none_or(char::is_whitespace)
            && let Some(text) = self.shortcuts.get(&before[start..].to_lowercase())
        {
            return Some((format!("{head}{text}{c}"), None));
        }
        // ";" sits next to "'": "it;s" is "it's" and "don;t" is "don't".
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
        // "i.e." and "(i)" are not the pronoun.
        let pronoun_letter = CLOSERS.contains(c) && word.eq_ignore_ascii_case("i");
        let sentence_start =
            left.trim_end().is_empty() || left.trim_end().ends_with(['.', '!', '?']);
        let prev = (!sentence_start)
            .then(|| last_word(left.trim_end()).to_lowercase())
            .filter(|p| !p.is_empty() && left.trim_end().ends_with(char::is_alphabetic));

        let mut line = current.clone();
        let mut changed = None;
        if options.spelling
            && !word.is_empty()
            && after_space
            && !pronoun_letter
            && !self.learned.knows(&word.to_lowercase())
            && let Some(fixed) = typed
                .or_else(|| {
                    let fix = self.learned.fix_of(&word.to_lowercase())?;
                    Some(match_case(word, fix))
                })
                .or_else(|| {
                    spell(
                        &self.speller,
                        &mut self.context,
                        &self.learned,
                        word,
                        prev.as_deref(),
                        sentence_start,
                        (left, ""),
                    )
                })
        {
            line = format!("{left}{fixed}{c}");
            changed = Some(word.to_string());
        }
        if options.spelling
            && let Some((at, typo, meant)) = self.real_word_fix(&line, left, options.care)
        {
            line = format!("{}{meant}{}", &line[..at], &line[at + typo.len()..]);
            changed = changed.or(Some(typo));
        }
        if options.spelling && ends_sentence {
            line = self.second_pass(line, options.care);
        }
        if options.grammar && ends_sentence {
            line = self.with_grammar(line);
        }
        (line != self.line).then_some((line, changed))
    }

    /// You erased `old` and typed `new` in its place: a typo fixed by hand when `new` is a
    /// known word close to it and far more common.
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
        }
    }

    /// A real word typed by mistake just before the word that ended ("three are"): checked now
    /// that the word after it is known, and fixed only when a slip of it fits far better.
    /// Returns where it starts in `line`, the word, and its fix.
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
        // An apostrophe is typed on purpose, and the model misjudges words it splits ("it's").
        if word.is_empty() || word.contains('\'') || !after_space || self.learned.knows(&lower) {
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
        } else if plain {
            (self.speller.slips_of(word), REAL_WORD_GAIN)
        } else {
            return None;
        };
        if alternatives.is_empty() {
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

    /// `head;tail` as a contraction or possessive, when it reads as one.
    fn apostrophe(&self, head: &str, tail: &str) -> Option<String> {
        let lower = head.to_lowercase();
        if head.is_empty() || !head.chars().all(char::is_alphabetic) {
            return None;
        }
        if tail == "s" && self.lexicon.english(&lower).is_some() {
            return Some(format!("{head}'s"));
        }
        // "dont" and "im" are known slips that put the apostrophe back.
        let joined = format!("{head}{tail}");
        self.speller.fix(&joined, None).filter(|fixed| {
            fixed.contains('\'') && fixed.eq_ignore_ascii_case(&format!("{head}'{tail}"))
        })
    }

    /// `line` with each word of the sentence it ends with checked again, now with the words on
    /// both sides: an unclear typo left alone at its word end, and a real word that a slip or a
    /// commonly confused word fits far better ("I want to go their." to "there").
    fn second_pass(&mut self, mut line: String, care: Care) -> String {
        let body = line.len() - line.chars().last().map_or(0, char::len_utf8);
        let start = line[..body]
            .rfind(|c| SENTENCE_ENDS.contains(c))
            .map_or(0, |i| i + 1);
        let mut ends = Vec::new();
        let mut rest = &line[start..body];
        while let Some(at) = rest.rfind(|c: char| c.is_alphanumeric() || c == '\'') {
            let end = at + rest[at..].chars().next().map_or(1, char::len_utf8);
            ends.push(start + end);
            rest = &rest[..end - last_word(&rest[..end]).len()];
        }
        // From the last word back, so a fix never moves a word still to be checked.
        for end in ends {
            let word = last_word(&line[..end]).to_string();
            let at = end - word.len();
            let left = &line[..at];
            let after_space = left
                .chars()
                .last()
                .is_none_or(|p| p.is_whitespace() || OPENERS.contains(p));
            if !after_space || self.learned.knows(&word.to_lowercase()) {
                continue;
            }
            let sentence_start = at == start || left[start..].trim().is_empty();
            let prev = (!sentence_start)
                .then(|| last_word(left.trim_end()).to_lowercase())
                .filter(|p| !p.is_empty());
            let typo = spell(
                &self.speller,
                &mut self.context,
                &self.learned,
                &word,
                prev.as_deref(),
                sentence_start,
                (left, &line[end..]),
            );
            if let Some(fixed) = typo {
                line.replace_range(at..end, &fixed);
            } else if let Some((at, typed, meant)) = self.real_word_fix(&line, &line[..end], care) {
                line.replace_range(at..at + typed.len(), &meant);
            }
        }
        line
    }

    /// `line` with grammar fixes in the sentence it ends with.
    fn with_grammar(&mut self, line: String) -> String {
        let body = &line[..line.len() - line.chars().last().map_or(0, char::len_utf8)];
        let start = body
            .rfind(|c| SENTENCE_ENDS.contains(c))
            .map_or(0, |i| i + 1);
        let sentence = &line[start..];
        let fixes = self.grammar.check(sentence);
        if fixes.is_empty() {
            return line;
        }
        let mut fixed = sentence.to_string();
        for fix in fixes.iter().rev() {
            fixed.replace_range(fix.start..fix.end, &fix.replacement);
        }
        format!("{}{fixed}", &line[..start])
    }
}

/// The speller's fix for `word`, with the text on its `sides` and how much you use each candidate
/// to rank them. At the
/// start of a sentence a capitalised word ("Apprently") is checked as if lowercase; elsewhere a
/// capital means a name, which is left alone.
fn spell(
    speller: &Speller,
    context: &mut Option<Context>,
    learned: &Learned,
    word: &str,
    prev: Option<&str>,
    sentence_start: bool,
    (left, right): (&str, &str),
) -> Option<String> {
    // Words you use often win close calls: e-fold more use is worth PERSONAL_WEIGHT nats.
    let mut rescore = |words: &[&str]| {
        let mut fit = context.as_mut()?.score(left, words, right).ok()?;
        for (f, w) in fit.iter_mut().zip(words) {
            *f += PERSONAL_WEIGHT * (1.0 + learned.usage(w) as f32).ln();
        }
        Some(fit)
    };
    let mut chars = word.chars();
    let capitalised = chars.next().is_some_and(char::is_uppercase) && chars.all(char::is_lowercase);
    if !(sentence_start && capitalised && word.len() > 1) {
        return speller.fix_in(word, prev, Some(&mut rescore));
    }
    let fixed = speller.fix_in(&word.to_lowercase(), prev, Some(&mut rescore))?;
    Some(match_case(word, &fixed))
}

/// The trailing word of `text`: letters, digits and apostrophes.
fn last_word(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '\'')
        .last()
        .map_or(text.len(), |(i, _)| i);
    &text[start..]
}

/// The lowercase words of a line, letters only.
fn words(line: &str) -> Vec<String> {
    line.split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The keys that turn what is on screen, `from`, into `to`: erase back to where they differ.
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

    /// Types `text` and applies every fix, returning the screen.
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
        // A change of mind between common words is not a typo.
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
