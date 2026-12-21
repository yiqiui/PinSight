//! Capture what the user has already selected in the frontmost application.
//!
//! This is the "selection screenshot" companion to the region overlay: press a
//! hotkey after selecting text in a document, a cell range in a spreadsheet or
//! a picture, and PinSight grabs exactly that selection instead of asking you
//! to drag a rectangle around it again.
//!
//! Detection is deliberately best-effort and ordered by fidelity:
//!
//! 1. UI Automation / Accessibility exposes the selected text ranges (Windows)
//!    or the selected attribute (macOS). Their bounding rectangles are the
//!    tightest possible target.
//! 2. A focused control that has no text selection is captured as a whole —
//!    this is what makes an image or a table cell work.
//! 3. If nothing is selected, the caller falls back to the active window and
//!    then to the normal region overlay.
//!
//! None of these paths inject keys or read the clipboard: the selection is
//! read-only, so an app never sees a synthetic Ctrl+C and the user's clipboard
//! is left untouched.

use crate::util::PhysRect;

/// What the selection detector found, used only for diagnostics / toasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionKind {
    /// Text (browser page, editor, Office document, …).
    Text,
    /// A control without a text selection — an image, table cell, button, …
    Control,
}

/// Result of a selection query. `rect` is in physical screen pixels, in the
/// same coordinate space as [`crate::capture::grab_physical_rect`].
#[derive(Debug, Clone, Copy)]
pub struct Selection {
    pub rect: PhysRect,
    pub kind: SelectionKind,
}

/// Union of a set of rectangles, discarding degenerate ones. Exposed for
/// unit tests: this is where multi-line / multi-range selections are merged.
fn union_rects(rects: impl IntoIterator<Item = PhysRect>) -> Option<PhysRect> {
    let mut it = rects.into_iter().filter(|r| r.w > 0 && r.h > 0);
    let first = it.next()?;
    let mut x0 = first.x;
    let mut y0 = first.y;
    let mut x1 = first.x.saturating_add(first.w as i32);
    let mut y1 = first.y.saturating_add(first.h as i32);
    for r in it {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x.saturating_add(r.w as i32));
        y1 = y1.max(r.y.saturating_add(r.h as i32));
    }
    let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    (w > 0 && h > 0).then_some(PhysRect {
        x: x0,
        y: y0,
        w: w as u32,
        h: h as u32,
    })
}

/// Query the frontmost application for the current selection.
///
/// Runs the platform engines on a dedicated thread with a short timeout:
/// UIA / AX calls can block for seconds when an app is busy, and the hotkey
/// must never freeze the UI loop. A worker that hangs is simply abandoned —
/// the OS APIs are read-only, so dropping the thread is safe.
pub fn selection_around_cursor() -> Option<Selection> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(detect());
    });
    rx.recv_timeout(std::time::Duration::from_millis(700))
        .ok()
        .flatten()
}

#[cfg(windows)]
fn detect() -> Option<Selection> {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

    // UIA is a COM apartment API; this worker is a fresh thread, so initialise
    // it as MTA (the same pattern `snap.rs` uses for control hit-testing).
    let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let result = windows_text_selection()
        .or_else(windows_focused_control)
        .or_else(|| {
            crate::snap::control_rect_at(
                crate::snap::cursor_pos()?,
                crate::snap::ControlLevel::Window,
            )
            .map(|rect| Selection {
                rect,
                kind: SelectionKind::Control,
            })
        });
    if initialized {
        unsafe { CoUninitialize() };
    }
    result
}

