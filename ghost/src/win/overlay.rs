use std::{mem::size_of, sync::Mutex, sync::atomic::Ordering};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            ANTIALIASED_QUALITY, BeginPaint, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush,
            DEFAULT_CHARSET, DeleteObject, EndPaint, FF_DONTCARE, FW_NORMAL, FillRect, GetDC,
            GetTextExtentPoint32W, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
            ReleaseDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                GetClientRect, GetCursorPos, HWND_TOPMOST, IDI_APPLICATION, LWA_COLORKEY,
                LoadIconW, MF_STRING, PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE,
                SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetLayeredWindowAttributes,
                SetWindowPos, ShowWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP,
                WM_DESTROY, WM_LBUTTONUP, WM_PAINT, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::w,
};

use super::hooks::PAUSED;

const WM_GHOST: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
/// Pixels of this color are see-through (RGB 1,0,1 is unlikely to be drawn on purpose).
const KEY: COLORREF = COLORREF(0x0001_0001);
const GHOST_FG: COLORREF = COLORREF(0x0080_8080);
const PILL_BG: COLORREF = COLORREF(0x002B_2B2B);
const PILL_FG: COLORREF = COLORREF(0x00E0_E0E0);

pub struct Ghost {
    pub text: String,
    pub x: i32,
    pub y: i32,
    /// Height of the line the text sits on, used to pick a font size.
    pub height: i32,
    /// True when the caret position is unknown: draw a small labelled box instead of inline text.
    pub pill: bool,
}

static GHOST: Mutex<Option<Ghost>> = Mutex::new(None);

/// Shows (or with None hides) the ghost text. Safe to call from any thread.
pub fn show(overlay: HWND, ghost: Option<Ghost>) {
    *GHOST.lock().expect("ghost lock") = ghost;
    unsafe {
        let _ = PostMessageW(Some(overlay), WM_GHOST, WPARAM(0), LPARAM(0));
    }
}

pub fn create() -> HWND {
    unsafe {
        let instance = GetModuleHandleW(None).expect("own module handle");
        let class = w!("TypeaheadGhost");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class,
            w!("Typeahead"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .expect("overlay window");
        SetLayeredWindowAttributes(hwnd, KEY, 255, LWA_COLORKEY).expect("layered overlay");
        add_tray(hwnd);
        hwnd
    }
}

unsafe fn font(height: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -(height * 4 / 5).max(11),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            FF_DONTCARE.0 as u32,
            w!("Segoe UI"),
        )
    }
}

unsafe fn update(hwnd: HWND) {
    let guard = GHOST.lock().expect("ghost lock");
    let Some(g) = guard.as_ref() else {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return;
    };
    let text: Vec<u16> = g.text.encode_utf16().collect();
    let mut size = SIZE::default();
    unsafe {
        let hdc = GetDC(Some(hwnd));
        let font = font(g.height);
        let old = SelectObject(hdc, font.into());
        let _ = GetTextExtentPoint32W(hdc, &text, &mut size);
        SelectObject(hdc, old);
        let _ = DeleteObject(font.into());
        ReleaseDC(Some(hwnd), hdc);
        let (pad_x, pad_y) = if g.pill { (8, 3) } else { (2, 0) };
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            g.x,
            g.y,
            size.cx + 2 * pad_x,
            size.cy + 2 * pad_y,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    unsafe {
        let hdc = BeginPaint(hwnd, &mut ps);
        if let Some(g) = GHOST.lock().expect("ghost lock").as_ref() {
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            let background = CreateSolidBrush(if g.pill { PILL_BG } else { KEY });
            FillRect(hdc, &rect, background);
            let _ = DeleteObject(background.into());
            let font = font(g.height);
            let old = SelectObject(hdc, font.into());
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, if g.pill { PILL_FG } else { GHOST_FG });
            let text: Vec<u16> = g.text.encode_utf16().collect();
            let (pad_x, pad_y) = if g.pill { (8, 3) } else { (2, 0) };
            let _ = TextOutW(hdc, pad_x, pad_y, &text);
            SelectObject(hdc, old);
            let _ = DeleteObject(font.into());
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe fn add_tray(hwnd: HWND) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    unsafe {
        nid.hIcon = LoadIconW(None, IDI_APPLICATION).expect("stock icon");
        let tip: Vec<u16> = "Typeahead".encode_utf16().collect();
        nid.szTip[..tip.len()].copy_from_slice(&tip);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

unsafe fn tray_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu().expect("popup menu");
        let paused = PAUSED.load(Ordering::Relaxed);
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            1,
            if paused { w!("Resume") } else { w!("Pause") },
        );
        let _ = AppendMenuW(menu, MF_STRING, 2, w!("Quit"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // The menu only closes when clicking elsewhere if its owner is the foreground window.
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        match choice.0 {
            1 => {
                PAUSED.store(!paused, Ordering::Relaxed);
                show(hwnd, None);
            }
            2 => {
                let nid = NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                PostQuitMessage(0);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_GHOST => update(hwnd),
            WM_PAINT => paint(hwnd),
            WM_TRAY if matches!((lparam.0 as u32) & 0xFFFF, WM_RBUTTONUP | WM_LBUTTONUP) => {
                tray_menu(hwnd)
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
    LRESULT(0)
}
