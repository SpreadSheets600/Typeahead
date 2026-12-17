//! The settings window (`typeahead.exe --settings`). It only edits settings.json; the tray app picks changes up within a second.

use std::{cell::Cell, cell::RefCell, os::windows::process::CommandExt, process::Command, rc::Rc};

use engine::{Store, dictionary::Dictionary, settings::Settings as Prefs};
use gpui_kit::{
    component::{
        ActiveTheme, Sizable as _, Theme,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState},
    },
    *,
};

use gpui_kit::prelude::FluentBuilder as _;

const INTER: &[u8] = include_bytes!("../assets/fonts/Inter.ttf");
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

/// Shortcuts that are always listed (even when empty); any others are the ones you added.
const NAMED_SHORTCUTS: [(&str, &str); 4] = [
    ("email", "Email"),
    ("phone", "Phone"),
    ("name", "Name"),
    ("address", "Address"),
];

/// A labelled number on the shortcuts page.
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

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    General,
    Suggestions,
    Autocorrect,
    Learning,
    Shortcuts,
    Appearance,
}

impl Tab {
    const ALL: [Tab; 6] = [
        Tab::General,
        Tab::Suggestions,
        Tab::Autocorrect,
        Tab::Learning,
        Tab::Shortcuts,
        Tab::Appearance,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::Suggestions => "Suggestions",
            Tab::Autocorrect => "Autocorrect",
            Tab::Learning => "Learning",
            Tab::Shortcuts => "Shortcuts",
            Tab::Appearance => "Appearance",
        }
    }
}

/// The writing window (`ac-desktop.exe`) is shipped beside this program.
pub fn open_editor() {
    let started = std::env::current_exe()
        .map(|exe| exe.with_file_name("ac-desktop.exe"))
        .and_then(|editor| Command::new(editor).spawn());
    if let Err(e) = started {
        eprintln!("could not open the editor: {e}");
    }
}

struct SettingsView {
    tab: Tab,
    prefs: Shared,
    learned: usize,
    dictionary: Rc<RefCell<Dictionary>>,
    startup: Rc<Cell<bool>>,
    shortcuts: Entity<ShortcutsView>,
    words: Entity<InputState>,
    apps: Entity<InputState>,
    _edits: Vec<Subscription>,
}

/// The theme colours the settings rows are drawn with.
struct Tokens {
    text: Hsla,
    muted: Hsla,
    faint: Hsla,
    surface: Hsla,
    raised: Hsla,
    accent: Hsla,
    on_accent: Hsla,
}

impl Tokens {
    fn of(cx: &App) -> Self {
        let t = cx.theme();
        Self {
            text: t.foreground,
            muted: t.muted_foreground,
            faint: t.muted_foreground.opacity(0.75),
            surface: t.group_box,
            raised: t.sidebar_accent,
            accent: t.primary,
            on_accent: t.primary_foreground,
        }
    }
}

