//! Actions on the window in front: halves of the screen, maximize, next screen, close.

use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::settings::ClickAction;

/// Runs on a thread of its own, in order: a window that answers slowly must not hold up the touchpad.
pub fn run(action: ClickAction) {
    static WORKER: OnceLock<Sender<ClickAction>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = channel();
        std::thread::spawn(move || rx.iter().for_each(run_now));
        tx
    });
    let _ = worker.send(action);
}

fn run_now(action: ClickAction) {
    unsafe {
        let hwnd = GetForegroundWindow();
        if !hwnd.0.is_null() && !is_shell(hwnd) {
            act(hwnd, action);
        }
    }
}

fn act(hwnd: HWND, action: ClickAction) {
    unsafe {
        if IsHungAppWindow(hwnd).as_bool() {
            crate::log::info("the window in front isn't responding, leaving it alone");
            return;
        }
        let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
        let has = |s: WINDOW_STYLE| style.contains(s);
        match action {
            ClickAction::WindowLeft | ClickAction::WindowRight if has(WS_THICKFRAME) => {
                let right = action == ClickAction::WindowRight;
                let target = half(work_area(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)), right);
                if IsZoomed(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                place(hwnd, target, right);
            }
            ClickAction::Maximize if has(WS_MAXIMIZEBOX) => {
                let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            }
            ClickAction::Minimize if has(WS_MINIMIZEBOX) => {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            ClickAction::NextScreen => next_screen(hwnd),
            ClickAction::CloseWindow => {
                // like Alt+F4: the app can still ask to save
                let _ = PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
            }
            _ => crate::debug!("the window in front doesn't allow {action:?}"),
        }
    }
}

/// The desktop, the taskbar, Start and search are windows too, but not ones to move or close.
unsafe fn is_shell(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut buf).max(0) as usize;
    let class = String::from_utf16_lossy(&buf[..len]);
    ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow"].contains(&class.as_str())
}

unsafe fn next_screen(hwnd: HWND) {
    let mut all: Vec<HMONITOR> = Vec::new();
    let _ = EnumDisplayMonitors(HDC::default(), None, Some(add_monitor), LPARAM(&mut all as *mut _ as isize));
    let mut areas: Vec<(HMONITOR, RECT)> = all.into_iter().map(|m| (m, work_area(m))).collect();
    areas.sort_by_key(|(_, r)| (r.left, r.top));
    let here = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let Some(i) = areas.iter().position(|(m, _)| *m == here) else { return };
    if areas.len() < 2 {
        return;
    }
    let (from, to) = (areas[i].1, areas[(i + 1) % areas.len()].1);
    let maximized = IsZoomed(hwnd).as_bool();
    if maximized {
        let _ = ShowWindow(hwnd, SW_RESTORE);
    }
    place(hwnd, moved(visible(hwnd), from, to), false);
    if maximized {
        let _ = ShowWindow(hwnd, SW_MAXIMIZE);
    }
}

unsafe extern "system" fn add_monitor(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HMONITOR>)).push(m);
    true.into()
}

/// A screen without its taskbar.
unsafe fn work_area(m: HMONITOR) -> RECT {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(m, &mut info);
    info.rcWork
}

/// The window as seen on screen: its real rectangle also has invisible borders to resize it by.
unsafe fn visible(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    let size = std::mem::size_of::<RECT>() as u32;
    if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size).is_err() {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    r
}

