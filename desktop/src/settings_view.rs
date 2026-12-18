//! The settings view: a sidebar of sections and one page of rows, in place of the writing page. Rows edit the settings
//! the tray app also reads (`settings.json`) and the editor's own look (`desktop.json`).

use engine::Store;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, KeyDownEvent, Stateful, div, prelude::*, px,
};

use engine::settings::Behaviour;

use crate::{Editor, MONO, Overlay, UI, icon, prefs::StripPlace, theme::Theme};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Suggestions,
    Prediction,
    Autocorrect,
    Learning,
    Shortcuts,
    Appearance,
    General,
}

impl Section {
    const ALL: [Section; 7] = [
        Section::Suggestions,
        Section::Prediction,
        Section::Autocorrect,
        Section::Learning,
        Section::Shortcuts,
        Section::Appearance,
        Section::General,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::Suggestions => "Suggestions",
            Section::Prediction => "Prediction",
            Section::Autocorrect => "Autocorrect",
            Section::Learning => "Learning",
            Section::Shortcuts => "Shortcuts",
            Section::Appearance => "Appearance",
            Section::General => "General",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Suggestions => "sparkles",
            Section::Prediction => "command",
            Section::Autocorrect => "check",
            Section::Learning => "book-open",
            Section::Shortcuts => "keyboard",
            Section::Appearance => "sun-moon",
            Section::General => "settings",
        }
    }
}

/// The text boxes on the settings pages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Search,
    NewWord,
    Apps,
    ShortName,
    ShortText,
}

#[derive(Default)]
pub struct Inputs {
    pub search: String,
    pub new_word: String,
    pub apps: String,
    pub short_name: String,
    pub short_text: String,
}

impl Inputs {
    fn of(&mut self, field: Field) -> &mut String {
        match field {
            Field::Search => &mut self.search,
            Field::NewWord => &mut self.new_word,
            Field::Apps => &mut self.apps,
            Field::ShortName => &mut self.short_name,
            Field::ShortText => &mut self.short_text,
        }
    }
}

/// `reg.exe` is enough for one value and keeps the registry API out of this program.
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

    /// Starts this program (the tray app) when you sign in.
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

/// A change a settings row makes to the editor.
type Change = fn(&mut Editor);

impl Editor {
    /// Saves everything the settings pages can change, and applies it to the session.
    pub fn persist(&mut self, cx: &mut Context<Self>) {
        self.save_prefs();
        if let Err(e) = self.core.save() {
            eprintln!("could not save settings: {e}");
        }
        self.apply_switches();
        cx.notify();
    }

