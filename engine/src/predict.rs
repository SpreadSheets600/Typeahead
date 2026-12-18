use std::collections::HashMap;

use crate::{
    charlm::CharLm,
    model::{Model, Suggestion},
    spell::Speller,
    tokenize::is_word,
};

/// Autocorrect on a finished word that has several equally plausible fixes: the language model must prefer the best one
/// over the runner-up by this many nats (a factor of ~1.35) or the word is left alone. Measured with the bundled model:
/// "workds" after a few words of context prefers "words" over "works" by 0.7 to 3 nats, with only "small " it is a toss-up.
const CONTEXT_MARGIN: f32 = 0.3;
/// Spelling fixes are only offered for words at least this long, so short words and names don't fill the strip with noise.
pub const MIN_OFFER_LEN: usize = 4;
/// Words this short are still fixed when the sentence makes the fix obvious ("a lot eof people" -> "of").
pub const MIN_CONTEXT_LEN: usize = 3;
/// A fix that changes the first letter, or fixes a 3-letter word, must beat the next-best fix by this many nats...
const LOOSE_MARGIN: f32 = 3.0;
/// ...and the sentence must find it likely in its own right (log-probability of at least this). Measured with the bundled
/// model: "a lot eof" -> "of" scores -0.8 and "give it to teh" -> "the" -2.0, while romanised Bengali such as "ami" or "kemon"
/// only reaches -8 to -10 for any English word, so your own words are left alone.
const LOOSE_MIN_SCORE: f32 = -6.0;
/// With the following words known, the best fix must beat the next-best by this many nats...
const RIGHT_MARGIN: f32 = 3.0;
/// ...and the fix together with what follows it must average at least this per character.
const RIGHT_MIN_PER_CHAR: f32 = -2.0;

/// Nats added to a fix for how likely the n-gram model (yours on top of generic English) finds it after the words before:
/// `FOLLOW_WEIGHT * ln(1 + FOLLOW_SCALE * share)`, so a phrase you write often can settle a close call.
const FOLLOW_WEIGHT: f32 = 1.0;
const FOLLOW_SCALE: f64 = 10.0;

/// How many n-gram candidates the character model re-ranks.
const POOL: usize = 12;
/// What a Hinglish or Banglish completion scores in place of the English character model: a little worse than a good English one.
const ROMANIZED_LM_SCORE: f64 = -6.0;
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
            // The character model only knows English; Hindi and Bengali words compete on how often they are used.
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

/// Candidate spellings of `word`, best in the context of the text before it (`left`) first.
pub fn ranked_spellings(
    speller: &Speller,
    lm: &CharLm,
    word: &str,
    left: &str,
    max_dist: usize,
    limit: usize,
) -> Vec<(String, f32)> {
    let context = lm.context(left);
    let mut ranked: Vec<(String, f32)> = speller
        .candidates(word, max_dist, limit)
        .into_iter()
        .map(|c| {
            let score = context.score(&format!("{c} "));
            (c, score)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked
}

/// What the n-gram model expects after `left`, by lowercase word.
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

/// When a finished unknown word has several one-edit fixes, the one the surrounding words (and your own phrasing) clearly prefer.
pub fn best_in_context(
    speller: &Speller,
    lm: &CharLm,
    model: &Model,
    word: &str,
    left: &str,
) -> Option<String> {
    let plain = word.chars().all(|c| c.is_lowercase() || c == '\'');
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

/// Fixes the strict pass leaves alone: 3-letter words and a wrong or stray first letter. Only when the sentence is sure.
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
    let mut ranked: Vec<(String, f32)> = speller
        .candidates_any_start(word, 1, 8)
        .into_iter()
        .map(|c| {
            let score = context.score(&format!("{c} ")) + follow_bonus(follows, &c);
            (c, score)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (best, a) = ranked.first()?;
    let clear = ranked.get(1).is_none_or(|(_, b)| a - b >= LOOSE_MARGIN);
    (clear && *a >= LOOSE_MIN_SCORE).then(|| best.clone())
}

/// `left` as it stands just before the next word: the score is read as an absolute probability, so the word must be
/// scored after its space.
fn spaced(left: &str) -> String {
    if left.is_empty() || left.ends_with(char::is_whitespace) {
        left.to_string()
    } else {
        format!("{left} ")
    }
}

/// A word the sentence could not decide on when it was typed, judged again once the words after it are known
/// ("eof pepole" -> "of"): each fix is scored together with what follows it. Measured with the bundled model, real slips
/// land at -1.0 to -1.8 nats per character ("eof the best", "teh man", "hoem yesterday") and romanised Bengali never
/// gets better than -2.2 ("kemon acho"), so anything under `RIGHT_MIN_PER_CHAR` is left alone.
pub fn best_with_right(
    speller: &Speller,
    lm: &CharLm,
    word: &str,
    left: &str,
    right: &str,
) -> Option<String> {
    let right = right.trim();
    let plain = word.chars().all(|c| c.is_lowercase() || c == '\'');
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Model, base};

    fn speller() -> Speller {
        let mut m = Model::default();
        base::seed_bundled(&mut m);
        Speller::new(m.vocab())
    }

    #[test]
    fn a_phrase_you_write_often_earns_a_bonus() {
        let mut m = Model::default();
        for _ in 0..20 {
            m.learn("ami tomake bhalobashi");
        }
        let f = follows(&m, "ami");
        assert!(follow_bonus(&f, "tomake") > follow_bonus(&f, "zzzz"));
        assert_eq!(follow_bonus(&f, "zzzz"), 0.0);
    }

    #[test]
    fn the_words_after_a_slip_settle_it() {
        let (sp, lm) = (speller(), CharLm::bundled());
        let fix = |word, left, right| best_with_right(&sp, &lm, word, left, right);
        assert_eq!(fix("eof", "", "the best").as_deref(), Some("of"));
        assert_eq!(fix("lte", "", "me know").as_deref(), Some("let"));
    }

    #[test]
    fn romanised_bengali_next_to_english_lookalikes_is_left_alone() {
        let (sp, lm) = (speller(), CharLm::bundled());
        let fix = |word, left, right| best_with_right(&sp, &lm, word, left, right);
        // "kemon" looks like "lemon" and "acho" like "echo", but nothing English makes these sentences likely.
        assert_eq!(fix("kemon", "tui", "acho"), None);
        assert_eq!(fix("acho", "tui kemon", "tumi"), None);
        assert_eq!(fix("tomar", "ami", "bhalobashi"), None);
    }
}
