//! Words the user has told us are theirs (slang, names, Bengali typed in English): never corrected.
//! One lowercase word per line in `dictionary.txt` beside the database.

use std::{collections::HashSet, fs, io::Write, path::PathBuf};

use crate::Store;

pub struct Dictionary {
    path: PathBuf,
    words: HashSet<String>,
}

impl Dictionary {
    pub fn load() -> Result<Self, String> {
        Ok(Self::at(
            Store::default_path()?.with_file_name("dictionary.txt"),
        ))
    }

    /// Empty when the file does not exist yet.
    pub fn at(path: PathBuf) -> Self {
        let words = fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        Self { path, words }
    }

    pub fn contains(&self, word: &str) -> bool {
        self.words.contains(&word.to_lowercase())
    }

    pub fn words(&self) -> Vec<&str> {
        let mut words: Vec<&str> = self.words.iter().map(String::as_str).collect();
        words.sort_unstable();
        words
    }

    pub fn add(&mut self, word: &str) -> Result<(), String> {
        let word = word.trim().to_lowercase();
        if word.is_empty() || !self.words.insert(word.clone()) {
            return Ok(());
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| e.to_string())?;
        writeln!(file, "{word}").map_err(|e| e.to_string())
    }

    /// Replaces the whole list (used by the settings window).
    pub fn replace(&mut self, words: impl IntoIterator<Item = String>) -> Result<(), String> {
        self.words = words
            .into_iter()
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        let text: String = self.words().iter().map(|w| format!("{w}\n")).collect();
        fs::write(&self.path, text).map_err(|e| e.to_string())
    }
}