    fn switch(
        &self,
        theme: &Theme,
        id: &'static str,
        on: bool,
        flip: Change,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.toggle(theme, id, on)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                flip(this);
                this.persist(cx);
            }))
    }

    fn choice(
        &self,
        theme: &Theme,
        options: Vec<(&'static str, bool, Change)>,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .gap_1()
            .children(options.into_iter().map(|(label, on, set)| {
                self.segment(theme, label, label, on).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        set(this);
                        this.persist(cx);
                    },
                ))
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
        let small = |name: &'static str,
                     label: &'static str,
                     step: fn(&mut Editor),
                     cx: &mut Context<Self>| {
            div()
                .id(gpui::SharedString::from(format!("{id}{name}")))
                .flex()
                .items_center()
                .justify_center()
                .size(px(24.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(theme.surface)
                .hover(|d| d.bg(theme.border_subtle))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    step(this);
                    this.persist(cx);
                }))
        };
        div()
            .flex()
            .items_center()
            .gap_2()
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
            Field::ShortName => &self.inputs.short_name,
            Field::ShortText => &self.inputs.short_text,
        }
        .clone();
        div()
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
            .cursor_text()
            .child(if text.is_empty() && !focused {
                div().text_color(theme.text_faint).child(placeholder)
            } else {
                div().child(if focused { format!("{text}|") } else { text })
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.field = Some(which);
                cx.notify();
            }))
    }

    pub fn settings_view(
        &mut self,
        theme: &Theme,
        section: Section,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sidebar = div()
            .flex_none()
            .w(px(200.0))
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .border_r_1()
            .border_color(theme.border_subtle)
            .child(
                div()
                    .id("back")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h(px(32.0))
                    .mb_2()
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .text_color(theme.text_muted)
                    .hover(|d| d.bg(theme.surface))
                    .child(icon("undo-2", 14.0, theme.text_muted))
                    .child("Back to writing")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.leave_settings();
                        cx.notify();
                    })),
            )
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
                        this.view = crate::View::Settings(s);
                        this.field = None;
                        cx.notify();
                    }))
            }));

        let page = match section {
            Section::Suggestions => self.page_suggestions(theme, cx),
            Section::Prediction => self.page_prediction(theme, cx),
            Section::Autocorrect => self.page_autocorrect(theme, cx),
            Section::Learning => self.page_learning(theme, cx),
            Section::Shortcuts => self.page_shortcuts(theme, cx),
            Section::Appearance => self.page_appearance(theme, cx),
            Section::General => self.page_general(theme, cx),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(sidebar)
            .child(
                // A plain block inside the scrolling box: in a flex row the page would be squeezed to the window height.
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
                                .child(page),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn page_suggestions(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let c = &self.core;
        let (strip, ghost) = (c.show_strip, c.ghost);
        let completion = self.row(
            theme,
            "Completion",
            "The strip of words, faint ghost text after the caret, or both.",
            self.choice(
                theme,
                vec![
                    ("Strip", strip && !ghost, |e| {
                        (e.core.show_strip, e.core.ghost) = (true, false)
                    }),
                    ("Ghost", !strip && ghost, |e| {
                        (e.core.show_strip, e.core.ghost) = (false, true)
                    }),
                    ("Both", strip && ghost, |e| {
                        (e.core.show_strip, e.core.ghost) = (true, true)
                    }),
                ],
                cx,
            ),
        );
        let count = self.row(
            theme,
            "Suggestions shown",
            "Tab takes the first, Alt+1 to Alt+5 the others.",
            self.number(
                theme,
                "count",
                self.core.suggestions.to_string(),
                (
                    |e| e.core.suggestions = e.core.suggestions.saturating_sub(1).max(1),
                    |e| e.core.suggestions = (e.core.suggestions + 1).min(5),
                ),
                cx,
            ),
        );
        let text_size = self.row(
            theme,
            "Suggestion text size",
            "Size of the words on the strip, here and in other apps.",
            self.number(
                theme,
                "text-size",
                self.core.text_size.to_string(),
                (
                    |e| e.core.text_size = e.core.text_size.saturating_sub(1).max(12),
                    |e| e.core.text_size = (e.core.text_size + 1).min(32),
                ),
                cx,
            ),
        );
        let ghost_size = self.row(
            theme,
            "Ghost text size",
            "Size of the faint text after the caret in other apps.",
            self.number(
                theme,
                "ghost-size",
                self.core.ghost_size.to_string(),
                (
                    |e| e.core.ghost_size = e.core.ghost_size.saturating_sub(1).max(12),
                    |e| e.core.ghost_size = (e.core.ghost_size + 1).min(32),
                ),
                cx,
            ),
        );
        let opacity = self.row(
            theme,
            "Ghost text strength",
            "How solid the faint text after the caret is, in percent.",
            self.number(
                theme,
                "ghost-opacity",
                self.core.ghost_opacity.to_string(),
                (
                    |e| e.core.ghost_opacity = e.core.ghost_opacity.saturating_sub(10).max(20),
                    |e| e.core.ghost_opacity = (e.core.ghost_opacity + 10).min(100),
                ),
                cx,
            ),
        );
        let place = self.row(
            theme,
            "Strip position",
            "In this editor: under the line you type, or fixed at the bottom.",
            self.choice(
                theme,
                vec![
                    ("Under line", self.prefs.strip == StripPlace::Line, |e| {
                        e.prefs.strip = StripPlace::Line
                    }),
                    ("Pinned", self.prefs.strip == StripPlace::Pinned, |e| {
                        e.prefs.strip = StripPlace::Pinned
                    }),
                ],
                cx,
            ),
        );
        let dark = self.row(
            theme,
            "Dark strip",
            "In other apps. Off gives a white strip.",
            self.switch(
                theme,
                "dark-strip",
                self.core.dark,
                |e| e.core.dark = !e.core.dark,
                cx,
            ),
        );
        div()
            .flex()
            .flex_col()
            .child(completion)
            .child(count)
            .child(text_size)
            .child(ghost_size)
            .child(opacity)
            .child(place)
            .child(dark)
    }

    fn page_prediction(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let behaviour = self.core.behaviour;
        let style = self.row(
            theme,
            "Behaviour",
            "Careful: only slips it knows, a next word only when sure. Balanced: the default. Eager: fixes any word one clear edit away and offers the next word readily.",
            self.choice(
                theme,
                vec![
                    ("Careful", behaviour == Behaviour::Careful, |e| e.core.behaviour = Behaviour::Careful),
                    ("Balanced", behaviour == Behaviour::Balanced, |e| e.core.behaviour = Behaviour::Balanced),
                    ("Eager", behaviour == Behaviour::Eager, |e| e.core.behaviour = Behaviour::Eager),
                ],
                cx,
            ),
        );
        let letters = self.row(
            theme,
            "Letters before completing",
            "How much of a word you type before it is completed.",
            self.number(
                theme,
                "letters",
                self.core.min_letters.to_string(),
                (
                    |e| e.core.min_letters = e.core.min_letters.saturating_sub(1).max(1),
                    |e| e.core.min_letters = (e.core.min_letters + 1).min(4),
                ),
                cx,
            ),
        );
        let next = self.row(
            theme,
            "Suggest the next word",
            "After a space, offer the likely next word.",
            self.switch(
                theme,
                "next",
                self.core.next_word,
                |e| e.core.next_word = !e.core.next_word,
                cx,
            ),
        );
        let hinglish = self.row(
            theme,
            "Hinglish words",
            "Suggest and keep Hindi written in English letters. English always comes first.",
            self.switch(
                theme,
                "hinglish",
                self.core.hinglish,
                |e| e.core.hinglish = !e.core.hinglish,
                cx,
            ),
        );
        let banglish = self.row(
            theme,
            "Banglish words",
            "Suggest and keep Bengali written in English letters. English always comes first.",
            self.switch(
                theme,
                "banglish",
                self.core.banglish,
                |e| e.core.banglish = !e.core.banglish,
                cx,
            ),
        );
        let emoji = self.row(
            theme,
            "Suggest emoji",
            "Type lol, love or thanks and the strip offers 😂, ❤️ or 🙏 after the word suggestions. Type ; and a name, like ;crying face, to search them all.",
            self.switch(theme, "emoji", self.core.emoji, |e| e.core.emoji = !e.core.emoji, cx),
        );
        div()
            .flex()
            .flex_col()
            .child(style)
            .child(letters)
            .child(next)
            .child(hinglish)
            .child(banglish)
            .child(emoji)
    }

    fn page_autocorrect(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let typos = self.row(
            theme,
            "Fix clear typos",
            "When you finish a word. Backspace right after undoes it.",
            self.switch(
                theme,
                "typos",
                self.core.autocorrect,
                |e| e.core.autocorrect = !e.core.autocorrect,
                cx,
            ),
        );
        let caps = self.row(
            theme,
            "Capitalise new sentences",
            "After . ! or ? and after Enter, in other apps.",
            self.switch(
                theme,
                "caps",
                self.core.capitalise,
                |e| e.core.capitalise = !e.core.capitalise,
                cx,
            ),
        );
        let grammar = self.row(
            theme,
            "Fix common grammar slips",
            "a apple, your welcome, its not, the the, could of. In other apps.",
            self.switch(
                theme,
                "grammar",
                self.core.grammar,
                |e| e.core.grammar = !e.core.grammar,
                cx,
            ),
        );
        let highlight = self.row(
            theme,
            "Highlight fixes",
            "A brief underline on the word that changed, in this editor.",
            self.switch(
                theme,
                "highlight",
                self.prefs.highlight_fixes,
                |e| e.prefs.highlight_fixes = !e.prefs.highlight_fixes,
                cx,
            ),
        );
        div()
            .flex()
            .flex_col()
            .child(typos)
            .child(caps)
            .child(grammar)
            .child(highlight)
    }

    fn page_learning(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let learn = self.row(
            theme,
            "Learn from what I type",
            "Finished lines teach it your words and phrases. Password fields are never read.",
            self.switch(
                theme,
                "learn",
                self.core.learn,
                |e| e.core.learn = !e.core.learn,
                cx,
            ),
        );
        let import = self.row(
            theme,
            "Import notes",
            "Learn from text or Markdown files.",
            self.button(theme, "import", "Choose files", false)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.import(cx))),
        );
        let apps = self.row(
            theme,
            "Leave these programs alone",
            "Program names separated by commas, for example keepass.exe.",
            self.field_box(
                theme,
                Field::Apps,
                "apps",
                "keepass.exe, bank.exe",
                240.0,
                cx,
            ),
        );
        let query = self.inputs.search.to_lowercase();
        let words: Vec<String> = self
            .session
            .adopted_words()
            .into_iter()
            .filter(|w| w.contains(&query))
            .take(40)
            .map(String::from)
            .collect();
        let rows = words
            .into_iter()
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
                                this.session.forget(&target);
                                cx.notify();
                            })),
                    )
            })
            .collect::<Vec<_>>();
        let words_box = div()
            .flex()
            .flex_col()
            .gap_2()
            .py_2()
            .child(
                div()
                    .text_size(px(14.0))
                    .child("My words"),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_faint)
                    .child("Words you taught it are never changed. Type a word and press Enter to add one."),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(self.field_box(theme, Field::NewWord, "new-word", "Add a word", 200.0, cx))
                    .child(self.field_box(theme, Field::Search, "search", "Search my words", 200.0, cx)),
            )
            .child(div().flex().flex_col().children(rows));
        let clear = self.row(
            theme,
            "Clear personal data",
            "Forget everything learned about you.",
            self.button(theme, "clear", "Clear…", false)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.overlay = Overlay::ConfirmClear;
                    cx.notify();
                })),
        );
        div()
            .flex()
            .flex_col()
            .child(learn)
            .child(import)
            .child(apps)
            .child(words_box)
            .child(clear)
    }

    fn page_shortcuts(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let list = self
            .core
            .shortcuts
            .iter()
            .map(|(name, text)| (name.clone(), text.clone()))
            .collect::<Vec<_>>();
        let rows = list
            .into_iter()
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
                            .w(px(100.0))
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
                                this.core.shortcuts.remove(&target);
                                this.persist(cx);
                            })),
                    )
            })
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .pt_2()
                    .text_size(px(12.5))
                    .text_color(theme.text_muted)
                    .child("Type ;name and a space and it becomes the text, in every app. For example ;email."),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.field_box(theme, Field::ShortName, "short-name", "name, e.g. email", 140.0, cx))
                    .child(self.field_box(theme, Field::ShortText, "short-text", "Text to insert (Enter adds)", 280.0, cx)),
            )
            .child(div().flex().flex_col().children(rows))
    }

    fn page_appearance(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mode = self.row(
            theme,
            "Theme",
            "Light, dark or follow the system.",
            self.choice(
                theme,
                vec![
                    (
                        "System",
                        self.prefs.mode == crate::theme::Mode::System,
                        |e| e.prefs.mode = crate::theme::Mode::System,
                    ),
                    ("Light", self.prefs.mode == crate::theme::Mode::Light, |e| {
                        e.prefs.mode = crate::theme::Mode::Light
                    }),
                    ("Dark", self.prefs.mode == crate::theme::Mode::Dark, |e| {
                        e.prefs.mode = crate::theme::Mode::Dark
                    }),
                ],
                cx,
            ),
        );
        let font = self.row(
            theme,
            "Writing font",
            "Literata (serif) or Inter.",
            self.choice(
                theme,
                vec![
                    ("Literata", self.prefs.serif, |e| e.prefs.serif = true),
                    ("Inter", !self.prefs.serif, |e| e.prefs.serif = false),
                ],
                cx,
            ),
        );
        let size = self.row(
            theme,
            "Font size",
            "Writing text size in pixels.",
            self.number(
                theme,
                "font-size",
                format!("{:.0}", self.prefs.font_size),
                (
                    |e| e.prefs.font_size = (e.prefs.font_size - 1.0).clamp(14.0, 26.0),
                    |e| e.prefs.font_size = (e.prefs.font_size + 1.0).clamp(14.0, 26.0),
                ),
                cx,
            ),
        );
        let width = self.row(
            theme,
            "Line width",
            "Characters per line.",
            self.number(
                theme,
                "line-width",
                format!("{:.0}", self.prefs.line_chars),
                (
                    |e| e.prefs.line_chars = (e.prefs.line_chars - 5.0).clamp(45.0, 95.0),
                    |e| e.prefs.line_chars = (e.prefs.line_chars + 5.0).clamp(45.0, 95.0),
                ),
                cx,
            ),
        );
        let focus = self.row(
            theme,
            "Focus mode",
            "Dim every paragraph but the one you are in.",
            self.switch(
                theme,
                "focus",
                self.prefs.focus,
                |e| e.prefs.focus = !e.prefs.focus,
                cx,
            ),
        );
        let motion = self.row(
            theme,
            "Reduce motion",
            "No fades, slides or blinking caret.",
            self.switch(
                theme,
                "motion",
                self.prefs.reduce_motion,
                |e| e.prefs.reduce_motion = !e.prefs.reduce_motion,
                cx,
            ),
        );
        div()
            .flex()
            .flex_col()
            .child(mode)
            .child(font)
            .child(size)
            .child(width)
            .child(focus)
            .child(motion)
    }

    fn page_general(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let on = self.row(
            theme,
            "Suggest while I type",
            "Everything at once in other apps: suggestions, autocorrect and learning.",
            self.switch(
                theme,
                "enabled",
                self.core.enabled,
                |e| e.core.enabled = !e.core.enabled,
                cx,
            ),
        );
        let fullscreen = self.row(
            theme,
            "Suggest in full-screen apps",
            "Off by default: games, videos and presentations are left alone.",
            self.switch(
                theme,
                "in-fullscreen",
                self.core.in_fullscreen,
                |e| e.core.in_fullscreen = !e.core.in_fullscreen,
                cx,
            ),
        );
        #[cfg(windows)]
        let startup = {
            let on = startup::enabled();
            Some(self.row(
                theme,
                "Start with Windows",
                "Runs the tray app when you sign in.",
                self.toggle(theme, "startup", on).on_click(cx.listener(
                    move |_, _: &ClickEvent, _, cx| {
                        startup::set(!on);
                        cx.notify();
                    },
                )),
            ))
        };
        #[cfg(not(windows))]
        let startup: Option<Div> = None;
        let data_path = Store::default_path()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "an unknown place".into());
        div()
            .flex()
            .flex_col()
            .child(on)
            .child(fullscreen)
            .children(startup)
            .child(
                div()
                    .pt_5()
                    .text_size(px(12.5))
                    .text_color(theme.text_muted)
                    .child(format!(
                        "Everything stays on this computer. Nothing is sent anywhere. Your data lives at {data_path}."
                    )),
            )
    }

    pub fn leave_settings(&mut self) {
        self.view = crate::View::Write;
        self.field = None;
    }

    pub fn open_settings(&mut self) {
        if !matches!(self.view, crate::View::Settings(_)) {
            self.view = crate::View::Settings(Section::Suggestions);
        }
        self.field = None;
    }

    pub fn on_settings_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        if k.key == "escape" {
            if self.field.take().is_none() {
                self.leave_settings();
            }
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
            self.core.excluded_apps = self
                .inputs
                .apps
                .split(',')
                .map(|a| a.trim().to_lowercase())
                .filter(|a| !a.is_empty())
                .collect();
            self.persist(cx);
        }
        cx.notify();
    }

    fn submit(&mut self, field: Field) {
        match field {
            Field::NewWord => {
                let word = std::mem::take(&mut self.inputs.new_word);
                if !word.trim().is_empty() {
                    self.session.add_word(word.trim());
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
                    self.field = Some(if name.is_empty() {
                        Field::ShortName
                    } else {
                        Field::ShortText
                    });
                    return;
                }
                self.core.shortcuts.insert(name, text);
                self.inputs.short_name.clear();
                self.inputs.short_text.clear();
                self.field = Some(Field::ShortName);
                if let Err(e) = self.core.save() {
                    eprintln!("could not save settings: {e}");
                }
            }
            Field::Search | Field::Apps => {}
        }
    }
}
