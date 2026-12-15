use std::mem::size_of;

use windows::Win32::{
    Foundation::POINT,
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo},
};

use super::uia::Uia;

/// Where the suggestion strip should sit: its bottom-left just above this point.
pub struct Anchor {
    pub x: i32,
    pub top: i32,
}

/// Classic Win32 controls report their caret here.
fn win32_caret() -> Option<Anchor> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetGUIThreadInfo(0, &mut info).ok()?;
        let rect = info.rcCaret;
        if info.hwndCaret.0.is_null() || rect.bottom <= rect.top {
            return None;
        }
        let mut at = POINT {
            x: rect.left,
            y: rect.top,
        };
        ClientToScreen(info.hwndCaret, &mut at)
            .as_bool()
            .then_some(())?;
        Some(Anchor { x: at.x, top: at.y })
    }
}

/// Controls taller than this are big editors: the box top is far from where you type, so it says nothing about the caret.
const MAX_BOX_HEIGHT: i32 = 160;

/// The caret if Windows or UI Automation knows it, else the top of a small focused text box (a chat input), else None.
pub fn locate(uia: Option<&Uia>) -> Option<Anchor> {
    if let Some(anchor) = win32_caret() {
        return Some(anchor);
    }
    let uia = uia?;
    if let Some(r) = uia.caret() {
        return Some(Anchor { x: r.x, top: r.y });
    }
    let r = uia.focus_rect()?;
    (r.h > 0 && r.h <= MAX_BOX_HEIGHT).then_some(Anchor { x: r.x, top: r.y })
}
