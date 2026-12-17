#![cfg_attr(windows, windows_subsystem = "windows")]

mod assets;
mod prefs;
mod theme;

use std::{
    process::ExitCode,
    time::{Duration, Instant},
};

use engine::{Session, Store, Suggestion, base, dictionary::Dictionary};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context,
    FocusHandle, FontWeight, HighlightStyle, KeyDownEvent, PathPromptOptions, ScrollHandle,
    SharedString, StyledText, TitlebarOptions, UnderlineStyle, Window, WindowBounds,
    WindowControlArea, WindowOptions, div, ease_out_quint, point, prelude::*, px, relative, size,
    svg,
};
use gpui_platform::application;
use prefs::{Completion, Prefs, StripPlace};
use theme::Theme;

const CARET: &str = "|";
const BLINK: Duration = Duration::from_millis(530);
const FIX_FLASH: Duration = Duration::from_millis(600);
const STATUS_HIDE: Duration = Duration::from_millis(1800);
const FADE: Duration = Duration::from_millis(140);
const UI: &str = "Inter";
const SERIF: &str = "Literata";
const MONO: &str = "JetBrains Mono";

enum Overlay {
    None,
    Welcome,
    Palette { query: String, selected: usize },
    Settings { words: String },
    ConfirmClear,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Command {
    Theme,
    Strip,
    Completion,
    Focus,
    MyWords,
    Import,
    Settings,
    Clear,
}

const COMMANDS: [(Command, &str, &str); 8] = [
    (Command::Theme, "Switch theme", "sun-moon"),
    (Command::Strip, "Move the suggestion strip", "keyboard"),
    (Command::Completion, "Strip, ghost text or both", "sparkles"),
    (Command::Focus, "Toggle focus mode", "sparkles"),
    (Command::MyWords, "Open my words", "book-open"),
    (Command::Import, "Import notes to learn from", "book-open"),
    (Command::Settings, "Open settings", "settings"),
    (Command::Clear, "Clear personal data", "x"),
];

struct Editor {
    session: Session,
    focus: FocusHandle,
    scroll: ScrollHandle,
    prefs: Prefs,
    overlay: Overlay,
    /// Bumped whenever the text may have changed, so suggestions are computed once per change and not on every frame.
    rev: u64,
    cache: Option<(u64, Vec<Suggestion>)>,
    last_key: Instant,
    fixed_at: Option<Instant>,
    notice: Option<(String, Instant)>,
    trace: bool,
}

fn icon(name: &str, size_px: f32, color: gpui::Rgba) -> impl IntoElement {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(px(size_px))
        .text_color(color)
        .flex_none()
}

impl Editor {
    fn theme(&self, window: &Window) -> Theme {
        Theme::resolve(self.prefs.mode, window.appearance())
    }

    fn touch(&mut self) {
        self.rev += 1;
        self.last_key = Instant::now();
    }

    fn save_prefs(&self) {
        self.prefs.save();
    }

    /// The latest suggestions computed; they trail the text by a few milliseconds while a new batch is being worked out.
    fn suggestions(&self) -> &[Suggestion] {
        self.cache
            .as_ref()
            .map_or(&[], |(_, found)| found.as_slice())
    }

    /// True when the suggestions are for the text as it is now (ghost text must not show letters for an older word).
    fn fresh(&self) -> bool {
        self.cache.as_ref().is_some_and(|(rev, _)| *rev == self.rev)
    }

