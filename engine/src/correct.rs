//! Spelling correction as a noisy channel. The fix for a typed word is the reading that best explains
//! it: how likely the words are where they stand (the character model) against how likely they are to
//! come out as the letters typed (a keyboard error model). Nothing is looked up in a list of typos.

use std::collections::HashMap;

use crate::{charlm::CharLm, spell::match_case};

const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
const ROW_OFFSET: [f32; 3] = [0.0, 0.25, 0.75];
const NEAR_KEYS: f32 = 1.3;

/// Candidates further than this from what was typed are not considered.
const MAX_COST: f32 = 7.0;
/// A typed word that is itself a word is only checked against readings one cheap slip away.
const MAX_COST_KNOWN: f32 = 2.5;
/// How many candidates, best first by frequency and cost, the character model scores.
const POOL: usize = 10;
/// How many readings of each word go into the two-word check, which scores every combination.
const PAIR_POOL: usize = 4;

/// Costs, in nats, of each way a finger goes wrong. Lower means more common.
pub struct Channel {
    pub near_key: f32,
    pub far_key: f32,
    pub extra_key: f32,
    pub extra_slip: f32,
    pub missed_key: f32,
    pub missed_double: f32,
    pub missed_mark: f32,
    pub swapped: f32,
    pub space: f32,
    /// Cost of keeping a word that is in no dictionary: people rarely mean to type a non-word.
    pub unknown_word: f32,
    /// Extra evidence needed to replace a typed word that is itself a word, or a capitalised one.
    pub real_word: f32,
    /// How much the character model's view counts against the cost of the slips. The model favours
    /// short, common words, so at full weight it would rather drop letters than keep the right word.
    pub lm_weight: f32,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            near_key: 2.0,
            far_key: 4.5,
            extra_key: 3.0,
            extra_slip: 1.5,
            missed_key: 3.0,
            missed_double: 1.5,
            missed_mark: 0.5,
            swapped: 1.5,
            space: 1.5,
            unknown_word: 1.0,
            real_word: 3.0,
            lm_weight: 0.6,
        }
    }
}

struct Entry {
    written: String,
    log_freq: f32,
}

pub struct Corrector {
    words: HashMap<String, Entry>,
    by_len: Vec<Vec<(String, Vec<char>)>>,
    pub channel: Channel,
}

fn key(c: char) -> Option<(f32, f32)> {
    ROWS.iter().enumerate().find_map(|(row, keys)| {
        let col = keys.chars().position(|k| k == c)?;
        Some((col as f32 + ROW_OFFSET[row], row as f32))
    })
}

fn near(a: char, b: char) -> bool {
    match (key(a), key(b)) {
        (Some(p), Some(q)) => (p.0 - q.0).hypot(p.1 - q.1) <= NEAR_KEYS,
        _ => false,
    }
}

impl Corrector {
    pub fn bundled() -> Self {
        let text = format!(
            "{}{}",
            include_str!("../assets/english.tsv"),
            include_str!("../assets/slang.txt")
        );
        Self::new(text.lines().filter_map(|line| {
            let (word, count) = line.split_once('\t')?;
            Some((word, count.trim().parse().ok()?))
        }))
    }

