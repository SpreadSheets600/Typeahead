use std::{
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
    hooks::{Event, FIXED, KEYS, OFFERED, SENT, SHOWN},
    keys::replace_text,
    overlay::{self, Strip},
    uia::{Focus, Uia},
};
use crate::settings::Settings;

const SAVE_EVERY: u32 = 10;

const PAUSE: Duration = Duration::from_millis(200);

const NOTE: Duration = Duration::from_secs(2);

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

fn apply(session: &mut Session) {
    let Some(fix) = session.pending() else { return };
    if replace_text(fix.erase, &fix.text) {
        session.commit();
    } else {
        session.reset();
    }
}

fn save(session: &Session) {
    if let Err(e) = session.save() {
        eprintln!("could not save what was learned: {e}");
    }
}

fn save_settings(settings: &Settings) {
    if let Err(e) = settings.save() {
        eprintln!("could not save settings: {e}");
    }
}

fn use_settings(session: &mut Session, settings: &Settings) {
    session.set_shortcuts(settings.shortcuts.clone().into_iter().collect());
    *KEYS.write().unwrap_or_else(|e| e.into_inner()) = settings.keys;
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
    use_settings(&mut session, &settings);
    let mut settings_checked = Instant::now();
    let mut foreground = HWND::default();

    let (mut suppressed, mut learn_ok, mut unsaved) = (false, false, 0);

    let (mut excluded, mut anywhere) = (false, false);

    let mut mid_word = false;

    let mut fullscreen = false;

    let mut handled = 0;
    let typed_since = |handled: usize| SENT.load(Ordering::SeqCst) != handled;

    let mut wait = None;

    let mut offered: Option<String> = None;

    loop {
        let event = if let Some(wait) = wait {
            events.recv_timeout(wait).or_else(|e| match e {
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
        wait = matches!(event, Event::Char(_) | Event::Backspace).then_some(PAUSE);
        let mut note = None;
        handled += usize::from(!matches!(event, Event::Pause));
        let now = unsafe { GetForegroundWindow() };
        let reloaded = settings_checked.elapsed() >= SETTINGS_POLL;
        if reloaded {
            settings = Settings::load();
            settings_checked = Instant::now();
            use_settings(&mut session, &settings);
            if apply_requests(&mut session) {
                save(&session);
            }
        }
        if now != foreground || reloaded {
            if now != foreground {
                session.reset();
                (suppressed, mid_word) = (false, false);
            }
            foreground = now;
            let process = process_name(now).unwrap_or_default();
            excluded = settings.is_excluded(&process);
            anywhere = settings.works_without_a_text_box(&process);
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
                // A text box found halfway through a word is used from the next word on.
                if session.is_empty() && !idle && !(mid_word && c.is_alphanumeric()) {
                    let focus = uia.as_ref().and_then(Uia::focus);
                    suppressed = match focus {
                        Some(Focus::TextBox) => false,
                        Some(Focus::Password | Focus::Terminal) => true,
                        Some(Focus::Other) | None => !anywhere && !anchor::has_caret(),
                    };
                    learn_ok = matches!(focus, Some(Focus::TextBox | Focus::Other));
                    mid_word = suppressed && c.is_alphanumeric();
                }
                if !suppressed && !idle {
                    let options = Options {
                        learn: learn_ok && settings.learns(),
                        ..options
                    };
                    session.push(c, options);
                }
            }
            Event::Backspace => session.backspace(),
            Event::Enter => {
                let learn = learn_ok && !suppressed && !idle && settings.learns();
                session.enter(learn);
                unsaved += u32::from(learn);
                if unsaved >= SAVE_EVERY {
                    save(&session);
                    unsaved = 0;
                }
                (suppressed, mid_word) = (false, false);
            }
            Event::Reset => {
                session.reset();
                (suppressed, mid_word) = (false, false);
            }
            Event::Pick(0) if session.offer().is_some() => {
                session.take_offer(learn_ok && settings.learns());
            }
            Event::Pick(index) => session.accept(index, settings.suggestions),
            Event::UndoFix => session.undo_fix(learn_ok && settings.learns()),
            Event::ToggleStrip => {
                settings = Settings::load();
                settings.show_strip = !settings.show_strip;
                save_settings(&settings);
                note = Some(if settings.show_strip {
                    "Autocomplete is on"
                } else {
                    "Autocomplete is off"
                });
            }
            Event::TogglePause => {
                settings = Settings::load();
                settings.enabled = !settings.enabled;
                save_settings(&settings);
                session.reset();
                note = Some(if settings.enabled {
                    "Typeahead is on"
                } else {
                    "Typeahead is paused"
                });
            }
            Event::Pause => {
                if settings.grammar && !suppressed && !idle {
                    session.check(options);
                }
            }
            Event::Quit => {}
        }

        if !typed_since(handled) {
            apply(&mut session);
        }

        FIXED.store(
            session.can_undo() && !typed_since(handled),
            Ordering::Relaxed,
        );
        if let Some(note) = note {
            OFFERED.store(false, Ordering::Relaxed);
            SHOWN.store(0, Ordering::Relaxed);
            offered = None;
            wait = Some(NOTE);
            let strip = Strip {
                offer: None,
                accept: String::new(),
                words: Vec::new(),
                undo: false,
                typed: note.to_string(),
                place: None,
                side: settings.strip_place,
                text_size: settings.text_size,
                dark: settings.dark,
            };
            overlay::show(overlay, Some(strip));
            continue;
        }
        let offer = session.offer().filter(|_| !suppressed && !idle).cloned();
        OFFERED.store(offer.is_some(), Ordering::Relaxed);
        let words = if suppressed || idle || offer.is_some() || !settings.suggests() {
            Vec::new()
        } else {
            session.suggestions(settings.suggestions)
        };
        SHOWN.store(words.len(), Ordering::Relaxed);
        if let Some(offer) = offer {
            if offered.as_ref() == Some(&offer.text) {
                continue;
            }
            offered = Some(offer.text.clone());
            let strip = Strip {
                offer: Some(offer),
                accept: settings.accept_label(),
                words,
                undo: false,
                typed: String::new(),
                place: anchor::locate(uia.as_ref()),
                side: settings.strip_place,
                text_size: settings.text_size,
                dark: settings.dark,
            };
            overlay::show(overlay, Some(strip));
            continue;
        }
        offered = None;
        let wanted = settings.suggests() && (!words.is_empty() || session.last_fix().is_some());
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
            offer: None,
            accept: String::new(),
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
