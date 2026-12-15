//! Held-out accuracy and keystrokes saved, n-gram alone vs n-gram + character model.
//! Trains on 90% of the given markdown files and tests on the rest (or on all of them with EVAL_TEST_ALL).
//! env: EVAL_LM=<charlm.bin to use instead of the bundled one>  EVAL_BASE=<1w>,<2w>  EVAL_STRIDE=<test every Nth position>  EVAL_WEIGHT=<ngram weight>
//! usage: cargo run --release -p engine --example eval -- <files...>
use std::time::Instant;

use engine::{
    Model,
    charlm::CharLm,
    markdown::to_prose,
    predict,
    tokenize::{is_word, tokenize},
};

#[derive(Default)]
struct Score {
    positions: usize,
    top1: usize,
    top3: usize,
    typed: usize,
    saved: usize,
}

fn env<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let test_all = std::env::var("EVAL_TEST_ALL").is_ok();
    let (mut train, mut test) = (Model::default(), Vec::new());
    if let Ok(base) = std::env::var("EVAL_BASE") {
        let (one, two) = base.split_once(',').expect("EVAL_BASE=<1w>,<2w>");
        engine::base::seed(
            &mut train,
            &std::fs::read_to_string(one).unwrap(),
            &std::fs::read_to_string(two).unwrap(),
        );
    }
    for (i, f) in files.iter().enumerate() {
        let prose = to_prose(&std::fs::read_to_string(f).expect("readable file"));
        if test_all || i % 10 == 9 {
            test.push(prose);
        } else {
            train.learn(&prose);
        }
    }

    let lm = match std::env::var("EVAL_LM") {
        Ok(path) => CharLm::load(&std::fs::read(path).unwrap()).unwrap(),
        Err(_) => CharLm::bundled(),
    };
    let weight: f64 = env("EVAL_WEIGHT", predict::NGRAM_WEIGHT);
    let stride: usize = env("EVAL_STRIDE", 8);
    let (mut ngram, mut both) = (Score::default(), Score::default());
    let (mut t_ngram, mut t_both) = (0.0, 0.0);
    let mut seen = 0;
    for line in test.iter().flat_map(|t| t.lines()) {
        let words: Vec<String> = tokenize(line).into_iter().filter(|t| is_word(t)).collect();
        for i in 1..words.len() {
            seen += 1;
            if seen % stride != 0 {
                continue;
            }
            let ctx = format!("{} ", words[..i].join(" "));
            let want = words[i].to_lowercase();
            let rank = |s: Vec<engine::Suggestion>| {
                s.into_iter()
                    .map(|s| s.text.to_lowercase())
                    .collect::<Vec<_>>()
            };

            let t = Instant::now();
            let a = rank(train.suggest(&ctx, 3));
            t_ngram += t.elapsed().as_secs_f64();
            let t = Instant::now();
            let b = rank(predict::suggest_with(&train, &lm, &ctx, 3, weight));
            t_both += t.elapsed().as_secs_f64();
            for (score, got) in [(&mut ngram, a), (&mut both, b)] {
                score.positions += 1;
                score.top1 += usize::from(got.first() == Some(&want));
                score.top3 += usize::from(got.contains(&want));
            }

            // Typing the word letter by letter: the first time the top suggestion is right, Tab saves the rest.
            let len = want.chars().count();
            for (score, use_lm) in [(&mut ngram, false), (&mut both, true)] {
                score.typed += len;
                for typed in 1..len.saturating_sub(1) {
                    let partial: String = want.chars().take(typed).collect();
                    let before = format!("{ctx}{partial}");
                    let top = if use_lm {
                        predict::suggest_with(&train, &lm, &before, 1, weight)
                    } else {
                        train.suggest(&before, 1)
                    };
                    if top.first().is_some_and(|s| s.text.to_lowercase() == want) {
                        score.saved += len - typed - 1;
                        break;
                    }
                }
            }
        }
    }
    for (name, s, t) in [("ngram    ", &ngram, t_ngram), ("ngram+lm ", &both, t_both)] {
        let n = s.positions as f64;
        println!(
            "{name} positions {}  next-word top1 {:.1}%  top3 {:.1}%  keystrokes saved {:.1}%  {:.1} ms/next-word",
            s.positions,
            100.0 * s.top1 as f64 / n,
            100.0 * s.top3 as f64 / n,
            100.0 * s.saved as f64 / s.typed as f64,
            1000.0 * t / n
        );
    }
}
