use std::{collections::HashMap, sync::OnceLock};

use ort::{environment::Environment, session::Session, value::Tensor};

use crate::tokens::TOKENS;

static MODEL: &[u8] = include_bytes!("../assets/context.onnx");

const MAX_BEFORE: usize = 48;
const MAX_AFTER: usize = 16;

pub struct Context {
    session: Session,
    _env: Environment,
}

pub(crate) fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) fn load(model: &[u8]) -> Result<(Session, Environment), String> {
    static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
    let env = ENV
        .get_or_init(|| ort::init().build().map_err(text))
        .clone()?;
    let mut builder = Session::builder(&env)
        .map_err(text)?
        .with_intra_threads(1)
        .map_err(text)?;
    Ok((builder.commit_from_memory(model).map_err(text)?, env))
}

impl Context {
    pub fn bundled() -> Result<Self, String> {
        let (session, _env) = load(MODEL)?;
        Ok(Self { session, _env })
    }

    pub fn score(
        &mut self,
        before: &str,
        candidates: &[&str],
        after: &str,
    ) -> Result<Vec<f32>, String> {
        let left = TOKENS.pieces(before);
        let left = &left[left.len().saturating_sub(MAX_BEFORE)..];
        let right = TOKENS.pieces(after);
        let right = &right[..right.len().min(MAX_AFTER)];
        let mut runs: HashMap<usize, Vec<f32>> = HashMap::new();
        let mut scores = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            let word = TOKENS.pieces(candidate);
            if !runs.contains_key(&word.len()) {
                runs.insert(word.len(), self.guesses(left, word.len(), right)?);
            }
            let rows = runs[&word.len()].chunks_exact(TOKENS.list.len());
            scores.push(rows.zip(&word).map(|(row, &p)| log_softmax(row, p)).sum());
        }
        Ok(scores)
    }

    pub fn score_phrases(
        &mut self,
        before: &str,
        phrases: &[Vec<&str>],
        after: &str,
    ) -> Result<Vec<f32>, String> {
        let left = TOKENS.pieces(before);
        let right = TOKENS.pieces(after);
        let right = &right[..right.len().min(MAX_AFTER)];
        let size = TOKENS.list.len();
        let mut runs: HashMap<(Vec<i64>, usize), Vec<f32>> = HashMap::new();
        let mut scores = Vec::with_capacity(phrases.len());
        for phrase in phrases {
            let words: Vec<Vec<i64>> = phrase.iter().map(|w| TOKENS.pieces(w)).collect();
            let mut masked: usize = words.iter().map(Vec::len).sum();
            let (mut left, mut total) = (left.clone(), 0.0);
            for word in &words {
                let seen = left[left.len().saturating_sub(MAX_BEFORE)..].to_vec();
                let key = (seen, masked);
                if !runs.contains_key(&key) {
                    let rows = self.guesses(&key.0, masked, right)?;
                    runs.insert(key.clone(), rows);
                }
                let logits = &runs[&key];
                for (row, &piece) in logits.chunks_exact(size).zip(word) {
                    total += log_softmax(row, piece);
                }
                masked -= word.len();
                left.extend(word);
            }
            scores.push(total);
        }
        Ok(scores)
    }

    pub fn next_words(&mut self, before: &str, k: usize) -> Result<Vec<String>, String> {
        let left = TOKENS.pieces(before);
        let left = &left[left.len().saturating_sub(MAX_BEFORE)..];
        let row = self.guesses(left, 1, &[])?;
        let mut order: Vec<usize> = (0..row.len()).collect();
        order.sort_unstable_by(|&a, &b| row[b].total_cmp(&row[a]));
        Ok(order
            .into_iter()
            .map(|i| TOKENS.list[i])
            .filter(|t| t.chars().all(|c| c.is_ascii_alphabetic()))
            .take(k)
            .map(str::to_string)
            .collect())
    }

    fn guesses(&mut self, left: &[i64], masked: usize, right: &[i64]) -> Result<Vec<f32>, String> {
        let mut ids = vec![TOKENS.cls];
        ids.extend(left);
        let first = ids.len() as i64;
        ids.extend(std::iter::repeat_n(TOKENS.mask, masked));
        ids.extend(right);
        ids.push(TOKENS.sep);
        let positions: Vec<i64> = (first..first + masked as i64).collect();
        let outputs = self
            .session
            .run(ort::inputs![
                "input_ids" => Tensor::from_array(([1, ids.len()], ids)).map_err(text)?,
                "positions" => Tensor::from_array(([masked], positions)).map_err(text)?,
            ])
            .map_err(text)?;
        let (_, logits) = outputs["logits"]
            .try_extract_tensor::<f32>()
            .map_err(text)?;
        Ok(logits.to_vec())
    }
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
