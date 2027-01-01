//! Settings model. The JSON written here is the same format the C# app uses
//! (`%APPDATA%\Margin\settings.json`: camelCase keys, string enums), so both apps share one file.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;

/// What a user can assign: the eight touchpad regions, and gestures with several fingers.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Section {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    TwoAcross,
    TwoTap,
    ThreeAcross,
    ThreeUpDown,
    ThreeTap,
    ThreePinch,
    FourAcross,
    FourUpDown,
    FourTap,
    FourPinch,
    FiveAcross,
    FiveUpDown,
    FiveTap,
    FivePinch,
}

/// What several fingers can do together, in the order of the gesture table's columns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Move {
    Across,
    UpDown,
    /// Taps, and touching without moving.
    Tap,
    Pinch,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::Left,
        Section::Right,
        Section::Top,
        Section::Bottom,
        Section::TopLeft,
        Section::TopRight,
        Section::BottomLeft,
        Section::BottomRight,
    ];

    /// Gestures with two to five fingers anywhere on the touchpad: a row for each number of fingers, a
    /// column for each [`Move`]. Scrolling and zooming with two fingers belong to the system.
    pub const GESTURES: [[Option<Section>; 4]; 4] = {
        use Section::*;
        [
            [Some(TwoAcross), None, Some(TwoTap), None],
            [Some(ThreeAcross), Some(ThreeUpDown), Some(ThreeTap), Some(ThreePinch)],
            [Some(FourAcross), Some(FourUpDown), Some(FourTap), Some(FourPinch)],
            [Some(FiveAcross), Some(FiveUpDown), Some(FiveTap), Some(FivePinch)],
        ]
    };

    pub fn gesture(fingers: usize, what: Move) -> Option<Section> {
        Self::GESTURES.get(fingers.checked_sub(2)?)?[what as usize]
    }

    pub fn gestures() -> impl Iterator<Item = Section> {
        Self::GESTURES.into_iter().flatten().flatten()
    }

    /// How many fingers a gesture takes; 1 for edges and corners.
    pub fn fingers(self) -> usize {
        Self::GESTURES.iter().position(|row| row.contains(&Some(self))).map_or(1, |i| i + 2)
    }

    pub fn is_gesture(self) -> bool {
        self.fingers() > 1
    }

    pub fn is_pinch(self) -> bool {
        matches!(self, Section::ThreePinch | Section::FourPinch | Section::FivePinch)
    }

    /// Sections that run an action once (corners and taps); the others are slid along.
    pub fn is_click(self) -> bool {
        self.is_corner() || matches!(self, Section::TwoTap | Section::ThreeTap | Section::FourTap | Section::FiveTap)
    }

    /// The key used in settings.json.
    pub fn key(self) -> &'static str {
        match self {
            Section::Left => "left",
            Section::Right => "right",
            Section::Top => "top",
            Section::Bottom => "bottom",
            Section::TopLeft => "topLeft",
            Section::TopRight => "topRight",
            Section::BottomLeft => "bottomLeft",
            Section::BottomRight => "bottomRight",
            Section::TwoAcross => "twoFingerLeftRight",
            Section::TwoTap => "twoFingerTap",
            Section::ThreeAcross => "threeFingerLeftRight",
            Section::ThreeUpDown => "threeFingerUpDown",
            Section::ThreeTap => "threeFingerTap",
            Section::ThreePinch => "threeFingerPinch",
            Section::FourAcross => "fourFingerLeftRight",
            Section::FourUpDown => "fourFingerUpDown",
            Section::FourTap => "fourFingerTap",
            Section::FourPinch => "fourFingerPinch",
            Section::FiveAcross => "fiveFingerLeftRight",
            Section::FiveUpDown => "fiveFingerUpDown",
            Section::FiveTap => "fiveFingerTap",
            Section::FivePinch => "fiveFingerPinch",
        }
    }

    pub fn is_corner(self) -> bool {
        matches!(
            self,
            Section::TopLeft | Section::TopRight | Section::BottomLeft | Section::BottomRight
        )
    }

    /// Left and right edges are slid up/down; top and bottom left/right. A pinch counts as up (out) and
    /// down (in).
    pub fn is_vertical(self) -> bool {
        matches!(
            self,
            Section::Left | Section::Right | Section::ThreeUpDown | Section::FourUpDown | Section::FiveUpDown
        ) || self.is_pinch()
    }

    pub fn name(self) -> &'static str {
        match self {
            Section::Left => "Left edge",
            Section::Right => "Right edge",
            Section::Top => "Top edge",
            Section::Bottom => "Bottom edge",
            Section::TopLeft => "Top-left corner",
            Section::TopRight => "Top-right corner",
            Section::BottomLeft => "Bottom-left corner",
            Section::BottomRight => "Bottom-right corner",
            Section::TwoAcross => "Two-finger swipe left / right",
            Section::TwoTap => "Two-finger tap",
            Section::ThreeAcross => "Three-finger swipe left / right",
            Section::ThreeUpDown => "Three-finger swipe up / down",
            Section::ThreeTap => "Three-finger tap",
            Section::ThreePinch => "Three-finger pinch",
            Section::FourAcross => "Four-finger swipe left / right",
            Section::FourUpDown => "Four-finger swipe up / down",
            Section::FourTap => "Four-finger tap",
            Section::FourPinch => "Four-finger pinch",
            Section::FiveAcross => "Five-finger swipe left / right",
            Section::FiveUpDown => "Five-finger swipe up / down",
            Section::FiveTap => "Five-finger tap",
            Section::FivePinch => "Five-finger pinch",
        }
    }
}

/// What sliding along an edge controls. The order is the order of the settings drop-down
/// and must match the C# enum so saved files mean the same thing in both apps.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub enum SlideAction {
    #[default]
    Off,
    Volume,
    Brightness,
    Seek,
    Zoom,
    Tabs,
    Tracks,
    Desktops,
    Custom,
    Scroll,
    /// One action per slide or swipe: `clicks[0]` for right / up, `clicks[1]` for left / down.
    Actions,
}

impl SlideAction {
    pub const ALL: [SlideAction; 11] = [
        SlideAction::Off,
        SlideAction::Volume,
        SlideAction::Brightness,
        SlideAction::Seek,
        SlideAction::Zoom,
        SlideAction::Tabs,
        SlideAction::Tracks,
        SlideAction::Desktops,
        SlideAction::Custom,
        SlideAction::Scroll,
        SlideAction::Actions,
    ];
}

/// What clicking a corner, tapping with several fingers or one step of a list does. The order is the
/// order of the settings drop-down.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub enum ClickAction {
    #[default]
    None,
    Mute,
    PlayPause,
    NextTrack,
    PrevTrack,
    Screenshot,
    TaskView,
    ShowDesktop,
    Lock,
    Notifications,
    /// The window in front fills the left half of its screen.
    WindowLeft,
    WindowRight,
    /// Maximizes the window in front, or restores it when it is maximized.
    Maximize,
    Minimize,
    /// Moves the window in front to the next screen.
    NextScreen,
    CloseWindow,
    /// These press the shortcut every common browser has for it, see [`ClickAction::browser_shortcut`].
    NewTab,
    CloseTab,
    ReopenTab,
    NextTab,
    PrevTab,
    PageBack,
    PageForward,
    Reload,
    App,
    Url,
    Keys,
    Command,
    /// Runs [`ClickSpec::steps`] one after another.
    Several,
    /// Only as a step: waits `value` milliseconds, see [`wait_ms`].
    Wait,
}

