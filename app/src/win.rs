mod anchor;
mod hooks;
mod overlay;
mod settings_window;
mod uia;
mod worker;

use std::{ffi::c_void, sync::mpsc, thread};

use engine::Learned;
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                DispatchMessageW, GetMessageW, IsDialogMessageW, MB_ICONINFORMATION, MB_OK, MSG,
                MessageBoxW, TranslateMessage,
            },
        },
    },
    core::PCWSTR,
};

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn message(text: &str) {
    let (text, title) = (wide(text), wide("Typeahead"));
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

pub fn run() {
    let learned =
        crate::settings::data_dir().and_then(|dir| Learned::load(dir.join("learned.txt")));
    let learned = match learned {
        Ok(learned) => learned,
        Err(e) => return message(&format!("Could not open what Typeahead learned: {e}")),
    };

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let overlay = overlay::create();
    let (tx, rx) = mpsc::channel();
    hooks::install(tx.clone(), overlay);

    let overlay_ptr = overlay.0 as usize;
    let worker = thread::spawn(move || worker::run(rx, HWND(overlay_ptr as *mut c_void), learned));

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            // Tab, Enter and Esc in the settings window.
            let settings = settings_window::window();
            if !settings.is_invalid() && IsDialogMessageW(settings, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let _ = tx.send(hooks::Event::Quit);
    let _ = worker.join();
}
