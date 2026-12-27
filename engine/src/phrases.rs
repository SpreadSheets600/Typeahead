use std::collections::HashMap;

use crate::learn::slip_between;
use crate::spell::{Speller, distance, edits1, typo_cost};

const MOVED_SPACE: f32 = 1.0;

const FAR_SPACE: usize = 2;

const OPTIONS: usize = 12;

const GUESSES_BEFORE: usize = 4;

const PRIOR_COST: f32 = 3.0;
const PRIOR_COUNT: f32 = 0.4;

const HALF_COUNT: u64 = 2_000_000;

const LONG_HALF: usize = 6;
const LONG_HALF_COUNT: u64 = 200_000;

const FIXED_HALF_COUNT: u64 = 20_000_000;

const JOINED_COUNT: u64 = 100_000;

const FIXED_JOINED_COUNT: u64 = 5_000_000;

const RUDE: &[&str] = &[
    "anal", "anus", "arse", "ass", "asshole", "bitch", "bitches", "bollocks", "boob", "boobs",
    "bugger", "cock", "cocks", "cum", "cunt", "damn", "dick", "dicks", "dyke", "fag", "faggot",
    "fuck", "fucked", "fucker", "fucking", "fucks", "homo", "nazi", "nigga", "nigger", "orgasm",
    "orgy", "penis", "piss", "poof", "porn", "porno", "prick", "pussy", "rape", "raped", "rapist",
    "semen", "sex", "sexy", "shit", "shits", "shitty", "slut", "sluts", "tit", "tits", "turd",
    "vagina", "wank", "whore", "whores",
];

#[derive(Clone, Copy)]
pub struct Before<'a> {
    pub typed: &'a str,
    pub now: Option<&'a str>,
}

#[derive(Debug)]
pub struct Phrase {
    pub words: Vec<String>,
    pub cost: f32,
    pub moved: bool,
}

type Priced = Vec<(String, f32)>;

