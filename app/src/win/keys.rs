use std::mem::size_of;

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_BACK, VK_RETURN,
};

const ENTER_SCAN: u16 = 0x1C;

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

pub fn replace_text(erase: usize, text: &str, then_enter: bool) -> bool {
    let mut inputs = Vec::new();
    for _ in 0..erase {
        inputs.extend(press(VK_BACK, 0, Default::default()));
    }
    for unit in text.encode_utf16() {
        inputs.extend(press(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE));
    }
    if then_enter {
        inputs.extend(press(VK_RETURN, ENTER_SCAN, Default::default()));
    }
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}
