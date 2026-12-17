//! The settings window (`typeahead.exe --settings`). It only edits settings.json; the tray app picks changes up within a second.

use std::{
    cell::Cell, cell::RefCell, os::windows::process::CommandExt, process::Command, rc::Rc,
    sync::Arc,
};

use engine::{Store, dictionary::Dictionary, settings::Settings as Prefs};
use gpui_kit::{
    component::{
        ActiveTheme, IconName, Sizable as _, Theme,
        button::{Button, ButtonVariants as _},
        group_box::GroupBoxVariant,
        h_flex,
        input::{Input, InputEvent, InputState},
        setting::{
            NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings,
        },
    },
    *,
};

use gpui_kit::prelude::FluentBuilder as _;

const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
const TIPS: [(&str, &str); 6] = [
    ("Ctrl+Alt+Space", "show or hide the suggestion strip"),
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

/// Shortcuts that are always listed (even when empty); any others are the ones you added.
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

/// What the strip looks like with the current settings: the word being typed, then the suggestions, the first on a chip.
fn strip_preview(prefs: &Shared) -> impl IntoElement + use<> {
    let p = prefs.borrow();
    let (bg, border, chip, text, muted) = if p.dark {
        (0x242426, 0x38383B, 0x38383B, 0xE6E6E8, 0x9A9A9F)
    } else {
        (0xFFFFFF, 0xDCDCD8, 0xEEEEEC, 0x242426, 0x6A6A6F)
    };
    let size = px(p.text_size as f32);
    let words = ["table", "tabs", "tab", "tablet", "tabel"];
    let cell = |word: &str, first: bool| {
        div()
            .px_3()
            .py_1()
            .rounded(px(10.0))
            .when(first, |d| d.bg(rgb(chip)).font_weight(FontWeight::SEMIBOLD))
            .text_color(rgb(text))
            .child(word.to_string())
    };
    div().py_4().child(
        div()
            .flex()
            .items_center()
            .gap_1()
            .self_start()
            .p_1()
            .rounded(px(14.0))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(bg))
            .text_size(size)
            .child(div().px_3().text_color(rgb(muted)).child("tab"))
            .children(
                words
                    .iter()
                    .take(p.suggestions)
                    .enumerate()
                    .map(|(i, w)| cell(w, i == 0)),
            ),
    )
}

/// One shortcut line: its `;name` and an input for the text it expands to.
struct Row {
    name: String,
    input: Entity<InputState>,
    _change: Subscription,
}

/// The Shortcuts page: a row per shortcut, plus a form to add more.
struct ShortcutsView {
    prefs: Shared,
    rows: Vec<Row>,
    new_name: Entity<InputState>,
    new_text: Entity<InputState>,
    _new_events: Vec<Subscription>,
}

impl ShortcutsView {
    fn new(prefs: Shared, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (new_name, new_text, _new_events) = Self::composer(window, cx);
        let mut view = Self {
            prefs,
            rows: Vec::new(),
            new_name,
            new_text,
            _new_events,
        };
        let mut names: Vec<String> = NAMED_SHORTCUTS.iter().map(|(n, _)| n.to_string()).collect();
        let custom = view
            .prefs
            .borrow()
            .shortcuts
            .keys()
            .filter(|name| !names.contains(name))
            .cloned()
            .collect::<Vec<_>>();
        names.extend(custom);
        view.rows = names.iter().map(|n| view.row(n, window, cx)).collect();
        view
    }

    fn composer(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Entity<InputState>, Vec<Subscription>) {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("name, e.g. sig"));
        let text = cx.new(|cx| InputState::new(window, cx).placeholder("Text to insert"));
        let events = [&name, &text].map(|input| {
            cx.subscribe_in(input, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.add(window, cx);
                }
            })
        });
        (name, text, events.into())
    }

    fn row(&self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Row {
        let text = self
            .prefs
            .borrow()
            .shortcut(name)
            .unwrap_or_default()
            .to_string();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(text)
                .placeholder("Text to insert")
        });
        let key = name.to_string();
        // shortcut: saves on every edit (a tiny file), switch to saving on blur if it ever lags.
        let change = cx.subscribe(&input, move |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.set(&key, &input.read(cx).value());
                cx.notify();
            }
        });
        Row {
            name: name.to_string(),
            input,
            _change: change,
        }
    }

    /// Sets the text for `;name`; empty text removes the shortcut.
    fn set(&self, name: &str, text: &str) {
        {
            let mut prefs = self.prefs.borrow_mut();
            let text = text.trim();
            if text.is_empty() {
                prefs.shortcuts.remove(name);
            } else {
                prefs.shortcuts.insert(name.to_string(), text.to_string());
            }
        }
        save(&self.prefs);
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self
            .new_name
            .read(cx)
            .value()
            .trim()
            .trim_start_matches(';')
            .to_lowercase();
        let text = self.new_text.read(cx).value();
        if name.is_empty() || name.contains(char::is_whitespace) || text.trim().is_empty() {
            return;
        }
        self.set(&name, &text);
        let row = self.row(&name, window, cx);
        match self.rows.iter_mut().find(|r| r.name == name) {
            Some(existing) => *existing = row,
            None => self.rows.push(row),
        }
        (self.new_name, self.new_text, self._new_events) = Self::composer(window, cx);
        cx.notify();
    }

    fn remove(&mut self, name: &str, cx: &mut Context<Self>) {
        self.set(name, "");
        self.rows.retain(|r| r.name != name);
        cx.notify();
    }
}

