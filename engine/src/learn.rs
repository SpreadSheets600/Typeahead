//! What Typeahead learns from you, kept in one text file: words you use that the dictionary
//! lacks, fixes you took back, and the word pairs you write. A new word is only trusted after
//! repeated use, so a one-off typo never becomes a word.
use std::{collections::HashMap, fs, io, path::PathBuf};

/// Uses before an unknown word counts as yours.
const USES_TO_KNOW: u32 = 5;

/// Times a fix of a word is taken back before the word counts as yours.
const REVERTS_TO_KNOW: u32 = 2;

#[derive(Default)]
pub struct Learned {
    path: Option<PathBuf>,
    uses: HashMap<String, u32>,
    reverts: HashMap<String, u32>,
    // shortcut: every pair ever written is kept; prune rare ones if the file grows past a few MB.
    pairs: HashMap<String, u32>,
}

impl Learned {
    /// What was learned before, from `path`; a missing file starts empty.
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let mut learned = Self {
            path: Some(path),
            ..Self::default()
        };
        for line in text.lines() {
            let mut parts = line.split('\t');
            let (Some(kind), Some(key), Some(Ok(count))) =
                (parts.next(), parts.next(), parts.next().map(str::parse))
            else {
                continue;
            };
            let table = match kind {
                "use" => &mut learned.uses,
                "revert" => &mut learned.reverts,
                "pair" => &mut learned.pairs,
                _ => continue,
            };
            table.insert(key.to_string(), count);
        }
        Ok(learned)
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut text = String::new();
        for (kind, table) in [
            ("use", &self.uses),
            ("revert", &self.reverts),
            ("pair", &self.pairs),
        ] {
            for (key, count) in table {
                text.push_str(&format!("{kind}\t{key}\t{count}\n"));
            }
        }
        // Write a new file, then swap it in, so a crash never leaves half a file.
        let fresh = path.with_extension("tmp");
        fs::write(&fresh, text)?;
        fs::rename(fresh, path)
    }

    /// A lowercase word that counts as yours.
    pub fn knows(&self, word: &str) -> bool {
        self.uses.get(word).is_some_and(|&n| n >= USES_TO_KNOW)
            || self
                .reverts
                .get(word)
                .is_some_and(|&n| n >= REVERTS_TO_KNOW)
    }

    /// You took back a fix of `word`.
    pub fn reverted(&mut self, word: &str) {
        *self.reverts.entry(word.to_lowercase()).or_default() += 1;
    }

    /// You used a word the dictionary does not know.
    pub fn used(&mut self, word: &str) {
        *self.uses.entry(word.to_lowercase()).or_default() += 1;
    }

    /// You wrote `next` right after `word`.
    pub fn paired(&mut self, word: &str, next: &str) {
        let key = format!("{} {}", word.to_lowercase(), next.to_lowercase());
        *self.pairs.entry(key).or_default() += 1;
    }

    /// Your words that start with `prefix`, most used first.
    pub fn completions(&self, prefix: &str) -> Vec<String> {
        let mut found: Vec<(&String, &u32)> = self
            .uses
            .iter()
            .filter(|(w, _)| w.starts_with(prefix) && self.knows(w))
            .collect();
        found.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        found.into_iter().map(|(w, _)| w.clone()).collect()
    }

    /// The words you write after `word`, most often first.
    pub fn next_words(&self, word: &str) -> Vec<String> {
        let from = format!("{word} ");
        let mut found: Vec<(&str, u32)> = self
            .pairs
            .iter()
            .filter_map(|(pair, &n)| Some((pair.strip_prefix(&from)?, n)))
            .collect();
        found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        found.into_iter().map(|(w, _)| w.to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_a_word_only_after_repeated_use_and_keeps_it() {
        let path = std::env::temp_dir().join(format!("typeahead-learn-{}.txt", std::process::id()));
        let _ = fs::remove_file(&path);
        let mut learned = Learned::load(path.clone()).unwrap();
        for _ in 0..USES_TO_KNOW - 1 {
            learned.used("Kolkata");
        }
        assert!(!learned.knows("kolkata"));
        learned.used("kolkata");
        learned.reverted("teh");
        learned.reverted("teh");
        learned.paired("good", "morning");
        learned.save().unwrap();

        let again = Learned::load(path.clone()).unwrap();
        assert!(again.knows("kolkata") && again.knows("teh"));
        assert_eq!(again.completions("kol"), ["kolkata"]);
        assert_eq!(again.next_words("good"), ["morning"]);
        let _ = fs::remove_file(path);
    }
}