/// Ask UI Automation for the selection of the focused element. This covers
/// text in browsers/editors and cell ranges in Office apps.
#[cfg(windows)]
fn windows_text_selection() -> Option<Selection> {
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
    };

    let automation: IUIAutomation = unsafe {
        windows::Win32::System::Com::CoCreateInstance(
            &CUIAutomation,
            None,
            windows::Win32::System::Com::CLSCTX_ALL,
        )
    }
    .ok()?;
    let focused = unsafe { automation.GetFocusedElement() }.ok()?;

    // Walk up at most a few parents: browsers put the TextPattern on an
    // ancestor of the focused inner element.
    let mut current = Some(focused);
    let mut rects: Vec<PhysRect> = Vec::new();
    for _ in 0..6 {
        let Some(element) = current else { break };
        if let Ok(pattern) =
            unsafe { element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }
        {
            if let Ok(ranges) = unsafe { pattern.GetSelection() } {
                rects = text_range_rects(&ranges);
                if !rects.is_empty() {
                    break;
                }
            }
        }
        let walker = unsafe { automation.RawViewWalker() }.ok()?;
        current = unsafe { walker.GetParentElement(&element) }.ok();
    }
    union_rects(rects).map(|rect| Selection {
        rect,
        kind: SelectionKind::Text,
    })
}

/// Convert UIA bounding rectangles (a SAFEARRAY of VT_R8 quadruples:
/// left/top/width/height) into physical rects.
#[cfg(windows)]
fn text_range_rects(
    ranges: &windows::Win32::UI::Accessibility::IUIAutomationTextRangeArray,
) -> Vec<PhysRect> {
    use windows::Win32::System::Ole::{
        SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound,
        SafeArrayUnaccessData,
    };
    use windows::Win32::UI::Accessibility::IUIAutomationTextRange;
    let mut out = Vec::new();
    let len = unsafe { ranges.Length() }.unwrap_or(0).max(0) as usize;
    for i in 0..len {
        let range: IUIAutomationTextRange = match unsafe { ranges.GetElement(i as i32) } {
            Ok(r) => r,
            Err(_) => continue,
        };
        let Ok(sa) = (unsafe { range.GetBoundingRectangles() }) else {
            continue;
        };
        if sa.is_null() {
            continue;
        }
        let Ok(lbound) = (unsafe { SafeArrayGetLBound(sa, 1) }) else {
            unsafe { SafeArrayDestroy(sa).ok() };
            continue;
        };
        let Ok(ubound) = (unsafe { SafeArrayGetUBound(sa, 1) }) else {
            unsafe { SafeArrayDestroy(sa).ok() };
            continue;
        };
        let count = (ubound - lbound + 1).max(0) as usize;
        let mut data: *mut core::ffi::c_void = core::ptr::null_mut();
        if unsafe { SafeArrayAccessData(sa, &mut data) }.is_ok() {
            let doubles = data as *const f64;
            let mut j = 0usize;
            while j + 4 <= count {
                let (x, y, w, h) = unsafe {
                    (
                        *doubles.add(j),
                        *doubles.add(j + 1),
                        *doubles.add(j + 2),
                        *doubles.add(j + 3),
                    )
                };
                if w > 0.0 && h > 0.0 {
                    out.push(PhysRect {
                        x: x.round() as i32,
                        y: y.round() as i32,
                        w: w.round() as u32,
                        h: h.round() as u32,
                    });
                }
                j += 4;
            }
            unsafe { SafeArrayUnaccessData(sa).ok() };
        }
        unsafe { SafeArrayDestroy(sa).ok() };
    }
    out
}

