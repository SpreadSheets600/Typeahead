use std::{
    mem::size_of,
    path::Path,
    sync::atomic::Ordering,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

use engine::{Learned, Options, Session};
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
    hooks::{Event, SENT, SHOWN},
    overlay::{self, Strip},
    uia::Uia,
};
use crate::settings::Settings;

const SAVE_EVERY: u32 = 10;

const PAUSE: Duration = Duration::from_millis(700);

const SETTINGS_POLL: Duration = Duration::from_secs(1);

fn fullscreen_app() -> bool {
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| {
        matches!(
            state,
            QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
        )
    })
}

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

fn save(session: &Session) {
    if let Err(e) = session.save() {
        eprintln!("could not save what was learned: {e}");
    }
}

fn apply_requests(session: &mut Session) -> bool {
    let Ok(path) = Settings::requests_path() else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    let _ = std::fs::remove_file(&path);
    let learned = session.learned();
    for line in text.lines() {
        match line.split_once('\t') {
            Some(("add", word)) => learned.add(word),
            Some(("forget", word)) => learned.forget(word),
            Some(("clear", _)) => learned.clear(),
            _ => {}
        }
    }
    true
}

pub fn run(events: Receiver<Event>, overlay: HWND, learned: Learned) {
    let uia = Uia::new();
    let mut session = Session::new(learned);
    let mut settings = Settings::load();
    session.set_shortcuts(settings.shortcuts.clone().into_iter().collect());
    let mut settings_checked = Instant::now();
    let mut foreground = HWND::default();

    let (mut suppressed, mut learn_ok, mut unsaved) = (false, false, 0);

    let mut excluded = false;

    let mut fullscreen = false;

    let mut handled = 0;
    let typed_since = |handled: usize| SENT.load(Ordering::SeqCst) != handled;

    let mut unsettled = false;

    loop {
        let event = if unsettled {
            events.recv_timeout(PAUSE).or_else(|e| match e {
                RecvTimeoutError::Timeout => Ok(Event::Pause),
                RecvTimeoutError::Disconnected => Err(e),
            })
        } else {
            events.recv().map_err(RecvTimeoutError::from)
        };
        let Ok(event) = event else { break };
        if matches!(event, Event::Quit) {
            break;
        }
        unsettled = matches!(event, Event::Char(_));
        handled += usize::from(!matches!(event, Event::Pause));
        let now = unsafe { GetForegroundWindow() };
        let reloaded = settings_checked.elapsed() >= SETTINGS_POLL;
        if reloaded {
            settings = Settings::load();
            settings_checked = Instant::now();
            session.set_shortcuts(settings.shortcuts.clone().into_iter().collect());
            if apply_requests(&mut session) {
                save(&session);
            }
        }
        if now != foreground || reloaded {
            if now != foreground {
                session.reset();
                suppressed = false;
            }
            foreground = now;
            excluded = process_name(now).is_some_and(|name| settings.is_excluded(&name));
            fullscreen = fullscreen_app();
        }
        let idle = excluded || (fullscreen && !settings.in_fullscreen) || !settings.enabled;
        let options = Options {
            spelling: settings.spelling,
            grammar: settings.grammar,
            learn: settings.learns(),
            care: settings.care,
        };
        match event {
            Event::Char(c) => {
                if session.is_empty() {
                    let password = uia.as_ref().and_then(Uia::is_password);
                    suppressed = password == Some(true);
                    learn_ok = password == Some(false);
                }
                if !suppressed && !idle {
                    let options = Options {
                        learn: options.learn && learn_ok,
                        ..options
                    };
                    if let Some(fix) = session.push(c, options) {
                        if typed_since(handled) {
                            session.drop_fix();
                        } else {
                            replace_text(fix.erase, &fix.text);
                            session.commit();
                        }
                    }
                }
            }
            Event::Backspace => {
                if let Some(undo) = session.backspace() {
                    replace_text(undo.erase, &undo.text);
                }
            }
            Event::Enter => {
                let learn = learn_ok && !suppressed && !idle && settings.learns();
                session.enter(learn);
                unsaved += u32::from(learn);
                if unsaved >= SAVE_EVERY {
                    save(&session);
                    unsaved = 0;
                }
                suppressed = false;
            }
            Event::Reset => {
                session.reset();
                suppressed = false;
            }
            Event::Pick(index) => {
                if let Some(fix) = session.accept(index, settings.suggestions) {
                    replace_text(fix.erase, &fix.text);
                }
            }
            Event::UndoFix => {
                if let Some(fix) = session.undo_fix() {
                    replace_text(fix.erase, &fix.text);
                }
            }
            Event::ToggleStrip => {
                settings.show_strip = !settings.show_strip;
                if let Err(e) = settings.save() {
                    eprintln!("could not save settings: {e}");
                }
            }
            Event::Pause => {
                if !suppressed
                    && !idle
                    && let Some(fix) = session.settle(options)
                {
                    if typed_since(handled) {
                        session.drop_fix();
                    } else {
                        replace_text(fix.erase, &fix.text);
                        session.commit();
                    }
                }
            }
            Event::Quit => {}
        }

        let words = if suppressed || idle || !settings.suggests() {
            Vec::new()
        } else {
            session.suggestions(settings.suggestions)
        };
        SHOWN.store(words.len(), Ordering::Relaxed);
        let wanted = !words.is_empty() || session.last_fix().is_some();
        let place = if wanted && !suppressed && !idle {
            anchor::locate(uia.as_ref())
        } else {
            None
        };
        let undo = (!suppressed && !idle)
            .then(|| {
                session
                    .last_fix()
                    .map(|word| format!("keep \u{201c}{word}\u{201d}"))
            })
            .flatten();
        let strip = (settings.suggests() && (!words.is_empty() || undo.is_some())).then(|| Strip {
            words,
            undo: undo.is_some(),
            typed: undo.unwrap_or_else(|| session.typed_word().to_string()),
            place,
            side: settings.strip_place,
            text_size: settings.text_size,
            dark: settings.dark,
        });
        overlay::show(overlay, strip);
    }
    save(&session);
}
