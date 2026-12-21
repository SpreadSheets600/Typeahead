//! Compiles the word lists in `assets/` into fst maps (word -> count, "word next" -> count) and
//! a SymSpell index in `OUT_DIR`. The engine includes them as read-only bytes, so a lookup reads
//! the exe's own pages and costs no heap.
use std::{collections::BTreeMap, env, fs, path::PathBuf};

#[path = "src/deletes.rs"]
mod deletes;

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

fn out(name: &str) -> PathBuf {
    PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join(name)
}

fn write(name: &str, words: BTreeMap<String, u64>) {
    let map = fst::Map::from_iter(words).expect("sorted, unique keys");
    fs::write(out(name), map.as_fst().as_bytes()).expect("write an fst");
}

/// SymSpell over the ASCII English words. `words.bin` holds each word followed by a newline,
/// `postings.bin` the little-endian u32 offsets of words in `words.bin`, and `deletes.fst` maps
/// each delete key to `start << 32 | count`, a run of postings.
fn write_index<'a>(english: impl Iterator<Item = &'a String>) {
    let (mut words, mut by_key) = (Vec::new(), BTreeMap::<String, Vec<u32>>::new());
    for word in english.filter(|w| w.is_ascii()) {
        let at = u32::try_from(words.len()).expect("word list under 4 GB");
        words.extend(word.as_bytes());
        words.push(b'\n');
        for key in deletes::deletes(word) {
            by_key.entry(key).or_default().push(at);
        }
    }
    let (mut postings, mut keys, mut start) = (Vec::new(), BTreeMap::new(), 0u64);
    for (key, ats) in by_key {
        keys.insert(key, start << 32 | ats.len() as u64);
        start += ats.len() as u64;
        postings.extend(ats.iter().flat_map(|at| at.to_le_bytes()));
    }
    fs::write(out("words.bin"), words).expect("write words.bin");
    fs::write(out("postings.bin"), postings).expect("write postings.bin");
    write("deletes.fst", keys);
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

    let mut pairs = BTreeMap::new();
    for file in ["base_2w.txt", "romanized_2w.txt"] {
        println!("cargo:rerun-if-changed=assets/{file}");
        let text = fs::read_to_string(format!("assets/{file}")).expect("read a bundled pair list");
        for line in text.lines() {
            let Some((pair, count)) = line.rsplit_once('\t') else {
                continue;
            };
            let pair = pair.to_lowercase();
            let words = pair.split(' ').collect::<Vec<_>>();
            let plain = words.len() == 2
                && words
                    .iter()
                    .all(|w| !w.is_empty() && w.chars().all(char::is_alphabetic));
            if let (true, Ok(count)) = (plain, count.trim().parse::<f64>()) {
                pairs.entry(pair).or_insert(count.round().max(1.0) as u64);
            }
        }
    }
    write("pairs.fst", pairs);

    write_index(english.keys());
    write("english.fst", english);
    write("romanized.fst", romanized);
}
