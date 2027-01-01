//! Corner click actions on Linux.

use std::process::{Command, Stdio};

use super::keymap::*;
use super::output::Output;
use crate::keys;
use crate::settings::{ClickAction, ClickSpec};

pub fn run(spec: &ClickSpec, out: &Output) {
    let value = spec.value.as_deref();
    match spec.action {
        ClickAction::None | ClickAction::Several | ClickAction::Wait => {} // the engine takes lists apart
        ClickAction::Mute => out.tap(keys::VOLUME_MUTE, 1),
        ClickAction::PlayPause => out.tap(keys::MEDIA_PLAY_PAUSE, 1),
        ClickAction::NextTrack => out.tap(keys::MEDIA_NEXT, 1),
        ClickAction::PrevTrack => out.tap(keys::MEDIA_PREV, 1),
        // Desktop environments bind these to the usual keys; the Super key alone opens the overview/launcher.
        ClickAction::Screenshot => out.tap_raw(KEY_SYSRQ),
        ClickAction::TaskView => out.tap(keys::WIN, 1),
        ClickAction::ShowDesktop => out.combo(b'D' as u16, &[keys::WIN], 1),
        ClickAction::Notifications => out.combo(b'N' as u16, &[keys::WIN], 1),
        ClickAction::Lock => lock_screen(),
        ClickAction::WindowLeft
        | ClickAction::WindowRight
        | ClickAction::Maximize
        | ClickAction::Minimize
        | ClickAction::NextScreen
        | ClickAction::CloseWindow => {
            let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
            if let Some((key, mods)) = window_shortcut(spec.action, &desktop).and_then(keys::parse_shortcut) {
                out.combo(key, &mods, 1);
            }
        }
        ClickAction::NewTab
        | ClickAction::CloseTab
        | ClickAction::ReopenTab
        | ClickAction::NextTab
        | ClickAction::PrevTab
        | ClickAction::PageBack
        | ClickAction::PageForward
        | ClickAction::Reload => {
            if let Some((key, mods)) = spec.action.browser_shortcut().and_then(keys::parse_shortcut) {
                out.combo(key, &mods, 1);
            }
        }
        ClickAction::App | ClickAction::Command => shell(value),
        ClickAction::Url => open_url(value),
        ClickAction::Keys => match value.and_then(keys::parse_shortcut) {
            Some((key, mods)) => out.combo(key, &mods, 1),
            None => crate::log::error(format!("can't understand shortcut \"{}\"", value.unwrap_or(""))),
        },
    }
}

/// Only the desktop can move other apps' windows, so this presses its default shortcut for it. KDE has
/// its own for some; the others are GNOME's, which most desktops share.
fn window_shortcut(action: ClickAction, desktop: &str) -> Option<&'static str> {
    let kde = desktop.split(':').any(|d| d.eq_ignore_ascii_case("kde"));
    Some(match action {
        ClickAction::WindowLeft => "Super+Left",
        ClickAction::WindowRight => "Super+Right",
        ClickAction::Maximize if kde => "Super+PageUp",
        ClickAction::Maximize => "Super+Up",
        ClickAction::Minimize if kde => "Super+PageDown",
        ClickAction::Minimize => "Super+H",
        ClickAction::NextScreen => "Super+Shift+Right",
        ClickAction::CloseWindow => "Alt+F4",
        _ => return None,
    })
}

/// Starts a program without waiting for it, and reaps it when it ends so it doesn't linger as a zombie.
fn spawn_detached(mut command: Command) {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match command.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => crate::log::error(format!("could not start the program: {e}")),
    }
}

/// An app or command line, run through the shell so arguments, quotes and `~` work as typed.
fn shell(value: Option<&str>) {
    let Some(text) = value.map(str::trim).filter(|v| !v.is_empty()) else { return };
    let mut c = Command::new("sh");
    c.arg("-c").arg(text);
    spawn_detached(c);
}

fn open_url(value: Option<&str>) {
    let Some(text) = value.map(str::trim).filter(|v| !v.is_empty()) else { return };
    let mut c = Command::new("xdg-open");
    c.arg(crate::settings::web_address(text));
    spawn_detached(c);
}

fn lock_screen() {
    // loginctl works on systemd desktops; xdg-screensaver is the fallback
    let mut c = Command::new("sh");
    c.arg("-c").arg("loginctl lock-session || xdg-screensaver lock");
    spawn_detached(c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_shortcuts_can_all_be_pressed() {
        for desktop in ["ubuntu:GNOME", "KDE", ""] {
            for a in [
                ClickAction::WindowLeft,
                ClickAction::WindowRight,
                ClickAction::Maximize,
                ClickAction::Minimize,
                ClickAction::NextScreen,
                ClickAction::CloseWindow,
            ] {
                assert!(window_shortcut(a, desktop).and_then(keys::parse_shortcut).is_some(), "{a:?} on {desktop}");
            }
        }
        assert_eq!(window_shortcut(ClickAction::Maximize, "KDE"), Some("Super+PageUp"));
        assert_eq!(window_shortcut(ClickAction::Mute, "KDE"), None);
    }
}
