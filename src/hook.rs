//! Low-level mouse hook: swallows edge clicks, their drags and releases, so apps never see them.
//! The callback must stay fast - Windows silently drops hooks that take too long - so all real work
//! (key presses, brightness, HUD) is queued by the engine and run after the hook has returned.
//!
//! When gestures only work while a key is held, a keyboard hook watches for that one key. It must not turn a
//! shortcut Margin sends into another one, so apps see it go up as soon as a gesture starts, or never see it
//! at all when it isn't a modifier. The hook passes every other key on without keeping or logging it, and
//! isn't installed at all while the setting is off.

use std::cell::Cell;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LCONTROL, VK_RMENU};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::settings::HoldKey;
use crate::{app, keys};

thread_local! {
    static HOOK: Cell<isize> = const { Cell::new(0) };
    static DRAINING: Cell<bool> = const { Cell::new(false) };
    /// WM_LBUTTONUP / WM_RBUTTONUP we owe a swallow, 0 if none.
    static SWALLOWED: Cell<u32> = const { Cell::new(0) };
    static KEY_HOOK: Cell<isize> = const { Cell::new(0) };
    static KEYS: Cell<KeyWatch> = const { Cell::new(KeyWatch::new(0, false)) };
}

const LLMHF_INJECTED: u32 = 0x01;

/// (Re)installs the hook; safe to call again after sleep or unlock.
pub fn install() {
    uninstall();
    let module = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(callback), module, 0) } {
        Ok(h) => HOOK.with(|c| c.set(h.0 as isize)),
        Err(e) => crate::log::error(format!("SetWindowsHookEx failed: {e}")),
    }
}

pub fn uninstall() {
    let h = HOOK.with(|c| c.replace(0));
    if h != 0 {
        let _ = unsafe { UnhookWindowsHookEx(HHOOK(h as *mut _)) };
    }
}

unsafe extern "system" fn callback(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && !DRAINING.with(|d| d.get()) {
        // SAFETY: for WH_MOUSE_LL, lparam points at an MSLLHOOKSTRUCT.
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        if info.flags & LLMHF_INJECTED == 0 && handle(wparam.0 as u32) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(HHOOK(HOOK.with(|c| c.get()) as *mut _), code, wparam, lparam)
}

fn handle(msg: u32) -> bool {
    match msg {
        WM_MOUSEMOVE => app::freeze_pointer(),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => app::hide_wheel(),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            // Raw input for this click may still be queued behind the hook call; read it first.
            DRAINING.with(|d| d.set(true));
            app::drain_raw_input();
            DRAINING.with(|d| d.set(false));

            if app::mouse_down() {
                let up = if msg == WM_LBUTTONDOWN { WM_LBUTTONUP } else { WM_RBUTTONUP };
                SWALLOWED.with(|s| s.set(up));
                crate::debug!("swallow {} click", if msg == WM_LBUTTONDOWN { "left" } else { "right" });
                true
            } else {
                false
            }
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            if SWALLOWED.with(|s| s.get()) != msg {
                return false;
            }
            SWALLOWED.with(|s| s.set(0));
            app::mouse_up();
            true
        }
        _ => false,
    }
}

// ---------------------------------------------------------------- the key that turns gestures on

/// The scan code Windows gives the left Ctrl it makes up when Right Alt is AltGr.
const ALTGR_SCAN: u32 = 0x21D;

/// Longer than any pause between a held key's repeats, the first one included (at most a second).
const REPEAT_MS: u32 = 1200;

/// Which key is watched, and whether it is held. Keys are virtual-key codes, 0 for none.
#[derive(Clone, Copy, PartialEq, Debug)]
struct KeyWatch {
    watched: u16,
    modifier: bool,
    /// The watched key, from its press to its release.
    held: u16,
    /// Apps don't see `held` as down: its repeats and its release are kept from them.
    hidden: bool,
    /// `held` is AltGr, so apps see left Ctrl down too.
    altgr: bool,
    /// When the last event of `held` came.
    last_ms: u32,
}

impl KeyWatch {
    const fn new(watched: u16, modifier: bool) -> Self {
        KeyWatch { watched, modifier, held: 0, hidden: false, altgr: false, last_ms: 0 }
    }

    fn release(&mut self) {
        *self = KeyWatch::new(self.watched, self.modifier);
    }

