//! The settings window: native controls that write settings.txt, which the worker reads again
//! within a second.
use std::{
    ffi::c_void,
    mem::size_of,
    sync::{
        Once,
        atomic::{AtomicIsize, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            COLOR_BTNFACE, CreateFontIndirectW, DeleteObject, GetSysColorBrush, HFONT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx},
            HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, SystemParametersInfoForDpi},
            WindowsAndMessaging::{
                BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON,
                CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CreateWindowExW,
                DefWindowProcW, DestroyWindow, ES_AUTOHSCROLL, GetDlgItem, GetSystemMetrics,
                GetWindowTextLengthW, GetWindowTextW, HMENU, LoadIconW, NONCLIENTMETRICSW,
                RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SPI_GETNONCLIENTMETRICS, SendMessageW,
                SetForegroundWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_DESTROY,
                WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_MINIMIZEBOX,
                WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
            },
        },
    },
    core::{PCWSTR, w},
};

use crate::settings::{Settings, StripPlace};

use super::wide;

/// The open window, or 0.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static FONT: AtomicIsize = AtomicIsize::new(0);

// IsDialogMessage sends these for Enter and Esc.
const SAVE: i32 = 1;
const CANCEL: i32 = 2;

const ENABLED: i32 = 100;
const SPELLING: i32 = 101;
const GRAMMAR: i32 = 102;
const LEARN: i32 = 103;
const SHOW_STRIP: i32 = 104;
const SUGGESTIONS: i32 = 105;
const PLACE: i32 = 106;
const TEXT_SIZE: i32 = 107;
const DARK: i32 = 108;
const FULLSCREEN: i32 = 109;
const EXCLUDED: i32 = 110;

const PLACES: [(&str, StripPlace); 3] = [
    ("Above the text", StripPlace::Above),
    ("Below the text", StripPlace::Below),
    ("Bottom of the screen", StripPlace::Bottom),
];
const TEXT_SIZES: [u32; 8] = [12, 14, 16, 18, 20, 24, 28, 32];

/// Client size at 96 DPI.
const WIDTH: i32 = 440;
const HEIGHT: i32 = 470;
const MARGIN: i32 = 20;
const ROW: i32 = 30;
/// Where the drop-downs start, right of their labels.
const FIELD_X: i32 = 200;

/// The settings window, or an invalid handle when it is closed; the message loop passes it
/// keys so Tab, Enter and Esc work.
pub fn window() -> HWND {
    HWND(WINDOW.load(Ordering::Relaxed) as *mut c_void)
}

/// Shows the settings window, or brings it forward when it is already open.
pub fn open() -> windows::core::Result<()> {
    unsafe {
        if !window().is_invalid() {
            let _ = SetForegroundWindow(window());
            return Ok(());
        }
        let instance = GetModuleHandleW(None)?;
        static REGISTER: Once = Once::new();
        REGISTER.call_once(|| {
            let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_STANDARD_CLASSES,
            });
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: w!("TypeaheadSettings"),
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                hIcon: LoadIconW(Some(instance.into()), PCWSTR(1 as _)).unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassW(&class);
        });

        let dpi = GetDpiForSystem();
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut frame = RECT {
            right: scale(WIDTH, dpi),
            bottom: scale(HEIGHT, dpi),
            ..Default::default()
        };
        AdjustWindowRectExForDpi(&mut frame, style, false, WINDOW_EX_STYLE(0), dpi)?;
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("TypeaheadSettings"),
            w!("Typeahead settings"),
            style | WS_VISIBLE,
            (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
            width,
            height,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        WINDOW.store(hwnd.0 as isize, Ordering::Relaxed);

        let mut metrics = NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            metrics.cbSize,
            Some(&mut metrics as *mut _ as *mut c_void),
            0,
            dpi,
        )?;
        let font = CreateFontIndirectW(&metrics.lfMessageFont);
        FONT.store(font.0 as isize, Ordering::Relaxed);
        fill(hwnd, dpi, font, &Settings::load());
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

fn scale(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}

