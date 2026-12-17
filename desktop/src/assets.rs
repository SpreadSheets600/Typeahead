//! Icons (Lucide, 1.5 px stroke) and fonts, compiled into the exe.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*
        ];
    };
}

icons!(
    "settings",
    "sun-moon",
    "keyboard",
    "book-open",
    "undo-2",
    "x",
    "search",
    "command",
    "check",
    "minus",
    "square",
    "sparkles"
);

pub const FONTS: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/Literata.ttf"),
    include_bytes!("../assets/fonts/Inter.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono.ttf"),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}
