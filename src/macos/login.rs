//! "Start at login": a small launchd file in ~/Library/LaunchAgents that opens the app.

use std::path::PathBuf;

const LABEL: &str = "io.github.arxhr007.margin";

fn plist() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
}

/// The Margin.app this program runs from; None when it runs as a bare binary.
pub fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from)
}

pub fn available() -> bool {
    bundle().is_some()
}

pub fn enabled() -> bool {
    plist().is_some_and(|p| p.exists())
}

pub fn set(on: bool) -> Result<(), String> {
    let path = plist().ok_or("no home folder")?;
    if !on {
        return std::fs::remove_file(&path).map_err(|e| format!("could not remove {}: {e}", path.display()));
    }
    let app = bundle().ok_or("Margin isn't running from Margin.app")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, contents(&app.to_string_lossy())).map_err(|e| format!("could not write {}: {e}", path.display()))
}

/// Opening the app through `open` starts it exactly like a double click, so macOS applies the same permission.
fn contents(app: &str) -> String {
    let app = app.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array><string>/usr/bin/open</string><string>-g</string><string>{app}</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_path_is_escaped() {
        assert!(super::contents("/Apps/R&D/Margin.app").contains("<string>/Apps/R&amp;D/Margin.app</string>"));
    }
}
