//! The C functions Margin uses from macOS: run loop, event taps, event posting, the Accessibility
//! permission, and Apple's private MultitouchSupport framework.

#![allow(non_upper_case_globals)]

use std::ffi::{c_char, c_void, CString};
use std::os::raw::c_int;

pub type Ref = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct CGPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
pub struct SourceContext {
    pub version: isize,
    pub info: *mut c_void,
    pub unused: [*const c_void; 7], // retain, release, copyDescription, equal, hash, schedule, cancel
    pub perform: extern "C" fn(*mut c_void),
}

pub type TapCallback = extern "C" fn(proxy: Ref, kind: u32, event: Ref, info: *mut c_void) -> Ref;
pub type TimerCallback = extern "C" fn(timer: Ref, info: *mut c_void);

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    pub static kCFRunLoopCommonModes: Ref;
    static kCFBooleanTrue: Ref;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    pub fn CFRelease(cf: Ref);
    pub fn CFRunLoopGetMain() -> Ref;
    pub fn CFRunLoopWakeUp(rl: Ref);
    pub fn CFRunLoopAddSource(rl: Ref, source: Ref, mode: Ref);
    pub fn CFRunLoopRemoveSource(rl: Ref, source: Ref, mode: Ref);
    pub fn CFRunLoopAddTimer(rl: Ref, timer: Ref, mode: Ref);
    pub fn CFRunLoopSourceCreate(alloc: Ref, order: isize, context: *mut SourceContext) -> Ref;
    pub fn CFRunLoopSourceSignal(source: Ref);
    pub fn CFRunLoopTimerCreate(alloc: Ref, fire: f64, interval: f64, flags: usize, order: isize, f: TimerCallback, context: *mut c_void) -> Ref;
    pub fn CFRunLoopTimerSetNextFireDate(timer: Ref, date: f64);
    pub fn CFAbsoluteTimeGetCurrent() -> f64;
    pub fn CFMachPortCreateRunLoopSource(alloc: Ref, port: Ref, order: isize) -> Ref;
    pub fn CFMachPortInvalidate(port: Ref);
    pub fn CFArrayGetCount(array: Ref) -> isize;
    pub fn CFArrayGetValueAtIndex(array: Ref, i: isize) -> Ref;
    fn CFDictionaryCreate(alloc: Ref, keys: *const Ref, values: *const Ref, n: isize, k: *const c_void, v: *const c_void) -> Ref;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    pub fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, callback: TapCallback, info: *mut c_void) -> Ref;
    pub fn CGEventTapEnable(tap: Ref, enable: bool);
    pub fn CGEventTapIsEnabled(tap: Ref) -> bool;
    pub fn CGEventCreate(source: Ref) -> Ref;
    pub fn CGEventGetLocation(event: Ref) -> CGPoint;
    pub fn CGEventCreateKeyboardEvent(source: Ref, key: u16, down: bool) -> Ref;
    pub fn CGEventCreateScrollWheelEvent2(source: Ref, units: u32, wheels: u32, w1: i32, w2: i32, w3: i32) -> Ref;
    pub fn CGEventSetFlags(event: Ref, flags: u64);
    pub fn CGEventPost(tap: u32, event: Ref);
    pub fn CGEventSourceCreate(state: i32) -> Ref;
    pub fn CGEventSourceFlagsState(state: i32) -> u64;
    pub fn CGWarpMouseCursorPosition(at: CGPoint) -> i32;
    pub fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: Ref) -> u8;
    static kAXTrustedCheckOptionPrompt: Ref;
}

// event taps
pub const HID_EVENT_TAP: u32 = 0;
pub const SESSION_EVENT_TAP: u32 = 1;
pub const LEFT_DOWN: u32 = 1;
pub const LEFT_UP: u32 = 2;
pub const RIGHT_DOWN: u32 = 3;
pub const RIGHT_UP: u32 = 4;
pub const MOVED: u32 = 5;
pub const LEFT_DRAGGED: u32 = 6;
pub const RIGHT_DRAGGED: u32 = 7;
pub const TAP_TIMED_OUT: u32 = 0xFFFF_FFFE;
pub const TAP_DISABLED: u32 = 0xFFFF_FFFF;

// modifier flags of keyboard events
pub const FLAG_SHIFT: u64 = 0x2_0000;
pub const FLAG_CONTROL: u64 = 0x4_0000;
pub const FLAG_OPTION: u64 = 0x8_0000;
pub const FLAG_COMMAND: u64 = 0x10_0000;
pub const FLAG_NUMPAD: u64 = 0x20_0000;
pub const FLAG_FN: u64 = 0x80_0000;

pub fn mask(kinds: &[u32]) -> u64 {
    kinds.iter().fold(0, |m, k| m | 1 << k)
}

/// Where the pointer is now.
pub fn pointer() -> CGPoint {
    // SAFETY: CGEventCreate accepts a null source; the event is released once.
    unsafe {
        let e = CGEventCreate(std::ptr::null());
        if e.is_null() {
            return CGPoint::default();
        }
        let at = CGEventGetLocation(e);
        CFRelease(e);
        at
    }
}

extern "C" fn pass(_: Ref, _: u32, event: Ref, _: *mut c_void) -> Ref {
    event
}

/// Whether macOS lets Margin filter clicks right now. AXIsProcessTrusted answers from memory and can be
/// out of date both ways (the Kinara project saw it say yes for minutes after the permission was taken
/// away), so this creates an event tap and throws it away. Not to be called inside a tap.
pub fn access_is_live() -> bool {
    // SAFETY: plain calls; the probe tap is invalidated and released before returning.
    unsafe {
        let trusted = AXIsProcessTrusted() != 0;
        let probe = CGEventTapCreate(SESSION_EVENT_TAP, 1, 0, mask(&[RIGHT_UP]), pass, std::ptr::null_mut());
        crate::debug!("access: trusted {trusted}, tap {}", !probe.is_null());
        if probe.is_null() {
            return false;
        }
        CGEventTapEnable(probe, false);
        CFMachPortInvalidate(probe);
        CFRelease(probe);
        true
    }
}

