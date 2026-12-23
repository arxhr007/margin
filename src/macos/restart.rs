//! A program that is already running can miss that it was given the Accessibility permission: macOS
//! remembers the "no" for that process. So while Margin waits for the permission, it now and then asks
//! a fresh copy of itself, and starts over when that copy is allowed.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// Argument of the fresh copy: exits with 0 when it has the permission.
pub const CHECK: &str = "--check-access";
/// Argument of a Margin that was started over: it never does that again, so it can't go on forever.
pub const RESTARTED: &str = "--restarted";

/// Waits for this process to end, then opens the app.
const REOPEN: &str = r#"while kill -0 "$0" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open -g "$@""#;

pub fn if_a_fresh_start_would_help() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(app), Ok(exe)) = (super::login::bundle(), std::env::current_exe()) else { return };
    if args.iter().any(|a| a == RESTARTED) || BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let allowed = Command::new(exe).arg(CHECK).stdout(Stdio::null()).stderr(Stdio::null()).status();
        if !allowed.is_ok_and(|s| s.success()) {
            BUSY.store(false, Ordering::SeqCst);
            return;
        }
        crate::log::info("the permission is there, but only a fresh start sees it: starting over");
        let reopen = Command::new("/bin/sh")
            .args(["-c", REOPEN, &std::process::id().to_string()])
            .arg(app)
            .arg("--args")
            .args(args)
            .arg(RESTARTED)
            .spawn();
        match reopen {
            Ok(_) => super::app::ask_to_stop(),
            Err(e) => crate::log::error(format!("could not start over: {e}")),
        }
    });
}
