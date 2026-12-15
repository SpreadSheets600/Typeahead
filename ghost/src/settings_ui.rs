//! The settings window (`typeahead.exe --settings`). It only edits settings.json; the tray app picks changes up within a second.

use std::{
    cell::Cell, cell::RefCell, os::windows::process::CommandExt, process::Command, rc::Rc,
    sync::Arc,
};

use engine::{Store, dictionary::Dictionary, settings::Settings as Prefs};
use gpui_kit::{
    component::{
        ActiveTheme, IconName, Theme,
        setting::{
            NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings,
        },
    },
    *,
};

const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
const TIPS: [(&str, &str); 5] = [
    ("Tab", "take the first suggestion"),
    ("Ctrl+1 to Ctrl+5", "take another one"),
    ("Click", "pick any suggestion on the strip"),
    ("Backspace", "right after a fix: undo it and keep your word"),
    (";email then space", "insert a shortcut"),
];

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type Shared = Rc<RefCell<Prefs>>;

/// `reg.exe` is enough for one value and keeps the registry API out of this program.
fn reg(args: &[&str]) -> bool {
    Command::new("reg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn starts_with_windows() -> bool {
    reg(&["query", RUN_KEY, "/v", "Typeahead"])
}

fn set_start_with_windows(on: bool) -> bool {
    if !on {
        return reg(&["delete", RUN_KEY, "/v", "Typeahead", "/f"]);
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let value = format!("\"{}\"", exe.display());
    reg(&[
        "add",
        RUN_KEY,
        "/v",
        "Typeahead",
        "/t",
        "REG_SZ",
        "/d",
        &value,
        "/f",
    ])
}

fn save(prefs: &Shared) {
    if let Err(e) = prefs.borrow().save() {
        eprintln!("could not save settings: {e}");
    }
}

fn switch(
    prefs: &Shared,
    get: fn(&Prefs) -> bool,
    set: fn(&mut Prefs, bool),
) -> SettingField<bool> {
    let (read, write) = (prefs.clone(), prefs.clone());
    SettingField::switch(
        move |_| get(&read.borrow()),
        move |on, _| {
            set(&mut write.borrow_mut(), on);
            save(&write);
        },
    )
}

fn number(
    prefs: &Shared,
    range: (f64, f64),
    get: fn(&Prefs) -> f64,
    set: fn(&mut Prefs, f64),
) -> SettingField<f64> {
    let (read, write) = (prefs.clone(), prefs.clone());
    let options = NumberFieldOptions {
        min: range.0,
        max: range.1,
        step: 1.0,
    };
    SettingField::number_input(
        options,
        move |_| get(&read.borrow()),
        move |value, _| {
            set(&mut write.borrow_mut(), value);
            save(&write);
        },
    )
}

/// A field for one shortcut; clearing it removes the shortcut.
fn shortcut(prefs: &Shared, name: &'static str) -> SettingField<SharedString> {
    let (read, write) = (prefs.clone(), prefs.clone());
    SettingField::input(
        move |_| {
            read.borrow()
                .shortcut(name)
                .unwrap_or_default()
                .to_string()
                .into()
        },
        move |text: SharedString, _| {
            let text = text.trim().to_string();
            {
                let mut prefs = write.borrow_mut();
                if text.is_empty() {
                    prefs.shortcuts.remove(name);
                } else {
                    prefs.shortcuts.insert(name.to_string(), text);
                }
            }
            save(&write);
        },
    )
}

/// Shortcuts that have their own field; the rest are edited as `name = text | name = text`.
const NAMED_SHORTCUTS: [(&str, &str); 4] = [
    ("email", "Email"),
    ("phone", "Phone"),
    ("name", "Name"),
    ("address", "Address"),
];

/// A labelled number on the overview page.
fn stat(value: usize, label: &'static str, cx: &App) -> impl IntoElement {
    div()
        .flex_1()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child(value.to_string()),
        )
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
}

struct SettingsView {
    prefs: Shared,
    icon: Arc<Image>,
    learned: usize,
    dictionary: Rc<RefCell<Dictionary>>,
    startup: Rc<Cell<bool>>,
}

impl SettingsView {
    fn overview(&self) -> SettingPage {
        let icon = self.icon.clone();
        let (prefs, dictionary, learned) =
            (self.prefs.clone(), self.dictionary.clone(), self.learned);
        let hero = SettingItem::render(move |_, _, cx| {
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(img(icon.clone()).size(px(72.0)).rounded(px(16.0)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Typeahead"),
                        )
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child("Suggestions and autocorrect in every app, learned from how you write. Nothing leaves your computer."),
                        ),
                )
        });
        let stats = SettingItem::render(move |_, _, cx| {
            div()
                .flex()
                .gap_3()
                .child(stat(learned, "words learned from you", cx))
                .child(stat(
                    dictionary.borrow().words().len(),
                    "in your dictionary",
                    cx,
                ))
                .child(stat(prefs.borrow().shortcuts.len(), "shortcuts", cx))
        });
        let tips = SettingItem::render(|_, _, cx| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(TIPS.map(|(keys, what)| {
                    div()
                        .flex()
                        .gap_3()
                        .child(
                            div()
                                .w(px(150.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(keys),
                        )
                        .child(div().text_color(cx.theme().muted_foreground).child(what))
                }))
        });
        SettingPage::new("Overview")
            .icon(IconName::LayoutDashboard)
            .group(SettingGroup::new().item(hero).item(stats))
            .group(SettingGroup::new().title("How to use it").item(tips))
    }

    fn general(&self) -> SettingPage {
        let startup = self.startup.clone();
        let startup_set = self.startup.clone();
        SettingPage::new("General")
            .icon(IconName::Settings)
            .group(
                SettingGroup::new()
                    .title("Typeahead")
                    .item(
                        SettingItem::new(
                            "Suggest while I type",
                            switch(&self.prefs, |p| p.enabled, |p, v| p.enabled = v),
                        )
                        .description("Turn all suggestions on or off."),
                    )
                    .item(SettingItem::new(
                        "Start with Windows",
                        SettingField::switch(
                            move |_| startup.get(),
                            move |on, _| {
                                if set_start_with_windows(on) {
                                    startup_set.set(on);
                                }
                            },
                        ),
                    )),
            )
            .group(
                SettingGroup::new()
                    .title("Look")
                    .item(SettingItem::new(
                        "Text size",
                        number(
                            &self.prefs,
                            (12.0, 32.0),
                            |p| f64::from(p.text_size),
                            |p, v| p.text_size = v as u32,
                        ),
                    ))
                    .item(SettingItem::new(
                        "Dark suggestion strip",
                        switch(&self.prefs, |p| p.dark, |p, v| p.dark = v),
                    )),
            )
    }

    fn suggestions(&self) -> SettingPage {
        SettingPage::new("Suggestions")
            .icon(IconName::WholeWord)
            .group(
                SettingGroup::new()
                    .title("What to suggest")
                    .item(
                        SettingItem::new(
                            "Suggestions shown",
                            number(
                                &self.prefs,
                                (1.0, 5.0),
                                |p| p.suggestions as f64,
                                |p, v| p.suggestions = v as usize,
                            ),
                        )
                        .description(
                            "Tab takes the first, Ctrl+1 to Ctrl+5 the others, or click one.",
                        ),
                    )
                    .item(SettingItem::new(
                        "Letters before completing a word",
                        number(
                            &self.prefs,
                            (1.0, 4.0),
                            |p| p.min_letters as f64,
                            |p, v| p.min_letters = v as usize,
                        ),
                    ))
                    .item(SettingItem::new(
                        "Suggest the next word after a space",
                        switch(&self.prefs, |p| p.next_word, |p, v| p.next_word = v),
                    )),
            )
    }

    fn autocorrect(&self) -> SettingPage {
        let (read, write) = (self.dictionary.clone(), self.dictionary.clone());
        SettingPage::new("Autocorrect")
            .icon(IconName::CaseSensitive)
            .group(
                SettingGroup::new()
                    .title("Corrections")
                    .item(
                        SettingItem::new(
                            "Fix typos when I finish a word",
                            switch(&self.prefs, |p| p.autocorrect, |p, v| p.autocorrect = v),
                        )
                        .description(
                            "Only clear slips like cna and dont. Backspace right after a fix undoes it and the word is never fixed again.",
                        ),
                    ),
            )
            .group(
                SettingGroup::new().title("My words").item(
                    SettingItem::new(
                        "Never change these words",
                        SettingField::input(
                            move |_| read.borrow().words().join(", ").into(),
                            move |text: SharedString, _| {
                                let words = text.split(',').map(str::to_string);
                                if let Err(e) = write.borrow_mut().replace(words) {
                                    eprintln!("could not save the dictionary: {e}");
                                }
                            },
                        ),
                    )
                    .description("Slang, names or Bengali written in English, separated by commas. Words you undo are added here."),
                ),
            )
    }

    fn shortcuts(&self) -> SettingPage {
        let mut named = SettingGroup::new()
            .title("Type ; and a name, then a space")
            .description("For example ;email becomes your email address.");
        for (name, label) in NAMED_SHORTCUTS {
            named = named.item(
                SettingItem::new(label, shortcut(&self.prefs, name))
                    .description(format!(";{name}")),
            );
        }
        let (read, write) = (self.prefs.clone(), self.prefs.clone());
        let more = SettingItem::new(
            "More shortcuts",
            SettingField::input(
                move |_| {
                    let prefs = read.borrow();
                    let custom: Vec<String> = prefs
                        .shortcuts
                        .iter()
                        .filter(|(name, _)| NAMED_SHORTCUTS.iter().all(|(n, _)| n != name))
                        .map(|(name, text)| format!("{name} = {text}"))
                        .collect();
                    custom.join(" | ").into()
                },
                move |text: SharedString, _| {
                    {
                        let mut prefs = write.borrow_mut();
                        prefs
                            .shortcuts
                            .retain(|name, _| NAMED_SHORTCUTS.iter().any(|(n, _)| n == name));
                        for entry in text.split('|') {
                            if let Some((name, value)) = entry.split_once('=') {
                                prefs
                                    .shortcuts
                                    .insert(name.trim().to_lowercase(), value.trim().to_string());
                            }
                        }
                    }
                    save(&write);
                },
            ),
        )
        .description("name = text, separated by |   e.g.  ty = Thank you! | sig = Best regards");
        SettingPage::new("Shortcuts")
            .icon(IconName::Replace)
            .group(named)
            .group(SettingGroup::new().title("Your own").item(more))
    }

    fn privacy(&self) -> SettingPage {
        let (read, write) = (self.prefs.clone(), self.prefs.clone());
        SettingPage::new("Privacy").icon(IconName::EyeOff).group(
            SettingGroup::new()
                .title("Learning")
                .item(
                    SettingItem::new(
                        "Learn from what I type",
                        switch(&self.prefs, |p| p.learn, |p, v| p.learn = v),
                    )
                    .description("Password fields are never read or learned."),
                )
                .item(
                    SettingItem::new(
                        "Leave these programs alone",
                        SettingField::input(
                            move |_| read.borrow().excluded_apps.join(", ").into(),
                            move |text: SharedString, _| {
                                write.borrow_mut().excluded_apps =
                                    text.split(',').map(str::to_string).collect();
                                save(&write);
                            },
                        ),
                    )
                    .description(
                        "Program names separated by commas, for example keepass.exe, bank.exe",
                    ),
                ),
        )
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Settings::new("typeahead-settings")
            .searchable(false)
            .sidebar_width(px(210.0))
            .page(self.overview())
            .page(self.general())
            .page(self.suggestions())
            .page(self.autocorrect())
            .page(self.shortcuts())
            .page(self.privacy())
    }
}

/// The quiet.md palette: warm near-black text, pale grey-green surfaces and one green accent.
/// Dark mode keeps the stock surfaces and only takes the accent and rounding.
fn quiet_theme(cx: &mut App) {
    let color = |hex: u32| -> Hsla { rgb(hex).into() };
    Theme::update(cx, |theme| {
        let c = &mut theme.colors;
        c.primary = color(0x2f7d4f);
        c.primary_hover = color(0x23663d);
        c.primary_active = color(0x23663d);
        c.primary_foreground = color(0xffffff);
        c.ring = color(0x2f7d4f);
        if !theme.mode.is_dark() {
            let c = &mut theme.colors;
            c.background = color(0xf3f3f2);
            c.foreground = color(0x1d211f);
            c.muted_foreground = color(0x4a514d);
            c.border = color(0xdfe6e2);
            c.input = color(0xdfe6e2);
            c.group_box = color(0xffffff);
            c.sidebar = color(0xeef0ee);
            c.sidebar_border = color(0xdfe6e2);
            c.sidebar_accent = color(0xe4f7c6);
            c.sidebar_accent_foreground = color(0x1d211f);
        }
        theme.radius = px(10.0);
        theme.radius_lg = px(14.0);
    });
}

pub fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            Theme::sync_system_appearance(None, cx);
            quiet_theme(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(900.0), px(640.0)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Typeahead settings".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let learned = Store::default_path()
                .ok()
                .and_then(|path| Store::open(&path).ok())
                .and_then(|store| store.personal_word_count().ok())
                .unwrap_or(0);
            let view = SettingsView {
                prefs: Rc::new(RefCell::new(Prefs::load())),
                icon: Arc::new(Image::from_bytes(ImageFormat::Png, ICON_PNG.to_vec())),
                learned,
                dictionary: Rc::new(RefCell::new(
                    Dictionary::load().expect("the data folder exists"),
                )),
                startup: Rc::new(Cell::new(starts_with_windows())),
            };
            gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| view)).detach_and_log_err(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });
}
