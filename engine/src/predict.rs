use crate::{
    charlm::CharLm,
    model::{Model, Suggestion},
    tokenize::is_word,
};

/// How many n-gram candidates the character model re-ranks.
const POOL: usize = 12;
/// Weight of the n-gram log-score against the character model's log-probability, tuned with `examples/eval.rs`:
/// higher favors your own phrasing (technical notes), lower favors general English.
pub const NGRAM_WEIGHT: f64 = 3.0;

/// Weight of your own usage share among words with the typed prefix (`prog` -> `projects` if that's what you write).
const HABIT_WEIGHT: f64 = 5.0;
/// Weight of how often a word's suggestions were taken (+) or skipped (-), from -1 to 1.
const FEEDBACK_WEIGHT: f64 = 3.0;
/// Share assumed for words you have never typed, so unfamiliar words are demoted but not excluded.
const HABIT_FLOOR: f64 = 0.05;

pub fn typed_prefix(before: &str) -> &str {
    let start = before
        .rfind(|c: char| !c.is_alphanumeric() && c != '\'')
        .map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
    &before[start..]
}

/// N-gram suggestions re-ranked by the character model.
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
            let lm_score = f64::from(ctx.score(&format!("{rest}{end}")));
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