impl ClickAction {
    pub const ALL: [ClickAction; 30] = [
        ClickAction::None,
        ClickAction::Mute,
        ClickAction::PlayPause,
        ClickAction::NextTrack,
        ClickAction::PrevTrack,
        ClickAction::Screenshot,
        ClickAction::TaskView,
        ClickAction::ShowDesktop,
        ClickAction::Lock,
        ClickAction::Notifications,
        ClickAction::WindowLeft,
        ClickAction::WindowRight,
        ClickAction::Maximize,
        ClickAction::Minimize,
        ClickAction::NextScreen,
        ClickAction::CloseWindow,
        ClickAction::NewTab,
        ClickAction::CloseTab,
        ClickAction::ReopenTab,
        ClickAction::NextTab,
        ClickAction::PrevTab,
        ClickAction::PageBack,
        ClickAction::PageForward,
        ClickAction::Reload,
        ClickAction::App,
        ClickAction::Url,
        ClickAction::Keys,
        ClickAction::Command,
        ClickAction::Several,
        ClickAction::Wait,
    ];

    /// What a click, tap or swipe can be set to.
    pub fn choices() -> impl Iterator<Item = ClickAction> {
        Self::ALL.into_iter().filter(|a| *a != ClickAction::Wait)
    }

    /// The shortcut for a browser action; the same in Chrome, Edge, Firefox, Brave, Opera and Vivaldi.
    pub fn browser_shortcut(self) -> Option<&'static str> {
        Some(match self {
            ClickAction::NewTab => "Ctrl+T",
            ClickAction::CloseTab => "Ctrl+W",
            ClickAction::ReopenTab => "Ctrl+Shift+T",
            ClickAction::NextTab => "Ctrl+Tab",
            ClickAction::PrevTab => "Ctrl+Shift+Tab",
            ClickAction::PageBack => "Alt+Left",
            ClickAction::PageForward => "Alt+Right",
            ClickAction::Reload => "Ctrl+R",
            _ => return None,
        })
    }

    /// What one step of a list can be set to.
    pub fn step_choices() -> impl Iterator<Item = ClickAction> {
        Self::ALL.into_iter().filter(|a| !matches!(a, ClickAction::None | ClickAction::Several))
    }
}

/// The most steps a list of actions runs.
pub const MAX_STEPS: usize = 20;
const MAX_WAIT_MS: u32 = 10_000;

/// How long a "Wait" step waits: "500" or "500 ms", at most ten seconds. None when it isn't a number.
pub fn wait_ms(value: Option<&str>) -> Option<u32> {
    let text = value.unwrap_or("").trim();
    let number = text.strip_suffix("ms").unwrap_or(text).trim_end();
    number.parse::<u32>().ok().map(|ms| ms.min(MAX_WAIT_MS))
}

/// How an edge slide begins.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub enum Activation {
    /// Press the edge until the touchpad clicks, then slide while holding.
    Press,
    /// Slide a finger in from the laptop body onto the edge, then along it. No click needed.
    #[default]
    SlideIn,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub enum Speed {
    Slow,
    #[default]
    Medium,
    Fast,
}

