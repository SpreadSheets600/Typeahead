use engine::Care;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px,
};

use super::{Field, MONO, Section, SettingsApp, Theme, UI, icon};
use crate::hotkey::Action;
use crate::settings::{Settings, StripPlace};

impl Section {
    const ALL: [Section; 5] = [
        Section::Writing,
        Section::Suggestions,
        Section::Learning,
        Section::Shortcuts,
        Section::General,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::Writing => "Writing",
            Section::Suggestions => "Suggestions",
            Section::Learning => "Learning",
            Section::Shortcuts => "Shortcuts",
            Section::General => "General",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Writing => "check",
            Section::Suggestions => "sparkles",
            Section::Learning => "book-open",
            Section::Shortcuts => "keyboard",
            Section::General => "settings",
        }
    }
}

#[cfg(windows)]
mod startup {
    use std::{os::windows::process::CommandExt, process::Command};

    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn reg(args: &[&str]) -> bool {
        Command::new("reg")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success())
    }

    pub fn enabled() -> bool {
        reg(&["query", RUN_KEY, "/v", "Typeahead"])
    }

    pub fn set(on: bool) -> bool {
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
}

type Change = fn(&mut SettingsApp);

fn toggle(theme: &Theme, id: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(36.0))
        .h(px(20.0))
        .rounded(px(10.0))
        .cursor_pointer()
        .flex()
        .items_center()
        .px(px(2.0))
        .bg(if on {
            theme.accent
        } else {
            theme.border_subtle
        })
        .when(on, |d| d.justify_end())
        .child(
            div()
                .size(px(16.0))
                .rounded(px(8.0))
                .bg(theme.surface_raised),
        )
}

fn segment(theme: &Theme, id: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .h(px(26.0))
        .flex()
        .items_center()
        .rounded(px(6.0))
        .cursor_pointer()
        .text_size(px(12.0))
        .when(on, |d| d.bg(theme.surface_raised).text_color(theme.text))
        .when(!on, |d| d.text_color(theme.text_muted))
        .child(label)
}

fn button(theme: &Theme, id: &'static str, label: &'static str, danger: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .px_4()
        .h(px(32.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .when(danger, |d| d.bg(theme.danger).text_color(theme.bg))
        .when(!danger, |d| {
            d.bg(theme.surface)
                .text_color(theme.text)
                .hover(|d| d.bg(theme.border_subtle))
        })
        .child(label)
}

fn row(
    theme: &Theme,
    label: &'static str,
    hint: impl Into<SharedString>,
    control: impl IntoElement,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .py_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().text_size(px(13.0)).child(label))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_faint)
                        .child(hint.into()),
                ),
        )
        .child(div().flex_none().child(control))
}

