//! The Mac build: a menu bar app that reads the trackpad through MultitouchSupport and serves its
//! settings as a page in the browser.

mod actions;
mod app;
mod keymap;
mod login;
mod menu;
mod output;
mod replay;
mod restart;
mod sys;
mod taps;
mod touch;

use objc2::MainThreadMarker;

const HELP: &str = "\
Margin: turn the edges and corners of your trackpad into controls.

usage:
  margin              run in the menu bar (what opening Margin.app does)
  margin settings     open the settings page in your browser
  margin --diag       also log every touch and gesture
  margin --replay F   play recorded finger movements instead of reading the trackpad
  margin config-path  print where settings.json lives
  margin --version

Started from a terminal, macOS asks for the Accessibility permission for the terminal, not for Margin.
To log every touch with Margin's own permission: open -a Margin --args --diag";

pub fn main() {
    // old versions of macOS add "-psn_..." when an app is double-clicked
    let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with("-psn") && a != restart::RESTARTED).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        [] | ["run"] => run(false, None),
        ["--diag"] | ["diag"] => run(true, None),
        ["--replay", file] => run(true, Some(file)),
        ["settings" | "ui", ..] => crate::web::run(&args[1..]),
        [restart::CHECK] => std::process::exit(if sys::access_is_live() { 0 } else { 1 }),
        ["config-path"] => println!("{}", crate::settings::file_path().display()),
        ["--version" | "-V" | "version"] => println!("margin {}", env!("CARGO_PKG_VERSION")),
        ["--help" | "-h" | "help"] => println!("{HELP}"),
        _ => {
            eprintln!("can't understand \"{}\"\n\n{HELP}", words.join(" "));
            std::process::exit(2);
        }
    }
}

fn run(diag: bool, replay: Option<&str>) {
    crate::log::set_console(true);
    crate::log::set_verbose(diag);
    let Some(_lock) = sys::lock_instance() else {
        eprintln!("Margin is already running: look for its icon in the menu bar.");
        std::process::exit(1);
    };
    crate::log::info(format!("Margin {} started", env!("CARGO_PKG_VERSION")));
    let first_time = !crate::settings::exists();
    if first_time {
        crate::settings::save(&crate::settings::Settings::default());
    }

    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    let application = menu::install(mtm);
    app::install(replay.is_some());
    match replay {
        Some(file) => {
            if let Err(e) = replay::start(file) {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
        None => {
            if !sys::access_is_live() {
                sys::ask_for_access();
            }
            if first_time {
                menu::open_settings(); // a menu bar icon alone is easy to miss
            }
        }
    }
    application.run();
}