/// The keys that can turn gestures on while held.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum HoldKey {
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    LeftShift,
    RightShift,
    LeftWin,
    RightWin,
    CapsLock,
    Menu,
    Insert,
    ScrollLock,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl HoldKey {
    /// In drop-down order.
    pub const ALL: [HoldKey; 24] = {
        use HoldKey::*;
        [
            LeftCtrl, RightCtrl, LeftAlt, RightAlt, LeftShift, RightShift, LeftWin, RightWin, CapsLock, Menu, Insert,
            ScrollLock, F13, F14, F15, F16, F17, F18, F19, F20, F21, F22, F23, F24,
        ]
    };

    pub fn vk(self) -> u16 {
        match self {
            HoldKey::LeftCtrl => 0xA2,
            HoldKey::RightCtrl => 0xA3,
            HoldKey::LeftAlt => 0xA4,
            HoldKey::RightAlt => 0xA5,
            HoldKey::LeftShift => 0xA0,
            HoldKey::RightShift => 0xA1,
            HoldKey::LeftWin => 0x5B,
            HoldKey::RightWin => 0x5C,
            HoldKey::CapsLock => 0x14,
            HoldKey::Menu => 0x5D,
            HoldKey::Insert => 0x2D,
            HoldKey::ScrollLock => 0x91,
            f => 0x7C + (f as u16 - HoldKey::F13 as u16),
        }
    }

    pub fn name(self) -> String {
        match self {
            HoldKey::LeftCtrl => "Left Ctrl".into(),
            HoldKey::RightCtrl => "Right Ctrl".into(),
            HoldKey::LeftAlt => "Left Alt".into(),
            HoldKey::RightAlt => "Right Alt".into(),
            HoldKey::LeftShift => "Left Shift".into(),
            HoldKey::RightShift => "Right Shift".into(),
            HoldKey::LeftWin => "Left Windows".into(),
            HoldKey::RightWin => "Right Windows".into(),
            HoldKey::CapsLock => "Caps Lock".into(),
            HoldKey::Menu => "Menu key".into(),
            HoldKey::Insert => "Insert".into(),
            HoldKey::ScrollLock => "Scroll Lock".into(),
            f => format!("{f:?}"),
        }
    }

    /// Ctrl, Alt, Shift and the Windows keys do nothing by themselves, so apps can go on seeing them until a
    /// gesture starts. The others would type or toggle something, so apps never see them.
    pub fn is_modifier(self) -> bool {
        (self as u16) < HoldKey::CapsLock as u16
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct ClickSpec {
    #[serde(rename = "do")]
    pub action: ClickAction,
    /// App path, URL, key combo ("Ctrl+Shift+Esc"), command line or time, depending on the action.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The actions "Several actions" runs in order. Kept when another action is chosen, so trying one
    /// doesn't lose the list.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ClickSpec>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct SectionSettings {
    /// Used by the four edges.
    pub slide: SlideAction,
    /// Corners: index 0 = single click, 1 = double, 2 = triple. Finger taps: index 0. Edges and swipes
    /// with [`SlideAction::Actions`]: index 0 = right / up, 1 = left / down.
    pub clicks: Vec<ClickSpec>,
    /// Custom keys: shortcut sent per step when sliding right / up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forward: Option<String>,
    /// Custom keys: shortcut sent per step when sliding left / down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<String>,
    /// Custom keys: keep the modifiers both shortcuts share (e.g. Alt) held for the whole slide.
    pub hold_modifiers: bool,
    /// Used by the four corners: pressing and holding the corner.
    #[serde(skip_serializing_if = "ClickSpec::is_unset")]
    pub long_press: ClickSpec,
    /// Whether the touchpad must click to use this section, or a touch is enough. Unset: edges follow
    /// `activation`, corners need a click. See [`Settings::needs_click`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_click: Option<bool>,
    /// Scroll: the other way round, like natural scrolling (finger up scrolls down).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    /// Scroll: keep scrolling after a quick flick, slowing down. Unset means on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub momentum: Option<bool>,
    /// Edges: set when the edge is split in two. The edge's own settings then cover its top half
    /// (left and right edges) or left half (top and bottom edges), and these the other half.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second_half: Option<Box<SectionSettings>>,
    /// Swipes with tracks, desktops or custom keys, and edges and swipes with actions: go on for as long
    /// as the fingers move. Unset, one swipe is one press.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
    /// How far the fingers move for each step, in percent of the touchpad. Unset: follows `speed`. Read
    /// it with [`SectionSettings::step`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_percent: Option<f32>,
}

impl ClickSpec {
    pub const NONE: ClickSpec = ClickSpec { action: ClickAction::None, value: None, steps: Vec::new() };

    pub fn of(action: ClickAction) -> ClickSpec {
        ClickSpec { action, ..Self::NONE }
    }

    pub fn with(action: ClickAction, value: &str) -> ClickSpec {
        ClickSpec { action, value: Some(value.into()), ..Self::NONE }
    }

    /// Chooses an action. A new list starts with what was set before.
    pub fn choose(&mut self, action: ClickAction) {
        if action == ClickAction::Several && self.steps.is_empty() && !self.is_unset() {
            self.steps.push(ClickSpec { steps: Vec::new(), ..self.clone() });
        }
        if action != self.action {
            self.value = None;
        }
        self.action = action;
    }

    pub fn is_unset(&self) -> bool {
        self.action == ClickAction::None
    }
}

/// What a corner's "Open a website" value opens. A bare address such as "youtube.com/watch?v=1" or
/// "example.com:8080" gets "https://" in front; full addresses ("https://...", "mailto:...") and file
/// paths ("C:\notes.txt", "/home/me/page.html") stay as they are.
pub fn web_address(value: &str) -> String {
    let v = value.trim();
    let host = v.split(['/', '\\', '?', '#']).next().unwrap_or("");
    let no_scheme = match host.split_once(':') {
        None => true,
        Some((_, port)) => !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()),
    };
    if host.contains('.') && no_scheme && !v.starts_with(['/', '\\', '.', '~']) {
        format!("https://{v}")
    } else {
        v.to_string()
    }
}

/// How many actions a corner editor shows: 1, 2 and 3 clicks, then press and hold.
pub const CORNER_SLOTS: usize = 4;
pub const LONG_PRESS_SLOT: usize = 3;

impl SectionSettings {
    const EMPTY: SectionSettings = SectionSettings {
        slide: SlideAction::Off,
        clicks: Vec::new(),
        forward: None,
        back: None,
        hold_modifiers: false,
        long_press: ClickSpec::NONE,
        needs_click: None,
        reverse: false,
        momentum: None,
        second_half: None,
        repeat: false,
        step_percent: None,
    };

    /// The distance per step chosen for this section, as a fraction of the touchpad.
    pub fn step(&self) -> Option<f32> {
        self.step_percent.map(|p| p.clamp(1.0, 50.0) / 100.0)
    }


    /// The settings of one half of an edge: the edge's own for the first half, or the second half's
    /// when the edge is split. An edge that isn't split uses its own settings for both.
    pub fn half(&self, second: bool) -> &SectionSettings {
        match (&self.second_half, second) {
            (Some(h), true) => h,
            _ => self,
        }
    }

    /// The same, for editing.
    pub fn half_mut(&mut self, second: bool) -> &mut SectionSettings {
        if second && self.second_half.is_some() {
            self.second_half.as_mut().expect("checked above")
        } else {
            self
        }
    }

    /// Splits the edge in two (both halves start as they are now) or joins it again (the first half's
    /// settings stay).
    pub fn set_split(&mut self, split: bool) {
        if !split {
            self.second_half = None;
        } else if self.second_half.is_none() {
            self.second_half = Some(Box::new(SectionSettings {
                slide: self.slide,
                forward: self.forward.clone(),
                back: self.back.clone(),
                hold_modifiers: self.hold_modifiers,
                reverse: self.reverse,
                momentum: self.momentum,
                clicks: self.clicks.clone(),
                ..Self::EMPTY
            }));
        }
    }

    /// A corner action by editor slot: 0-2 are 1-3 clicks, [`LONG_PRESS_SLOT`] is press and hold.
    pub fn corner_slot(&self, slot: usize) -> ClickSpec {
        if slot == LONG_PRESS_SLOT {
            self.long_press.clone()
        } else {
            self.clicks.get(slot).cloned().unwrap_or_default()
        }
    }

    /// The same, for editing; missing click slots are created.
    pub fn corner_slot_mut(&mut self, slot: usize) -> &mut ClickSpec {
        if slot == LONG_PRESS_SLOT {
            return &mut self.long_press;
        }
        while self.clicks.len() <= slot {
            self.clicks.push(ClickSpec::default());
        }
        &mut self.clicks[slot]
    }

    /// Every corner action that is set, clicks first.
    pub fn corner_actions(&self) -> impl Iterator<Item = &ClickSpec> {
        self.clicks.iter().chain(std::iter::once(&self.long_press)).filter(|c| !c.is_unset())
    }

    fn slide(action: SlideAction) -> Self {
        SectionSettings { slide: action, ..Self::EMPTY }
    }

    fn clicks(list: &[ClickAction]) -> Self {
        SectionSettings {
            clicks: list
                .iter()
                .map(|&a| ClickSpec::of(a))
                .collect(),
            ..Self::EMPTY
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub enabled: bool,
    pub activation: Activation,
    pub speed: Speed,
    /// Depth of the edge strips, as a fraction of the touchpad.
    pub edge_depth: f64,
    /// Side of each corner square.
    pub corner_size: f64,
    /// Slide-in mode: a finger must first appear this close to the edge.
    pub entry_strip: f64,
    pub sections: IndexMap<String, SectionSettings>,
    /// Windows: Margin turns itself off while a full-screen app or game is in front.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off_in_fullscreen: bool,
    /// Windows: gestures only start while this key is held.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold_key: Option<HoldKey>,
    /// How long to press or touch for a press and hold, in milliseconds. Read it with [`Settings::hold_ms`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold_ms: Option<u32>,
    /// Windows: don't show Margin's on-screen display for brightness and seeking.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_popup: bool,
    /// Per-app sections that replace the ones above while that app is in front (Windows).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<AppProfile>,
}

/// Sections that apply while one app is the window in front. Sections it doesn't list follow the
/// settings for all apps.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct AppProfile {
    /// The program's name without folder or ".exe", e.g. "vlc" or "chrome".
    pub app: String,
    pub sections: IndexMap<String, SectionSettings>,
}

/// The name a profile is matched by: "C:\Apps\VLC.exe" and "vlc" both give "vlc".
pub fn app_name(exe_or_path: &str) -> String {
    let trimmed = exe_or_path.trim().trim_matches('"');
    let file = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let stem = match file.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("exe") => stem,
        _ => file,
    };
    stem.to_lowercase()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            activation: Activation::SlideIn,
            speed: Speed::Medium,
            edge_depth: 0.10,
            corner_size: 0.15,
            entry_strip: 0.04,
            sections: defaults(),
            off_in_fullscreen: false,
            hold_key: None,
            hold_ms: None,
            hide_popup: false,
            apps: Vec::new(),
        }
    }
}

