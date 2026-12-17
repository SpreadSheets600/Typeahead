//! What the app remembers between launches, next to the database as `desktop.json`.

use std::fs;

use engine::Store;
use serde::{Deserialize, Serialize};

use crate::theme::Mode;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StripPlace {
    /// Directly under the line being typed.
    Line,
    /// Fixed at the bottom of the window.
    Pinned,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Completion {
    Strip,
    Ghost,
    Both,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub mode: Mode,
    pub strip: StripPlace,
    pub completion: Completion,
    pub suggestions: usize,
    pub focus: bool,
    pub autocorrect: bool,
    pub highlight_fixes: bool,
    pub learn: bool,
    pub serif: bool,
    pub font_size: f32,
    pub line_chars: f32,
    pub reduce_motion: bool,
    pub welcomed: bool,
    pub window: Option<[f32; 4]>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            mode: Mode::System,
            strip: StripPlace::Line,
            completion: Completion::Both,
            suggestions: 3,
            focus: false,
            autocorrect: true,
            highlight_fixes: true,
            learn: true,
            serif: true,
            font_size: 17.5,
            line_chars: 70.0,
            reduce_motion: false,
            welcomed: false,
            window: None,
        }
    }
}

impl Prefs {
    fn path() -> Option<std::path::PathBuf> {
        Some(Store::default_path().ok()?.with_file_name("desktop.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Self>(&t).ok())
            .unwrap_or_default()
            .clamped()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = fs::write(path, json) {
                    eprintln!("could not save preferences: {e}");
                }
            }
            Err(e) => eprintln!("could not save preferences: {e}"),
        }
    }

    fn clamped(mut self) -> Self {
        self.suggestions = self.suggestions.clamp(1, 5);
        self.font_size = self.font_size.clamp(14.0, 26.0);
        self.line_chars = self.line_chars.clamp(45.0, 95.0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_use_defaults_and_values_are_clamped() {
        let p: Prefs = serde_json::from_str(r#"{"suggestions": 40, "font_size": 3.0}"#).unwrap();
        let p = p.clamped();
        assert_eq!((p.suggestions, p.font_size), (5, 14.0));
        assert!(p.autocorrect && p.serif && !p.welcomed);
    }
}
