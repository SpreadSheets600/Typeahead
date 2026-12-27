mod pages;

use std::{borrow::Cow, cell::Cell};

use crate::hotkey::{Action, Hotkey, key_code};
use crate::settings::{self, Settings, names};
use engine::Learned;
use gpui::{
    App, AssetSource, Bounds, FocusHandle, Hsla, KeyDownEvent, Keystroke, Rgba, SharedString,
    TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowControlArea, WindowOptions, div,
    prelude::*, px, rgb, size, svg,
};
use gpui_platform::application;

const UI: &str = "Inter";
const MONO: &str = "JetBrains Mono";

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../../assets/icons/", $name, ".svg")))),*
        ];
    };
}

icons!(
    "check",
    "sparkles",
    "book-open",
    "keyboard",
    "settings",
    "x",
    "minus",
    "square",
    "sun-moon"
);

const FONTS: [&[u8]; 2] = [
    include_bytes!("../../assets/Inter.ttf"),
    include_bytes!("../../assets/JetBrainsMono.ttf"),
];

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}

fn icon(name: &str, size_px: f32, color: Rgba) -> impl IntoElement {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(px(size_px))
        .text_color(color)
        .flex_none()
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
    pub danger: Rgba,
}

impl Theme {
    fn of(dark: bool) -> Self {
        if dark {
            Self {
                bg: rgb(0x1c1c1e),
                surface: rgb(0x242426),
                surface_raised: rgb(0x2e2e31),
                border_subtle: rgb(0x38383b),
                text: rgb(0xe6e6e8),
                text_muted: rgb(0x9a9a9f),
                text_faint: rgb(0x66666b),
                accent: rgb(0x8ab4f8),
                danger: rgb(0xf28b82),
            }
        } else {
            Self {
                bg: rgb(0xf6f6f4),
                surface: rgb(0xeeeeec),
                surface_raised: rgb(0xffffff),
                border_subtle: rgb(0xdcdcd8),
                text: rgb(0x242426),
                text_muted: rgb(0x6a6a6f),
                text_faint: rgb(0xa2a2a6),
                accent: rgb(0x2f6fdd),
                danger: rgb(0xc5372c),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Writing,
    Suggestions,
    Learning,
    Shortcuts,
    General,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Search,
    NewWord,
    Apps,
    AllowedApps,
    ShortName,
    ShortText,
}

#[derive(Default)]
pub struct Inputs {
    pub search: String,
    pub new_word: String,
    pub apps: String,
    pub allowed_apps: String,
    pub short_name: String,
    pub short_text: String,
}

impl Inputs {
    pub fn of(&mut self, field: Field) -> &mut String {
        match field {
            Field::Search => &mut self.search,
            Field::NewWord => &mut self.new_word,
            Field::Apps => &mut self.apps,
            Field::AllowedApps => &mut self.allowed_apps,
            Field::ShortName => &mut self.short_name,
            Field::ShortText => &mut self.short_text,
        }
    }
}

pub struct SettingsApp {
    pub settings: Settings,
    pub section: Section,
    pub mode: Mode,
    pub focus: FocusHandle,
    pub field: Option<Field>,
    pub recording: Option<Action>,
    pub inputs: Inputs,
    pub words: Vec<String>,
    pub confirm_clear: bool,
    pub notice: Option<String>,
    pub locked: Cell<bool>,
}

impl SettingsApp {
    pub fn theme(&self, window: &Window) -> Theme {
        Theme::of(match self.mode {
            Mode::Dark => true,
            Mode::Light => false,
            Mode::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        })
    }

    pub fn persist(&mut self, cx: &mut Context<Self>) {
        self.notice = self
            .settings
            .save()
            .err()
            .map(|e| format!("Could not save the settings: {e}"));
        cx.notify();
    }

    fn title_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id: &'static str, name: &'static str, area: Option<WindowControlArea>| {
            let mut b = div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .w(px(36.0))
                .h(px(32.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .hover(|d| d.bg(theme.surface))
                .child(icon(name, 16.0, theme.text_muted));
            if let Some(area) = area {
                b = b.window_control_area(area);
            }
            b
        };
        div()
            .flex()
            .items_center()
            .h(px(40.0))
            .px_2()
            .flex_none()
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .pl_3()
                    .window_control_area(WindowControlArea::Drag)
                    .text_size(px(12.0))
                    .text_color(theme.text_muted)
                    .child("Typeahead settings"),
            )
            .child(
                button("theme", "sun-moon", None).on_click(cx.listener(|this, _, _, cx| {
                    this.mode = match this.mode {
                        Mode::System => Mode::Light,
                        Mode::Light => Mode::Dark,
                        Mode::Dark => Mode::System,
                    };
                    cx.notify();
                })),
            )
            .when(cfg!(windows), |bar| {
                bar.child(button("min", "minus", Some(WindowControlArea::Min)))
                    .child(button("max", "square", Some(WindowControlArea::Max)))
                    .child(button("close", "x", Some(WindowControlArea::Close)))
            })
    }

    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if let Some(action) = self.recording {
            self.record(action, k, cx);
            return;
        }
        let ctrl = k.modifiers.control || k.modifiers.platform;
        if k.key == "escape" {
            self.field = None;
            self.confirm_clear = false;
            cx.notify();
            return;
        }
        let Some(field) = self.field else {
            return;
        };
        match k.key.as_str() {
            "backspace" => {
                self.inputs.of(field).pop();
            }
            "enter" => self.submit(field),
            "tab" => {
                self.field = match field {
                    Field::ShortName => Some(Field::ShortText),
                    Field::ShortText => Some(Field::ShortName),
                    other => Some(other),
                };
            }
            "v" if ctrl => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.inputs
                        .of(field)
                        .push_str(text.lines().next().unwrap_or(""));
                }
            }
            _ if !ctrl => {
                if let Some(ch) = &k.key_char {
                    self.inputs.of(field).push_str(ch);
                }
            }
            _ => return,
        }
        if field == Field::Apps {
            self.settings.excluded_apps = names(&self.inputs.apps);
            self.persist(cx);
        }
        if field == Field::AllowedApps {
            self.settings.allowed_apps = names(&self.inputs.allowed_apps);
            self.persist(cx);
        }
        cx.notify();
    }

