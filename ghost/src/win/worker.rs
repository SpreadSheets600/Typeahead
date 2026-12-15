use std::{mem::size_of, sync::atomic::Ordering, sync::mpsc::Receiver};

use engine::{Model, Store};
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
            SendInput, VIRTUAL_KEY,
        },
        WindowsAndMessaging::GetForegroundWindow,
    },
};

use super::{
    caret,
    hooks::{Event, PAUSED, SHOWING},
    overlay::{self, Ghost},
    uia::Uia,
};
use crate::typing::Typing;

/// Save to disk after this many learned lines.
const SAVE_EVERY: u32 = 10;

/// Types `text` into the focused app as Unicode input. The hook ignores these (they are flagged as injected).
fn type_text(text: &str) {
    let mut inputs = Vec::new();
    for unit in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
    }
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

fn save(store: &mut Store, model: &Model) {
    if let Err(e) = store.save(model) {
        eprintln!("could not save: {e}");
    }
}

/// Consumes keyboard events, keeps track of what is being typed and drives the overlay.
pub fn run(events: Receiver<Event>, overlay: HWND, model: Model, mut store: Store) {
    let uia = Uia::new();
    let mut typing = Typing::new(model);
    let mut foreground = HWND::default();
    // Password fields are never read. Learning needs a positive "not a password" answer from UI Automation.
    let (mut suppressed, mut learn_ok, mut unsaved) = (false, false, 0);

    for event in events {
        if matches!(event, Event::Quit) {
            break;
        }
        let now = unsafe { GetForegroundWindow() };
        if now != foreground {
            foreground = now;
            typing.reset();
            suppressed = false;
        }
        match event {
            Event::Char(c) => {
                if typing.is_empty() {
                    let password = uia.as_ref().and_then(Uia::is_password);
                    suppressed = password == Some(true);
                    learn_ok = password == Some(false);
                }
                if !suppressed {
                    typing.push(c);
                }
            }
            Event::Backspace => typing.backspace(),
            Event::Enter => {
                let learn = learn_ok && !suppressed;
                typing.enter(learn);
                unsaved += u32::from(learn);
                if unsaved >= SAVE_EVERY {
                    save(&mut store, typing.model());
                    unsaved = 0;
                }
                suppressed = false;
            }
            Event::Reset => {
                typing.reset();
                suppressed = false;
            }
            Event::Accept => {
                if let Some(text) = typing.accept() {
                    type_text(&text);
                }
            }
            Event::Quit => {}
        }

        let ghost = if suppressed || PAUSED.load(Ordering::Relaxed) {
            None
        } else {
            typing.ghost()
        };
        SHOWING.store(ghost.is_some(), Ordering::Relaxed);
        let shown = ghost.map(|text| {
            let at = caret::locate(uia.as_ref());
            if at.exact {
                Ghost {
                    text,
                    x: at.x + 1,
                    y: at.y,
                    height: at.height,
                    pill: false,
                }
            } else {
                Ghost {
                    text: format!("{text}   Tab"),
                    x: at.x,
                    y: at.y,
                    height: at.height,
                    pill: true,
                }
            }
        });
        overlay::show(overlay, shown);
    }
    save(&mut store, typing.model());
}
