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

#[derive(Clone, Copy)]
pub enum Place {
    Caret { x: i32, top: i32, bottom: i32 },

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

pub fn has_caret() -> bool {
    thread_info().is_some_and(|info| !info.hwndCaret.0.is_null())
}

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
    Some(Place::Caret {
        x: at.x,
        top: at.y,
        bottom: at.y + rect.bottom - rect.top,
    })
}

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

        let mut child = VARIANT::default();
        (*child.Anonymous.Anonymous).vt = VT_I4;
        let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
        caret
            .accLocation(&mut x, &mut y, &mut w, &mut h, &child)
            .ok()?;
        (h > 0 && (x, y) != (0, 0)).then_some(Place::Caret {
            x,
            top: y,
            bottom: y + h,
        })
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

const MAX_BOX_HEIGHT: i32 = 160;

pub fn locate(uia: Option<&Uia>) -> Option<Place> {
    if let Some(place) = win32_caret().or_else(msaa_caret) {
        return Some(place);
    }
    if let Some(uia) = uia {
        if let Some(r) = uia.caret() {
            return Some(Place::Caret {
                x: r.x,
                top: r.y,
                bottom: r.y + r.h,
            });
        }
        if let Some(r) = uia
            .focus_rect()
            .filter(|r| r.h > 0 && r.h <= MAX_BOX_HEIGHT)
        {
            return Some(Place::Caret {
                x: r.x,
                top: r.y,
                bottom: r.y + r.h,
            });
        }
    }
    foreground_window()
}