    fn record(&mut self, action: Action, keystroke: &Keystroke, cx: &mut Context<Self>) {
        let held = &keystroke.modifiers;
        cx.notify();
        let hotkey = match keystroke.key.as_str() {
            "escape" => {
                self.recording = None;
                self.notice = None;
                return;
            }
            "backspace" => None,
            name => {
                let hotkey = key_code(name)
                    .map(|key| Hotkey {
                        ctrl: held.control,
                        alt: held.alt,
                        shift: held.shift,
                        key,
                    })
                    .filter(|hotkey| !held.platform && hotkey.suits(action));
                if hotkey.is_none() {
                    self.notice = Some(
                        "That key is needed for typing. Add Ctrl or Alt, or use F1 to F24.".into(),
                    );
                    return;
                }
                hotkey
            }
        };
        let used = Action::ALL
            .into_iter()
            .any(|other| other != action && self.settings.keys[other as usize] == hotkey);
        if let Some(hotkey) = hotkey
            && used
        {
            self.notice = Some(format!("{hotkey} is already in use. Choose other keys."));
            return;
        }
        self.recording = None;
        self.settings.keys[action as usize] = hotkey;
        self.persist(cx);
    }

    fn submit(&mut self, field: Field) {
        match field {
            Field::NewWord => {
                let word = std::mem::take(&mut self.inputs.new_word)
                    .trim()
                    .to_lowercase();
                if word.is_empty() || word.contains(char::is_whitespace) {
                    return;
                }
                self.ask("add", &word);
                if let Err(at) = self.words.binary_search(&word) {
                    self.words.insert(at, word);
                }
            }
            Field::ShortName | Field::ShortText => {
                let name = self
                    .inputs
                    .short_name
                    .trim()
                    .trim_start_matches(';')
                    .to_lowercase();
                let text = self.inputs.short_text.trim().to_string();
                if name.is_empty() || name.contains(char::is_whitespace) || text.is_empty() {
                    self.field = Some(if name.is_empty() || name.contains(char::is_whitespace) {
                        Field::ShortName
                    } else {
                        Field::ShortText
                    });
                    return;
                }
                self.settings.shortcuts.insert(name, text);
                self.inputs.short_name.clear();
                self.inputs.short_text.clear();
                self.field = Some(Field::ShortName);
                self.notice = self
                    .settings
                    .save()
                    .err()
                    .map(|e| format!("Could not save the settings: {e}"));
            }
            Field::Search | Field::Apps | Field::AllowedApps => {}
        }
    }

    pub fn ask(&mut self, kind: &str, word: &str) {
        self.notice = Settings::request(kind, word)
            .err()
            .map(|e| format!("Could not pass the change on: {e}"));
    }
}

impl Render for SettingsApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme(window);
        let section = self.section;
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev, _window, cx| this.on_key(ev, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(UI)
            .child(self.title_bar(&theme, cx))
            .child(self.view(&theme, section, cx))
    }
}

fn my_words() -> Vec<String> {
    settings::data_dir()
        .and_then(|dir| Learned::load(dir.join("learned.txt")))
        .map(|learned| learned.mine())
        .unwrap_or_default()
}

pub fn run() {
    let settings = Settings::load();
    application().with_assets(Assets).run(move |cx: &mut App| {
        let fonts = FONTS.iter().map(|f| Cow::Borrowed(*f)).collect();
        if let Err(e) = cx.text_system().add_fonts(fonts) {
            eprintln!("could not load the bundled fonts: {e}");
        }
        let bounds = Bounds::centered(None, size(px(860.), px(620.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Typeahead settings".into()),
                    appears_transparent: cfg!(windows),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(640.), px(420.))),
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    // The keys and the tray menu change settings too.
                    cx.observe_window_activation(window, |this: &mut SettingsApp, window, cx| {
                        if window.is_window_active() {
                            this.settings = Settings::load();
                            cx.notify();
                        }
                    })
                    .detach();
                    SettingsApp {
                        inputs: Inputs {
                            apps: settings.excluded_apps.join(", "),
                            allowed_apps: settings.allowed_apps.join(", "),
                            ..Inputs::default()
                        },
                        settings,
                        section: Section::Writing,
                        mode: Mode::System,
                        focus,
                        field: None,
                        recording: None,
                        words: my_words(),
                        confirm_clear: false,
                        notice: None,
                        locked: Cell::new(false),
                    }
                })
            },
        )
        .detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