impl Render for ShortcutsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (border, muted, surface, accent) = (
            theme.border,
            theme.muted_foreground,
            theme.group_box,
            theme.primary,
        );
        let filled = self
            .rows
            .iter()
            .filter(|r| self.prefs.borrow().shortcut(&r.name).is_some())
            .count();
        let card = || {
            div()
                .flex()
                .flex_col()
                .rounded_xl()
                .border_1()
                .border_color(border)
                .bg(surface)
                .overflow_hidden()
        };

        let rows = self.rows.iter().enumerate().map(|(i, row)| {
            let label = NAMED_SHORTCUTS
                .iter()
                .find(|(n, _)| *n == row.name)
                .map(|(_, label)| label.to_string());
            let name = row.name.clone();
            h_flex()
                .items_center()
                .gap_4()
                .px_5()
                .py_3()
                .when(i > 0, |d| d.border_t_1().border_color(border))
                .child(
                    div()
                        .w(px(150.0))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(label.clone().unwrap_or_else(|| name.clone())),
                        )
                        .child(
                            div()
                                .self_start()
                                .px_2()
                                .rounded_md()
                                .text_xs()
                                .bg(accent.opacity(0.12))
                                .text_color(accent)
                                .child(format!(";{name}")),
                        ),
                )
                .child(div().flex_1().child(Input::new(&row.input).small()))
                .when(label.is_none(), |d| {
                    d.child(
                        Button::new(("remove-shortcut", i))
                            .ghost()
                            .small()
                            .label("Remove")
                            .on_click(cx.listener(move |this, _, _, cx| this.remove(&name, cx))),
                    )
                })
        });

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .text_color(muted)
                    .child("Type ; and a name, then a space: ;email becomes your email address."),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(stat(self.rows.len(), "shortcuts", cx))
                    .child(stat(filled, "filled in", cx)),
            )
            .child(card().children(rows))
            .child(
                card()
                    .gap_3()
                    .p_5()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Add a shortcut"),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .child(div().w(px(150.0)).child(Input::new(&self.new_name).small()))
                            .child(div().flex_1().child(Input::new(&self.new_text).small()))
                            .child(
                                Button::new("add-shortcut")
                                    .primary()
                                    .small()
                                    .label("Add")
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.add(window, cx)),
                                    ),
                            ),
                    ),
            )
    }
}

