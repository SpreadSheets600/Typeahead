use std::mem::size_of;

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_BACK,
    VK_LCONTROL, VK_RCONTROL,
};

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

pub fn replace_text(erase: usize, text: &str) -> bool {
    // With Ctrl still down from Ctrl+Z, each Backspace would erase a whole word.
    let ctrl: Vec<(VIRTUAL_KEY, KEYBD_EVENT_FLAGS)> = [
        (VK_LCONTROL, Default::default()),
        (VK_RCONTROL, KEYEVENTF_EXTENDEDKEY),
    ]
    .into_iter()
    .filter(|(vk, _)| unsafe { GetAsyncKeyState(i32::from(vk.0)) } < 0)
    .collect();
    let mut inputs: Vec<INPUT> = ctrl
        .iter()
        .map(|&(vk, side)| key(vk, 0, side | KEYEVENTF_KEYUP))
        .collect();
    for _ in 0..erase {
        inputs.extend(press(VK_BACK, 0, Default::default()));
    }
    for unit in text.encode_utf16() {
        inputs.extend(press(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE));
    }
    inputs.extend(ctrl.iter().map(|&(vk, side)| key(vk, 0, side)));
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}
