//! What Typeahead learns from you, kept in one text file: how often you use each word, the word
//! pairs and three-word runs you write, words the dictionary lacks, fixes you took back and typos
//! you fixed by hand. Only counts are kept, never the text itself. A word or fix is only trusted
//! after it repeats, so a one-off slip never becomes one, and recent use ranks above old.
use std::{
    collections::HashMap,
    fs, io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

/// Uses before an unknown word counts as yours.
const USES_TO_KNOW: u32 = 5;

/// Times a fix of a word is taken back before the word counts as yours.
const REVERTS_TO_KNOW: u32 = 2;

/// Times you fix a typo by hand the same way before Typeahead fixes it for you.
const FIXES_TO_KNOW: u32 = 2;

/// Days after which a use counts half as much in the rankings.
const HALF_LIFE_DAYS: f64 = 60.0;

/// How often, and the day it last happened.
#[derive(Clone, Copy, Default)]
struct Count {
    n: u32,
    day: u32,
}

type Table = HashMap<String, Count>;

#[derive(Default)]
pub struct Learned {
    path: Option<PathBuf>,
    /// Every word you write.
    words: Table,
    /// Words the dictionary lacks.
    uses: Table,
    reverts: Table,
    // shortcut: every pair and run ever written is kept; prune rare ones if the file grows past a
    // few MB.
    pairs: Table,
    /// "one two three" runs.
    triples: Table,
    /// "typo fix" to how often you fixed it so.
    fixes: Table,
}

fn today() -> u32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (secs / 86_400) as u32
}

fn bump(table: &mut Table, key: String) {
    let count = table.entry(key).or_default();
    count.n += 1;
    count.day = today();
}

/// A count weighed by how recent it is.
fn weight(count: &Count, today: u32) -> f64 {
    let age = today.saturating_sub(count.day) as f64;
    count.n as f64 * 0.5f64.powf(age / HALF_LIFE_DAYS)
}

