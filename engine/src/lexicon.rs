//! The bundled word lists. build.rs compiles them into fst maps that live in the exe's read-only
//! data, so they cost no heap and the OS pages in only the parts a lookup touches.
use fst::Map;

static ENGLISH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/english.fst"));
static ROMANIZED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/romanized.fst"));

pub struct Lexicon {
    english: Map<&'static [u8]>,
    romanized: Map<&'static [u8]>,
}

impl Lexicon {
    pub fn bundled() -> Self {
        Self {
            english: Map::new(ENGLISH).expect("build.rs writes a valid english.fst"),
            romanized: Map::new(ROMANIZED).expect("build.rs writes a valid romanized.fst"),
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
}
