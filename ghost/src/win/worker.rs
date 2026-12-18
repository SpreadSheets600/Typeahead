use std::{
    mem::size_of,
    path::Path,
    sync::atomic::Ordering,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

use engine::{Model, Store, dictionary::Dictionary, settings::Settings};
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
                SendInput, VIRTUAL_KEY, VK_BACK,
            },
            Shell::{
                QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
                SHQueryUserNotificationState,
            },
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
        },
    },
    core::PWSTR,
};

use super::{
    anchor,
    hooks::{Event, PAUSED, SHOWN},
    overlay::{self, Ghost, Strip},
    uia::Uia,
};
use crate::typing::{Typing, ghost_text};

/// Save to disk after this many learned lines.
const SAVE_EVERY: u32 = 10;
/// Changes made in the settings window are picked up within this time.
const SETTINGS_POLL: Duration = Duration::from_secs(1);

/// A game, video or presentation owns the screen: Windows reports it the same way it holds back notifications.
fn fullscreen_app() -> bool {
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| {
        matches!(
            state,
            QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
        )
    })
}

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

fn key(
    vk: VIRTUAL_KEY,
    scan: u16,
    flags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS,
) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Deletes `erase` characters before the caret, then types `text` into the focused app as Unicode input.
/// The hook ignores these keys (they are flagged as injected).
fn replace_text(erase: usize, text: &str) {
    let mut inputs = Vec::new();
    for _ in 0..erase {
        inputs.push(key(VK_BACK, 0, Default::default()));
        inputs.push(key(VK_BACK, 0, KEYEVENTF_KEYUP));
    }
    for unit in text.encode_utf16() {
        inputs.push(key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE));
        inputs.push(key(
            VIRTUAL_KEY(0),
            unit,
            KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
        ));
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
    let dictionary =
        Dictionary::load().expect("the data folder exists: the database opened from it");
    let mut typing = Typing::new(model, dictionary);
    let mut settings = Settings::load();
    let mut settings_checked = Instant::now();
    let mut foreground = HWND::default();
    // Password fields are never read. Learning needs a positive "not a password" answer from UI Automation.
    let (mut suppressed, mut learn_ok, mut unsaved) = (false, false, 0);
    // Apps the user excluded: nothing is read, shown or learned there.
    let mut excluded = false;
    // Nothing is read, shown or learned while an app is full screen.
    let mut fullscreen = false;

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
            fullscreen = fullscreen_app();
        }
        let idle = excluded || (fullscreen && !settings.in_fullscreen) || !settings.enabled;
        match event {
            Event::Char(c) => {
                if typing.is_empty() {
                    let password = uia.as_ref().and_then(Uia::is_password);
                    suppressed = password == Some(true);
                    learn_ok = password == Some(false);
                }
                if !suppressed && !idle {
                    typing.push(c);
                    let fix = typing
                        .expand(&settings)
                        .or_else(|| typing.autocorrect(&settings));
                    if let Some(fix) = fix {
                        replace_text(fix.erase, &fix.text);
                    }
                }
            }
            Event::Backspace => {
                if let Some(undo) = typing.backspace() {
                    replace_text(undo.erase, &undo.text);
                }
            }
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
                if let Some(fix) = typing.accept(index, &settings) {
                    replace_text(fix.erase, &fix.text);
                }
            }
            Event::UndoFix => {
                if let Some(fix) = typing.undo_correction() {
                    replace_text(fix.erase, &fix.text);
                }
            }
            Event::ToggleStrip => {
                settings.show_strip = !settings.show_strip;
                if let Err(e) = settings.save() {
                    eprintln!("could not save settings: {e}");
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
        let wanted = !words.is_empty() || typing.last_fix().is_some();
        let place = if wanted && !suppressed && !idle {
            anchor::locate(uia.as_ref())
        } else {
            None
        };
        let ghost = settings
            .ghost
            .then(|| ghost_text(words.first()?, typing.typed_word()))
            .flatten()
            .map(|text| Ghost {
                text,
                typed: typing.typed_word().to_string(),
                // With the strip on, it is already shown where the caret is unknown.
                floating: !settings.show_strip,
                place,
                text_size: settings.ghost_size,
                dark: settings.dark,
                opacity: settings.ghost_opacity,
            });
        overlay::show_ghost(overlay, ghost);
        // Right after a correction the strip offers to take it back, even when there is nothing to suggest.
        let undo = (!suppressed && !idle)
            .then(|| typing.last_fix().map(|word| format!("keep “{word}”")))
            .flatten();
        let strip = (settings.show_strip && (!words.is_empty() || undo.is_some())).then(|| Strip {
            words,
            undo: undo.is_some(),
            typed: undo.unwrap_or_else(|| typing.typed_word().to_string()),
            place,
            text_size: settings.text_size,
            dark: settings.dark,
        });
        overlay::show(overlay, strip);
    }
    save(&mut store, typing.model());
}
