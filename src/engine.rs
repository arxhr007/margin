//! Turns touchpad frames and clicks into section actions. No Win32 calls in here: the engine reads
//! fingers from the tracker and *returns effects* (key presses, brightness, HUD text, ...) that the
//! app carries out after the mouse hook has returned. That keeps it unit-testable without a touchpad.
//!
//! Edges, two ways to start (user's choice):
//!   Press   - one finger rests in an assigned edge, the touchpad is physically clicked, then the finger
//!             slides while held. The click and the drag are hidden from apps.
//!   SlideIn - one finger first appears in the thin outer strip of an assigned edge (it came in from the
//!             laptop body), then moves mostly along the edge within a short window. No click needed.
//!             Fingers born anywhere else, or any multi-finger contact, are ignored until all fingers lift.
//! Each edge can instead need a click (`Settings::needs_click`): then only the Press way starts it.
//! Corners need a physical click unless set to work by touch; 1-3 quick clicks (or taps) pick the action,
//! and holding the click (or the touch) runs the corner's long-press action. A tap is a finger that lands
//! in the corner and lifts again soon, without moving away or clicking.
//! While a slide runs the pointer is frozen and travel along the edge is turned into steps.
//!
//! Two to five fingers anywhere on the pad can swipe, tap, hold or pinch (`Section::GESTURES`). A swipe is a slide
//! whose position is the average of the fingers. The most fingers seen since the first one landed decide
//! which gesture it is, because fingers never land or lift all at once.

use std::collections::{HashSet, VecDeque};

use crate::geometry::{self, Pt};
use crate::keys;
use crate::settings::{wait_ms, ClickAction, ClickSpec, Move, Section, SectionSettings, Settings, SlideAction, Speed};
use crate::touchpad::tracker::{TouchPoint, TouchTracker};

const INTENT_WINDOW_MS: u64 = 600;
const INTENT_TRAVEL: f32 = 0.03;
/// How long to wait for another click of a multi-click combination.
pub const MULTI_CLICK_MS: u32 = 300;
/// A touch on a corner that works by touch is a tap when it lifts within this time...
const TAP_MAX_MS: u64 = 400;
/// ...without moving further than this (fraction of the touchpad).
const TAP_SLOP: f32 = 0.03;
/// After a corner tap, the click Windows makes for that tap (tap-to-click) arrives within this time.
const TAP_CLICK_MS: u64 = 500;
/// Scroll sends the wheel movement as soon as the finger has moved this many wheel units
/// (120 = one notch). Small enough to look continuous, big enough that a resting finger's
/// sensor noise doesn't make the page shiver. Edge (and Chrome) can sit still for a third of a
/// second when a scroll starts with pieces of about 10 units, then catch up after the finger
/// lifts; from 20 units up they follow at once.
const SCROLL_MIN_UNITS: i32 = 20;
/// Momentum: how far back the finger's speed is measured when it lifts...
const FLICK_WINDOW_MS: u64 = 80;
/// ...the slowest lift (wheel units per ms) that still counts as a flick...
const FLICK_MIN_SPEED: f32 = 0.6;
/// ...how quickly it slows down (the speed halves every this many ms)...
const MOMENTUM_HALF_LIFE_MS: f32 = 300.0;
/// ...and the speed at which it stops.
const MOMENTUM_STOP_SPEED: f32 = 0.05;
/// Three or more fingers: how far they move together before it is a swipe, in touchpad heights...
const SWIPE_TRAVEL: f32 = 0.06;
/// ...(two fingers wait longer, in case a third is on its way)...
const TWO_FINGER_SETTLE_MS: u64 = 80;
/// ...how long after the last finger landed it can start, so a late finger still counts...
const SWIPE_SETTLE_MS: u64 = 40;
/// ...and how far a swipe that presses something once has to go, along its direction.
const SWIPE_ONCE_TRAVEL: f32 = 0.08;
/// A pinch: how much the fingers' average distance from their middle changes, in touchpad heights...
const PINCH_TRAVEL: f32 = 0.04;
/// ...and how much of that there is for each bit the hand as a whole moves. A swipe has hardly any; a
/// pinch moves the middle too, because the thumb does less than the fingers.
const PINCH_RATIO: f32 = 0.35;
/// Fingers move less in a pinch than in a swipe, so it counts for more.
const PINCH_GAIN: f32 = 2.0;
/// Touchpads are about this much wider than high.
const PAD_ASPECT: f32 = 1.6;
/// All fingers of a tap have landed and lifted within this time.
const FINGER_TAP_MS: u64 = 350;
/// How often the app calls `momentum_tick` while momentum runs.
pub const MOMENTUM_TICK_MS: u32 = 16;

/// What the engine needs from the outside world.
pub trait Env {
    fn now_ms(&self) -> u64;
    /// Ctrl + Shift held: fine steps.
    fn fine_held(&self) -> bool;
    /// Ctrl, Alt or Shift held, other than the key gestures wait for.
    fn modifier_held(&self) -> bool;
}

/// Something for the app to do. Effects come out in the order they must run.
#[derive(Clone, PartialEq, Debug)]
pub enum Effect {
    Tap { vk: u16, times: u32 },
    Combo { vk: u16, mods: Vec<u16>, times: u32 },
    CtrlWheel(i32),
    /// Scroll the window under the pointer by `units` (120 = one wheel notch). Positive = up / right.
    Wheel { units: i32, horizontal: bool },
    /// Press (`up: false`) or release a key and leave it that way.
    Hold { vk: u16, up: bool },
    BrightnessRefresh,
    /// Move brightness by this many percent, then show it in the HUD.
    BrightnessNudge(i32),
    HudText(String),
    HideHud(u32),
    RunClick(ClickSpec),
    /// (Re)start the multi-click timer; the app calls `Engine::click_timer_fired` when it expires.
    StartClickTimer,
    StopClickTimer,
    /// (Re)start the long-press timer; the app calls `Engine::hold_timer_fired` when it expires.
    StartHoldTimer,
    StopHoldTimer,
    /// Call `Engine::momentum_tick` every `MOMENTUM_TICK_MS` until `StopMomentumTimer`.
    StartMomentumTimer,
    StopMomentumTimer,
    /// Call `Engine::step_timer_fired` once, after this many milliseconds.
    StartStepTimer(u32),
    StopStepTimer,
}

impl Effect {
    /// Does something in apps, where a key held by the user could get in the way.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn is_output(&self) -> bool {
        use Effect::*;
        matches!(self, Tap { .. } | Combo { .. } | CtrlWheel(_) | Wheel { .. } | Hold { .. } | BrightnessNudge(_) | RunClick(_))
    }
}

/// What moves a slide.
enum By {
    /// One finger on an edge.
    Finger(i32),
    /// The average of several fingers, measured from where each of them started.
    Fingers(Vec<(i32, Pt)>),
    /// How far the fingers have spread since then.
    Pinch(Vec<(i32, Pt)>),
}

struct Run {
    section: Section,
    /// The settings of the edge, or of the half the slide started in when the edge is split.
    cfg: SectionSettings,
    action: SlideAction,
    by: By,
    origin: f32,
    from_press: bool,
    steps: i32,
    /// Scroll: (time, exact wheel units so far) for the last moments, to measure a flick's speed.
    samples: Vec<(u64, f32)>,
}

/// A flicked Scroll slide that keeps going after the finger lifted, slowing down.
struct Momentum {
    /// Wheel units per ms, with the direction.
    speed: f32,
    horizontal: bool,
    last_ms: u64,
    /// Units not sent yet.
    rest: f32,
}

struct Candidate {
    section: Section,
    finger_id: i32,
    born_at: u64,
}

/// Several fingers on the pad (two only when they have something to do), from the moment there are that many until all have lifted.
struct Fingers {
    /// When the first of them landed.
    began: u64,
    /// When the last of them landed, and where they all were then.
    complete: u64,
    starts: Vec<(i32, Pt)>,
    /// One of them moved: not a tap any more.
    moved: bool,
    /// It has been a swipe or a click already: nothing more until all fingers have lifted.
    done: bool,
}

/// A finger resting on a corner that works by touch.
struct CornerTouch {
    corner: Section,
    finger_id: i32,
    born_at: u64,
    /// Its long-press action already ran, so lifting it is not a tap.
    held: bool,
}

#[derive(Default)]
pub struct Engine {
    run: Option<Run>,
    candidate: Option<Candidate>,
    ignored: HashSet<i32>,
    multi_finger_seen: bool,
    holding_click: bool,
    /// Modifiers kept down for the current slide (Alt for an Alt+Tab switcher).
    held_keys: Vec<u16>,
    pressed_corner: Option<Section>,
    /// The pressed corner's long-press timer is running.
    hold_armed: bool,
    click_corner: Option<Section>,
    click_count: u32,
    touch: Option<CornerTouch>,
    momentum: Option<Momentum>,
    /// How many fingers were on the pad in the last frame.
    touching: usize,
    /// When the first of the fingers on the pad now landed.
    first_touch: Option<u64>,
    fingers: Option<Fingers>,
    /// The finger last checked for starting a corner touch, so each finger is judged once while it's down.
    touch_judged: Option<i32>,
    /// Corner taps whose tap-to-click hasn't arrived yet, and until when it may arrive.
    taps_to_swallow: u32,
    swallow_until: u64,
    /// What is left of a list of actions while it waits.
    steps: VecDeque<ClickSpec>,
    /// Gestures need a key held and it isn't: nothing new starts.
    locked: bool,
    effects: Vec<Effect>,
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Effects produced since the last call, in order.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// While true the mouse hook drops pointer movement.
    pub fn freeze_pointer(&self) -> bool {
        self.run.is_some()
    }

