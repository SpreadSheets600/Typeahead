use fst::{IntoStreamer, Map, Streamer};

use crate::{deletes::deletes, tongue::Tongue};

static ENGLISH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/english.fst"));
static BENGALI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bengali.fst"));
static HINDI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hindi.fst"));
static DELETES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/deletes.fst"));
static POSTINGS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/postings.bin"));
static PAIRS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pairs.fst"));
static WORDS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/words.bin"));

<<<<<<< HEAD
const ROMANIZED_TOTAL: f64 = 1e9;

const COMMON_ROMANIZED: u64 = 200_000;
const PAIR_WEIGHT: f64 = 0.7;
||||||| b3c19bf
const PAIR_WEIGHT: f64 = 0.7;
=======
const PAIR_WEIGHT: f64 = 0.6;
>>>>>>> feat/instant-spelling

pub struct Lexicon {
    english: Map<&'static [u8]>,
    bengali: Map<&'static [u8]>,
    hindi: Map<&'static [u8]>,
    deletes: Map<&'static [u8]>,
    pairs: Map<&'static [u8]>,
    total: u64,
}

impl Lexicon {
    pub fn bundled() -> Self {
        let english = Map::new(ENGLISH).expect("build.rs writes a valid english.fst");
        let total = {
            let (mut total, mut stream) = (0, english.stream());
            while let Some((_, count)) = stream.next() {
                total += count;
            }
            total
        };
        Self {
            english,
            total,
            bengali: Map::new(BENGALI).expect("build.rs writes a valid bengali.fst"),
            hindi: Map::new(HINDI).expect("build.rs writes a valid hindi.fst"),
            deletes: Map::new(DELETES).expect("build.rs writes a valid deletes.fst"),
            pairs: Map::new(PAIRS).expect("build.rs writes a valid pairs.fst"),
        }
    }

    pub fn english(&self, word: &str) -> Option<u64> {
        self.english.get(word)
    }

    pub fn romanized(&self, word: &str) -> Option<u64> {
        self.bengali.get(word).max(self.hindi.get(word))
    }

    pub fn commonly_romanized(&self, word: &str) -> bool {
        self.romanized(word).is_some_and(|n| n >= COMMON_ROMANIZED)
    }

    pub fn share(&self, tongue: Tongue, word: &str) -> Option<f32> {
        let (words, total) = match tongue {
            Tongue::English => (&self.english, self.total as f64),
            Tongue::Bengali => (&self.bengali, ROMANIZED_TOTAL),
            Tongue::Hindi => (&self.hindi, ROMANIZED_TOTAL),
        };
        Some((words.get(word)? as f64 / total) as f32)
    }

    pub fn near(&self, word: &str) -> Vec<&'static str> {
        let mut found = Vec::new();
        for key in deletes(word) {
            let Some(run) = self.deletes.get(&key) else {
                continue;
            };
            let start = (run >> 32) as usize;
            let count = (run & 0xffff_ffff) as usize;
            for posting in POSTINGS[4 * start..4 * (start + count)].chunks_exact(4) {
                let at = u32::from_le_bytes(posting.try_into().expect("4 bytes")) as usize;
                let len = WORDS[at..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .expect("every word ends with a newline");
                found.push(std::str::from_utf8(&WORDS[at..at + len]).expect("ASCII words"));
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    pub fn probability(&self, word: &str, count: u64, prev: Option<&str>) -> f64 {
        let alone = count as f64 / self.total as f64;
        let Some(prev) = prev else {
            return alone;
        };
        let from = format!("{prev} ");
        let mut upper = from.as_bytes().to_vec();
        upper.push(0xFF);
        let (mut after, mut this) = (0u64, 0u64);
        let mut stream = self.pairs.range().ge(&from).lt(&upper).into_stream();
        while let Some((key, n)) = stream.next() {
            after += n;
            if &key[from.len()..] == word.as_bytes() {
                this = n;
            }
        }
        if after == 0 {
            return alone;
        }
        PAIR_WEIGHT * this as f64 / after as f64 + (1.0 - PAIR_WEIGHT) * alone
    }

    pub fn follows(&self, prev: &str, word: &str) -> bool {
        self.pairs.get(format!("{prev} {word}")).is_some()
    }

    pub fn completions(&self, prefix: &str, k: usize) -> Vec<String> {
        top(&self.english, prefix, k)
    }

    pub fn romanized_completions(&self, prefix: &str, k: usize) -> Vec<String> {
        let mut found = top(&self.bengali, prefix, k);
        found.extend(top(&self.hindi, prefix, k));
        found
    }

    pub fn next_words(&self, word: &str, k: usize) -> Vec<String> {
        let from = format!("{word} ");
        top(&self.pairs, &from, k)
            .into_iter()
            .map(|pair| pair[from.len()..].to_string())
            .collect()
    }
}

fn top(map: &Map<&'static [u8]>, prefix: &str, k: usize) -> Vec<String> {
    let mut upper = prefix.as_bytes().to_vec();
    upper.push(0xFF);
    let mut stream = map.range().ge(prefix).lt(&upper).into_stream();
    let mut best: Vec<(u64, String)> = Vec::new();
    while let Some((key, count)) = stream.next() {
        if best.len() == k && best.last().is_some_and(|(least, _)| count <= *least) {
            continue;
        }
        best.push((count, String::from_utf8_lossy(key).into_owned()));
        best.sort_by(|a, b| b.0.cmp(&a.0));
        best.truncate(k);
    }
    best.into_iter().map(|(_, key)| key).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_and_predicts_from_the_bundled_lists() {
        let lexicon = Lexicon::bundled();
        let done = lexicon.completions("th", 3);
        assert_eq!(done.len(), 3);
        assert!(done.iter().all(|w| w.starts_with("th")), "{done:?}");
        assert!(done.contains(&"the".to_string()), "{done:?}");
        assert!(!lexicon.next_words("thank", 3).is_empty());
        assert!(lexicon.next_words("ke", 5).contains(&"liye".to_string()));
        assert!(lexicon.next_words("qqqq", 3).is_empty());
    }
}