impl SettingsView {
    fn new(
        prefs: Shared,
        learned: usize,
        dictionary: Rc<RefCell<Dictionary>>,
        startup: Rc<Cell<bool>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shortcuts = cx.new(|cx| ShortcutsView::new(prefs.clone(), window, cx));
        let kept = dictionary.borrow().words().join(", ");
        let words = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(kept)
                .placeholder("slang, names, Bengali in English")
        });
        let excluded = prefs.borrow().excluded_apps.join(", ");
        let apps = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(excluded)
                .placeholder("keepass.exe, bank.exe")
        });
        let _edits = vec![
            cx.subscribe(&words, |this, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = input.read(cx).value();
                    let words = text.split(',').map(str::to_string);
                    if let Err(e) = this.dictionary.borrow_mut().replace(words) {
                        eprintln!("could not save the dictionary: {e}");
                    }
                }
            }),
            cx.subscribe(&apps, |this, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = input.read(cx).value();
                    this.prefs.borrow_mut().excluded_apps =
                        text.split(',').map(str::to_string).collect();
                    save(&this.prefs);
                }
            }),
        ];
        Self {
            tab: Tab::General,
            prefs,
            learned,
            dictionary,
            startup,
            shortcuts,
            words,
            apps,
            _edits,
        }
    }

    fn changed(&self, cx: &mut Context<Self>) {
        save(&self.prefs);
        cx.notify();
    }

    fn section(&self, k: &Tokens, title: &'static str) -> Div {
        div()
            .pt_6()
            .pb_1()
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(k.muted)
            .child(title)
    }

    fn row(
        &self,
        k: &Tokens,
        label: &'static str,
        hint: &'static str,
        control: impl IntoElement,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_6()
            .py_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(14.0)).text_color(k.text).child(label))
                    .child(div().text_size(px(12.0)).text_color(k.faint).child(hint)),
            )
            .child(control)
    }

    fn toggle(
        &self,
        k: &Tokens,
        id: &'static str,
        get: fn(&Prefs) -> bool,
        set: fn(&mut Prefs, bool),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = get(&self.prefs.borrow());
        div()
            .id(id)
            .flex()
            .items_center()
            .flex_none()
            .w(px(40.0))
            .h(px(22.0))
            .px(px(3.0))
            .rounded(px(11.0))
            .cursor_pointer()
            .bg(if on { k.accent } else { k.raised })
            .when(on, |d| d.justify_end())
            .child(
                div()
                    .size(px(16.0))
                    .rounded(px(8.0))
                    .bg(if on { k.on_accent } else { k.muted }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let now = get(&this.prefs.borrow());
                set(&mut this.prefs.borrow_mut(), !now);
                this.changed(cx);
            }))
    }

    /// One choice out of a few, like a segmented control.
    fn choice(
        &self,
        k: &Tokens,
        options: [(&'static str, bool, fn(&mut Prefs)); 3],
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .gap_1()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(k.surface)
            .children(options.map(|(label, on, set)| {
                div()
                    .id(label)
                    .px_3()
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .when(on, |d| d.bg(k.raised).text_color(k.text))
                    .when(!on, |d| d.text_color(k.muted))
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        set(&mut this.prefs.borrow_mut());
                        this.changed(cx);
                    }))
            }))
    }

    fn stepper(
        &self,
        k: &Tokens,
        id: &'static str,
        value: String,
        steps: (fn(&mut Prefs), fn(&mut Prefs)),
        cx: &mut Context<Self>,
    ) -> Div {
        let button = |label: &'static str,
                      name: &'static str,
                      step: fn(&mut Prefs),
                      cx: &mut Context<Self>| {
            div()
                .id(SharedString::from(format!("{id}-{name}")))
                .flex()
                .items_center()
                .justify_center()
                .size(px(26.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(k.surface)
                .text_color(k.text)
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    step(&mut this.prefs.borrow_mut());
                    this.changed(cx);
                }))
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(button("−", "down", steps.0, cx))
            .child(
                div()
                    .w(px(32.0))
                    .flex()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(k.text)
                    .child(value),
            )
            .child(button("+", "up", steps.1, cx))
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = Tokens::of(cx);
        let (show_strip, ghost, suggestions, letters, size) = {
            let p = self.prefs.borrow();
            (
                p.show_strip,
                p.ghost,
                p.suggestions,
                p.min_letters,
                p.text_size,
            )
        };
        let completion = self.choice(
            &k,
            [
                ("Strip", show_strip && !ghost, |p| {
                    (p.show_strip, p.ghost) = (true, false)
                }),
                ("Ghost", !show_strip && ghost, |p| {
                    (p.show_strip, p.ghost) = (false, true)
                }),
                ("Both", show_strip && ghost, |p| {
                    (p.show_strip, p.ghost) = (true, true)
                }),
            ],
            cx,
        );
        let startup = self.startup.clone();
        let started = startup.get();
        let start_toggle = div()
            .id("startup")
            .flex()
            .items_center()
            .flex_none()
            .w(px(40.0))
            .h(px(22.0))
            .px(px(3.0))
            .rounded(px(11.0))
            .cursor_pointer()
            .bg(if started { k.accent } else { k.raised })
            .when(started, |d| d.justify_end())
            .child(div().size(px(16.0)).rounded(px(8.0)).bg(if started {
                k.on_accent
            } else {
                k.muted
            }))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                if set_start_with_windows(!startup.get()) {
                    startup.set(!startup.get());
                }
                cx.notify();
            }));
        let general = div()
            .flex()
            .flex_col()
            .pt_2()
            .child(self.row(
                &k,
                "Suggest while I type",
                "Everything at once: suggestions, autocorrect and learning.",
                self.toggle(&k, "enabled", |p| p.enabled, |p, v| p.enabled = v, cx),
            ))
            .child(self.row(
                &k,
                "Start with Windows",
                "Runs in the tray when you sign in.",
                start_toggle,
            ));
        let suggestions_tab = div()
            .flex()
            .flex_col()
            .pt_2()
            .child(self.row(
                &k,
                "Completion",
                "The strip of words, faint ghost text after the caret, or both. Ctrl+Alt+Space hides the strip.",
                completion,
            ))
            .child(self.row(
                &k,
                "Suggestions shown",
                "Tab takes the first, Ctrl+1 to Ctrl+5 the others, or click one.",
                self.stepper(
                    &k,
                    "shown",
                    suggestions.to_string(),
                    (
                        |p| p.suggestions = p.suggestions.saturating_sub(1).max(1),
                        |p| p.suggestions = (p.suggestions + 1).min(5),
                    ),
                    cx,
                ),
            ))
            .child(self.row(
                &k,
                "Letters before completing",
                "How much of a word you type before it is completed.",
                self.stepper(
                    &k,
                    "letters",
                    letters.to_string(),
                    (
                        |p| p.min_letters = p.min_letters.saturating_sub(1).max(1),
                        |p| p.min_letters = (p.min_letters + 1).min(4),
                    ),
                    cx,
                ),
            ))
            .child(self.row(
                &k,
                "Suggest the next word",
                "After a space, offer the likely next word.",
                self.toggle(&k, "next", |p| p.next_word, |p, v| p.next_word = v, cx),
            ));
        let autocorrect_tab = div()
            .flex()
            .flex_col()
            .pt_2()
            .child(self.row(
                &k,
                "Fix clear typos",
                "When you finish a word. Backspace right after undoes it.",
                self.toggle(&k, "typos", |p| p.autocorrect, |p, v| p.autocorrect = v, cx),
            ))
            .child(self.row(
                &k,
                "Capitalise new sentences",
                "After . ! or ? and after Enter.",
                self.toggle(&k, "caps", |p| p.capitalise, |p, v| p.capitalise = v, cx),
            ))
            .child(self.row(
                &k,
                "Fix common grammar slips",
                "a apple, your welcome, its not, the the, could of.",
                self.toggle(&k, "grammar", |p| p.grammar, |p, v| p.grammar = v, cx),
            ))
            .child(self.row(
                &k,
                "Never change these words",
                "Separated by commas. Words you undo are added here.",
                div().w(px(250.0)).child(Input::new(&self.words)),
            ));
        let learning_tab = div()
            .flex()
            .flex_col()
            .pt_2()
            .child(self.row(
                &k,
                "Learn from what I type",
                "Password fields are never read or learned.",
                self.toggle(&k, "learn", |p| p.learn, |p, v| p.learn = v, cx),
            ))
            .child(self.row(
                &k,
                "Leave these programs alone",
                "Program names separated by commas.",
                div().w(px(250.0)).child(Input::new(&self.apps)),
            ));
        let shortcuts_tab = div().flex().flex_col().pt_2().child(self.shortcuts.clone());
        let appearance_tab = div()
            .flex()
            .flex_col()
            .pt_2()
            .child(div().py_2().child(strip_preview(&self.prefs)))
            .child(self.row(
                &k,
                "Text size",
                "Of the strip and the ghost text.",
                self.stepper(
                    &k,
                    "size",
                    size.to_string(),
                    (
                        |p| p.text_size = p.text_size.saturating_sub(1).max(12),
                        |p| p.text_size = (p.text_size + 1).min(32),
                    ),
                    cx,
                ),
            ))
            .child(self.row(
                &k,
                "Dark strip",
                "Off gives a white strip.",
                self.toggle(&k, "dark", |p| p.dark, |p, v| p.dark = v, cx),
            ));
        let footer = div()
            .pt_6()
            .text_size(px(12.0))
            .text_color(k.faint)
            .child(format!(
                "{} words learned from you, {} in your dictionary. Nothing leaves your computer.",
                self.learned,
                self.dictionary.borrow().words().len()
            ));
        let page = match self.tab {
            Tab::General => general,
            Tab::Suggestions => suggestions_tab,
            Tab::Autocorrect => autocorrect_tab,
            Tab::Learning => learning_tab,
            Tab::Shortcuts => shortcuts_tab,
            Tab::Appearance => appearance_tab,
        };
        let tabs = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .px_6()
            .pb_3()
            .children(Tab::ALL.map(|tab| {
                let on = tab == self.tab;
                div()
                    .id(tab.label())
                    .px_3()
                    .h(px(28.0))
                    .flex()
                    .items_center()
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .when(on, |d| d.bg(k.raised).text_color(k.text))
                    .when(!on, |d| d.text_color(k.muted).hover(|d| d.bg(k.surface)))
                    .child(tab.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.tab = tab;
                        cx.notify();
                    }))
            }));
        let content = div()
            .w_full()
            .max_w(px(620.0))
            .px_6()
            .pb_8()
            .flex()
            .flex_col()
            .child(page)
            .child(footer);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(k.text)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_6()
                    .py_4()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child("Settings")
                    .child(
                        div()
                            .id("open-editor")
                            .px_3()
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .bg(k.surface)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::NORMAL)
                            .child("Open editor")
                            .on_click(|_, _, _| open_editor()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(tabs),
            )
            // The scrolling box is a plain block: in a flex row its child would be squeezed to the box's height and never overflow.
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(div().w_full().flex().justify_center().child(content)),
            )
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
        theme.font_family = "Inter".into();
        theme.radius = px(8.0);
        theme.radius_lg = px(12.0);
    });
}

pub fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            cx.text_system()
                .add_fonts(vec![std::borrow::Cow::Borrowed(INTER)])
                .expect("the bundled font loads");
            Theme::sync_system_appearance(None, cx);
            typeahead_theme(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(760.0), px(720.0)),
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
            let dictionary = Rc::new(RefCell::new(
                Dictionary::load().expect("the data folder exists"),
            ));
            let startup = Rc::new(Cell::new(starts_with_windows()));
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| SettingsView::new(prefs, learned, dictionary, startup, window, cx))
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
