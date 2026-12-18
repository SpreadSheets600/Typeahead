use std::{
    mem::size_of,
    sync::Mutex,
    sync::atomic::{AtomicIsize, Ordering},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            ANTIALIASED_QUALITY, AddFontMemResourceEx, BeginPaint, CLIP_DEFAULT_PRECIS,
            CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DEFAULT_CHARSET,
            DeleteObject, EndPaint, FF_DONTCARE, FW_MEDIUM, FW_NORMAL, FillRect, GetDC,
            GetMonitorInfoW, GetTextExtentPoint32W, HDC, HFONT, InvalidateRect,
            MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, OUT_DEFAULT_PRECIS,
            PAINTSTRUCT, PS_SOLID, ReleaseDC, RoundRect, SelectObject, SetBkMode, SetTextColor,
            SetWindowRgn, TRANSPARENT, TextOutW,
        },
        Graphics::{
            Direct2D::{
                Common::{
                    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
                },
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1CreateFactory,
                ID2D1Factory,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
                DWriteCreateFactory, IDWriteFactory,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                GetClientRect, GetCursorPos, GetForegroundWindow, GetSystemMetrics, HICON,
                HWND_TOPMOST, IDI_APPLICATION, IMAGE_ICON, IsWindowVisible, KillTimer, LR_SHARED,
                LWA_ALPHA, LoadIconW, LoadImageW, MF_STRING, PostMessageW, PostQuitMessage,
                RegisterClassW, SM_CXSMICON, SM_CYSMICON, SPI_GETCLIENTAREAANIMATION, SW_HIDE,
                SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetLayeredWindowAttributes,
                SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW, TPM_RETURNCMD,
                TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP,
                WM_MOUSEACTIVATE, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{PCWSTR, w},
};

use engine::settings::Settings;

use super::{
    anchor::Place,
    hooks::{Event, PAUSED, send},
};

const WM_STRIP: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const WM_GHOST: u32 = WM_APP + 3;
/// Space around each word, and between the strip and the taskbar.
const PAD_X: i32 = 12;
const PAD_Y: i32 = 6;
/// The strip is a rounded tray with each word in a cell inside it, like the segmented controls in the app.
const INSET: i32 = 4;
const GAP_ABOVE_TASKBAR: i32 = 14;
const GAP_ABOVE_TEXT: i32 = 6;
/// With no caret known, the strip sits this far above the window's bottom edge: just above a chat app's input box.
const GAP_ABOVE_WINDOW_BOTTOM: i32 = 110;
const MA_NOACTIVATE: isize = 3;
/// Space on each side of the ghost text.
const GHOST_PAD: i32 = 2;
/// Space around the pill the ghost text floats on when the caret is unknown.
const FLOAT_PAD_X: i32 = 10;
const FLOAT_PAD_Y: i32 = 4;
/// Corner diameter of the strip and of the chip behind the first suggestion.
const CORNER: i32 = 16;
/// Corner diameter of the cell behind the first suggestion.
const CELL_CORNER: i32 = 12;

pub struct Strip {
    pub words: Vec<String>,
    /// The half-typed word, shown in front of the suggestions so you don't have to look back at the text box.
    pub typed: String,
    /// `typed` is the "keep ..." chip that takes the last correction back, and a click on it does so.
    pub undo: bool,
    /// Where the strip goes; None docks it above the taskbar.
    pub place: Option<Place>,
    /// Font height in pixels.
    pub text_size: u32,
    pub dark: bool,
}

/// 0xRRGGBB as GDI wants it (0x00BBGGRR).
const fn rgb(hex: u32) -> COLORREF {
    COLORREF(((hex & 0xFF) << 16) | (hex & 0xFF00) | (hex >> 16))
}

struct Palette {
    background: COLORREF,
    /// One-pixel outline, so the strip reads on any page colour.
    border: COLORREF,
    /// Behind the first suggestion, the one Tab takes.
    chip: COLORREF,
    /// The undo chip's text.
    accent: COLORREF,
    text: COLORREF,
    muted: COLORREF,
}

/// What follows the caret as faint text: the rest of the word Tab would complete.
pub struct Ghost {
    pub text: String,
    /// The letters already typed, shown in front of `text` when the ghost floats instead of following the caret.
    pub typed: String,
    /// Where the caret is unknown, show the whole word on a small pill near the text box instead of hiding.
    pub floating: bool,
    /// Only a known caret position gets ghost text; a guess would put it over the wrong words.
    pub place: Option<Place>,
    pub text_size: u32,
    pub dark: bool,
    /// Percent.
    pub opacity: u32,
}

impl Strip {
    fn palette(&self) -> Palette {
        palette(self.dark)
    }
}

fn palette(dark: bool) -> Palette {
    // Neutral greys with one blue accent, the same palette as the settings window and the editor.
    if dark {
        Palette {
            background: rgb(0x242426),
            border: rgb(0x38383B),
            chip: rgb(0x3A3A3D),
            accent: rgb(0x8AB4F8),
            text: rgb(0xF2F2F3),
            muted: rgb(0x9A9A9F),
        }
    } else {
        Palette {
            background: rgb(0xF1F1EF),
            border: rgb(0xDCDCD8),
            chip: rgb(0xFFFFFF),
            accent: rgb(0x2F6FDD),
            text: rgb(0x242426),
            muted: rgb(0x6A6A6F),
        }
    }
}

/// What is on screen, plus the right edge of each word's cell so a click can be mapped to a suggestion.
struct Shown {
    strip: Strip,
    /// Width of the typed-word cell in front of the suggestions (0 when empty).
    lead: i32,
    edges: Vec<i32>,
}

static STRIP: Mutex<Option<Shown>> = Mutex::new(None);
static GHOST: Mutex<Option<Ghost>> = Mutex::new(None);
/// The click-through window that draws the ghost text.
static GHOST_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// The strip fades in and rises into place when it appears; later changes while it is up are not animated.
const FADE: Duration = Duration::from_millis(140);
const RISE: i32 = 6;
const ANIM_TIMER: usize = 1;

struct Anim {
    start: Instant,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

static ANIM: Mutex<Option<Anim>> = Mutex::new(None);

/// Off when Windows animations are turned off, so reduced motion is respected.
fn animations_enabled() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut _),
            Default::default(),
        )
        .is_ok()
            && on.as_bool()
    }
}

