//! UI Automation: asks the focused control whether it is a password field and where its caret and box are.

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
            IUIAutomationTextPattern2, IUIAutomationTextRange, TextPatternRangeEndpoint_Start,
            TextUnit_Character, UIA_TextPattern2Id, UIA_TextPatternId,
        },
    },
    core::BOOL,
};

pub struct Uia(IUIAutomation);

/// A screen rectangle in physical pixels.
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Bounding rectangles of a text range as (left, top, width, height).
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

    /// The on-screen box of the focused control as (left, top, width, height).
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

    /// The caret as a text range: TextPattern2 knows it directly (Edge, Word, newer apps), older apps expose it as the selection.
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

    /// The right edge of the character before the caret, in the focused text control.
    pub fn caret(&self) -> Option<Rect> {
        unsafe {
            let focused = self.0.GetFocusedElement().ok()?;
            // A collapsed caret has no rectangle of its own, so measure the character just before it.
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
