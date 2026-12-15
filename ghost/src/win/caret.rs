use std::mem::size_of;

use windows::Win32::{
    Foundation::POINT,
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::{GUITHREADINFO, GetCursorPos, GetGUIThreadInfo},
};

use super::uia::Uia;

pub struct Caret {
    pub x: i32,
    pub y: i32,
    pub height: i32,
    /// False when the caret couldn't be found and the mouse position is used instead.
    pub exact: bool,
}

/// Classic Win32 controls report their caret here.
fn win32_caret() -> Option<Caret> {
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
        Some(Caret {
            x: at.x,
            y: at.y,
            height: rect.bottom - rect.top,
            exact: true,
        })
    }
}

/// Where the caret is on screen: Win32 caret, then UI Automation, then just below the mouse pointer.
pub fn locate(uia: Option<&Uia>) -> Caret {
    if let Some(caret) = win32_caret() {
        return caret;
    }
    if let Some(r) = uia.and_then(Uia::caret) {
        return Caret {
            x: r.x,
            y: r.y,
            height: r.h,
            exact: true,
        };
    }
    let mut at = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut at);
    }
    Caret {
        x: at.x,
        y: at.y + 22,
        height: 18,
        exact: false,
    }
}
