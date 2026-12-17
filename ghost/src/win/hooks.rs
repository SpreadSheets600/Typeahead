use std::sync::{
    OnceLock,
    atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering},
    mpsc::Sender,
};

use windows::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VIRTUAL_KEY, VK_BACK,
            VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_NUMLOCK,
            VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SCROLL, VK_SHIFT, VK_SPACE,
            VK_TAB,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetForegroundWindow, GetWindowThreadProcessId, KBDLLHOOKSTRUCT,
            LLKHF_INJECTED, MSLLHOOKSTRUCT, SetWindowsHookExW, WH_KEYBOARD_LL, WH_MOUSE_LL,
            WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
            WindowFromPoint,
        },
    },
};

pub enum Event {
    Char(char),
    Backspace,
    Enter,
    /// The caret moved or focus changed.
    Reset,
    /// Suggestion number `n` was chosen (Tab, Ctrl+digit or a click on the strip).
    Pick(usize),
    /// The undo chip on the strip was clicked: take the last correction back.
    UndoFix,
    /// Show or hide the suggestion strip (Ctrl+Alt+Space or the tray menu).
    ToggleStrip,
    Quit,
}

static TX: OnceLock<Sender<Event>> = OnceLock::new();
/// How many suggestions the strip shows, set by the worker; Tab and Ctrl+digit are only swallowed while it is non-zero.
pub static SHOWN: AtomicUsize = AtomicUsize::new(0);
/// The strip window: clicking it must not count as moving the caret.
static STRIP: AtomicIsize = AtomicIsize::new(0);
pub static PAUSED: AtomicBool = AtomicBool::new(false);

pub(super) fn send(event: Event) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(event);
    }
}

fn is_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(i32::from(vk.0)) < 0 }
}

fn is_modifier(vk: VIRTUAL_KEY) -> bool {
    [
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
        VK_CAPITAL,
        VK_LWIN,
        VK_RWIN,
        VK_NUMLOCK,
        VK_SCROLL,
    ]
    .contains(&vk)
}

/// The character this key press types in the foreground app's keyboard layout, if any.
fn typed_char(kb: &KBDLLHOOKSTRUCT) -> Option<char> {
    let mut state = [0u8; 256];
    for vk in [VK_SHIFT, VK_CONTROL, VK_MENU] {
        if is_down(vk) {
            state[vk.0 as usize] = 0x80;
        }
    }
    state[VK_CAPITAL.0 as usize] = unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } as u8 & 1;
    let mut buf = [0u16; 4];
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(thread);
        // Flag 4 leaves the layout's dead-key state alone, so this peek doesn't change what the app receives.
        let n = ToUnicodeEx(kb.vkCode, kb.scanCode, &state, &mut buf, 4, Some(layout));
        if n < 1 {
            return None;
        }
    }
    char::decode_utf16(buf)
        .next()?
        .ok()
        .filter(|c| !c.is_control())
}

fn on_key_down(kb: &KBDLLHOOKSTRUCT) -> bool {
    let vk = VIRTUAL_KEY(kb.vkCode as u16);
    if is_modifier(vk) {
        return false;
    }
    let (ctrl, alt) = (is_down(VK_CONTROL), is_down(VK_MENU));
    let shown = SHOWN.load(Ordering::Relaxed);
    if vk == VK_SPACE && ctrl && alt {
        send(Event::ToggleStrip);
        return true;
    }
    if vk == VK_TAB && !ctrl && !alt && shown > 0 {
        send(Event::Pick(0));
        return true;
    }
    // Ctrl+1..5 picks that suggestion.
    let digit = usize::from(vk.0).wrapping_sub(usize::from(b'0'));
    if ctrl && !alt && (1..=shown).contains(&digit) {
        send(Event::Pick(digit - 1));
        return true;
    }
    if vk == VK_BACK {
        send(Event::Backspace);
    } else if vk == VK_RETURN {
        send(Event::Enter);
    } else if ctrl != alt || is_down(VK_LWIN) || is_down(VK_RWIN) {
        // A shortcut, not typing. (Ctrl+Alt together is AltGr, which does type characters.)
        send(Event::Reset);
    } else {
        send(typed_char(kb).map_or(Event::Reset, Event::Char));
    }
    false
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && !PAUSED.load(Ordering::Relaxed) {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let is_down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        // Our own injected keystrokes (inserting a suggestion) must not feed back in.
        if is_down && kb.flags.0 & LLKHF_INJECTED.0 == 0 && on_key_down(kb) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0
        && matches!(
            wparam.0 as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
        )
    {
        let mouse = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let on_strip =
            unsafe { WindowFromPoint(mouse.pt) }.0 as isize == STRIP.load(Ordering::Relaxed);
        if !on_strip {
            send(Event::Reset);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Installs the global hooks. They run on the calling thread, which must pump messages.
pub fn install(tx: Sender<Event>, strip: HWND) {
    let _ = TX.set(tx);
    STRIP.store(strip.0 as isize, Ordering::Relaxed);
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None).expect("own module handle").into();
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(module), 0)
            .expect("keyboard hook");
        SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(module), 0).expect("mouse hook");
    }
}
