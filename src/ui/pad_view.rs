//! A drawing of the touchpad with its eight sections, and under it a table of the gestures with two to
//! five fingers. Click a section or a gesture to select it.
//! Fingers currently on the real touchpad are shown as dots, so you can see where the zones are.

use std::cell::Cell;

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::geometry::{self, Pt, Rect};
use crate::labels;
use crate::settings::{ClickAction, Section, Settings, SlideAction};
use crate::app;

pub const CLASS: windows::core::PCWSTR = w!("MarginPadView");
/// Sent to the parent when something was clicked; `selected` and `selected_half` say what.
pub const WM_PAD_CLICKED: u32 = WM_APP + 10;

const ACCENT: (u8, u8, u8) = (0, 103, 192);
/// Outline of a section the chosen app has its own settings for (Margin's orange).
const OWN: (u8, u8, u8) = (230, 120, 0);
const PAD_FILL: (u8, u8, u8) = (242, 243, 245);
const TIMER_REPAINT: usize = 1;

thread_local! {
    static SELECTED: Cell<Section> = const { Cell::new(Section::Right) };
    /// The second half of the selected edge is chosen (only matters when it is split).
    static SELECTED_HALF: Cell<bool> = const { Cell::new(false) };
    static HOVER: Cell<Option<Spot>> = const { Cell::new(None) };
    static LAST_FRAME: Cell<u64> = const { Cell::new(0) };
    static TRACKING: Cell<bool> = const { Cell::new(false) };
}

pub fn selected() -> Section {
    SELECTED.with(|s| s.get())
}

/// Whether the second half of the selected edge is chosen (bottom of left/right, right of top/bottom).
pub fn selected_half() -> bool {
    SELECTED_HALF.with(|h| h.get())
}

pub fn select_half(second: bool) {
    SELECTED_HALF.with(|h| h.set(second));
}

/// A clickable place: a section or gesture, and for a split edge which half.
#[derive(Clone, Copy, PartialEq)]
struct Spot {
    section: Section,
    second: bool,
}

/// The gesture table: a line of column titles, then a row for two, three, four and five fingers.
const TABLE_TITLES: f32 = 20.0;
const TABLE_ROW: f32 = 28.0;
const TABLE_NAMES: f32 = 62.0;
const TABLE_HEIGHT: f32 = TABLE_TITLES + 4.0 * TABLE_ROW + 6.0;

/// The gestures with their places in the table.
fn table() -> impl Iterator<Item = (i32, i32, Section)> {
    (1..).zip(Section::GESTURES).flat_map(|(row, line)| (1..).zip(line).filter_map(move |(column, s)| Some((row, column, s?))))
}

/// Where a cell of the table is. Row 0 has the titles, column 0 the numbers of fingers.
fn table_cell(client: &RECT, scale: f32, row: i32, column: i32) -> RECT {
    let side = 12.0 * scale;
    let top = client.bottom as f32 - TABLE_HEIGHT * scale;
    let names = TABLE_NAMES * scale;
    let w = (client.right as f32 - 2.0 * side - names) / 4.0;
    let x = |c: i32| if c == 0 { side } else { side + names + w * (c - 1) as f32 };
    let y = |r: i32| if r == 0 { top } else { top + (TABLE_TITLES + TABLE_ROW * (r - 1) as f32) * scale };
    RECT { left: x(column) as i32, top: y(row) as i32, right: x(column + 1) as i32, bottom: y(row + 1) as i32 }
}

pub fn register() {
    unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
}

