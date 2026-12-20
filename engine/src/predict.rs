use std::collections::HashMap;

use crate::{
    charlm::CharLm,
    model::{Model, Suggestion},
    spell::{COST_WEIGHT, Speller, typo_cost},
    tokenize::is_word,
};

const CONTEXT_MARGIN: f32 = 0.3;

pub const MIN_OFFER_LEN: usize = 4;

pub const MIN_CONTEXT_LEN: usize = 3;

const LOOSE_MARGIN: f32 = 3.0;

const LOOSE_MIN_SCORE: f32 = -6.0;

const RIGHT_MARGIN: f32 = 3.0;

const RIGHT_MIN_PER_CHAR: f32 = -2.0;

const FOLLOW_WEIGHT: f32 = 1.0;
const FOLLOW_SCALE: f64 = 10.0;

const POOL: usize = 12;

const ROMANIZED_LM_SCORE: f64 = -6.0;

pub const NGRAM_WEIGHT: f64 = 3.0;

const HABIT_WEIGHT: f64 = 5.0;

const FEEDBACK_WEIGHT: f64 = 3.0;

const HABIT_FLOOR: f64 = 0.05;

pub fn typed_prefix(before: &str) -> &str {
    let start = before
        .rfind(|c: char| !c.is_alphanumeric() && c != '\'')
        .map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
    &before[start..]
}

pub fn suggest(model: &Model, lm: &CharLm, before: &str, k: usize) -> Vec<Suggestion> {
    suggest_with(model, lm, before, k, NGRAM_WEIGHT)
}

pub fn suggest_with(
    model: &Model,
    lm: &CharLm,
    before: &str,
    k: usize,
    ngram_weight: f64,
) -> Vec<Suggestion> {
    let prefix = typed_prefix(before);
    let ctx = lm.context(before);
    let habits = model.habit_shares(&prefix.to_lowercase());

    let mut out: Vec<Suggestion> = model
        .suggest(before, POOL)
        .into_iter()
        .map(|Suggestion { text, score: n }| {
            let rest: String = text.chars().skip(prefix.chars().count()).collect();
            let end = if is_word(&text) { " " } else { "" };

            let lm_score = if crate::lang::is_romanized(&text) {
                ROMANIZED_LM_SCORE
            } else {
                f64::from(ctx.score(&format!("{rest}{end}")))
            };
            let habit = habits.get(&text.to_lowercase()).copied().unwrap_or(0.0);
            Suggestion {
                score: ngram_weight * n.ln()
                    + lm_score
                    + HABIT_WEIGHT * (habit + HABIT_FLOOR).ln()
                    + FEEDBACK_WEIGHT * model.feedback(&text),
                text,
            }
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

pub fn ranked_spellings(
    speller: &Speller,
    lm: &CharLm,
    word: &str,
    left: &str,
    max_dist: usize,
    limit: usize,
) -> Vec<(String, f32)> {
    let context = lm.context(left);
    let typed: Vec<char> = word.to_lowercase().chars().collect();
    let mut ranked: Vec<(String, f32)> = speller
        .candidates(word, max_dist, limit)
        .into_iter()
        .map(|c| {
            let score = context.score(&format!("{c} ")) - COST_WEIGHT * typo_cost(&typed, &c);
            (c, score)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked
}

fn follows(model: &Model, left: &str) -> HashMap<String, f64> {
    let before = format!("{} ", left.trim_end());
    model
        .suggest(&before, 40)
        .into_iter()
        .map(|s| (s.text.to_lowercase(), s.score))
        .collect()
}

fn follow_bonus(follows: &HashMap<String, f64>, word: &str) -> f32 {
    let share = follows.get(word).copied().unwrap_or(0.0);
    FOLLOW_WEIGHT * (1.0 + FOLLOW_SCALE * share).ln() as f32
}

pub fn best_in_context(
    speller: &Speller,
    lm: &CharLm,
    model: &Model,
    word: &str,
    left: &str,
) -> Option<String> {
    let plain = word.chars().all(char::is_lowercase);
    if !plain || speller.knows(word) {
        return None;
    }
    let follows = follows(model, left);
    if word.chars().count() >= MIN_OFFER_LEN {
        let mut ranked = ranked_spellings(speller, lm, word, left, 1, 6);
        for (c, score) in &mut ranked {
            *score += follow_bonus(&follows, c);
        }
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        if let [(best, a), (_, b), ..] = ranked.as_slice()
            && a - b >= CONTEXT_MARGIN
        {
            return Some(best.clone());
        }
    }
    best_loose(speller, lm, word, left, &follows)
}

fn best_loose(
    speller: &Speller,
    lm: &CharLm,
    word: &str,
    left: &str,
    follows: &HashMap<String, f64>,
) -> Option<String> {
    if word.chars().count() < MIN_CONTEXT_LEN {
        return None;
    }
    let context = lm.context(&spaced(left));
    let typed: Vec<char> = word.to_lowercase().chars().collect();
    let mut ranked: Vec<(String, f32)> = speller
        .candidates_any_start(word, 1, 8)
        .into_iter()
        .map(|c| {
            let score = context.score(&format!("{c} ")) + follow_bonus(follows, &c)
                - COST_WEIGHT * typo_cost(&typed, &c);
            (c, score)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (best, a) = ranked.first()?;
    let clear = ranked.get(1).is_none_or(|(_, b)| a - b >= LOOSE_MARGIN);
    (clear && *a >= LOOSE_MIN_SCORE).then(|| best.clone())
}

fn spaced(left: &str) -> String {
    if left.is_empty() || left.ends_with(char::is_whitespace) {
        left.to_string()
    } else {
        format!("{left} ")
    }
}

pub fn best_with_right(
    speller: &Speller,
    lm: &CharLm,
    word: &str,
    left: &str,
    right: &str,
) -> Option<String> {
    let right = right.trim();
    let plain = word.chars().all(char::is_lowercase);
    if word.chars().count() < MIN_CONTEXT_LEN || !plain || right.is_empty() || speller.knows(word) {
        return None;
    }
    let context = lm.context(&spaced(left));
    let mut ranked: Vec<(String, f32, usize)> = speller
        .candidates_any_start(word, 1, 8)
        .into_iter()
        .map(|c| {
            let tail = format!("{c} {right} ");
            let score = context.score(&tail);
            (c, score, tail.chars().count())
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (best, score, len) = ranked.first()?;
    let clear = ranked
        .get(1)
        .is_none_or(|(_, next, _)| score - next >= RIGHT_MARGIN);
    (clear && score / *len as f32 >= RIGHT_MIN_PER_CHAR).then(|| best.clone())
}
