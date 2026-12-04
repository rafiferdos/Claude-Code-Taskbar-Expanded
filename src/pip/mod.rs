//! The progress card: a resizable, always-on-top window that mirrors the pulse
//! mod's card with far more detail, outside the Claude desktop app.
//!
//! The pulse mod writes `~/.claude/pulse-live/live.json`. The monitor's task
//! timer calls [`tick`], which launches `--pip` (its own process: winit allows
//! one event loop per process) when Claude is minimized or a session needs
//! the person. The menu's "Show progress card" opens it pinned.

mod anim;
mod data;
mod hit;
mod layout;
mod theme;
mod widgets;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Vec2};
use lucide_icons::Icon as LucideIcon;
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenMutexW, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, GWL_EXSTYLE, GW_OWNER, HWND_TOPMOST,
    SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOSIZE, SW_RESTORE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WM_CLOSE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use anim::{ease_out_cubic, Confetti, Motion};
use data::{clock, Feed, Live, Prefs};
use layout::{columns, scale, take_bottom, take_top, Tier};
use theme::{font, kind, Tokens, DONE, PLAN};
use widgets::chrome::ToolbarAction;
use widgets::track::Mood;
use widgets::{charts, chrome, lists, numbers, panel, runs, text, tile, Draw};

const PIP_MUTEX: &str = "Local\\ClaudeCodeUsageMonitorPip";
const TITLE: &str = "Claude progress";
const DEFAULT_SIZE: [f32; 2] = [460.0, 250.0];
const COMPACT_SIZE: [f32; 2] = [380.0, 168.0];
const EXPANDED_SIZE: [f32; 2] = [860.0, 500.0];

// ---------------------------------------------------------------------------
// The Claude desktop window
// ---------------------------------------------------------------------------

fn wide_text(read: impl FnOnce(&mut [u16]) -> i32) -> String {
    let mut buffer = [0u16; 128];
    let length = read(&mut buffer).max(0) as usize;
    String::from_utf16_lossy(&buffer[..length])
}

fn process_file_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 520];
        let mut length = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(handle);
        result.ok()?;
        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        Some(path.rsplit('\\').next().unwrap_or("").to_ascii_lowercase())
    }
}

unsafe extern "system" fn find_claude(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let found = &mut *(lparam.0 as *mut Option<HWND>);
    let unowned = GetWindow(hwnd, GW_OWNER).map_or(true, |owner| owner.is_invalid());
    if !unowned || !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    // Electron's main window; the Claude Code CLI is also claude.exe but has none.
    if wide_text(|b| GetClassNameW(hwnd, b)) != "Chrome_WidgetWin_1" || wide_text(|b| GetWindowTextW(hwnd, b)) != "Claude" {
        return BOOL(1);
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if process_file_name(pid).as_deref() == Some("claude.exe") {
        *found = Some(hwnd);
        return BOOL(0);
    }
    BOOL(1)
}

/// The Claude desktop app's main window and whether it is minimized.
fn claude_window() -> Option<(HWND, bool)> {
    let mut found: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(find_claude), LPARAM(&mut found as *mut _ as isize));
    }
    found.map(|hwnd| (hwnd, unsafe { IsIconic(hwnd).as_bool() }))
}

fn claude_in_front() -> bool {
    claude_window().is_some_and(|(hwnd, minimized)| !minimized && unsafe { GetForegroundWindow() } == hwnd)
}

fn open_claude() {
    if let Some((hwnd, _)) = claude_window() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn pip_running() -> bool {
    let name = wide(PIP_MUTEX);
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(name.as_ptr())) {
            Ok(handle) => {
                let _ = CloseHandle(handle);
                true
            }
            Err(_) => false,
        }
    }
}

fn launch(args: &[&str]) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = crate::tasks::spawn_detached(&exe, args);
    }
}

// ---------------------------------------------------------------------------
// Called by the monitor
// ---------------------------------------------------------------------------