/// Makes the visible part of the window fill `target`. A window that can't get that small keeps to the
/// target's left or right side.
unsafe fn place(hwnd: HWND, target: RECT, keep_right: bool) {
    // The borders can change on the way (another screen's scale, leaving maximized), so check once more.
    for _ in 0..2 {
        let (mut outer, inner) = (RECT::default(), visible(hwnd));
        let _ = GetWindowRect(hwnd, &mut outer);
        if inner == target {
            return;
        }
        let r = around(target, outer, inner);
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        if let Err(e) = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags) {
            // an app running as administrator, most likely
            crate::log::info(format!("could not move the window in front: {e}"));
            return;
        }
    }
    let over = visible(hwnd).right - target.right;
    if keep_right && over > 0 {
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let _ = SetWindowPos(hwnd, None, r.left - over, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// The left or right half of a screen.
fn half(area: RECT, right: bool) -> RECT {
    let middle = area.left + (area.right - area.left) / 2;
    if right { RECT { left: middle, ..area } } else { RECT { right: middle, ..area } }
}

/// `target` plus the borders a window has around its visible part.
fn around(target: RECT, outer: RECT, inner: RECT) -> RECT {
    RECT {
        left: target.left - (inner.left - outer.left),
        top: target.top - (inner.top - outer.top),
        right: target.right + (outer.right - inner.right),
        bottom: target.bottom + (outer.bottom - inner.bottom),
    }
}

/// The same place on another screen: the same share of it, in both position and size.
fn moved(r: RECT, from: RECT, to: RECT) -> RECT {
    let scale = |v: i32, a: i32, b: i32, c: i32, d: i32| c + ((v - a) as i64 * (d - c) as i64 / (b - a).max(1) as i64) as i32;
    RECT {
        left: scale(r.left, from.left, from.right, to.left, to.right),
        right: scale(r.right, from.left, from.right, to.left, to.right),
        top: scale(r.top, from.top, from.bottom, to.top, to.bottom),
        bottom: scale(r.bottom, from.top, from.bottom, to.top, to.bottom),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn halves_meet_in_the_middle() {
        let area = rect(-1921, 0, 0, 1040); // a screen to the left of the main one, with an odd width
        let (l, r) = (half(area, false), half(area, true));
        assert_eq!((l.left, r.right, l.bottom), (-1921, 0, 1040));
        assert_eq!(l.right, r.left);
    }

    #[test]
    fn invisible_borders_go_outside_the_target() {
        let r = around(rect(0, 0, 960, 1040), rect(100, 100, 500, 400), rect(107, 100, 493, 393));
        assert_eq!(r, rect(-7, 0, 967, 1047));
    }

    /// Moves a real window about, so it needs a desktop: `cargo test -- --ignored window`.
    #[test]
    #[ignore]
    fn a_real_window_goes_where_it_is_told() {
        use windows::core::w;
        unsafe {
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            let hwnd = CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!("Margin test"), style, 200, 200, 700, 500, None, None, None, None).unwrap();
            let settle = || {
                let mut msg = MSG::default();
                for _ in 0..20 {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            };
            settle();
            let area = work_area(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST));
            act(hwnd, ClickAction::WindowLeft);
            settle();
            assert_eq!(visible(hwnd), half(area, false));
            act(hwnd, ClickAction::WindowRight);
            settle();
            assert_eq!(visible(hwnd), half(area, true));
            act(hwnd, ClickAction::Maximize);
            settle();
            assert!(IsZoomed(hwnd).as_bool());
            act(hwnd, ClickAction::WindowLeft);
            settle();
            assert_eq!(visible(hwnd), half(area, false), "from maximized");
            act(hwnd, ClickAction::NextScreen);
            settle();
            act(hwnd, ClickAction::Minimize);
            settle();
            assert!(IsIconic(hwnd).as_bool());
            act(hwnd, ClickAction::CloseWindow);
            settle();
            assert!(!IsWindow(hwnd).as_bool());
        }
    }

    #[test]
    fn a_window_keeps_its_share_of_the_next_screen() {
        let (small, big) = (rect(0, 0, 1000, 500), rect(1000, -200, 3000, 800));
        assert_eq!(moved(rect(0, 0, 500, 500), small, big), rect(1000, -200, 2000, 800));
        assert_eq!(moved(rect(1000, -200, 2000, 800), big, small), rect(0, 0, 500, 500));
    }
}
