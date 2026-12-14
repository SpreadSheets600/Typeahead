//! Held-out next-word accuracy: trains on 90% of the given markdown files, tests on the rest.
//! usage: cargo run --release -p engine --example eval -- <files...>
use engine::{
    Model,
    markdown::to_prose,
    tokenize::{is_word, tokenize},
};

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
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
        if i % 10 == 9 || std::env::var("EVAL_TEST_ALL").is_ok() {
            test.push(prose);
        } else {
            train.learn(&prose);
        }
    }
    let (mut n, mut top1, mut top3) = (0, 0, 0);
    for line in test.iter().flat_map(|t| t.lines()) {
        let words: Vec<String> = tokenize(line).into_iter().filter(|t| is_word(t)).collect();
        for i in 1..words.len() {
            let ctx = format!("{} ", words[..i].join(" "));
            let want = words[i].to_lowercase();
            let got: Vec<String> = train
                .suggest(&ctx, 3)
                .into_iter()
                .map(|s| s.text.to_lowercase())
                .collect();
            n += 1;
            top1 += usize::from(got.first() == Some(&want));
            top3 += usize::from(got.contains(&want));
        }
    }
    println!(
        "positions {n}  top1 {:.1}%  top3 {:.1}%",
        100.0 * top1 as f64 / n as f64,
        100.0 * top3 as f64 / n as f64
    );
}