static WAS_MINIMIZED: AtomicBool = AtomicBool::new(false);
static WAS_WAITING: AtomicBool = AtomicBool::new(false);

/// The monitor's task timer: launch the card when Claude has just been
/// minimized, or when a session starts waiting for the person. Only the
/// transitions count, so a card the person closed stays closed.
pub fn tick() {
    let minimized = matches!(claude_window(), Some((_, true)));
    let just_minimized = !WAS_MINIMIZED.swap(minimized, Ordering::Relaxed) && minimized;
    let waiting = crate::tasks::snapshot()
        .groups
        .iter()
        .flat_map(|g| &g.tasks)
        .any(|t| matches!(t.status, crate::tasks::TaskStatus::Permission | crate::tasks::TaskStatus::Waiting));
    let just_waiting = !WAS_WAITING.swap(waiting, Ordering::Relaxed) && waiting;
    if pip_running() {
        return;
    }
    if just_minimized && data::read_live().is_some_and(|live| data::worth_showing(&live)) {
        launch(&["--pip"]);
    } else if just_waiting && data::load_prefs().attention_popups && !claude_in_front() {
        launch(&["--pip", "--attention"]);
    }
}

/// "Show progress card" from the widget's menu: open the card pinned. A card
/// already open (say, from a minimize) is reopened pinned, so it stays.
pub fn show_pinned() {
    let title = wide(TITLE);
    let open = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) }.ok().filter(|h| !h.is_invalid());
    let Some(hwnd) = open else {
        launch(&["--pip", "--pinned"]);
        return;
    };
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    std::thread::spawn(|| {
        for _ in 0..40 {
            if !pip_running() {
                launch(&["--pip", "--pinned"]);
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
}

// ---------------------------------------------------------------------------
// The --pip process
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reason {
    Minimized,
    Attention,
    Asked,
}

pub fn handle_cli_mode(args: &[String]) -> bool {
    if !args.iter().any(|arg| arg == "--pip") {
        return false;
    }
    let reason = if args.iter().any(|a| a == "--pinned") {
        Reason::Asked
    } else if args.iter().any(|a| a == "--attention") {
        Reason::Attention
    } else {
        Reason::Minimized
    };
    let name = wide(PIP_MUTEX);
    let _mutex = unsafe {
        let handle = CreateMutexW(None, true, PCWSTR(name.as_ptr()));
        if handle.is_err() || GetLastError() == ERROR_ALREADY_EXISTS {
            return true;
        }
        handle
    };
    let prefs = data::load_prefs();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size(DEFAULT_SIZE)
            .with_min_inner_size([300.0, 120.0])
            .with_decorations(false)
            .with_resizable(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(false),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "ClaudeCodeUsageMonitor.Pip",
        options,
        Box::new(move |context| {
            let settings = crate::app_settings::load_settings();
            let language = crate::localization::resolve_language(
                settings.language.as_deref().and_then(crate::localization::LanguageId::from_code),
            );
            crate::ui::theme::configure_style(&context.egui_ctx, language);
            theme::add_semibold(&context.egui_ctx);
            Ok(Box::new(PipApp::new(window_of(context), reason, prefs)))
        }),
    );
    true
}

fn window_of(context: &eframe::CreationContext) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match context.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

fn cursor() -> Option<[i32; 2]> {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p).ok()? };
    Some([p.x, p.y])
}

/// The work area (screen minus taskbar) of the monitor the card is on.
fn monitor_work(hwnd: HWND) -> RECT {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    info.rcWork
}

fn window_rect(hwnd: HWND) -> Option<[i32; 4]> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r).ok()? };
    Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
}

