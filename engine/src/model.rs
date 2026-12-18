use std::collections::{HashMap, HashSet, VecDeque};

use crate::tokenize::{BOS, is_word, tokenize, with_boundaries};

pub const MAX_CTX: usize = 3;
const WEIGHTS: [f64; MAX_CTX + 1] = [0.1, 0.3, 0.6, 1.0];

const GROWTH: f64 = 1.007;
const RESCALE_AT: f64 = 1e30;

const SMOOTH: f64 = 3.0;

const RECENT: usize = 300;

const CACHE_WEIGHT: f64 = 0.3;
const CACHE_DECAY: f64 = 0.95;

const FEEDBACK_SMOOTH: f64 = 5.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub text: String,
    pub score: f64,
}

#[derive(Default)]
struct Words {
    text: Vec<String>,

    lower: Vec<u32>,
    ids: HashMap<String, u32>,
}

impl Words {
    fn intern(&mut self, w: &str) -> u32 {
        if let Some(&id) = self.ids.get(w) {
            return id;
        }
        let id = self.text.len() as u32;
        self.text.push(w.to_string());
        self.lower.push(id);
        self.ids.insert(w.to_string(), id);
        let lower = w.to_lowercase();
        if lower != w {
            self.lower[id as usize] = self.intern(&lower);
        }
        id
    }

    fn get(&self, w: &str) -> Option<u32> {
        self.ids.get(w).copied()
    }
}

#[derive(Default)]
struct Ctx {
    total: f64,

    next: Vec<(u32, f32)>,
}

impl Ctx {
    fn add(&mut self, word: u32, amount: f64) {
        self.total += amount;
        match self.next.binary_search_by_key(&word, |&(w, _)| w) {
            Ok(i) => self.next[i].1 += amount as f32,
            Err(i) => self.next.insert(i, (word, amount as f32)),
        }
    }
}

fn key(ctx: &[u32]) -> u128 {
    assert!(
        ctx.len() <= MAX_CTX,
        "contexts have at most {MAX_CTX} words"
    );
    ctx.iter().fold(0, |k, &id| (k << 32) | u128::from(id + 1))
}

fn unkey(mut key: u128) -> Vec<u32> {
    let mut ids = Vec::new();
    while key != 0 {
        ids.push((key & u128::from(u32::MAX)) as u32 - 1);
        key >>= 32;
    }
    ids.reverse();
    ids
}

pub struct Model {
    words: Words,
    ctxs: HashMap<u128, Ctx>,

    base: HashMap<u128, Ctx>,
    inc: f64,

    recent: VecDeque<u32>,

    feedback: HashMap<String, (f32, f32)>,
}

impl Default for Model {
    fn default() -> Self {
        Self::with_inc(1.0)
    }
}

impl Model {
    pub fn with_inc(inc: f64) -> Self {
        Self {
            words: Words::default(),
            ctxs: HashMap::new(),
            base: HashMap::new(),
            inc,
            recent: VecDeque::new(),
            feedback: HashMap::new(),
        }
    }

    pub fn learn(&mut self, text: &str) {
        for line in text.lines() {
            self.learn_line(line);
        }
        self.inc *= GROWTH;
        if self.inc > RESCALE_AT {
            self.rescale();
        }
    }

    fn learn_line(&mut self, text: &str) {
        let seq = with_boundaries(&tokenize(text));
        let lower: Vec<u32> = seq
            .iter()
            .map(|w| self.words.intern(&w.to_lowercase()))
            .collect();
        let surface: Vec<u32> = seq.iter().map(|w| self.words.intern(w)).collect();
        for i in 1..seq.len() {
            if seq[i] == BOS {
                continue;
            }
            if is_word(&seq[i]) {
                self.recent.push_back(surface[i]);
                if self.recent.len() > RECENT {
                    self.recent.pop_front();
                }
            }
            for n in 0..=MAX_CTX.min(i) {
                let c = self.ctxs.entry(key(&lower[i - n..i])).or_default();
                c.add(surface[i], self.inc);
            }
        }
    }