    /// The text changed: work out new suggestions on another thread, so typing never waits for the language model.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.touch();
        let (job, rev, trace) = (self.session.suggestion_job(5), self.rev, self.trace);
        cx.spawn(async move |this, cx| {
            let started = Instant::now();
            let found = cx
                .background_executor()
                .spawn(async move { job.run() })
                .await;
            if trace {
                eprintln!(
                    "suggestions: {:.2} ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
            this.update(cx, |this, cx| {
                if this.rev == rev {
                    this.cache = Some((rev, found));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn say(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    fn accept(&mut self, n: usize, cx: &mut Context<Self>) {
        if self.session.accept(n) {
            self.changed(cx);
        }
    }

    fn undo_fix(&mut self, cx: &mut Context<Self>) {
        self.session.backspace();
        self.fixed_at = None;
        self.changed(cx);
    }

    fn run(&mut self, command: Command, cx: &mut Context<Self>) {
        self.overlay = Overlay::None;
        match command {
            Command::Theme => self.prefs.mode = self.prefs.mode.next(),
            Command::Strip => {
                self.prefs.strip = match self.prefs.strip {
                    StripPlace::Line => StripPlace::Pinned,
                    StripPlace::Pinned => StripPlace::Line,
                }
            }
            Command::Completion => {
                self.prefs.completion = match self.prefs.completion {
                    Completion::Both => Completion::Strip,
                    Completion::Strip => Completion::Ghost,
                    Completion::Ghost => Completion::Both,
                }
            }
            Command::Focus => self.prefs.focus = !self.prefs.focus,
            Command::MyWords | Command::Settings => {
                self.overlay = Overlay::Settings {
                    words: String::new(),
                }
            }
            Command::Import => self.import(cx),
            Command::Clear => self.overlay = Overlay::ConfirmClear,
        }
        self.save_prefs();
        cx.notify();
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Learn from these".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let mut words = 0;
                for path in paths {
                    match std::fs::read_to_string(&path) {
                        Ok(text) => {
                            let text = if path.extension().is_some_and(|e| e == "md") {
                                engine::markdown::to_prose(&text)
                            } else {
                                text
                            };
                            words += this.session.import(&text);
                        }
                        Err(e) => eprintln!("could not read {}: {e}", path.display()),
                    }
                }
                this.say(format!("Learned from {words} words"));
                this.changed(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let started = Instant::now();
        let k = &ev.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        if ctrl && k.key == "k" {
            self.overlay = Overlay::Palette {
                query: String::new(),
                selected: 0,
            };
            cx.notify();
            return;
        }
        if ctrl && k.key == "," {
            self.overlay = Overlay::Settings {
                words: String::new(),
            };
            cx.notify();
            return;
        }
        if !matches!(self.overlay, Overlay::None) {
            self.on_overlay_key(ev, cx);
            return;
        }
        let digit = k.key.parse::<usize>().ok().filter(|n| (1..=5).contains(n));
        match (k.key.as_str(), ctrl) {
            ("enter", _) => self.session.newline(),
            ("backspace", _) => {
                let undoing = self.session.last_correction().is_some();
                self.session.backspace();
                if undoing {
                    self.fixed_at = None;
                }
            }
            ("tab", _) | ("right", false) => {
                if self.prefs.completion == Completion::Strip && k.key == "right" {
                    return;
                }
                self.accept(0, cx);
            }
            ("z", true) => self.session.undo(),
            ("s", true) => self.session.save(),
            ("c", true) => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.session.text().to_string()))
            }
            ("v", true) => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.session.insert(&text);
                }
            }
            (_, _) if digit.is_some() && (ctrl || k.modifiers.alt) => {
                self.accept(digit.unwrap_or(1) - 1, cx);
            }
            (_, false) if !k.modifiers.alt => match &k.key_char {
                Some(ch) => {
                    self.session.insert(ch);
                    if self.session.last_correction().is_some() {
                        self.fixed_at = Some(Instant::now());
                    }
                }
                None => return,
            },
            _ => return,
        }
        self.changed(cx);
        if self.trace {
            eprintln!("key: {:.2} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        cx.notify();
    }

    fn on_overlay_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.key == "escape" {
            if matches!(self.overlay, Overlay::Welcome) {
                self.finish_welcome();
            }
            self.overlay = Overlay::None;
            cx.notify();
            return;
        }
        let typed = match (&k.key_char, k.modifiers.control || k.modifiers.platform) {
            (Some(ch), false) => Some(ch.clone()),
            _ => None,
        };
        match &mut self.overlay {
            Overlay::Palette { query, selected } => match k.key.as_str() {
                "down" => *selected += 1,
                "up" => *selected = selected.saturating_sub(1),
                "backspace" => {
                    query.pop();
                    *selected = 0;
                }
                "enter" => {
                    let shown = filter_commands(query);
                    let at = (*selected).min(shown.len().saturating_sub(1));
                    if let Some((command, _, _)) = shown.get(at) {
                        let command = *command;
                        self.run(command, cx);
                        return;
                    }
                }
                _ => {
                    if let Some(ch) = typed {
                        query.push_str(&ch);
                        *selected = 0;
                    }
                }
            },
            Overlay::Settings { words } => match k.key.as_str() {
                "backspace" => {
                    words.pop();
                }
                _ => {
                    if let Some(ch) = typed {
                        words.push_str(&ch);
                    }
                }
            },
            Overlay::ConfirmClear => {
                if k.key == "enter" {
                    self.session.clear_personal();
                    self.say("Personal data cleared");
                    self.overlay = Overlay::None;
                    self.changed(cx);
                }
            }
            Overlay::Welcome => {
                if k.key == "enter" {
                    self.finish_welcome();
                    self.overlay = Overlay::None;
                }
            }
            Overlay::None => {}
        }
        cx.notify();
    }

    fn finish_welcome(&mut self) {
        self.prefs.welcomed = true;
        self.save_prefs();
    }

    fn apply_switches(&mut self) {
        self.session.set_autocorrect(self.prefs.autocorrect);
        self.session.set_learning(self.prefs.learn);
    }

    /// The last line with the caret, a flash on a word just corrected, and the top suggestion's rest as faint ghost text.
    fn current_line(&mut self, theme: &Theme, caret_on: bool) -> StyledText {
        let ghost_wanted = self.prefs.completion != Completion::Strip && self.fresh();
        let top = self.suggestions().first().map(|s| s.text.clone());
        let flashing =
            self.prefs.highlight_fixes && self.fixed_at.is_some_and(|at| at.elapsed() < FIX_FLASH);
        let fixed = self
            .session
            .last_correction()
            .filter(|_| flashing)
            .map(|(_, fixed)| fixed.to_string());
        let text = self.session.text();
        let line = &text[text.rfind('\n').map_or(0, |i| i + 1)..];
        let typed = line
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '\'')
            .count();
        let ghost: String = match (&top, ghost_wanted) {
            (Some(s), true) => s.chars().skip(typed).collect(),
            _ => String::new(),
        };
        let caret_end = line.len() + CARET.len();
        let mut highlights = Vec::new();
        if let Some(start) = fixed
            .as_deref()
            .and_then(|f| line.rfind(f).map(|s| (s, f.len())))
        {
            highlights.push((
                start.0..start.0 + start.1,
                HighlightStyle {
                    background_color: Some(theme.accent_soft),
                    underline: Some(UnderlineStyle {
                        thickness: px(1.5),
                        color: Some(theme.accent.into()),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            ));
        }
        highlights.push((
            line.len()..caret_end,
            HighlightStyle {
                color: Some(
                    if caret_on {
                        theme.accent
                    } else {
                        gpui::rgba(0)
                    }
                    .into(),
                ),
                ..Default::default()
            },
        ));
        if !ghost.is_empty() {
            highlights.push((
                caret_end..caret_end + ghost.len(),
                HighlightStyle {
                    color: Some(theme.text_faint.into()),
                    ..Default::default()
                },
            ));
        }
        StyledText::new(format!("{line}{CARET}{ghost}")).with_highlights(highlights)
    }

    fn chip(
        &self,
        theme: &Theme,
        id: (&'static str, usize),
        hint: String,
        label: String,
        best: bool,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(30.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .when(best, |d| {
                d.bg(theme.surface_raised)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .text_color(theme.text)
                    .font_weight(FontWeight::MEDIUM)
            })
            .when(!best, |d| d.text_color(theme.text_muted))
            .hover(|d| d.bg(theme.surface_raised))
            .child(
                div()
                    .font_family(MONO)
                    .text_size(px(10.5))
                    .text_color(theme.text_faint)
                    .child(hint),
            )
            .child(div().font_family(UI).text_size(px(13.0)).child(label))
    }

    fn strip(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.prefs.completion == Completion::Ghost {
            return None;
        }
        let count = self.prefs.suggestions;
        let found: Vec<String> = self
            .suggestions()
            .iter()
            .take(count)
            .map(|s| s.text.clone())
            .collect();
        let correction = self
            .session
            .last_correction()
            .map(|(original, _)| original.to_string());
        let unknown = self.session.unknown_word();
        if found.is_empty() && correction.is_none() && unknown.is_none() {
            return None;
        }
        // The best one sits in the middle, the alternatives alternate to its left and right.
        let mut order: Vec<usize> = Vec::new();
        for rank in 0..found.len() {
            if rank == 0 || rank % 2 == 0 {
                order.push(rank);
            } else {
                order.insert(0, rank);
            }
        }
        let mut row = div().flex().items_center().gap_1();
        if let Some(original) = correction {
            row = row.child(
                self.chip(
                    theme,
                    ("keep", 0),
                    String::new(),
                    format!("keep “{original}”"),
                    false,
                )
                .child(icon("undo-2", 14.0, theme.text_muted))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.undo_fix(cx);
                    cx.notify();
                })),
            );
        } else if let Some(word) = unknown {
            let label = format!("add “{word}”");
            row = row.child(
                self.chip(theme, ("add", 0), String::new(), label, false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.session.add_word(&word);
                        this.changed(cx);
                        cx.notify();
                    })),
            );
        }
        for rank in order {
            let word = found[rank].clone();
            row = row.child(
                self.chip(
                    theme,
                    ("suggest", rank),
                    (rank + 1).to_string(),
                    word,
                    rank == 0,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.accept(rank, cx);
                    cx.notify();
                })),
            );
        }
        let strip = div().flex().justify_center().py_3().child(row);
        Some(if self.prefs.reduce_motion {
            strip.into_any_element()
        } else {
            strip
                .with_animation(
                    SharedString::from(format!("strip-{}", !found.is_empty())),
                    Animation::new(FADE).with_easing(ease_out_quint()),
                    |el, t| el.opacity(t).mt(px(4.0 * (1.0 - t))),
                )
                .into_any_element()
        })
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
                    .font_family(UI)
                    .text_size(px(12.0))
                    .text_color(theme.text_muted)
                    .child("Typeahead"),
            )
            .child(
                button("theme", "sun-moon", None).on_click(cx.listener(|this, _, _, cx| {
                    this.run(Command::Theme, cx);
                })),
            )
            .child(
                button("palette", "command", None).on_click(cx.listener(|this, _, _, cx| {
                    this.overlay = Overlay::Palette {
                        query: String::new(),
                        selected: 0,
                    };
                    cx.notify();
                })),
            )
            .child(
                button("settings", "settings", None).on_click(cx.listener(|this, _, _, cx| {
                    this.run(Command::Settings, cx);
                })),
            )
            .when(cfg!(windows), |bar| {
                bar.child(button("min", "minus", Some(WindowControlArea::Min)))
                    .child(button("max", "square", Some(WindowControlArea::Max)))
                    .child(button("close", "x", Some(WindowControlArea::Close)))
            })
    }

    fn status_bar(&self, theme: &Theme, quiet: bool) -> impl IntoElement {
        let words = self.session.text().split_whitespace().count();
        let text = match &self.notice {
            Some((text, at)) if at.elapsed() < Duration::from_secs(4) => text.clone(),
            _ => format!(
                "{words} {} · {} words known",
                if words == 1 { "word" } else { "words" },
                self.session.vocab_size()
            ),
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .flex_none()
            .h(px(30.0))
            .px_5()
            .font_family(UI)
            .text_size(px(11.0))
            .text_color(theme.text_faint)
            .opacity(if quiet { 0.0 } else { 1.0 })
            .child(text)
            .child(self.prefs.mode.label())
    }
}

fn filter_commands(query: &str) -> Vec<(Command, &'static str, &'static str)> {
    let q = query.to_lowercase();
    COMMANDS
        .iter()
        .filter(|(_, label, _)| label.to_lowercase().contains(&q))
        .copied()
        .collect()
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme(window);
        let idle = self.last_key.elapsed();
        let caret_on = idle < BLINK
            || self.prefs.reduce_motion
            || (idle.as_millis() / BLINK.as_millis()) % 2 == 0;
        let typing = idle < STATUS_HIDE && matches!(self.overlay, Overlay::None);
        let font = if self.prefs.serif { SERIF } else { UI };
        let measure = px(self.prefs.line_chars * self.prefs.font_size * 0.52);
        let line_current = self.current_line(&theme, caret_on);
        let line_height = px(self.prefs.font_size * 1.6);

        let finished: Vec<String> = self
            .session
            .text()
            .split('\n')
            .map(str::to_string)
            .collect();
        let finished = &finished[..finished.len() - 1];
        let blank = self.session.text().is_empty();

        let mut page = div().flex().flex_col().w_full().max_w(measure);
        for line in finished {
            page = page.child(
                div()
                    .min_h(line_height)
                    .text_color(if self.prefs.focus {
                        theme.text_faint
                    } else {
                        theme.text
                    })
                    .child(if line.is_empty() {
                        " ".to_string()
                    } else {
                        line.clone()
                    }),
            );
        }
        page = page.child(
            div()
                .min_h(line_height)
                .text_color(theme.text)
                .child(line_current),
        );
        if blank {
            page = page.child(
                div()
                    .text_color(theme.text_faint)
                    .child("Start writing. Tab takes the best suggestion."),
            );
        }
        let strip = self.strip(&theme, cx);
        let mut pinned = None;
        match (self.prefs.strip, strip) {
            (StripPlace::Line, Some(strip)) => page = page.child(strip),
            (StripPlace::Pinned, strip) => pinned = strip,
            _ => {}
        }
        // Keep the line being typed in view.
        let max = self.scroll.max_offset();
        self.scroll.set_offset(point(px(0.0), -max.y));

        let body = div()
            .id("page")
            .flex_1()
            .flex()
            .justify_center()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px_8()
            .pt_8()
            .pb(px(120.0))
            .font_family(font)
            .text_size(px(self.prefs.font_size))
            .line_height(relative(1.6))
            .child(page);

        let root = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev, _window, cx| this.on_key(ev, cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(UI)
            .child(self.title_bar(&theme, cx))
            .child(body)
            .child(self.status_bar(&theme, typing));
        let root = match pinned {
            Some(strip) => root.child(
                div()
                    .absolute()
                    .bottom(px(34.0))
                    .left_0()
                    .right_0()
                    .child(strip),
            ),
            None => root,
        };
        match self.overlay_view(&theme, cx) {
            Some(overlay) => root.child(overlay),
            None => root,
        }
    }
}

impl Editor {
    fn overlay_view(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = |width: f32| {
            div()
                .w(px(width))
                .flex()
                .flex_col()
                .rounded(px(12.0))
                .border_1()
                .border_color(theme.border_subtle)
                .bg(theme.surface_raised)
                .shadow_lg()
                .overflow_hidden()
                .font_family(UI)
        };
        let scrim = |content: AnyElement, top: f32| {
            div()
                .absolute()
                .size_full()
                .flex()
                .justify_center()
                .items_start()
                .pt(px(top))
                .bg(gpui::rgba(0x00000066))
                .child(content)
                .into_any_element()
        };
        match &self.overlay {
            Overlay::None => None,
            Overlay::Palette { query, selected } => {
                let shown = filter_commands(query);
                let selected = (*selected).min(shown.len().saturating_sub(1));
                let rows = shown.iter().enumerate().map(|(i, (command, label, name))| {
                    let command = *command;
                    div()
                        .id(("command", i))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .h(px(36.0))
                        .cursor_pointer()
                        .when(i == selected, |d| d.bg(theme.accent_soft))
                        .child(icon(name, 16.0, theme.text_muted))
                        .child(div().text_size(px(13.0)).child(*label))
                        .on_click(cx.listener(move |this, _, _, cx| this.run(command, cx)))
                });
                let query_text = if query.is_empty() {
                    div().text_color(theme.text_faint).child("Type a command")
                } else {
                    div().child(query.clone())
                };
                Some(scrim(
                    panel(520.0)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .px_4()
                                .h(px(46.0))
                                .border_b_1()
                                .border_color(theme.border_subtle)
                                .text_size(px(14.0))
                                .child(icon("search", 16.0, theme.text_muted))
                                .child(query_text),
                        )
                        .child(div().flex().flex_col().py_1().children(rows))
                        .into_any_element(),
                    110.0,
                ))
            }
            Overlay::Settings { words } => {
                let words = words.clone();
                Some(scrim(self.settings_panel(theme, words, cx), 50.0))
            }
            Overlay::ConfirmClear => Some(scrim(
                panel(420.0)
                    .p_5()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Clear personal data?"),
                    )
                    .child(div().text_size(px(13.0)).text_color(theme.text_muted).child(
                        "Everything it learned from you and your adopted words are removed. The built-in dictionary stays.",
                    ))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .justify_end()
                            .child(self.button(theme, "cancel", "Cancel", false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.overlay = Overlay::None;
                                    cx.notify();
                                }),
                            ))
                            .child(self.button(theme, "confirm-clear", "Clear (Enter)", true).bg(theme.danger).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.session.clear_personal();
                                    this.say("Personal data cleared");
                                    this.overlay = Overlay::None;
                                    this.changed(cx);
                                    cx.notify();
                                }),
                            )),
                    )
                    .into_any_element(),
                140.0,
            )),
            Overlay::Welcome => Some(scrim(
                panel(520.0)
                    .p_6()
                    .gap_4()
                    .child(
                        div()
                            .font_family(SERIF)
                            .text_size(px(24.0))
                            .child("Write. It learns how you write."),
                    )
                    .child(div().text_size(px(13.0)).text_color(theme.text_muted).child(
                        "Suggestions and autocorrect appear as you type, and everything stays on this computer.",
                    ))
                    .child(div().flex().flex_col().gap_2().children([
                        ("Tab", "take the best suggestion"),
                        ("Backspace", "right after a fix: undo it and keep your word"),
                        ("Ctrl+K", "every command in one place"),
                    ].map(|(keys, what)| {
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(90.0))
                                    .font_family(MONO)
                                    .text_size(px(12.0))
                                    .child(keys),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(theme.text_muted)
                                    .child(what),
                            )
                    })))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .justify_end()
                            .child(
                                self.button(theme, "welcome-import", "Import my notes", false)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.finish_welcome();
                                        this.overlay = Overlay::None;
                                        this.import(cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                self.button(theme, "welcome-start", "Start writing", true)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.finish_welcome();
                                        this.overlay = Overlay::None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element(),
                110.0,
            )),
        }
    }

    fn button(
        &self,
        theme: &Theme,
        id: &'static str,
        label: &'static str,
        primary: bool,
    ) -> gpui::Stateful<gpui::Div> {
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
            .when(primary, |d| d.bg(theme.accent).text_color(theme.bg))
            .when(!primary, |d| {
                d.bg(theme.surface)
                    .text_color(theme.text)
                    .hover(|d| d.bg(theme.border_subtle))
            })
            .child(label)
    }

    fn toggle(&self, theme: &Theme, id: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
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

    fn segment(
        &self,
        theme: &Theme,
        id: &'static str,
        label: &'static str,
        on: bool,
    ) -> gpui::Stateful<gpui::Div> {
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

    fn row(
        &self,
        theme: &Theme,
        label: &'static str,
        hint: &'static str,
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
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(13.0)).child(label))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme.text_faint)
                            .child(hint),
                    ),
            )
            .child(control)
    }

    fn stepper(
        &self,
        theme: &Theme,
        ids: (&'static str, &'static str),
        value: String,
        cx: &mut Context<Self>,
        change: fn(&mut Prefs, bool),
    ) -> impl IntoElement + use<> {
        let small = |name: &'static str, label: &'static str, up: bool, cx: &mut Context<Self>| {
            div()
                .id(name)
                .flex()
                .items_center()
                .justify_center()
                .size(px(24.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(theme.surface)
                .hover(|d| d.bg(theme.border_subtle))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    change(&mut this.prefs, up);
                    this.save_prefs();
                    cx.notify();
                }))
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(small(ids.0, "−", false, cx))
            .child(
                div()
                    .w(px(36.0))
                    .flex()
                    .justify_center()
                    .font_family(MONO)
                    .text_size(px(12.0))
                    .child(value),
            )
            .child(small(ids.1, "+", true, cx))
    }

    fn settings_panel(
        &mut self,
        theme: &Theme,
        words_query: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.prefs.clone();
        let section = |title: &'static str| {
            div()
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_muted)
                .pt_4()
                .pb_1()
                .child(title)
        };
        let set = |id: &'static str,
                   label: &'static str,
                   on: bool,
                   cx: &mut Context<Self>,
                   f: fn(&mut Prefs)| {
            self.segment(theme, id, label, on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    f(&mut this.prefs);
                    this.save_prefs();
                    this.apply_switches();
                    cx.notify();
                }))
        };
        let on_off = |id: &'static str, on: bool, cx: &mut Context<Self>, f: fn(&mut Prefs)| {
            self.toggle(theme, id, on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    f(&mut this.prefs);
                    this.save_prefs();
                    this.apply_switches();
                    cx.notify();
                }))
        };

        let query = words_query.to_lowercase();
        let adopted: Vec<String> = self
            .session
            .adopted_words()
            .into_iter()
            .filter(|w| w.contains(&query))
            .map(String::from)
            .collect();
        let word_rows = adopted
            .into_iter()
            .take(40)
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.session.forget(&target);
                                cx.notify();
                            })),
                    )
            })
            .collect::<Vec<_>>();
        let search = if words_query.is_empty() {
            div()
                .text_color(theme.text_faint)
                .child("Search my words (type here)")
        } else {
            div().child(words_query)
        };
        let data_path = Store::default_path()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "an unknown place".into());

        let strip_row = self.row(
            theme,
            "Strip position",
            "Under the line you type, or fixed at the bottom.",
            div()
                .flex()
                .gap_1()
                .child(set(
                    "pos-line",
                    "Under line",
                    p.strip == StripPlace::Line,
                    cx,
                    |p| p.strip = StripPlace::Line,
                ))
                .child(set(
                    "pos-pin",
                    "Pinned",
                    p.strip == StripPlace::Pinned,
                    cx,
                    |p| p.strip = StripPlace::Pinned,
                )),
        );
        let completion_row = self.row(
            theme,
            "Completion",
            "Strip, faint ghost text after the caret, or both.",
            div()
                .flex()
                .gap_1()
                .child(set(
                    "c-strip",
                    "Strip",
                    p.completion == Completion::Strip,
                    cx,
                    |p| p.completion = Completion::Strip,
                ))
                .child(set(
                    "c-ghost",
                    "Ghost",
                    p.completion == Completion::Ghost,
                    cx,
                    |p| p.completion = Completion::Ghost,
                ))
                .child(set(
                    "c-both",
                    "Both",
                    p.completion == Completion::Both,
                    cx,
                    |p| p.completion = Completion::Both,
                )),
        );
        let count_row = self.row(
            theme,
            "Suggestions shown",
            "How many words the strip offers.",
            self.stepper(
                theme,
                ("count-", "count+"),
                p.suggestions.to_string(),
                cx,
                |p, up| {
                    p.suggestions = if up {
                        (p.suggestions + 1).min(5)
                    } else {
                        p.suggestions.saturating_sub(1).max(1)
                    }
                },
            ),
        );
        let autocorrect_row = self.row(
            theme,
            "Fix clear typos",
            "When you finish a word. Backspace right after undoes it.",
            on_off("autocorrect", p.autocorrect, cx, |p| {
                p.autocorrect = !p.autocorrect
            }),
        );
        let highlight_row = self.row(
            theme,
            "Highlight fixes",
            "A brief underline on the word that changed.",
            on_off("highlight", p.highlight_fixes, cx, |p| {
                p.highlight_fixes = !p.highlight_fixes
            }),
        );
        let learn_row = self.row(
            theme,
            "Learn from what I type",
            "Finished lines teach it your words and phrases.",
            on_off("learn", p.learn, cx, |p| p.learn = !p.learn),
        );
        let import_row = self.row(
            theme,
            "Import notes",
            "Learn from text or Markdown files.",
            self.button(theme, "import", "Choose files", false)
                .on_click(cx.listener(|this, _, _, cx| this.import(cx))),
        );
        let clear_row = self.row(
            theme,
            "Clear personal data",
            "Forget everything learned about you.",
            self.button(theme, "clear", "Clear…", false)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.overlay = Overlay::ConfirmClear;
                    cx.notify();
                })),
        );
        let theme_row = self.row(
            theme,
            "Theme",
            "Light, dark or follow the system.",
            self.button(theme, "mode", self.prefs.mode.label(), false)
                .on_click(cx.listener(|this, _, _, cx| this.run(Command::Theme, cx))),
        );
        let font_row = self.row(
            theme,
            "Writing font",
            "Literata (serif) or Inter.",
            div()
                .flex()
                .gap_1()
                .child(set("f-serif", "Literata", p.serif, cx, |p| p.serif = true))
                .child(set("f-sans", "Inter", !p.serif, cx, |p| p.serif = false)),
        );
        let size_row = self.row(
            theme,
            "Font size",
            "Writing text size in pixels.",
            self.stepper(
                theme,
                ("size-", "size+"),
                format!("{:.0}", p.font_size),
                cx,
                |p, up| p.font_size = (p.font_size + if up { 1.0 } else { -1.0 }).clamp(14.0, 26.0),
            ),
        );
        let width_row = self.row(
            theme,
            "Line width",
            "Characters per line.",
            self.stepper(
                theme,
                ("width-", "width+"),
                format!("{:.0}", p.line_chars),
                cx,
                |p, up| {
                    p.line_chars = (p.line_chars + if up { 5.0 } else { -5.0 }).clamp(45.0, 95.0)
                },
            ),
        );
        let focus_row = self.row(
            theme,
            "Focus mode",
            "Dim every paragraph but the one you are in.",
            on_off("focus", p.focus, cx, |p| p.focus = !p.focus),
        );
        let motion_row = self.row(
            theme,
            "Reduce motion",
            "No fades, slides or blinking caret.",
            on_off("motion", p.reduce_motion, cx, |p| {
                p.reduce_motion = !p.reduce_motion
            }),
        );

        div()
            .w(px(560.0))
            .max_h(px(560.0))
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .border_1()
            .border_color(theme.border_subtle)
            .bg(theme.surface_raised)
            .shadow_lg()
            .font_family(UI)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_5()
                    .h(px(48.0))
                    .flex_none()
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Settings"),
                    )
                    .child(
                        div()
                            .id("close-settings")
                            .cursor_pointer()
                            .child(icon("x", 16.0, theme.text_muted))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.overlay = Overlay::None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id("settings-body")
                    .flex_1()
                    .overflow_y_scroll()
                    .px_5()
                    .pb_5()
                    .child(section("Suggestions"))
                    .child(strip_row)
                    .child(completion_row)
                    .child(count_row)
                    .child(section("Autocorrect"))
                    .child(autocorrect_row)
                    .child(highlight_row)
                    .child(section("Learning"))
                    .child(learn_row)
                    .child(import_row)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .py_2()
                            .child(div().text_size(px(13.0)).child("My words"))
                            .child(
                                div()
                                    .px_3()
                                    .h(px(30.0))
                                    .flex()
                                    .items_center()
                                    .rounded(px(8.0))
                                    .bg(theme.surface)
                                    .text_size(px(12.5))
                                    .child(search),
                            )
                            .child(div().flex().flex_col().children(word_rows)),
                    )
                    .child(clear_row)
                    .child(section("Appearance"))
                    .child(theme_row)
                    .child(font_row)
                    .child(size_row)
                    .child(width_row)
                    .child(focus_row)
                    .child(motion_row)
                    .child(section("Privacy"))
                    .child(div().text_size(px(12.5)).text_color(theme.text_muted).child(format!(
                        "Everything stays on this computer. Nothing is sent anywhere. Your data lives at {data_path}."
                    ))),
            )
            .into_any_element()
    }
}