fn defaults() -> IndexMap<String, SectionSettings> {
    use ClickAction as C;
    let mut m = IndexMap::new();
    m.insert(Section::Left.key().into(), SectionSettings::slide(SlideAction::Volume));
    m.insert(Section::Right.key().into(), SectionSettings::slide(SlideAction::Brightness));
    m.insert(Section::Top.key().into(), SectionSettings::slide(SlideAction::Tabs));
    m.insert(Section::Bottom.key().into(), SectionSettings::slide(SlideAction::Desktops));
    m.insert(Section::TopLeft.key().into(), SectionSettings::clicks(&[C::ShowDesktop]));
    m.insert(
        Section::TopRight.key().into(),
        SectionSettings::clicks(&[C::TaskView, C::Notifications]),
    );
    m.insert(Section::BottomLeft.key().into(), SectionSettings::clicks(&[C::Lock]));
    m.insert(
        Section::BottomRight.key().into(),
        SectionSettings::clicks(&[C::PlayPause, C::NextTrack, C::PrevTrack]),
    );
    m
}

impl Settings {
    /// Settings of one section (an unassigned default when the file doesn't list it).
    pub fn section(&self, s: Section) -> &SectionSettings {
        static EMPTY: OnceLock<SectionSettings> = OnceLock::new();
        self.sections
            .get(s.key())
            .unwrap_or_else(|| EMPTY.get_or_init(|| SectionSettings::EMPTY))
    }

    /// The time for a press and hold. A tap may take up to 400 ms, so it can't be shorter than that.
    pub fn hold_ms(&self) -> u32 {
        self.hold_ms.unwrap_or(500).clamp(400, 3000)
    }

    /// Mutable access, creating the section when missing.
    pub fn section_mut(&mut self, s: Section) -> &mut SectionSettings {
        self.sections.entry(s.key().to_string()).or_default()
    }

    /// Whether this section needs the touchpad to click. Edges: slide while pressing, or slide in
    /// from the laptop body with no click. Corners: press until it clicks, or just tap.
    pub fn needs_click(&self, s: Section) -> bool {
        self.section(s).needs_click.unwrap_or(if s.is_corner() { true } else { self.activation == Activation::Press })
    }

    /// `Some(true)` / `Some(false)` when every section (in every app profile too) needs a click / is
    /// used by touch, `None` when they differ.
    pub fn all_need_click(&self) -> Option<bool> {
        let mut values = Section::ALL.iter().map(|&s| self.needs_click(s)).chain(
            self.apps.iter().flat_map(|p| {
                Section::ALL
                    .iter()
                    .filter(|s| p.sections.contains_key(s.key()))
                    .map(|&s| self.for_app(Some(&p.app)).needs_click(s))
                    .collect::<Vec<_>>()
            }),
        );
        let first = values.next()?;
        values.all(|v| v == first).then_some(first)
    }

    /// Makes every section, in every app profile too, need a click or work by touch.
    pub fn set_all_need_click(&mut self, click: bool) {
        self.activation = if click { Activation::Press } else { Activation::SlideIn };
        // Edges follow `activation`; corners need a click unless told otherwise.
        let value = |s: Section| if s.is_corner() && !click { Some(false) } else { None };
        for s in Section::ALL {
            self.section_mut(s).needs_click = value(s);
        }
        for p in &mut self.apps {
            for s in Section::ALL {
                if let Some(v) = p.sections.get_mut(s.key()) {
                    v.needs_click = value(s);
                }
            }
        }
    }

    pub fn profile(&self, app: &str) -> Option<&AppProfile> {
        let name = app_name(app);
        self.apps.iter().find(|p| app_name(&p.app) == name)
    }

    pub fn profile_mut(&mut self, app: &str) -> Option<&mut AppProfile> {
        let name = app_name(app);
        self.apps.iter_mut().find(|p| app_name(&p.app) == name)
    }

    /// The settings in effect while `app` is in front: its profile's sections over the ones for all
    /// apps. `None`, or an app without a profile, gives the settings for all apps.
    pub fn for_app(&self, app: Option<&str>) -> Settings {
        let mut out = Settings { apps: Vec::new(), ..self.clone() };
        if let Some(profile) = app.and_then(|a| self.profile(a)) {
            for (key, v) in &profile.sections {
                out.sections.insert(key.clone(), v.clone());
            }
        }
        out
    }

    /// Whether `app`'s profile has its own settings for this section.
    pub fn overrides(&self, app: &str, s: Section) -> bool {
        self.profile(app).is_some_and(|p| p.sections.contains_key(s.key()))
    }

    /// The section to edit: the profile's own copy when `app` has one, else the one for all apps.
    pub fn section_for_edit(&mut self, s: Section, app: Option<&str>) -> &mut SectionSettings {
        let name = app.map(app_name);
        let Some(i) = name.and_then(|n| self.apps.iter().position(|p| app_name(&p.app) == n)) else {
            return self.section_mut(s);
        };
        let global = self.section(s).clone();
        self.apps[i].sections.entry(s.key().to_string()).or_insert(global)
    }

    /// Gives `app` its own copy of a section (`true`), or makes it follow all apps again (`false`).
    pub fn set_override(&mut self, app: &str, s: Section, own: bool) {
        let global = self.section(s).clone();
        if let Some(p) = self.profile_mut(app) {
            if own {
                p.sections.entry(s.key().to_string()).or_insert(global);
            } else {
                p.sections.shift_remove(s.key());
            }
        }
    }

    /// Every program, command and website these settings can open, for a look before importing them.
    #[cfg_attr(not(windows), allow(dead_code))] // on Linux the settings page makes this list
    pub fn opens(&self) -> Vec<String> {
        fn add(v: &SectionSettings, out: &mut Vec<String>) {
            for spec in v.clicks.iter().chain(std::iter::once(&v.long_press)).flat_map(|c| std::iter::once(c).chain(&c.steps)) {
                if let (ClickAction::App | ClickAction::Command | ClickAction::Url, Some(value)) = (spec.action, &spec.value) {
                    if !value.trim().is_empty() && !out.contains(value) {
                        out.push(value.clone());
                    }
                }
            }
            if let Some(half) = &v.second_half {
                add(half, out);
            }
        }
        let mut out = Vec::new();
        self.sections.values().chain(self.apps.iter().flat_map(|p| p.sections.values())).for_each(|v| add(v, &mut out));
        out
    }

    /// Clamps values and makes sure every section exists. Call after loading or editing raw JSON.
    pub fn normalize(&mut self) {
        self.edge_depth = self.edge_depth.clamp(0.05, 0.25);
        self.corner_size = self.corner_size.clamp(0.08, 0.30);
        self.entry_strip = self.entry_strip.clamp(0.01, 0.10);
        fn tidy_actions(v: &mut SectionSettings) {
            v.clicks.truncate(3);
            for spec in v.clicks.iter_mut().chain(std::iter::once(&mut v.long_press)) {
                // a list can't hold another list
                spec.steps.retain(|s| !matches!(s.action, ClickAction::None | ClickAction::Several));
                spec.steps.truncate(MAX_STEPS);
                spec.steps.iter_mut().for_each(|s| s.steps.clear());
            }
        }
        fn tidy(v: &mut SectionSettings, whole: bool) {
            tidy_actions(v);
            if let Some(h) = &mut v.second_half {
                tidy_actions(h);
            }
            if whole {
                v.second_half = None; // only edges split
            } else if let Some(h) = &mut v.second_half {
                h.second_half = None; // a half doesn't split again
            }
        }
        for s in Section::ALL {
            tidy(self.section_mut(s), s.is_corner());
        }
        for s in Section::gestures() {
            if let Some(v) = self.sections.get_mut(s.key()) {
                tidy(v, true);
            }
        }
        for p in &mut self.apps {
            for s in Section::ALL.into_iter().chain(Section::gestures()) {
                if let Some(v) = p.sections.get_mut(s.key()) {
                    tidy(v, s.is_corner() || s.is_gesture());
                }
            }
        }
        // a profile without a name could never match an app
        self.apps.retain(|p| !app_name(&p.app).is_empty());
    }
}

