//! UI Automation: asks the focused control whether it is a password field.

use windows::Win32::{
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    },
    UI::Accessibility::{CUIAutomation, IUIAutomation},
};

pub struct Uia(IUIAutomation);

impl Uia {
    /// Must be created on the thread that will use it.
    pub fn new() -> Option<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .ok()
                .map(Self)
        }
    }

    /// None when the focused control can't be queried.
    pub fn is_password(&self) -> Option<bool> {
        unsafe {
            let focused = self.0.GetFocusedElement().ok()?;
            Some(focused.CurrentIsPassword().ok()?.as_bool())
        }
    }
}
