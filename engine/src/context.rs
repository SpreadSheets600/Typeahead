//! How well words fit their sentence, from a small BERT masked language model (Google's
//! BERT-mini, int8 ONNX, built by `train/export_context.py`). The speller uses it to pick the fix
//! the words around a typo call for, and to catch real words typed by mistake.
use std::{collections::HashMap, sync::OnceLock};

use ort::{environment::Environment, session::Session, value::Tensor};

static MODEL: &[u8] = include_bytes!("../assets/context.onnx");
static VOCAB: &str = include_str!("../assets/vocab.txt");

/// Word pieces of context kept on each side of the word; the model's cost grows with length.
const MAX_BEFORE: usize = 48;
const MAX_AFTER: usize = 16;

/// Longer "words" are not split into pieces, as in BERT's own tokenizer.
const MAX_WORD_CHARS: usize = 100;

pub struct Context {
    session: Session,
    _env: Environment,
    ids: HashMap<&'static str, i64>,
    tokens: Vec<&'static str>,
    unk: i64,
    cls: i64,
    sep: i64,
    mask: i64,
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Context {
    pub fn bundled() -> Result<Self, String> {
        // ONNX Runtime allows one environment per process, so every Context shares it.
        static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
        let env = ENV
            .get_or_init(|| ort::init().build().map_err(text))
            .clone()?;
        let mut builder = Session::builder(&env)
            .map_err(text)?
            // One thread: it runs between keystrokes and must not compete with the app.
            .with_intra_threads(1)
            .map_err(text)?;
        let session = builder.commit_from_memory(MODEL).map_err(text)?;
        let tokens: Vec<&str> = VOCAB.lines().collect();
        let ids: HashMap<&str, i64> = tokens
            .iter()
            .enumerate()
            .map(|(i, t)| (*t, i as i64))
            .collect();
        let id = |t: &str| {
            ids.get(t)
                .copied()
                .ok_or(format!("{t} is not in vocab.txt"))
        };
        let (unk, cls, sep, mask) = (id("[UNK]")?, id("[CLS]")?, id("[SEP]")?, id("[MASK]")?);
        Ok(Self {
            session,
            _env: env,
            ids,
            tokens,
            unk,
            cls,
            sep,
            mask,
        })
    }

    /// The log-probability of each candidate as the word between `before` and `after`.
    pub fn score(
        &mut self,
        before: &str,
        candidates: &[&str],
        after: &str,
    ) -> Result<Vec<f32>, String> {
        let left = self.pieces(before);
        let left = &left[left.len().saturating_sub(MAX_BEFORE)..];
        let right = self.pieces(after);
        let right = &right[..right.len().min(MAX_AFTER)];
        // Candidates with the same number of pieces share one input, so one run each.
        let mut runs: HashMap<usize, Vec<f32>> = HashMap::new();
        let mut scores = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            let word = self.pieces(candidate);
            if !runs.contains_key(&word.len()) {
                let ids = self.input(left, word.len(), right);
                runs.insert(word.len(), self.logits(&ids)?);
            }
            let logits = &runs[&word.len()];
            let at = 1 + left.len();
            let size = self.tokens.len();
            let total = word
                .iter()
                .enumerate()
                .map(|(k, &piece)| {
                    log_softmax(&logits[(at + k) * size..(at + k + 1) * size], piece)
                })
                .sum();
            scores.push(total);
        }
        Ok(scores)
    }

    /// The `k` likeliest whole words to come right after `before`.
    pub fn next_words(&mut self, before: &str, k: usize) -> Result<Vec<String>, String> {
        let left = self.pieces(before);
        let left = &left[left.len().saturating_sub(MAX_BEFORE)..];
        let ids = self.input(left, 1, &[]);
        let logits = self.logits(&ids)?;
        let size = self.tokens.len();
        let row = &logits[(1 + left.len()) * size..(2 + left.len()) * size];
        let mut order: Vec<usize> = (0..size).collect();
        order.sort_unstable_by(|&a, &b| row[b].total_cmp(&row[a]));
        Ok(order
            .into_iter()
            .map(|i| self.tokens[i])
            .filter(|t| t.chars().all(|c| c.is_ascii_alphabetic()))
            .take(k)
            .map(str::to_string)
            .collect())
    }

