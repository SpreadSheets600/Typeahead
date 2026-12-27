use std::{
    collections::HashMap,
    fs, io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

const USES_TO_KNOW: u32 = 5;

const REVERTS_TO_KNOW: u32 = 2;

const FIXES_TO_KNOW: u32 = 2;

const HALF_LIFE_DAYS: f64 = 60.0;

const MOST_EASED: f32 = 0.4;

const HALF_EASED: f32 = 5.0;

#[derive(Clone, Copy, Default)]
struct Count {
    n: u32,
    day: u32,
}

type Table = HashMap<String, Count>;

#[derive(Default)]
pub struct Learned {
    path: Option<PathBuf>,
    words: Table,
    uses: Table,
    reverts: Table,
    undone: Table,
    pairs: Table,
    triples: Table,
    fixes: Table,
    slips: Table,
}

fn today() -> u32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (secs / 86_400) as u32
}

pub fn slip_between(typed: &str, meant: &str) -> Option<String> {
    let (typed, meant): (Vec<char>, Vec<char>) = (typed.chars().collect(), meant.chars().collect());
    let same = |a: &[char], b: &[char]| a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let start = same(&typed, &meant);
    let (typed, meant) = (&typed[start..], &meant[start..]);
    let reversed = |w: &[char]| w.iter().rev().copied().collect::<Vec<_>>();
    let end = same(&reversed(typed), &reversed(meant));
    let (typed, meant) = (&typed[..typed.len() - end], &meant[..meant.len() - end]);
    let one = typed.len() <= 1 && meant.len() <= 1 && typed != meant;
    let swap = typed.len() == 2 && reversed(typed) == meant;
    (one || swap).then(|| {
        let (typed, meant) = (String::from_iter(typed), String::from_iter(meant));
        format!("{typed}>{meant}")
    })
}

fn bump(table: &mut Table, key: String) {
    let count = table.entry(key).or_default();
    count.n += 1;
    count.day = today();
}

fn weight(count: &Count, today: u32) -> f64 {
    let age = today.saturating_sub(count.day) as f64;
    count.n as f64 * 0.5f64.powf(age / HALF_LIFE_DAYS)
}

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
            "undo" => &mut self.undone,
            "pair" => &mut self.pairs,
            "triple" => &mut self.triples,
            "fix" => &mut self.fixes,
            "slip" => &mut self.slips,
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
            ("undo", &self.undone),
            ("pair", &self.pairs),
            ("triple", &self.triples),
            ("fix", &self.fixes),
            ("slip", &self.slips),
        ] {
            for (key, Count { n, day }) in table {
                text.push_str(&format!("{kind}\t{key}\t{n}\t{day}\n"));
            }
        }
        let fresh = path.with_extension("tmp");
        fs::write(&fresh, text)?;
        fs::rename(fresh, path)
    }

    pub fn knows(&self, word: &str) -> bool {
        self.undone.contains_key(word)
            || self.uses.get(word).is_some_and(|c| c.n >= USES_TO_KNOW)
            || self
                .reverts
                .get(word)
                .is_some_and(|c| c.n >= REVERTS_TO_KNOW)
    }

    pub fn mine(&self) -> Vec<String> {
        let mut words: Vec<String> = self
            .uses
            .keys()
            .chain(self.reverts.keys())
            .chain(self.undone.keys())
            .filter(|w| self.knows(w))
            .cloned()
            .collect();
        words.sort();
        words.dedup();
        words
    }

    pub fn add(&mut self, word: &str) {
        let count = self.uses.entry(word.to_lowercase()).or_default();
        count.n = count.n.max(USES_TO_KNOW);
        count.day = today();
    }

    pub fn forget(&mut self, word: &str) {
        let word = word.to_lowercase();
        self.uses.remove(&word);
        self.reverts.remove(&word);
        self.undone.remove(&word);
        let typo = format!("{word} ");
        self.fixes.retain(|key, _| !key.starts_with(&typo));
    }

    pub fn clear(&mut self) {
        *self = Self {
            path: self.path.take(),
            ..Self::default()
        };
    }

    pub fn reverted(&mut self, word: &str) {
        bump(&mut self.reverts, word.to_lowercase());
    }

    pub fn undone(&mut self, word: &str) {
        bump(&mut self.undone, word.to_lowercase());
    }

    pub fn used(&mut self, word: &str) {
        bump(&mut self.uses, word.to_lowercase());
    }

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

    pub fn usage(&self, word: &str) -> f64 {
        self.words.get(word).map_or(0.0, |c| weight(c, today()))
    }

    pub fn fixed(&mut self, typo: &str, fix: &str) {
        self.undone.remove(&typo.to_lowercase());
        bump(
            &mut self.fixes,
            format!("{} {}", typo.to_lowercase(), fix.to_lowercase()),
        );
    }

    pub fn accepted(&mut self, typo: &str, fix: &str) {
        for _ in 0..FIXES_TO_KNOW {
            self.fixed(typo, fix);
        }
    }

    pub fn slipped(&mut self, typed: &str, meant: &str) {
        if let Some(slip) = slip_between(typed, meant) {
            bump(&mut self.slips, slip);
        }
    }

    pub fn habits(&self) -> HashMap<String, f32> {
        let today = today();
        self.slips
            .iter()
            .map(|(slip, count)| {
                let seen = weight(count, today) as f32;
                (slip.clone(), MOST_EASED * seen / (seen + HALF_EASED))
            })
            .collect()
    }

    pub fn fix_of(&self, typo: &str) -> Option<&str> {
        let from = format!("{typo} ");
        self.fixes
            .iter()
            .filter(|(_, c)| c.n >= FIXES_TO_KNOW)
            .filter_map(|(pair, c)| Some((pair.strip_prefix(&from)?, c.n)))
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
            .map(|(fix, _)| fix)
    }

    pub fn completions(&self, prefix: &str) -> Vec<String> {
        ranked(&self.uses, prefix, |rest| {
            self.knows(&format!("{prefix}{rest}"))
        })
        .into_iter()
        .map(|rest| format!("{prefix}{rest}"))
        .collect()
    }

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
    fn names_a_single_slip() {
        for (typed, meant, slip) in [
            ("brom", "from", Some("b>f")),
            ("hous", "house", Some(">e")),
            ("helllo", "hello", Some("l>")),
            ("teh", "the", Some("eh>he")),
            ("cat", "dog", None),
            ("the", "the", None),
        ] {
            assert_eq!(slip_between(typed, meant).as_deref(), slip, "{typed}");
        }
    }

    #[test]
    fn eases_a_slip_more_the_more_it_is_made() {
        let mut learned = Learned::default();
        learned.slipped("brom", "from");
        let once = learned.habits()["b>f"];
        for _ in 0..20 {
            learned.slipped("bor", "for");
        }
        let often = learned.habits()["b>f"];
        assert!(0.0 < once && once < often && often < MOST_EASED);
    }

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