    /// Two fingers are doing something for Margin: the system's own scrolling must not happen as well.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn replaces_scrolling(&self) -> bool {
        matches!(&self.run, Some(r) if r.section == Section::TwoAcross)
    }

    pub fn is_sliding(&self) -> bool {
        self.run.is_some()
    }

    /// A gesture is under way for certain: a slide, or a press that apps don't get.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn is_engaged(&self) -> bool {
        self.is_sliding() || self.holding_click || self.click_corner.is_some()
    }

    /// No slide running and no click held or waiting for more clicks: the settings can change.
    pub fn is_idle(&self) -> bool {
        !self.is_sliding() && !self.holding_click && self.click_corner.is_none() && self.touch.is_none() && self.fingers.is_none()
    }

    /// For gestures that only work while a key is held: `true` when it is up. Letting go of the key ends a
    /// slide or swipe at once, but a tap or press that began with the key still counts, and so does what it
    /// set off (a list of actions, a scroll that is gliding to a stop).
    #[cfg_attr(not(windows), allow(dead_code))] // Margin doesn't read the keyboard on Linux
    pub fn set_locked(&mut self, locked: bool, st: &Settings) {
        if self.locked == locked {
            return;
        }
        self.locked = locked;
        if !locked {
            // fingers already down count from where they are now
            if self.fingers.take().is_some() && !self.holding_click {
                self.disarm_hold();
            }
            self.stop_momentum(); // the key may be meant for a shortcut, like the C of Ctrl+C
            return;
        }
        self.stop();
        self.candidate = None;
        if self.pressed_corner.is_none() && self.touch.is_none() && self.fingers.is_none() && self.click_corner.is_some() {
            self.finish_clicks(st); // no more clicks can follow
        }
    }

    // ---------------- touch frames ----------------

    /// Call after every complete touch frame.
    pub fn on_frame(&mut self, tracker: &TouchTracker, st: &Settings, env: &dyn Env) {
        let fingers = tracker.snapshot();
        let landed = fingers.len() > self.touching;
        self.touching = fingers.len();
        if landed && self.momentum.is_some() {
            self.stop_momentum(); // touching the pad stops it, like on a phone
        }
        if fingers.is_empty() {
            self.multi_finger_seen = false;
            self.ignored.clear();
            self.candidate = None;
            self.touch_judged = None; // touchpads reuse contact ids, so the next finger may have the same one
        } else if fingers.len() > 1 {
            self.multi_finger_seen = true;
            self.candidate = None;
        }

        if fingers.is_empty() {
            self.first_touch = None;
        } else if self.first_touch.is_none() {
            self.first_touch = Some(env.now_ms());
        }

        if self.run.is_some() {
            self.follow(fingers, st, env);
        } else if st.enabled {
            self.watch(fingers, st, env); // only edges that work by touch qualify, see `entry_edge`
            self.watch_corner(fingers, st, env);
            self.watch_fingers(fingers, st, env);
            if tracker.button_down {
                self.fingers_pressed();
            }
        }
    }

    /// Pressing with several fingers is a click, not a gesture.
    fn fingers_pressed(&mut self) {
        let Some(f) = &mut self.fingers else { return };
        f.done = true;
        if !self.holding_click {
            self.disarm_hold();
        }
    }

    /// Several fingers landed and lifted again: run what one tap does, or count it when two or three taps
    /// do something else.
    fn finger_tap(&mut self, tap: Section, st: &Settings, env: &dyn Env) {
        if tap == Section::TwoTap && env.modifier_held() {
            self.finish_clicks(st); // taps before this one
            return; // the user wants the normal right click
        }
        let now = env.now_ms();
        let clicks = &st.section(tap).clicks;
        let first = clicks.first().filter(|c| !c.is_unset());
        if tap == Section::TwoTap && first.is_some() {
            self.taps_to_swallow += 1; // Windows makes a right click of it
            self.swallow_until = now + TAP_CLICK_MS;
        }
        match first {
            Some(spec) if self.click_corner.is_none() && clicks[1..].iter().all(|c| c.is_unset()) => {
                crate::debug!("{tap:?} -> {:?}", spec.action);
                self.run_click(spec.clone());
            }
            _ => self.count_click(tap, st),
        }
    }

    /// Several fingers: wait until they swipe together, or all lift again (a tap).
    fn watch_fingers(&mut self, fingers: &[TouchPoint], st: &Settings, env: &dyn Env) {
        let now = env.now_ms();
        if fingers.is_empty() {
            let Some(f) = self.fingers.take() else { return };
            if !self.holding_click {
                self.disarm_hold();
            }
            let Some(tap) = Section::gesture(f.starts.len(), Move::Tap) else { return };
            let tapped = !f.done && !f.moved && now.saturating_sub(f.began) <= FINGER_TAP_MS;
            if tapped && st.section(tap).clicks.iter().any(|c| !c.is_unset()) {
                self.finger_tap(tap, st, env);
            } else if self.click_corner.is_some_and(Section::is_gesture) {
                self.finish_clicks(st); // this touch was no further tap
            }
            return;
        }
        let enough = if two_fingers_used(st) { 2 } else { 3 };
        if !self.locked && fingers.len() >= enough && self.fingers.as_ref().is_none_or(|f| fingers.len() > f.starts.len()) {
            let before = self.fingers.take();
            self.fingers = Some(Fingers {
                began: self.first_touch.unwrap_or(now),
                complete: now,
                starts: fingers.iter().map(|f| (f.id, f.current)).collect(),
                // a finger that wandered about before the others came doesn't belong to a tap
                moved: before.as_ref().is_some_and(|b| b.moved) || fingers.iter().any(|f| !near(f.start, f.current)),
                done: before.is_some_and(|b| b.done),
            });
            if !self.holding_click {
                self.disarm_hold(); // it was for fewer fingers
                self.wait_for_hold(st);
            }
            return;
        }
        let Some(f) = &mut self.fingers else { return };
        f.moved |= fingers.iter().any(|now| f.starts.iter().any(|&(id, at)| id == now.id && !near(at, now.current)));
        let (count, moving, done) = (f.starts.len(), f.moved || fingers.len() < f.starts.len(), f.done);
        let settle = if count == 2 { TWO_FINGER_SETTLE_MS } else { SWIPE_SETTLE_MS };
        let settled = now.saturating_sub(f.complete) >= settle;
        if moving && !self.holding_click {
            self.disarm_hold();
        }
        if self.locked || done || fingers.len() != count || !settled {
            return;
        }
        let Some(f) = &mut self.fingers else { return };
        let Some(by) = travelled(&f.starts, fingers) else { return };
        let travel = (by.x * PAD_ASPECT).hypot(by.y);
        let spread = spread_by(&f.starts, fingers);
        let pinch = Section::gesture(count, Move::Pinch)
            .filter(|&s| st.section(s).slide != SlideAction::Off && spread.abs() > travel * PINCH_RATIO);
        if if pinch.is_some() { spread.abs() < PINCH_TRAVEL } else { travel < SWIPE_TRAVEL } {
            return;
        }
        f.done = true;
        let vertical = by.y.abs() > by.x.abs() * PAD_ASPECT;
        let swipe = Section::gesture(count, if vertical { Move::UpDown } else { Move::Across });
        let Some(s) = pinch.or(swipe) else { return };
        let (by, by_fingers) = match pinch {
            Some(_) => (Pt::new(0.0, spread * PINCH_GAIN), By::Pinch(f.starts.clone())),
            None => (by, By::Fingers(f.starts.clone())),
        };
        if self.click_corner.is_some_and(Section::is_gesture) {
            self.finish_clicks(st); // no further tap is coming
        }
        let cfg = st.section(s).clone();
        // one press per swipe is measured from where the fingers landed, steps from where they are now
        let origin = if presses_once(s, &cfg) { 0.0 } else { geometry::along(s, by) };
        if self.begin(s, cfg, by_fingers, origin, false) {
            self.follow(fingers, st, env);
        }
    }

    /// The fingers on the pad may be about to rest there: start timing it. If they belong to a further tap
    /// of several, wait for them to lift instead.
    fn wait_for_hold(&mut self, st: &Settings) {
        let Some(f) = self.fingers.as_ref().filter(|f| !f.moved && !f.done) else { return };
        let Some(tap) = Section::gesture(f.starts.len(), Move::Tap) else { return };
        if self.click_corner == Some(tap) {
            self.effects.push(Effect::StopClickTimer);
        } else if !st.section(tap).long_press.is_unset() {
            self.hold_armed = true;
            self.effects.push(Effect::StartHoldTimer);
        }
    }

    /// Corners that work by touch: a tap counts like a click, a still touch held long enough runs the
    /// long-press action.
    fn watch_corner(&mut self, fingers: &[TouchPoint], st: &Settings, env: &dyn Env) {
        let now = env.now_ms();
        if let Some(t) = &self.touch {
            let finger = fingers.iter().find(|f| f.id == t.finger_id);
            let lifted = finger.is_none();
            let left = finger.is_some_and(|f| {
                geometry::hit(f.current, st) != Some(t.corner)
                    || (f.current.x - f.start.x).hypot(f.current.y - f.start.y) > TAP_SLOP
            });
            if fingers.len() > 1 || self.multi_finger_seen || left {
                self.touch = None;
                self.disarm_hold();
                self.finish_clicks(st); // taps waiting for this one are final now
                return;
            }
            if !lifted {
                return;
            }
            let t = self.touch.take().expect("checked above");
            self.disarm_hold();
            if !t.held && now.saturating_sub(t.born_at) <= TAP_MAX_MS {
                crate::debug!("{:?} tapped", t.corner);
                self.taps_to_swallow += 1;
                self.swallow_until = now + TAP_CLICK_MS;
                self.count_click(t.corner, st);
            } else {
                self.finish_clicks(st);
            }
            return;
        }

        if self.locked || fingers.len() != 1 || self.multi_finger_seen || self.holding_click {
            return;
        }
        let f = fingers[0];
        if self.touch_judged == Some(f.id) {
            return;
        }
        self.touch_judged = Some(f.id);
        if !near(f.start, f.current) {
            return; // it was moving the pointer before the key was pressed
        }
        let Some(corner) = geometry::hit(f.start, st) else { return };
        if !corner.is_corner() || st.needs_click(corner) || !geometry::is_assigned(corner, st) {
            return;
        }
        self.touch = Some(CornerTouch { corner, finger_id: f.id, born_at: now, held: false });
        if self.click_corner == Some(corner) {
            // the next tap of a multi-tap: wait for it to lift instead of timing out meanwhile
            self.effects.push(Effect::StopClickTimer);
        }
        if !st.section(corner).long_press.is_unset() && self.click_corner != Some(corner) {
            self.hold_armed = true;
            self.effects.push(Effect::StartHoldTimer);
        }
    }

    /// Slide-in mode: look for a finger that entered from outside and then moves along the edge.
    fn watch(&mut self, fingers: &[TouchPoint], st: &Settings, env: &dyn Env) {
        if self.locked || fingers.len() != 1 || self.multi_finger_seen {
            return;
        }
        let f = fingers[0];
        if self.ignored.contains(&f.id) {
            return;
        }
        let now = env.now_ms();

        let same_finger = matches!(&self.candidate, Some(c) if c.finger_id == f.id);
        if !same_finger {
            // Judge each finger once, by where it first touched down.
            match geometry::entry_edge(f.start, st) {
                Some(edge) => self.candidate = Some(Candidate { section: edge, finger_id: f.id, born_at: now }),
                None => {
                    self.ignored.insert(f.id);
                }
            }
            return;
        }

        let (s, born_at) = {
            let c = self.candidate.as_ref().expect("candidate checked above");
            (c.section, c.born_at)
        };
        let along = (geometry::along(s, f.current) - geometry::along(s, f.start)).abs();
        let inward = geometry::inward(s, f.start, f.current).max(0.0);
        let too_late = now.saturating_sub(born_at) > INTENT_WINDOW_MS;
        if too_late || !geometry::in_corridor(s, f.current, st) || (along >= INTENT_TRAVEL && along < inward * 0.6) {
            // wandered inward, went diagonal, or hesitated: it's normal pointer use
            self.ignored.insert(f.id);
            self.candidate = None;
            return;
        }
        if along >= INTENT_TRAVEL {
            self.candidate = None;
            self.start(s, f, false, st);
        }
    }

    /// Starts a slide on edge `s`, with the settings of the half the finger is in. Returns false
    /// when that half does nothing.
    fn start(&mut self, s: Section, f: TouchPoint, from_press: bool, st: &Settings) -> bool {
        // slide-in: the half it came in on; press: where it rests when the touchpad clicks
        let at = if from_press { f.current } else { f.start };
        let cfg = geometry::edge_settings(s, at, st).clone();
        self.begin(s, cfg, By::Finger(f.id), geometry::along(s, f.current), from_press)
    }

    fn begin(&mut self, s: Section, cfg: SectionSettings, by: By, origin: f32, from_press: bool) -> bool {
        let action = cfg.slide;
        if action == SlideAction::Off {
            return false;
        }
        self.run = Some(Run {
            section: s,
            cfg,
            action,
            by,
            origin,
            from_press,
            steps: 0,
            samples: Vec::new(),
        });
        if action == SlideAction::Brightness {
            self.effects.push(Effect::BrightnessRefresh);
        }
        let how = if s.is_gesture() { "swipe" } else if from_press { "press" } else { "slide-in" };
        crate::debug!("slide start {s:?} -> {action:?} ({how})");
        true
    }

    fn follow(&mut self, fingers: &[TouchPoint], st: &Settings, env: &dyn Env) {
        let Some(run) = &self.run else { return };
        let p = match &run.by {
            By::Finger(_) if fingers.len() > 1 => {
                self.stop();
                return;
            }
            By::Finger(id) => {
                let id = *id;
                let Some(finger) = fingers.iter().find(|x| x.id == id) else {
                    self.flick(env); // the finger lifted
                    self.stop();
                    return;
                };
                if !geometry::in_corridor(run.section, finger.current, st) {
                    self.ignored.insert(id);
                    self.stop();
                    return;
                }
                finger.current
            }
            By::Fingers(starts) | By::Pinch(starts) => match travelled(starts, fingers) {
                Some(_) if fingers.len() == starts.len() && matches!(run.by, By::Pinch(_)) => {
                    Pt::new(0.0, spread_by(starts, fingers) * PINCH_GAIN)
                }
                Some(p) if fingers.len() == starts.len() => p,
                _ => {
                    if fingers.len() < starts.len() {
                        self.flick(env); // a finger lifted
                    }
                    self.stop();
                    if fingers.is_empty() {
                        self.fingers = None;
                    }
                    return;
                }
            },
        };

        let travel = geometry::along(run.section, p) - run.origin;
        if run.action == SlideAction::Scroll {
            // Scroll follows the finger every frame instead of in steps: one notch per normal step of
            // travel, sent in small pieces. `steps` counts the wheel units sent so far.
            // Fine mode doesn't apply: Ctrl+Shift held would turn the wheel into zoom or sideways scrolling.
            let sign = if run.cfg.reverse { -1.0 } else { 1.0 };
            let exact = sign * travel * 120.0 / step_size(&run.cfg, st);
            let now = env.now_ms();
            let horizontal = !run.section.is_vertical();
            let Some(run) = &mut self.run else { return };
            run.samples.push((now, exact));
            run.samples.retain(|&(t, _)| now.saturating_sub(t) <= FLICK_WINDOW_MS);
            let target = exact as i32;
            let units = target - run.steps;
            if units.abs() < SCROLL_MIN_UNITS {
                return;
            }
            run.steps = target;
            self.effects.push(Effect::Wheel { units, horizontal });
            return;
        }
        let target = if presses_once(run.section, &run.cfg) {
            if run.steps != 0 {
                return; // this swipe has done its work
            }
            ((travel / SWIPE_ONCE_TRAVEL) as i32).signum()
        } else {
            (travel / step_size(&run.cfg, st)) as i32 // truncates toward zero, like the C# cast
        };
        let delta = target - run.steps;
        if delta == 0 {
            return;
        }
        let (cfg, action) = (run.cfg.clone(), run.action);
        if let Some(run) = &mut self.run {
            run.steps = target;
        }
        self.perform(&cfg, action, delta, target, st, env);
    }

    fn perform(&mut self, cfg: &SectionSettings, action: SlideAction, delta: i32, total: i32, st: &Settings, env: &dyn Env) {
        let fine = env.fine_held();
        let n = delta.unsigned_abs();
        let forward = delta > 0;
        match action {
            SlideAction::Off => {}
            SlideAction::Volume => self.effects.push(Effect::Tap {
                vk: if forward { keys::VOLUME_UP } else { keys::VOLUME_DOWN },
                times: n * if fine { 1 } else { 2 },
            }),
            SlideAction::Brightness => {
                self.effects.push(Effect::BrightnessNudge(delta * if fine { 1 } else { 5 }));
            }
            SlideAction::Seek => {
                self.effects.push(Effect::Tap { vk: if forward { keys::RIGHT } else { keys::LEFT }, times: n });
                if st.hide_popup {
                    return;
                }
                let label = if total >= 0 {
                    format!("\u{23E9}  +{}s", total * 5)
                } else {
                    format!("\u{23EA}  \u{2212}{}s", -total * 5)
                };
                self.effects.push(Effect::HudText(label));
            }
            SlideAction::Scroll => {} // follows the finger in `follow`, not in steps
            SlideAction::Zoom => {
                self.effects.push(Effect::CtrlWheel(if forward { n as i32 } else { -(n as i32) }));
            }
            SlideAction::Tracks => self.effects.push(Effect::Tap {
                vk: if forward { keys::MEDIA_NEXT } else { keys::MEDIA_PREV },
                times: n,
            }),
            SlideAction::Tabs => {
                // Hold Alt for the whole slide so the Alt+Tab switcher stays open; stop() releases it.
                self.hold_keys(&[keys::ALT]);
                self.effects.push(Effect::Combo {
                    vk: keys::TAB,
                    mods: if forward { vec![] } else { vec![keys::SHIFT] },
                    times: n,
                });
            }
            SlideAction::Custom => self.send_custom(cfg, forward, n),
            SlideAction::Actions => {
                let spec = cfg.corner_slot(if forward { 0 } else { 1 });
                if !spec.is_unset() {
                    (0..n).for_each(|_| self.run_click(spec.clone()));
                }
            }
            SlideAction::Desktops => self.effects.push(Effect::Combo {
                vk: if forward { keys::RIGHT } else { keys::LEFT },
                mods: vec![keys::CTRL, keys::WIN],
                times: n,
            }),
        }
    }

    /// Presses the modifiers that stay down until the slide ends.
    fn hold_keys(&mut self, keys: &[u16]) {
        for &k in keys {
            if self.held_keys.contains(&k) {
                continue;
            }
            self.effects.push(Effect::Hold { vk: k, up: false });
            self.held_keys.push(k);
        }
    }

    fn release_held_keys(&mut self) {
        for &k in self.held_keys.iter().rev() {
            self.effects.push(Effect::Hold { vk: k, up: true });
        }
        self.held_keys.clear();
    }

    /// Custom keys: sends the user's shortcut for this direction `n` times.
    fn send_custom(&mut self, cfg: &SectionSettings, forward: bool, n: u32) {
        let (this, other) = if forward { (&cfg.forward, &cfg.back) } else { (&cfg.back, &cfg.forward) };
        let Some((key, mut mods)) = this.as_deref().and_then(keys::parse_shortcut) else {
            self.effects.push(Effect::HudText("Set a shortcut for this direction in Margin".into()));
            return;
        };
        if cfg.hold_modifiers {
            // Hold the modifiers both directions share; only the rest are pressed per step.
            let other_mods = other.as_deref().and_then(keys::parse_shortcut).map(|(_, m)| m).unwrap_or_default();
            let shared: Vec<u16> = mods.iter().copied().filter(|m| other_mods.contains(m)).collect();
            self.hold_keys(&shared);
            mods.retain(|m| !shared.contains(m));
        }
        self.effects.push(Effect::Combo { vk: key, mods, times: n });
    }

    /// The finger lifted off a Scroll slide: if it was still moving fast, keep scrolling.
    fn flick(&mut self, env: &dyn Env) {
        let Some(run) = &self.run else { return };
        if run.action != SlideAction::Scroll || run.cfg.momentum == Some(false) {
            return;
        }
        let now = env.now_ms();
        let (Some(&(t0, u0)), Some(&(t1, u1))) = (run.samples.first(), run.samples.last()) else { return };
        // the finger must still have been moving at the end, over a long enough stretch to measure
        if now.saturating_sub(t1) > FLICK_WINDOW_MS / 2 || t1.saturating_sub(t0) < 15 {
            return;
        }
        let speed = (u1 - u0) / (t1 - t0) as f32;
        if speed.abs() < FLICK_MIN_SPEED {
            return;
        }
        crate::debug!("scroll flick: {speed:.2} units/ms");
        self.momentum = Some(Momentum { speed, horizontal: !run.section.is_vertical(), last_ms: now, rest: 0.0 });
        self.effects.push(Effect::StartMomentumTimer);
    }

    /// Momentum timer: scroll a little further and slow down; stops by itself.
    pub fn momentum_tick(&mut self, env: &dyn Env) {
        let Some(m) = &mut self.momentum else {
            self.effects.push(Effect::StopMomentumTimer);
            return;
        };
        let now = env.now_ms();
        let dt = now.saturating_sub(m.last_ms).min(50) as f32;
        m.last_ms = now;
        m.speed *= 0.5f32.powf(dt / MOMENTUM_HALF_LIFE_MS);
        m.rest += m.speed * dt;
        if m.rest.abs() >= SCROLL_MIN_UNITS as f32 {
            let units = m.rest as i32;
            m.rest -= units as f32;
            let horizontal = m.horizontal;
            self.effects.push(Effect::Wheel { units, horizontal });
        }
        if self.momentum.as_ref().is_some_and(|m| m.speed.abs() < MOMENTUM_STOP_SPEED) {
            self.stop_momentum();
        }
    }

    fn stop_momentum(&mut self) {
        if self.momentum.take().is_some() {
            self.effects.push(Effect::StopMomentumTimer);
        }
    }

    fn stop(&mut self) {
        let Some(run) = self.run.take() else { return };
        crate::debug!("slide end {:?} after {} steps", run.section, run.steps);
        if matches!(run.action, SlideAction::Tabs | SlideAction::Custom) {
            self.release_held_keys();
        }
        if matches!(run.action, SlideAction::Brightness | SlideAction::Seek) {
            self.effects.push(Effect::HideHud(700));
        }
    }

    // ---------------- clicks (from the mouse hook) ----------------

    /// Returns true when the click belongs to Margin and must be hidden from apps.
    pub fn mouse_down(&mut self, tracker: &TouchTracker, st: &Settings, env: &dyn Env) -> bool {
        if self.holding_click {
            crate::log::info("button-up was lost, clearing stale click");
            self.holding_click = false;
            self.pressed_corner = None;
            self.disarm_hold();
        }
        if !st.enabled {
            return false;
        }
        // The click Windows makes for a corner tap (no button bit: it isn't a real press).
        if self.taps_to_swallow > 0 {
            if env.now_ms() > self.swallow_until {
                self.taps_to_swallow = 0;
            } else if !(tracker.device_has_button && tracker.button_down) {
                self.taps_to_swallow -= 1;
                self.holding_click = true;
                crate::debug!("swallow the tap's click");
                return true;
            }
        }

        self.fingers_pressed(); // as in `on_frame`, for touchpads that don't report their button

        // A click during a slide-in run is part of the gesture.
        if self.run.is_some() {
            self.holding_click = true;
            return true;
        }

        if self.locked {
            return false;
        }

        // Tap-to-click has no button bit and comes after the finger lifts, so it never qualifies.
        if tracker.device_has_button && !tracker.button_down {
            return false;
        }
        let fingers = tracker.snapshot();
        if fingers.len() != 1 {
            return false;
        }
        let f = fingers[0];
        let Some(s) = geometry::hit(f.start, st) else { return false };
        if geometry::hit(f.current, st) != Some(s) || !geometry::is_assigned(s, st) {
            return false;
        }

        if s.is_corner() {
            self.touch = None; // a real press: it counts as a click, not as a tap
            self.pressed_corner = Some(s);
            // Holding starts the long-press timer, unless this corner is in the middle of a multi-click.
            if !st.section(s).long_press.is_unset() && self.click_corner != Some(s) {
                self.hold_armed = true;
                self.effects.push(Effect::StartHoldTimer);
            }
        } else {
            if !st.needs_click(s) || !self.start(s, f, true, st) {
                return false; // works by touch, or the half under the finger does nothing
            }
        }
        self.holding_click = true;
        true
    }

    pub fn mouse_up(&mut self, st: &Settings) {
        if !self.holding_click {
            return;
        }
        self.holding_click = false;
        if matches!(&self.run, Some(r) if r.from_press) {
            self.stop();
        }
        self.disarm_hold();
        if let Some(corner) = self.pressed_corner.take() {
            self.count_click(corner, st);
        }
    }

    pub fn reset(&mut self) {
        self.stop();
        self.candidate = None;
        self.holding_click = false;
        self.pressed_corner = None;
        self.touch = None;
        self.taps_to_swallow = 0;
        self.fingers = None;
        self.disarm_hold();
        self.stop_momentum();
        if !self.steps.is_empty() {
            self.steps.clear();
            self.effects.push(Effect::StopStepTimer);
        }
    }

    fn disarm_hold(&mut self) {
        if std::mem::take(&mut self.hold_armed) {
            self.effects.push(Effect::StopHoldTimer);
        }
    }

    /// The long-press timer expired: if the corner is still held, run its long-press action.
    pub fn hold_timer_fired(&mut self, st: &Settings) {
        if !std::mem::take(&mut self.hold_armed) {
            return;
        }
        let corner = if self.holding_click {
            self.pressed_corner
        } else if let Some(f) = self.fingers.as_mut().filter(|f| !f.done && !f.moved) {
            f.done = true; // lifting them is not a tap, and moving them no swipe
            Section::gesture(f.starts.len(), Move::Tap)
        } else {
            self.touch.as_ref().filter(|t| !t.held).map(|t| t.corner)
        };
        let Some(corner) = corner else { return };
        if self.click_corner.is_some() {
            self.finish_clicks(st); // another corner's clicks are final now
        }
        // The release (or lift) that follows is part of this hold, not a click.
        self.pressed_corner = None;
        if let Some(t) = &mut self.touch {
            t.held = true;
        }
        let spec = st.section(corner).long_press.clone();
        if !spec.is_unset() {
            crate::debug!("{corner:?} held -> {:?}", spec.action);
            self.run_click(spec);
        }
    }

    fn count_click(&mut self, corner: Section, st: &Settings) {
        if self.click_corner.is_some_and(|c| c != corner) {
            // Another corner is still waiting for a possible next click: its clicks are final now.
            self.finish_clicks(st);
        }
        if self.click_corner != Some(corner) {
            self.click_count = 0;
        }
        self.click_corner = Some(corner);
        self.click_count += 1;
        self.effects.push(Effect::StopClickTimer);

        let clicks = &st.section(corner).clicks;
        let last = clicks.iter().rposition(|c| c.action != ClickAction::None).map_or(0, |i| i + 1);
        if self.click_count as usize >= last {
            self.finish_clicks(st); // no longer combination to wait for
        } else {
            self.effects.push(Effect::StartClickTimer);
        }
    }

    /// The multi-click timer expired: run whatever the clicks so far select.
    pub fn click_timer_fired(&mut self, st: &Settings) {
        self.finish_clicks(st);
    }

    fn finish_clicks(&mut self, st: &Settings) {
        self.effects.push(Effect::StopClickTimer);
        let Some(corner) = self.click_corner.take() else { return };
        let count = std::mem::take(&mut self.click_count) as usize;
        let clicks = &st.section(corner).clicks;
        if count < 1 || count > clicks.len() || clicks[count - 1].action == ClickAction::None {
            return;
        }
        crate::debug!("{corner:?} x{count} -> {:?}", clicks[count - 1].action);
        self.run_click(clicks[count - 1].clone());
    }

    /// Runs one action, or starts a list of them. A list that is still waiting finishes first: starting
    /// another one meanwhile does nothing.
    fn run_click(&mut self, spec: ClickSpec) {
        if spec.action != ClickAction::Several {
            self.effects.push(Effect::RunClick(spec));
        } else if self.steps.is_empty() {
            self.steps = spec.steps.into();
            self.run_steps();
        }
    }

    /// Runs the steps up to the next wait.
    fn run_steps(&mut self) {
        while let Some(step) = self.steps.pop_front() {
            if step.action != ClickAction::Wait {
                self.effects.push(Effect::RunClick(step));
            } else if !self.steps.is_empty() {
                self.effects.push(Effect::StartStepTimer(wait_ms(step.value.as_deref()).unwrap_or(0)));
                return;
            }
        }
    }

    /// A list's wait is over.
    pub fn step_timer_fired(&mut self) {
        self.run_steps();
    }
}

