//! Native hit-testing for the borderless card. Its empty areas answer as a
//! title bar and its edges as resize borders; buttons and clickable rows stay
//! client area for egui. A press on the title bar or an edge starts a small
//! move/resize loop right here in the window procedure, so dragging never
//! depends on egui's pointer state. Windows' own loop is not used: it snaps
//! the card to half or full screen at the screen edges.

use std::cell::{Cell, RefCell};
use std::sync::{Mutex, OnceLock};

use eframe::egui::{self, Rect};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, GetWindowRect, SetWindowPos, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, WM_CAPTURECHANGED, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONDBLCLK, WM_NCMOUSEMOVE, WM_NCRBUTTONDOWN, WM_NCRBUTTONUP,
};

/// Resize border and corner reach, in physical pixels.
const EDGE: i32 = 6;
const CORNER: i32 = 14;

/// Clickable rects from the last frame, in client pixels: [left, top, right, bottom].
static HOT: Mutex<Vec<[i32; 4]>> = Mutex::new(Vec::new());
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// `MK_LBUTTON` in a mouse message's wparam.
const MK_LBUTTON: usize = 0x0001;

/// Smallest card, in points (matches the viewport's minimum).
const MIN: [i32; 2] = [300, 120];

/// A drag in progress: what was grabbed, the cursor then, and the window then.
#[derive(Clone, Copy)]
struct Drag {
    zone: u32,
    grab: POINT,
    start: RECT,
}

thread_local! {
    static FRAME: RefCell<Vec<Rect>> = const { RefCell::new(Vec::new()) };
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
}

/// The window rect after dragging `zone` by (`dx`, `dy`), no smaller than `min`.
fn dragged(zone: u32, s: RECT, dx: i32, dy: i32, min: [i32; 2]) -> RECT {
    if zone == HTCAPTION {
        return RECT { left: s.left + dx, top: s.top + dy, right: s.right + dx, bottom: s.bottom + dy };
    }
    let mut r = s;
    if matches!(zone, HTLEFT | HTTOPLEFT | HTBOTTOMLEFT) {
        r.left = (s.left + dx).min(s.right - min[0]);
    }
    if matches!(zone, HTRIGHT | HTTOPRIGHT | HTBOTTOMRIGHT) {
        r.right = (s.right + dx).max(s.left + min[0]);
    }
    if matches!(zone, HTTOP | HTTOPLEFT | HTTOPRIGHT) {
        r.top = (s.top + dy).min(s.bottom - min[1]);
    }
    if matches!(zone, HTBOTTOM | HTBOTTOMLEFT | HTBOTTOMRIGHT) {
        r.bottom = (s.bottom + dy).max(s.top + min[1]);
    }
    r
}

/// Marks `rect` (egui points) as clickable this frame.
pub fn hot(rect: Rect) {
    FRAME.with(|f| f.borrow_mut().push(rect));
}

/// Hands this frame's clickable rects to the window procedure.
pub fn commit(pixels_per_point: f32) {
    let rects = FRAME.with(|f| std::mem::take(&mut *f.borrow_mut()));
    let s = pixels_per_point;
    let px = rects
        .iter()
        .map(|r| [(r.min.x * s).floor() as i32, (r.min.y * s).floor() as i32, (r.max.x * s).ceil() as i32, (r.max.y * s).ceil() as i32])
        .collect();
    *HOT.lock().unwrap_or_else(|p| p.into_inner()) = px;
}

pub fn install(hwnd: HWND, ctx: &egui::Context) {
    let _ = CTX.set(ctx.clone());
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(procedure), 1, 0);
    }
}

