//! User settings shared by the tray app and its settings window, stored as JSON next to the database.

use std::{collections::BTreeMap, fs, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::Store;

/// How much it changes and offers on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Behaviour {
    /// Only fixes slips it knows by heart and offers a next word only when sure.
    Careful,
    #[default]
    Balanced,
    /// Also fixes any word one clear edit away and offers the next word readily.
    Eager,
}

impl Behaviour {
    /// How sure the best next word must be before it is offered after a space.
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
    /// Draw the suggestion strip. Off, Tab and Ctrl+digit still take the (unseen) suggestions and autocorrect keeps working.
    pub show_strip: bool,
    /// Show the best suggestion as faint text after the caret. Works alone or together with the strip; Tab takes it either way.
    pub ghost: bool,
    /// Offer an emoji for words like lol and love.
    pub emoji: bool,
    /// Keep suggesting while a game, video or presentation owns the screen. Off, the app stays quiet there.
    pub in_fullscreen: bool,
    /// How much it fixes and offers on its own.
    pub behaviour: Behaviour,
    /// Suggest and fix to Hinglish and Banglish words (Hindi and Bengali in English letters). English always comes first.
    pub hinglish: bool,
    pub banglish: bool,
    /// Font height of the ghost text in pixels.
    pub ghost_size: u32,
    /// How solid the ghost text is, in percent.
    pub ghost_opacity: u32,
    /// How many suggestions the strip shows.
    pub suggestions: usize,
    /// Typed letters before a word is completed.
    pub min_letters: usize,
    /// Offer the likely next word after a space.
    pub next_word: bool,
    /// Fix clear typos (and missing apostrophes) when you finish a word.
    pub autocorrect: bool,
    /// Capitalise the first word of a sentence.
    pub capitalise: bool,
    /// Fix clear grammar slips: a/an, you're, it's, doubled words, "could of".
    pub grammar: bool,
    /// Text inserted by typing `;` and a name, then a space: `;email ` becomes your email address.
    pub shortcuts: BTreeMap<String, String>,
    /// Learn from what you type (never in password fields).
    pub learn: bool,
    /// Process names (e.g. `keepass.exe`) where nothing is read, suggested or learned.
    pub excluded_apps: Vec<String>,
    /// Font height of the strip in pixels.
    pub text_size: u32,
    pub dark: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            show_strip: true,
            ghost: false,
            ghost_opacity: 80,
            emoji: true,
            in_fullscreen: false,
            ghost_size: 16,
            behaviour: Behaviour::Balanced,
            hinglish: true,
            banglish: true,
            suggestions: 3,
            min_letters: 2,
            next_word: true,
            autocorrect: true,
            capitalise: true,
            grammar: true,
            shortcuts: BTreeMap::new(),
            learn: true,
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

    /// The saved settings, or the defaults when the file is missing or unreadable.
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

    /// Keeps hand-edited values in a range the UI can handle.
    fn clamped(mut self) -> Self {
        self.suggestions = self.suggestions.clamp(1, 5);
        self.min_letters = self.min_letters.clamp(1, 4);
        self.text_size = self.text_size.clamp(12, 32);
        self.ghost_opacity = self.ghost_opacity.clamp(20, 100);
        self.ghost_size = self.ghost_size.clamp(12, 32);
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

    /// The text for `;name`, if you set one.
    pub fn shortcut(&self, name: &str) -> Option<&str> {
        self.shortcuts.get(&name.to_lowercase()).map(String::as_str)
    }

    /// False for a Hinglish or Banglish word when that language is switched off.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"suggestions": 4}"#).unwrap();
        assert_eq!(s.suggestions, 4);
        assert!(s.enabled && s.show_strip && s.learn && s.next_word);
    }

    #[test]
    fn hand_edited_values_are_clamped_and_cleaned() {
        let s: Settings = serde_json::from_str(
            r#"{"suggestions": 99, "min_letters": 0, "text_size": 1, "excluded_apps": [" KeePass.exe ", ""]}"#,
        )
        .unwrap();
        let s = s.clamped();
        assert_eq!((s.suggestions, s.min_letters, s.text_size), (5, 1, 12));
        assert!(s.is_excluded("keepass.exe") && s.excluded_apps.len() == 1);
    }
}
