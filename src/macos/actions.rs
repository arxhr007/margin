//! Corner actions on the Mac.

use std::path::Path;
use std::process::{Command, Stdio};

use super::output::Output;
use super::sys::private_symbol;
use crate::keys;
use crate::settings::{ClickAction, ClickSpec};

pub const MISSION_CONTROL: &str = "/System/Applications/Mission Control.app/Contents/MacOS/Mission Control";
pub const LOGIN_FRAMEWORK: &str = "/System/Library/PrivateFrameworks/login.framework/Versions/Current/login";

pub fn run(spec: &ClickSpec, out: &Output) {
    let value = spec.value.as_deref().map(str::trim).filter(|v| !v.is_empty());
    match spec.action {
        ClickAction::None => {}
        ClickAction::Mute => out.tap(keys::VOLUME_MUTE, 1),
        ClickAction::PlayPause => out.tap(keys::MEDIA_PLAY_PAUSE, 1),
        ClickAction::NextTrack => out.tap(keys::MEDIA_NEXT, 1),
        ClickAction::PrevTrack => out.tap(keys::MEDIA_PREV, 1),
        ClickAction::Screenshot => start("/usr/bin/open", &["-a", "Screenshot"]),
        ClickAction::TaskView => start(MISSION_CONTROL, &[]),
        ClickAction::ShowDesktop => start(MISSION_CONTROL, &["1"]),
        ClickAction::Lock => lock_screen(out),
        // Fn+N, the shortcut for Notification Center since macOS 12
        ClickAction::Notifications => out.fn_key(b'N' as u16),
        ClickAction::App => open_app(value),
        ClickAction::Url => {
            if let Some(v) = value {
                start("/usr/bin/open", &[&crate::settings::web_address(v)]);
            }
        }
        ClickAction::Keys => match value.and_then(keys::parse_shortcut) {
            Some((key, mods)) => out.combo(key, &mods, 1),
            None => crate::log::error(format!("can't understand shortcut \"{}\"", value.unwrap_or(""))),
        },
        ClickAction::Command => {
            if let Some(v) = value {
                shell(v);
            }
        }
    }
}

/// Starts a program without waiting for it, and reaps it when it ends.
pub fn start(program: &str, args: &[&str]) {
    crate::debug!("start {program} {args:?}");
    let child = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    match child {
        Ok(mut child) => {
            std::thread::spawn(move || match child.wait() {
                Ok(s) if s.success() => {}
                Ok(s) => crate::log::error(format!("the program ended with {s}")),
                Err(e) => crate::log::error(format!("lost track of the program: {e}")),
            });
        }
        Err(e) => crate::log::error(format!("could not start {program}: {e}")),
    }
}

/// A command line, run by the login shell so tools installed with Homebrew are found.
fn shell(text: &str) {
    start("/bin/zsh", &["-lc", text]);
}

/// "Safari", "/Applications/VLC.app" or a program with arguments.
fn open_app(value: Option<&str>) {
    let Some(v) = value else { return };
    if is_app(v) {
        start("/usr/bin/open", &["-a", &expand_home(v)]);
    } else {
        shell(v);
    }
}

/// An app's name or the path of its bundle, as opposed to a command line.
fn is_app(v: &str) -> bool {
    let v = v.trim_end_matches('/');
    v.to_lowercase().ends_with(".app") || (!v.contains('/') && !Path::new("/usr/bin").join(v).exists())
}

fn expand_home(v: &str) -> String {
    match (v.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => v.to_string(),
    }
}

fn lock_screen(out: &Output) {
    match private_symbol(LOGIN_FRAMEWORK, "SACLockScreenImmediate") {
        // SAFETY: takes nothing and returns a status; the usual way for tools to lock a Mac.
        Some(f) => unsafe {
            let lock: extern "C" fn() -> i32 = std::mem::transmute(f);
            lock();
        },
        None => out.combo(b'Q' as u16, &[keys::CTRL, keys::WIN], 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_and_commands_are_told_apart() {
        for app in ["Safari", "Visual Studio Code", "/Applications/VLC.app", "~/Applications/My Tool.app/"] {
            assert!(is_app(app), "{app}");
        }
        for command in ["/opt/homebrew/bin/mpv ~/film.mkv", "say", "/usr/bin/true"] {
            assert!(!is_app(command), "{command}");
        }
    }

    #[test]
    fn this_macos_still_has_what_the_corners_start() {
        assert!(Path::new(MISSION_CONTROL).exists());
        assert!(Path::new("/System/Applications/Utilities/Screenshot.app").exists());
        assert!(private_symbol(LOGIN_FRAMEWORK, "SACLockScreenImmediate").is_some());
    }
}
