//! Sends key presses, media keys and scrolling to macOS.

use std::cell::Cell;

use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::NSPoint;

use super::keymap::{self, Media};
use super::sys::*;

/// Pixels scrolled per wheel unit (120 units = one notch of the slide).
const PIXELS_PER_UNIT: f32 = 0.5;

pub struct Output {
    source: Ref,
    /// Modifier flags held for the current slide (Command for the app switcher).
    held: Cell<u64>,
    /// Scroll pixels not sent yet: (vertical, horizontal).
    rest: Cell<(f32, f32)>,
}

impl Output {
    pub fn new() -> Output {
        // SAFETY: 1 is kCGEventSourceStateHIDSystemState.
        Output { source: unsafe { CGEventSourceCreate(1) }, held: Cell::new(0), rest: Cell::new((0.0, 0.0)) }
    }

    fn key(&self, code: u16, down: bool, flags: u64) {
        // SAFETY: the event is created, posted and released here.
        unsafe {
            let e = CGEventCreateKeyboardEvent(self.source, code, down);
            if !e.is_null() {
                CGEventSetFlags(e, flags);
                CGEventPost(HID_EVENT_TAP, e);
                CFRelease(e);
            }
        }
    }

    /// Presses a shortcut `times` times.
    pub fn combo(&self, vk: u16, modifiers: &[u16], times: u32) {
        if let Some(media) = keymap::media_key(vk) {
            (0..times).for_each(|_| self.media(media, false));
            return;
        }
        let Some((code, own)) = keymap::vk_to_key(vk) else {
            crate::log::error(format!("a Mac has no key for virtual key {vk:#x}"));
            return;
        };
        let flags = modifiers.iter().filter_map(|&m| keymap::modifier(m)).fold(self.held.get() | own, |f, m| f | m.1);
        for _ in 0..times {
            self.key(code, true, flags);
            self.key(code, false, flags);
        }
    }

    /// Fn with a letter.
    pub fn fn_key(&self, vk: u16) {
        if let Some((code, _)) = keymap::vk_to_key(vk) {
            self.key(63, true, FLAG_FN);
            self.key(code, true, FLAG_FN);
            self.key(code, false, FLAG_FN);
            self.key(63, false, 0);
        }
    }

    /// The volume slide asks for small steps, so these go out as Shift+Option presses: a quarter of
    /// the usual volume step each.
    pub fn tap(&self, vk: u16, times: u32) {
        match keymap::media_key(vk) {
            Some(m @ (Media::VolumeUp | Media::VolumeDown)) => (0..times).for_each(|_| self.media(m, true)),
            _ => self.combo(vk, &[], times),
        }
    }

    /// Presses or releases a modifier and leaves it that way.
    pub fn hold(&self, vk: u16, up: bool) {
        let Some((code, flag)) = keymap::modifier(vk) else { return };
        let flags = if up { self.held.get() & !flag } else { self.held.get() | flag };
        self.held.set(flags);
        self.key(code, !up, flags);
    }

    /// Command with + or -, which zooms in browsers, document viewers and most apps.
    pub fn zoom(&self, steps: i32) {
        let vk = if steps > 0 { 0xBB } else { 0xBD };
        self.combo(vk, &[crate::keys::WIN], steps.unsigned_abs());
    }

    /// Scrolls the window under the pointer; positive is up / right.
    pub fn wheel(&self, units: i32, horizontal: bool) {
        let (mut v, mut h) = self.rest.get();
        let rest = if horizontal { &mut h } else { &mut v };
        *rest += units as f32 * PIXELS_PER_UNIT;
        let px = rest.trunc();
        *rest -= px;
        self.rest.set((v, h));
        if px == 0.0 {
            return;
        }
        // macOS counts scrolling to the left as positive
        let (w1, w2) = if horizontal { (0, -px as i32) } else { (px as i32, 0) };
        // SAFETY: the event is created, posted and released here; 0 means pixels.
        unsafe {
            let e = CGEventCreateScrollWheelEvent2(self.source, 0, 2, w1, w2, 0);
            if !e.is_null() {
                CGEventPost(HID_EVENT_TAP, e);
                CFRelease(e);
            }
        }
    }

    /// Brightness in quarter steps of the keyboard's own (1/64 each, about 1.5 %).
    pub fn brightness(&self, delta_percent: i32) {
        let presses = ((delta_percent.unsigned_abs() as f32 / 1.5625).round() as u32).max(1);
        let key = if delta_percent >= 0 { Media::BrightnessUp } else { Media::BrightnessDown };
        (0..presses).for_each(|_| self.media(key, true));
    }

    /// Presses one of the special keys the way Apple's keyboards do, so macOS shows its own display.
    pub fn media(&self, key: Media, fine: bool) {
        for down in [true, false] {
            autoreleasepool(|_| {
                let state = if down { 0xA } else { 0xB };
                let mut flags = NSEventModifierFlags(state << 8);
                if fine {
                    flags |= NSEventModifierFlags::Shift | NSEventModifierFlags::Option;
                }
                let data = ((key as isize) << 16) | ((state as isize) << 8);
                let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
                    NSEventType::SystemDefined,
                    NSPoint::new(0.0, 0.0),
                    flags,
                    0.0,
                    0,
                    None,
                    8, // NX_SUBTYPE_AUX_CONTROL_BUTTONS
                    data,
                    -1,
                );
                if let Some(cg) = event.and_then(|e| e.CGEvent()) {
                    // SAFETY: `cg` is a live CGEvent for the duration of the call.
                    unsafe { CGEventPost(HID_EVENT_TAP, &*cg as *const _ as Ref) };
                }
            });
        }
    }
}

/// Control and Shift both held: fine steps.
pub fn fine_modifiers_held() -> bool {
    let both = FLAG_CONTROL | FLAG_SHIFT;
    // SAFETY: 1 is kCGEventSourceStateHIDSystemState.
    unsafe { CGEventSourceFlagsState(1) & both == both }
}
