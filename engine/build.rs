//! Compiles the word lists in `assets/` into fst maps (word -> count) in `OUT_DIR`. The engine
//! includes them as read-only bytes, so a lookup reads the exe's own pages and costs no heap.
use std::{collections::BTreeMap, env, fs, path::PathBuf};

/// `word<TAB>count` lines, lowercased, keeping only words made of letters.
fn counts(file: &str) -> Vec<(String, f64)> {
    println!("cargo:rerun-if-changed=assets/{file}");
    let text = fs::read_to_string(format!("assets/{file}")).expect("read a bundled word list");
    text.lines()
        .filter_map(|line| {
            let (word, count) = line.split_once('\t')?;
            let word = word.to_lowercase();
            let letters = !word.is_empty() && word.chars().all(char::is_alphabetic);
            Some((word, count.trim().parse().ok()?)).filter(|_| letters)
        })
        .collect()
}

fn write(name: &str, words: BTreeMap<String, u64>) {
    let map = fst::Map::from_iter(words).expect("sorted, unique keys");
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    fs::write(out.join(name), map.as_fst().as_bytes()).expect("write an fst");
}

fn main() {
    let base = counts("base_1w.txt");
    // words_extra.txt is scaled so the main list sums to 30, the weight v1 gave it.
    let scale = base.iter().map(|(_, c)| c).sum::<f64>() / 30.0;
    let extra = counts("words_extra.txt")
        .into_iter()
        .map(|(w, c)| (w, c * scale));

    let mut english = BTreeMap::new();
    for (word, count) in base.into_iter().chain(counts("slang.txt")).chain(extra) {
        english.entry(word).or_insert(count.round().max(1.0) as u64);
    }

    let mut romanized = BTreeMap::new();
    for file in [
        "romanized_1w.txt",
        "banglish.txt",
        "rare_hinglish.txt",
        "rare_banglish.txt",
    ] {
        for (word, count) in counts(file) {
            if !english.contains_key(&word) {
                romanized
                    .entry(word)
                    .or_insert(count.round().max(1.0) as u64);
            }
        }
    }

    write("english.fst", english);
    write("romanized.fst", romanized);
}
