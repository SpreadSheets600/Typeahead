//! The settings, a plain text file of `name = value` lines that Settings... opens in Notepad.
use std::{env, fs, io, path::PathBuf};

/// Apps that are always left alone: commands typed there are not prose.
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StripPlace {
    Above,
    Below,
    Bottom,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    pub spelling: bool,
    pub grammar: bool,
    pub learn: bool,
    pub show_strip: bool,
    pub suggestions: usize,
    pub strip_place: StripPlace,
    pub text_size: u32,
    pub dark: bool,
    pub in_fullscreen: bool,
    pub excluded_apps: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            spelling: true,
            grammar: true,
            learn: true,
            show_strip: true,
            suggestions: 3,
            strip_place: StripPlace::Above,
            text_size: 16,
            dark: true,
            in_fullscreen: false,
            excluded_apps: Vec::new(),
        }
    }
}

/// `%LOCALAPPDATA%\Typeahead`, created if missing.
pub fn data_dir() -> io::Result<PathBuf> {
    let base =
        env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
    let dir = PathBuf::from(base).join("Typeahead");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn flag(value: &str) -> bool {
    matches!(value, "true" | "on" | "yes" | "1")
}

impl Settings {
    pub fn path() -> io::Result<PathBuf> {
        Ok(data_dir()?.join("settings.txt"))
    }

    /// The saved settings; anything missing or unreadable keeps its default.
    pub fn load() -> Self {
        Self::path()
            .and_then(fs::read_to_string)
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let (name, value) = (name.trim(), value.trim().to_lowercase());
            match name {
                "enabled" => s.enabled = flag(&value),
                "spelling" => s.spelling = flag(&value),
                "grammar" => s.grammar = flag(&value),
                "learn" => s.learn = flag(&value),
                "show_suggestions" => s.show_strip = flag(&value),
                "suggestions" => s.suggestions = value.parse().unwrap_or(3usize).clamp(1, 5),
                "strip_place" => {
                    s.strip_place = match value.as_str() {
                        "below" => StripPlace::Below,
                        "bottom" => StripPlace::Bottom,
                        _ => StripPlace::Above,
                    }
                }
                "text_size" => s.text_size = value.parse().unwrap_or(16u32).clamp(12, 32),
                "dark" => s.dark = flag(&value),
                "in_fullscreen" => s.in_fullscreen = flag(&value),
                "excluded_apps" => {
                    s.excluded_apps = value
                        .split(',')
                        .map(|a| a.trim().to_string())
                        .filter(|a| !a.is_empty())
                        .collect()
                }
                _ => {}
            }
        }
        s
    }

    fn render(&self) -> String {
        let place = match self.strip_place {
            StripPlace::Above => "above",
            StripPlace::Below => "below",
            StripPlace::Bottom => "bottom",
        };
        format!(
            "# Typeahead settings. Save this file and they apply within a second.\n\
             # Master switch: while off, nothing else runs.\n\
             enabled = {}\n\
             spelling = {}\n\
             grammar = {}\n\
             # Learn your words and phrases from finished lines.\n\
             learn = {}\n\
             show_suggestions = {}\n\
             # How many suggestions, 1 to 5.\n\
             suggestions = {}\n\
             # above, below or bottom (of the screen).\n\
             strip_place = {place}\n\
             text_size = {}\n\
             dark = {}\n\
             in_fullscreen = {}\n\
             # Programs to leave alone, comma separated, like notepad.exe, code.exe\n\
             excluded_apps = {}\n",
            self.enabled,
            self.spelling,
            self.grammar,
            self.learn,
            self.show_strip,
            self.suggestions,
            self.text_size,
            self.dark,
            self.in_fullscreen,
            self.excluded_apps.join(", "),
        )
    }

    pub fn save(&self) -> io::Result<()> {
        fs::write(Self::path()?, self.render())
    }

    pub fn is_excluded(&self, process: &str) -> bool {
        TERMINALS.contains(&process) || self.excluded_apps.iter().any(|a| a == process)
    }

    pub fn suggests(&self) -> bool {
        self.enabled && self.show_strip
    }

    pub fn learns(&self) -> bool {
        self.enabled && self.learn
    }
}

/// Opens the settings file in Notepad, writing the defaults first if there is none.
pub fn open() -> io::Result<()> {
    let path = Settings::path()?;
    if !path.exists() {
        Settings::default().save()?;
    }
    std::process::Command::new("notepad.exe")
        .arg(path)
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_what_it_writes() {
        let settings = Settings {
            grammar: false,
            suggestions: 5,
            strip_place: StripPlace::Bottom,
            excluded_apps: vec!["code.exe".into(), "notepad.exe".into()],
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&settings.render()), settings);
        assert!(settings.is_excluded("cmd.exe") && settings.is_excluded("code.exe"));
    }
}
