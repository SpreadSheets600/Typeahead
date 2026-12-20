use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::Store;

const TRUSTED_AFTER: u32 = 3;
const TRUSTED_ON_ONE_DAY: u32 = 6;
const EXPIRES_AFTER_DAYS: u32 = 30;

/// Unknown words seen in finished lines, waiting to be trusted.
///
/// A slip left in a line must never become a known word, so a new word is only learned once it
/// has been used repeatedly: three times over two days, or six times in one. Words not seen for a
/// month are forgotten.
#[derive(Default)]
pub struct Ledger {
    path: Option<PathBuf>,
    seen: BTreeMap<String, Seen>,
}

#[derive(Clone, Copy)]
struct Seen {
    count: u32,
    days: u32,
    last_day: u32,
}

pub fn today() -> u32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (secs / 86_400) as u32
}

impl Ledger {
    pub fn load() -> Result<Self, String> {
        Ok(Self::at(
            Store::default_path()?.with_file_name("pending.txt"),
        ))
    }

    pub fn at(path: PathBuf) -> Self {
        let seen = fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let word = parts.next()?.to_string();
                let mut number = || parts.next()?.parse().ok();
                Some((
                    word,
                    Seen {
                        count: number()?,
                        days: number()?,
                        last_day: number()?,
                    },
                ))
            })
            .collect();
        Self {
            path: Some(path),
            seen,
        }
    }

    /// Counts one use of `word` on `today` (days since 1970). True once the word is trusted,
    /// which also removes it from the ledger.
    pub fn note(&mut self, word: &str, today: u32) -> bool {
        let word = word.to_lowercase();
        let mut seen = self.seen.get(&word).copied().unwrap_or(Seen {
            count: 0,
            days: 0,
            last_day: 0,
        });
        if seen.last_day != today {
            seen.days += 1;
            seen.last_day = today;
        }
        seen.count += 1;
        let trusted =
            seen.count >= TRUSTED_ON_ONE_DAY || (seen.count >= TRUSTED_AFTER && seen.days >= 2);
        if trusted {
            self.seen.remove(&word);
        } else {
            self.seen.insert(word, seen);
        }
        trusted
    }

    pub fn expire(&mut self, today: u32) {
        self.seen
            .retain(|_, s| today.saturating_sub(s.last_day) <= EXPIRES_AFTER_DAYS);
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let text: String = self
            .seen
            .iter()
            .map(|(w, s)| format!("{w}\t{}\t{}\t{}\n", s.count, s.days, s.last_day))
            .collect();
        fs::write(path, text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_trusted_after_three_uses_over_two_days() {
        let mut ledger = Ledger::default();
        assert!(!ledger.note("kemon", 100));
        assert!(!ledger.note("kemon", 100));
        assert!(!ledger.note("kemon", 100));
        assert!(ledger.note("kemon", 101));
    }

    #[test]
    fn a_word_used_six_times_in_one_day_is_trusted() {
        let mut ledger = Ledger::default();
        let trusted: Vec<bool> = (0..6).map(|_| ledger.note("typeahead", 7)).collect();
        assert_eq!(trusted, [false, false, false, false, false, true]);
    }

    #[test]
    fn a_one_off_slip_is_forgotten() {
        let mut ledger = Ledger::default();
        ledger.note("ettos", 10);
        ledger.expire(10 + EXPIRES_AFTER_DAYS + 1);
        assert!(!ledger.note("ettos", 100));
        assert!(!ledger.note("ettos", 101));
    }
}