/// Closer together than a finger moves during a tap.
fn near(a: Pt, b: Pt) -> bool {
    (a.x - b.x).hypot(a.y - b.y) <= TAP_SLOP
}

/// How far the fingers have moved on average since `starts`. None when none of them is there any more.
fn travelled(starts: &[(i32, Pt)], fingers: &[TouchPoint]) -> Option<Pt> {
    let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
    for f in fingers {
        if let Some((_, at)) = starts.iter().find(|s| s.0 == f.id) {
            x += f.current.x - at.x;
            y += f.current.y - at.y;
            n += 1.0;
        }
    }
    (n > 0.0).then(|| Pt::new(x / n, y / n))
}

/// How much further from their middle the fingers are on average than at `starts`, in touchpad heights.
fn spread_by(starts: &[(i32, Pt)], fingers: &[TouchPoint]) -> f32 {
    let spread = |points: &[Pt]| {
        let n = points.len().max(1) as f32;
        let (x, y) = (points.iter().map(|p| p.x).sum::<f32>() / n, points.iter().map(|p| p.y).sum::<f32>() / n);
        points.iter().map(|p| ((p.x - x) * PAD_ASPECT).hypot(p.y - y)).sum::<f32>() / n
    };
    let (before, now): (Vec<Pt>, Vec<Pt>) =
        starts.iter().filter_map(|s| fingers.iter().find(|f| f.id == s.0).map(|f| (s.1, f.current))).unzip();
    spread(&now) - spread(&before)
}