    /// Takes one key event and returns true when apps must not see it. `already_down`: apps have seen this
    /// key go down and not up yet.
    fn event(&mut self, vk: u16, scan: u32, up: bool, already_down: bool, now_ms: u32) -> bool {
        if vk == VK_LCONTROL.0 && scan == ALTGR_SCAN {
            // comes just before the event of AltGr itself
            if self.watched == VK_RMENU.0 && self.held == 0 && !up {
                self.altgr = true;
            }
            return self.held == VK_RMENU.0 && self.hidden;
        }
        if self.held != 0 && self.held == vk {
            // A held key repeats without a pause, until another key is pressed. After a pause it's a new
            // press, and the release went by unseen (in an app running as administrator, say).
            let repeat = now_ms.wrapping_sub(self.last_ms) < REPEAT_MS;
            if up || repeat {
                self.last_ms = now_ms;
                let hide = self.hidden;
                if up {
                    self.release();
                }
                return hide;
            }
            self.release();
        }
        if up || vk != self.watched || self.held != 0 || (already_down && !self.modifier) {
            return false;
        }
        self.held = vk;
        self.hidden = !self.modifier;
        self.last_ms = now_ms;
        self.hidden
    }
}

/// Installs the keyboard hook, or removes it.
pub fn watch_keyboard(on: bool) {
    let installed = KEY_HOOK.with(|h| h.get());
    if on && installed == 0 {
        let module = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_callback), module, 0) } {
            Ok(h) => KEY_HOOK.with(|c| c.set(h.0 as isize)),
            Err(e) => crate::log::error(format!("could not watch for the key that turns gestures on: {e}")),
        }
    } else if !on && installed != 0 {
        KEY_HOOK.with(|h| h.set(0));
        KEYS.with(|k| {
            let mut keys = k.get();
            keys.release();
            k.set(keys);
        });
        let _ = unsafe { UnhookWindowsHookEx(HHOOK(installed as *mut _)) };
    }
}

/// The key to watch for. `None`: every key reaches the apps.
pub fn set_watched_key(key: Option<HoldKey>) {
    KEYS.with(|k| {
        let (watched, modifier) = key.map_or((0, false), |key| (key.vk(), key.is_modifier()));
        k.set(KeyWatch { watched, modifier, ..k.get() });
    });
}

/// The watched key while it is held, or 0.
pub fn held_key() -> u16 {
    let k = KEYS.with(|k| k.get());
    // Its release goes unseen while an app that runs as administrator is in front: ask Windows as well.
    if k.hidden || (k.held != 0 && keys::is_down(k.held)) { k.held } else { 0 }
}

/// The held key would get in the way of what Margin does: [`let_go`] has work to do.
pub fn in_the_way() -> bool {
    KEYS.with(|k| k.get().held != 0 && !k.get().hidden)
}

/// Makes apps see the held key go up. They don't see it again until the user has let go and pressed it anew.
pub fn let_go() {
    let mut k = KEYS.with(|k| k.get());
    if k.held != 0 && !k.hidden {
        k.hidden = true;
        KEYS.with(|c| c.set(k));
        keys::let_go(k.held, k.altgr);
    }
}

