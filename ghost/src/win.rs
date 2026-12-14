//! Windows front end: global keyboard hook, a click-through overlay window that draws the ghost text, a tray icon.

mod caret;
mod hooks;
mod overlay;
mod uia;
mod worker;

use std::{ffi::c_void, sync::mpsc, thread};

use engine::Store;
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                DispatchMessageW, GetMessageW, MB_ICONINFORMATION, MB_OK, MSG, MessageBoxW,
                TranslateMessage,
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
    let loaded = Store::default_path().and_then(|path| {
        let store = Store::open(&path).map_err(|e| e.to_string())?;
        let model = store.load().map_err(|e| e.to_string())?;
        Ok((store, model))
    });
    let (store, model) = match loaded {
        Ok(v) => v,
        Err(e) => return message(&format!("Could not open the language data: {e}")),
    };
    if model.vocab().len() < 1000 {
        message(
            "No language data found yet, so there is nothing to suggest.\n\n\
             Run ac.exe base count_1w.txt count_2w.txt, then ac.exe learn <your notes>, and start Typeahead again.",
        );
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let overlay = overlay::create();
    let (tx, rx) = mpsc::channel();
    hooks::install(tx.clone());
    // HWND is a raw pointer and not Send; the worker only needs it to post messages back.
    let overlay_ptr = overlay.0 as usize;
    let worker =
        thread::spawn(move || worker::run(rx, HWND(overlay_ptr as *mut c_void), model, store));

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let _ = tx.send(hooks::Event::Quit);
    let _ = worker.join();
}
