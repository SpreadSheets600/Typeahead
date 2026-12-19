use std::{collections::BTreeMap, fs, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::Store;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Behaviour {
    Careful,
    #[default]
    Balanced,

    Eager,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StripPlace {
    #[default]
    Above,
    Below,
    Bottom,
}

impl Behaviour {
    /// How much better, in nats, a spelling fix must explain the text than what was typed.
    pub fn fix_margin(self) -> f32 {
        match self {
            Behaviour::Careful => 5.0,
            Behaviour::Balanced => 2.5,
            Behaviour::Eager => 1.0,
        }
    }

    pub fn next_word_confidence(self) -> f64 {
        match self {
            Behaviour::Careful => 0.4,
            Behaviour::Balanced => 0.25,
            Behaviour::Eager => 0.12,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,

    pub show_strip: bool,

    pub emoji: bool,

    pub in_fullscreen: bool,

    pub behaviour: Behaviour,

    pub hinglish: bool,
    pub banglish: bool,

    pub strip_place: StripPlace,

    pub suggestions: usize,

    pub min_letters: usize,

    pub complete: bool,

    pub next_word: bool,

    pub autocorrect: bool,

    pub capitalise: bool,

    pub grammar: bool,

    pub shortcuts: BTreeMap<String, String>,

    pub learn: bool,

    pub learn_fixes: bool,

    pub excluded_apps: Vec<String>,

    pub text_size: u32,
    pub dark: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            show_strip: true,
            emoji: true,
            in_fullscreen: false,
            strip_place: StripPlace::Above,
            behaviour: Behaviour::Balanced,
            hinglish: true,
            banglish: true,
            suggestions: 3,
            min_letters: 2,
            complete: false,
            next_word: true,
            autocorrect: true,
            capitalise: true,
            grammar: true,
            shortcuts: BTreeMap::new(),
            learn: true,
            learn_fixes: true,
            excluded_apps: Vec::new(),
            text_size: 16,
            dark: true,
        }
    }
}

impl Settings {
    pub fn path() -> Result<PathBuf, String> {
        let db = Store::default_path()?;
        Ok(db.with_file_name("settings.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .ok()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .unwrap_or_default()
            .clamped()
    }

    pub fn save(&self) -> Result<(), String> {
        let json =
            serde_json::to_string_pretty(&self.clone().clamped()).map_err(|e| e.to_string())?;
        fs::write(Self::path()?, json).map_err(|e| e.to_string())
    }

    fn clamped(mut self) -> Self {
        self.suggestions = self.suggestions.clamp(1, 5);
        self.min_letters = self.min_letters.clamp(1, 4);
        self.text_size = self.text_size.clamp(12, 32);
        for app in &mut self.excluded_apps {
            *app = app.trim().to_lowercase();
        }
        self.excluded_apps.retain(|a| !a.is_empty());
        self.shortcuts = std::mem::take(&mut self.shortcuts)
            .into_iter()
            .map(|(name, text)| (name.trim().to_lowercase(), text.trim().to_string()))
            .filter(|(name, text)| !name.is_empty() && !text.is_empty())
            .collect();
        self
    }

    pub fn shortcut(&self, name: &str) -> Option<&str> {
        self.shortcuts.get(&name.to_lowercase()).map(String::as_str)
    }

    pub fn allows(&self, word: &str) -> bool {
        (self.hinglish || !crate::lang::is_hinglish(word))
            && (self.banglish || !crate::lang::is_banglish(word))
    }

    pub fn is_excluded(&self, process: &str) -> bool {
        self.excluded_apps
            .iter()
            .any(|a| a.eq_ignore_ascii_case(process))
    }
}
