//! `margin --replay FILE`: plays recorded finger movements through the whole program, without a
//! trackpad. The end-to-end test uses it.
//!
//! One step per line: how many ms to wait, then the fingers on the pad as `id,x,y` (0..1, y = 1 at the
//! top). A line with no fingers lifts them all. `press` and `release` instead of fingers move the button.

use std::time::Duration;

use super::touch::{self, Frame};

#[derive(PartialEq, Debug)]
enum Step {
    Fingers(Vec<(i32, f32, f32)>),
    Button(bool),
}

fn parse(line: &str) -> Option<(u64, Step)> {
    let mut words = line.split_whitespace();
    let wait = words.next()?.parse().ok()?;
    let rest: Vec<&str> = words.collect();
    let step = match rest[..] {
        ["press"] => Step::Button(true),
        ["release"] => Step::Button(false),
        _ => Step::Fingers(
            rest.iter()
                .map(|f| {
                    let mut n = f.split(',');
                    let finger = (n.next()?.parse().ok()?, n.next()?.parse().ok()?, n.next()?.parse().ok()?);
                    n.next().is_none().then_some(finger)
                })
                .collect::<Option<_>>()?,
        ),
    };
    Some((wait, step))
}

/// The recording's steps, or what is wrong with it.
fn read(path: &str) -> Result<Vec<(u64, Step)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("could not read {path}: {e}"))?;
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|(i, l)| parse(l).ok_or_else(|| format!("{path}, line {}: can't understand \"{l}\"", i + 1)))
        .collect()
}

/// Presses and releases waiting for the main thread.
static BUTTONS: std::sync::Mutex<Vec<bool>> = std::sync::Mutex::new(Vec::new());

extern "C" fn on_button(_: *mut std::ffi::c_void) {
    for down in std::mem::take(&mut *BUTTONS.lock().unwrap()) {
        super::app::with(|a| a.replay_button(down));
    }
}

/// Starts playing on a thread of its own, and quits Margin a second after the last step.
pub fn start(path: &str) -> Result<(), String> {
    let steps = read(path)?;
    let source = super::app::run_loop_source(on_button) as usize;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1000)); // the app settles first
        let (began, mut planned) = (crate::now_ms(), 0);
        for (wait, step) in steps {
            planned += wait;
            // towards the planned moment, so that sleeping too long once doesn't delay all the rest
            std::thread::sleep(Duration::from_millis((began + planned).saturating_sub(crate::now_ms())));
            match step {
                Step::Fingers(fingers) => touch::push(Frame::now(1, fingers)),
                Step::Button(down) => {
                    BUTTONS.lock().unwrap().push(down);
                    super::app::signal(source as super::sys::Ref);
                }
            }
        }
        crate::log::debug(format!("playback took {} ms, planned {planned}", crate::now_ms() - began));
        std::thread::sleep(Duration::from_millis(700));
        super::app::ask_to_stop();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_read() {
        assert_eq!(parse("8 1,0.5,0.25 2,1,0"), Some((8, Step::Fingers(vec![(1, 0.5, 0.25), (2, 1.0, 0.0)]))));
        assert_eq!(parse("40"), Some((40, Step::Fingers(vec![]))));
        assert_eq!(parse("0 press"), Some((0, Step::Button(true))));
        assert_eq!(parse("8 1,0.5"), None);
        assert_eq!(parse("soon 1,0,0"), None);
    }
}
