use std::{collections::BTreeMap, env, fs, io, path::PathBuf};

use engine::Care;

use crate::hotkey::{self, Action, Hotkey, Hotkeys};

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
    "conemu.exe",
    "conemu64.exe",
    "tabby.exe",
    "hyper.exe",
    "warp.exe",
    "rio.exe",
    "termius.exe",
    "mobaxterm.exe",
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
    pub text_boxes_only: bool,
    pub allowed_apps: Vec<String>,
    pub care: Care,
    pub keys: Hotkeys,
    pub shortcuts: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            spelling: true,
            grammar: true,
            learn: true,
            show_strip: false,
            suggestions: 3,
            strip_place: StripPlace::Above,
            text_size: 16,
            dark: true,
            in_fullscreen: false,
            excluded_apps: Vec::new(),
            text_boxes_only: true,
            allowed_apps: Vec::new(),
            care: Care::Balanced,
            keys: hotkey::defaults(),
            shortcuts: BTreeMap::new(),
        }
    }
}

pub fn data_dir() -> io::Result<PathBuf> {
    let base =
        env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
    let dir = PathBuf::from(base).join("Typeahead");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn names(list: &str) -> Vec<String> {
    list.split(',')
        .map(|name| name.trim().to_lowercase())
        .filter(|name| !name.is_empty())
        .collect()
}

fn flag(value: &str) -> bool {
    matches!(value, "true" | "on" | "yes" | "1")
}

impl Settings {
    pub fn path() -> io::Result<PathBuf> {
        Ok(data_dir()?.join("settings.txt"))
    }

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
            let (name, text) = (name.trim(), value.trim());
            let value = text.to_lowercase();
            if let Some(short) = name.strip_prefix("shortcut.") {
                s.shortcuts.insert(short.to_lowercase(), text.to_string());
                continue;
            }
            if let Some(action) = Action::ALL
                .into_iter()
                .find(|a| name.strip_prefix("key.") == Some(a.name()))
            {
                let hotkey = Hotkey::parse(&value).filter(|h| h.suits(action));
                if hotkey.is_some() || value == "none" {
                    s.keys[action as usize] = hotkey;
                }
                continue;
            }
            match name {
                "enabled" => s.enabled = flag(&value),
                "spelling" => s.spelling = flag(&value),
                "grammar" => s.grammar = flag(&value),
                "learn" => s.learn = flag(&value),
                "autocomplete" => s.show_strip = flag(&value),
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
                "care" => {
                    s.care = match value.as_str() {
                        "careful" => Care::Careful,
                        "eager" => Care::Eager,
                        _ => Care::Balanced,
                    }
                }
                "excluded_apps" => s.excluded_apps = names(&value),
                "text_boxes_only" => s.text_boxes_only = flag(&value),
                "allowed_apps" => s.allowed_apps = names(&value),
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
        let care = match self.care {
            Care::Careful => "careful",
            Care::Balanced => "balanced",
            Care::Eager => "eager",
        };
        let keys: String = Action::ALL
            .into_iter()
            .map(|action| {
                let hotkey = self.keys[action as usize].map_or("none".into(), |h| h.to_string());
                format!("key.{} = {hotkey}\n", action.name())
            })
            .collect();
        let shortcuts: String = self
            .shortcuts
            .iter()
            .map(|(name, text)| format!("shortcut.{name} = {text}\n"))
            .collect();
        format!(
            "# Typeahead settings. Save this file and they apply within a second.\n\
             # Master switch: while off, nothing else runs.\n\
             enabled = {}\n\
             spelling = {}\n\
             grammar = {}\n\
             # careful (only typos), balanced or eager (also real words that fit less clearly).\n\
             care = {care}\n\
             # Learn your words and phrases from finished lines.\n\
             learn = {}\n\
             # Offer words while you type.\n\
             autocomplete = {}\n\
             # How many suggestions, 1 to 5.\n\
             suggestions = {}\n\
             # above, below or bottom (of the screen).\n\
             strip_place = {place}\n\
             text_size = {}\n\
             dark = {}\n\
             in_fullscreen = {}\n\
             # Programs to leave alone, comma separated, like notepad.exe, code.exe\n\
             excluded_apps = {}\n\
             # Stay off where the program does not show a text box.\n\
             text_boxes_only = {}\n\
             # Programs to work in even so, comma separated.\n\
             allowed_apps = {}\n\
             # Keys, like Tab, F8 or Ctrl+Alt+Space, or none.\n\
             {keys}\
             # Text shortcuts: ;name and a space becomes the text.\n\
             {shortcuts}",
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
            self.text_boxes_only,
            self.allowed_apps.join(", "),
        )
    }

    pub fn save(&self) -> io::Result<()> {
        fs::write(Self::path()?, self.render())
    }

    pub fn requests_path() -> io::Result<PathBuf> {
        Ok(data_dir()?.join("requests.txt"))
    }

    pub fn request(kind: &str, word: &str) -> io::Result<()> {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(Self::requests_path()?)?;
        writeln!(file, "{kind}\t{word}")
    }

    pub fn is_excluded(&self, process: &str) -> bool {
        process == "typeahead.exe"
            || TERMINALS.contains(&process)
            || self.excluded_apps.iter().any(|a| a == process)
    }

    pub fn works_without_a_text_box(&self, process: &str) -> bool {
        !self.text_boxes_only || self.allowed_apps.iter().any(|a| a == process)
    }

    pub fn suggests(&self) -> bool {
        self.enabled && self.show_strip
    }

    /// What puts the shown text in: the key, or a click when there is none.
    pub fn accept_label(&self) -> String {
        self.keys[Action::Accept as usize].map_or("Click".into(), |h| h.to_string())
    }

    pub fn learns(&self) -> bool {
        self.enabled && self.learn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_what_it_writes() {
        let settings = Settings {
            grammar: false,
            show_strip: true,
            suggestions: 5,
            strip_place: StripPlace::Bottom,
            excluded_apps: vec!["code.exe".into(), "notepad.exe".into()],
            text_boxes_only: true,
            allowed_apps: vec!["soffice.bin".into()],
            care: Care::Eager,
            keys: [Hotkey::parse("ctrl+right"), None, None, Hotkey::parse("f8")],
            shortcuts: BTreeMap::from([("name".into(), "Suhamaiti Das".into())]),
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&settings.render()), settings);
        assert!(settings.is_excluded("cmd.exe") && settings.is_excluded("code.exe"));
        assert!(settings.works_without_a_text_box("soffice.bin"));
        assert!(!settings.works_without_a_text_box("game.exe"));
        assert_eq!(
            Settings::parse("key.pause = a\nkey.accept = ?").keys,
            hotkey::defaults()
        );
    }
}