unsafe extern "system" fn key_callback(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT.
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if info.dwExtraInfo != keys::OWN_INPUT {
            let before = KEYS.with(|k| k.get());
            let mut now = before;
            let vk = info.vkCode as u16;
            let up = matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP);
            // `is_down` still gives the state before this event, and hidden presses never show up in it
            let hide = now.event(vk, info.scanCode, up, keys::is_down(vk), info.time);
            KEYS.with(|k| k.set(now));
            if now.held != before.held {
                crate::debug!("the key that turns gestures on is {}", if now.held != 0 { "held" } else { "up" });
                app::hold_key_changed();
            }
            if hide {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(HHOOK(KEY_HOOK.with(|c| c.get()) as *mut _), code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT_CTRL: u16 = 0xA2;
    const CAPS: u16 = 0x14;
    const C: u16 = b'C' as u16;

    /// Sends events to the watcher, 30 ms apart.
    struct Rig {
        k: KeyWatch,
        now: u32,
    }

    impl Rig {
        fn new(watched: u16, modifier: bool) -> Self {
            Rig { k: KeyWatch::new(watched, modifier), now: 5_000 }
        }

        fn down(&mut self, vk: u16) -> bool {
            self.scan(vk, 0, false)
        }

        fn up(&mut self, vk: u16) -> bool {
            self.scan(vk, 0, true)
        }

        fn scan(&mut self, vk: u16, scan: u32, up: bool) -> bool {
            self.now += 30;
            self.k.event(vk, scan, up, false, self.now)
        }
    }

    #[test]
    fn a_modifier_works_as_usual_until_a_gesture_starts() {
        let mut r = Rig::new(LEFT_CTRL, true);
        for hidden in [false, true] {
            assert!(!r.down(LEFT_CTRL));
            assert_eq!(r.k.held, LEFT_CTRL);
            assert!(!r.down(C) && !r.up(C), "Ctrl+C");
            r.k.hidden = hidden; // what `let_go` does
            assert_eq!(r.down(LEFT_CTRL), hidden, "auto-repeat must not press it again");
            assert!(!r.down(C) && !r.up(C), "other keys always pass");
            assert_eq!(r.up(LEFT_CTRL), hidden, "apps have seen it go up already");
            assert_eq!(r.k, KeyWatch::new(LEFT_CTRL, true));
        }
    }

    #[test]
    fn other_keys_are_hidden_from_press_to_release() {
        let mut r = Rig::new(CAPS, false);
        assert!(r.down(CAPS) && r.down(CAPS));
        assert_eq!(r.k.held, CAPS);
        assert!(r.up(CAPS));
        assert_eq!(r.k.held, 0);
    }

    #[test]
    fn a_hidden_kind_of_key_apps_already_saw_go_down_stays_theirs() {
        let mut k = KeyWatch::new(CAPS, false); // chosen, or Margin came back on, while it was held
        assert!(!k.event(CAPS, 0, false, true, 0), "auto-repeat");
        assert!(!k.event(CAPS, 0, true, true, 30), "apps must see it go up");
        assert_eq!(k, KeyWatch::new(CAPS, false));
    }

    #[test]
    fn the_release_stays_hidden_when_the_key_is_no_longer_watched() {
        let mut r = Rig::new(CAPS, false);
        r.down(CAPS);
        r.k.watched = 0;
        assert!(r.up(CAPS));
        assert!(!r.down(CAPS));
    }

    #[test]
    fn a_missed_release_does_not_swallow_the_next_press() {
        let mut r = Rig::new(LEFT_CTRL, true);
        r.down(LEFT_CTRL);
        r.k.hidden = true;
        r.now += 3_000; // let go of where Margin can't see it
        assert!(!r.down(LEFT_CTRL));
        assert!(!r.k.hidden);
        assert!(!r.up(LEFT_CTRL));
    }

    #[test]
    fn altgr_brings_a_made_up_ctrl_that_follows_it() {
        let mut r = Rig::new(VK_RMENU.0, true);
        assert!(!r.scan(LEFT_CTRL, ALTGR_SCAN, false) && !r.down(VK_RMENU.0), "types as usual");
        assert!(r.k.altgr);
        r.k.hidden = true;
        assert!(r.scan(LEFT_CTRL, ALTGR_SCAN, false) && r.down(VK_RMENU.0), "auto-repeat");
        assert!(!r.down(LEFT_CTRL), "the real left Ctrl passes");
        assert!(r.scan(LEFT_CTRL, ALTGR_SCAN, true) && r.up(VK_RMENU.0));
        assert_eq!(r.k, KeyWatch::new(VK_RMENU.0, true));

        let mut r = Rig::new(LEFT_CTRL, true);
        assert!(!r.scan(LEFT_CTRL, ALTGR_SCAN, false) && !r.scan(LEFT_CTRL, ALTGR_SCAN, true));
        assert_eq!(r.k.held, 0, "AltGr is not left Ctrl");
    }

    /// Presses real keys for a moment: `cargo test real_keys -- --ignored`
    #[test]
    #[ignore]
    fn real_keys_go_up_for_apps_when_a_gesture_starts() {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        // like a real keyboard: not marked as Margin's own
        fn press(vk: u16, up: bool) {
            let extended = if keys::is_extended(vk) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
            let flags = extended | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
            let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u8;
            unsafe { keybd_event(vk as u8, scan, flags, 0) };
            pump();
        }
        fn pump() {
            let end = std::time::Instant::now() + std::time::Duration::from_millis(60);
            let mut msg = MSG::default();
            while std::time::Instant::now() < end {
                while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe { DispatchMessageW(&msg) };
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }

        watch_keyboard(true);
        let front = unsafe { GetForegroundWindow() };
        for key in HoldKey::ALL.into_iter().filter(|k| k.is_modifier()) {
            let (vk, name) = (key.vk(), key.name());
            set_watched_key(Some(key));
            press(vk, false);
            let shown = (keys::is_down(vk), held_key() == vk);
            let_go();
            pump();
            let gone = (keys::is_down(vk), held_key() == vk);
            press(vk, false); // auto-repeat
            let repeated = keys::is_down(vk);
            press(vk, true);
            let after = (keys::is_down(vk), held_key());
            assert_eq!(shown, (true, true), "{name}: apps see it at first");
            assert_eq!(gone, (false, true), "{name}: up for apps, held for Margin");
            assert!(!repeated, "{name}: auto-repeat stays hidden");
            assert_eq!(after, (false, 0), "{name}: released");
        }
        watch_keyboard(false);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(unsafe { GetForegroundWindow() }, front, "Alt and Win opened no menu");
    }
}