/// What a client point (`x`, `y`) in a `w`×`h` window is.
fn zone(x: i32, y: i32, w: i32, h: i32, hot: &[[i32; 4]]) -> u32 {
    let (l, r, t, b) = (x < EDGE, x >= w - EDGE, y < EDGE, y >= h - EDGE);
    let (lc, rc, tc, bc) = (x < CORNER, x >= w - CORNER, y < CORNER, y >= h - CORNER);
    if (t && lc) || (l && tc) {
        HTTOPLEFT
    } else if (t && rc) || (r && tc) {
        HTTOPRIGHT
    } else if (b && lc) || (l && bc) {
        HTBOTTOMLEFT
    } else if (b && rc) || (r && bc) {
        HTBOTTOMRIGHT
    } else if l {
        HTLEFT
    } else if r {
        HTRIGHT
    } else if t {
        HTTOP
    } else if b {
        HTBOTTOM
    } else if hot.iter().any(|z| x >= z[0] && x < z[2] && y >= z[1] && y < z[3]) {
        HTCLIENT
    } else {
        HTCAPTION
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let caption = wparam.0 == HTCAPTION as usize;
    match msg {
        WM_NCLBUTTONDOWN if wparam.0 != HTCLIENT as usize => {
            let mut grab = POINT::default();
            let mut start = RECT::default();
            unsafe {
                if GetCursorPos(&mut grab).is_ok() && GetWindowRect(hwnd, &mut start).is_ok() {
                    DRAG.set(Some(Drag { zone: wparam.0 as u32, grab, start }));
                    SetCapture(hwnd);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE if DRAG.get().is_some() => {
            let drag = DRAG.get().unwrap();
            let mut now = POINT::default();
            if wparam.0 & MK_LBUTTON == 0 || unsafe { GetCursorPos(&mut now) }.is_err() {
                end_drag();
                return LRESULT(0);
            }
            let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
            let min = [MIN[0] * scale / 96, MIN[1] * scale / 96];
            let mut r = dragged(drag.zone, drag.start, now.x - drag.grab.x, now.y - drag.grab.y, min);
            if drag.zone == HTCAPTION {
                // The top edge stays on screen, where it can be grabbed again.
                let top = unsafe {
                    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                    let _ = GetMonitorInfoW(MonitorFromPoint(now, MONITOR_DEFAULTTONEAREST), &mut info);
                    info.rcWork.top
                };
                let lift = (top - r.top).max(0);
                r.top += lift;
                r.bottom += lift;
            }
            let flags = if drag.zone == HTCAPTION { SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE } else { SWP_NOZORDER | SWP_NOACTIVATE };
            unsafe {
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP if DRAG.get().is_some() => {
            end_drag();
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => DRAG.set(None),
        WM_NCHITTEST => {
            let mut p = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
            let mut c = RECT::default();
            unsafe {
                let _ = ScreenToClient(hwnd, &mut p);
                let _ = GetClientRect(hwnd, &mut c);
            }
            let hot = HOT.lock().unwrap_or_else(|p| p.into_inner());
            return LRESULT(zone(p.x, p.y, c.right, c.bottom, &hot) as isize);
        }
        WM_NCLBUTTONDBLCLK if caption => {
            super::open_claude();
            return LRESULT(0);
        }
        // No system menu on right-click.
        WM_NCRBUTTONDOWN | WM_NCRBUTTONUP if caption => return LRESULT(0),
        WM_NCMOUSEMOVE => {
            if let Some(ctx) = CTX.get() {
                ctx.request_repaint();
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

fn end_drag() {
    DRAG.set(None);
    unsafe {
        if GetCapture().0 != std::ptr::null_mut() {
            let _ = ReleaseCapture();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_keeps_the_minimum_and_moving_keeps_the_size() {
        let s = RECT { left: 100, top: 100, right: 500, bottom: 300 };
        let moved = dragged(HTCAPTION, s, -50, 20, [300, 120]);
        assert_eq!((moved.left, moved.top, moved.right - moved.left), (50, 120, 400));
        let shrunk = dragged(HTBOTTOMRIGHT, s, -300, -300, [300, 120]);
        assert_eq!((shrunk.right - shrunk.left, shrunk.bottom - shrunk.top), (300, 120));
        let wider = dragged(HTLEFT, s, -40, 99, [300, 120]);
        assert_eq!((wider.left, wider.right, wider.top), (60, 500, 100));
    }

    #[test]
    fn edges_resize_buttons_click_rest_moves() {
        let hot = [[300, 10, 330, 40]];
        assert_eq!(zone(2, 2, 400, 200, &hot), HTTOPLEFT);
        assert_eq!(zone(398, 198, 400, 200, &hot), HTBOTTOMRIGHT);
        assert_eq!(zone(200, 1, 400, 200, &hot), HTTOP);
        assert_eq!(zone(399, 100, 400, 200, &hot), HTRIGHT);
        assert_eq!(zone(310, 20, 400, 200, &hot), HTCLIENT);
        assert_eq!(zone(200, 100, 400, 200, &hot), HTCAPTION);
    }
}