    /// `[CLS] left [MASK] x count right [SEP]`.
    fn input(&self, left: &[i64], count: usize, right: &[i64]) -> Vec<i64> {
        let mut ids = Vec::with_capacity(left.len() + count + right.len() + 2);
        ids.push(self.cls);
        ids.extend(left);
        ids.extend(std::iter::repeat_n(self.mask, count));
        ids.extend(right);
        ids.push(self.sep);
        ids
    }

    /// The model's logits for every position, flattened: `ids.len()` rows of the vocabulary size.
    fn logits(&mut self, ids: &[i64]) -> Result<Vec<f32>, String> {
        let n = ids.len();
        let tensor = |values: Vec<i64>| Tensor::from_array(([1usize, n], values)).map_err(text);
        let outputs = self
            .session
            .run(ort::inputs![
                "input_ids" => tensor(ids.to_vec())?,
                "attention_mask" => tensor(vec![1; n])?,
                "token_type_ids" => tensor(vec![0; n])?,
            ])
            .map_err(text)?;
        let (_, logits) = outputs["logits"]
            .try_extract_tensor::<f32>()
            .map_err(text)?;
        Ok(logits.to_vec())
    }

    /// BERT's uncased tokenizer: lowercase, split off punctuation, then greedy word pieces.
    fn pieces(&self, text: &str) -> Vec<i64> {
        let lower = text.to_lowercase();
        let mut out = Vec::new();
        for word in words(&lower) {
            self.word_pieces(word, &mut out);
        }
        out
    }

    fn word_pieces(&self, word: &str, out: &mut Vec<i64>) {
        if word.chars().count() > MAX_WORD_CHARS {
            out.push(self.unk);
            return;
        }
        let (mut start, mut found) = (0, Vec::new());
        while start < word.len() {
            let mut end = word.len();
            let id = loop {
                let piece = &word[start..end];
                let key = if start == 0 {
                    piece.to_string()
                } else {
                    format!("##{piece}")
                };
                if let Some(&id) = self.ids.get(key.as_str()) {
                    break Some(id);
                }
                match piece.char_indices().last() {
                    Some((i, _)) if i > 0 => end = start + i,
                    _ => break None,
                }
            };
            let Some(id) = id else {
                out.push(self.unk);
                return;
            };
            found.push(id);
            start = end;
        }
        out.extend(found);
    }
}

/// Words and single punctuation marks, the way BERT splits text before word pieces.
fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_alphanumeric() {
            start.get_or_insert(i);
            continue;
        }
        if let Some(s) = start.take() {
            out.push(&text[s..i]);
        }
        if !c.is_whitespace() {
            out.push(&text[i..i + c.len_utf8()]);
        }
    }
    if let Some(s) = start {
        out.push(&text[s..]);
    }
    out
}

fn log_softmax(row: &[f32], at: i64) -> f32 {
    let max = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let sum: f32 = row.iter().map(|&x| (x - max).exp()).sum();
    row[at as usize] - max - sum.ln()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_text_like_bert() {
        assert_eq!(words("it's fine, ok"), ["it", "'", "s", "fine", ",", "ok"]);
        let context = Context::bundled().unwrap();
        let mut out = Vec::new();
        context.word_pieces("networks", &mut out);
        assert!(!out.is_empty() && !out.contains(&context.unk));
    }

    #[test]
    fn prefers_the_word_that_fits() {
        let mut context = Context::bundled().unwrap();
        let s = context
            .score("do you have any", &["idea", "die"], "what happened?")
            .unwrap();
        assert!(s[0] > s[1], "{s:?}");
        let s = context
            .score(
                "we train small",
                &["neural", "neutral"],
                "networks on text.",
            )
            .unwrap();
        assert!(s[0] > s[1], "{s:?}");
        let s = context
            .score("", &["there", "three"], "are many reasons.")
            .unwrap();
        assert!(s[0] > s[1], "{s:?}");
        assert!(!context.next_words("thank", 3).unwrap().is_empty());
    }
}