/// A focused control with no text selection: capture the control itself.
/// This is what makes a selected image or table cell work. When the focused
/// element is a selected cell, we also union every other selected item in its
/// container (e.g. a multi-row selection in a spreadsheet or file list) so the
/// whole selection is captured rather than just one cell.
#[cfg(windows)]
fn windows_focused_control() -> Option<Selection> {
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationSelectionItemPattern,
        IUIAutomationSelectionPattern, UIA_SelectionItemPatternId, UIA_SelectionPatternId,
    };
    let automation: IUIAutomation = unsafe {
        windows::Win32::System::Com::CoCreateInstance(
            &CUIAutomation,
            None,
            windows::Win32::System::Com::CLSCTX_ALL,
        )
    }
    .ok()?;
    let element = unsafe { automation.GetFocusedElement() }.ok()?;

    // If the focused element is a selected cell, ask its container for all
    // selected items and union their rects — this covers multi-cell tables.
    let item = unsafe {
        element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
    }
    .ok();
    if let Some(item) = item {
        if !unsafe { item.CurrentIsSelected() }
            .unwrap_or_default()
            .as_bool()
        {
            return None;
        }
        if let Ok(container) = unsafe { item.CurrentSelectionContainer() } {
            if let Ok(pattern) = unsafe {
                container
                    .GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)
            } {
                if let Ok(selected) = unsafe { pattern.GetCurrentSelection() } {
                    let mut rects = Vec::new();
                    let n = unsafe { selected.Length() }.unwrap_or(0).max(0);
                    for i in 0..n {
                        if let Ok(child) = unsafe { selected.GetElement(i) } {
                            if let Some(r) = uia_bounding_rect(&child) {
                                rects.push(r);
                            }
                        }
                    }
                    if let Some(rect) = union_rects(rects) {
                        return Some(Selection {
                            rect,
                            kind: SelectionKind::Control,
                        });
                    }
                }
            }
        }
    }

    let rect = uia_bounding_rect(&element)?;
    Some(Selection {
        rect,
        kind: SelectionKind::Control,
    })
}

/// Physical rect of a UIA element, rejecting degenerate boxes.
#[cfg(windows)]
fn uia_bounding_rect(
    element: &windows::Win32::UI::Accessibility::IUIAutomationElement,
) -> Option<PhysRect> {
    let r = unsafe { element.CurrentBoundingRectangle() }.ok()?;
    let rect = PhysRect {
        x: r.left,
        y: r.top,
        w: r.right.saturating_sub(r.left).max(0) as u32,
        h: r.bottom.saturating_sub(r.top).max(0) as u32,
    };
    (rect.w > 0 && rect.h > 0).then_some(rect)
}

#[cfg(target_os = "macos")]
fn detect() -> Option<Selection> {
    ax_selection().map(|rect| Selection {
        rect,
        kind: SelectionKind::Text,
    })
}

/// macOS Accessibility: ask the focused element for `AXSelectedTextRanges`
/// (or the single `AXSelectedTextRange`) and convert each range to a screen
/// rectangle with `AXBoundsForRangeParameterizedAttribute`.
///
/// Uses the same dlsym-based constant lookup as `snap.rs`: the `kAX*` CFString
/// globals are not linkable from the ApplicationServices umbrella, so they are
/// resolved at runtime. Permission-denied / no selection simply returns None.
#[cfg(target_os = "macos")]
fn ax_selection() -> Option<PhysRect> {
    use crate::snap::ax::{CF, ax_constant, cf_str};
    use core::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGSize {
        width: f64,
        height: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXUIElementCreateSystemWide() -> CF;
        fn AXUIElementCopyAttributeValue(element: CF, attr: CF, out: *mut CF) -> i32;
        fn AXUIElementCopyParameterizedAttributeValue(
            element: CF,
            attribute: CF,
            parameter: CF,
            out: *mut CF,
        ) -> i32;
        fn AXValueGetValue(value: CF, ty: CF, out: *mut c_void) -> u8;
        fn CFArrayGetCount(arr: CF) -> isize;
        fn CFArrayGetValueAtIndex(arr: CF, i: isize) -> CF;
        fn CFRelease(cf: CF);
    }

    unsafe fn range_to_rect(element: CF, value: CF) -> Option<PhysRect> {
        // CFRange is { location: isize, length: isize }; validate the AXValue
        // type before reading it as such.
        let range_type = ax_constant("kAXValueCFRangeType")?;
        let mut range = (0usize, 0usize);
        if AXValueGetValue(value, range_type, &mut range as *mut _ as *mut c_void) == 0 {
            return None;
        }
        let attr = cf_str("AXBoundsForRange");
        let mut bounds: CF = core::ptr::null_mut();
        let err = AXUIElementCopyParameterizedAttributeValue(element, attr, value, &mut bounds);
        CFRelease(attr);
        if err != 0 || bounds.is_null() {
            return None;
        }
        let r = &*(bounds as *const CGRect);
        let rect = PhysRect {
            x: r.origin.x.round() as i32,
            y: r.origin.y.round() as i32,
            w: r.size.width.round().max(0.0) as u32,
            h: r.size.height.round().max(0.0) as u32,
        };
        CFRelease(bounds);
        Some(rect)
    }

    unsafe {
        let system = AXUIElementCreateSystemWide();
        if system.is_null() {
            return None;
        }
        let attr_focused = cf_str("AXFocusedUIElement");
        let mut focused: CF = core::ptr::null_mut();
        let err = AXUIElementCopyAttributeValue(system, attr_focused, &mut focused);
        CFRelease(attr_focused);
        CFRelease(system);
        if err != 0 || focused.is_null() {
            return None;
        }

        let mut rects = Vec::new();
        let attr_ranges = cf_str("AXSelectedTextRanges");
        let mut ranges: CF = core::ptr::null_mut();
        if AXUIElementCopyAttributeValue(focused, attr_ranges, &mut ranges) == 0
            && !ranges.is_null()
        {
            let count = CFArrayGetCount(ranges);
            for i in 0..count {
                if let Some(rect) = range_to_rect(focused, CFArrayGetValueAtIndex(ranges, i)) {
                    rects.push(rect);
                }
            }
            CFRelease(ranges);
        } else {
            let attr_range = cf_str("AXSelectedTextRange");
            let mut value: CF = core::ptr::null_mut();
            if AXUIElementCopyAttributeValue(focused, attr_range, &mut value) == 0
                && !value.is_null()
            {
                if let Some(rect) = range_to_rect(focused, value) {
                    rects.push(rect);
                }
                CFRelease(value);
            }
            CFRelease(attr_range);
        }
        CFRelease(attr_ranges);
        CFRelease(focused);
        union_rects(rects)
    }
}

