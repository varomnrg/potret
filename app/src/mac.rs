// macOS-only glue: the display list, the window list, the pointer and the overlay window level.

use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::display::CGDisplay;
use core_graphics::event::CGEvent;
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::window::{
    copy_window_info, kCGNullWindowID, kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer,
    kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly, kCGWindowNumber,
    kCGWindowOwnerPID,
};
use objc2_app_kit::{NSScreenSaverWindowLevel, NSWindow};
use potret_core::geometry::{Rect, Window};

/// One active display, in global points (origin top-left of the main display).
pub struct Display {
    /// The number `screencapture -D` uses: 1 for the main display, in
    /// `CGGetActiveDisplayList` order.
    pub number: usize,
    pub rect: Rect,
}

pub fn displays() -> Vec<Display> {
    CGDisplay::active_displays()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, id)| {
            let b = CGDisplay::new(id).bounds();
            Display {
                number: i + 1,
                rect: Rect::new(b.origin.x, b.origin.y, b.size.width, b.size.height),
            }
        })
        .collect()
}

type Dict = CFDictionary<CFString, CFType>;

fn number(d: &Dict, key: CFStringRef) -> Option<f64> {
    let key = unsafe { CFString::wrap_under_get_rule(key) };
    d.find(&key)?.downcast::<CFNumber>()?.to_f64()
}

/// Windows on screen, front to back: layer 0 only, without potret's own windows.
pub fn windows() -> Vec<Window> {
    let Some(list) = copy_window_info(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
        kCGNullWindowID,
    ) else {
        return Vec::new();
    };
    let me = f64::from(std::process::id());
    let mut out = Vec::new();
    for item in list.iter() {
        let d: Dict = unsafe { Dict::wrap_under_get_rule(*item as _) };
        let (layer, pid, alpha, id) = unsafe {
            (
                number(&d, kCGWindowLayer),
                number(&d, kCGWindowOwnerPID),
                number(&d, kCGWindowAlpha),
                number(&d, kCGWindowNumber),
            )
        };
        if layer != Some(0.0) || pid == Some(me) || alpha.is_some_and(|a| a < 0.01) {
            continue;
        }
        let key = unsafe { CFString::wrap_under_get_rule(kCGWindowBounds) };
        let Some(bounds) = d.find(&key).and_then(|b| b.downcast::<CFDictionary>()) else {
            continue;
        };
        let bounds: Dict = unsafe { Dict::wrap_under_get_rule(bounds.as_concrete_TypeRef()) };
        let get = |k: &'static str| {
            let k = CFString::from_static_string(k);
            bounds.find(&k)?.downcast::<CFNumber>()?.to_f64()
        };
        let (Some(x), Some(y), Some(w), Some(h)) =
            (get("X"), get("Y"), get("Width"), get("Height"))
        else {
            continue;
        };
        if w >= 8.0 && h >= 8.0 {
            out.push(Window {
                id: id.unwrap_or(0.0) as u32,
                rect: Rect::new(x, y, w, h),
            });
        }
    }
    out
}

/// The pointer, in global points.
pub fn cursor() -> Option<(f64, f64)> {
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok()?;
    let p = CGEvent::new(source).ok()?.location();
    Some((p.x, p.y))
}

/// Lift a window above the menu bar and everything else.
pub fn raise_above_menu_bar(window: &tauri::WebviewWindow) {
    if let Ok(ptr) = window.ns_window() {
        // SAFETY: Tauri gives the window's NSWindow; this runs on the main thread.
        unsafe { (*(ptr as *mut NSWindow)).setLevel(NSScreenSaverWindowLevel) };
    }
}