/// Puts the strip where the animation says it is right now, and stops the timer once it has arrived.
unsafe fn step(hwnd: HWND) {
    let mut guard = ANIM.lock().expect("anim lock");
    let Some(anim) = guard.as_ref() else { return };
    let t = (anim.start.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
    let eased = 1.0 - (1.0 - t).powi(3);
    let y = anim.y + (RISE as f32 * (1.0 - eased)) as i32;
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (255.0 * eased) as u8, LWA_ALPHA);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            anim.x,
            y,
            anim.width,
            anim.height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if t >= 1.0 {
            let _ = KillTimer(Some(hwnd), ANIM_TIMER);
            *guard = None;
        }
    }
}

/// Shows the ghost text, or with None hides it. Safe to call from any thread.
pub fn show_ghost(overlay: HWND, ghost: Option<Ghost>) {
    *GHOST.lock().expect("ghost lock") = ghost;
    unsafe {
        let _ = PostMessageW(Some(overlay), WM_GHOST, WPARAM(0), LPARAM(0));
    }
}

unsafe fn update_ghost() {
    let window = HWND(GHOST_WINDOW.load(Ordering::Relaxed) as *mut _);
    let guard = GHOST.lock().expect("ghost lock");
    let Some(ghost) = guard.as_ref() else {
        unsafe {
            let _ = ShowWindow(window, SW_HIDE);
        }
        return;
    };
    let at_caret = match ghost.place {
        Some(Place::Above { x, top }) => Some((x, top)),
        _ => None,
    };
    if at_caret.is_none() && !ghost.floating {
        unsafe {
            let _ = ShowWindow(window, SW_HIDE);
        }
        return;
    }
    unsafe {
        let hdc = GetDC(Some(window));
        let shown = if at_caret.is_some() {
            ghost.text.clone()
        } else {
            format!("{}{}", ghost.typed, ghost.text)
        };
        let text: Vec<u16> = shown.encode_utf16().collect();
        let font = font(ghost.text_size, false);
        let old = SelectObject(hdc, font.into());
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(hdc, &text, &mut size);
        SelectObject(hdc, old);
        let _ = DeleteObject(font.into());
        ReleaseDC(Some(window), hdc);
        let (x, y, width, height) = match at_caret {
            Some((x, top)) => (x, top, size.cx + 2 * GHOST_PAD, size.cy),
            None => {
                let (width, height) = (size.cx + 2 * FLOAT_PAD_X, size.cy + 2 * FLOAT_PAD_Y);
                let mut monitor = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let screen = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
                let _ = GetMonitorInfoW(screen, &mut monitor);
                let work = monitor.rcWork;
                let fit_x = |x: i32| x.clamp(work.left, (work.right - width).max(work.left));
                match ghost.place {
                    Some(Place::Window {
                        left,
                        right,
                        bottom,
                    }) => (
                        fit_x(left + (right - left - width) / 2),
                        (bottom - height - GAP_ABOVE_WINDOW_BOTTOM)
                            .min(work.bottom - height - GAP_ABOVE_TASKBAR),
                        width,
                        height,
                    ),
                    _ => (
                        work.left + (work.right - work.left - width) / 2,
                        work.bottom - height - GAP_ABOVE_TASKBAR,
                        width,
                        height,
                    ),
                }
            }
        };
        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        // The floating pill has rounded corners like the strip; text at the caret stays a plain rectangle.
        let round = if at_caret.is_none() {
            CORNER.min(height)
        } else {
            0
        };
        SetWindowRgn(
            window,
            (round > 0).then(|| CreateRoundRectRgn(0, 0, width + 1, height + 1, round, round)),
            true,
        );
        let _ = SetLayeredWindowAttributes(
            window,
            COLORREF(0),
            (255 * ghost.opacity / 100) as u8,
            LWA_ALPHA,
        );
        let _ = InvalidateRect(Some(window), None, true);
    }
}

