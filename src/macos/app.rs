//! The running Margin on a Mac: takes fingers and clicks, runs the shared gesture engine, and carries
//! out what it decides. Everything here runs on the main thread, inside AppKit's run loop.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use super::output::{fine_modifiers_held, Output};
use super::sys::*;
use super::taps::Taps;
use super::touch::{self, Trackpads};
use super::{actions, menu, restart};
use crate::engine::{Effect, Engine, Env, HOLD_MS, MOMENTUM_TICK_MS, MULTI_CLICK_MS};
use crate::settings::{self, Section, SectionSettings, Settings, SlideAction};
use crate::touchpad::tracker::TouchTracker;

/// A slide with no news from the trackpad for this long is over, so the pointer can never stay stuck.
const SILENCE_MS: u64 = 3000;
/// When macOS switches the taps off again this soon, wait before switching them on.
const TAP_PAUSE_MS: u64 = 3000;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

/// The engine's view of the outside, with the time of the event it is looking at.
struct MacEnv(u64);

impl MacEnv {
    fn now() -> MacEnv {
        MacEnv(crate::now_ms())
    }
}

impl Env for MacEnv {
    fn now_ms(&self) -> u64 {
        self.0
    }
    fn fine_held(&self) -> bool {
        fine_modifiers_held()
    }
}

/// Two slides are ordinary shortcuts on a Mac: Command+Tab for the app switcher, with Command held
/// until the finger lifts, and Control with an arrow to change spaces.
fn prepared(mut s: Settings) -> Settings {
    fn shortcut(v: &mut SectionSettings, forward: &str, back: &str, hold: bool) {
        v.slide = SlideAction::Custom;
        v.forward = Some(forward.into());
        v.back = Some(back.into());
        v.hold_modifiers = hold;
    }
    fn translate(v: &mut SectionSettings) {
        match v.slide {
            SlideAction::Tabs => shortcut(v, "Cmd+Tab", "Cmd+Shift+Tab", true),
            SlideAction::Desktops => shortcut(v, "Ctrl+Right", "Ctrl+Left", false),
            _ => {}
        }
    }
    for edge in [Section::Left, Section::Right, Section::Top, Section::Bottom] {
        let v = s.section_mut(edge);
        translate(v);
        if let Some(half) = &mut v.second_half {
            translate(half);
        }
    }
    s
}

/// What the menu tells the user.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    On,
    Off,
    NoPermission,
    NoTrackpad,
    /// The private touch framework is gone or reports something else after a macOS update.
    Unsupported,
}

