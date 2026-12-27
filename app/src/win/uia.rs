use std::ffi::c_void;

use windows::{
    Win32::{
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            },
            Ole::{SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound},
        },
        UI::Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
            IUIAutomationTextPattern2, IUIAutomationTextRange, IUIAutomationValuePattern,
            TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_ComboBoxControlTypeId,
            UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_TextPattern2Id,
            UIA_TextPatternId, UIA_ValuePatternId,
        },
    },
    core::BOOL,
};

pub struct Uia(IUIAutomation);

#[derive(Clone, Copy, PartialEq)]
pub enum Focus {
    TextBox,
    Password,
    Terminal,
    Other,
}

const TERMINAL_CLASSES: [&str; 2] = ["xterm", "TermControl"];

pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

fn rects(range: &IUIAutomationTextRange) -> Option<Vec<Rect>> {
    unsafe {
        let array = range.GetBoundingRectangles().ok()?;
        if array.is_null() {
            return None;
        }
        let (low, high) = (
            SafeArrayGetLBound(array, 1).ok()?,
            SafeArrayGetUBound(array, 1).ok()?,
        );
        let mut values = Vec::new();
        for i in low..=high {
            let mut v = 0f64;
            SafeArrayGetElement(array, &i, (&mut v as *mut f64).cast::<c_void>()).ok()?;
            values.push(v);
        }
        let _ = SafeArrayDestroy(array);
        Some(
            values
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| Rect {
                    x: c[0] as i32,
                    y: c[1] as i32,
                    w: c[2] as i32,
                    h: c[3] as i32,
                })
                .collect(),
        )
    }
}

impl Uia {
    pub fn new() -> Option<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .ok()
                .map(Self)
        }
    }

    pub fn focus(&self) -> Option<Focus> {
        unsafe {
            let focused = self.0.GetFocusedElement().ok()?;
            if focused.CurrentIsPassword().ok()?.as_bool() {
                return Some(Focus::Password);
            }
            let class = focused.CurrentClassName().unwrap_or_default().to_string();
            if TERMINAL_CLASSES.iter().any(|name| class.contains(name)) {
                return Some(Focus::Terminal);
            }
            let kind = focused.CurrentControlType().ok()?;
            let read_only = focused
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|value| value.CurrentIsReadOnly());
            let has_text = || {
                focused
                    .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    .is_ok()
            };
            let text_box = match read_only {
                Ok(read_only) => {
                    !read_only.as_bool()
                        && (kind == UIA_EditControlTypeId
                            || kind == UIA_ComboBoxControlTypeId
                            || has_text())
                }
                Err(_) => {
                    kind == UIA_EditControlTypeId || kind == UIA_DocumentControlTypeId && has_text()
                }
            };
            Some(if text_box {
                Focus::TextBox
            } else {
                Focus::Other
            })
        }
    }

    pub fn focus_rect(&self) -> Option<Rect> {
        unsafe {
            let focused = self.0.GetFocusedElement().ok()?;
            let r = focused.CurrentBoundingRectangle().ok()?;
            Some(Rect {
                x: r.left,
                y: r.top,
                w: r.right - r.left,
                h: r.bottom - r.top,
            })
        }
    }

    fn caret_range(focused: &IUIAutomationElement) -> Option<IUIAutomationTextRange> {
        unsafe {
            if let Ok(pattern) =
                focused.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
            {
                let mut active = BOOL::default();
                if let Ok(range) = pattern.GetCaretRange(&mut active) {
                    return Some(range);
                }
            }
            let pattern: IUIAutomationTextPattern =
                focused.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
            let selection = pattern.GetSelection().ok()?;
            if selection.Length().ok()? < 1 {
                return None;
            }
            selection.GetElement(0).ok()
        }
    }

    pub fn caret(&self) -> Option<Rect> {
        unsafe {
            let focused = self.0.GetFocusedElement().ok()?;

            let before = Self::caret_range(&focused)?.Clone().ok()?;
            before
                .MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1)
                .ok()?;
            let last = rects(&before)?.pop()?;
            Some(Rect {
                x: last.x + last.w,
                y: last.y,
                w: 0,
                h: last.h,
            })
        }
    }
}