    fn intern_ctx(&mut self, ctx: &str) -> Vec<u32> {
        ctx.split(' ')
            .filter(|w| !w.is_empty())
            .map(|w| self.words.intern(w))
            .collect()
    }

    pub(crate) fn add(&mut self, ctx: &str, next: &str, amount: f64) {
        let ctx = self.intern_ctx(ctx);
        let next = self.words.intern(next);
        self.ctxs.entry(key(&ctx)).or_default().add(next, amount);
    }

    pub(crate) fn add_base(&mut self, ctx: &str, next: &str, amount: f64) {
        let ctx = self.intern_ctx(ctx);
        let next = self.words.intern(next);
        self.base.entry(key(&ctx)).or_default().add(next, amount);
    }

    pub(crate) fn clear_base(&mut self) {
        self.base.clear();
    }

    fn rescale(&mut self) {
        let f = 1.0 / RESCALE_AT;
        for c in self.ctxs.values_mut() {
            c.total *= f;
            c.next.iter_mut().for_each(|(_, v)| *v *= f as f32);
        }
        self.inc *= f;
    }

    pub fn suggest(&self, before: &str, k: usize) -> Vec<Suggestion> {
        let mut tokens = tokenize(before);
        let typing_word =
            !before.ends_with(char::is_whitespace) && tokens.last().is_some_and(|t| is_word(t));
        let prefix = if typing_word {
            tokens.pop().unwrap().to_lowercase()
        } else {
            String::new()
        };
        let seq = with_boundaries(&tokens);

        let ids: Vec<Option<u32>> = seq
            .iter()
            .map(|w| self.words.get(&w.to_lowercase()))
            .collect();

        let mut scores: HashMap<u32, f64> = HashMap::new();
        for n in 0..=MAX_CTX.min(seq.len()) {
            let found: Option<Vec<u32>> = ids[ids.len() - n..].iter().copied().collect();
            let k = found.as_deref().map(key);
            let (mine, generic) = match k {
                Some(k) => (self.ctxs.get(&k), self.base.get(&k)),
                None => (None, None),
            };
            let total = mine.map_or(0.0, |c| c.total)
                + generic.map_or(0.0, |c| c.total) * self.inc
                + SMOOTH * self.inc;
            let sources = [(mine, 1.0), (generic, self.inc)];
            for (c, scale) in sources.into_iter().filter_map(|(c, f)| Some((c?, f))) {
                for &(next, count) in &c.next {
                    let lower = &self.words.text[self.words.lower[next as usize] as usize];
                    if lower.starts_with(&prefix) && *lower != prefix {
                        *scores.entry(next).or_default() +=
                            WEIGHTS[n] * f64::from(count) * scale / total;
                    }
                }
            }
        }
        let mut unseen: HashMap<String, f64> = HashMap::new();
        if !prefix.is_empty() {
            self.add_recent(&tokens, &prefix, &mut scores, &mut unseen);
        }
        let mut out: Vec<Suggestion> = scores
            .into_iter()
            .map(|(id, score)| Suggestion {
                text: self.words.text[id as usize].clone(),
                score,
            })
            .chain(
                unseen
                    .into_iter()
                    .map(|(text, score)| Suggestion { text, score }),
            )
            .collect();
        out.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.text.cmp(&b.text))
        });
        out.truncate(k);
        out
    }

    fn add_recent(
        &self,
        line: &[String],
        prefix: &str,
        scores: &mut HashMap<u32, f64>,
        unseen: &mut HashMap<String, f64>,
    ) {
        let in_line = line
            .iter()
            .rev()
            .filter(|w| is_word(w))
            .map(|w| (self.words.get(w), w.as_str()));
        let cached = self
            .recent
            .iter()
            .rev()
            .map(|&id| (Some(id), self.words.text[id as usize].as_str()));
        let mut seen = HashSet::new();
        for (age, (id, text)) in in_line.chain(cached).enumerate() {
            let lower = text.to_lowercase();
            if !lower.starts_with(prefix) || lower == prefix || !seen.insert(lower) {
                continue;
            }
            let boost = CACHE_WEIGHT * CACHE_DECAY.powi(age as i32);
            match id {
                Some(id) => *scores.entry(id).or_default() += boost,
                None => *unseen.entry(text.to_string()).or_default() += boost,
            }
        }
    }

    pub fn record_choice(&mut self, offered: &[String], chosen: &str) {
        let chosen = chosen.to_lowercase();
        self.feedback.entry(chosen.clone()).or_default().0 += 1.0;
        for word in offered {
            let word = word.to_lowercase();
            if word != chosen {
                self.feedback.entry(word).or_default().1 += 1.0;
            }
        }
    }

    pub fn feedback(&self, word: &str) -> f64 {
        let Some(&(hits, misses)) = self.feedback.get(&word.to_lowercase()) else {
            return 0.0;
        };
        f64::from(hits - misses) / (f64::from(hits + misses) + FEEDBACK_SMOOTH)
    }

    pub fn feedback_entries(&self) -> impl Iterator<Item = (&str, f64, f64)> + '_ {
        self.feedback
            .iter()
            .map(|(w, &(h, m))| (w.as_str(), f64::from(h), f64::from(m)))
    }

    pub(crate) fn add_feedback(&mut self, word: &str, hits: f64, misses: f64) {
        let entry = self.feedback.entry(word.to_string()).or_default();
        entry.0 += hits as f32;
        entry.1 += misses as f32;
    }

    pub fn habit_shares(&self, prefix: &str) -> HashMap<String, f64> {
        let mut shares: HashMap<String, f64> = HashMap::new();
        if prefix.is_empty() {
            return shares;
        }
        for &(w, n) in self.ctxs.get(&0).into_iter().flat_map(|c| &c.next) {
            let lower = &self.words.text[self.words.lower[w as usize] as usize];
            if lower.starts_with(prefix) {
                *shares.entry(lower.clone()).or_default() += f64::from(n);
            }
        }
        let total: f64 = shares.values().sum();
        shares.values_mut().for_each(|v| *v /= total);
        shares
    }

    pub fn vocab(&self) -> HashMap<String, f64> {
        let mut v: HashMap<String, f64> = HashMap::new();
        for (layer, scale) in [(&self.ctxs, 1.0), (&self.base, self.inc)] {
            for &(w, n) in layer.get(&0).into_iter().flat_map(|c| &c.next) {
                let w = &self.words.text[w as usize];
                if is_word(w) {
                    *v.entry(w.to_lowercase()).or_default() += f64::from(n) * scale;
                }
            }
        }
        v
    }

    fn dump<'a>(
        &'a self,
        layer: &'a HashMap<u128, Ctx>,
    ) -> impl Iterator<Item = (String, String, f64)> + 'a {
        layer.iter().flat_map(move |(&k, c)| {
            let ctx = unkey(k)
                .iter()
                .map(|&w| self.words.text[w as usize].as_str())
                .collect::<Vec<_>>()
                .join(" ");
            c.next.iter().map(move |&(n, v)| {
                (
                    ctx.clone(),
                    self.words.text[n as usize].clone(),
                    f64::from(v),
                )
            })
        })
    }

    pub fn entries(&self) -> impl Iterator<Item = (String, String, f64)> + '_ {
        self.dump(&self.ctxs)
    }

    pub fn inc(&self) -> f64 {
        self.inc
    }

    pub fn base_entries(&self) -> impl Iterator<Item = (String, String, f64)> + '_ {
        self.dump(&self.base)
    }

    pub fn clear(&mut self) {
        let base = std::mem::take(&mut self.base);
        let words = std::mem::take(&mut self.words);
        *self = Model {
            words,
            base,
            ..Model::default()
        };
    }
}