fn blend(top: (u8, u8, u8), alpha: u32, base: (u8, u8, u8)) -> COLORREF {
    let mix = |t: u8, b: u8| ((t as u32 * alpha + b as u32 * (255 - alpha)) / 255) as u8;
    rgb(mix(top.0, base.0), mix(top.1, base.1), mix(top.2, base.2))
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

/// The touchpad outline: a 1.6:1 rounded rectangle centered in the control.
fn pad_rect(width: i32, height: i32, scale: f32) -> (f32, f32, f32, f32) {
    let margin = 12.0 * scale;
    let mut w = width as f32 - 2.0 * margin;
    let mut h = height as f32 - TABLE_HEIGHT * scale - 2.0 * margin;
    if w / h > 1.6 {
        w = h * 1.6;
    } else {
        h = w / 1.6;
    }
    ((width as f32 - w) / 2.0, (height as f32 - TABLE_HEIGHT * scale - h) / 2.0, w, h)
}

fn to_screen(n: Rect, pad: (f32, f32, f32, f32)) -> RECT {
    let (px, py, pw, ph) = pad;
    RECT {
        left: (px + n.x * pw).round() as i32,
        top: (py + (1.0 - (n.y + n.h)) * ph).round() as i32,
        right: (px + (n.x + n.w) * pw).round() as i32,
        bottom: (py + (1.0 - n.y) * ph).round() as i32,
    }
}

fn hit_test(hwnd: HWND, x: i32, y: i32) -> Option<Spot> {
    let mut client = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut client);
    }
    let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
    for (row, column, section) in table() {
        let r = table_cell(&client, scale, row, column);
        if (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y) {
            return Some(Spot { section, second: false });
        }
    }
    let (px, py, pw, ph) = pad_rect(client.right, client.bottom, scale);
    let (fx, fy) = (x as f32, y as f32);
    if fx < px || fx > px + pw || fy < py || fy > py + ph {
        return None;
    }
    let n = Pt::new((fx - px) / pw, 1.0 - (fy - py) / ph);
    let st = super::settings_window::view_settings();
    let section = geometry::hit(n, &st)?;
    let split = !section.is_corner() && st.section(section).second_half.is_some();
    Some(Spot { section, second: split && geometry::in_second_half(section, n) })
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            SetTimer(hwnd, TIMER_REPAINT, 33, None);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_REPAINT);
            HOVER.with(|h| h.set(None));
            LRESULT(0)
        }
        WM_TIMER => {
            let frames = app::with(|s| s.frames).unwrap_or(0);
            if LAST_FRAME.with(|l| l.replace(frames)) != frames {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
            if !TRACKING.with(|t| t.get()) {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                TRACKING.with(|t| t.set(true));
            }
            let h = hit_test(hwnd, x, y);
            if HOVER.with(|c| c.replace(h)) != h {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            TRACKING.with(|t| t.set(false));
            HOVER.with(|h| h.set(None));
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            let _ = ScreenToClient(hwnd, &mut at);
            let id = if hit_test(hwnd, at.x, at.y).is_some() { IDC_HAND } else { IDC_ARROW };
            SetCursor(LoadCursorW(None, id).unwrap_or_default());
            LRESULT(1)
        }
        WM_LBUTTONUP => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
            if let Some(spot) = hit_test(hwnd, x, y) {
                SELECTED.with(|s| s.set(spot.section));
                SELECTED_HALF.with(|h| h.set(spot.second));
                let _ = InvalidateRect(hwnd, None, false);
                if let Ok(parent) = GetParent(hwnd) {
                    let _ = PostMessageW(parent, WM_PAD_CLICKED, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_buffered(hwnd, hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_buffered(hwnd: HWND, target: HDC) {
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let (w, h) = (client.right.max(1), client.bottom.max(1));
    let mem = CreateCompatibleDC(target);
    let bitmap = CreateCompatibleBitmap(target, w, h);
    let old = SelectObject(mem, bitmap);

    paint(hwnd, mem, client);

    let _ = BitBlt(target, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    let _ = DeleteObject(bitmap);
    let _ = DeleteDC(mem);
}

fn summary(s: Section, st: &Settings, second: bool) -> String {
    let v = st.section(s);
    if !s.is_corner() {
        return labels::slide_short(v.half(second).slide).to_string();
    }
    // Corners are small: show the first action (clicks before press and hold), plus how many more are set.
    let used: Vec<ClickAction> = v.corner_actions().map(|c| c.action).collect();
    match used.len() {
        0 => String::new(),
        1 => labels::click_short(used[0]).to_string(),
        n => format!("{} +{}", labels::click_short(used[0]), n - 1),
    }
}

/// What a gesture does, for its cell. There is room for the shortcut itself.
fn gesture_summary(s: Section, st: &Settings) -> String {
    let v = st.section(s);
    if s.is_click() {
        let used: Vec<String> = v.corner_actions().map(labels::click_brief).collect();
        return match used.len() {
            0 | 1 => used.concat(),
            n => format!("{} +{}", used[0], n - 1),
        };
    }
    match (v.slide, v.forward.as_deref()) {
        (SlideAction::Custom, Some(keys)) if !keys.trim().is_empty() => keys.to_string(),
        (SlideAction::Actions, _) => {
            // in reading order: left / right, up / down
            let order = if s.is_vertical() { [0, 1] } else { [1, 0] };
            let used: Vec<String> = order.map(|i| labels::click_brief(&v.corner_slot(i))).into_iter().filter(|t| !t.is_empty()).collect();
            used.join(" / ")
        }
        _ => labels::slide_short(v.slide).to_string(),
    }
}

unsafe fn make_font(scale: f32, points: f32, bold: bool, escapement: i32) -> HFONT {
    CreateFontW(
        -((points * 96.0 / 72.0 * scale).round() as i32),
        0,
        escapement,
        escapement,
        if bold { FW_BOLD.0 as i32 } else { FW_NORMAL.0 as i32 },
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        DEFAULT_PITCH.0 as u32,
        w!("Segoe UI"),
    )
}

/// The box of a section or gesture: tinted when it does something, outlined when it is selected.
unsafe fn draw_box(hdc: HDC, r: RECT, s: Section, (is_selected, hovered, assigned): (bool, bool, bool), scale: f32) {
    let alpha = if is_selected { 120 } else if hovered { 80 } else if assigned { 55 } else { 0 };
    let fill = if alpha > 0 { CreateSolidBrush(blend(ACCENT, alpha, PAD_FILL)) } else { HBRUSH(GetStockObject(NULL_BRUSH).0) };
    let pen = if is_selected {
        CreatePen(PS_SOLID, ((2.5 * scale).round() as i32).max(1), rgb(ACCENT.0, ACCENT.1, ACCENT.2))
    } else if super::settings_window::overrides(s) {
        // this app has its own settings for the section
        CreatePen(PS_SOLID, ((2.0 * scale).round() as i32).max(1), rgb(OWN.0, OWN.1, OWN.2))
    } else {
        let edge = blend((120, 120, 128), if assigned { 140 } else { 90 }, PAD_FILL);
        CreatePen(if assigned { PS_SOLID } else { PS_DASH }, 1, edge)
    };
    let (old_b, old_p) = (SelectObject(hdc, fill), SelectObject(hdc, pen));
    let radius = (12.0 * scale) as i32;
    let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    if alpha > 0 {
        let _ = DeleteObject(fill);
    }
    let _ = DeleteObject(pen);
}

unsafe fn text_in(hdc: HDC, font: HFONT, text: &str, r: RECT, color: COLORREF, align: DRAW_TEXT_FORMAT) {
    if text.is_empty() {
        return;
    }
    SetTextColor(hdc, color);
    let old = SelectObject(hdc, font);
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rc = r;
    DrawTextW(hdc, &mut wide, &mut rc, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
    SelectObject(hdc, old);
}

unsafe fn paint(hwnd: HWND, hdc: HDC, client: RECT) {
    let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
    FillRect(hdc, &client, GetSysColorBrush(COLOR_3DFACE));
    let pad = pad_rect(client.right, client.bottom, scale);
    let selected = SELECTED.with(|s| s.get());
    let hover = HOVER.with(|h| h.get());

    // outline of the pad
    let pad_rc = RECT {
        left: pad.0.round() as i32,
        top: pad.1.round() as i32,
        right: (pad.0 + pad.2).round() as i32,
        bottom: (pad.1 + pad.3).round() as i32,
    };
    {
        let fill = CreateSolidBrush(rgb(PAD_FILL.0, PAD_FILL.1, PAD_FILL.2));
        let border = CreatePen(PS_SOLID, ((1.5 * scale).round() as i32).max(1), rgb(160, 160, 165));
        let (old_b, old_p) = (SelectObject(hdc, fill), SelectObject(hdc, border));
        let r = (28.0 * scale) as i32;
        let _ = RoundRect(hdc, pad_rc.left, pad_rc.top, pad_rc.right, pad_rc.bottom, r, r);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        let _ = DeleteObject(fill);
        let _ = DeleteObject(border);
    }

    let (normal, bold, small) = (make_font(scale, 8.5, false, 0), make_font(scale, 9.0, true, 0), make_font(scale, 7.0, false, 0));
    let font_left = make_font(scale, 8.5, false, 900);
    let font_right = make_font(scale, 8.5, false, 2700);
    let font_left_bold = make_font(scale, 9.0, true, 900);
    let font_right_bold = make_font(scale, 9.0, true, 2700);
    SetBkMode(hdc, TRANSPARENT);

    let st = super::settings_window::view_settings();
    let selected_half = SELECTED_HALF.with(|h| h.get());
    let mut pieces: Vec<(Section, Rect, bool, bool)> = Vec::new(); // section, rectangle, split, second half
    for &s in geometry::ALL.iter() {
        if !s.is_corner() && st.section(s).second_half.is_some() {
            pieces.push((s, geometry::half_bounds(s, &st, false), true, false));
            pieces.push((s, geometry::half_bounds(s, &st, true), true, true));
        } else {
            pieces.push((s, geometry::bounds(s, &st), false, false));
        }
    }
    for (s, bounds, split, second) in pieces {
        let mut r = to_screen(bounds, pad);
        let inset = (2.0 * scale).round() as i32;
        r.left += inset;
        r.top += inset;
        r.right -= inset;
        r.bottom -= inset;
        if r.right <= r.left || r.bottom <= r.top {
            continue;
        }
        let assigned = if split { st.section(s).half(second).slide != crate::settings::SlideAction::Off } else { geometry::is_assigned(s, &st) };
        let is_selected = s == selected && (!split || second == selected_half);
        let hovered = hover == Some(Spot { section: s, second });
        draw_box(hdc, r, s, (is_selected, hovered, assigned), scale);

        let text = summary(s, &st, second);
        if text.is_empty() {
            continue;
        }
        SetTextColor(hdc, if is_selected { rgb(0, 50, 110) } else { rgb(40, 40, 45) });
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        if s.is_vertical() {
            // write sideways along tall, narrow edges
            let font = match (s == Section::Left, is_selected) {
                (true, true) => font_left_bold,
                (true, false) => font_left,
                (false, true) => font_right_bold,
                (false, false) => font_right,
            };
            let old = SelectObject(hdc, font);
            let mut size = windows::Win32::Foundation::SIZE::default();
            let _ = GetTextExtentPoint32W(hdc, &wide, &mut size);
            let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            let (x0, y0) = if s == Section::Left {
                (cx - size.cy / 2, cy + size.cx / 2)
            } else {
                (cx + size.cy / 2, cy - size.cx / 2)
            };
            let _ = TextOutW(hdc, x0, y0, &wide);
            SelectObject(hdc, old);
        } else {
            let font = if s.is_corner() { small } else if is_selected { bold } else { normal };
            let old = SelectObject(hdc, font);
            let mut rc = r;
            DrawTextW(hdc, &mut wide, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(hdc, old);
        }
    }

    // the gestures with several fingers
    for (column, title) in ["", "Swipe left / right", "Swipe up / down", "Tap / hold", "Pinch"].into_iter().enumerate() {
        let r = table_cell(&client, scale, 0, column as i32);
        text_in(hdc, small, title, r, rgb(100, 100, 106), DT_CENTER);
    }
    for (row, title) in ["2 fingers", "3 fingers", "4 fingers", "5 fingers"].into_iter().enumerate() {
        let r = table_cell(&client, scale, row as i32 + 1, 0);
        text_in(hdc, normal, title, r, rgb(40, 40, 45), DT_LEFT);
    }
    for (row, column, s) in table() {
        let mut r = table_cell(&client, scale, row, column);
        let gap = (2.0 * scale).round() as i32;
        (r.left, r.top, r.right, r.bottom) = (r.left + gap, r.top + gap, r.right - gap, r.bottom - gap);
        let is_selected = s == selected;
        let hovered = hover == Some(Spot { section: s, second: false });
        draw_box(hdc, r, s, (is_selected, hovered, geometry::is_assigned(s, &st)), scale);
        let color = if is_selected { rgb(0, 50, 110) } else { rgb(40, 40, 45) };
        text_in(hdc, if is_selected { bold } else { normal }, &gesture_summary(s, &st), r, color, DT_CENTER);
    }

    // hint in the middle
    {
        let mut rc = to_screen(Rect { x: 0.3, y: 0.4, w: 0.4, h: 0.2 }, pad);
        SetTextColor(hdc, rgb(130, 130, 136));
        let old = SelectObject(hdc, normal);
        let mut wide: Vec<u16> = "Normal touchpad".encode_utf16().collect();
        DrawTextW(hdc, &mut wide, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(hdc, old);
    }

    // fingers on the real touchpad
    let fingers: Vec<Pt> = app::with(|s| s.tracker.snapshot().iter().map(|t| t.current).collect()).unwrap_or_default();
    if !fingers.is_empty() {
        let dot = CreateSolidBrush(rgb(255, 140, 0));
        let none = GetStockObject(NULL_PEN);
        let (old_b, old_p) = (SelectObject(hdc, dot), SelectObject(hdc, none));
        let rad = (9.0 * scale).round() as i32;
        for p in fingers {
            let x = (pad.0 + p.x * pad.2).round() as i32;
            let y = (pad.1 + (1.0 - p.y) * pad.3).round() as i32;
            let _ = Ellipse(hdc, x - rad, y - rad, x + rad, y + rad);
        }
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        let _ = DeleteObject(dot);
    }

    for f in [normal, bold, small, font_left, font_right, font_left_bold, font_right_bold] {
        let _ = DeleteObject(f);
    }
}
