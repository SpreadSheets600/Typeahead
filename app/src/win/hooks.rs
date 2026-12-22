use std::sync::{
    OnceLock,
    atomic::{AtomicIsize, AtomicU32, AtomicUsize, Ordering},
    mpsc::{Sender, SyncSender, sync_channel},
};
use std::time::Duration;

use engine::Fix;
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
            WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
            WM_SYSKEYUP, WindowFromPoint,
        },
    },
};

use super::keys::replace_text;

pub enum Event {
    Char(char),
    Backspace,
    Enter(Option<SyncSender<Option<Fix>>>),

    Reset,

    Pick(usize),

    UndoFix,

    ToggleStrip,

    Pause,
    Quit,
}

const ENTER_WAIT: Duration = Duration::from_millis(200);

static TX: OnceLock<Sender<Event>> = OnceLock::new();

pub static SHOWN: AtomicUsize = AtomicUsize::new(0);

static STRIP: AtomicIsize = AtomicIsize::new(0);

static HELD: AtomicU32 = AtomicU32::new(0);

pub static SENT: AtomicUsize = AtomicUsize::new(0);

pub(super) fn send(event: Event) {
    if let Some(tx) = TX.get() {
        SENT.fetch_add(1, Ordering::SeqCst);
        let _ = tx.send(event);
    }
}

fn checked_enter() -> bool {
    let (reply, answer) = sync_channel(1);
    send(Event::Enter(Some(reply)));
    let Ok(Some(fix)) = answer.recv_timeout(ENTER_WAIT) else {
        return false;
    };
    replace_text(fix.erase, &fix.text, true)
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
    let (ctrl, alt, shift) = (is_down(VK_CONTROL), is_down(VK_MENU), is_down(VK_SHIFT));
    let repeat = HELD.swap(kb.vkCode, Ordering::Relaxed) == kb.vkCode;
    let shown = SHOWN.load(Ordering::Relaxed);
    if vk == VK_SPACE && ctrl && alt {
        if !repeat {
            send(Event::ToggleStrip);
        }
        return true;
    }
    if vk == VK_TAB && !ctrl && !alt && !shift && shown > 0 {
        if !repeat {
            send(Event::Pick(0));
        }
        return true;
    }

    let digit = usize::from(vk.0).wrapping_sub(usize::from(b'0'));
    if ctrl && !alt && (1..=shown).contains(&digit) {
        if !repeat {
            send(Event::Pick(digit - 1));
        }
        return true;
    }
    if vk == VK_BACK && (ctrl || alt) {
        send(Event::Reset);
        return false;
    }
    if vk == VK_BACK {
        send(Event::Backspace);
    } else if vk == VK_RETURN {
        if !ctrl && !alt {
            return checked_enter();
        }
        send(Event::Enter(None));
    } else if ctrl != alt || is_down(VK_LWIN) || is_down(VK_RWIN) {
        send(Event::Reset);
    } else {
        send(typed_char(kb).map_or(Event::Reset, Event::Char));
    }
    false
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let is_down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);

        let injected = kb.flags.0 & LLKHF_INJECTED.0 != 0;
        if is_down && !injected && on_key_down(kb) {
            return LRESULT(1);
        }
        if matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP) && !injected {
            let _ = HELD.compare_exchange(kb.vkCode, 0, Ordering::Relaxed, Ordering::Relaxed);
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