/// Creates the controls, set to `settings`.
fn fill(hwnd: HWND, dpi: u32, font: HFONT, settings: &Settings) {
    let s = |v: i32| scale(v, dpi);
    let add = |class: PCWSTR,
               text: &str,
               style: i32,
               ex: WINDOW_EX_STYLE,
               id: i32,
               at: (i32, i32, i32, i32)| unsafe {
        let text = wide(text);
        let control = CreateWindowExW(
            ex,
            class,
            PCWSTR(text.as_ptr()),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32),
            s(at.0),
            s(at.1),
            s(at.2),
            s(at.3),
            Some(hwnd),
            Some(HMENU(id as isize as *mut c_void)),
            None,
            None,
        );
        if let Ok(control) = control {
            SendMessageW(
                control,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }
        control
    };
    let tab = WS_TABSTOP.0 as i32;
    let inner = WIDTH - 2 * MARGIN;
    let check = |id: i32, text: &str, on: bool, y: i32| unsafe {
        if let Ok(control) = add(
            w!("BUTTON"),
            text,
            BS_AUTOCHECKBOX | tab,
            WINDOW_EX_STYLE(0),
            id,
            (MARGIN, y, inner, 24),
        ) {
            SendMessageW(control, BM_SETCHECK, Some(WPARAM(usize::from(on))), None);
        }
    };
    let choice = |id: i32, label: &str, items: &[String], selected: usize, y: i32| unsafe {
        let _ = add(
            w!("STATIC"),
            label,
            0,
            WINDOW_EX_STYLE(0),
            -1,
            (MARGIN, y + 4, FIELD_X - MARGIN, 20),
        );
        let style = CBS_DROPDOWNLIST | tab | WS_VSCROLL.0 as i32;
        if let Ok(combo) = add(
            w!("COMBOBOX"),
            "",
            style,
            WINDOW_EX_STYLE(0),
            id,
            (FIELD_X, y, WIDTH - MARGIN - FIELD_X, 200),
        ) {
            for item in items {
                let item = wide(item);
                SendMessageW(
                    combo,
                    CB_ADDSTRING,
                    None,
                    Some(LPARAM(item.as_ptr() as isize)),
                );
            }
            SendMessageW(combo, CB_SETCURSEL, Some(WPARAM(selected)), None);
        }
    };

    let mut y = MARGIN;
    for (id, text, on) in [
        (ENABLED, "Typeahead is on", settings.enabled),
        (SPELLING, "Fix spelling as I type", settings.spelling),
        (
            GRAMMAR,
            "Fix grammar when a sentence ends",
            settings.grammar,
        ),
        (LEARN, "Learn my words, phrases and fixes", settings.learn),
        (SHOW_STRIP, "Show suggestions", settings.show_strip),
    ] {
        check(id, text, on, y);
        y += ROW;
    }
    y += 8;
    let counts: Vec<String> = (1..=5).map(|n| n.to_string()).collect();
    choice(
        SUGGESTIONS,
        "Suggestions",
        &counts,
        settings.suggestions.clamp(1, 5) - 1,
        y,
    );
    y += ROW + 4;
    let places: Vec<String> = PLACES.iter().map(|(name, _)| name.to_string()).collect();
    let place = PLACES
        .iter()
        .position(|(_, p)| *p == settings.strip_place)
        .unwrap_or(0);
    choice(PLACE, "Strip position", &places, place, y);
    y += ROW + 4;
    let sizes: Vec<String> = TEXT_SIZES.iter().map(|n| n.to_string()).collect();
    let size = TEXT_SIZES
        .iter()
        .position(|&n| n >= settings.text_size)
        .unwrap_or(TEXT_SIZES.len() - 1);
    choice(TEXT_SIZE, "Text size", &sizes, size, y);
    y += ROW + 8;
    check(DARK, "Dark suggestion strip", settings.dark, y);
    y += ROW;
    check(
        FULLSCREEN,
        "Also work in full-screen apps",
        settings.in_fullscreen,
        y,
    );
    y += ROW + 8;
    let _ = add(
        w!("STATIC"),
        "Leave these apps alone, comma separated (like code.exe):",
        0,
        WINDOW_EX_STYLE(0),
        -1,
        (MARGIN, y, inner, 20),
    );
    y += 22;
    let _ = add(
        w!("EDIT"),
        &settings.excluded_apps.join(", "),
        ES_AUTOHSCROLL | tab,
        WS_EX_CLIENTEDGE,
        EXCLUDED,
        (MARGIN, y, inner, 24),
    );

    let (button_w, button_h) = (96, 28);
    let bottom = HEIGHT - MARGIN - button_h;
    let _ = add(
        w!("BUTTON"),
        "Save",
        BS_DEFPUSHBUTTON | tab,
        WINDOW_EX_STYLE(0),
        SAVE,
        (
            WIDTH - MARGIN - 2 * button_w - 8,
            bottom,
            button_w,
            button_h,
        ),
    );
    let _ = add(
        w!("BUTTON"),
        "Cancel",
        BS_PUSHBUTTON | tab,
        WINDOW_EX_STYLE(0),
        CANCEL,
        (WIDTH - MARGIN - button_w, bottom, button_w, button_h),
    );
}

/// The settings as the controls show them.
unsafe fn read(hwnd: HWND) -> Settings {
    unsafe {
        let item = |id: i32| GetDlgItem(Some(hwnd), id).unwrap_or_default();
        let checked = |id: i32| SendMessageW(item(id), BM_GETCHECK, None, None).0 == 1;
        let selected = |id: i32| {
            usize::try_from(SendMessageW(item(id), CB_GETCURSEL, None, None).0).unwrap_or(0)
        };
        let edit = item(EXCLUDED);
        let mut text = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
        let len = GetWindowTextW(edit, &mut text);
        let apps = String::from_utf16_lossy(&text[..len.max(0) as usize]);
        Settings {
            enabled: checked(ENABLED),
            spelling: checked(SPELLING),
            grammar: checked(GRAMMAR),
            learn: checked(LEARN),
            show_strip: checked(SHOW_STRIP),
            suggestions: selected(SUGGESTIONS) + 1,
            strip_place: PLACES
                .get(selected(PLACE))
                .map_or(StripPlace::Above, |(_, p)| *p),
            text_size: TEXT_SIZES.get(selected(TEXT_SIZE)).copied().unwrap_or(16),
            dark: checked(DARK),
            in_fullscreen: checked(FULLSCREEN),
            excluded_apps: apps
                .split(',')
                .map(|a| a.trim().to_lowercase())
                .filter(|a| !a.is_empty())
                .collect(),
            ..Settings::load()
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
            WM_COMMAND => match (wparam.0 & 0xFFFF) as i32 {
                SAVE => {
                    if let Err(e) = read(hwnd).save() {
                        super::message(&format!("Could not save the settings: {e}"));
                        return LRESULT(0);
                    }
                    let _ = DestroyWindow(hwnd);
                }
                CANCEL => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
            },
            WM_DESTROY => {
                WINDOW.store(0, Ordering::Relaxed);
                let font = FONT.swap(0, Ordering::Relaxed);
                let _ = DeleteObject(HFONT(font as *mut c_void).into());
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
    LRESULT(0)
}
