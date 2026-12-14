use std::process::ExitCode;

use engine::{Session, Store};
use gpui::{
    App, Bounds, ClipboardItem, Context, FocusHandle, HighlightStyle, KeyDownEvent, Rgba,
    StyledText, TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb,
    size,
};
use gpui_platform::application;

const SUGGESTIONS: usize = 5;
const CARET: &str = "▏";

const BG: u32 = 0x14161a;
const PANEL: u32 = 0x1b1e24;
const CHIP: u32 = 0x252932;
const TEXT: u32 = 0xdfe2e8;
const MUTED: u32 = 0x6b7280;
const ACCENT: u32 = 0x7aa2f7;

struct Editor {
    session: Session,
    focus: FocusHandle,
}

fn highlight(color: u32) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(color).into()),
        ..Default::default()
    }
}

impl Editor {
    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        match (k.key.as_str(), ctrl) {
            ("enter", _) => self.session.newline(),
            ("backspace", _) => self.session.backspace(),
            ("tab", _) => {
                self.session.accept(0);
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
            (n @ ("1" | "2" | "3" | "4" | "5"), true) => {
                self.session.accept(n.parse::<usize>().unwrap_or(1) - 1);
            }
            (_, false) if !k.modifiers.alt => match &k.key_char {
                Some(ch) => self.session.insert(ch),
                None => return,
            },
            _ => return,
        }
        cx.notify();
    }

    /// The last line with the caret and the top suggestion's remaining letters as dim ghost text.
    fn current_line(&self, top: Option<&str>) -> StyledText {
        let text = self.session.text();
        let line = &text[text.rfind('\n').map_or(0, |i| i + 1)..];
        let typed = line
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '\'')
            .count();
        let ghost: String = top.map_or(String::new(), |s| s.chars().skip(typed).collect());
        let (caret_end, end) = (
            line.len() + CARET.len(),
            line.len() + CARET.len() + ghost.len(),
        );
        StyledText::new(format!("{line}{CARET}{ghost}")).with_highlights([
            (line.len()..caret_end, highlight(ACCENT)),
            (caret_end..end, highlight(MUTED)),
        ])
    }
}

impl Render for Editor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let suggestions = self.session.suggestions(SUGGESTIONS);
        let text = self.session.text();
        let finished: Vec<&str> = text.split('\n').collect();
        let finished = &finished[..finished.len() - 1];

        let mut page = div()
            .id("page")
            .flex()
            .flex_col()
            .gap_1()
            .overflow_y_scroll();
        for line in finished {
            page = page.child(div().min_h(px(28.)).child(if line.is_empty() {
                " ".to_string()
            } else {
                line.to_string()
            }));
        }
        page = page.child(
            div()
                .min_h(px(28.))
                .child(self.current_line(suggestions.first().map(|s| s.text.as_str()))),
        );

        let chips = suggestions.iter().enumerate().map(|(i, s)| {
            div()
                .flex()
                .gap_2()
                .px_3()
                .py_1()
                .rounded_md()
                .bg(rgb(CHIP))
                .child(div().text_color(rgb(MUTED)).child((i + 1).to_string()))
                .child(s.text.clone())
        });

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev, _window, cx| this.on_key(ev, cx)))
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(18.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(13.))
                    .text_color(rgb(MUTED))
                    .child("Autocomplete")
                    .child(format!("{} words known", self.session.vocab_size())),
            )
            .child(div().flex_1().p_5().rounded_lg().bg(rgb(PANEL)).child(page))
            .child(div().flex().gap_2().min_h(px(34.)).children(chips))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child("Tab accept · Ctrl+1–5 pick · Ctrl+Z undo · Backspace reverts a correction · Enter learns the line · Ctrl+V paste · Ctrl+C copy all · Ctrl+S save"),
            )
    }
}

fn main() -> ExitCode {
    let session = match Store::default_path()
        .map_err(|e| e.to_string())
        .and_then(|p| Session::open(&p).map_err(|e| e.to_string()))
    {
        Ok(s) => s,
        Err(e) => {
            eprintln!("could not open the database: {e}");
            return ExitCode::FAILURE;
        }
    };

    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(860.), px(600.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Autocomplete".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                let editor = cx.new(|cx| {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    Editor { session, focus }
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