// ---------------------------------------------------------------- storage

/// Windows: `%APPDATA%\Margin`. Elsewhere: `$XDG_CONFIG_HOME/margin` (default `~/.config/margin`).
pub fn directory() -> PathBuf {
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("Margin")
    }
    #[cfg(not(windows))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("margin")
    }
}

pub fn file_path() -> PathBuf {
    directory().join("settings.json")
}

pub fn exists() -> bool {
    file_path().exists()
}

pub fn load() -> Settings {
    match read() {
        Ok(Some(settings)) => settings,
        Ok(None) => {
            let mut settings = Settings::default();
            settings.normalize();
            settings
        }
        Err(e) => {
            crate::log::error(format!("{e}; using the defaults until it is fixed"));
            let mut settings = Settings::default();
            settings.normalize();
            settings
        }
    }
}

/// Reads settings.json: `Ok(None)` when there is no file yet. When the file can't be parsed, a copy is
/// kept next to it as `settings.json.broken`, so a later save can't lose what the user wrote.
pub fn read() -> Result<Option<Settings>, String> {
    read_from(&file_path())
}

fn read_from(path: &std::path::Path) -> Result<Option<Settings>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("could not read {}: {e}", path.display())),
    };
    match parse(&text) {
        Ok(mut settings) => {
            settings.normalize();
            Ok(Some(settings))
        }
        Err(e) => {
            let copy = broken_copy_path(path);
            let kept = match std::fs::write(&copy, &text) {
                Ok(()) => format!(" (a copy is kept as {})", copy.display()),
                Err(_) => String::new(),
            };
            Err(format!("{} has an error: {e}{kept}", path.display()))
        }
    }
}

fn broken_copy_path(path: &std::path::Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".broken");
    path.with_file_name(name)
}

/// When settings.json last changed, in milliseconds since 1970; 0 if it doesn't exist.
pub fn modified_ms() -> u64 {
    std::fs::metadata(file_path())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

/// Reads settings someone exported. Whether Margin is on stays as it is now.
pub fn import(text: &str, current: &Settings) -> Result<Settings, String> {
    let value: serde_json::Value =
        serde_json::from_str(&strip_jsonc(text.trim_start_matches('\u{feff}'))).map_err(|e| format!("The file has an error: {e}"))?;
    if !value.get("sections").is_some_and(|s| s.is_object()) {
        return Err("This isn't a file with Margin settings.".into());
    }
    let mut new = parse(text).map_err(|e| format!("Margin can't read these settings: {e}"))?;
    new.normalize();
    new.enabled = current.enabled;
    Ok(new)
}

/// Where the settings from before an import are kept.
pub fn before_import_path() -> PathBuf {
    directory().join("settings.before-import.json")
}

/// Writes the settings to any file: an export, or the copy kept before an import.
pub fn write_to(settings: &Settings, path: &std::path::Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?)
}