pub struct App {
    settings: Settings,
    tracker: TouchTracker,
    engine: Engine,
    out: Output,
    taps: Option<Taps>,
    pads: Option<Trackpads>,
    /// Fingers come from a recording instead of a trackpad.
    replay: bool,
    unsupported: bool,
    /// The trackpad whose fingers are being tracked: the one touched first, until all fingers lift.
    active: Option<usize>,
    /// The button release Margin owes a swallow, because it hid the press.
    swallowing: Option<u32>,
    /// Where the pointer was when the finger landed.
    landed: CGPoint,
    /// Where the pointer is being held.
    held_at: Option<CGPoint>,
    /// The pointer moved while it is being held and has to go back.
    warp: bool,
    taps_off: bool,
    taps_resumed: u64,
    taps_retry: Option<u64>,
    click_deadline: Option<u64>,
    hold_deadline: Option<u64>,
    momentum_deadline: Option<u64>,
    last_frame: u64,
    last_check: u64,
    checks: u32,
    seen: u64,
    timer: Ref,
    state: Option<State>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` on the app; None when there is none or it is busy.
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

extern "C" fn work(_: *mut c_void) {
    with(App::work);
}

extern "C" fn tick(_: Ref, _: *mut c_void) {
    if STOP.load(Ordering::SeqCst) {
        menu::quit();
        return;
    }
    with(App::tick);
}

/// Something the main run loop does each time it is signalled. Lives as long as the process.
fn run_loop_source(perform: extern "C" fn(*mut c_void)) -> Ref {
    // SAFETY: the context is copied by the call.
    unsafe {
        let mut context = SourceContext { version: 0, info: std::ptr::null_mut(), unused: [std::ptr::null(); 7], perform };
        let source = CFRunLoopSourceCreate(std::ptr::null(), 0, &mut context);
        CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
        source
    }
}

/// Signals a source from `run_loop_source`, from any thread.
pub fn signal(source: Ref) {
    // SAFETY: such a source is never released.
    unsafe {
        CFRunLoopSourceSignal(source);
        CFRunLoopWakeUp(CFRunLoopGetMain());
    }
}

/// Makes Margin quit within a second, from any thread.
pub fn ask_to_stop() {
    STOP.store(true, Ordering::SeqCst);
}

/// Creates the app and hooks it into the main run loop. Called once, before the run loop starts.
pub fn install(replay: bool) {
    // SAFETY: standard run loop set-up on the main thread; source and timer live as long as the process.
    let timer = unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
        touch::set_wake_source(run_loop_source(work));
        let timer = CFRunLoopTimerCreate(std::ptr::null(), CFAbsoluteTimeGetCurrent(), 1e9, 0, 0, tick, std::ptr::null_mut());
        CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
        timer
    };
    let app = App {
        settings: prepared(settings::load()),
        tracker: TouchTracker::new(), // no button bit: a click counts as real while a finger is down
        engine: Engine::new(),
        out: Output::new(),
        taps: None,
        pads: None,
        replay,
        unsupported: false,
        active: None,
        swallowing: None,
        landed: CGPoint::default(),
        held_at: None,
        warp: false,
        taps_off: false,
        taps_resumed: 0,
        taps_retry: None,
        click_deadline: None,
        hold_deadline: None,
        momentum_deadline: None,
        last_frame: 0,
        last_check: 0,
        checks: 0,
        seen: settings::modified_ms(),
        timer,
        state: None,
    };
    APP.with(|a| *a.borrow_mut() = Some(app));
}

/// Lets go of everything before the program ends.
pub fn shut_down() {
    with(|app| {
        app.stop_input();
        crate::log::info("Margin quit");
    });
}

impl App {
    // ---------------- starting and stopping ----------------

    fn start_input(&mut self) {
        if self.taps.is_none() {
            self.taps = Taps::new();
            if self.taps.is_none() {
                return;
            }
            crate::log::info("clicks: event taps installed");
        }
        self.start_trackpads();
    }

    fn start_trackpads(&mut self) {
        if self.replay || self.unsupported {
            return;
        }
        self.pads = None; // the old ones stop before the new ones start
        match Multitouch::load() {
            Ok(mt) => self.pads = Some(Trackpads::start(mt)),
            Err(e) => {
                crate::log::error(format!("cannot read the trackpad: {e}"));
                self.unsupported = true;
            }
        }
    }

    fn stop_input(&mut self) {
        self.reset();
        self.pads = None;
        self.taps = None;
    }

    fn reset(&mut self) {
        self.engine.reset(); // also lets go of any key held for a slide
        self.tracker.clear();
        self.active = None;
        self.swallowing = None;
        self.after_engine();
    }

    /// The Mac woke up: trackpads may be new devices now, and the old ones stay silent.
    pub fn woke_up(&mut self) {
        crate::log::info("woke up: looking for trackpads again");
        self.reset();
        if self.taps.is_some() {
            self.start_trackpads();
        }
        self.publish();
    }

    fn reload_settings(&mut self) {
        match settings::read() {
            Ok(Some(new)) => self.settings = prepared(new),
            Ok(None) => return, // deleted: keep going with what we have
            Err(e) => {
                crate::log::error(format!("{e}; keeping the current settings"));
                return;
            }
        }
        self.engine.reset();
        self.after_engine();
        crate::log::info("settings reloaded");
    }

    fn state(&self) -> State {
        if self.unsupported {
            State::Unsupported
        } else if self.taps.is_none() {
            State::NoPermission
        } else if !self.replay && self.pads.as_ref().is_none_or(Trackpads::is_empty) {
            State::NoTrackpad
        } else if self.settings.enabled {
            State::On
        } else {
            State::Off
        }
    }

    /// Updates the menu when something changed.
    fn publish(&mut self) {
        let now = self.state();
        if self.state != Some(now) {
            crate::log::info(format!("state: {now:?}"));
            self.state = Some(now);
            crate::web::ALLOWED.store(now != State::NoPermission, Ordering::Relaxed);
            menu::show(now, self.settings.enabled);
        }
    }

    // ---------------- events ----------------

    /// A mouse event on its way to an app. True hides it. Runs inside the event tap: no calls that
    /// talk to the window server in here, they could stall both sides.
    pub fn on_event(&mut self, kind: u32, at: CGPoint) -> bool {
        match kind {
            TAP_TIMED_OUT | TAP_DISABLED => {
                self.taps_off = true;
                touch::wake();
                false
            }
            LEFT_DOWN | RIGHT_DOWN => self.button_down(if kind == LEFT_DOWN { LEFT_UP } else { RIGHT_UP }, at),
            LEFT_UP | RIGHT_UP => self.button_up(kind),
            MOVED | LEFT_DRAGGED | RIGHT_DRAGGED if self.held_at.is_some() || self.swallowing.is_some() => {
                self.warp = true;
                touch::wake();
                true
            }
            _ => false,
        }
    }

    fn button_down(&mut self, release: u32, at: CGPoint) -> bool {
        self.read_frames(Some(at)); // the fingers behind this click may still be queued
        self.press(release, MacEnv::now())
    }

    fn press(&mut self, release: u32, env: MacEnv) -> bool {
        let hide = self.engine.mouse_down(&self.tracker, &self.settings, &env);
        if hide {
            crate::debug!("hide the click");
            self.swallowing = Some(release);
        }
        touch::wake(); // the effects run after this event is answered
        hide
    }

    fn button_up(&mut self, kind: u32) -> bool {
        if self.swallowing != Some(kind) {
            return false;
        }
        self.swallowing = None;
        self.engine.mouse_up(&self.settings);
        touch::wake();
        true
    }

    /// `at`: where the pointer is, when that is known. Inside an event tap it has to be.
    fn read_frames(&mut self, at: Option<CGPoint>) {
        for frame in touch::take_frames() {
            match frame.button {
                Some(true) => _ = self.press(LEFT_UP, MacEnv(frame.at)),
                Some(false) => _ = self.button_up(LEFT_UP),
                None => {}
            }
            if frame.button.is_some() {
                continue;
            }
            // With two trackpads, the one touched first is in charge until all its fingers lift.
            if self.active.is_some_and(|a| a != frame.device) && self.tracker.count() > 0 {
                continue;
            }
            self.last_frame = crate::now_ms();
            let late = self.last_frame.saturating_sub(frame.at);
            if late > 100 {
                crate::debug!("a frame waited {late} ms for the main thread");
            }
            if self.tracker.count() == 0 && !frame.fingers.is_empty() {
                self.landed = at.unwrap_or_else(pointer);
            }
            self.active = (!frame.fingers.is_empty()).then_some(frame.device);
            self.tracker.commit(&frame.fingers, false);
            log_frame(&self.tracker);
            self.engine.on_frame(&self.tracker, &self.settings, &MacEnv(frame.at));
        }
    }

    /// Everything that waits for the main thread: fingers, effects, the pointer, the taps.
    fn work(&mut self) {
        self.read_frames(None);
        self.after_engine();
        if self.taps_off {
            self.taps_off = false;
            if self.taps.as_ref().is_some_and(|t| !t.working(self.held_at.is_some())) {
                self.recover_taps();
            }
        }
    }

    fn after_engine(&mut self) {
        self.hold_pointer();
        for effect in self.engine.take_effects() {
            self.execute(effect);
        }
        self.schedule();
    }

    /// The pointer stands still while a slide runs or a hidden click is held.
    fn hold_pointer(&mut self) {
        let sliding = self.engine.freeze_pointer();
        let want = sliding || self.swallowing.is_some();
        let Some(taps) = &self.taps else {
            self.held_at = None;
            return;
        };
        if want && self.held_at.is_none() {
            // back to where the finger landed, undoing what moved before the slide was recognized
            self.held_at = Some(if sliding { self.landed } else { pointer() });
            self.warp = sliding;
            taps.hold_pointer(true);
        }
        let Some(at) = self.held_at else { return };
        if std::mem::take(&mut self.warp) || !want {
            // SAFETY: plain calls. Reconnecting the pointer cancels the quarter second of deafness
            // that follows a warp.
            unsafe {
                CGWarpMouseCursorPosition(at);
                CGAssociateMouseAndMouseCursorPosition(1);
            }
        }
        if !want {
            taps.hold_pointer(false);
            self.held_at = None;
        }
    }

    fn execute(&mut self, effect: Effect) {
        crate::debug!("effect {effect:?}");
        let after = |ms: u32| Some(crate::now_ms() + ms as u64);
        match effect {
            Effect::Tap { vk, times } => self.out.tap(vk, times),
            Effect::Combo { vk, mods, times } => self.out.combo(vk, &mods, times),
            Effect::CtrlWheel(n) => self.out.zoom(n),
            Effect::Wheel { units, horizontal } => self.out.wheel(units, horizontal),
            Effect::Hold { vk, up } => self.out.hold(vk, up),
            Effect::BrightnessRefresh | Effect::HideHud(_) => {}
            Effect::BrightnessNudge(delta) => self.out.brightness(delta),
            Effect::HudText(text) => crate::log::info(text),
            Effect::RunClick(spec) => actions::run(&spec, &self.out),
            Effect::StartClickTimer => self.click_deadline = after(MULTI_CLICK_MS),
            Effect::StopClickTimer => self.click_deadline = None,
            Effect::StartHoldTimer => self.hold_deadline = after(HOLD_MS),
            Effect::StopHoldTimer => self.hold_deadline = None,
            Effect::StartMomentumTimer => self.momentum_deadline = after(MOMENTUM_TICK_MS),
            Effect::StopMomentumTimer => self.momentum_deadline = None,
        }
    }

    // ---------------- timer ----------------

    /// Sets the timer for the next deadline, at most a second away.
    fn schedule(&self) {
        let now = crate::now_ms();
        let deadlines = [self.click_deadline, self.hold_deadline, self.momentum_deadline, Some(self.last_check + 1000)];
        let next = deadlines.into_iter().flatten().min().unwrap_or(now + 1000).saturating_sub(now);
        // SAFETY: `timer` lives as long as the process.
        unsafe { CFRunLoopTimerSetNextFireDate(self.timer, CFAbsoluteTimeGetCurrent() + next.min(1000) as f64 / 1000.0) }
    }

    fn tick(&mut self) {
        let now = crate::now_ms();
        let due = |d: &mut Option<u64>| d.is_some_and(|t| now >= t) && d.take().is_some();
        if due(&mut self.click_deadline) {
            self.engine.click_timer_fired(&self.settings);
        }
        if due(&mut self.hold_deadline) {
            self.engine.hold_timer_fired(&self.settings);
        }
        if due(&mut self.momentum_deadline) {
            self.momentum_deadline = Some(now + MOMENTUM_TICK_MS as u64); // StopMomentumTimer clears it
            self.engine.momentum_tick(&MacEnv::now());
        }
        if self.last_check == 0 || now.saturating_sub(self.last_check) >= 1000 {
            self.last_check = now.max(1);
            self.check(now);
        }
        self.after_engine();
    }

    /// Once a second: settings, permission, trackpads.
    fn check(&mut self, now: u64) {
        self.checks = self.checks.wrapping_add(1);
        let modified = settings::modified_ms();
        if modified != self.seen {
            self.seen = modified;
            let was = self.settings.enabled;
            self.reload_settings();
            if was != self.settings.enabled {
                self.state = None; // the tick mark in the menu changes even when the state doesn't
            }
        }
        if self.engine.is_sliding() && now.saturating_sub(self.last_frame) > SILENCE_MS {
            crate::log::info("the trackpad went silent during a slide: letting go");
            self.reset();
        }
        if touch::format_changed() && !self.unsupported {
            crate::log::error("the trackpad reports positions this version of Margin doesn't understand; a macOS update may have changed them");
            self.unsupported = true;
            self.stop_input();
        }
        if self.taps.is_none() {
            if !self.unsupported && access_is_live() {
                self.start_input();
            } else if self.checks % 4 == 0 {
                restart::if_a_fresh_start_would_help();
            }
        } else if self.checks % 3 == 0 && !access_is_live() {
            crate::log::info("the Accessibility permission was taken away");
            self.stop_input();
        } else if self.taps_retry.is_some_and(|t| now >= t) {
            self.taps_retry = None;
            self.resume_taps(now);
        } else if self.checks % 5 == 0 && !self.engine.is_sliding() && self.pads.as_ref().is_some_and(Trackpads::outdated) {
            crate::log::info("a trackpad or mouse was connected or removed");
            self.start_trackpads();
        }
        self.publish();
    }

    /// macOS switched a tap off: because the permission is gone, or because it thought Margin too slow.
    fn recover_taps(&mut self) {
        let now = crate::now_ms();
        self.reset();
        if !access_is_live() {
            self.stop_input();
            self.publish();
        } else if now.saturating_sub(self.taps_resumed) < TAP_PAUSE_MS {
            crate::log::error("macOS keeps switching the event taps off; pausing for a moment");
            self.taps_retry = Some(now + TAP_PAUSE_MS);
        } else {
            self.resume_taps(now);
        }
    }

    fn resume_taps(&mut self, now: u64) {
        self.taps_resumed = now;
        if let Some(taps) = &self.taps {
            taps.resume(self.held_at.is_some());
            crate::log::info("event taps switched back on");
        }
    }
}

/// Logs the finger positions in `--diag` mode, at most about 15 times a second.
fn log_frame(tracker: &TouchTracker) {
    if !crate::log::verbose() {
        return;
    }
    thread_local! { static LAST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
    let now = crate::now_ms();
    if now.saturating_sub(LAST.get()) < 60 && tracker.count() > 0 {
        return;
    }
    LAST.set(now);
    let parts: Vec<String> = tracker
        .snapshot()
        .iter()
        .map(|t| format!("#{} ({:.2},{:.2}) from ({:.2},{:.2})", t.id, t.current.x, t.current.y, t.start.x, t.start.y))
        .collect();
    crate::log::debug(format!("frame n={} {}", tracker.count(), parts.join(" ")));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_and_desktops_become_mac_shortcuts() {
        let mut st = Settings::default();
        st.section_mut(Section::Left).set_split(true);
        st.section_mut(Section::Left).half_mut(true).slide = SlideAction::Desktops;
        let st = prepared(st);
        let top = st.section(Section::Top);
        assert_eq!((top.slide, top.forward.as_deref(), top.back.as_deref(), top.hold_modifiers), (SlideAction::Custom, Some("Cmd+Tab"), Some("Cmd+Shift+Tab"), true));
        let half = st.section(Section::Left).half(true);
        assert_eq!((half.slide, half.forward.as_deref(), half.hold_modifiers), (SlideAction::Custom, Some("Ctrl+Right"), false));
        assert_eq!(st.section(Section::Left).slide, SlideAction::Volume);
    }
}