/// Two fingers scroll and right-click, so Margin only looks at them when they have something to do.
fn two_fingers_used(st: &Settings) -> bool {
    geometry::is_assigned(Section::TwoAcross, st) || geometry::is_assigned(Section::TwoTap, st)
}

/// Swipes that press something, and slides that run an action, do it once, unless the user wants them to go on. A held modifier
/// (Alt+Tab) only makes sense when they go on.
pub fn presses_once(s: Section, cfg: &SectionSettings) -> bool {
    if cfg.slide == SlideAction::Actions {
        return !cfg.repeat;
    }
    let steps = matches!(cfg.slide, SlideAction::Tracks | SlideAction::Desktops | SlideAction::Custom);
    let holds = cfg.slide == SlideAction::Custom && cfg.hold_modifiers;
    s.is_gesture() && steps && !holds && !cfg.repeat
}

fn step_size(cfg: &SectionSettings, st: &Settings) -> f32 {
    if let Some(step) = cfg.step() {
        return step;
    }
    let base = match st.speed {
        Speed::Slow => 0.06,
        Speed::Fast => 0.03,
        Speed::Medium => 0.042,
    };
    // Discrete actions (tabs, tracks, desktops, custom keys) get bigger steps so one swipe doesn't overshoot.
    use SlideAction::*;
    if matches!(cfg.slide, Tabs | Tracks | Desktops | Custom | Actions) {
        base * 2.5
    } else {
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Activation;
    use std::cell::Cell;

    struct FakeEnv {
        now: Cell<u64>,
        fine: Cell<bool>,
        modifier: Cell<bool>,
    }

    impl FakeEnv {
        fn new() -> Self {
            FakeEnv { now: Cell::new(1_000), fine: Cell::new(false), modifier: Cell::new(false) }
        }
        fn advance(&self, ms: u64) {
            self.now.set(self.now.get() + ms);
        }
    }

    impl Env for FakeEnv {
        fn now_ms(&self) -> u64 {
            self.now.get()
        }
        fn fine_held(&self) -> bool {
            self.fine.get()
        }
        fn modifier_held(&self) -> bool {
            self.modifier.get()
        }
    }

    struct Rig {
        engine: Engine,
        tracker: TouchTracker,
        st: Settings,
        env: FakeEnv,
    }

    impl Rig {
        fn new() -> Self {
            Rig { engine: Engine::new(), tracker: TouchTracker::new(), st: Settings::default(), env: FakeEnv::new() }
        }

        fn frame(&mut self, fingers: &[(i32, f32, f32)]) {
            self.tracker.commit(fingers, false);
            self.engine.on_frame(&self.tracker, &self.st, &self.env);
        }

        fn lift(&mut self) {
            self.frame(&[]);
        }

        fn fx(&mut self) -> Vec<Effect> {
            self.engine.take_effects()
        }
    }

    // --- slide-in ------------------------------------------------------------------------

    #[test]
    fn slide_in_on_left_edge_turns_travel_into_volume_steps() {
        let mut r = Rig::new(); // left = volume, medium speed -> 0.042 per step
        r.frame(&[(1, 0.01, 0.50)]); // born in the entry strip
        r.frame(&[(1, 0.01, 0.52)]); // 0.02 along: not yet
        assert!(!r.engine.freeze_pointer());
        r.frame(&[(1, 0.01, 0.54)]); // 0.04 along: slide starts, origin 0.54
        assert!(r.engine.freeze_pointer());
        assert!(r.fx().is_empty());
        r.frame(&[(1, 0.01, 0.63)]); // 0.09 travel = 2 steps
        assert_eq!(r.fx(), vec![Effect::Tap { vk: keys::VOLUME_UP, times: 4 }]); // 2 steps x 2 key presses
        r.frame(&[(1, 0.01, 0.55)]); // back down to about 0 steps
        assert_eq!(r.fx(), vec![Effect::Tap { vk: keys::VOLUME_DOWN, times: 4 }]);
    }

    #[test]
    fn fine_modifiers_halve_volume_presses() {
        let mut r = Rig::new();
        r.env.fine.set(true);
        r.frame(&[(1, 0.01, 0.50)]);
        r.frame(&[(1, 0.01, 0.54)]);
        r.frame(&[(1, 0.01, 0.60)]); // 0.06 travel = 1 step
        assert_eq!(r.fx(), vec![Effect::Tap { vk: keys::VOLUME_UP, times: 1 }]);
    }

    #[test]
    fn speed_changes_step_size() {
        let mut r = Rig::new();
        r.st.speed = Speed::Slow; // 0.06 per step
        r.frame(&[(1, 0.01, 0.50)]);
        r.frame(&[(1, 0.01, 0.54)]);
        r.frame(&[(1, 0.01, 0.59)]); // 0.05: under one slow step
        assert!(r.fx().is_empty());
        r.frame(&[(1, 0.01, 0.61)]); // 0.07: one step
        assert_eq!(r.fx().len(), 1);
    }

    #[test]
    fn finger_that_lands_inside_the_pad_never_triggers() {
        let mut r = Rig::new();
        r.frame(&[(1, 0.20, 0.50)]);
        r.frame(&[(1, 0.05, 0.50)]); // drifts onto the edge
        r.frame(&[(1, 0.05, 0.70)]);
        r.frame(&[(1, 0.05, 0.90)]);
        assert!(!r.engine.freeze_pointer());
        assert!(r.fx().is_empty());
    }

    #[test]
    fn two_finger_contact_is_ignored_until_everything_lifts() {
        let mut r = Rig::new();
        r.frame(&[(1, 0.01, 0.50), (2, 0.60, 0.50)]);
        r.frame(&[(1, 0.01, 0.56)]);
        r.frame(&[(1, 0.01, 0.62)]);
        assert!(!r.engine.freeze_pointer());
        r.lift();
        r.frame(&[(3, 0.01, 0.50)]);
        r.frame(&[(3, 0.01, 0.54)]);
        assert!(r.engine.freeze_pointer(), "a fresh single finger works again");
    }

    #[test]
    fn hesitating_longer_than_the_intent_window_is_normal_pointer_use() {
        let mut r = Rig::new();
        r.frame(&[(1, 0.01, 0.50)]);
        r.env.advance(700);
        r.frame(&[(1, 0.01, 0.60)]);
        assert!(!r.engine.freeze_pointer());
    }

    #[test]
    fn diagonal_movement_is_not_a_slide() {
        let mut r = Rig::new();
        r.frame(&[(1, 0.01, 0.50)]);
        r.frame(&[(1, 0.12, 0.54)]); // mostly inward
        assert!(!r.engine.freeze_pointer());
    }

    #[test]
    fn leaving_the_corridor_ends_the_slide_and_the_finger_is_ignored() {
        let mut r = Rig::new();
        r.frame(&[(1, 0.01, 0.50)]);
        r.frame(&[(1, 0.01, 0.54)]);
        assert!(r.engine.freeze_pointer());
        r.frame(&[(1, 0.40, 0.60)]);
        assert!(!r.engine.freeze_pointer());
        r.frame(&[(1, 0.01, 0.70)]); // same finger returning does not restart
        assert!(!r.engine.freeze_pointer());
    }

    #[test]
    fn lifting_the_finger_ends_the_slide() {
        let mut r = Rig::new();
        r.frame(&[(1, 0.01, 0.50)]);
        r.frame(&[(1, 0.01, 0.54)]);
        r.lift();
        assert!(!r.engine.freeze_pointer());
    }

    #[test]
    fn unassigned_edge_is_a_normal_touchpad() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Left).slide = SlideAction::Off;
        r.frame(&[(1, 0.01, 0.50)]);
        r.frame(&[(1, 0.01, 0.60)]);
        assert!(!r.engine.freeze_pointer());
    }

    #[test]
    fn disabled_margin_does_nothing() {
        let mut r = Rig::new();
        r.st.enabled = false;
        r.frame(&[(1, 0.01, 0.50)]);
        r.frame(&[(1, 0.01, 0.60)]);
        assert!(!r.engine.freeze_pointer());
        assert!(!r.engine.mouse_down(&r.tracker, &r.st, &r.env));
    }

    // --- actions -------------------------------------------------------------------------

    fn slide_right_edge(r: &mut Rig, to: f32) {
        r.frame(&[(1, 0.99, 0.50)]);
        r.frame(&[(1, 0.99, 0.54)]);
        r.frame(&[(1, 0.99, to)]);
    }

    #[test]
    fn brightness_refreshes_then_nudges_five_percent_per_step() {
        let mut r = Rig::new(); // right = brightness
        r.frame(&[(1, 0.99, 0.50)]);
        r.frame(&[(1, 0.99, 0.54)]);
        assert_eq!(r.fx(), vec![Effect::BrightnessRefresh]);
        r.frame(&[(1, 0.99, 0.63)]);
        assert_eq!(r.fx(), vec![Effect::BrightnessNudge(10)]);
        r.lift();
        assert_eq!(r.fx(), vec![Effect::HideHud(700)]);
    }

    #[test]
    fn fine_brightness_is_one_percent_per_step() {
        let mut r = Rig::new();
        r.env.fine.set(true);
        slide_right_edge(&mut r, 0.63);
        assert_eq!(r.fx(), vec![Effect::BrightnessRefresh, Effect::BrightnessNudge(2)]);
    }

    #[test]
    fn seek_sends_arrows_and_shows_seconds() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Seek;
        slide_right_edge(&mut r, 0.63);
        assert_eq!(
            r.fx(),
            vec![
                Effect::Tap { vk: keys::RIGHT, times: 2 },
                Effect::HudText("\u{23E9}  +10s".into()),
            ]
        );
        r.frame(&[(1, 0.99, 0.40)]); // far back: negative total
        let fx = r.fx();
        assert!(matches!(fx[0], Effect::Tap { vk: keys::LEFT, .. }));
        assert!(matches!(&fx[1], Effect::HudText(t) if t.contains('\u{2212}')));
    }

    #[test]
    fn scroll_follows_the_finger_up_and_down() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Scroll;
        slide_right_edge(&mut r, 0.63); // 0.09 up, 120 units per 0.042: about 257
        assert!(matches!(r.fx()[..], [Effect::Wheel { units: 250..=260, horizontal: false }]));
        r.frame(&[(1, 0.99, 0.635)]); // a tiny bit more: waits until it adds up to a piece
        assert_eq!(r.fx(), vec![]);
        r.frame(&[(1, 0.99, 0.64)]); // a little more: a small piece, not a whole step
        assert!(matches!(r.fx()[..], [Effect::Wheel { units: 20..=40, horizontal: false }]));
        r.frame(&[(1, 0.99, 0.50)]); // back down past the start
        assert!(matches!(r.fx()[..], [Effect::Wheel { units, horizontal: false }] if units < 0));
    }

    #[test]
    fn scroll_ignores_a_resting_fingers_jitter() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Scroll;
        slide_right_edge(&mut r, 0.63);
        r.fx();
        for y in [0.6305, 0.6298, 0.6302, 0.6299] {
            r.frame(&[(1, 0.99, y)]);
        }
        assert_eq!(r.fx(), vec![]);
    }

    /// Slides in on the right edge and moves up `per_frame` every 8 ms for `frames` frames.
    fn flick_right_edge(r: &mut Rig, per_frame: f32, frames: usize) {
        r.frame(&[(1, 0.99, 0.30)]);
        r.env.advance(8);
        r.frame(&[(1, 0.99, 0.34)]);
        let mut y = 0.34;
        for _ in 0..frames {
            r.env.advance(8);
            y += per_frame;
            r.frame(&[(1, 0.99, y)]);
        }
    }

    fn wheel_total(fx: &[Effect]) -> i32 {
        fx.iter().map(|e| if let Effect::Wheel { units, .. } = e { *units } else { 0 }).sum()
    }

    #[test]
    fn a_flick_keeps_scrolling_slower_and_slower_then_stops() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Scroll;
        flick_right_edge(&mut r, 0.02, 10); // fast: about 7 units per ms
        r.fx();
        r.env.advance(8);
        r.lift();
        assert!(r.fx().contains(&Effect::StartMomentumTimer));
        let mut pieces = Vec::new();
        let mut stopped = false;
        for _ in 0..400 {
            r.env.advance(MOMENTUM_TICK_MS as u64);
            r.engine.momentum_tick(&r.env);
            for e in r.fx() {
                match e {
                    Effect::Wheel { units, horizontal: false } => pieces.push(units),
                    Effect::StopMomentumTimer => stopped = true,
                    other => panic!("unexpected {other:?}"),
                }
            }
            if stopped {
                break;
            }
        }
        assert!(stopped, "momentum ends by itself");
        assert!(pieces.len() > 10 && pieces.iter().all(|&u| u > 0), "{pieces:?}");
        assert!(pieces[0] > *pieces.last().unwrap(), "slows down: {pieces:?}");
    }

    #[test]
    fn a_slow_lift_a_stop_before_lifting_or_momentum_off_gives_no_momentum() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Scroll;
        flick_right_edge(&mut r, 0.001, 10); // slow
        r.lift();
        assert!(!r.fx().contains(&Effect::StartMomentumTimer));

        flick_right_edge(&mut r, 0.02, 10); // fast, then rest still before lifting
        r.env.advance(150);
        r.frame(&[(1, 0.99, 0.54)]);
        r.lift();
        assert!(!r.fx().contains(&Effect::StartMomentumTimer));

        r.st.section_mut(Section::Right).momentum = Some(false);
        flick_right_edge(&mut r, 0.02, 10);
        r.env.advance(8);
        r.lift();
        assert!(!r.fx().contains(&Effect::StartMomentumTimer));
    }

    #[test]
    fn touching_the_pad_stops_momentum() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Scroll;
        flick_right_edge(&mut r, 0.02, 10);
        r.env.advance(8);
        r.lift();
        r.fx();
        r.frame(&[(2, 0.5, 0.5)]);
        assert!(r.fx().contains(&Effect::StopMomentumTimer));
        r.engine.momentum_tick(&r.env);
        assert_eq!(wheel_total(&r.fx()), 0);
    }

    #[test]
    fn reverse_scrolls_the_other_way_and_so_does_its_momentum() {
        let mut r = Rig::new();
        let v = r.st.section_mut(Section::Right);
        v.slide = SlideAction::Scroll;
        v.reverse = true;
        flick_right_edge(&mut r, 0.02, 10); // finger moves up
        assert!(wheel_total(&r.fx()) < 0, "up scrolls down");
        r.env.advance(8);
        r.lift();
        r.fx();
        r.env.advance(MOMENTUM_TICK_MS as u64 * 3);
        r.engine.momentum_tick(&r.env);
        assert!(wheel_total(&r.fx()) < 0);
    }

    #[test]
    fn scroll_on_a_horizontal_edge_scrolls_sideways_and_ignores_fine() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Bottom).slide = SlideAction::Scroll;
        r.env.fine.set(true);
        r.frame(&[(1, 0.50, 0.01)]);
        r.frame(&[(1, 0.54, 0.01)]);
        r.frame(&[(1, 0.63, 0.01)]);
        assert!(matches!(r.fx()[..], [Effect::Wheel { units: 250..=260, horizontal: true }]));
    }

    #[test]
    fn zoom_tracks_and_desktops() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Zoom;
        slide_right_edge(&mut r, 0.63);
        assert_eq!(r.fx(), vec![Effect::CtrlWheel(2)]);

        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Tracks;
        slide_right_edge(&mut r, 0.80); // discrete: 0.105 per step, travel 0.26 = 2 steps
        assert_eq!(r.fx(), vec![Effect::Tap { vk: keys::MEDIA_NEXT, times: 2 }]);

        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Desktops;
        slide_right_edge(&mut r, 0.80);
        assert_eq!(
            r.fx(),
            vec![Effect::Combo { vk: keys::RIGHT, mods: vec![keys::CTRL, keys::WIN], times: 2 }]
        );
    }

    #[test]
    fn tabs_hold_alt_for_the_whole_slide_then_release() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Tabs;
        slide_right_edge(&mut r, 0.70); // 0.16 travel / 0.105 = 1 step
        assert_eq!(
            r.fx(),
            vec![
                Effect::Hold { vk: keys::ALT, up: false },
                Effect::Combo { vk: keys::TAB, mods: vec![], times: 1 },
            ]
        );
        r.frame(&[(1, 0.99, 0.80)]); // another step: Alt is already down
        assert_eq!(r.fx(), vec![Effect::Combo { vk: keys::TAB, mods: vec![], times: 1 }]);
        r.frame(&[(1, 0.99, 0.50)]); // backwards uses Shift+Tab
        let fx = r.fx();
        assert!(matches!(&fx[0], Effect::Combo { vk: keys::TAB, mods, .. } if mods == &vec![keys::SHIFT]));
        r.lift();
        assert_eq!(r.fx(), vec![Effect::Hold { vk: keys::ALT, up: true }]);
    }

    #[test]
    fn custom_keys_hold_shared_modifiers() {
        let mut r = Rig::new();
        {
            let s = r.st.section_mut(Section::Right);
            s.slide = SlideAction::Custom;
            s.forward = Some("Alt+Tab".into());
            s.back = Some("Alt+Shift+Tab".into());
            s.hold_modifiers = true;
        }
        slide_right_edge(&mut r, 0.70);
        assert_eq!(
            r.fx(),
            vec![
                Effect::Hold { vk: keys::ALT, up: false },
                Effect::Combo { vk: keys::TAB, mods: vec![], times: 1 },
            ]
        );
        r.frame(&[(1, 0.99, 0.50)]);
        let fx = r.fx();
        assert_eq!(fx, vec![Effect::Combo { vk: keys::TAB, mods: vec![keys::SHIFT], times: fx_times(&fx) }]);
        r.lift();
        assert_eq!(r.fx(), vec![Effect::Hold { vk: keys::ALT, up: true }]);
    }

    fn fx_times(fx: &[Effect]) -> u32 {
        match &fx[0] {
            Effect::Combo { times, .. } => *times,
            _ => 0,
        }
    }

    #[test]
    fn custom_keys_without_hold_press_the_full_combo() {
        let mut r = Rig::new();
        {
            let s = r.st.section_mut(Section::Right);
            s.slide = SlideAction::Custom;
            s.forward = Some("Ctrl+PageDown".into());
            s.back = Some("Ctrl+PageUp".into());
        }
        slide_right_edge(&mut r, 0.70);
        assert_eq!(r.fx(), vec![Effect::Combo { vk: 0x22, mods: vec![keys::CTRL], times: 1 }]);
        r.lift();
        assert!(r.fx().iter().all(|e| !matches!(e, Effect::Hold { .. })), "nothing was held");
    }

    #[test]
    fn custom_keys_with_a_missing_shortcut_tell_the_user() {
        let mut r = Rig::new();
        {
            let s = r.st.section_mut(Section::Right);
            s.slide = SlideAction::Custom;
            s.forward = Some("Hyper+Q".into());
        }
        slide_right_edge(&mut r, 0.70);
        assert_eq!(r.fx(), vec![Effect::HudText("Set a shortcut for this direction in Margin".into())]);
    }

    // --- split edges -----------------------------------------------------------------------

    /// Left edge split: volume on the top half, brightness on the bottom half.
    fn split_left(r: &mut Rig) {
        let left = r.st.section_mut(Section::Left);
        left.set_split(true);
        left.half_mut(true).slide = SlideAction::Brightness;
    }

    #[test]
    fn a_split_edge_runs_the_action_of_the_half_the_slide_starts_in() {
        let mut r = Rig::new();
        split_left(&mut r);
        r.frame(&[(1, 0.01, 0.60)]); // top half
        r.frame(&[(1, 0.01, 0.64)]);
        r.frame(&[(1, 0.01, 0.73)]);
        assert_eq!(r.fx(), vec![Effect::Tap { vk: keys::VOLUME_UP, times: 4 }]);
        r.lift();
        r.fx();
        r.frame(&[(1, 0.01, 0.40)]); // bottom half
        r.frame(&[(1, 0.01, 0.44)]);
        assert_eq!(r.fx(), vec![Effect::BrightnessRefresh]);
        r.frame(&[(1, 0.01, 0.62)]); // on into the top half: still brightness
        assert_eq!(r.fx(), vec![Effect::BrightnessNudge(20)]);
    }

    #[test]
    fn a_half_set_to_nothing_stays_normal_touchpad() {
        let mut r = Rig::new();
        split_left(&mut r);
        r.st.section_mut(Section::Left).slide = SlideAction::Off; // top half: nothing
        r.frame(&[(1, 0.01, 0.60)]);
        r.frame(&[(1, 0.01, 0.70)]);
        assert!(!r.engine.freeze_pointer());
        r.lift();
        r.st.activation = Activation::Press;
        assert!(!press(&mut r, (0.05, 0.70)), "a click on the empty half is the app's");
        release(&mut r);
        assert!(press(&mut r, (0.05, 0.30)), "a click on the other half starts it");
        assert_eq!(r.fx(), vec![Effect::BrightnessRefresh]);
        release(&mut r);
    }

    #[test]
    fn each_half_keeps_its_own_custom_keys_and_scroll_options() {
        let mut r = Rig::new();
        {
            let top = r.st.section_mut(Section::Top);
            top.slide = SlideAction::Scroll;
            top.set_split(true);
            top.reverse = true; // left half scrolls the other way
            let right_half = top.half_mut(true);
            right_half.slide = SlideAction::Custom;
            right_half.forward = Some("Ctrl+Y".into());
            right_half.back = Some("Ctrl+Z".into());
        }
        r.frame(&[(1, 0.30, 0.99)]); // left half
        r.frame(&[(1, 0.34, 0.99)]);
        r.frame(&[(1, 0.43, 0.99)]);
        assert!(matches!(r.fx()[..], [Effect::Wheel { units, horizontal: true }] if units < 0), "reversed");
        r.lift();
        r.fx();
        r.frame(&[(1, 0.60, 0.99)]); // right half
        r.frame(&[(1, 0.64, 0.99)]);
        r.frame(&[(1, 0.76, 0.99)]);
        assert_eq!(r.fx(), vec![Effect::Combo { vk: keys::parse_shortcut("Ctrl+Y").unwrap().0, mods: vec![keys::CTRL], times: 1 }]);
    }

    // --- press mode and corners ------------------------------------------------------------

    fn press(r: &mut Rig, at: (f32, f32)) -> bool {
        r.tracker.device_has_button = true;
        r.tracker.commit(&[(1, at.0, at.1)], true);
        r.engine.on_frame(&r.tracker, &r.st, &r.env);
        r.engine.mouse_down(&r.tracker, &r.st, &r.env)
    }

    fn release(r: &mut Rig) {
        r.tracker.commit(&[], false);
        r.engine.mouse_up(&r.st);
        r.engine.on_frame(&r.tracker, &r.st, &r.env);
    }

    #[test]
    fn press_mode_needs_a_real_click_on_an_assigned_edge() {
        let mut r = Rig::new();
        r.st.activation = Activation::Press;
        // no click: nothing starts even when sliding in from the edge
        r.frame(&[(1, 0.01, 0.50)]);
        r.frame(&[(1, 0.01, 0.60)]);
        assert!(!r.engine.freeze_pointer());
        r.lift();

        assert!(press(&mut r, (0.05, 0.50)), "click on the left edge is swallowed");
        assert!(r.engine.freeze_pointer());
        r.tracker.commit(&[(1, 0.05, 0.64)], true);
        r.engine.on_frame(&r.tracker, &r.st, &r.env);
        assert_eq!(r.fx(), vec![Effect::Tap { vk: keys::VOLUME_UP, times: 6 }]); // 0.14 = 3 steps
        release(&mut r);
        assert!(!r.engine.freeze_pointer());
    }

    #[test]
    fn click_in_the_middle_or_without_button_bit_is_not_ours() {
        let mut r = Rig::new();
        r.st.activation = Activation::Press;
        assert!(!press(&mut r, (0.5, 0.5)));
        release(&mut r);
        // tap-to-click: the pad has a button but it is not down
        r.tracker.device_has_button = true;
        r.tracker.commit(&[(1, 0.05, 0.5)], false);
        assert!(!r.engine.mouse_down(&r.tracker, &r.st, &r.env));
    }

    #[test]
    fn each_edge_can_need_a_click_or_not() {
        let mut r = Rig::new(); // slide-in for all
        r.st.section_mut(Section::Left).needs_click = Some(true);
        r.frame(&[(1, 0.01, 0.50)]); // sliding in on the left edge: it needs a click now
        r.frame(&[(1, 0.01, 0.60)]);
        assert!(!r.engine.freeze_pointer());
        r.lift();
        assert!(press(&mut r, (0.05, 0.50)), "a click on the left edge starts it");
        release(&mut r);
        assert!(!press(&mut r, (0.95, 0.50)), "the right edge still works by touch, so its click is the app's");
        release(&mut r);
        slide_right_edge(&mut r, 0.63);
        assert!(r.engine.freeze_pointer());
    }

    fn touch_corner(r: &mut Rig) {
        let s = r.st.section_mut(Section::TopLeft);
        s.needs_click = Some(false);
        s.clicks = vec![ClickSpec::of(ClickAction::Lock)];
    }

    #[test]
    fn tapping_a_touch_corner_runs_its_action_and_hides_the_taps_click() {
        let mut r = Rig::new();
        touch_corner(&mut r);
        r.frame(&[(1, 0.05, 0.95)]);
        r.env.advance(80);
        r.lift();
        let fx = r.fx();
        assert!(fx.contains(&Effect::RunClick(ClickSpec::of(ClickAction::Lock))), "{fx:?}");
        // Windows then clicks for the tap: no button bit, so it's swallowed
        r.tracker.device_has_button = true;
        r.env.advance(100);
        assert!(r.engine.mouse_down(&r.tracker, &r.st, &r.env));
        r.engine.mouse_up(&r.st);
        // a later tap-click elsewhere is the app's again
        assert!(!r.engine.mouse_down(&r.tracker, &r.st, &r.env));
    }

    #[test]
    fn a_touch_that_moves_lasts_or_isnt_on_a_touch_corner_is_no_tap() {
        let mut r = Rig::new();
        touch_corner(&mut r);
        r.frame(&[(1, 0.05, 0.95)]);
        r.frame(&[(1, 0.12, 0.90)]); // moved away: pointer use
        r.lift();
        r.frame(&[(2, 0.05, 0.95)]);
        r.env.advance(900); // resting, not tapping
        r.lift();
        r.frame(&[(3, 0.95, 0.95)]); // top-right still needs a click
        r.lift();
        assert!(!r.fx().iter().any(|e| matches!(e, Effect::RunClick(_))));
    }

    #[test]
    fn two_taps_pick_the_second_action_and_a_still_touch_holds() {
        let mut r = Rig::new();
        touch_corner(&mut r);
        let s = r.st.section_mut(Section::TopLeft);
        s.clicks.push(ClickSpec::of(ClickAction::Mute));
        s.long_press = ClickSpec::of(ClickAction::PlayPause);
        let mut ran = Vec::new();
        for tap in 0..2 {
            r.frame(&[(1, 0.05, 0.95)]); // touchpads give each new finger the same contact id again
            let fx = r.fx();
            assert_eq!(tap == 1, fx.contains(&Effect::StopClickTimer), "the 2nd touch pauses the wait: {fx:?}");
            r.env.advance(250); // slow taps: well over the 300 ms wait from lift to lift
            r.lift();
            ran.extend(r.fx());
        }
        assert!(ran.contains(&Effect::RunClick(ClickSpec::of(ClickAction::Mute))), "{ran:?}");

        r.frame(&[(1, 0.05, 0.95)]);
        assert!(r.fx().contains(&Effect::StartHoldTimer));
        r.env.advance(r.st.hold_ms() as u64);
        r.engine.hold_timer_fired(&r.st);
        assert_eq!(r.fx(), vec![Effect::RunClick(ClickSpec::of(ClickAction::PlayPause))]);
        r.lift();
        assert!(!r.fx().iter().any(|e| matches!(e, Effect::RunClick(_))), "lifting after a hold is no tap");
    }

    #[test]
    fn a_real_press_on_a_touch_corner_counts_once() {
        let mut r = Rig::new();
        touch_corner(&mut r);
        assert!(press(&mut r, (0.05, 0.95)));
        release(&mut r);
        let runs = r.fx().iter().filter(|e| matches!(e, Effect::RunClick(_))).count();
        assert_eq!(runs, 1);
    }

    #[test]
    fn slide_in_mode_leaves_edge_clicks_to_apps() {
        let mut r = Rig::new(); // slide-in
        assert!(!press(&mut r, (0.05, 0.50)));
    }

    #[test]
    fn single_click_corner_runs_immediately() {
        let mut r = Rig::new(); // top-left: show desktop
        assert!(press(&mut r, (0.05, 0.95)));
        release(&mut r);
        let fx = r.fx();
        assert!(fx.contains(&Effect::RunClick(ClickSpec::of(ClickAction::ShowDesktop))));
    }

    #[test]
    fn corner_waits_for_more_clicks_when_a_longer_combination_exists() {
        let mut r = Rig::new(); // top-right: 1 = task view, 2 = notifications
        assert!(press(&mut r, (0.95, 0.95)));
        release(&mut r);
        let fx = r.fx();
        assert!(fx.contains(&Effect::StartClickTimer));
        assert!(!fx.iter().any(|e| matches!(e, Effect::RunClick(_))), "must wait for a possible second click");

        // timer expires with one click: task view
        r.engine.click_timer_fired(&r.st);
        let fx = r.fx();
        assert!(fx.contains(&Effect::RunClick(ClickSpec::of(ClickAction::TaskView))));

        // two quick clicks: notifications, no timer needed once the last combination is reached
        assert!(press(&mut r, (0.95, 0.95)));
        release(&mut r);
        r.fx();
        assert!(press(&mut r, (0.95, 0.95)));
        release(&mut r);
        let fx = r.fx();
        assert!(fx.contains(&Effect::RunClick(ClickSpec::of(ClickAction::Notifications))));
        assert!(!fx.contains(&Effect::StartClickTimer));
    }

    #[test]
    fn triple_click_corner() {
        let mut r = Rig::new(); // bottom-right: play, next, prev
        for _ in 0..3 {
            assert!(press(&mut r, (0.95, 0.05)));
            release(&mut r);
        }
        let runs: Vec<_> = r.fx().into_iter().filter_map(|e| if let Effect::RunClick(c) = e { Some(c.action) } else { None }).collect();
        assert_eq!(runs, vec![ClickAction::PrevTrack]);
    }

    #[test]
    fn clicks_on_a_different_corner_restart_the_count() {
        let mut r = Rig::new();
        assert!(press(&mut r, (0.95, 0.05))); // bottom-right once: waits for a second or third click
        release(&mut r);
        r.fx();
        assert!(press(&mut r, (0.05, 0.05))); // bottom-left (lock): count restarts at 1
        release(&mut r);
        let runs: Vec<_> = r.fx().into_iter().filter_map(|e| if let Effect::RunClick(c) = e { Some(c.action) } else { None }).collect();
        // the bottom-right single click is not lost: it runs first, then the lock
        assert_eq!(runs, vec![ClickAction::PlayPause, ClickAction::Lock]);
    }

    #[test]
    fn switching_corners_twice_runs_each_pending_click_once() {
        let mut r = Rig::new();
        assert!(press(&mut r, (0.95, 0.95))); // top-right once (task view, waits for notifications)
        release(&mut r);
        assert!(press(&mut r, (0.95, 0.05))); // bottom-right once (play, waits)
        release(&mut r);
        r.engine.click_timer_fired(&r.st);
        r.engine.click_timer_fired(&r.st); // a stale second timer must not run anything again
        let runs: Vec<_> = r.fx().into_iter().filter_map(|e| if let Effect::RunClick(c) = e { Some(c.action) } else { None }).collect();
        assert_eq!(runs, vec![ClickAction::TaskView, ClickAction::PlayPause]);
    }

    #[test]
    fn unassigned_corner_and_click_slots_do_nothing() {
        let mut r = Rig::new();
        r.st.section_mut(Section::TopLeft).clicks.clear();
        assert!(!press(&mut r, (0.05, 0.95)));

        let mut r = Rig::new();
        r.st.section_mut(Section::TopLeft).clicks = vec![
            ClickSpec::of(ClickAction::None),
            ClickSpec::of(ClickAction::Mute),
        ];
        assert!(press(&mut r, (0.05, 0.95)));
        release(&mut r);
        let fx = r.fx();
        assert!(!fx.iter().any(|e| matches!(e, Effect::RunClick(_))), "single click slot is empty");
    }

    fn runs(fx: Vec<Effect>) -> Vec<ClickAction> {
        fx.into_iter().filter_map(|e| if let Effect::RunClick(c) = e { Some(c.action) } else { None }).collect()
    }

    fn long_press(r: &mut Rig, s: Section, action: ClickAction) {
        r.st.section_mut(s).long_press = ClickSpec::of(action);
    }

    #[test]
    fn holding_a_corner_runs_its_long_press_and_the_release_is_not_a_click() {
        let mut r = Rig::new(); // bottom-left: 1 click = lock
        long_press(&mut r, Section::BottomLeft, ClickAction::Mute);
        assert!(press(&mut r, (0.05, 0.05)));
        assert!(r.fx().contains(&Effect::StartHoldTimer));
        r.engine.hold_timer_fired(&r.st);
        assert_eq!(runs(r.fx()), vec![ClickAction::Mute]);
        release(&mut r);
        assert_eq!(runs(r.fx()), vec![], "the release after a hold must not lock");
    }

    #[test]
    fn releasing_before_the_hold_time_is_a_normal_click() {
        let mut r = Rig::new();
        long_press(&mut r, Section::BottomLeft, ClickAction::Mute);
        assert!(press(&mut r, (0.05, 0.05)));
        r.fx();
        release(&mut r);
        let fx = r.fx();
        assert!(fx.contains(&Effect::StopHoldTimer));
        assert_eq!(runs(fx), vec![ClickAction::Lock]);
        r.engine.hold_timer_fired(&r.st); // a timer that fires late does nothing
        assert_eq!(runs(r.fx()), vec![]);
    }

    #[test]
    fn a_corner_with_only_a_long_press_is_captured() {
        let mut r = Rig::new();
        r.st.section_mut(Section::TopLeft).clicks.clear();
        long_press(&mut r, Section::TopLeft, ClickAction::Lock);
        assert!(press(&mut r, (0.05, 0.95)), "the press belongs to Margin");
        release(&mut r);
        assert_eq!(runs(r.fx()), vec![], "a short press runs nothing");
        assert!(press(&mut r, (0.05, 0.95)));
        r.engine.hold_timer_fired(&r.st);
        assert_eq!(runs(r.fx()), vec![ClickAction::Lock]);
    }

    #[test]
    fn a_corner_without_a_long_press_never_starts_the_hold_timer() {
        let mut r = Rig::new();
        assert!(press(&mut r, (0.05, 0.05)));
        assert!(!r.fx().contains(&Effect::StartHoldTimer));
    }

    #[test]
    fn a_hold_runs_another_corners_waiting_clicks_first() {
        let mut r = Rig::new(); // top-right: 1 = task view, waits for a second click
        long_press(&mut r, Section::BottomLeft, ClickAction::Mute);
        assert!(press(&mut r, (0.95, 0.95)));
        release(&mut r);
        r.fx();
        assert!(press(&mut r, (0.05, 0.05)));
        r.engine.hold_timer_fired(&r.st);
        assert_eq!(runs(r.fx()), vec![ClickAction::TaskView, ClickAction::Mute]);
    }

    #[test]
    fn the_second_click_of_a_double_click_does_not_start_a_hold() {
        let mut r = Rig::new(); // top-right: 1 = task view, 2 = notifications
        long_press(&mut r, Section::TopRight, ClickAction::Mute);
        assert!(press(&mut r, (0.95, 0.95)));
        release(&mut r);
        r.fx();
        assert!(press(&mut r, (0.95, 0.95)));
        assert!(!r.fx().contains(&Effect::StartHoldTimer));
        release(&mut r);
        assert_eq!(runs(r.fx()), vec![ClickAction::Notifications]);
    }

    #[test]
    fn idle_only_between_gestures() {
        let mut r = Rig::new();
        assert!(r.engine.is_idle());
        r.frame(&[(1, 0.01, 0.50)]);
        r.frame(&[(1, 0.01, 0.56)]); // slide on the left edge has started
        assert!(!r.engine.is_idle(), "a slide keeps its settings");
        r.lift();
        assert!(r.engine.is_idle());
        assert!(press(&mut r, (0.95, 0.95))); // top-right: waits for a second click
        assert!(!r.engine.is_idle(), "the click is held");
        release(&mut r);
        assert!(!r.engine.is_idle(), "a second click may follow");
        r.engine.click_timer_fired(&r.st);
        assert!(r.engine.is_idle());
    }

    #[test]
    fn a_lost_button_up_is_recovered_on_the_next_click() {
        let mut r = Rig::new();
        assert!(press(&mut r, (0.05, 0.95))); // corner down, never released
        assert!(press(&mut r, (0.05, 0.95)), "next click still works");
    }

    #[test]
    fn reset_stops_a_running_slide_and_releases_held_keys() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Tabs;
        slide_right_edge(&mut r, 0.70);
        r.fx();
        r.engine.reset();
        assert_eq!(r.fx(), vec![Effect::Hold { vk: keys::ALT, up: true }]);
        assert!(!r.engine.freeze_pointer());
    }

    // --- only while a key is held ------------------------------------------------------------

    impl Rig {
        fn key(&mut self, held: bool) {
            self.engine.set_locked(!held, &self.st);
        }
    }

    #[test]
    fn without_its_key_the_touchpad_is_a_normal_touchpad() {
        let mut r = Rig::new();
        r.st.section_mut(Section::ThreeTap).clicks = vec![ClickSpec { action: ClickAction::Mute, ..Default::default() }];
        r.key(false);
        slide_right_edge(&mut r, 0.70);
        assert!(!r.engine.freeze_pointer());
        r.lift();
        r.hand_tap(3);
        r.tracker.commit(&[(1, 0.02, 0.02)], true);
        assert!(!r.engine.mouse_down(&r.tracker, &r.st, &r.env), "a corner click reaches the app");
        assert_eq!(r.fx(), vec![]);

        r.lift();
        r.key(true);
        slide_right_edge(&mut r, 0.70);
        assert!(r.engine.freeze_pointer());
        r.lift();
        r.fx();
        r.hand_tap(3);
        assert!(matches!(&r.fx()[..], [Effect::RunClick(s)] if s.action == ClickAction::Mute));
    }

    #[test]
    fn letting_go_of_the_key_ends_a_slide_and_releases_held_keys() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Tabs;
        slide_right_edge(&mut r, 0.70);
        r.fx();
        r.key(false);
        assert_eq!(r.fx(), vec![Effect::Hold { vk: keys::ALT, up: true }]);
        assert!(!r.engine.freeze_pointer());
        assert!(r.engine.is_idle());
        r.frame(&[(1, 0.99, 0.30)]);
        r.frame(&[(1, 0.99, 0.20)]);
        assert_eq!(r.fx(), vec![], "the same finger moves the pointer now");
    }

    #[test]
    fn letting_go_of_the_key_ends_a_swipe() {
        let mut r = Rig::new();
        r.st.section_mut(Section::ThreeUpDown).slide = SlideAction::Volume;
        (1..=3).for_each(|k| r.hand(k, 0.0, 0.0));
        (0..=10).for_each(|i| r.hand(3, 0.0, -0.02 * i as f32));
        assert!(!r.fx().is_empty());
        r.key(false);
        r.fx();
        (10..=20).for_each(|i| r.hand(3, 0.0, -0.02 * i as f32));
        r.lift();
        assert_eq!(r.fx(), vec![]);
        assert!(r.engine.is_idle());
    }

    #[test]
    fn a_press_that_began_with_the_key_still_counts() {
        let mut r = Rig::new();
        r.st.section_mut(Section::TopLeft).clicks = vec![ClickSpec { action: ClickAction::Mute, ..Default::default() }];
        r.tracker.commit(&[(1, 0.02, 0.98)], true);
        assert!(r.engine.mouse_down(&r.tracker, &r.st, &r.env));
        r.key(false);
        r.engine.mouse_up(&r.st);
        let fx = r.fx();
        assert!(fx.iter().any(|e| matches!(e, Effect::RunClick(s) if s.action == ClickAction::Mute)), "{fx:?}");
    }

    #[test]
    fn letting_go_of_the_key_settles_the_clicks_so_far() {
        let mut r = Rig::new(); // the bottom-right corner has an action for one click and another for two
        r.tracker.commit(&[(1, 0.98, 0.02)], true);
        assert!(r.engine.mouse_down(&r.tracker, &r.st, &r.env));
        r.engine.mouse_up(&r.st);
        assert!(!r.fx().iter().any(|e| matches!(e, Effect::RunClick(_))), "waiting for a second click");
        r.key(false);
        assert!(r.fx().iter().any(|e| matches!(e, Effect::RunClick(_))));
        assert!(r.engine.is_idle());
    }

    #[test]
    fn a_scroll_glides_on_without_the_key_and_stops_when_it_is_pressed_again() {
        let mut r = Rig::new();
        r.st.section_mut(Section::Right).slide = SlideAction::Scroll;
        flick_right_edge(&mut r, 0.02, 10);
        r.env.advance(8);
        r.lift();
        r.fx();
        r.key(false);
        r.env.advance(MOMENTUM_TICK_MS as u64);
        r.engine.momentum_tick(&r.env);
        assert!(matches!(r.fx()[..], [Effect::Wheel { .. }]));
        r.key(true); // for Ctrl+C, say
        assert_eq!(r.fx(), vec![Effect::StopMomentumTimer]);
    }

    #[test]
    fn a_list_goes_on_after_the_key_is_released() {
        let mut r = Rig::new();
        let step = |action, value: Option<&str>| ClickSpec { action, value: value.map(Into::into), ..Default::default() };
        let steps = vec![step(ClickAction::Mute, None), step(ClickAction::Wait, Some("500")), step(ClickAction::Lock, None)];
        r.st.section_mut(Section::ThreeTap).clicks = vec![ClickSpec { action: ClickAction::Several, steps, ..Default::default() }];
        r.hand_tap(3);
        r.fx();
        r.key(false);
        r.engine.step_timer_fired();
        assert!(matches!(&r.fx()[..], [Effect::RunClick(s)] if s.action == ClickAction::Lock));
    }

    #[test]
    fn pressing_the_key_with_a_finger_that_wandered_into_a_corner_is_no_tap() {
        let mut r = Rig::new();
        r.st.section_mut(Section::TopLeft).needs_click = Some(false);
        r.key(false);
        r.frame(&[(1, 0.02, 0.98)]);
        r.frame(&[(1, 0.40, 0.40)]);
        r.key(true);
        r.frame(&[(1, 0.40, 0.40)]);
        r.lift();
        assert!(!r.fx().iter().any(|e| matches!(e, Effect::RunClick(_))));
    }

    // --- three to five fingers -------------------------------------------------------------

    impl Rig {
        /// `n` fingers in a row around the middle, all moved by (dx, dy).
        fn hand(&mut self, n: i32, dx: f32, dy: f32) {
            let at: Vec<_> = (0..n).map(|i| (i + 1, 0.3 + 0.1 * i as f32 + dx, 0.5 + dy)).collect();
            self.frame(&at);
            self.env.advance(8);
        }

        /// Fingers land one after another, move by (dx, dy) in 20 steps, and lift one after another.
        fn hand_swipe(&mut self, n: i32, dx: f32, dy: f32) {
            (1..=n).for_each(|k| self.hand(k, 0.0, 0.0));
            (0..=20).for_each(|i| self.hand(n, dx * i as f32 / 20.0, dy * i as f32 / 20.0));
            (1..n).rev().for_each(|k| self.hand(k, dx, dy));
            self.lift();
        }

        fn hand_tap(&mut self, n: i32) {
            (1..=n).for_each(|k| self.hand(k, 0.0, 0.0));
            self.env.advance(60);
            (0..n).rev().for_each(|k| self.hand(k, 0.0, 0.0));
        }
    }

    /// Four fingers as asked for in issue #28: browser tabs, volume, and close the tab.
    fn four_finger_rig() -> Rig {
        let mut r = Rig::new();
        let v = r.st.section_mut(Section::FourAcross);
        v.slide = SlideAction::Custom;
        v.forward = Some("Ctrl+Tab".into());
        v.back = Some("Ctrl+Shift+Tab".into());
        r.st.section_mut(Section::FourUpDown).slide = SlideAction::Volume;
        *r.st.section_mut(Section::FourTap).corner_slot_mut(0) = ClickSpec::with(ClickAction::Keys, "Ctrl+W");
        r
    }

    const NEXT_TAB: fn() -> Effect = || Effect::Combo { vk: keys::TAB, mods: vec![keys::CTRL], times: 1 };

    #[test]
    fn a_swipe_presses_its_shortcut_once() {
        let mut r = four_finger_rig();
        r.hand_swipe(4, 0.4, 0.0);
        assert_eq!(r.fx(), vec![NEXT_TAB()], "however long the swipe is");
        r.hand_swipe(4, -0.15, 0.01);
        assert_eq!(r.fx(), vec![Effect::Combo { vk: keys::TAB, mods: vec![keys::CTRL, keys::SHIFT], times: 1 }]);
        assert!(r.engine.is_idle() && !r.engine.freeze_pointer());
    }

    #[test]
    fn a_repeating_swipe_presses_it_on_the_way() {
        let mut r = four_finger_rig();
        r.st.section_mut(Section::FourAcross).repeat = true;
        r.hand_swipe(4, 0.4, 0.0);
        let fx = r.fx();
        assert_eq!(fx, vec![NEXT_TAB(); 3]);
    }

    #[test]
    fn swiping_up_and_down_follows_the_fingers() {
        let mut r = four_finger_rig();
        r.hand_swipe(4, 0.02, 0.3);
        let up = r.fx();
        assert!(up.len() >= 4 && up.iter().all(|e| matches!(e, Effect::Tap { vk: keys::VOLUME_UP, .. })), "{up:?}");
        r.hand_swipe(4, 0.0, -0.3);
        let down = r.fx();
        assert!(down.len() >= 4 && down.iter().all(|e| matches!(e, Effect::Tap { vk: keys::VOLUME_DOWN, .. })), "{down:?}");
    }

    #[test]
    fn a_tap_with_several_fingers_runs_its_action() {
        let mut r = four_finger_rig();
        r.hand_tap(4);
        assert!(matches!(&r.fx()[..], [Effect::RunClick(c)] if c.value.as_deref() == Some("Ctrl+W")));
        r.hand_tap(3); // nothing assigned
        r.hand_tap(5);
        assert_eq!(r.fx(), vec![]);
        // resting the fingers is not a tap
        r.hand(4, 0.0, 0.0);
        r.env.advance(FINGER_TAP_MS);
        r.lift();
        assert_eq!(r.fx(), vec![]);
        // and neither is a swipe, a pinch or a click
        r.st.section_mut(Section::FourAcross).slide = SlideAction::Off;
        r.hand_swipe(4, 0.3, 0.0);
        r.frame(&[(1, 0.4, 0.5), (2, 0.5, 0.5), (3, 0.6, 0.5), (4, 0.5, 0.6)]);
        r.frame(&[(1, 0.3, 0.5), (2, 0.5, 0.4), (3, 0.7, 0.5), (4, 0.5, 0.7)]);
        r.lift();
        r.hand(4, 0.0, 0.0);
        let Rig { engine, tracker, st, env } = &mut r;
        assert!(!engine.mouse_down(tracker, st, env), "the click goes to the app");
        r.engine.mouse_up(&r.st);
        r.lift();
        assert_eq!(r.fx(), vec![]);
    }

    #[test]
    fn the_most_fingers_decide_which_swipe_it_is() {
        let mut r = four_finger_rig();
        r.st.section_mut(Section::ThreeAcross).slide = SlideAction::Tracks;
        // the fourth finger lands late, when three are moving already
        (0..4).for_each(|i| r.hand(3, 0.008 * i as f32, 0.0));
        (4..40).for_each(|i| r.hand(4, 0.008 * i as f32, 0.0));
        r.lift();
        assert_eq!(r.fx(), vec![NEXT_TAB()]);
        r.hand_swipe(3, 0.3, 0.0);
        assert_eq!(r.fx(), vec![Effect::Tap { vk: keys::MEDIA_NEXT, times: 1 }]);
        // two fingers scroll, as always
        r.hand_swipe(2, 0.0, 0.3);
        assert_eq!(r.fx(), vec![]);
    }

    #[test]
    fn alt_tab_stays_open_while_the_fingers_swipe() {
        let mut r = Rig::new();
        r.st.section_mut(Section::ThreeAcross).slide = SlideAction::Tabs;
        r.hand_swipe(3, 0.4, 0.0);
        let fx = r.fx();
        assert_eq!(fx.first(), Some(&Effect::Hold { vk: keys::ALT, up: false }));
        assert_eq!(fx.last(), Some(&Effect::Hold { vk: keys::ALT, up: true }));
        assert!(fx.len() > 3, "{fx:?}");
    }

    #[test]
    fn a_swipe_ends_when_a_finger_lifts_and_edges_work_again_afterwards() {
        let mut r = four_finger_rig();
        (0..15).for_each(|i| r.hand(4, 0.0, 0.01 * i as f32));
        assert!(r.engine.freeze_pointer());
        r.fx();
        r.hand(3, 0.0, 0.2);
        assert!(!r.engine.freeze_pointer());
        (0..20).for_each(|i| r.hand(3, 0.0, 0.2 + 0.01 * i as f32)); // the rest of the hand moves on
        r.lift();
        assert_eq!(r.fx(), vec![]);
        r.frame(&[(9, 0.01, 0.40)]);
        r.frame(&[(9, 0.01, 0.44)]);
        r.frame(&[(9, 0.01, 0.55)]);
        assert_eq!(r.fx(), vec![Effect::Tap { vk: keys::VOLUME_UP, times: 4 }]);
    }

    #[test]
    fn a_press_with_several_fingers_is_not_a_tap() {
        let mut r = four_finger_rig();
        // Windows may turn it into a middle click, so only the touchpad's own button tells
        let four = [(1, 0.3, 0.5), (2, 0.4, 0.5), (3, 0.5, 0.5), (4, 0.6, 0.5)];
        r.frame(&four);
        r.env.advance(30);
        r.tracker.commit(&four, true);
        r.engine.on_frame(&r.tracker, &r.st, &r.env);
        r.env.advance(30);
        r.frame(&four);
        r.lift();
        assert_eq!(r.fx(), vec![]);
    }

    #[test]
    fn a_flick_with_several_fingers_goes_on_while_they_lift_one_by_one() {
        let mut r = Rig::new();
        r.st.section_mut(Section::ThreeUpDown).slide = SlideAction::Scroll;
        r.hand_swipe(3, 0.0, 0.4);
        let fx = r.fx();
        assert!(fx.contains(&Effect::StartMomentumTimer) && !fx.contains(&Effect::StopMomentumTimer), "{fx:?}");
        r.frame(&[(1, 0.5, 0.5)]);
        assert_eq!(r.fx(), vec![Effect::StopMomentumTimer]);
    }

    fn ran(fx: &[Effect]) -> Vec<ClickAction> {
        fx.iter().filter_map(|e| if let Effect::RunClick(s) = e { Some(s.action) } else { None }).collect()
    }

    #[test]
    fn several_fingers_can_tap_twice_or_three_times() {
        let mut r = Rig::new();
        let clicks = [ClickAction::Mute, ClickAction::Lock].map(ClickSpec::of).to_vec();
        r.st.section_mut(Section::ThreeTap).clicks = clicks;
        r.hand_tap(3);
        let fx = r.fx();
        assert!(ran(&fx).is_empty() && fx.contains(&Effect::StartClickTimer), "a second tap may follow");
        r.engine.click_timer_fired(&r.st);
        assert_eq!(ran(&r.fx()), [ClickAction::Mute]);

        r.hand_tap(3);
        r.env.advance(100);
        r.hand_tap(3);
        assert_eq!(ran(&r.fx()), [ClickAction::Lock]);
        assert!(r.engine.is_idle());

        r.hand_tap(3);
        r.fx();
        r.hand_swipe(3, 0.4, 0.0);
        assert_eq!(ran(&r.fx()), [ClickAction::Mute], "a swipe after one tap leaves it at one");
    }

    #[test]
    fn resting_several_fingers_runs_the_hold_action_instead_of_the_tap() {
        let mut r = Rig::new();
        let v = r.st.section_mut(Section::FourTap);
        v.clicks = vec![ClickSpec::of(ClickAction::Mute)];
        v.long_press = ClickSpec::of(ClickAction::Lock);
        (1..=4).for_each(|k| r.hand(k, 0.0, 0.0));
        assert_eq!(r.fx(), vec![Effect::StartHoldTimer]);
        r.env.advance(500);
        r.engine.hold_timer_fired(&r.st);
        assert_eq!(ran(&r.fx()), [ClickAction::Lock]);
        (0..=20).for_each(|i| r.hand(4, 0.02 * i as f32, 0.0));
        r.lift();
        assert_eq!(r.fx(), vec![], "neither a tap nor a swipe");

        r.hand_tap(4);
        assert_eq!(ran(&r.fx()), [ClickAction::Mute], "a quick tap is still a tap");
        r.engine.hold_timer_fired(&r.st);
        assert_eq!(r.fx(), vec![], "a late timer does nothing");

        (1..=4).for_each(|k| r.hand(k, 0.0, 0.0));
        r.fx();
        r.hand(4, 0.05, 0.0);
        assert_eq!(r.fx(), vec![Effect::StopHoldTimer], "moving is not resting");
    }

    #[test]
    fn a_hold_is_for_all_the_fingers_that_landed() {
        let mut r = Rig::new();
        r.st.section_mut(Section::ThreeTap).long_press = ClickSpec::of(ClickAction::Mute);
        (1..=4).for_each(|k| r.hand(k, 0.0, 0.0));
        assert_eq!(r.fx(), vec![Effect::StartHoldTimer, Effect::StopHoldTimer], "a fourth finger came");
        r.engine.hold_timer_fired(&r.st);
        assert_eq!(r.fx(), vec![]);
    }

    impl Rig {
        /// `n` fingers in a circle (the first one is the thumb, at the bottom) whose radius goes from `from`
        /// to `to` touchpad heights. With `still_thumb` only the others move.
        fn pinch(&mut self, n: i32, from: f32, to: f32, still_thumb: bool) {
            for step in 0..=25 {
                let at: Vec<_> = (0..n)
                    .map(|i| {
                        let part = if still_thumb && i == 0 { 0.0 } else { (step - 5).max(0) as f32 / 20.0 };
                        let (radius, turn) = (from + (to - from) * part, std::f32::consts::TAU * i as f32 / n as f32);
                        (i + 1, 0.5 + radius * turn.sin() / PAD_ASPECT, 0.5 - radius * turn.cos())
                    })
                    .collect();
                self.frame(&at);
                self.env.advance(12);
            }
            self.lift();
        }
    }

    #[test]
    fn fingers_moving_apart_or_together_are_a_pinch() {
        for (n, s) in [(3, Section::ThreePinch), (4, Section::FourPinch), (5, Section::FivePinch)] {
            for still_thumb in [false, true] {
                let mut r = Rig::new();
                r.st.section_mut(s).slide = SlideAction::Zoom;
                let swipe = Section::gesture(n as usize, Move::UpDown).unwrap();
                r.st.section_mut(swipe).slide = SlideAction::Volume;
                let notches = |fx: Vec<Effect>| {
                    fx.iter().map(|e| if let Effect::CtrlWheel(n) = e { *n } else { panic!("{e:?}") }).sum::<i32>()
                };
                r.pinch(n, 0.15, 0.4, still_thumb);
                assert!(notches(r.fx()) >= 3, "{n} fingers apart zoom in");
                r.pinch(n, 0.4, 0.15, still_thumb);
                assert!(notches(r.fx()) <= -3, "{n} fingers together zoom out");
            }
        }
    }

    #[test]
    fn a_pinch_can_run_an_action_once_and_is_no_swipe_or_tap() {
        let mut r = Rig::new();
        let v = r.st.section_mut(Section::FivePinch);
        v.slide = SlideAction::Actions;
        v.clicks = [ClickAction::TaskView, ClickAction::ShowDesktop].map(ClickSpec::of).to_vec();
        r.st.section_mut(Section::FiveTap).clicks = vec![ClickSpec::of(ClickAction::Mute)];
        r.pinch(5, 0.15, 0.4, false);
        assert_eq!(ran(&r.fx()), [ClickAction::TaskView]);
        r.pinch(5, 0.4, 0.15, false);
        assert_eq!(ran(&r.fx()), [ClickAction::ShowDesktop]);
    }

    #[test]
    fn a_swipe_stays_a_swipe_when_the_pinch_is_used_too() {
        let mut r = Rig::new();
        r.st.section_mut(Section::ThreePinch).slide = SlideAction::Zoom;
        r.st.section_mut(Section::ThreeUpDown).slide = SlideAction::Volume;
        r.hand_swipe(3, 0.0, 0.4);
        let fx = r.fx();
        assert!(!fx.is_empty() && fx.iter().all(|e| matches!(e, Effect::Tap { vk: keys::VOLUME_UP, .. })), "{fx:?}");
    }

    #[test]
    fn two_fingers_are_left_alone_until_they_have_something_to_do() {
        let mut r = Rig::new();
        (1..=2).for_each(|k| r.hand(k, 0.0, 0.0));
        assert!(r.engine.is_idle() && r.engine.fingers.is_none());
        r.lift();
        r.hand_swipe(2, 0.4, 0.0);
        assert_eq!(r.fx(), vec![]);

        r.st.section_mut(Section::TwoAcross).slide = SlideAction::Seek;
        r.hand_swipe(2, 0.0, 0.4);
        assert_eq!(r.fx(), vec![], "up and down still scrolls");
        for (dx, key) in [(0.4, keys::RIGHT), (-0.4, keys::LEFT)] {
            r.hand_swipe(2, dx, 0.0);
            assert!(r.fx().iter().filter(|e| matches!(e, Effect::Tap { vk, .. } if *vk == key)).count() >= 3);
        }
    }

    #[test]
    fn a_two_finger_tap_replaces_the_right_click() {
        let mut r = Rig::new();
        r.st.section_mut(Section::TwoTap).clicks = vec![ClickSpec::of(ClickAction::PlayPause)];
        r.hand_tap(2);
        assert_eq!(ran(&r.fx()), [ClickAction::PlayPause]);
        assert!(r.engine.mouse_down(&r.tracker, &r.st, &r.env), "hidden");
        r.engine.mouse_up(&r.st);
        assert!(!r.engine.mouse_down(&r.tracker, &r.st, &r.env), "only that one");

        // with just a hold, the tap is still a right click
        let v = r.st.section_mut(Section::TwoTap);
        v.clicks.clear();
        v.long_press = ClickSpec::of(ClickAction::Mute);
        r.hand_tap(2);
        assert!(!r.engine.mouse_down(&r.tracker, &r.st, &r.env));
    }

    #[test]
    fn a_two_finger_tap_with_a_modifier_stays_a_right_click() {
        let mut r = Rig::new();
        let clicks = [ClickAction::PlayPause, ClickAction::NextTrack].map(ClickSpec::of);
        for clicks in [clicks[..1].to_vec(), clicks.to_vec()] {
            r.st.section_mut(Section::TwoTap).clicks = clicks;
            r.env.modifier.set(true);
            r.hand_tap(2);
            assert_eq!(ran(&r.fx()), []);
            assert!(!r.engine.mouse_down(&r.tracker, &r.st, &r.env), "apps get the click");
            r.env.modifier.set(false);
            r.hand_tap(2);
            assert!(r.engine.mouse_down(&r.tracker, &r.st, &r.env), "hidden again without the key");
            r.engine.mouse_up(&r.st);
            r.engine.click_timer_fired(&r.st);
            assert_eq!(ran(&r.fx()), [ClickAction::PlayPause]);
        }
        // other taps don't right-click, so they work with the key as well
        r.st.section_mut(Section::ThreeTap).clicks = vec![ClickSpec::of(ClickAction::Mute)];
        r.env.modifier.set(true);
        r.hand_tap(3);
        assert_eq!(ran(&r.fx()), [ClickAction::Mute]);
    }

    #[test]
    fn a_section_can_have_its_own_distance_per_step() {
        let mut r = Rig::new();
        r.st.section_mut(Section::TwoAcross).slide = SlideAction::Seek;
        let mut seeks = |percent: Option<f32>| {
            r.st.section_mut(Section::TwoAcross).step_percent = percent;
            r.hand_swipe(2, 0.4, 0.0);
            r.fx().iter().map(|e| if let Effect::Tap { times, .. } = e { *times } else { 0 }).sum::<u32>()
        };
        let (usual, short, long) = (seeks(None), seeks(Some(2.0)), seeks(Some(15.0)));
        assert!(short > usual && usual > long && (1..=2).contains(&long), "{short} {usual} {long}");
    }

    #[test]
    fn actions_can_repeat_along_a_swipe() {
        let mut r = Rig::new();
        let v = r.st.section_mut(Section::ThreeAcross);
        v.slide = SlideAction::Actions;
        v.repeat = true;
        v.step_percent = Some(10.0);
        *v.corner_slot_mut(0) = ClickSpec::of(ClickAction::NextTab);
        r.hand_swipe(3, 0.4, 0.0);
        let n = runs(r.fx()).len();
        assert!((3..=4).contains(&n), "{n}");
    }

    #[test]
    fn the_seek_display_can_be_hidden() {
        let mut r = Rig::new();
        r.st.section_mut(Section::TwoAcross).slide = SlideAction::Seek;
        for hide in [false, true] {
            r.st.hide_popup = hide;
            r.hand_swipe(2, 0.4, 0.0);
            let fx = r.fx();
            assert!(fx.iter().any(|e| matches!(e, Effect::Tap { .. })));
            assert_eq!(fx.iter().any(|e| matches!(e, Effect::HudText(_))), !hide);
        }
    }

    #[test]
    fn a_swipe_can_run_a_different_action_each_way() {
        let mut r = Rig::new();
        let v = r.st.section_mut(Section::ThreeAcross);
        v.slide = SlideAction::Actions;
        *v.corner_slot_mut(0) = ClickSpec::of(ClickAction::WindowRight);
        r.hand_swipe(3, 0.4, 0.0);
        assert_eq!(runs(r.fx()), vec![ClickAction::WindowRight], "once, however long the swipe is");
        r.hand_swipe(3, -0.4, 0.0);
        assert_eq!(r.fx(), vec![], "nothing is set for the left");
        *r.st.section_mut(Section::ThreeAcross).corner_slot_mut(1) = ClickSpec::of(ClickAction::WindowLeft);
        r.hand_swipe(3, -0.4, 0.0);
        assert_eq!(runs(r.fx()), vec![ClickAction::WindowLeft]);
        // an edge can do it too
        let v = r.st.section_mut(Section::Right);
        v.slide = SlideAction::Actions;
        *v.corner_slot_mut(0) = ClickSpec::of(ClickAction::Maximize);
        slide_right_edge(&mut r, 0.80);
        r.lift();
        assert_eq!(runs(r.fx()), vec![ClickAction::Maximize]);
    }

    // --- lists of actions ------------------------------------------------------------------

    /// A four-finger tap that opens an app, waits, and presses two shortcuts.
    fn list_rig() -> Rig {
        let mut r = Rig::new();
        let spec = r.st.section_mut(Section::FourTap).corner_slot_mut(0);
        spec.action = ClickAction::Several;
        spec.steps = vec![
            ClickSpec::with(ClickAction::App, "notepad"),
            ClickSpec::with(ClickAction::Wait, "800"),
            ClickSpec::with(ClickAction::Keys, "Ctrl+N"),
            ClickSpec::with(ClickAction::Keys, "Ctrl+V"),
            ClickSpec::with(ClickAction::Wait, "100"),
        ];
        r
    }

    #[test]
    fn a_list_runs_its_actions_in_order_and_waits_in_between() {
        let mut r = list_rig();
        r.hand_tap(4);
        assert_eq!(r.fx(), vec![Effect::RunClick(ClickSpec::with(ClickAction::App, "notepad")), Effect::StartStepTimer(800)]);
        r.hand_tap(4);
        assert_eq!(r.fx(), vec![], "it is running already");
        r.engine.step_timer_fired();
        let rest = ["Ctrl+N", "Ctrl+V"].map(|k| Effect::RunClick(ClickSpec::with(ClickAction::Keys, k)));
        assert_eq!(r.fx(), rest, "and a wait at the end is left out");
        r.engine.step_timer_fired();
        assert_eq!(r.fx(), vec![]);
        r.hand_tap(4);
        assert_eq!(r.fx().len(), 2, "it can start again");
    }

    #[test]
    fn other_actions_work_while_a_list_waits_and_a_reset_ends_it() {
        let mut r = list_rig();
        *r.st.section_mut(Section::ThreeTap).corner_slot_mut(0) = ClickSpec::of(ClickAction::Mute);
        r.hand_tap(4);
        r.fx();
        r.hand_tap(3);
        assert_eq!(runs(r.fx()), vec![ClickAction::Mute]);
        r.engine.reset();
        assert_eq!(r.fx(), vec![Effect::StopStepTimer]);
        r.engine.step_timer_fired();
        assert_eq!(r.fx(), vec![]);
    }

    #[test]
    fn nothing_happens_with_several_fingers_while_margin_is_off() {
        let mut r = four_finger_rig();
        r.st.enabled = false;
        r.hand_swipe(4, 0.4, 0.0);
        r.hand_tap(4);
        assert_eq!(r.fx(), vec![]);
    }
}