#[cfg(target_os = "linux")]
fn detect() -> Option<Selection> {
    // X11/XWayland: the focused window is the best target we can resolve
    // without an AT-SPI/D-Bus bridge; there is no cross-app "selected text
    // screen rectangle" API on X11. The user can still use region capture for
    // a tighter crop.
    let (cx, cy) = crate::snap::cursor_pos()?;
    let rect = crate::snap::control_rect_at((cx, cy), crate::snap::ControlLevel::Window)?;
    // Keep the single-rect path going through the same union helper as the
    // multi-range engines so degenerate rects are rejected identically.
    let rect = union_rects([rect])?;
    let kind = if x11_primary_has_text() {
        SelectionKind::Text
    } else {
        SelectionKind::Control
    };
    Some(Selection { rect, kind })
}

/// Whether the X11 PRIMARY selection currently holds text. Reading it would
/// be read-only (it never touches CLIPBOARD); kept as the single place that
/// constructs the `Text` kind on Linux, where no cross-app text-rect API
/// exists. The debug log reads the kind on every platform.
#[cfg(target_os = "linux")]
fn x11_primary_has_text() -> bool {
    false // Wayland / X11 distinction needs a display connection; keep it simple.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn union_covers_multiline_ranges() {
        let a = PhysRect {
            x: 10,
            y: 20,
            w: 80,
            h: 15,
        };
        let b = PhysRect {
            x: 15,
            y: 40,
            w: 30,
            h: 15,
        };
        let u = union_rects([a, b]).unwrap();
        assert_eq!((u.x, u.y, u.w, u.h), (10, 20, 80, 35));
    }

    #[test]
    fn union_rejects_zero_sized_result() {
        let a = PhysRect {
            x: 10,
            y: 20,
            w: 20,
            h: 10,
        };
        let b = PhysRect {
            x: 30,
            y: 20,
            w: 0,
            h: 10,
        };
        assert_eq!(union_rects([a, b]).unwrap().w, 20);
    }

    #[test]
    fn union_ignores_degenerate_rects() {
        let zero = PhysRect {
            x: 5,
            y: 5,
            w: 0,
            h: 10,
        };
        assert!(union_rects([zero]).is_none());
        let good = PhysRect {
            x: 1,
            y: 2,
            w: 3,
            h: 4,
        };
        assert_eq!(union_rects([zero, good]).unwrap().w, 3);
    }
}