/// The saved rect when it is still on a monitor, else bottom-right of the
/// work area. Also: no focus stealing and Windows 11 rounded corners.
fn place(hwnd: HWND, saved: Option<[i32; 4]>) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize);
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
        if let Some([x, y, w, h]) = saved.filter(|r| r[2] > 100 && r[3] > 60) {
            let rect = RECT { left: x, top: y, right: x + w, bottom: y + h };
            if !MonitorFromRect(&rect, MONITOR_DEFAULTTONULL).is_invalid() {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
                return;
            }
        }
        let mut work = RECT::default();
        let has_work = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let Some([_, _, w, h]) = window_rect(hwnd) else { return };
        if has_work.is_err() {
            return;
        }
        let margin = 14;
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), work.right - w - margin, work.bottom - h - margin, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

struct PipApp {
    hwnd: Option<HWND>,
    reason: Reason,
    pinned: bool,
    prefs: Prefs,
    prefs_dirty: Option<Instant>,
    feed: Feed,
    motion: Motion,
    confetti: Confetti,
    frames: u32,
    born: Instant,
    last_frame: Instant,
    last_check: Instant,
    attention_cleared: Option<Instant>,
    was_all_done: bool,
    cheer_at: Option<f32>,
    saw_minimized: bool,
    /// Bottom-right corner to keep after a compact/expand jump, and frames to wait.
    anchor: Option<([i32; 2], u8)>,
    motion_allowed: bool,
    dark: bool,
    /// Where the card settles after sliding up into place.
    home: Option<[i32; 2]>,
    /// The theme the native border was last tinted for.
    border_dark: Option<bool>,
}

/// Tints Windows' 1px window border (it follows the rounded corners) so the
/// card has an edge on any wallpaper: stone-700 on dark, stone-300 on light.
fn set_border(hwnd: HWND, dark: bool) {
    let rgb: u32 = if dark { 0x44403C } else { 0xD6D3D1 };
    let colorref = ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | (rgb >> 16);
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &colorref as *const _ as *const _, 4);
    }
}

/// Follows Windows; `PULSE_PIP_THEME=light|dark` overrides it for testing.
fn dark_mode() -> bool {
    match std::env::var("PULSE_PIP_THEME").as_deref() {
        Ok("light") => false,
        Ok("dark") => true,
        _ => crate::theme::is_dark_mode(),
    }
}

impl PipApp {
    fn new(hwnd: Option<HWND>, reason: Reason, prefs: Prefs) -> Self {
        // Opened from the menu: this card stays; the saved pin follows the pin button only.
        let pinned = prefs.pinned || reason == Reason::Asked;
        let feed = Feed::new();
        let was_all_done = feed.live.all_done();
        Self {
            hwnd,
            reason,
            pinned,
            prefs,
            prefs_dirty: None,
            feed,
            motion: Motion::default(),
            confetti: Confetti::default(),
            frames: 0,
            born: Instant::now(),
            last_frame: Instant::now(),
            last_check: Instant::now(),
            attention_cleared: None,
            was_all_done,
            cheer_at: None,
            anchor: None,
            saw_minimized: reason == Reason::Minimized,
            motion_allowed: anim::motion_allowed(),
            dark: dark_mode(),
            home: None,
            border_dark: None,
        }
    }

    fn save_prefs_soon(&mut self) {
        self.prefs_dirty = Some(Instant::now());
    }

