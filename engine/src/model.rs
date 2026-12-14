use std::collections::HashMap;

use crate::tokenize::{BOS, is_word, tokenize, with_boundaries};

/// Context lengths 0..=2, i.e. unigram, bigram, trigram predictions.
pub const MAX_CTX: usize = 2;
const WEIGHTS: [f64; MAX_CTX + 1] = [0.1, 0.3, 0.6];
/// Each learned token makes new evidence worth this much more than the last (half-life ~7000 tokens).
const GROWTH: f64 = 1.0001;
const RESCALE_AT: f64 = 1e30;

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
    inc: f64,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            ctxs: HashMap::new(),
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
            self.inc *= GROWTH;
            if self.inc > RESCALE_AT {
                self.rescale();
            }
        }
    }

    fn add(&mut self, ctx: &str, next: &str, amount: f64) {
        let c = self.ctxs.entry(ctx.to_string()).or_default();
        c.total += amount;
        *c.next.entry(next.to_string()).or_default() += amount;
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
            let Some(c) = self.ctxs.get(&ctx_key(&seq[seq.len() - n..])) else {
                continue;
            };
            for (next, count) in &c.next {
                if next.to_lowercase().starts_with(&prefix) && next.to_lowercase() != prefix {
                    *scores.entry(next).or_default() += WEIGHTS[n] * count / c.total;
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

    /// Words you have typed with their weights (lowercased), for spell checking.
    pub fn vocab(&self) -> HashMap<String, f64> {
        let mut v: HashMap<String, f64> = HashMap::new();
        if let Some(c) = self.ctxs.get("") {
            for (w, n) in c.next.iter().filter(|(w, _)| is_word(w)) {
                *v.entry(w.to_lowercase()).or_default() += n;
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

    pub fn from_entries(
        entries: impl IntoIterator<Item = (String, String, f64)>,
        inc: f64,
    ) -> Self {
        let mut m = Model {
            ctxs: HashMap::new(),
            inc,
        };
        for (ctx, next, v) in entries {
            m.add(&ctx, &next, v);
        }
        m
    }

    pub fn clear(&mut self) {
        *self = Model::default();
    }
}
