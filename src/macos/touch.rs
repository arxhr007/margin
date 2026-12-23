//! Reads the fingers on every trackpad through MultitouchSupport. Its callback runs on a thread of the
//! framework, so it only copies the fingers into a queue and wakes the main thread.

use std::ffi::c_void;
use std::os::raw::c_int;
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use std::sync::Mutex;

use super::sys::*;

/// The fingers on one trackpad at one moment.
#[derive(Clone, PartialEq, Debug)]
pub struct Frame {
    pub device: usize,
    pub fingers: Vec<(i32, f32, f32)>,
    /// When it arrived. The main thread may get to it later, and speed must not depend on that.
    pub at: u64,
    /// In a recording: the button goes down or up at this moment, and the fingers stay as they are.
    pub button: Option<bool>,
}

impl Frame {
    pub fn now(device: usize, fingers: Vec<(i32, f32, f32)>) -> Frame {
        Frame { device, fingers, at: crate::now_ms(), button: None }
    }
}

static QUEUE: Mutex<Vec<Frame>> = Mutex::new(Vec::new());
static WAKE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// Frames in a row that made no sense.
static NONSENSE: AtomicU32 = AtomicU32::new(0);
const TOO_MUCH_NONSENSE: u32 = 30;

/// The run loop source to signal when something is waiting for the main thread.
pub fn set_wake_source(source: Ref) {
    WAKE.store(source as *mut c_void, Ordering::Release);
}

/// Makes the main thread run `App::work` soon.
pub fn wake() {
    let source = WAKE.load(Ordering::Acquire);
    if !source.is_null() {
        super::app::signal(source);
    }
}

pub fn push(frame: Frame) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(frame);
    wake();
}

pub fn take_frames() -> Vec<Frame> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// True when the reports don't look like fingers at all: a macOS update changed the private format.
pub fn format_changed() -> bool {
    NONSENSE.load(Ordering::Relaxed) >= TOO_MUCH_NONSENSE
}

/// The fingers that touch the pad. None when the numbers can't be right: positions are 0..1 and states
/// 0..7 by definition, so a different record layout shows up here instead of as random gestures.
fn fingers(touches: &[MTTouch]) -> Option<Vec<(i32, f32, f32)>> {
    let mut out = Vec::with_capacity(touches.len());
    for t in touches {
        if !(0..=7).contains(&t.state) {
            return None;
        }
        if t.state != 3 && t.state != 4 {
            continue; // hovering, or already lifting
        }
        let ok = |v: f32| v.is_finite() && (-0.05..=1.05).contains(&v);
        if !ok(t.x) || !ok(t.y) {
            return None;
        }
        out.push((t.id, t.x.clamp(0.0, 1.0), t.y.clamp(0.0, 1.0)));
    }
    Some(out)
}

extern "C" fn on_touches(device: MTDevice, touches: *const MTTouch, count: c_int, _: f64, _: c_int) -> c_int {
    let list = if touches.is_null() || count <= 0 {
        &[][..]
    } else {
        // SAFETY: the framework passes `count` records that stay valid during the call.
        unsafe { std::slice::from_raw_parts(touches, count.min(32) as usize) }
    };
    match fingers(list) {
        Some(fingers) => {
            if !fingers.is_empty() {
                NONSENSE.store(0, Ordering::Relaxed);
            }
            push(Frame::now(device as usize, fingers));
        }
        None => {
            if NONSENSE.fetch_add(1, Ordering::Relaxed) == 0 {
                push(Frame::now(device as usize, Vec::new()));
            }
        }
    }
    0
}

/// The trackpads being listened to.
pub struct Trackpads {
    mt: Multitouch,
    list: Ref,
    devices: Vec<MTDevice>,
    /// How many multitouch devices macOS listed, Magic Mice included.
    listed: isize,
}

impl Trackpads {
    /// Starts listening to every trackpad. `Ok` with none in it when the Mac has no trackpad.
    pub fn start(mt: Multitouch) -> Trackpads {
        let list = (mt.list)();
        // SAFETY: `list` is a CFArray (or null) that we own until `drop`.
        let listed = if list.is_null() { 0 } else { unsafe { CFArrayGetCount(list) } };
        let mut devices = Vec::new();
        for i in 0..listed {
            let device = unsafe { CFArrayGetValueAtIndex(list, i) } as MTDevice;
            let (mut w, mut h) = (0, 0);
            if let Some(size) = mt.size {
                size(device, &mut w, &mut h);
            }
            // A Magic Mouse is in the list too. Its surface is taller than wide; every trackpad is wider.
            if h > w {
                crate::log::info(format!("skipping a touch surface of {w} x {h} (a mouse)"));
                continue;
            }
            (mt.register)(device, on_touches);
            let status = (mt.start)(device, 0);
            crate::log::info(format!("trackpad: {} x {} mm, start = {status}", w / 100, h / 100));
            devices.push(device);
        }
        Trackpads { mt, list, devices, listed }
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    /// A trackpad or mouse was connected or removed since `start`.
    pub fn outdated(&self) -> bool {
        let list = (self.mt.list)();
        if list.is_null() {
            return self.listed != 0;
        }
        // SAFETY: we own `list` and release it here.
        unsafe {
            let n = CFArrayGetCount(list);
            CFRelease(list);
            n != self.listed
        }
    }
}

impl Drop for Trackpads {
    fn drop(&mut self) {
        for &d in &self.devices {
            (self.mt.unregister)(d, on_touches);
            (self.mt.stop)(d);
        }
        if !self.list.is_null() {
            // SAFETY: created by `start`, released once.
            unsafe { CFRelease(self.list) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(id: i32, state: i32, x: f32, y: f32) -> MTTouch {
        MTTouch { id, state, x, y, ..Default::default() }
    }

    #[test]
    fn only_touching_fingers_count() {
        let got = fingers(&[touch(1, 2, 0.1, 0.1), touch(2, 3, 0.2, 0.3), touch(3, 4, 1.01, 0.5), touch(4, 5, 0.4, 0.4), touch(5, 7, 0.4, 0.4)]);
        assert_eq!(got, Some(vec![(2, 0.2, 0.3), (3, 1.0, 0.5)]));
        assert_eq!(fingers(&[]), Some(vec![]));
    }

    #[test]
    fn a_changed_format_is_noticed() {
        assert_eq!(fingers(&[touch(1, 4, 37.5, 0.5)]), None);
        assert_eq!(fingers(&[touch(1, 4, 0.5, f32::NAN)]), None);
        assert_eq!(fingers(&[touch(1, 1_065_353_216, 0.5, 0.5)]), None);
    }
}