/// Saves the settings, reporting any error to the caller.
pub fn try_save(settings: &Settings) -> std::io::Result<()> {
    std::fs::create_dir_all(directory())?;
    let path = file_path();
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

/// Saves the settings; a failure is logged, not fatal.
pub fn save(settings: &Settings) {
    if let Err(e) = try_save(settings) {
        crate::log::error(format!("could not save settings: {e}"));
    }
}

/// Parses settings text. Like the C# app this accepts `//` and `/* */` comments and trailing commas.
pub fn parse(text: &str) -> Result<Settings, serde_json::Error> {
    serde_json::from_str(&strip_jsonc(text.trim_start_matches('\u{feff}')))
}

/// Removes comments and trailing commas from JSON-with-comments, leaving strings untouched.
fn strip_jsonc(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            out.push(c);
            i += 1;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '\\' && i + 1 < chars.len() {
                    out.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c == ',' {
            // a comma directly before } or ] (ignoring whitespace and comments) is a trailing comma
            let mut j = i + 1;
            loop {
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'/') {
                    while j < chars.len() && chars[j] != '\n' {
                        j += 1;
                    }
                } else if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'*') {
                    j += 2;
                    while j + 1 < chars.len() && !(chars[j] == '*' && chars[j + 1] == '/') {
                        j += 1;
                    }
                    j += 2;
                } else {
                    break;
                }
            }
            if !matches!(chars.get(j), Some('}') | Some(']')) {
                out.push(c);
            }
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file exactly as the C# app writes it (the user's real settings with a custom-keys top edge).
    const CSHARP_FILE: &str = r#"{
  "enabled": true,
  "activation": "slideIn",
  "speed": "fast",
  "edgeDepth": 0.13,
  "cornerSize": 0.15,
  "entryStrip": 0.04,
  "sections": {
    "left": { "slide": "volume", "clicks": [], "holdModifiers": false },
    "right": { "slide": "brightness", "clicks": [], "holdModifiers": false },
    "top": {
      "slide": "custom",
      "clicks": [],
      "forward": "Alt+Tab",
      "back": "Alt+Shift+Tab",
      "holdModifiers": true
    },
    "bottom": { "slide": "seek", "clicks": [], "holdModifiers": false },
    "topLeft": { "slide": "off", "clicks": [ { "do": "command" } ], "holdModifiers": false },
    "topRight": {
      "slide": "off",
      "clicks": [ { "do": "lock" }, { "do": "taskView" } ],
      "holdModifiers": false
    },
    "bottomLeft": { "slide": "off", "clicks": [], "holdModifiers": false },
    "bottomRight": { "slide": "off", "clicks": [], "holdModifiers": false }
  }
}"#;

    #[test]
    fn reads_the_csharp_file() {
        let s = parse(CSHARP_FILE).unwrap();
        assert_eq!(s.speed, Speed::Fast);
        assert_eq!(s.activation, Activation::SlideIn);
        assert!((s.edge_depth - 0.13).abs() < 1e-9);
        let top = s.section(Section::Top);
        assert_eq!(top.slide, SlideAction::Custom);
        assert_eq!(top.forward.as_deref(), Some("Alt+Tab"));
        assert_eq!(top.back.as_deref(), Some("Alt+Shift+Tab"));
        assert!(top.hold_modifiers);
        let tr = s.section(Section::TopRight);
        assert_eq!(tr.clicks[0].action, ClickAction::Lock);
        assert_eq!(tr.clicks[1].action, ClickAction::TaskView);
        assert_eq!(s.section(Section::TopLeft).clicks[0].action, ClickAction::Command);
    }

    #[test]
    fn round_trips_and_keeps_json_shape() {
        let s = parse(CSHARP_FILE).unwrap();
        let text = serde_json::to_string_pretty(&s).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["activation"], "slideIn");
        assert_eq!(v["sections"]["top"]["slide"], "custom");
        assert_eq!(v["sections"]["top"]["holdModifiers"], true);
        assert_eq!(v["sections"]["topRight"]["clicks"][1]["do"], "taskView");
        // null values are skipped, like the C# WhenWritingNull option
        assert!(v["sections"]["left"].get("forward").is_none());
        assert!(v["sections"]["topRight"]["clicks"][0].get("value").is_none());
        let again = parse(&text).unwrap();
        assert_eq!(s, again);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s = parse("{}").unwrap();
        assert_eq!(s, Settings::default());
        assert_eq!(s.section(Section::Top).slide, SlideAction::Tabs);
        assert_eq!(s.section(Section::BottomRight).clicks.len(), 3);
    }

    #[test]
    fn accepts_comments_and_trailing_commas() {
        let text = r#"{
            // speed up
            "speed": "slow", /* inline */
            "entryStrip": 0.02,
            "sections": { "top": { "slide": "zoom", }, "right": { "slide": "scroll" } },
        }"#;
        let s = parse(text).unwrap();
        assert_eq!(s.speed, Speed::Slow);
        assert_eq!(s.section(Section::Top).slide, SlideAction::Zoom);
        assert_eq!(s.section(Section::Right).slide, SlideAction::Scroll);
    }

    #[test]
    fn comment_markers_inside_strings_are_kept() {
        let text = r#"{ "sections": { "topLeft": { "clicks": [ { "do": "url", "value": "https://a.b/c,]" } ] } } }"#;
        let s = parse(text).unwrap();
        assert_eq!(
            s.section(Section::TopLeft).clicks[0].value.as_deref(),
            Some("https://a.b/c,]")
        );
    }

    #[test]
    fn normalize_clamps_and_limits_clicks() {
        let mut s = Settings { edge_depth: 9.0, corner_size: 0.0, entry_strip: -1.0, ..Settings::default() };
        s.section_mut(Section::TopLeft).clicks = vec![ClickSpec::default(); 5];
        s.normalize();
        assert_eq!(s.edge_depth, 0.25);
        assert_eq!(s.corner_size, 0.08);
        assert_eq!(s.entry_strip, 0.01);
        assert_eq!(s.section(Section::TopLeft).clicks.len(), 3);
    }

    #[test]
    fn all_lists_every_action_in_drop_down_order() {
        // the slide drop-down's index is the enum index
        for (i, a) in SlideAction::ALL.iter().enumerate() {
            assert_eq!(*a as usize, i);
        }
        for (i, a) in ClickAction::ALL.iter().enumerate() {
            assert_eq!(*a as usize, i);
        }
    }

    #[test]
    fn lists_of_actions_are_saved_and_tidied() {
        let mut st = parse(
            r#"{ "sections": { "fourFingerTap": { "clicks": [ { "do": "several", "steps": [
                { "do": "app", "value": "notepad" }, { "do": "wait", "value": "500" }, { "do": "none" },
                { "do": "several", "steps": [ { "do": "mute" } ] }, { "do": "windowLeft", "steps": [ { "do": "mute" } ] } ] } ] },
              "left": { "slide": "actions", "clicks": [ { "do": "maximize" }, { "do": "minimize" } ] } } }"#,
        )
        .unwrap();
        st.normalize();
        let spec = st.section(Section::FourTap).corner_slot(0);
        assert_eq!(spec.action, ClickAction::Several);
        let expected = [
            ClickSpec::with(ClickAction::App, "notepad"),
            ClickSpec::with(ClickAction::Wait, "500"),
            ClickSpec::of(ClickAction::WindowLeft),
        ];
        assert_eq!(spec.steps, expected, "no empty steps and no lists in a list");
        let again = parse(&serde_json::to_string(&st).unwrap()).unwrap();
        assert_eq!(again, st);
        assert!(!serde_json::to_string(&Settings::default()).unwrap().contains("steps"), "left out when unused");
        // splitting an edge gives both halves its actions
        let left = st.section_mut(Section::Left);
        left.set_split(true);
        assert_eq!(left.half(true).corner_slot(1).action, ClickAction::Minimize);
    }

    #[test]
    fn a_new_list_starts_with_the_action_before_it_and_survives_trying_another() {
        let mut spec = ClickSpec::with(ClickAction::App, "notepad");
        spec.choose(ClickAction::Several);
        assert_eq!(spec.steps, [ClickSpec::with(ClickAction::App, "notepad")]);
        assert_eq!(spec.value, None);
        spec.choose(ClickAction::Mute);
        spec.choose(ClickAction::Several);
        assert_eq!(spec.steps, [ClickSpec::with(ClickAction::App, "notepad")]);
        let mut empty = ClickSpec::NONE;
        empty.choose(ClickAction::Several);
        assert_eq!(empty.steps, []);
    }

    #[test]
    fn importing_checks_the_file_and_shows_what_it_can_open() {
        let mut mine = Settings { enabled: false, ..Settings::default() };
        mine.normalize();
        assert!(import("{ \"name\": \"package\" }", &mine).is_err(), "some other JSON file");
        assert!(import("not json", &mine).is_err());
        assert!(import(r#"{ "sections": { "left": { "slide": "teleport" } } }"#, &mine).is_err(), "from a newer Margin");
        let new = import(
            r#"{ // shared by a friend
                "enabled": true, "speed": "fast",
                "sections": {
                    "topLeft": { "clicks": [ { "do": "several", "steps": [ { "do": "command", "value": "calc" }, { "do": "keys", "value": "Ctrl+V" } ] } ],
                                 "longPress": { "do": "app", "value": "notepad" } },
                    "left": { "slide": "actions", "secondHalf": { "slide": "actions", "clicks": [ { "do": "url", "value": "example.com" } ] } }
                },
                "apps": [ { "app": "vlc", "sections": { "threeFingerTap": { "clicks": [ { "do": "command", "value": "shutdown /s" }, { "do": "command", "value": "calc" } ] } } } ] }"#,
            &mine,
        )
        .unwrap();
        assert!(!new.enabled, "Margin stays off");
        assert_eq!(new.speed, Speed::Fast);
        assert_eq!(new.opens(), ["calc", "notepad", "example.com", "shutdown /s"]);
        assert_eq!(import(&serde_json::to_string(&new).unwrap(), &mine).unwrap(), new, "an export imports again");
        assert!(Settings::default().opens().is_empty());
    }

    #[test]
    fn waits_are_milliseconds() {
        assert_eq!(wait_ms(Some("500")), Some(500));
        assert_eq!(wait_ms(Some(" 250 ms ")), Some(250));
        assert_eq!(wait_ms(Some("999999")), Some(10_000));
        assert_eq!(wait_ms(Some("soon")), None);
        assert_eq!(wait_ms(Some("-5")), None);
        assert_eq!(wait_ms(None), None);
    }

    #[test]
    fn needs_click_defaults_follow_activation_for_edges_and_click_for_corners() {
        let mut st = Settings::default(); // slideIn
        assert!(!st.needs_click(Section::Left));
        assert!(st.needs_click(Section::TopLeft));
        st.activation = Activation::Press;
        assert!(st.needs_click(Section::Left));
        st.section_mut(Section::TopLeft).needs_click = Some(false);
        assert!(!st.needs_click(Section::TopLeft));
        let text = serde_json::to_string(&st).unwrap();
        assert_eq!(text.matches("needsClick").count(), 1, "only the corner that was set");
        assert!(!parse(&text).unwrap().needs_click(Section::TopLeft));
    }

    #[test]
    fn set_all_need_click_reaches_every_section_and_profile() {
        let mut st = Settings::default();
        assert_eq!(st.all_need_click(), None, "default: edges by touch, corners by click");
        st.apps.push(AppProfile { app: "vlc".into(), ..Default::default() });
        st.set_override("vlc", Section::TopLeft, true);
        st.set_all_need_click(false);
        assert_eq!(st.all_need_click(), Some(false));
        assert!(!st.for_app(Some("vlc")).needs_click(Section::TopLeft));
        st.section_for_edit(Section::Top, None).needs_click = Some(true);
        assert_eq!(st.all_need_click(), None);
        st.set_all_need_click(true);
        assert_eq!(st.all_need_click(), Some(true));
        assert_eq!(st.activation, Activation::Press);
        assert!(st.sections.values().all(|v| v.needs_click.is_none()), "nothing left to write");
    }

    #[test]
    fn scroll_options_are_left_out_until_changed() {
        let mut st = Settings::default();
        let text = serde_json::to_string(&st).unwrap();
        assert!(!text.contains("reverse") && !text.contains("momentum"));
        let v = st.section_mut(Section::Right);
        v.reverse = true;
        v.momentum = Some(false);
        let back = parse(&serde_json::to_string(&st).unwrap()).unwrap();
        assert!(back.section(Section::Right).reverse);
        assert_eq!(back.section(Section::Right).momentum, Some(false));
    }

    #[test]
    fn a_split_edge_round_trips_and_starts_as_a_copy() {
        let mut st = Settings::default();
        assert!(!serde_json::to_string(&st).unwrap().contains("secondHalf"), "not split: not written");
        let left = st.section_mut(Section::Left);
        left.set_split(true);
        assert_eq!(left.half(true).slide, SlideAction::Volume, "the new half starts like the edge");
        left.half_mut(true).slide = SlideAction::Brightness;
        assert_eq!(left.half(false).slide, SlideAction::Volume);
        let text = serde_json::to_string_pretty(&st).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["sections"]["left"]["secondHalf"]["slide"], "brightness");
        let back = parse(&text).unwrap();
        assert_eq!(back.section(Section::Left).half(true).slide, SlideAction::Brightness);
        let right = st.section_mut(Section::Right);
        assert_eq!(right.half(true).slide, SlideAction::Brightness, "not split: both halves are the edge");
        right.half_mut(true).slide = SlideAction::Zoom;
        assert_eq!(right.slide, SlideAction::Zoom);
        st.section_mut(Section::Left).set_split(false);
        assert_eq!(st.section(Section::Left).half(true).slide, SlideAction::Volume);
    }

    #[test]
    fn normalize_drops_splits_that_mean_nothing() {
        let text = r#"{ "sections": {
            "topLeft": { "clicks": [ { "do": "lock" } ], "secondHalf": { "slide": "zoom" } },
            "top": { "slide": "zoom", "secondHalf": { "slide": "seek", "secondHalf": { "slide": "volume" } } } } }"#;
        let st = parse(text).map(|mut s| { s.normalize(); s }).unwrap();
        assert!(st.section(Section::TopLeft).second_half.is_none());
        let top = st.section(Section::Top).second_half.as_ref().unwrap();
        assert_eq!(top.slide, SlideAction::Seek);
        assert!(top.second_half.is_none());
    }

    #[test]
    fn web_addresses_get_https_and_paths_stay() {
        for (typed, opened) in [
            ("youtube.com", "https://youtube.com"),
            ("youtube.com/watch?v=1", "https://youtube.com/watch?v=1"),
            ("example.com:8080/x", "https://example.com:8080/x"),
            (" https://example.com ", "https://example.com"),
            ("mailto:me@example.com", "mailto:me@example.com"),
            ("ms-settings:display", "ms-settings:display"),
            ("C:\\notes\\a.txt", "C:\\notes\\a.txt"),
            ("C:/notes/a.txt", "C:/notes/a.txt"),
            ("/home/me/page.html", "/home/me/page.html"),
            ("./page.html", "./page.html"),
            ("localhost:3000", "localhost:3000"),
        ] {
            assert_eq!(web_address(typed), opened, "{typed}");
        }
    }

    #[test]
    fn off_in_fullscreen_is_left_out_until_set() {
        let mut st = Settings::default();
        assert!(!serde_json::to_string(&st).unwrap().contains("offInFullscreen"));
        st.off_in_fullscreen = true;
        let text = serde_json::to_string(&st).unwrap();
        assert!(text.contains("\"offInFullscreen\":true"));
        assert!(parse(&text).unwrap().off_in_fullscreen);
    }

    #[test]
    fn browser_actions_have_shortcuts_margin_can_press() {
        let all: Vec<&str> = ClickAction::ALL.iter().filter_map(|a| a.browser_shortcut()).collect();
        assert_eq!(all.len(), 8);
        assert!(all.iter().all(|s| crate::keys::parse_shortcut(s).is_some()));
        assert_eq!(serde_json::to_string(&ClickAction::PageBack).unwrap(), "\"pageBack\"");
    }

    #[test]
    fn hold_time_is_left_out_until_set_and_stays_sensible() {
        let mut st = Settings::default();
        assert!(!serde_json::to_string(&st).unwrap().contains("holdMs"));
        assert_eq!(st.hold_ms(), 500);
        st.hold_ms = Some(750);
        assert!(serde_json::to_string(&st).unwrap().contains("\"holdMs\":750"));
        assert_eq!(parse(r#"{ "holdMs": 1 }"#).unwrap().hold_ms(), 400);
        assert_eq!(parse(r#"{ "holdMs": 99999 }"#).unwrap().hold_ms(), 3000);
    }

    #[test]
    fn hold_key_is_left_out_until_set() {
        let mut st = Settings::default();
        assert!(!serde_json::to_string(&st).unwrap().contains("holdKey"));
        st.hold_key = Some(HoldKey::RightCtrl);
        let text = serde_json::to_string(&st).unwrap();
        assert!(text.contains("\"holdKey\":\"rightCtrl\""));
        assert_eq!(parse(&text).unwrap().hold_key, Some(HoldKey::RightCtrl));
        assert_eq!(parse(r#"{ "holdKey": "f13" }"#).unwrap().hold_key, Some(HoldKey::F13));
        assert_eq!(parse(r#"{ "holdKey": null }"#).unwrap().hold_key, None);
    }

    #[test]
    fn hold_keys_have_their_windows_codes_and_names() {
        let list: Vec<_> = HoldKey::ALL.iter().map(|k| (k.vk(), k.name())).collect();
        assert_eq!(list[..2], [(0xA2, "Left Ctrl".into()), (0xA3, "Right Ctrl".into())]);
        assert_eq!((list[12].clone(), list[23].clone()), ((0x7C, "F13".into()), (0x87, "F24".into())));
        let codes: std::collections::HashSet<_> = list.iter().map(|k| k.0).collect();
        assert_eq!(codes.len(), HoldKey::ALL.len(), "each key once");
        assert_eq!(HoldKey::ALL.iter().filter(|k| k.is_modifier()).count(), 8);
        assert!(HoldKey::RightWin.is_modifier() && !HoldKey::CapsLock.is_modifier());
    }

    #[test]
    fn long_press_is_read_written_and_left_out_when_unset() {
        let mut st = Settings::default();
        assert!(!serde_json::to_string(&st).unwrap().contains("longPress"), "unset: not written");
        st.section_mut(Section::BottomLeft).long_press = ClickSpec::with(ClickAction::Url, "example.com");
        let text = serde_json::to_string_pretty(&st).unwrap();
        assert!(text.contains("\"longPress\""));
        let back = parse(&text).unwrap();
        assert_eq!(back.section(Section::BottomLeft).long_press.action, ClickAction::Url);
        assert_eq!(back.section(Section::BottomLeft).long_press.value.as_deref(), Some("example.com"));
    }

    #[test]
    fn corner_slots_map_clicks_and_long_press() {
        let mut v = SectionSettings::default();
        v.corner_slot_mut(2).action = ClickAction::Mute; // grows the click list
        v.corner_slot_mut(LONG_PRESS_SLOT).action = ClickAction::Lock;
        assert_eq!(v.clicks.len(), 3);
        assert_eq!(v.corner_slot(2).action, ClickAction::Mute);
        assert_eq!(v.corner_slot(LONG_PRESS_SLOT).action, ClickAction::Lock);
        let set: Vec<_> = v.corner_actions().map(|c| c.action).collect();
        assert_eq!(set, vec![ClickAction::Mute, ClickAction::Lock]);
    }

    #[test]
    fn app_names_ignore_folder_extension_and_case() {
        assert_eq!(app_name(r"C:\Program Files\VideoLAN\VLC\VLC.EXE"), "vlc");
        assert_eq!(app_name("\"C:/Apps/chrome.exe\""), "chrome");
        assert_eq!(app_name("Notepad"), "notepad");
        assert_eq!(app_name("my.app.exe"), "my.app");
    }

    fn with_vlc_profile() -> Settings {
        let mut st = Settings::default();
        st.apps.push(AppProfile { app: "VLC".into(), sections: IndexMap::new() });
        st.set_override("vlc", Section::Bottom, true);
        st.section_for_edit(Section::Bottom, Some("vlc")).slide = SlideAction::Seek;
        st
    }

    #[test]
    fn a_profile_replaces_only_its_own_sections() {
        let st = with_vlc_profile();
        let vlc = st.for_app(Some("vlc.exe"));
        assert_eq!(vlc.section(Section::Bottom).slide, SlideAction::Seek);
        assert_eq!(vlc.section(Section::Left).slide, SlideAction::Volume, "not in the profile: follows all apps");
        assert!(vlc.apps.is_empty(), "the result is flat");
        assert_eq!(st.for_app(Some("chrome")).section(Section::Bottom).slide, SlideAction::Desktops);
        assert_eq!(st.for_app(None).section(Section::Bottom).slide, SlideAction::Desktops);
        assert_eq!(st.section(Section::Bottom).slide, SlideAction::Desktops, "editing the profile left all apps alone");
    }

    #[test]
    fn editing_without_a_profile_changes_all_apps() {
        let mut st = with_vlc_profile();
        st.section_for_edit(Section::Left, Some("chrome")).slide = SlideAction::Zoom; // no chrome profile
        assert_eq!(st.section(Section::Left).slide, SlideAction::Zoom);
        st.section_for_edit(Section::Left, None).slide = SlideAction::Tracks;
        assert_eq!(st.section(Section::Left).slide, SlideAction::Tracks);
    }

    #[test]
    fn an_override_starts_as_a_copy_and_can_be_dropped() {
        let mut st = with_vlc_profile();
        assert!(!st.overrides("vlc", Section::TopLeft));
        st.set_override("vlc", Section::TopLeft, true);
        assert!(st.overrides("vlc", Section::TopLeft));
        assert_eq!(st.profile("vlc").unwrap().sections["topLeft"], *st.section(Section::TopLeft));
        st.set_override("vlc", Section::Bottom, false);
        assert_eq!(st.for_app(Some("vlc")).section(Section::Bottom).slide, SlideAction::Desktops);
    }

    #[test]
    fn profiles_round_trip_and_are_left_out_when_there_are_none() {
        assert!(!serde_json::to_string(&Settings::default()).unwrap().contains("\"apps\""));
        let st = with_vlc_profile();
        let back = parse(&serde_json::to_string_pretty(&st).unwrap()).unwrap();
        assert_eq!(back, st);
        let mut nameless = st.clone();
        nameless.apps.push(AppProfile { app: "  ".into(), sections: IndexMap::new() });
        nameless.normalize();
        assert_eq!(nameless.apps.len(), 1, "a profile without a name is dropped");
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("margin-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_missing_file_is_not_an_error() {
        let dir = temp_dir("missing");
        assert!(matches!(read_from(&dir.join("settings.json")), Ok(None)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_distance_and_hidden_popup_are_left_out_until_set() {
        let mut st = Settings::default();
        let json = serde_json::to_string(&st).unwrap();
        assert!(!json.contains("stepPercent") && !json.contains("hidePopup"));
        assert_eq!(st.section(Section::Left).step(), None);
        st.hide_popup = true;
        st.section_mut(Section::Left).step_percent = Some(10.0);
        assert_eq!(parse(&serde_json::to_string(&st).unwrap()).unwrap(), st);
        for (text, step) in [("2.5", 0.025), ("10", 0.1), ("0", 0.01), ("900", 0.5)] {
            let st = parse(&format!(r#"{{ "sections": {{ "left": {{ "stepPercent": {text} }} }} }}"#)).unwrap();
            assert_eq!(st.section(Section::Left).step(), Some(step));
        }
    }

    #[test]
    fn finger_gestures_are_saved_only_when_set() {
        let mut st = Settings::default();
        st.normalize();
        assert!(!serde_json::to_string(&st).unwrap().contains("Finger"), "an untouched file stays as it was");
        let v = st.section_mut(Section::gesture(4, Move::Across).unwrap());
        v.slide = SlideAction::Custom;
        v.repeat = true;
        *st.section_mut(Section::FourTap).corner_slot_mut(0) = ClickSpec::with(ClickAction::Keys, "Ctrl+W");
        let json = serde_json::to_string(&st).unwrap();
        assert!(json.contains("\"fourFingerLeftRight\"") && json.contains("\"repeat\":true"), "{json}");
        let mut back = parse(&json).unwrap();
        back.normalize();
        assert_eq!(back, st);
        assert_eq!((Section::gesture(1, Move::Tap), Section::gesture(6, Move::Tap)), (None, None));
        assert_eq!((Section::gesture(2, Move::UpDown), Section::gesture(2, Move::Pinch)), (None, None), "scroll and zoom");
        assert_eq!(Section::gesture(5, Move::UpDown), Some(Section::FiveUpDown));
        for s in Section::gestures() {
            assert!(s.is_gesture() && s.key().starts_with(["two", "three", "four", "five"][s.fingers() - 2]));
        }
        assert_eq!(Section::TopLeft.fingers(), 1);
    }

    #[test]
    fn a_broken_file_is_reported_and_kept() {
        let dir = temp_dir("broken");
        let path = dir.join("settings.json");
        let text = "{ \"enabled\": true, \"speed\": \"medium\" \"oops\" }";
        std::fs::write(&path, text).unwrap();
        let err = read_from(&path).unwrap_err();
        assert!(err.contains("has an error"), "{err}");
        assert_eq!(std::fs::read_to_string(dir.join("settings.json.broken")).unwrap(), text);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "the file itself is left alone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_good_file_is_read_and_normalized() {
        let dir = temp_dir("good");
        let path = dir.join("settings.json");
        std::fs::write(&path, CSHARP_FILE).unwrap();
        let s = read_from(&path).unwrap().unwrap();
        assert_eq!(s.activation, Activation::SlideIn);
        assert!(!dir.join("settings.json.broken").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
