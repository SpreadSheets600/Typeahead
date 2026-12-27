use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Accept,
    Undo,
    Autocomplete,
    Pause,
}

impl Action {
    pub const ALL: [Action; 4] = [
        Action::Accept,
        Action::Undo,
        Action::Autocomplete,
        Action::Pause,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Action::Accept => "accept",
            Action::Undo => "undo",
            Action::Autocomplete => "autocomplete",
            Action::Pause => "pause",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: u16,
}

/// One for each of `Action::ALL`, in that order.
pub type Hotkeys = [Option<Hotkey>; 4];

const NAMED: [(&str, u16); 12] = [
    ("Tab", 0x09),
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
];

const SPACE: u16 = 0x20;
const BEFORE_F1: u16 = 0x6F;

pub fn defaults() -> Hotkeys {
    [
        Hotkey::parse("tab"),
        Hotkey::parse("ctrl+z"),
        Hotkey::parse("ctrl+alt+space"),
        None,
    ]
}

/// The Windows virtual key code.
pub fn key_code(name: &str) -> Option<u16> {
    if let [c] = name.as_bytes()
        && c.is_ascii_alphanumeric()
    {
        return Some(c.to_ascii_uppercase().into());
    }
    let function = name.strip_prefix(['f', 'F']).and_then(|n| n.parse().ok());
    if let Some(n @ 1..=24) = function {
        return Some(BEFORE_F1 + n);
    }
    NAMED
        .iter()
        .find(|(named, _)| named.eq_ignore_ascii_case(name))
        .map(|&(_, code)| code)
}

impl Hotkey {
    pub fn parse(text: &str) -> Option<Self> {
        let mut hotkey = Self {
            ctrl: false,
            alt: false,
            shift: false,
            key: 0,
        };
        for part in text.split('+') {
            match part.trim().to_lowercase().as_str() {
                "ctrl" => hotkey.ctrl = true,
                "alt" => hotkey.alt = true,
                "shift" => hotkey.shift = true,
                name => hotkey.key = key_code(name)?,
            }
        }
        (hotkey.key != 0).then_some(hotkey)
    }

    /// Keys needed for typing stay free. Accept may be a bare Tab or arrow, as it only works while
    /// something is shown.
    pub fn suits(self, action: Action) -> bool {
        let function = (BEFORE_F1 + 1..=BEFORE_F1 + 24).contains(&self.key);
        let named = self.key != SPACE && NAMED.iter().any(|&(_, code)| code == self.key);
        self.ctrl || self.alt || function || (action == Action::Accept && named)
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (held, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if held {
                f.write_str(name)?;
            }
        }
        if let Some((name, _)) = NAMED.iter().find(|&&(_, code)| code == self.key) {
            return f.write_str(name);
        }
        match self.key {
            key @ 0x70.. => write!(f, "F{}", key - BEFORE_F1),
            key => write!(f, "{}", char::from(key as u8)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_the_names_it_shows() {
        for name in [
            "Tab",
            "Ctrl+Z",
            "Ctrl+Alt+Space",
            "Alt+Shift+5",
            "F8",
            "F24",
        ] {
            assert_eq!(Hotkey::parse(name).unwrap().to_string(), name);
        }
        for name in ["", "ctrl", "ctrl+", "f25", "enter", "ctrl+é"] {
            assert_eq!(Hotkey::parse(name), None, "{name}");
        }
    }

    #[test]
    fn leaves_typing_keys_free() {
        let suits = |keys, action| Hotkey::parse(keys).unwrap().suits(action);
        assert!(suits("tab", Action::Accept) && suits("right", Action::Accept));
        assert!(!suits("space", Action::Accept) && !suits("shift+a", Action::Accept));
        assert!(!suits("tab", Action::Pause) && !suits("a", Action::Pause));
        assert!(suits("f8", Action::Pause) && suits("alt+a", Action::Pause));
    }
}
