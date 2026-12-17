//! Every colour the app uses, as tokens. Neutral greys with one accent; never pure white or black.

use gpui::{Hsla, Rgba, WindowAppearance, rgb};

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    System,
    Light,
    Dark,
}

impl Mode {
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Follow system",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Rgba,
    pub surface: Rgba,
    pub surface_raised: Rgba,
    pub border_subtle: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub text_faint: Rgba,
    pub accent: Rgba,
    pub accent_soft: Hsla,
    pub danger: Rgba,
}

impl Theme {
    pub fn resolve(mode: Mode, system: WindowAppearance) -> Self {
        let dark = match mode {
            Mode::Dark => true,
            Mode::Light => false,
            Mode::System => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        if dark { Self::dark() } else { Self::light() }
    }

    fn dark() -> Self {
        Self {
            bg: rgb(0x1c1c1e),
            surface: rgb(0x242426),
            surface_raised: rgb(0x2e2e31),
            border_subtle: rgb(0x38383b),
            text: rgb(0xe6e6e8),
            text_muted: rgb(0x9a9a9f),
            text_faint: rgb(0x66666b),
            accent: rgb(0x8ab4f8),
            accent_soft: Hsla::from(rgb(0x8ab4f8)).opacity(0.22),
            danger: rgb(0xf28b82),
        }
    }

    fn light() -> Self {
        Self {
            bg: rgb(0xf6f6f4),
            surface: rgb(0xeeeeec),
            surface_raised: rgb(0xffffff),
            border_subtle: rgb(0xdcdcd8),
            text: rgb(0x242426),
            text_muted: rgb(0x6a6a6f),
            text_faint: rgb(0xa2a2a6),
            accent: rgb(0x2f6fdd),
            accent_soft: Hsla::from(rgb(0x2f6fdd)).opacity(0.16),
            danger: rgb(0xc5372c),
        }
    }
}