/// Shows macOS's own "Margin would like to control this computer" message, once per install.
pub fn ask_for_access() {
    // SAFETY: a dictionary of two CF constants, released after the call.
    unsafe {
        let (keys, values) = ([kAXTrustedCheckOptionPrompt], [kCFBooleanTrue]);
        let options = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        );
        AXIsProcessTrustedWithOptions(options);
        CFRelease(options);
    }
}

/// A function from a private framework, or None when this macOS doesn't have it.
pub fn private_symbol(framework: &str, name: &str) -> Option<*mut c_void> {
    let path = CString::new(framework).ok()?;
    let name = CString::new(name).ok()?;
    // SAFETY: valid C strings; the library stays loaded for the life of the process.
    unsafe {
        let lib = libc::dlopen(path.as_ptr() as *const c_char, libc::RTLD_NOW | libc::RTLD_LOCAL);
        if lib.is_null() {
            return None;
        }
        let f = libc::dlsym(lib, name.as_ptr());
        (!f.is_null()).then_some(f)
    }
}

// ---------------------------------------------------------------- MultitouchSupport

/// One finger as MultitouchSupport reports it. Apple publishes no header for this; the layout is the
/// one worked out by the community and used by every open-source reader (96 bytes per finger). It is
/// checked, not trusted: see `touch::fingers`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MTTouch {
    pub frame: i32,
    pub timestamp: f64,
    pub id: i32,
    /// 1-2 coming near, 3 touching down, 4 touching, 5-7 lifting and leaving.
    pub state: i32,
    pub finger: i32,
    pub hand: i32,
    /// 0..1 across the trackpad, origin at the bottom left.
    pub x: f32,
    pub y: f32,
    pub velocity: [f32; 2],
    pub size: f32,
    pub unknown1: i32,
    pub angle: f32,
    pub axes: [f32; 2],
    pub absolute: [f32; 4],
    pub unknown2: [i32; 2],
    pub density: f32,
}

pub type MTDevice = *mut c_void;
pub type MTCallback = extern "C" fn(device: MTDevice, touches: *const MTTouch, count: c_int, time: f64, frame: c_int) -> c_int;

#[derive(Clone, Copy)]
pub struct Multitouch {
    pub list: extern "C" fn() -> Ref,
    pub register: extern "C" fn(MTDevice, MTCallback),
    pub unregister: extern "C" fn(MTDevice, MTCallback),
    pub start: extern "C" fn(MTDevice, c_int) -> c_int,
    pub stop: extern "C" fn(MTDevice) -> c_int,
    /// Width and height of the surface in 1/100 mm; optional.
    pub size: Option<extern "C" fn(MTDevice, *mut c_int, *mut c_int) -> c_int>,
}

impl Multitouch {
    pub fn load() -> Result<Multitouch, String> {
        const PATH: &str = "/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport";
        let get = |name: &str| private_symbol(PATH, name).ok_or_else(|| format!("this macOS has no {name}"));
        // SAFETY: the signatures are the ones every open-source user of this framework calls.
        unsafe {
            Ok(Multitouch {
                list: std::mem::transmute::<*mut c_void, extern "C" fn() -> Ref>(get("MTDeviceCreateList")?),
                register: std::mem::transmute::<*mut c_void, extern "C" fn(MTDevice, MTCallback)>(get("MTRegisterContactFrameCallback")?),
                unregister: std::mem::transmute::<*mut c_void, extern "C" fn(MTDevice, MTCallback)>(get("MTUnregisterContactFrameCallback")?),
                start: std::mem::transmute::<*mut c_void, extern "C" fn(MTDevice, c_int) -> c_int>(get("MTDeviceStart")?),
                stop: std::mem::transmute::<*mut c_void, extern "C" fn(MTDevice) -> c_int>(get("MTDeviceStop")?),
                size: get("MTDeviceGetSensorSurfaceDimensions")
                    .ok()
                    .map(|f| std::mem::transmute::<*mut c_void, extern "C" fn(MTDevice, *mut c_int, *mut c_int) -> c_int>(f)),
            })
        }
    }
}

/// Only one Margin per user: a lock that disappears with the process.
pub fn lock_instance() -> Option<c_int> {
    let dir = crate::settings::directory();
    let _ = std::fs::create_dir_all(&dir);
    let path = CString::new(dir.join("margin.lock").to_string_lossy().as_bytes()).ok()?;
    // SAFETY: valid C string; the descriptor is kept open on purpose until the process ends.
    unsafe {
        let fd = libc::open(path.as_ptr(), libc::O_CREAT | libc::O_RDWR | libc::O_CLOEXEC, 0o600);
        (fd >= 0 && libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) == 0).then_some(fd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_record_has_the_expected_layout() {
        assert_eq!(std::mem::size_of::<MTTouch>(), 96);
        assert_eq!(std::mem::offset_of!(MTTouch, id), 16);
        assert_eq!(std::mem::offset_of!(MTTouch, state), 20);
        assert_eq!(std::mem::offset_of!(MTTouch, x), 32);
        assert_eq!(std::mem::offset_of!(MTTouch, density), 92);
    }

    #[test]
    fn this_macos_still_has_the_private_functions() {
        let mt = Multitouch::load().expect("MultitouchSupport");
        assert!(mt.size.is_some());
        let list = (mt.list)();
        if !list.is_null() {
            unsafe { CFRelease(list) };
        }
    }
}
