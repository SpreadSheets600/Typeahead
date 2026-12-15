use std::{mem::size_of, sync::Mutex, sync::atomic::Ordering};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            ANTIALIASED_QUALITY, BeginPaint, CLIP_DEFAULT_PRECIS, CreateFontW, CreateRoundRectRgn,
            CreateSolidBrush, DEFAULT_CHARSET, DeleteObject, EndPaint, FF_DONTCARE, FW_NORMAL,
            FW_SEMIBOLD, FillRect, GetDC, GetMonitorInfoW, GetTextExtentPoint32W, HFONT,
            InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
            OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
            SetWindowRgn, TRANSPARENT, TextOutW,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                GetClientRect, GetCursorPos, GetForegroundWindow, HWND_TOPMOST, IDI_APPLICATION,
                LoadIconW, MF_STRING, PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE,
                SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos, ShowWindow,
                TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_DESTROY, WM_LBUTTONDOWN,
                WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_PAINT, WM_RBUTTONUP, WNDCLASSW,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::w,
};

use super::hooks::{Event, PAUSED, send};

const WM_STRIP: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
/// Space around each word, and between the strip and the taskbar.
const PAD_X: i32 = 16;
const PAD_Y: i32 = 9;
const GAP_ABOVE_TASKBAR: i32 = 14;
const MA_NOACTIVATE: isize = 3;

pub struct Strip {
    pub words: Vec<String>,
    /// Font height in pixels.
    pub text_size: u32,
    pub dark: bool,
}

struct Palette {
    background: COLORREF,
    text: COLORREF,
    divider: COLORREF,
}

impl Strip {
    fn palette(&self) -> Palette {
        if self.dark {
            Palette {
                background: COLORREF(0x002B_2B2B),
                text: COLORREF(0x00EE_EEEE),
                divider: COLORREF(0x005A_5A5A),
            }
        } else {
            Palette {
                background: COLORREF(0x00F6_F6F6),
                text: COLORREF(0x0020_2020),
                divider: COLORREF(0x00C8_C8C8),
            }
        }
    }
}

/// What is on screen, plus the right edge of each word's cell so a click can be mapped to a suggestion.
struct Shown {
    strip: Strip,
    edges: Vec<i32>,
}

static STRIP: Mutex<Option<Shown>> = Mutex::new(None);

/// Shows the strip, or with None hides it. Safe to call from any thread.
pub fn show(overlay: HWND, strip: Option<Strip>) {
    *STRIP.lock().expect("strip lock") = strip.map(|strip| Shown {
        strip,
        edges: Vec::new(),
    });
    unsafe {
        let _ = PostMessageW(Some(overlay), WM_STRIP, WPARAM(0), LPARAM(0));
    }
}

pub fn create() -> HWND {
    unsafe {
        let instance = GetModuleHandleW(None).expect("own module handle");
        let class = w!("TypeaheadStrip");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        // No WS_EX_TRANSPARENT: the strip is clicked. WS_EX_NOACTIVATE keeps focus (and the caret) in the app being typed in.
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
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
        .expect("strip window");
        add_tray(hwnd);
        hwnd
    }
}

unsafe fn font(height: u32, bold: bool) -> HFONT {
    unsafe {
        CreateFontW(
            -(height as i32),
            0,
            0,
            0,
            if bold { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32,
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

/// The first word (the one Tab takes) is drawn semi-bold.
fn is_primary(index: usize) -> bool {
    index == 0
}

unsafe fn update(hwnd: HWND) {
    let mut guard = STRIP.lock().expect("strip lock");
    let Some(shown) = guard.as_mut() else {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return;
    };
    unsafe {
        let hdc = GetDC(Some(hwnd));
        let mut edges = Vec::new();
        let (mut width, mut line) = (0, 0);
        for (i, word) in shown.strip.words.iter().enumerate() {
            let text: Vec<u16> = word.encode_utf16().collect();
            let font = font(shown.strip.text_size, is_primary(i));
            let old = SelectObject(hdc, font.into());
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(hdc, &text, &mut size);
            SelectObject(hdc, old);
            let _ = DeleteObject(font.into());
            width += size.cx + 2 * PAD_X;
            line = line.max(size.cy);
            edges.push(width);
        }
        ReleaseDC(Some(hwnd), hdc);
        shown.edges = edges;
        let height = line + 2 * PAD_Y;

        // Centered above the taskbar of the screen the typing app is on.
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let screen = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(screen, &mut monitor);
        let work = monitor.rcWork;
        let x = work.left + (work.right - work.left - width) / 2;
        let y = work.bottom - height - GAP_ABOVE_TASKBAR;
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        // Rounded corners; the system takes ownership of the region.
        let corner = height / 2;
        SetWindowRgn(
            hwnd,
            Some(CreateRoundRectRgn(
                0,
                0,
                width + 1,
                height + 1,
                corner,
                corner,
            )),
            true,
        );
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    unsafe {
        let hdc = BeginPaint(hwnd, &mut ps);
        if let Some(shown) = STRIP.lock().expect("strip lock").as_ref() {
            let colors = shown.strip.palette();
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            let background = CreateSolidBrush(colors.background);
            FillRect(hdc, &rect, background);
            let _ = DeleteObject(background.into());
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, colors.text);
            let divider = CreateSolidBrush(colors.divider);
            let mut left = 0;
            for (i, (word, &right)) in shown.strip.words.iter().zip(&shown.edges).enumerate() {
                let font = font(shown.strip.text_size, is_primary(i));
                let old = SelectObject(hdc, font.into());
                let text: Vec<u16> = word.encode_utf16().collect();
                let _ = TextOutW(hdc, left + PAD_X, PAD_Y, &text);
                SelectObject(hdc, old);
                let _ = DeleteObject(font.into());
                if i + 1 < shown.edges.len() {
                    let line = RECT {
                        left: right,
                        top: rect.bottom / 4,
                        right: right + 1,
                        bottom: rect.bottom - rect.bottom / 4,
                    };
                    FillRect(hdc, &line, divider);
                }
                left = right;
            }
            let _ = DeleteObject(divider.into());
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

/// A click on the strip picks the suggestion under the pointer.
fn click(x: i32) {
    let guard = STRIP.lock().expect("strip lock");
    let Some(shown) = guard.as_ref() else { return };
    if let Some(index) = shown.edges.iter().position(|&right| x < right) {
        send(Event::Pick(index));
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
        let _ = AppendMenuW(menu, MF_STRING, 3, w!("Settings..."));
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
            3 => open_settings(),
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

/// The settings window is a separate program next to this one, so its UI toolkit never runs inside the keyboard hook's process.
fn open_settings() {
    let program = std::env::current_exe().map(|p| p.with_file_name("typeahead-settings.exe"));
    match program.and_then(|p| std::process::Command::new(p).spawn()) {
        Ok(_) => {}
        Err(e) => super::message(&format!("Could not open settings: {e}")),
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
            WM_STRIP => update(hwnd),
            WM_PAINT => paint(hwnd),
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE),
            WM_LBUTTONDOWN => click(i32::from(lparam.0 as i16)),
            WM_TRAY if matches!((lparam.0 as u32) & 0xFFFF, WM_RBUTTONUP | WM_LBUTTONUP) => {
                tray_menu(hwnd)
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
    LRESULT(0)
}