struct SettingsView {
    prefs: Shared,
    icon: Arc<Image>,
    learned: usize,
    dictionary: Rc<RefCell<Dictionary>>,
    startup: Rc<Cell<bool>>,
    shortcuts: Entity<ShortcutsView>,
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
        let quick = SettingGroup::new()
            .title("Quick switches")
            .item(
                SettingItem::new(
                    "Suggest while I type",
                    switch(&self.prefs, |p| p.enabled, |p, v| p.enabled = v),
                )
                .description("Everything at once: suggestions, autocorrect and learning."),
            )
            .item(
                SettingItem::new(
                    "Show the suggestion strip",
                    switch(&self.prefs, |p| p.show_strip, |p, v| p.show_strip = v),
                )
                .description(
                    "Hide the strip; Tab still completes and autocorrect keeps working. Ctrl+Alt+Space does the same from anywhere.",
                ),
            );
        SettingPage::new("Overview")
            .icon(IconName::LayoutDashboard)
            .group(SettingGroup::new().item(hero).item(stats))
            .group(quick)
            .group(SettingGroup::new().title("How to use it").item(tips))
    }

    fn general(&self) -> SettingPage {
        let startup = self.startup.clone();
        let startup_set = self.startup.clone();
        SettingPage::new("General").icon(IconName::Settings).group(
            SettingGroup::new()
                .title("Typeahead")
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
    }

    fn appearance(&self) -> SettingPage {
        let prefs = self.prefs.clone();
        let preview = SettingItem::render(move |_, _, _| strip_preview(&prefs));
        SettingPage::new("Strip")
            .icon(IconName::Palette)
            .group(SettingGroup::new().title("Preview").item(preview))
            .group(
                SettingGroup::new()
                    .title("Suggestion strip")
                    .item(
                        SettingItem::new(
                            "Show the strip",
                            switch(&self.prefs, |p| p.show_strip, |p, v| p.show_strip = v),
                        )
                        .description("Ctrl+Alt+Space or the tray menu toggles it too."),
                    )
                    .item(
                        SettingItem::new(
                            "Ghost text",
                            switch(&self.prefs, |p| p.ghost, |p, v| p.ghost = v),
                        )
                        .description(
                            "Show the best suggestion as faint text after the caret. Tab takes it. Works with or without the strip.",
                        ),
                    )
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
                    ),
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
                        "Dark strip",
                        switch(&self.prefs, |p| p.dark, |p, v| p.dark = v),
                    )),
            )
    }

    fn typing(&self) -> SettingPage {
        let (read, write) = (self.dictionary.clone(), self.dictionary.clone());
        SettingPage::new("Typing")
            .icon(IconName::CaseSensitive)
            .group(
                SettingGroup::new()
                    .title("Suggestions")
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
            .group(
                SettingGroup::new()
                    .title("Autocorrect")
                    .item(
                        SettingItem::new(
                            "Fix typos when I finish a word",
                            switch(&self.prefs, |p| p.autocorrect, |p, v| p.autocorrect = v),
                        )
                        .description(
                            "Only clear slips like cna and dont. Backspace right after a fix undoes it and the word is never fixed again.",
                        ),
                    )
                    .item(
                        SettingItem::new(
                            "Capitalise new sentences",
                            switch(&self.prefs, |p| p.capitalise, |p, v| p.capitalise = v),
                        )
                        .description("The first word after . ! or ? and after Enter. Backspace right after takes it back."),
                    )
                    .item(
                        SettingItem::new(
                            "Fix common grammar slips",
                            switch(&self.prefs, |p| p.grammar, |p, v| p.grammar = v),
                        )
                        .description("a apple, your welcome, its not, the the, could of, better then."),
                    )
                    .item(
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
        let view = self.shortcuts.clone();
        SettingPage::new("Shortcuts")
            .icon(IconName::Replace)
            .group(SettingGroup::new().item(SettingItem::render(move |_, _, _| view.clone())))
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
            .with_group_variant(GroupBoxVariant::Fill)
            .sidebar_width(px(210.0))
            .page(self.overview())
            .page(self.appearance())
            .page(self.typing())
            .page(self.shortcuts())
            .page(self.privacy())
            .page(self.general())
    }
}

/// Neutral greys with one blue accent, the same palette as the suggestion strip and the editor.
fn typeahead_theme(cx: &mut App) {
    let color = |hex: u32| -> Hsla { rgb(hex).into() };
    Theme::update(cx, |theme| {
        let dark = theme.mode.is_dark();
        let c = &mut theme.colors;
        if dark {
            c.background = color(0x1C1C1E);
            c.foreground = color(0xE6E6E8);
            c.muted_foreground = color(0x9A9A9F);
            c.border = color(0x38383B);
            c.input = color(0x38383B);
            c.group_box = color(0x242426);
            c.sidebar = color(0x161618);
            c.sidebar_border = color(0x161618);
            c.sidebar_accent = color(0x2C2C2F);
            c.sidebar_accent_foreground = color(0x8AB4F8);
            c.primary = color(0x8AB4F8);
            c.primary_hover = color(0xA3C4FA);
            c.primary_active = color(0x6F9BE6);
            c.primary_foreground = color(0x1C1C1E);
            c.ring = color(0x8AB4F8);
        } else {
            c.background = color(0xF6F6F4);
            c.foreground = color(0x242426);
            c.muted_foreground = color(0x6A6A6F);
            c.border = color(0xDCDCD8);
            c.input = color(0xDCDCD8);
            c.group_box = color(0xFFFFFF);
            c.sidebar = color(0xECECEA);
            c.sidebar_border = color(0xECECEA);
            c.sidebar_accent = color(0xDEDEDB);
            c.sidebar_accent_foreground = color(0x2F6FDD);
            c.primary = color(0x2F6FDD);
            c.primary_hover = color(0x2559B8);
            c.primary_active = color(0x2559B8);
            c.primary_foreground = color(0xFFFFFF);
            c.ring = color(0x2F6FDD);
        }
        theme.radius = px(8.0);
        theme.radius_lg = px(12.0);
    });
}

pub fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            Theme::sync_system_appearance(None, cx);
            typeahead_theme(cx);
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
            let prefs: Shared = Rc::new(RefCell::new(Prefs::load()));
            let icon = Arc::new(Image::from_bytes(ImageFormat::Png, ICON_PNG.to_vec()));
            let dictionary = Rc::new(RefCell::new(
                Dictionary::load().expect("the data folder exists"),
            ));
            let startup = Rc::new(Cell::new(starts_with_windows()));
            gpui_kit::open_window(options, cx, move |window, cx| {
                let shortcuts = cx.new(|cx| ShortcutsView::new(prefs.clone(), window, cx));
                cx.new(|_| SettingsView {
                    prefs,
                    icon,
                    learned,
                    dictionary,
                    startup,
                    shortcuts,
                })
            })
            .detach_and_log_err(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });
}
