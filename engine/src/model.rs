use std::collections::HashMap;

use crate::tokenize::{BOS, is_word, tokenize, with_boundaries};

/// Context lengths 0..=2, i.e. unigram, bigram, trigram predictions.
pub const MAX_CTX: usize = 2;
const WEIGHTS: [f64; MAX_CTX + 1] = [0.1, 0.3, 0.6];
/// Each learn() call makes new evidence worth this much more than the previous call's (half-life ~100 calls).
/// Per call, not per token, so bulk-importing old notes doesn't make the early ones count as ancient.
const GROWTH: f64 = 1.007;
const RESCALE_AT: f64 = 1e30;
/// Pseudo-evidence (in units of one recent sighting) that the context is new, so one sighting isn't certainty.
const SMOOTH: f64 = 3.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub text: String,
    pub score: f64,
}

#[derive(Default)]
struct Ctx {
    total: f64,
    next: HashMap<String, f64>,
}

/// Personal n-gram model. Contexts are lowercased; predictions keep the surface form you typed,
/// which is how capitalization and punctuation habits are learned.
pub struct Model {
    ctxs: HashMap<String, Ctx>,
    /// Generic English. Never decays: it always counts as `base * inc`, i.e. like recent evidence.
    base: HashMap<String, Ctx>,
    inc: f64,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            ctxs: HashMap::new(),
            base: HashMap::new(),
            inc: 1.0,
        }
    }
}

fn ctx_key(words: &[String]) -> String {
    words
        .iter()
        .map(|w| w.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Model {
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
        for i in 1..seq.len() {
            if seq[i] == BOS {
                continue;
            }
            for n in 0..=MAX_CTX.min(i) {
                self.add(&ctx_key(&seq[i - n..i]), &seq[i], self.inc);
            }
        }
    }

    pub(crate) fn add(&mut self, ctx: &str, next: &str, amount: f64) {
        let c = self.ctxs.entry(ctx.to_string()).or_default();
        c.total += amount;
        *c.next.entry(next.to_string()).or_default() += amount;
    }

    pub(crate) fn add_base(&mut self, ctx: &str, next: &str, amount: f64) {
        let c = self.base.entry(ctx.to_string()).or_default();
        c.total += amount;
        *c.next.entry(next.to_string()).or_default() += amount;
    }

    pub(crate) fn clear_base(&mut self) {
        self.base.clear();
    }

    fn rescale(&mut self) {
        let f = 1.0 / RESCALE_AT;
        for c in self.ctxs.values_mut() {
            c.total *= f;
            c.next.values_mut().for_each(|v| *v *= f);
        }
        self.inc *= f;
    }

    /// Next-word suggestions, or completions of the word being typed when `before` doesn't end in a space.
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

        let mut scores: HashMap<&str, f64> = HashMap::new();
        for n in 0..=MAX_CTX.min(seq.len()) {
            let key = ctx_key(&seq[seq.len() - n..]);
            let (mine, generic) = (self.ctxs.get(&key), self.base.get(&key));
            let total = mine.map_or(0.0, |c| c.total)
                + generic.map_or(0.0, |c| c.total) * self.inc
                + SMOOTH * self.inc;
            let sources = [(mine, 1.0), (generic, self.inc)];
            for (c, scale) in sources.into_iter().filter_map(|(c, f)| Some((c?, f))) {
                for (next, count) in &c.next {
                    if next.to_lowercase().starts_with(&prefix) && next.to_lowercase() != prefix {
                        *scores.entry(next).or_default() += WEIGHTS[n] * count * scale / total;
                    }
                }
            }
        }
        let mut out: Vec<Suggestion> = scores
            .into_iter()
            .map(|(t, score)| Suggestion {
                text: t.to_string(),
                score,
            })
            .collect();
        out.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.text.cmp(&b.text))
        });
        out.truncate(k);
        out
    }

    /// Known words (lowercased) with their weights, for spell checking.
    pub fn vocab(&self) -> HashMap<String, f64> {
        let mut v: HashMap<String, f64> = HashMap::new();
        for (ctx, scale) in [(self.ctxs.get(""), 1.0), (self.base.get(""), self.inc)] {
            for (w, n) in ctx
                .into_iter()
                .flat_map(|c| &c.next)
                .filter(|(w, _)| is_word(w))
            {
                *v.entry(w.to_lowercase()).or_default() += n * scale;
            }
        }
        v
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &str, f64)> {
        self.ctxs.iter().flat_map(|(ctx, c)| {
            c.next
                .iter()
                .map(move |(n, v)| (ctx.as_str(), n.as_str(), *v))
        })
    }

    pub fn inc(&self) -> f64 {
        self.inc
    }

    pub fn base_entries(&self) -> impl Iterator<Item = (&str, &str, f64)> {
        self.base.iter().flat_map(|(ctx, c)| {
            c.next
                .iter()
                .map(move |(n, v)| (ctx.as_str(), n.as_str(), *v))
        })
    }

    pub fn from_entries(
        entries: impl IntoIterator<Item = (String, String, f64)>,
        base: impl IntoIterator<Item = (String, String, f64)>,
        inc: f64,
    ) -> Self {
        let mut m = Model {
            inc,
            ..Model::default()
        };
        for (ctx, next, v) in entries {
            m.add(&ctx, &next, v);
        }
        for (ctx, next, v) in base {
            m.add_base(&ctx, &next, v);
        }
        m
    }

    /// Forgets everything personal; the generic base stays.
    pub fn clear(&mut self) {
        *self = Model {
            base: std::mem::take(&mut self.base),
            ..Model::default()
        };
    }
}