/// The keys of `table` that start with `from`, without it, most and most recently used first.
fn ranked(table: &Table, from: &str, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let today = today();
    let mut found: Vec<(&str, f64)> = table
        .iter()
        .filter_map(|(key, count)| Some((key.strip_prefix(from)?, weight(count, today))))
        .filter(|(rest, _)| keep(rest))
        .collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    found.into_iter().map(|(w, _)| w.to_string()).collect()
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
        let now = today();
        for line in text.lines() {
            let mut parts = line.split('\t');
            let (Some(kind), Some(key), Some(Ok(n))) =
                (parts.next(), parts.next(), parts.next().map(str::parse))
            else {
                continue;
            };
            // Files from before days were kept count as used today.
            let day = parts.next().and_then(|d| d.parse().ok()).unwrap_or(now);
            let Some(table) = learned.table(kind) else {
                continue;
            };
            table.insert(key.to_string(), Count { n, day });
        }
        Ok(learned)
    }

    fn table(&mut self, kind: &str) -> Option<&mut Table> {
        Some(match kind {
            "word" => &mut self.words,
            "use" => &mut self.uses,
            "revert" => &mut self.reverts,
            "pair" => &mut self.pairs,
            "triple" => &mut self.triples,
            "fix" => &mut self.fixes,
            _ => return None,
        })
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut text = String::new();
        for (kind, table) in [
            ("word", &self.words),
            ("use", &self.uses),
            ("revert", &self.reverts),
            ("pair", &self.pairs),
            ("triple", &self.triples),
            ("fix", &self.fixes),
        ] {
            for (key, Count { n, day }) in table {
                text.push_str(&format!("{kind}\t{key}\t{n}\t{day}\n"));
            }
        }
        // Write a new file, then swap it in, so a crash never leaves half a file.
        let fresh = path.with_extension("tmp");
        fs::write(&fresh, text)?;
        fs::rename(fresh, path)
    }

    /// A lowercase word that counts as yours.
    pub fn knows(&self, word: &str) -> bool {
        self.uses.get(word).is_some_and(|c| c.n >= USES_TO_KNOW)
            || self
                .reverts
                .get(word)
                .is_some_and(|c| c.n >= REVERTS_TO_KNOW)
    }

    /// The words that count as yours, sorted.
    pub fn mine(&self) -> Vec<String> {
        let mut words: Vec<String> = self
            .uses
            .keys()
            .chain(self.reverts.keys())
            .filter(|w| self.knows(w))
            .cloned()
            .collect();
        words.sort();
        words.dedup();
        words
    }

    /// Make `word` yours now, as if you had used it often.
    pub fn add(&mut self, word: &str) {
        let count = self.uses.entry(word.to_lowercase()).or_default();
        count.n = count.n.max(USES_TO_KNOW);
        count.day = today();
    }

    /// `word` is no longer yours, and no hand fix of it is applied.
    pub fn forget(&mut self, word: &str) {
        let word = word.to_lowercase();
        self.uses.remove(&word);
        self.reverts.remove(&word);
        let typo = format!("{word} ");
        self.fixes.retain(|key, _| !key.starts_with(&typo));
    }

    /// Forget everything learned.
    pub fn clear(&mut self) {
        *self = Self {
            path: self.path.take(),
            ..Self::default()
        };
    }

    /// You took back a fix of `word`.
    pub fn reverted(&mut self, word: &str) {
        bump(&mut self.reverts, word.to_lowercase());
    }

    /// You used a word the dictionary does not know.
    pub fn used(&mut self, word: &str) {
        bump(&mut self.uses, word.to_lowercase());
    }

    /// You finished a line with these lowercase words.
    pub fn wrote(&mut self, words: &[String]) {
        for word in words {
            bump(&mut self.words, word.clone());
        }
        for pair in words.windows(2) {
            bump(&mut self.pairs, pair.join(" "));
        }
        for run in words.windows(3) {
            bump(&mut self.triples, run.join(" "));
        }
    }

    /// How much you use a lowercase `word`, recent use counting more.
    pub fn usage(&self, word: &str) -> f64 {
        self.words.get(word).map_or(0.0, |c| weight(c, today()))
    }

    /// You erased `typo` and wrote `fix` in its place.
    pub fn fixed(&mut self, typo: &str, fix: &str) {
        bump(
            &mut self.fixes,
            format!("{} {}", typo.to_lowercase(), fix.to_lowercase()),
        );
    }

    /// How you fix a lowercase `typo`, once you have fixed it the same way often enough.
    pub fn fix_of(&self, typo: &str) -> Option<&str> {
        let from = format!("{typo} ");
        self.fixes
            .iter()
            .filter(|(_, c)| c.n >= FIXES_TO_KNOW)
            .filter_map(|(pair, c)| Some((pair.strip_prefix(&from)?, c.n)))
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
            .map(|(fix, _)| fix)
    }

    /// Your words that start with `prefix`, most used first.
    pub fn completions(&self, prefix: &str) -> Vec<String> {
        ranked(&self.uses, prefix, |rest| {
            self.knows(&format!("{prefix}{rest}"))
        })
        .into_iter()
        .map(|rest| format!("{prefix}{rest}"))
        .collect()
    }

    /// The words you write after `before` and `word`, most often first: after the same two words,
    /// then after the last one.
    pub fn next_words(&self, before: Option<&str>, word: &str) -> Vec<String> {
        let mut found = before.map_or_else(Vec::new, |before| {
            ranked(&self.triples, &format!("{before} {word} "), |_| true)
        });
        found.extend(ranked(&self.pairs, &format!("{word} "), |_| true));
        found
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
        let words = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        learned.wrote(&words("good morning"));
        learned.wrote(&words("see you soon"));
        learned.wrote(&words("thank you"));
        learned.fixed("ot", "to");
        assert_eq!(learned.fix_of("ot"), None);
        learned.fixed("Ot", "To");
        learned.save().unwrap();

        let mut again = Learned::load(path.clone()).unwrap();
        assert!(again.knows("kolkata") && again.knows("teh"));
        assert_eq!(again.completions("kol"), ["kolkata"]);
        assert_eq!(again.next_words(None, "good"), ["morning"]);
        assert_eq!(again.next_words(Some("see"), "you")[0], "soon");
        assert_eq!(again.fix_of("ot"), Some("to"));
        assert_eq!(again.usage("morning"), 1.0);
        assert_eq!(again.mine(), ["kolkata", "teh"]);
        again.forget("teh");
        again.add("Suhamaiti");
        assert_eq!(again.mine(), ["kolkata", "suhamaiti"]);
        again.clear();
        assert!(again.mine().is_empty());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn ranks_recent_use_above_old() {
        let old = Count { n: 4, day: 100 };
        let new = Count { n: 3, day: 220 };
        assert!(weight(&new, 220) > weight(&old, 220));
    }
}