    /// Window bookkeeping and the rules for closing by itself.
    fn housekeeping(&mut self, ctx: &egui::Context) {
        if self.last_check.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.last_check = Instant::now();
        self.dark = dark_mode();
        if let Some(rect) = self.hwnd.and_then(window_rect) {
            if self.prefs.rect != Some(rect) && self.frames > 4 {
                self.prefs.rect = Some(rect);
                self.save_prefs_soon();
            }
        }
        if self.prefs_dirty.is_some_and(|t| t.elapsed() > Duration::from_millis(800)) {
            data::save_prefs(&self.prefs);
            self.prefs_dirty = None;
        }
        if self.pinned {
            return;
        }
        let claude = claude_window();
        let minimized = matches!(claude, Some((_, true)));
        self.saw_minimized |= minimized;
        let close = match self.reason {
            // "Close when Claude comes back" needs Claude to have been away first.
            Reason::Minimized | Reason::Asked => !minimized && self.saw_minimized,
            Reason::Attention => {
                if minimized {
                    self.reason = Reason::Minimized;
                    false
                } else if self.feed.attention().is_some() {
                    self.attention_cleared = None;
                    claude_in_front()
                } else {
                    let since = *self.attention_cleared.get_or_insert_with(Instant::now);
                    since.elapsed() > Duration::from_secs(4) || claude_in_front()
                }
            }
        };
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn act(&mut self, ctx: &egui::Context, action: ToolbarAction, tier: Tier) {
        match action {
            ToolbarAction::Pin => {
                self.pinned = !self.pinned;
                self.prefs.pinned = self.pinned;
                self.save_prefs_soon();
            }
            ToolbarAction::Alerts => {
                self.prefs.attention_popups = !self.prefs.attention_popups;
                self.save_prefs_soon();
            }
            ToolbarAction::Resize => {
                let size = if tier >= Tier::M { COMPACT_SIZE } else { EXPANDED_SIZE };
                if let Some([x, y, w, h]) = self.hwnd.and_then(window_rect) {
                    self.anchor = Some(([x + w, y + h], 3));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::from(size)));
            }
            ToolbarAction::OpenClaude => open_claude(),
            ToolbarAction::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    /// Rises the last few pixels into place as it fades in.
    fn slide_in(&mut self, appear: f32) {
        let Some(hwnd) = self.hwnd else { return };
        if self.frames == 3 {
            self.home = window_rect(hwnd).map(|[x, y, _, _]| [x, y]);
        }
        let Some([x, y]) = self.home else { return };
        if self.frames < 3 || appear >= 1.0 {
            if appear >= 1.0 && self.frames > 3 {
                self.home = None;
                unsafe {
                    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            return;
        }
        let lift = ((1.0 - appear) * 18.0) as i32;
        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y + lift, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Keeps the bottom-right corner where it was after a size jump.
    fn keep_anchor(&mut self) {
        let Some((corner, wait)) = self.anchor else { return };
        if wait > 0 {
            self.anchor = Some((corner, wait - 1));
            return;
        }
        self.anchor = None;
        if let Some(hwnd) = self.hwnd {
            if let Some([_, _, w, h]) = window_rect(hwnd) {
                // ...but the whole card stays inside the work area.
                let work = monitor_work(hwnd);
                let x = (corner[0] - w).min(work.right - w).max(work.left);
                let y = (corner[1] - h).min(work.bottom - h).max(work.top);
                unsafe {
                    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }
}

impl eframe::App for PipApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.frames < 3 {
            if let Some(hwnd) = self.hwnd {
                if self.frames == 0 {
                    hit::install(hwnd, &ctx);
                }
                place(hwnd, self.prefs.rect);
            }
        }
        self.frames += 1;
        self.keep_anchor();
        let live_changed = self.feed.poll();
        self.housekeeping(&ctx);

        let dt = self.last_frame.elapsed().as_secs_f32().min(0.1);
        self.last_frame = Instant::now();
        let now = self.born.elapsed().as_secs_f32();
        self.motion.frame(now, dt, self.motion_allowed);

        // The finish moment: Pip hops and confetti flies once per plan.
        let all_done = self.feed.live.all_done() && !self.feed.live.is_working;
        if live_changed && all_done && !self.was_all_done {
            self.cheer_at = Some(now);
        }
        self.was_all_done = all_done;

        let rect = ui.max_rect();
        let appear = if self.motion_allowed { ease_out_cubic(now / 0.35) } else { 1.0 };
        self.slide_in(appear);
        if let Some(hwnd) = self.hwnd.filter(|_| self.border_dark != Some(self.dark)) {
            set_border(hwnd, self.dark);
            self.border_dark = Some(self.dark);
        }
        ui.set_opacity(appear);
        let t = Tokens::new(self.dark);
        ui.painter().rect_filled(rect, CornerRadius::ZERO, t.surface);

        // Moving, resizing and the double click that opens Claude are native
        // (see hit.rs); the empty card is a title bar to Windows, so the
        // pointer is read from the screen, not from egui.
        let hovered = self.hwnd.and_then(window_rect).zip(cursor()).is_some_and(|([x, y, w, h], [cx, cy])| cx >= x && cx < x + w && cy >= y && cy < y + h);

        let tier = layout::tier(rect.size());
        let mut d = Draw { ui, p: ui.painter().clone(), t, m: &mut self.motion };
        let pip_feet = card(&mut d, rect, tier, &self.feed, self.cheer_at.map(|c| now - c));
        if let (Some(c), Some(feet)) = (self.cheer_at, pip_feet) {
            if now - c < 0.05 && self.motion_allowed {
                self.confetti.burst(feet + Vec2::new(0.0, -14.0), &[PLAN, DONE, theme::hex(0x60A5FA), theme::hex(0xFBBF24), theme::hex(0xF472B6)]);
            }
        }
        if self.cheer_at.is_some_and(|c| now - c > 3.0) {
            self.cheer_at = None;
        }
        self.confetti.paint(&d.p, dt, rect);

        let pad = scale(tier).pad;
        let bar_area = Rect::from_min_max(Pos2::new(rect.left() + pad, rect.top() + 6.0), Pos2::new(rect.right() - 6.0, rect.top() + 40.0));
        let action = chrome::toolbar(&mut d, bar_area, hovered, self.pinned, self.prefs.attention_popups, tier >= Tier::M);
        let busy = d.m.busy;
        d.m.sweep();
        if let Some(action) = action {
            self.act(&ctx, action, tier);
        }

        let live = &self.feed.live;
        let repaint = if busy || self.confetti.is_active() || self.cheer_at.is_some() || now < 0.5 {
            16
        } else if live.is_working || self.feed.attention().is_some() || hovered {
            33
        } else if live.started_at > 0 && !live.is_working && live.idle_for() > Duration::from_secs(120) {
            // Pip naps; keep its breath and z's moving slowly.
            66
        } else {
            400
        };
        ctx.request_repaint_after(Duration::from_millis(repaint));
        hit::commit(ctx.pixels_per_point());
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(rect) = self.hwnd.and_then(window_rect) {
            self.prefs.rect = Some(rect);
        }
        data::save_prefs(&self.prefs);
    }
}

// ---------------------------------------------------------------------------
// The card
// ---------------------------------------------------------------------------

/// Paints the whole card for `tier`; returns where Pip stands.
fn card(d: &mut Draw, rect: Rect, tier: Tier, feed: &Feed, cheer: Option<f32>) -> Option<Pos2> {
    let s = scale(tier);
    let live = &feed.live;
    let mut area = rect.shrink(s.pad);

    if let Some(session) = feed.attention() {
        let h = if tier == Tier::Xs { 26.0 } else { 30.0 };
        if let Some(strip) = take_top(&mut area, h, s.gap * 0.7) {
            if chrome::attention(d, strip, session) {
                let _ = crate::tasks::focus_session(&session.record);
            }
        }
    }

    // Track with Pip
    let finished = !live.is_working;
    let all_done = live.all_done() || (finished && live.steps.is_empty() && live.tools > 0);
    let act = live.now_act();
    let (cat_color, cat_icon, _) = kind(act.map_or("plan", |a| a.cat.as_str()));
    let failed = finished && live.errors > 0 && !all_done;
    let accent = if !finished {
        cat_color
    } else if all_done {
        DONE
    } else {
        d.t.muted_fg
    };
    let asleep = finished && live.started_at > 0 && live.idle_for() > Duration::from_secs(120);
    let mood = Mood {
        color: if finished { accent } else { cat_color },
        bubble: if !finished { cat_icon } else if all_done { LucideIcon::Check } else { LucideIcon::Pause },
        walking: live.is_working,
        asleep,
        cheer,
    };
    let feet = take_top(&mut area, s.track_h, s.gap * 0.5).map(|track| widgets::track::track(d, track, live, &mood, s.pip_px));

    // Hero: kicker, title, now-line on the left; the clock on the right.
    if let Some(hero) = take_top(&mut area, s.hero_h, s.gap) {
        hero_block(d, hero, tier, live, accent, all_done, failed);
    }

    let mix_h = if tier <= Tier::S { 4.0 } else { 0.0 };
    let mix_bar = if mix_h > 0.0 { take_bottom(&mut area, mix_h, s.gap * 0.8) } else { None };
    match tier {
        Tier::Xs => {}
        Tier::S => small_body(d, area, live, feed, s.gap),
        Tier::M => medium_body(d, area, live, feed, s.gap),
        Tier::L => large_body(d, area, live, feed, s.gap),
    }
    if let Some(bar) = mix_bar {
        charts::mix_bar(d, bar, live);
    }
    feet
}

fn hero_block(d: &mut Draw, hero: Rect, tier: Tier, live: &Live, accent: Color32, all_done: bool, failed: bool) {
    let s = scale(tier);
    let n = live.steps.len();
    let current = live.current();
    let finished = !live.is_working;

    // Clock, rolling, with what it measures beneath.
    let clock_at = Pos2::new(hero.right(), hero.top() - 2.0);
    let clock_r = match live.elapsed_secs() {
        Some(secs) => numbers::odometer(d, "clock", clock_at, &clock(secs), font(s.clock, true), d.t.fg, d.t.muted_fg),
        None => text(&d.p, clock_at, Align2::RIGHT_TOP, "--:--", font(s.clock, true), d.t.muted_fg.gamma_multiply(0.5)),
    };
    let tools = numbers::count(d, "hero-tools", live.tools as f32).round() as u64;
    let sub = match (finished, tier) {
        (true, Tier::Xs) => "total".to_string(),
        (false, Tier::Xs) => "elapsed".to_string(),
        (true, _) => format!("total  ·  {tools} tools"),
        (false, _) => format!("elapsed  ·  {tools} tools"),
    };
    text(&d.p, Pos2::new(hero.right(), clock_r.bottom() + 1.0), Align2::RIGHT_TOP, &sub, font(11.0, false), d.t.muted_fg);

    let left_w = clock_r.left() - hero.left() - 18.0;
    let kicker = match (n, finished) {
        (0, false) if live.tools == 0 && live.started_at == 0 => "Waiting for Claude".to_string(),
        (0, false) => "Working".to_string(),
        (0, true) if failed => format!("Done with {} error{}", live.errors, if live.errors == 1 { "" } else { "s" }),
        (0, true) if live.started_at == 0 => "No activity yet".to_string(),
        (0, true) => "Done".to_string(),
        (_, true) if live.all_done() => format!("All {n} steps done"),
        (_, true) => format!("Stopped at step {} of {n}", (current + 1).min(n)),
        _ => format!("Step {} of {n}", (current + 1).min(n)),
    };
    let mut kicker_parts: Vec<(&str, egui::FontId, Color32)> = vec![(&kicker, font(11.5, true), accent)];
    let project = format!("   {}", live.project);
    if tier >= Tier::S && !live.project.is_empty() {
        kicker_parts.push((&project, font(11.5, false), d.t.muted_fg));
    }
    runs(&d.p, Pos2::new(hero.left(), hero.top()), &kicker_parts, left_w);

    let title = if all_done {
        match live.changed().len() {
            0 => format!("{} tool calls", live.tools),
            1 => "Changed 1 file".to_string(),
            k => format!("Changed {k} files"),
        }
    } else {
        live.steps.get(current).map(|s| s.text.clone()).or_else(|| live.now_act().map(|a| format!("{} {}", a.verb, a.target))).unwrap_or_else(|| "Claude is idle".to_string())
    };
    let title_y = hero.top() + 16.0;
    runs(&d.p, Pos2::new(hero.left(), title_y), &[(&title, font(s.title, true), d.t.fg)], left_w);

    // Now-line: what is happening, or the turn's outcome.
    let line_y = title_y + s.title * 1.3 + 6.0;
    let tile_s = if tier >= Tier::M { 20.0 } else { 17.0 };
    let tile_r = Rect::from_min_size(Pos2::new(hero.left(), line_y), Vec2::splat(tile_s));
    let size = if tier >= Tier::M { 13.0 } else { 12.0 };
    let text_pos = Pos2::new(hero.left() + tile_s + 7.0, line_y + (tile_s - size * 1.25) / 2.0);
    if finished && live.started_at > 0 {
        if failed {
            let errors = format!("{} error{}  ", live.errors, if live.errors == 1 { "" } else { "s" });
            let last = format!("last: {}", live.last_error);
            tile(&d.p, tile_r, d.t.destructive, LucideIcon::CircleX, 0.0);
            runs(&d.p, text_pos, &[(&errors, font(size, true), d.t.destructive), (&last, font(size, false), d.t.muted_fg)], left_w - tile_s - 8.0);
        } else {
            let files = live.changed().into_iter().map(|(f, _)| f).collect::<Vec<_>>().join(", ");
            let summary = if files.is_empty() { format!("{} tool calls, no files changed", live.tools) } else { files };
            tile(&d.p, tile_r, accent, if all_done { LucideIcon::Check } else { LucideIcon::Pause }, 0.0);
            runs(&d.p, text_pos, &[(&summary, font(size, false), d.t.muted_fg)], left_w - tile_s - 8.0);
        }
    } else if let Some(act) = live.now_act() {
        let (color, glyph, _) = kind(&act.cat);
        let glow = if act.is_live && d.m.enabled { (d.m.now * 4.0).sin() * 0.5 + 0.5 } else { 0.0 };
        tile(&d.p, tile_r, color, glyph, glow);
        let target = format!("  {}", act.target);
        runs(&d.p, text_pos, &[(&act.verb, font(size, true), color), (&target, font(size, false), d.t.fg)], left_w - tile_s - 8.0);
    }

}

fn small_body(d: &mut Draw, mut area: Rect, live: &Live, feed: &Feed, gap: f32) {
    if let Some(strip) = take_top(&mut area, 20.0, gap * 0.8) {
        lists::stats(d, strip, live);
    }
    // Limits and system share a footer when there is room for activity too.
    if area.height() >= 36.0 + 50.0 + gap {
        if let Some(footer) = take_bottom(&mut area, 34.0, gap) {
            let cols = columns(footer, &[1.0, 1.0], 16.0);
            if feed.limits.is_empty() {
                charts::system_mini(d, footer, &live.sys);
            } else {
                charts::limits(d, cols[0], &feed.limits, true);
                charts::system_mini(d, cols[1], &live.sys);
            }
        }
    }
    if area.height() >= 24.0 {
        lists::timeline(d, area, live);
    }
}

fn medium_body(d: &mut Draw, mut area: Rect, live: &Live, feed: &Feed, gap: f32) {
    if let Some(strip) = take_top(&mut area, 22.0, gap * 0.8) {
        lists::stats(d, strip, live);
    }
    if area.height() >= 118.0 + 96.0 + gap {
        if let Some(footer) = take_bottom(&mut area, 118.0, gap) {
            let cols = columns(footer, &[1.15, 1.0, 1.0], gap);
            let inner = panel(d, cols[0], "Work mix", LucideIcon::ChartPie, None);
            let r = (inner.height() / 2.0 - 2.0).min(34.0);
            charts::donut(d, Pos2::new(inner.left() + r + 4.0, inner.center().y), r, live);
            charts::legend(d, Rect::from_min_max(Pos2::new(inner.left() + r * 2.0 + 18.0, inner.top()), inner.max), live);
            let files_n = live.changed().len().to_string();
            let inner = panel(d, cols[1], "Files changed", LucideIcon::FilePen, Some(&files_n));
            lists::files(d, inner, live);
            usage_or_system(d, cols[2], live, feed);
        }
    }
    let cols = columns(area, &[1.0, 1.25], gap);
    plan_panel(d, cols[0], live);
    activity_panel(d, cols[1], live);
}

fn large_body(d: &mut Draw, mut area: Rect, live: &Live, feed: &Feed, gap: f32) {
    if let Some(strip) = take_top(&mut area, 22.0, gap * 0.5) {
        lists::stats(d, strip, live);
    }
    if let Some(pace) = take_top(&mut area, 16.0, gap * 0.8) {
        lists::pace(d, pace, live);
    }
    if area.height() >= 124.0 + 110.0 + gap {
        if let Some(footer) = take_bottom(&mut area, 124.0, gap) {
            let cols = columns(footer, &[1.4, 1.0, 1.0, 1.1], gap);
            let inner = panel(d, cols[0], "Work mix", LucideIcon::ChartPie, None);
            let r = (inner.height() / 2.0 - 2.0).min(40.0);
            charts::donut(d, Pos2::new(inner.left() + r + 4.0, inner.center().y), r, live);
            charts::kind_bars(d, Rect::from_min_max(Pos2::new(inner.left() + r * 2.0 + 18.0, inner.top()), inner.max), live);
            let files_n = live.changed().len().to_string();
            let inner = panel(d, cols[1], "Files changed", LucideIcon::FilePen, Some(&files_n));
            lists::files(d, inner, live);
            let inner = panel(d, cols[2], "Plan usage", LucideIcon::Gauge, Some("Claude"));
            if feed.limits.is_empty() {
                widgets::label(&d.p, inner.left(), inner.top() + 9.0, feed.limits_note, font(12.0, false), d.t.muted_fg, inner.width());
            } else {
                charts::limits(d, inner, &feed.limits, false);
            }
            let inner = panel(d, cols[3], "System", LucideIcon::Cpu, None);
            charts::system(d, inner, &live.sys, live.ctx.percent);
        }
    }
    let cols = columns(area, &[1.0, 1.3, 1.15], gap);
    plan_panel(d, cols[0], live);
    activity_panel(d, cols[1], live);
    let mut rail = cols[2];
    let agents_h = (rail.height() * 0.48).max(90.0);
    if let Some(top) = take_top(&mut rail, agents_h, gap) {
        let live_n = live.agents.iter().filter(|a| a.is_live).count();
        let aside = format!("{live_n} running");
        let inner = panel(d, top, "Subagents", LucideIcon::Bot, Some(&aside));
        lists::agents(d, inner, live);
    }
    if rail.height() > 60.0 {
        let aside = feed.sessions.len().to_string();
        let inner = panel(d, rail, "Sessions", LucideIcon::Users, Some(&aside));
        lists::sessions(d, inner, &feed.sessions, &live.session_id);
    }
}

fn plan_panel(d: &mut Draw, rect: Rect, live: &Live) {
    let aside = if live.steps.is_empty() { None } else { Some(format!("{}/{}", live.done_count(), live.steps.len())) };
    let inner = panel(d, rect, "Plan", LucideIcon::ListTodo, aside.as_deref());
    lists::plan(d, inner, live);
}

fn activity_panel(d: &mut Draw, rect: Rect, live: &Live) {
    let aside = live.average_ms().map(|ms| format!("avg {}", data::duration(ms)));
    let inner = panel(d, rect, "Activity", LucideIcon::Activity, aside.as_deref());
    lists::timeline(d, inner, live);
}

fn usage_or_system(d: &mut Draw, rect: Rect, live: &Live, feed: &Feed) {
    if feed.limits.is_empty() {
        let inner = panel(d, rect, "System", LucideIcon::Cpu, None);
        charts::system(d, inner, &live.sys, live.ctx.percent);
    } else {
        let inner = panel(d, rect, "Plan usage", LucideIcon::Gauge, Some("Claude"));
        charts::limits(d, inner, &feed.limits, false);
    }
}
