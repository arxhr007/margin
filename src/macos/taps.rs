//! The event taps that keep edge clicks from apps and hold the pointer still during a slide.
//! macOS waits for a tap's answer before it moves on, so the callback only asks the engine;
//! everything else happens in `App::work` right after it.

use std::ffi::c_void;

use super::sys::*;

struct Tap {
    port: Ref,
    source: Ref,
}

impl Tap {
    fn new(kinds: &[u32]) -> Option<Tap> {
        // SAFETY: the callback has the right signature and uses no context; both objects are released in `drop`.
        unsafe {
            let port = CGEventTapCreate(SESSION_EVENT_TAP, 0, 0, mask(kinds), callback, std::ptr::null_mut());
            if port.is_null() {
                return None;
            }
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
            CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
            Some(Tap { port, source })
        }
    }

    fn enable(&self, on: bool) {
        // SAFETY: `port` is a live event tap.
        unsafe { CGEventTapEnable(self.port, on) }
    }

    fn enabled(&self) -> bool {
        // SAFETY: `port` is a live event tap.
        unsafe { CGEventTapIsEnabled(self.port) }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: created in `new`, released once.
        unsafe {
            CGEventTapEnable(self.port, false);
            CFMachPortInvalidate(self.port);
            CFRunLoopRemoveSource(CFRunLoopGetMain(), self.source, kCFRunLoopCommonModes);
            CFRelease(self.source);
            CFRelease(self.port);
        }
    }
}

/// `clicks` is always on. `moves` is on only while the pointer is held, so ordinary pointer movement
/// never passes through Margin.
pub struct Taps {
    clicks: Tap,
    moves: Tap,
}

impl Taps {
    /// None without the Accessibility permission.
    pub fn new() -> Option<Taps> {
        let clicks = Tap::new(&[LEFT_DOWN, LEFT_UP, RIGHT_DOWN, RIGHT_UP])?;
        let moves = Tap::new(&[MOVED, LEFT_DRAGGED, RIGHT_DRAGGED])?;
        moves.enable(false);
        Some(Taps { clicks, moves })
    }

    pub fn hold_pointer(&self, on: bool) {
        self.moves.enable(on);
    }

    /// Whether the taps that should be on are on. macOS reports every tap that is switched off, also
    /// the ones Margin switches off itself, so such a report alone means nothing.
    pub fn working(&self, holding_pointer: bool) -> bool {
        self.clicks.enabled() && (!holding_pointer || self.moves.enabled())
    }

    /// Switches the taps on again after macOS switched one off.
    pub fn resume(&self, holding_pointer: bool) {
        self.clicks.enable(true);
        self.moves.enable(holding_pointer);
    }
}

extern "C" fn callback(_: Ref, kind: u32, event: Ref, _: *mut c_void) -> Ref {
    // SAFETY: `event` is a live event, except for the two "tap disabled" notices, which carry none.
    let at = if event.is_null() { CGPoint::default() } else { unsafe { CGEventGetLocation(event) } };
    if super::app::with(|app| app.on_event(kind, at)).unwrap_or(false) {
        std::ptr::null()
    } else {
        event
    }
}