impl Speller {
    pub fn phrases(&self, before: Option<Before>, word: &str, doubted: bool) -> Vec<Phrase> {
        let mut best: HashMap<Vec<String>, (f32, bool)> = HashMap::new();
        let mut add = |words: Vec<String>, cost: f32, moved: bool| {
            let known = best.entry(words).or_insert((cost, moved));
            if cost < known.0 {
                *known = (cost, moved);
            }
        };

        let kept: Vec<(Vec<String>, f32)> = match before {
            None => vec![(Vec::new(), 0.0)],
            Some(Before {
                typed,
                now: Some(now),
            }) => vec![(vec![now.to_string()], self.cost(typed, now))],
            Some(Before { typed, now: None }) => {
                let mut near = self.near(typed);
                near.sort_by(|a, b| self.prior(a).total_cmp(&self.prior(b)));
                near.truncate(GUESSES_BEFORE);
                near.into_iter().map(|(w, c)| (vec![w], c)).collect()
            }
        };
        let known = self.count(word).is_some() && !doubted;
        let here = if known {
            vec![(word.to_string(), 0.0)]
        } else {
            self.near(word)
        };
        for (start, cost) in &kept {
            for (w, c) in &here {
                add([start.as_slice(), &[w.clone()]].concat(), cost + c, false);
            }
        }
        for at in (1..word.len()).filter(|_| !known) {
            let (head, tail) = word.split_at(at);
            for (h, t, cost) in pairs(&self.half(head, 4), &self.half(tail, 4)) {
                for (start, before) in &kept {
                    let words = [start.as_slice(), &[h.clone(), t.clone()]].concat();
                    add(words, before + MOVED_SPACE + cost, true);
                }
            }
        }
        if let Some(Before { typed, .. }) = before {
            let joined = format!("{typed}{word}");
            if self.count(&joined).is_some_and(|n| n >= JOINED_COUNT) {
                add(vec![joined.clone()], MOVED_SPACE, true);
            }
            if joined.len() >= 5 {
                for w in edits1(&joined) {
                    if self.common(&w, FIXED_JOINED_COUNT) {
                        let cost = MOVED_SPACE + self.cost(&joined, &w);
                        add(vec![w], cost, true);
                    }
                }
            }
            for at in 1..joined.len() {
                let far = at.abs_diff(typed.len());
                if far == 0 || far > FAR_SPACE {
                    continue;
                }
                let (head, tail) = joined.split_at(at);
                for (h, t, cost) in pairs(&self.half(head, 2), &self.half(tail, 3)) {
                    add(vec![h, t], MOVED_SPACE * far as f32 + cost, true);
                }
            }
        }

        let mut ranked: Vec<(f32, Phrase)> = best
            .into_iter()
            .filter(|(words, _)| !words.iter().any(|w| RUDE.contains(&w.as_str())))
            .map(|(words, (cost, moved))| {
                let count: f32 = words.iter().map(|w| self.log_count(w)).sum();
                let prior = PRIOR_COST * cost - PRIOR_COUNT * count / words.len() as f32;
                (prior, Phrase { words, cost, moved })
            })
            .collect();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.words.cmp(&b.1.words)));
        ranked.truncate(OPTIONS);
        ranked.into_iter().map(|(_, phrase)| phrase).collect()
    }

    pub(crate) fn cost(&self, typed: &str, word: &str) -> f32 {
        let letters: Vec<char> = typed.chars().collect();
        let eased = (!self.habits.is_empty())
            .then(|| slip_between(typed, word))
            .flatten()
            .and_then(|slip| self.habits.get(&slip));
        typo_cost(&letters, word) - eased.unwrap_or(&0.0)
    }

    fn near(&self, word: &str) -> Priced {
        let reach = if word.len() > 3 { 2 } else { 1 };
        self.near_words(word)
            .into_iter()
            .filter(|w| distance(word.as_bytes(), w.as_bytes()) <= reach)
            .map(|w| (w.to_string(), self.cost(word, w)))
            .collect()
    }

    fn half(&self, word: &str, fix_from: usize) -> Priced {
        let mut found = Vec::new();
        let least = if word.len() >= LONG_HALF {
            LONG_HALF_COUNT
        } else {
            HALF_COUNT
        };
        if self.common(word, least) {
            found.push((word.to_string(), 0.0));
        }
        if word.len() >= LONG_HALF {
            let near = self.near(word).into_iter();
            found.extend(near.filter(|(w, _)| self.common(w, FIXED_HALF_COUNT)));
        } else if word.len() >= fix_from {
            for w in edits1(word) {
                if w != word && self.common(&w, FIXED_HALF_COUNT) {
                    let cost = self.cost(word, &w);
                    found.push((w, cost));
                }
            }
        }
        found
    }

    fn prior(&self, (word, cost): &(String, f32)) -> f32 {
        PRIOR_COST * cost - PRIOR_COUNT * self.log_count(word)
    }

    pub(crate) fn log_probability(&self, word: &str, prev: Option<&str>) -> Option<f32> {
        let count = self.count(word)?;
        Some(self.lexicon.probability(word, count, prev).ln() as f32)
    }

    fn log_count(&self, word: &str) -> f32 {
        (self.count(word).unwrap_or(1) as f32).ln()
    }
}

fn pairs(heads: &Priced, tails: &Priced) -> Vec<(String, String, f32)> {
    heads
        .iter()
        .flat_map(|(h, a)| tails.iter().map(move |(t, b)| (h, t, *a, *b)))
        .filter(|(_, _, a, b)| *a == 0.0 || *b == 0.0)
        .map(|(h, t, a, b)| (h.clone(), t.clone(), a + b))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lexicon;

    fn offers(before: Option<Before>, word: &str, wanted: &str) -> bool {
        Speller::new(Lexicon::bundled())
            .phrases(before, word, false)
            .iter()
            .any(|p| p.words.join(" ") == wanted)
    }

    #[test]
    fn offers_every_way_a_space_can_slip() {
        let unknown = |typed| Some(Before { typed, now: None });
        let known = |typed| {
            Some(Before {
                typed,
                now: Some(typed),
            })
        };
        assert!(offers(None, "aboutmy", "about my"));
        assert!(offers(None, "canundertsstand", "can understand"));
        assert!(offers(unknown("lik"), "eit", "like it"));
        assert!(offers(unknown("tryingt"), "o", "trying to"));
        assert!(offers(known("an"), "dthe", "and the"));
        assert!(offers(known("a"), "dmake", "and make"));
        assert!(offers(unknown("impor"), "tant", "important"));
    }

    #[test]
    fn never_offers_a_rude_word() {
        assert!(!offers(None, "dstck", "dick"));
        assert!(!offers(None, "shti", "shit"));
    }
}
