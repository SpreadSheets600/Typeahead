use std::{collections::BTreeMap, fs, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::Store;

const TERMINALS: &[&str] = &[
    "windowsterminal.exe",
    "wt.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "conhost.exe",
    "openconsole.exe",
    "wsl.exe",
    "wslhost.exe",
    "bash.exe",
    "mintty.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "kitty.exe",
    "putty.exe",
];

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

    pub romanised: bool,

    pub strip_place: StripPlace,

    pub suggestions: usize,

    pub complete: bool,

    pub autocorrect: bool,

    pub capitalise: bool,

    pub grammar: bool,

    pub shortcuts: BTreeMap<String, String>,

    pub learn: bool,

    pub excluded_apps: Vec<String>,

    pub text_size: u32,
    pub dark: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            show_strip: false,
            emoji: true,
            in_fullscreen: false,
            strip_place: StripPlace::Above,
            behaviour: Behaviour::Balanced,
            romanised: true,
            suggestions: 3,
            complete: false,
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

    /// Every option below the master switch is ignored while it is off, so no code path can
    /// act on a sub-setting by itself.
    pub fn fixes_spelling(&self) -> bool {
        self.enabled && self.autocorrect
    }

    pub fn fixes_grammar(&self) -> bool {
        self.enabled && self.grammar
    }

    pub fn capitalises(&self) -> bool {
        self.enabled && self.capitalise
    }

    pub fn suggests(&self) -> bool {
        self.enabled && self.show_strip
    }

    pub fn learns(&self) -> bool {
        self.enabled && self.learn
    }

    pub fn shortcut(&self, name: &str) -> Option<&str> {
        self.shortcuts.get(&name.to_lowercase()).map(String::as_str)
    }

    pub fn allows(&self, word: &str) -> bool {
        self.romanised || !crate::lang::is_romanized(word)
    }

    /// Terminals are always left alone: what is typed there is commands, not prose.
    pub fn is_excluded(&self, process: &str) -> bool {
        TERMINALS.iter().any(|t| t.eq_ignore_ascii_case(process))
            || self
                .excluded_apps
                .iter()
                .any(|a| a.eq_ignore_ascii_case(process))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminals_are_always_excluded() {
        let settings = Settings::default();
        assert!(settings.is_excluded("WindowsTerminal.exe"));
        assert!(!settings.is_excluded("notepad.exe"));
    }

    #[test]
    fn the_master_switch_overrides_every_option() {
        let all_on = Settings {
            show_strip: true,
            ..Settings::default()
        };
        assert!(
            all_on.fixes_spelling()
                && all_on.fixes_grammar()
                && all_on.capitalises()
                && all_on.suggests()
                && all_on.learns()
        );
        let off = Settings {
            enabled: false,
            ..all_on
        };
        assert!(
            !off.fixes_spelling()
                && !off.fixes_grammar()
                && !off.capitalises()
                && !off.suggests()
                && !off.learns()
        );
    }
}
