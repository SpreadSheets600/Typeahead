//! The bundled word lists. build.rs compiles them into fst maps that live in the exe's read-only
//! data, so they cost no heap and the OS pages in only the parts a lookup touches.
use fst::Map;

use crate::deletes::deletes;

static ENGLISH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/english.fst"));
static ROMANIZED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/romanized.fst"));
static DELETES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/deletes.fst"));
static POSTINGS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/postings.bin"));
static WORDS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/words.bin"));

pub struct Lexicon {
    english: Map<&'static [u8]>,
    romanized: Map<&'static [u8]>,
    deletes: Map<&'static [u8]>,
}

impl Lexicon {
    pub fn bundled() -> Self {
        Self {
            english: Map::new(ENGLISH).expect("build.rs writes a valid english.fst"),
            romanized: Map::new(ROMANIZED).expect("build.rs writes a valid romanized.fst"),
            deletes: Map::new(DELETES).expect("build.rs writes a valid deletes.fst"),
        }
    }

    /// How often a lowercase English word occurs.
    pub fn english(&self, word: &str) -> Option<u64> {
        self.english.get(word)
    }

    /// How often a lowercase Hindi or Bengali word written in English letters occurs, on the
    /// same scale as `english`. Words that are also English are only in `english`.
    pub fn romanized(&self, word: &str) -> Option<u64> {
        self.romanized.get(word)
    }

    /// English words that may be within two edits of a lowercase ASCII `word` (SymSpell): a
    /// superset, so the caller checks the real distance.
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
}
