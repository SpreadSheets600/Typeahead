use std::{
    mem::size_of,
    path::Path,
    sync::atomic::Ordering,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

use engine::{Model, Store, settings::Settings};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND},
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::{
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
                SendInput, VIRTUAL_KEY,
            },
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
        },
    },
    core::PWSTR,
};

use super::{
    hooks::{Event, PAUSED, SHOWN},
    overlay::{self, Strip},
    uia::Uia,
};
use crate::typing::Typing;

/// Save to disk after this many learned lines.
const SAVE_EVERY: u32 = 10;
/// Changes made in the settings window are picked up within this time.
const SETTINGS_POLL: Duration = Duration::from_secs(1);

/// File name (lowercase) of the program that owns `window`, e.g. `notepad.exe`.
fn process_name(window: HWND) -> Option<String> {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let path = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        path.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Some(
            Path::new(&path)
                .file_name()?
                .to_string_lossy()
                .to_lowercase(),
        )
    }
}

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

/// Consumes keyboard events, keeps track of what is being typed and drives the suggestion strip.
pub fn run(events: Receiver<Event>, overlay: HWND, model: Model, mut store: Store) {
    let uia = Uia::new();
    let mut typing = Typing::new(model);
    let mut settings = Settings::load();
    let mut settings_checked = Instant::now();
    let mut foreground = HWND::default();
    // Password fields are never read. Learning needs a positive "not a password" answer from UI Automation.
    let (mut suppressed, mut learn_ok, mut unsaved) = (false, false, 0);
    // Apps the user excluded: nothing is read, shown or learned there.
    let mut excluded = false;

    for event in events {
        if matches!(event, Event::Quit) {
            break;
        }
        let now = unsafe { GetForegroundWindow() };
        let reloaded = settings_checked.elapsed() >= SETTINGS_POLL;
        if reloaded {
            settings = Settings::load();
            settings_checked = Instant::now();
        }
        if now != foreground || reloaded {
            if now != foreground {
                typing.reset();
                suppressed = false;
            }
            foreground = now;
            excluded = process_name(now).is_some_and(|name| settings.is_excluded(&name));
        }
        let idle = excluded || !settings.enabled;
        match event {
            Event::Char(c) => {
                if typing.is_empty() {
                    let password = uia.as_ref().and_then(Uia::is_password);
                    suppressed = password == Some(true);
                    learn_ok = password == Some(false);
                }
                if !suppressed && !idle {
                    typing.push(c);
                }
            }
            Event::Backspace => typing.backspace(),
            Event::Enter => {
                let learn = learn_ok && !suppressed && !idle && settings.learn;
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
            Event::Pick(index) => {
                if let Some(text) = typing.accept(index, &settings) {
                    type_text(&text);
                }
            }
            Event::Quit => {}
        }

        let words = if suppressed || idle || PAUSED.load(Ordering::Relaxed) {
            Vec::new()
        } else {
            typing.suggestions(&settings)
        };
        SHOWN.store(words.len(), Ordering::Relaxed);
        overlay::show(
            overlay,
            (!words.is_empty()).then_some(Strip {
                words,
                text_size: settings.text_size,
                dark: settings.dark,
            }),
        );
    }
    save(&mut store, typing.model());
}
