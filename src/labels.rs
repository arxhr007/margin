//! Human-readable names for actions, used by the settings window and the touchpad map.

use crate::settings::{wait_ms, ClickAction, ClickSpec, SlideAction};

pub fn slide_long(a: SlideAction) -> &'static str {
    match a {
        SlideAction::Off => "Nothing (normal touchpad)",
        SlideAction::Volume => "Volume",
        SlideAction::Brightness => "Screen brightness",
        SlideAction::Seek => "Seek video / audio",
        SlideAction::Scroll => "Scroll (like a scroll bar)",
        SlideAction::Zoom => "Zoom in / out",
        SlideAction::Tabs => "Switch tabs (Alt+Tab)",
        SlideAction::Tracks => "Previous / next track",
        SlideAction::Desktops => "Switch virtual desktops",
        SlideAction::Custom => "Custom keys\u{2026}",
        SlideAction::Actions => "A different action each way\u{2026}",
    }
}

pub fn slide_short(a: SlideAction) -> &'static str {
    match a {
        SlideAction::Off => "",
        SlideAction::Volume => "Volume",
        SlideAction::Brightness => "Brightness",
        SlideAction::Seek => "Seek",
        SlideAction::Scroll => "Scroll",
        SlideAction::Zoom => "Zoom",
        SlideAction::Tabs => "Tabs",
        SlideAction::Tracks => "Tracks",
        SlideAction::Desktops => "Desktops",
        SlideAction::Custom => "Keys",
        SlideAction::Actions => "Actions",
    }
}

pub fn click_long(a: ClickAction) -> &'static str {
    match a {
        ClickAction::None => "Nothing",
        ClickAction::Mute => "Mute / unmute",
        ClickAction::PlayPause => "Play / pause",
        ClickAction::NextTrack => "Next track",
        ClickAction::PrevTrack => "Previous track",
        ClickAction::Screenshot => "Screenshot (Snipping Tool)",
        ClickAction::TaskView => "Task View",
        ClickAction::ShowDesktop => "Show desktop",
        ClickAction::Lock => "Lock the PC",
        ClickAction::Notifications => "Notifications",
        ClickAction::WindowLeft => "Window: left half of the screen",
        ClickAction::WindowRight => "Window: right half of the screen",
        ClickAction::Maximize => "Window: maximize / restore",
        ClickAction::Minimize => "Window: minimize",
        ClickAction::NextScreen => "Window: move to the next screen",
        ClickAction::CloseWindow => "Window: close",
        ClickAction::NewTab => "Browser: new tab",
        ClickAction::CloseTab => "Browser: close the tab",
        ClickAction::ReopenTab => "Browser: reopen the closed tab",
        ClickAction::NextTab => "Browser: next tab",
        ClickAction::PrevTab => "Browser: previous tab",
        ClickAction::PageBack => "Browser: back",
        ClickAction::PageForward => "Browser: forward",
        ClickAction::Reload => "Browser: reload",
        ClickAction::App => "Open an app\u{2026}",
        ClickAction::Url => "Open a website\u{2026}",
        ClickAction::Keys => "Press a shortcut\u{2026}",
        ClickAction::Command => "Run a command\u{2026}",
        ClickAction::Several => "Several actions\u{2026}",
        ClickAction::Wait => "Wait\u{2026}",
    }
}

pub fn click_short(a: ClickAction) -> &'static str {
    match a {
        ClickAction::None => "",
        ClickAction::Mute => "Mute",
        ClickAction::PlayPause => "Play",
        ClickAction::NextTrack => "Next",
        ClickAction::PrevTrack => "Prev",
        ClickAction::Screenshot => "Snip",
        ClickAction::TaskView => "Tasks",
        ClickAction::ShowDesktop => "Desktop",
        ClickAction::Lock => "Lock",
        ClickAction::Notifications => "Notifs",
        ClickAction::WindowLeft => "Left",
        ClickAction::WindowRight => "Right",
        ClickAction::Maximize => "Max",
        ClickAction::Minimize => "Min",
        ClickAction::NextScreen => "Screen",
        ClickAction::CloseWindow => "Close",
        ClickAction::NewTab => "New tab",
        ClickAction::CloseTab => "Close tab",
        ClickAction::ReopenTab => "Reopen",
        ClickAction::NextTab => "Next tab",
        ClickAction::PrevTab => "Prev tab",
        ClickAction::PageBack => "Back",
        ClickAction::PageForward => "Forward",
        ClickAction::Reload => "Reload",
        ClickAction::App => "App",
        ClickAction::Url => "Url",
        ClickAction::Keys => "Keys",
        ClickAction::Command => "Run",
        ClickAction::Several => "List",
        ClickAction::Wait => "Wait",
    }
}

pub fn needs_value(a: ClickAction) -> bool {
    matches!(
        a,
        ClickAction::App | ClickAction::Url | ClickAction::Keys | ClickAction::Command | ClickAction::Wait
    )
}

/// What an action does in a few letters, for a box on the touchpad map: a shortcut is shown itself.
pub fn click_brief(spec: &ClickSpec) -> String {
    match spec.value.as_deref().map(str::trim) {
        Some(keys) if spec.action == ClickAction::Keys && !keys.is_empty() => keys.to_string(),
        _ => click_short(spec.action).to_string(),
    }
}

/// One line for an action in a list: "Open an app: notepad".
pub fn step_line(spec: &ClickSpec) -> String {
    let name = click_long(spec.action).trim_end_matches('\u{2026}');
    match spec.value.as_deref().map(str::trim) {
        Some(v) if spec.action == ClickAction::Wait && wait_ms(Some(v)).is_some() => {
            format!("Wait {} ms", wait_ms(Some(v)).unwrap_or(0))
        }
        Some(v) if needs_value(spec.action) && !v.is_empty() => format!("{name}: {v}"),
        _ => name.to_string(),
    }
}

/// Whether a value makes sense for its action. Apps, websites and commands are free text.
pub fn is_valid(a: ClickAction, value: &str) -> bool {
    match a {
        _ if value.trim().is_empty() => true,
        ClickAction::Keys => crate::keys::parse_shortcut(value).is_some(),
        ClickAction::Wait => wait_ms(Some(value)).is_some(),
        _ => true,
    }
}

pub fn placeholder(a: ClickAction) -> &'static str {
    match a {
        ClickAction::App => "e.g. notepad.exe or a full path",
        ClickAction::Url => "e.g. https://youtube.com",
        ClickAction::Keys => "e.g. Ctrl+Shift+Esc",
        ClickAction::Command => "e.g. explorer.exe shell:Downloads",
        ClickAction::Wait => "milliseconds, e.g. 500",
        _ => "",
    }
}
