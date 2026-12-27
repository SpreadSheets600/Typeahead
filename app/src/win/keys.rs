use std::mem::size_of;

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_BACK,
    VK_LCONTROL, VK_LMENU, VK_RCONTROL, VK_RMENU,
};

// A key code nothing uses.
const UNUSED: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

fn key(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn press(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> [INPUT; 2] {
    [key(vk, scan, flags), key(vk, scan, flags | KEYEVENTF_KEYUP)]
}

// Alt pressed and let go with no key in between opens the menu of the program.
pub fn keep_menu_closed() {
    let inputs = press(UNUSED, 0, Default::default());
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

pub fn replace_text(erase: usize, text: &str) -> bool {
    // With Ctrl or Alt still down, each Backspace would do something else.
    let held: Vec<(VIRTUAL_KEY, KEYBD_EVENT_FLAGS)> = [
        (VK_LCONTROL, Default::default()),
        (VK_RCONTROL, KEYEVENTF_EXTENDEDKEY),
        (VK_LMENU, Default::default()),
        (VK_RMENU, KEYEVENTF_EXTENDEDKEY),
    ]
    .into_iter()
    .filter(|(vk, _)| unsafe { GetAsyncKeyState(i32::from(vk.0)) } < 0)
    .collect();
    let mut inputs: Vec<INPUT> = held
        .iter()
        .map(|&(vk, side)| key(vk, 0, side | KEYEVENTF_KEYUP))
        .collect();
    for _ in 0..erase {
        inputs.extend(press(VK_BACK, 0, Default::default()));
    }
    for unit in text.encode_utf16() {
        inputs.extend(press(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE));
    }
    inputs.extend(held.iter().map(|&(vk, side)| key(vk, 0, side)));
    if held.iter().any(|&(vk, _)| vk == VK_LMENU || vk == VK_RMENU) {
        inputs.extend(press(UNUSED, 0, Default::default()));
    }
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}
