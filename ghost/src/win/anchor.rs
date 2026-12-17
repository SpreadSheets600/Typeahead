use std::mem::size_of;

use windows::{
    Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        System::Variant::{VARIANT, VT_I4},
        UI::{
            Accessibility::{AccessibleObjectFromWindow, IAccessible},
            WindowsAndMessaging::{
                GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetWindowRect, OBJID_CARET,
            },
        },
    },
    core::Interface,
};

use super::uia::Uia;

/// Where the suggestion strip should sit.
#[derive(Clone, Copy)]
pub enum Place {
    /// Its bottom-left just above this point: the caret, or the top of a small text box.
    Above { x: i32, top: i32 },
    /// Nothing better known: centered near the bottom of the window being typed in, where chat apps put their input box.
    Window { left: i32, right: i32, bottom: i32 },
}

fn thread_info() -> Option<GUITHREADINFO> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(0, &mut info).ok()? };
    Some(info)
}

/// Classic Win32 controls report their caret here.
fn win32_caret() -> Option<Place> {
    let info = thread_info()?;
    let rect = info.rcCaret;
    if info.hwndCaret.0.is_null() || rect.bottom <= rect.top {
        return None;
    }
    let mut at = POINT {
        x: rect.left,
        y: rect.top,
    };
    unsafe {
        ClientToScreen(info.hwndCaret, &mut at)
            .as_bool()
            .then_some(())?
    };
    Some(Place::Above { x: at.x, top: at.y })
}

/// The accessibility caret object, which Chrome, Edge and Electron apps (Discord, VS Code, WhatsApp) keep up to date.
fn msaa_caret() -> Option<Place> {
    let info = thread_info()?;
    let window = if info.hwndFocus.0.is_null() {
        unsafe { GetForegroundWindow() }
    } else {
        info.hwndFocus
    };
    unsafe {
        let mut object = std::ptr::null_mut();
        AccessibleObjectFromWindow(window, OBJID_CARET.0 as u32, &IAccessible::IID, &mut object)
            .ok()?;
        let caret = IAccessible::from_raw(object);
        // CHILDID_SELF: the caret object itself.
        let mut child = VARIANT::default();
        (*child.Anonymous.Anonymous).vt = VT_I4;
        let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
        caret
            .accLocation(&mut x, &mut y, &mut w, &mut h, &child)
            .ok()?;
        (h > 0 && (x, y) != (0, 0)).then_some(Place::Above { x, top: y })
    }
}

fn foreground_window() -> Option<Place> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(GetForegroundWindow(), &mut rect).ok()? };
    (rect.right > rect.left).then_some(Place::Window {
        left: rect.left,
        right: rect.right,
        bottom: rect.bottom,
    })
}

/// Controls taller than this are big editors: the box top is far from where you type, so it says nothing about the caret.
const MAX_BOX_HEIGHT: i32 = 160;

/// The caret from whichever source knows it, else the top of a small focused text box (a chat input),
/// else the bottom of the foreground window.
pub fn locate(uia: Option<&Uia>) -> Option<Place> {
    if let Some(place) = win32_caret().or_else(msaa_caret) {
        return Some(place);
    }
    if let Some(uia) = uia {
        if let Some(r) = uia.caret() {
            return Some(Place::Above { x: r.x, top: r.y });
        }
        if let Some(r) = uia
            .focus_rect()
            .filter(|r| r.h > 0 && r.h <= MAX_BOX_HEIGHT)
        {
            return Some(Place::Above { x: r.x, top: r.y });
        }
    }
    foreground_window()
}