fn open_session() -> Result<Session, String> {
    let path = Store::default_path()?;
    let store = Store::open(&path).map_err(|e| e.to_string())?;
    let mut model = store.load().map_err(|e| e.to_string())?;
    // The English base lives in the exe, so it is always the current one.
    base::seed_bundled(&mut model);
    let session = Session::new(model, store);
    Ok(match Dictionary::load() {
        Ok(dictionary) => session.with_dictionary(dictionary),
        Err(_) => session,
    })
}

fn main() -> ExitCode {
    let session = match open_session() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("could not open the database: {e}");
            return ExitCode::FAILURE;
        }
    };
    let prefs = Prefs::load();

    application()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            let fonts = assets::FONTS.iter().map(|f| (*f).into()).collect();
            if let Err(e) = cx.text_system().add_fonts(fonts) {
                eprintln!("could not load the bundled fonts: {e}");
            }
            let bounds = match prefs.window {
                Some([x, y, w, h]) => Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
                None => Bounds::centered(None, size(px(900.), px(660.)), cx),
            };
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Typeahead".into()),
                        appears_transparent: cfg!(windows),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(520.), px(380.))),
                    ..Default::default()
                },
                |window, cx| {
                    let editor = cx.new(|cx| {
                        let focus = cx.focus_handle();
                        focus.focus(window, cx);
                        let welcome = !prefs.welcomed;
                        let mut editor = Editor {
                            session,
                            focus,
                            scroll: ScrollHandle::new(),
                            prefs,
                            overlay: if welcome {
                                Overlay::Welcome
                            } else {
                                Overlay::None
                            },
                            rev: 0,
                            cache: None,
                            last_key: Instant::now(),
                            fixed_at: None,
                            notice: None,
                            trace: std::env::var_os("TYPEAHEAD_TRACE").is_some(),
                        };
                        editor.apply_switches();
                        editor.changed(cx);
                        editor
                    });
                    // Blink the caret and let the status bar and the fix highlight settle without a key being pressed.
                    editor.update(cx, |_, cx| {
                        cx.spawn(async move |this, cx| {
                            loop {
                                cx.background_executor().timer(BLINK / 2).await;
                                if this.update(cx, |_, cx| cx.notify()).is_err() {
                                    break;
                                }
                            }
                        })
                        .detach();
                        cx.observe_window_bounds(window, |this, window, _| {
                            let b = window.bounds();
                            this.prefs.window = Some([
                                f32::from(b.origin.x),
                                f32::from(b.origin.y),
                                f32::from(b.size.width),
                                f32::from(b.size.height),
                            ]);
                            this.save_prefs();
                        })
                        .detach();
                    });
                    let closing = editor.clone();
                    cx.on_window_closed(move |cx, _| {
                        closing.update(cx, |e, _| e.session.save());
                        cx.quit();
                    })
                    .detach();
                    editor
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    ExitCode::SUCCESS
}