impl SettingsApp {
    fn switch(
        &self,
        theme: &Theme,
        id: &'static str,
        on: bool,
        flip: Change,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let toggle = toggle(theme, id, on);
        if self.locked.get() {
            return toggle.opacity(0.4).cursor_default();
        }
        toggle.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            flip(this);
            this.persist(cx);
        }))
    }

    fn lock(&self, off: bool) {
        self.locked.set(!self.settings.enabled || off);
    }

    fn choice(
        &self,
        theme: &Theme,
        options: Vec<(&'static str, bool, Change)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let locked = self.locked.get();
        div()
            .flex()
            .gap_1()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(theme.surface)
            .when(locked, |d| d.opacity(0.4))
            .children(options.into_iter().map(|(label, on, set)| {
                let segment = segment(theme, label, label, on);
                if locked {
                    return segment.cursor_default();
                }
                segment.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    set(this);
                    this.persist(cx);
                }))
            }))
    }

    fn number(
        &self,
        theme: &Theme,
        id: &'static str,
        value: String,
        steps: (Change, Change),
        cx: &mut Context<Self>,
    ) -> Div {
        let locked = self.locked.get();
        let small =
            |name: &'static str, label: &'static str, step: Change, cx: &mut Context<Self>| {
                let button = div()
                    .id(gpui::SharedString::from(format!("{id}{name}")))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(theme.surface)
                    .hover(|d| d.bg(theme.border_subtle))
                    .child(label);
                if locked {
                    return button.cursor_default();
                }
                button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    step(this);
                    this.persist(cx);
                }))
            };
        div()
            .flex()
            .items_center()
            .gap_2()
            .when(locked, |d| d.opacity(0.4))
            .child(small("-", "−", steps.0, cx))
            .child(
                div()
                    .w(px(36.0))
                    .flex()
                    .justify_center()
                    .font_family(MONO)
                    .text_size(px(12.0))
                    .child(value),
            )
            .child(small("+", "+", steps.1, cx))
    }

    fn field_box(
        &self,
        theme: &Theme,
        which: Field,
        id: &'static str,
        placeholder: &'static str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focused = self.field == Some(which);
        let text = match which {
            Field::Search => &self.inputs.search,
            Field::NewWord => &self.inputs.new_word,
            Field::Apps => &self.inputs.apps,
            Field::AllowedApps => &self.inputs.allowed_apps,
            Field::ShortName => &self.inputs.short_name,
            Field::ShortText => &self.inputs.short_text,
        }
        .clone();
        let locked = self.locked.get();
        let field = div()
            .id(id)
            .w(px(width))
            .h(px(30.0))
            .px_3()
            .flex()
            .items_center()
            .rounded(px(8.0))
            .bg(theme.surface)
            .border_1()
            .border_color(if focused { theme.accent } else { theme.surface })
            .text_size(px(12.5))
            .overflow_hidden()
            .child(if text.is_empty() && !focused {
                div().text_color(theme.text_faint).child(placeholder)
            } else {
                div().child(if focused { format!("{text}|") } else { text })
            });
        if locked {
            return field.opacity(0.4);
        }
        field
            .cursor_text()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.field = Some(which);
                this.recording = None;
                cx.notify();
            }))
    }

    fn key_box(&self, theme: &Theme, action: Action, cx: &mut Context<Self>) -> Stateful<Div> {
        let recording = self.recording == Some(action);
        let keys = match self.settings.keys[action as usize] {
            _ if recording => "Press keys…".to_string(),
            Some(hotkey) => hotkey.to_string(),
            None => "Not set".to_string(),
        };
        let key_box = div()
            .id(("key", action as usize))
            .min_w(px(130.0))
            .h(px(30.0))
            .px_3()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .bg(theme.surface)
            .border_1()
            .border_color(if recording {
                theme.accent
            } else {
                theme.surface
            })
            .font_family(MONO)
            .text_size(px(12.0))
            .child(keys);
        if self.locked.get() {
            return key_box.opacity(0.4);
        }
        key_box
            .cursor_pointer()
            .hover(|d| d.bg(theme.border_subtle))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.recording = Some(action);
                this.field = None;
                this.notice = None;
                cx.notify();
            }))
    }

    pub fn view(&mut self, theme: &Theme, section: Section, cx: &mut Context<Self>) -> AnyElement {
        let sidebar = div()
            .flex_none()
            .w(px(200.0))
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .border_r_1()
            .border_color(theme.border_subtle)
            .children(Section::ALL.map(|s| {
                let on = s == section;
                div()
                    .id(s.label())
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h(px(32.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .when(on, |d| d.bg(theme.surface_raised).text_color(theme.text))
                    .when(!on, |d| {
                        d.text_color(theme.text_muted)
                            .hover(|d| d.bg(theme.surface))
                    })
                    .child(icon(
                        s.icon(),
                        15.0,
                        if on { theme.accent } else { theme.text_muted },
                    ))
                    .child(s.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.section = s;
                        this.field = None;
                        this.recording = None;
                        this.confirm_clear = false;
                        cx.notify();
                    }))
            }));

        self.locked
            .set(section != Section::General && !self.settings.enabled);
        let page = match section {
            Section::Writing => self.page_writing(theme, cx),
            Section::Suggestions => self.page_suggestions(theme, cx),
            Section::Learning => self.page_learning(theme, cx),
            Section::Shortcuts => self.page_shortcuts(theme, cx),
            Section::General => self.page_general(theme, cx),
        };
        let notice = self.notice.clone().map(|text| {
            div()
                .pt_3()
                .text_size(px(12.0))
                .text_color(theme.danger)
                .child(text)
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(sidebar)
            .child(
                div()
                    .id("settings-page")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(
                        div().w_full().flex().justify_center().child(
                            div()
                                .w_full()
                                .max_w(px(600.0))
                                .px_6()
                                .pt_5()
                                .pb_8()
                                .flex()
                                .flex_col()
                                .font_family(UI)
                                .child(
                                    div()
                                        .text_size(px(18.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(section.label()),
                                )
                                .children(notice)
                                .child(page),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn page_writing(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let spelling = row(
            theme,
            "Fix spelling",
            "Fixes a typo as soon as you finish the word.",
            self.switch(
                theme,
                "spelling",
                self.settings.spelling,
                |e| e.settings.spelling = !e.settings.spelling,
                cx,
            ),
        );
        self.lock(!self.settings.spelling);
        let care = self.settings.care;
        let careful = row(
            theme,
            "How careful",
            "Careful changes the least. Eager also fixes typos it is less sure about.",
            self.choice(
                theme,
                vec![
                    ("Careful", care == Care::Careful, |e| {
                        e.settings.care = Care::Careful
                    }),
                    ("Balanced", care == Care::Balanced, |e| {
                        e.settings.care = Care::Balanced
                    }),
                    ("Eager", care == Care::Eager, |e| {
                        e.settings.care = Care::Eager
                    }),
                ],
                cx,
            ),
        );
        self.lock(false);
        let grammar = row(
            theme,
            "Suggest better grammar",
            format!(
                "Shows the corrected sentence in a small window. {} puts it in, typing on ignores it.",
                self.settings.accept_label()
            ),
            self.switch(
                theme,
                "grammar",
                self.settings.grammar,
                |e| e.settings.grammar = !e.settings.grammar,
                cx,
            ),
        );
        let note = div()
            .pt_4()
            .text_size(px(12.0))
            .text_color(theme.text_faint)
            .child("Hindi and Bengali written in English letters are known words: never flagged, and a typo is never turned into one.");
        div()
            .flex()
            .flex_col()
            .child(spelling)
            .child(careful)
            .child(grammar)
            .child(note)
    }

    fn page_suggestions(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let show = row(
            theme,
            "Autocomplete",
            format!(
                "Words offered while you type. {} takes the first, Ctrl+1 to Ctrl+5 any of them.",
                self.settings.accept_label()
            ),
            self.switch(
                theme,
                "show-strip",
                self.settings.show_strip,
                |e| e.settings.show_strip = !e.settings.show_strip,
                cx,
            ),
        );
        self.lock(!self.settings.show_strip);
        let count = row(
            theme,
            "Suggestions shown",
            "How many words autocomplete offers.",
            self.number(
                theme,
                "count",
                self.settings.suggestions.to_string(),
                (
                    |e| e.settings.suggestions = e.settings.suggestions.saturating_sub(1).max(1),
                    |e| e.settings.suggestions = (e.settings.suggestions + 1).min(5),
                ),
                cx,
            ),
        );
        self.lock(!self.settings.show_strip && !self.settings.grammar);
        let text_size = row(
            theme,
            "Text size",
            "Size of the words in the small window.",
            self.number(
                theme,
                "text-size",
                self.settings.text_size.to_string(),
                (
                    |e| e.settings.text_size = e.settings.text_size.saturating_sub(1).max(12),
                    |e| e.settings.text_size = (e.settings.text_size + 1).min(32),
                ),
                cx,
            ),
        );
        let side = self.settings.strip_place;
        let place = row(
            theme,
            "Position",
            "Above or below where you type, or pinned to the bottom of the screen.",
            self.choice(
                theme,
                vec![
                    ("Above", side == StripPlace::Above, |e| {
                        e.settings.strip_place = StripPlace::Above
                    }),
                    ("Below", side == StripPlace::Below, |e| {
                        e.settings.strip_place = StripPlace::Below
                    }),
                    ("Bottom", side == StripPlace::Bottom, |e| {
                        e.settings.strip_place = StripPlace::Bottom
                    }),
                ],
                cx,
            ),
        );
        let dark = row(
            theme,
            "Dark window",
            "Off gives a white window.",
            self.switch(
                theme,
                "dark-strip",
                self.settings.dark,
                |e| e.settings.dark = !e.settings.dark,
                cx,
            ),
        );
        self.lock(false);
        div()
            .flex()
            .flex_col()
            .child(show)
            .child(count)
            .child(text_size)
            .child(place)
            .child(dark)
    }

    fn page_learning(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let learn = row(
            theme,
            "Learn from what I type",
            "Your words, phrases and the typos you fix by hand, kept as counts on this computer. Password fields are never read.",
            self.switch(
                theme,
                "learn",
                self.settings.learn,
                |e| e.settings.learn = !e.settings.learn,
                cx,
            ),
        );
        let query = self.inputs.search.to_lowercase();
        let rows = self
            .words
            .iter()
            .filter(|w| w.contains(&query))
            .take(60)
            .cloned()
            .enumerate()
            .map(|(i, word)| {
                let target = word.clone();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(28.0))
                    .px_2()
                    .rounded(px(6.0))
                    .hover(|d| d.bg(theme.surface))
                    .child(div().font_family(MONO).text_size(px(12.0)).child(word))
                    .child(
                        div()
                            .id(("forget", i))
                            .cursor_pointer()
                            .child(icon("x", 14.0, theme.text_faint))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.ask("forget", &target);
                                this.words.retain(|w| *w != target);
                                cx.notify();
                            })),
                    )
            })
            .collect::<Vec<_>>();
        let empty = rows.is_empty().then(|| {
            div()
                .text_size(px(12.0))
                .text_color(theme.text_faint)
                .child("No words yet. A word you use five times, or put back twice after a fix, shows up here.")
        });
        let words_box = div()
            .flex()
            .flex_col()
            .gap_2()
            .py_3()
            .child(div().text_size(px(14.0)).child("My words"))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_faint)
                    .child("Your words are never changed. Type one and press Enter to add it; the x forgets it."),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(self.field_box(theme, Field::NewWord, "new-word", "Add a word", 200.0, cx))
                    .child(self.field_box(theme, Field::Search, "search", "Search my words", 200.0, cx)),
            )
            .children(empty)
            .child(div().flex().flex_col().children(rows));
        let clear_label = if self.confirm_clear {
            "Click again to clear"
        } else {
            "Clear…"
        };
        let clear = row(
            theme,
            "Clear personal data",
            "Forget everything learned about you: words, phrases and fixes.",
            button(theme, "clear", clear_label, self.confirm_clear).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    if this.confirm_clear {
                        this.ask("clear", "");
                        this.words.clear();
                    }
                    this.confirm_clear = !this.confirm_clear;
                    cx.notify();
                },
            )),
        );
        div()
            .flex()
            .flex_col()
            .child(learn)
            .child(words_box)
            .child(clear)
    }

    fn page_shortcuts(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let rows = self
            .settings
            .shortcuts
            .iter()
            .map(|(name, text)| (name.clone(), text.clone()))
            .enumerate()
            .map(|(i, (name, text))| {
                let target = name.clone();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .h(px(30.0))
                    .px_2()
                    .rounded(px(6.0))
                    .hover(|d| d.bg(theme.surface))
                    .child(
                        div()
                            .w(px(120.0))
                            .flex_none()
                            .font_family(MONO)
                            .text_size(px(12.0))
                            .child(format!(";{name}")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(12.5))
                            .text_color(theme.text_muted)
                            .child(text),
                    )
                    .child(
                        div()
                            .id(("drop-shortcut", i))
                            .cursor_pointer()
                            .child(icon("x", 14.0, theme.text_faint))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.settings.shortcuts.remove(&target);
                                this.persist(cx);
                            })),
                    )
            })
            .collect::<Vec<_>>();
        let accept = row(
            theme,
            "Accept",
            "Puts in the grammar fix shown, or the first word of autocomplete.",
            self.key_box(theme, Action::Accept, cx),
        );
        let undo = row(
            theme,
            "Take back a fix",
            "Right after a fix, puts back what you typed.",
            self.key_box(theme, Action::Undo, cx),
        );
        let autocomplete = row(
            theme,
            "Autocomplete on or off",
            "Works in any app.",
            self.key_box(theme, Action::Autocomplete, cx),
        );
        let pause = row(
            theme,
            "Pause or resume",
            "Stops all of Typeahead, or starts it again. Works in any app.",
            self.key_box(theme, Action::Pause, cx),
        );
        let note = div()
            .text_size(px(12.0))
            .text_color(theme.text_faint)
            .child("Click one, then press the new keys. Backspace leaves it without keys, Esc cancels.");
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(accept)
            .child(undo)
            .child(autocomplete)
            .child(pause)
            .child(note)
            .child(div().pt_4().text_size(px(14.0)).child("Text shortcuts"))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.text_muted)
                    .child("Type ;name and a space and it becomes the text, in every app. For example ;email or ;name."),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.field_box(theme, Field::ShortName, "short-name", "name, e.g. email", 150.0, cx))
                    .child(self.field_box(theme, Field::ShortText, "short-text", "Text to insert (Enter adds)", 300.0, cx)),
            )
            .child(div().flex().flex_col().children(rows))
    }

    fn page_general(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let on = row(
            theme,
            "Typeahead",
            "The master switch. Off, nothing in any app is fixed, suggested or learned.",
            self.switch(
                theme,
                "enabled",
                self.settings.enabled,
                |e| e.settings.enabled = !e.settings.enabled,
                cx,
            ),
        );
        self.lock(false);
        let fullscreen = row(
            theme,
            "Work in full-screen apps",
            "Off by default: games, videos and presentations are left alone.",
            self.switch(
                theme,
                "in-fullscreen",
                self.settings.in_fullscreen,
                |e| e.settings.in_fullscreen = !e.settings.in_fullscreen,
                cx,
            ),
        );
        let apps = row(
            theme,
            "Leave these programs alone",
            "Program names separated by commas, for example keepass.exe. Terminals always are.",
            self.field_box(
                theme,
                Field::Apps,
                "apps",
                "keepass.exe, bank.exe",
                240.0,
                cx,
            ),
        );
        let boxes = row(
            theme,
            "Only work in text boxes",
            "Stays off where a program does not say that you are typing in a text box.",
            self.switch(
                theme,
                "text-boxes-only",
                self.settings.text_boxes_only,
                |e| e.settings.text_boxes_only = !e.settings.text_boxes_only,
                cx,
            ),
        );
        let allowed = self.settings.text_boxes_only.then(|| {
            row(
                theme,
                "Work in these programs anyway",
                "For programs that hide their text boxes, separated by commas.",
                self.field_box(
                    theme,
                    Field::AllowedApps,
                    "allowed-apps",
                    "soffice.bin, idea64.exe",
                    240.0,
                    cx,
                ),
            )
        });
        self.locked.set(false);
        #[cfg(windows)]
        let startup = {
            let on = startup::enabled();
            Some(row(
                theme,
                "Start with Windows",
                "Runs Typeahead when you sign in.",
                toggle(theme, "startup", on).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        if !startup::set(!on) {
                            this.notice = Some("Could not change the start-up setting.".into());
                        }
                        cx.notify();
                    },
                )),
            ))
        };
        #[cfg(not(windows))]
        let startup: Option<Div> = None;
        let data_path = Settings::path()
            .ok()
            .and_then(|p| p.parent().map(|d| d.display().to_string()))
            .unwrap_or_else(|| "an unknown place".into());
        div()
            .flex()
            .flex_col()
            .child(on)
            .child(fullscreen)
            .child(apps)
            .child(boxes)
            .children(allowed)
            .children(startup)
            .child(
                div()
                    .pt_5()
                    .text_size(px(12.5))
                    .text_color(theme.text_muted)
                    .child(format!(
                        "Everything stays on this computer. Nothing is sent anywhere. Your data lives in {data_path}."
                    )),
            )
    }
}