    pub fn new<'a>(counts: impl IntoIterator<Item = (&'a str, f64)>) -> Self {
        let counts: Vec<(&str, f64)> = counts.into_iter().collect();
        let total: f64 = counts.iter().map(|(_, n)| n).sum();
        let mut words = HashMap::new();
        let mut by_len: Vec<Vec<(String, Vec<char>)>> = Vec::new();
        for (word, count) in counts {
            let lower = word.to_lowercase();
            if words.contains_key(&lower) {
                continue;
            }
            let chars: Vec<char> = lower.chars().collect();
            if by_len.len() <= chars.len() {
                by_len.resize_with(chars.len() + 1, Vec::new);
            }
            by_len[chars.len()].push((lower.clone(), chars));
            let log_freq = (count / total).ln() as f32;
            words.insert(
                lower,
                Entry {
                    written: word.to_string(),
                    log_freq,
                },
            );
        }
        Self {
            words,
            by_len,
            channel: Channel::default(),
        }
    }

    pub fn knows(&self, word: &str) -> bool {
        self.words.contains_key(&word.to_lowercase())
    }

    /// The usual written form when it differs only in case: "i" -> "I", "london" -> "London".
    pub fn case_fix(&self, word: &str) -> Option<String> {
        let entry = self.words.get(word)?;
        (entry.written != word && entry.written.to_lowercase() == word)
            .then(|| entry.written.clone())
    }

    fn written(&self, typed: &str, lower: &str) -> String {
        let text = lower
            .split(' ')
            .map(|w| self.words.get(w).map_or(w, |e| e.written.as_str()))
            .collect::<Vec<_>>()
            .join(" ");
        if text.starts_with(char::is_uppercase) {
            text
        } else {
            match_case(typed, &text)
        }
    }

    fn log_freq(&self, lower: &str) -> f32 {
        lower
            .split(' ')
            .map(|w| self.words.get(w).map_or(f32::MIN, |e| e.log_freq))
            .fold(f32::MAX, f32::min)
    }

    fn extra_cost(&self, typed: &[char], i: usize) -> f32 {
        let c = typed[i];
        let slip = [i.checked_sub(1), Some(i + 1)]
            .into_iter()
            .flatten()
            .filter_map(|k| typed.get(k))
            .any(|&o| o == c || near(o, c));
        if slip {
            self.channel.extra_slip
        } else {
            self.channel.extra_key
        }
    }

    fn missed_cost(&self, word: &[char], j: usize) -> f32 {
        let c = word[j];
        let doubled = (j > 0 && word[j - 1] == c) || word.get(j + 1) == Some(&c);
        if c == '\'' {
            self.channel.missed_mark
        } else if doubled {
            self.channel.missed_double
        } else {
            self.channel.missed_key
        }
    }

    /// Cost of `word` coming out as `typed`: a weighted edit distance with swaps, giving up past `limit`.
    pub fn cost(&self, typed: &[char], word: &[char], limit: f32) -> f32 {
        let (n, m) = (typed.len(), word.len());
        let mut d = vec![vec![0.0f32; m + 1]; n + 1];
        for i in 1..=n {
            d[i][0] = d[i - 1][0] + self.extra_cost(typed, i - 1);
        }
        for j in 1..=m {
            d[0][j] = d[0][j - 1] + self.missed_cost(word, j - 1);
        }
        for i in 1..=n {
            let mut row_best = f32::MAX;
            for j in 1..=m {
                let (t, w) = (typed[i - 1], word[j - 1]);
                let sub = if t == w {
                    0.0
                } else if near(t, w) {
                    self.channel.near_key
                } else {
                    self.channel.far_key
                };
                let mut best = (d[i - 1][j - 1] + sub)
                    .min(d[i - 1][j] + self.extra_cost(typed, i - 1))
                    .min(d[i][j - 1] + self.missed_cost(word, j - 1));
                if i > 1 && j > 1 && t != w && t == word[j - 2] && typed[i - 2] == w {
                    best = best.min(d[i - 2][j - 2] + self.channel.swapped);
                }
                d[i][j] = best;
                row_best = row_best.min(best);
            }
            if row_best > limit {
                return f32::INFINITY;
            }
        }
        d[n][m]
    }

    /// Words, and pairs of words for a missing space, that `typed` could have been meant as.
    fn candidates(&self, lower: &str, limit: f32) -> Vec<(String, f32)> {
        let typed: Vec<char> = lower.chars().collect();
        let lo = typed.len().saturating_sub(2);
        let mut out: Vec<(String, f32)> = self
            .by_len
            .iter()
            .enumerate()
            .skip(lo)
            .take(5)
            .flat_map(|(_, words)| words)
            .filter(|(w, _)| w != lower)
            .filter_map(|(w, chars)| {
                let cost = self.cost(&typed, chars, limit);
                (cost <= limit).then(|| (w.clone(), cost))
            })
            .collect();
        for (i, _) in lower.char_indices().skip(1) {
            let (a, b) = lower.split_at(i);
            if self.words.contains_key(a) && self.words.contains_key(b) {
                out.push((format!("{a} {b}"), self.channel.space));
            }
        }
        out.sort_by(|a, b| {
            let prior = |(w, cost): &(String, f32)| self.log_freq(w) - cost;
            prior(b).total_cmp(&prior(a))
        });
        out.truncate(POOL);
        out
    }

    fn plain(word: &str) -> bool {
        word.chars().all(|c| c.is_alphabetic() || c == '\'')
            && word.chars().skip(1).all(|c| !c.is_uppercase())
    }

    /// What `typed` may have been meant as, each with its cost; the typed word itself comes first at
    /// no cost. Changing a known or capitalised word costs extra, and only cheap slips are tried.
    fn readings(&self, typed: &str, pool: usize) -> Vec<(String, f32)> {
        let lower = typed.to_lowercase();
        let guarded = self.words.contains_key(&lower) || typed.starts_with(char::is_uppercase);
        let (limit, extra) = if guarded {
            (MAX_COST_KNOWN, self.channel.real_word)
        } else {
            (MAX_COST, 0.0)
        };
        let mut out = vec![(lower.clone(), self.unknown_cost(&lower))];
        out.extend(
            self.candidates(&lower, limit)
                .into_iter()
                .take(pool)
                .map(|(w, cost)| {
                    let cost = cost + extra + self.name_cost(typed, &w);
                    (w, cost)
                }),
        );
        out
    }

    fn unknown_cost(&self, lower: &str) -> f32 {
        let unknown = lower
            .split(' ')
            .filter(|w| !self.words.contains_key(*w))
            .count();
        unknown as f32 * self.channel.unknown_word
    }

    /// Turning a lowercase word into a name ("laern" -> "Karen") needs the same extra evidence as
    /// changing a real word: a name is rarely what a slip was meant to be.
    fn name_cost(&self, typed: &str, lower: &str) -> f32 {
        let name = lower.split(' ').any(|w| {
            self.words
                .get(w)
                .is_some_and(|e| e.written.starts_with(char::is_uppercase))
        });
        if name && !typed.starts_with(char::is_uppercase) {
            self.channel.real_word
        } else {
            0.0
        }
    }

    fn score(&self, context: &crate::charlm::Context, text: &str, cost: f32) -> f32 {
        self.channel.lm_weight * context.score(text) - cost
    }

    /// The fix for the word just finished, if one reading clearly beats what was typed.
    /// `left` is the text before the word and `after` what follows it (at least the separator).
    pub fn correct(
        &self,
        lm: &CharLm,
        left: &str,
        typed: &str,
        after: &str,
        margin: f32,
    ) -> Option<String> {
        if !Self::plain(typed) {
            return None;
        }
        let lower = typed.to_lowercase();
        if !typed.starts_with(char::is_uppercase)
            && let Some(fixed) = self.case_fix(&lower)
        {
            return Some(fixed);
        }
        let context = lm.context(left);
        let readings = self.readings(typed, POOL);
        let as_typed = self.score(&context, &format!("{typed}{after}"), readings[0].1);
        let (best, score) = readings
            .into_iter()
            .skip(1)
            .map(|(w, cost)| {
                let text = self.written(typed, &w);
                let score = self.score(&context, &format!("{text}{after}"), cost);
                (text, score)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        (score - as_typed >= margin).then_some(best)
    }

    /// The likeliest spellings of a word that is not known, best first, for the strip.
    pub fn suggest(&self, lm: &CharLm, left: &str, typed: &str, n: usize) -> Vec<String> {
        let context = lm.context(left);
        let mut ranked: Vec<(String, f32)> = self
            .candidates(&typed.to_lowercase(), MAX_COST)
            .into_iter()
            .map(|(w, cost)| {
                let text = self.written(typed, &w);
                let score = self.score(&context, &format!("{text} "), cost);
                (text, score)
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked.into_iter().take(n).map(|(text, _)| text).collect()
    }

    /// Fixes across two words once the second is finished: a space in the wrong place ("focusm ore"),
    /// a word split in two ("den cet"), or a word that only its neighbour shows is wrong.
    /// `first` is the first word as typed and `shown` as it stands now; returns the new text for both.
    pub fn correct_pair(
        &self,
        lm: &CharLm,
        left: &str,
        (first, shown): (&str, &str),
        second: &str,
        after: &str,
        margin: f32,
    ) -> Option<String> {
        if !Self::plain(first) || !Self::plain(second) {
            return None;
        }
        let firsts = self.readings(first, PAIR_POOL);
        let seconds = self.readings(second, PAIR_POOL);
        let mut readings: Vec<(String, f32)> = firsts
            .iter()
            .flat_map(|(a, ca)| {
                seconds
                    .iter()
                    .map(move |(b, cb)| (format!("{a} {b}"), ca + cb))
            })
            .collect();

        // Moving or dropping the space is only worth trying when it leaves no word unknown.
        let (first_lower, second_lower) = (&firsts[0].0, &seconds[0].0);
        let unknown =
            !self.words.contains_key(first_lower) || !self.words.contains_key(second_lower);
        if unknown {
            let joined = format!("{first_lower}{second_lower}");
            let length = joined.chars().count();
            if self.words.contains_key(&joined) {
                readings.push((joined.clone(), self.channel.space));
            }
            readings.extend(
                self.candidates(&joined, MAX_COST)
                    .into_iter()
                    .take(PAIR_POOL)
                    .filter(|(w, _)| w.chars().count() + 1 >= length)
                    .map(|(w, cost)| {
                        let cost = cost + self.channel.space + self.name_cost(first, &w);
                        (w, cost)
                    }),
            );
        }

        let raw: Vec<char> = format!("{first_lower} {second_lower}").chars().collect();
        let shown_cost = self.cost(
            &raw,
            &format!("{} {second_lower}", shown.to_lowercase())
                .chars()
                .collect::<Vec<_>>(),
            f32::MAX,
        );
        let current = format!("{shown} {second}");
        let context = lm.context(left);
        let current_cost = shown_cost + self.unknown_cost(&current.to_lowercase());
        let current_score = self.score(&context, &format!("{current}{after}"), current_cost);
        let (best, score) = readings
            .into_iter()
            .map(|(w, cost)| {
                let text = self.written(first, &w);
                let score = self.score(&context, &format!("{text}{after}"), cost);
                (text, score)
            })
            .filter(|(text, _)| *text != current && *text != format!("{first} {second}"))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        (score - current_score >= margin).then_some(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corrector() -> Corrector {
        Corrector::new([
            ("learn", 100.0),
            ("lean", 50.0),
            ("the", 1000.0),
            ("I", 900.0),
        ])
    }

    #[test]
    fn a_swap_costs_less_than_two_far_keys() {
        let c = corrector();
        let chars = |s: &str| s.chars().collect::<Vec<_>>();
        let swap = c.cost(&chars("laern"), &chars("learn"), MAX_COST);
        assert_eq!(swap, c.channel.swapped);
        assert!(c.cost(&chars("gpod"), &chars("good"), MAX_COST) < c.channel.far_key);
        assert_eq!(c.cost(&chars("xyzzy"), &chars("learn"), 2.0), f32::INFINITY);
    }

    #[test]
    fn keeps_the_usual_capital() {
        let c = corrector();
        assert_eq!(c.case_fix("i").as_deref(), Some("I"));
        assert_eq!(c.case_fix("the"), None);
    }

    #[test]
    fn finds_near_words_and_missing_spaces() {
        let c = corrector();
        let found: Vec<String> = c
            .candidates("laern", MAX_COST)
            .into_iter()
            .map(|(w, _)| w)
            .collect();
        assert_eq!(found.first().map(String::as_str), Some("learn"));
        let split: Vec<String> = c
            .candidates("thelearn", MAX_COST)
            .into_iter()
            .map(|(w, _)| w)
            .collect();
        assert!(split.contains(&"the learn".to_string()));
    }
}
