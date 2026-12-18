use std::{collections::BTreeMap, fs, path::PathBuf};

use crate::Store;

const APPLIED_AT: u32 = 2;

pub struct Corrections {
    path: PathBuf,
    pairs: BTreeMap<String, (String, u32)>,
}

impl Corrections {
    pub fn load() -> Result<Self, String> {
        Ok(Self::at(
            Store::default_path()?.with_file_name("corrections.txt"),
        ))
    }

    pub fn at(path: PathBuf) -> Self {
        let pairs = fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let (typed, meant) = (parts.next()?, parts.next()?);
                let count = parts.next()?.parse().ok()?;
                Some((typed.to_string(), (meant.to_string(), count)))
            })
            .collect();
        Self { path, pairs }
    }

    pub fn get(&self, typed: &str) -> Option<&str> {
        let (meant, count) = self.pairs.get(&typed.to_lowercase())?;
        (*count >= APPLIED_AT).then_some(meant.as_str())
    }

    pub fn learn(&mut self, typed: &str, meant: &str, real_word: bool) -> Result<(), String> {
        let (typed, meant) = (typed.to_lowercase(), meant.to_lowercase());
        let seen = match self.pairs.get(&typed) {
            Some((old, count)) if *old == meant => *count,
            _ => 0,
        };
        let count = if real_word { seen + 1 } else { APPLIED_AT };
        self.pairs.insert(typed, (meant, count));
        self.save()
    }

    pub fn forget(&mut self, typed: &str) -> Result<(), String> {
        if self.pairs.remove(&typed.to_lowercase()).is_none() {
            return Ok(());
        }
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        let text: String = self
            .pairs
            .iter()
            .map(|(typed, (meant, count))| format!("{typed}\t{meant}\t{count}\n"))
            .collect();
        fs::write(&self.path, text).map_err(|e| e.to_string())
    }
}