unsafe fn paint_ghost(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    unsafe {
        let hdc = BeginPaint(hwnd, &mut ps);
        if let Some(ghost) = GHOST.lock().expect("ghost lock").as_ref() {
            let colors = palette(ghost.dark);
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            let background = CreateSolidBrush(colors.background);
            if matches!(ghost.place, Some(Place::Above { .. })) {
                FillRect(hdc, &rect, background);
            } else {
                let outline = CreatePen(PS_SOLID, 1, colors.border);
                let (old_brush, old_pen) = (
                    SelectObject(hdc, background.into()),
                    SelectObject(hdc, outline.into()),
                );
                let _ = RoundRect(hdc, 0, 0, rect.right, rect.bottom, CORNER, CORNER);
                SelectObject(hdc, old_brush);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(outline.into());
            }
            let _ = DeleteObject(background.into());
            let font = font(ghost.text_size, false);
            let old = SelectObject(hdc, font.into());
            SetBkMode(hdc, TRANSPARENT);
            if matches!(ghost.place, Some(Place::Above { .. })) {
                SetTextColor(hdc, colors.muted);
                let text: Vec<u16> = ghost.text.encode_utf16().collect();
                let _ = TextOutW(hdc, GHOST_PAD, 0, &text);
            } else {
                // Floating: what you typed in the normal colour, the rest faint.
                let typed: Vec<u16> = ghost.typed.encode_utf16().collect();
                let mut size = SIZE::default();
                let _ = GetTextExtentPoint32W(hdc, &typed, &mut size);
                SetTextColor(hdc, colors.text);
                let _ = TextOutW(hdc, FLOAT_PAD_X, FLOAT_PAD_Y, &typed);
                SetTextColor(hdc, colors.muted);
                let rest: Vec<u16> = ghost.text.encode_utf16().collect();
                let _ = TextOutW(hdc, FLOAT_PAD_X + size.cx, FLOAT_PAD_Y, &rest);
            }
            SelectObject(hdc, old);
            let _ = DeleteObject(font.into());
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn ghost_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                paint_ghost(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Shows the strip, or with None hides it. Safe to call from any thread.
pub fn show(overlay: HWND, strip: Option<Strip>) {
    *STRIP.lock().expect("strip lock") = strip.map(|strip| Shown {
        strip,
        lead: 0,
        edges: Vec::new(),
    });
    unsafe {
        let _ = PostMessageW(Some(overlay), WM_STRIP, WPARAM(0), LPARAM(0));
    }
}

/// The app's font, for the strip as well. GDI sees it only while this program runs.
const INTER: &[u8] = include_bytes!("../../../desktop/assets/fonts/Inter.ttf");

pub fn create() -> HWND {
    unsafe {
        let mut loaded = 0u32;
        AddFontMemResourceEx(INTER.as_ptr().cast(), INTER.len() as u32, None, &mut loaded);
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
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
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
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        // Clicks and the mouse pointer go straight through the ghost text to the app below.
        let ghost_class = w!("TypeaheadGhost");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(ghost_proc),
            hInstance: instance.into(),
            lpszClassName: ghost_class,
            ..Default::default()
        });
        let ghost = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            ghost_class,
            w!("Typeahead ghost"),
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
        .expect("ghost window");
        let _ = SetLayeredWindowAttributes(ghost, COLORREF(0), 210, LWA_ALPHA);
        GHOST_WINDOW.store(ghost.0 as isize, Ordering::Relaxed);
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
            if bold { FW_MEDIUM.0 } else { FW_NORMAL.0 } as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            FF_DONTCARE.0 as u32,
            w!("Inter"),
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
            *ANIM.lock().expect("anim lock") = None;
            let _ = KillTimer(Some(hwnd), ANIM_TIMER);
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return;
    };
    unsafe {
        let hdc = GetDC(Some(hwnd));
        let measure = |text: &str, bold: bool| {
            let text: Vec<u16> = text.encode_utf16().collect();
            let font = font(shown.strip.text_size, bold);
            let old = SelectObject(hdc, font.into());
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(hdc, &text, &mut size);
            SelectObject(hdc, old);
            let _ = DeleteObject(font.into());
            size
        };
        let mut line = 0;
        let mut width = INSET;
        shown.lead = 0;
        if !shown.strip.typed.is_empty() {
            let size = measure(&shown.strip.typed, false);
            width += size.cx + 2 * PAD_X;
            line = size.cy;
            shown.lead = width;
        }
        let mut edges = Vec::new();
        for (i, word) in shown.strip.words.iter().enumerate() {
            let size = measure(word, is_primary(i));
            width += size.cx + 2 * PAD_X;
            line = line.max(size.cy);
            edges.push(width);
        }
        ReleaseDC(Some(hwnd), hdc);
        shown.edges = edges;
        width += INSET;
        let height = line + 2 * (PAD_Y + INSET);

        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let screen = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(screen, &mut monitor);
        let work = monitor.rcWork;
        // Just above the text being typed when we know where it is (and there is room), else near the bottom of
        // the window being typed in, else centered above the taskbar.
        let fit_x = |x: i32| x.clamp(work.left, (work.right - width).max(work.left));
        let (x, y) = match shown.strip.place {
            Some(Place::Above { x, top }) if top - height - GAP_ABOVE_TEXT >= work.top => {
                (fit_x(x), top - height - GAP_ABOVE_TEXT)
            }
            Some(Place::Window {
                left,
                right,
                bottom,
            }) => (
                fit_x(left + (right - left - width) / 2),
                (bottom - height - GAP_ABOVE_WINDOW_BOTTOM)
                    .min(work.bottom - height - GAP_ABOVE_TASKBAR),
            ),
            _ => (
                work.left + (work.right - work.left - width) / 2,
                work.bottom - height - GAP_ABOVE_TASKBAR,
            ),
        };
        let appearing = !IsWindowVisible(hwnd).as_bool();
        let mut anim = ANIM.lock().expect("anim lock");
        match anim.as_mut() {
            Some(running) => {
                (running.x, running.y, running.width, running.height) = (x, y, width, height)
            }
            None if appearing && animations_enabled() => {
                *anim = Some(Anim {
                    start: Instant::now(),
                    x,
                    y,
                    width,
                    height,
                });
                let _ = SetTimer(Some(hwnd), ANIM_TIMER, 15, None);
            }
            None => {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        drop(anim);
        step(hwnd);
        // Rounded corners; the system takes ownership of the region.
        let corner = CORNER.min(height);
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
            let outline = CreatePen(PS_SOLID, 1, colors.border);
            let (old_brush, old_pen) = (
                SelectObject(hdc, background.into()),
                SelectObject(hdc, outline.into()),
            );
            let _ = RoundRect(hdc, 0, 0, rect.right, rect.bottom, CORNER, CORNER);
            // The first suggestion sits on a raised cell, so it is clear what Tab takes.
            if let Some(&first) = shown.edges.first() {
                let chip = CreateSolidBrush(colors.chip);
                let none = CreatePen(PS_SOLID, 1, colors.chip);
                SelectObject(hdc, chip.into());
                SelectObject(hdc, none.into());
                let from = if shown.lead > 0 { shown.lead } else { INSET };
                let _ = RoundRect(
                    hdc,
                    from,
                    INSET,
                    first,
                    rect.bottom - INSET,
                    CELL_CORNER,
                    CELL_CORNER,
                );
                SelectObject(hdc, old_brush);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(chip.into());
                let _ = DeleteObject(none.into());
            }
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(background.into());
            let _ = DeleteObject(outline.into());
            SetBkMode(hdc, TRANSPARENT);
            let top = INSET + PAD_Y;
            let mut left = INSET;
            if shown.lead > 0 {
                let font = font(shown.strip.text_size, false);
                let old = SelectObject(hdc, font.into());
                SetTextColor(
                    hdc,
                    if shown.strip.undo {
                        colors.accent
                    } else {
                        colors.muted
                    },
                );
                let typed: Vec<u16> = shown.strip.typed.encode_utf16().collect();
                let _ = TextOutW(hdc, left + PAD_X, top, &typed);
                SelectObject(hdc, old);
                let _ = DeleteObject(font.into());
                left = shown.lead;
            }
            for (i, (word, &right)) in shown.strip.words.iter().zip(&shown.edges).enumerate() {
                let font = font(shown.strip.text_size, is_primary(i));
                let old = SelectObject(hdc, font.into());
                SetTextColor(
                    hdc,
                    if is_primary(i) {
                        colors.text
                    } else {
                        colors.muted
                    },
                );
                let text: Vec<u16> = word.encode_utf16().collect();
                if engine::emoji::is_emoji(word) {
                    let cell = RECT {
                        left,
                        top: INSET,
                        right,
                        bottom: rect.bottom - INSET,
                    };
                    // GDI draws emoji in one colour; DirectWrite draws the system's colour emoji.
                    if draw_emoji(hdc, &text, cell, shown.strip.text_size).is_err() {
                        let _ = TextOutW(hdc, left + PAD_X, top, &text);
                    }
                } else {
                    let _ = TextOutW(hdc, left + PAD_X, top, &text);
                }
                SelectObject(hdc, old);
                let _ = DeleteObject(font.into());
                left = right;
            }
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Draws an emoji centred in `cell` in colour, like the rest of Windows shows it.
unsafe fn draw_emoji(hdc: HDC, text: &[u16], cell: RECT, size: u32) -> windows::core::Result<()> {
    unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            // 96 dpi: one unit is one pixel, like the GDI text around it.
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let target = factory.CreateDCRenderTarget(&props)?;
        target.BindDC(hdc, &cell)?;
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let format = write.CreateTextFormat(
            w!("Segoe UI Emoji"),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size as f32,
            w!(""),
        )?;
        format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
        let area = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: (cell.right - cell.left) as f32,
            bottom: (cell.bottom - cell.top) as f32,
        };
        target.BeginDraw();
        target.DrawText(
            text,
            &format,
            &area,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        target.EndDraw(None, None)
    }
}

/// A click on the strip picks the suggestion under the pointer.
fn click(x: i32) {
    let guard = STRIP.lock().expect("strip lock");
    let Some(shown) = guard.as_ref() else { return };
    if x < shown.lead {
        if shown.strip.undo {
            send(Event::UndoFix);
        }
        return;
    }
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
        // The app icon embedded by build.rs (resource 1), at the small-icon size the tray uses.
        let instance = GetModuleHandleW(None).expect("own module handle");
        nid.hIcon = LoadImageW(
            Some(instance.into()),
            PCWSTR(1 as _),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        )
        .map(|h| HICON(h.0))
        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        .expect("an icon");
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
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            4,
            if Settings::load().show_strip {
                w!("Hide suggestions\tCtrl+Alt+Space")
            } else {
                w!("Show suggestions\tCtrl+Alt+Space")
            },
        );
        let _ = AppendMenuW(menu, MF_STRING, 3, w!("Settings..."));
        let _ = AppendMenuW(menu, MF_STRING, 5, w!("Open editor"));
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
            3 => open_app("--settings"),
            5 => open_app("--editor"),
            4 => send(Event::ToggleStrip),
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

/// The editor (with the settings) is this same program started with `--editor` or `--settings`, so its GPU memory is
/// released when the window closes.
fn open_app(arg: &str) {
    let started =
        std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(arg).spawn());
    if let Err(e) = started {
        super::message(&format!("Could not open the editor: {e}"));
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
            WM_GHOST => update_ghost(),
            WM_TIMER => step(hwnd),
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
