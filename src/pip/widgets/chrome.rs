//! The window's own controls: the hover toolbar and the
//! "Claude needs you" banner.

use eframe::egui::{Align2, CornerRadius, CursorIcon, Pos2, Rect, Sense, Vec2};
use lucide_icons::Icon as LucideIcon;

use super::{ghost, icon, runs, text, Draw};
use crate::pip::data::Session;
use crate::pip::theme::{font, WARN};
use crate::tasks::TaskStatus;

pub enum ToolbarAction {
    Pin,
    Alerts,
    Resize,
    OpenClaude,
    Close,
}

/// Ghost buttons in the top-right corner; they fade in while the pointer is
/// over the card.
pub fn toolbar(d: &mut Draw, rect: Rect, hovered: bool, pinned: bool, alerts: bool, expanded: bool) -> Option<ToolbarAction> {
    let shown = d.m.spring("toolbar", if hovered { 1.0 } else { 0.0 }, 300.0);
    if shown < 0.02 {
        return None;
    }
    let buttons = [
        (ToolbarAction::Pin, if pinned { LucideIcon::PinOff } else { LucideIcon::Pin }, if pinned { "Unpin (close when Claude comes back)" } else { "Pin (stay open while you use Claude)" }, pinned),
        (ToolbarAction::Alerts, if alerts { LucideIcon::Bell } else { LucideIcon::BellOff }, if alerts { "Pop up when Claude needs you: on" } else { "Pop up when Claude needs you: off" }, false),
        (ToolbarAction::Resize, if expanded { LucideIcon::Shrink } else { LucideIcon::Expand }, if expanded { "Compact" } else { "Expand" }, false),
        (ToolbarAction::OpenClaude, LucideIcon::ExternalLink, "Open Claude", false),
        (ToolbarAction::Close, LucideIcon::X, "Close", false),
    ];
    let size = 24.0;
    let gap = 2.0;
    let total = buttons.len() as f32 * (size + gap) - gap;
    let bar = Rect::from_min_size(Pos2::new(rect.right() - total - 4.0, rect.top()), Vec2::new(total + 8.0, size + 8.0));
    let mut p = d.p.clone();
    p.multiply_opacity(shown);
    p.rect_filled(bar, CornerRadius::same(10), d.t.surface.gamma_multiply(0.92));
    let saved = std::mem::replace(&mut d.p, p);
    let mut clicked = None;
    for (i, (action, glyph, tip, on)) in buttons.into_iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(bar.left() + 4.0 + i as f32 * (size + gap), bar.top() + 4.0), Vec2::splat(size));
        if ghost(d, r, &format!("tb-{i}"), glyph, tip, on).clicked() {
            clicked = Some(action);
        }
    }
    d.p = saved;
    clicked
}

/// A strip across the top when a session waits for permission or an answer.
/// Returns true when it was clicked.
pub fn attention(d: &mut Draw, rect: Rect, session: &Session) -> bool {
    let response = d.ui.interact(rect, d.id("attention"), Sense::click());
    crate::pip::hit::hot(rect);
    if response.hovered() {
        d.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let color = if session.status == TaskStatus::Permission { d.t.destructive } else { WARN };
    let pulse = if d.m.enabled { (d.m.now * 2.6).sin() * 0.5 + 0.5 } else { 0.5 };
    d.p.rect_filled(rect, CornerRadius::same(8), color.gamma_multiply(0.14 + 0.10 * pulse));
    let glyph = if session.status == TaskStatus::Permission { LucideIcon::ShieldAlert } else { LucideIcon::MessageCircleQuestion };
    let mid = rect.center().y;
    icon(&d.p, Pos2::new(rect.left() + 14.0, mid), glyph, 14.0, color);
    let go = text(&d.p, Pos2::new(rect.right() - 10.0, mid), Align2::RIGHT_CENTER, "Open", font(11.5, true), color);
    let what = if session.record.detail.is_empty() { session.status.label().to_string() } else { session.record.detail.clone() };
    runs(
        &d.p,
        Pos2::new(rect.left() + 28.0, mid - 8.0),
        &[("Claude needs you", font(12.0, true), color), (&format!("  {} · {what}", session.project), font(11.5, false), d.t.fg)],
        go.left() - rect.left() - 40.0,
    );
    response.clicked()
}
