//! Drawing primitives shared by the card's sections. Shapes follow shadcn/ui's
//! anatomy: card panels, badges, progress bars, ghost buttons and tooltips.

pub mod charts;
pub mod chrome;
pub mod lists;
pub mod numbers;
pub mod track;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use lucide_icons::Icon as LucideIcon;

use super::anim::Motion;
use super::theme::{font, icon_font, mix, Tokens, R_MD, R_SM};

/// What every section draws with.
pub struct Draw<'a> {
    pub ui: &'a egui::Ui,
    pub p: Painter,
    pub t: Tokens,
    pub m: &'a mut Motion,
}

impl Draw<'_> {
    pub fn id(&self, key: &str) -> egui::Id {
        egui::Id::new(("pip", key))
    }
}

pub fn icon(p: &Painter, center: Pos2, glyph: LucideIcon, size: f32, color: Color32) {
    p.text(center + Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, glyph.unicode().to_string(), icon_font(size), color);
}

pub fn text(p: &Painter, pos: Pos2, align: Align2, s: &str, f: FontId, color: Color32) -> Rect {
    p.text(pos, align, s, f, color)
}

/// One line of mixed runs, cut to `max_w` with an ellipsis. Returns its rect.
pub fn runs(p: &Painter, pos: Pos2, parts: &[(&str, FontId, Color32)], max_w: f32) -> Rect {
    let mut job = LayoutJob::default();
    for (s, f, c) in parts {
        job.append(s, 0.0, TextFormat::simple(f.clone(), *c));
    }
    job.wrap = TextWrapping::truncate_at_width(max_w.max(8.0));
    let galley = p.layout_job(job);
    let rect = Rect::from_min_size(pos, galley.size());
    p.galley(pos, galley, Color32::WHITE);
    rect
}

/// The same as [`runs`] for a single run, vertically centred on `y`.
pub fn label(p: &Painter, x: f32, y: f32, s: &str, f: FontId, color: Color32, max_w: f32) -> Rect {
    let h = f.size * 1.25;
    runs(p, Pos2::new(x, y - h / 2.0), &[(s, f, color)], max_w)
}

pub fn text_width(p: &Painter, s: &str, f: FontId) -> f32 {
    p.layout_no_wrap(s.to_string(), f, Color32::WHITE).size().x
}

/// A soft tile of `color` holding an icon (the band's kind tiles).
pub fn tile(p: &Painter, rect: Rect, color: Color32, glyph: LucideIcon, glow: f32) {
    let radius = (rect.height() * 0.28).round() as u8;
    p.rect_filled(rect, CornerRadius::same(radius), color.gamma_multiply(0.16 + 0.16 * glow));
    icon(p, rect.center(), glyph, rect.height() * 0.62, color);
}

/// shadcn card: a lifted surface with a small heading. Returns the content rect.
pub fn panel(d: &mut Draw, rect: Rect, title: &str, glyph: LucideIcon, aside: Option<&str>) -> Rect {
    let t = d.t;
    let fill = if t.dark { mix(t.surface, t.muted, 0.55) } else { mix(t.surface, t.muted, 0.9) };
    d.p.rect_filled(rect, CornerRadius::same(R_MD + 2), fill);
    let head_y = rect.top() + 14.0;
    icon(&d.p, Pos2::new(rect.left() + 17.0, head_y), glyph, 12.0, t.muted_fg);
    label(&d.p, rect.left() + 27.0, head_y, title, font(11.5, true), t.muted_fg, rect.width() - 80.0);
    if let Some(aside) = aside {
        text(&d.p, Pos2::new(rect.right() - 10.0, head_y), Align2::RIGHT_CENTER, aside, font(11.0, false), t.muted_fg);
    }
    Rect::from_min_max(Pos2::new(rect.left() + 10.0, rect.top() + 26.0), Pos2::new(rect.right() - 10.0, rect.bottom() - 8.0))
}

/// shadcn badge (secondary): a tinted pill. Returns its rect.
pub fn badge(p: &Painter, left_center: Pos2, s: &str, color: Color32, fill: Color32) -> Rect {
    let f = font(10.5, true);
    let w = text_width(p, s, f.clone()) + 12.0;
    let rect = Rect::from_min_size(Pos2::new(left_center.x, left_center.y - 8.0), Vec2::new(w, 16.0));
    p.rect_filled(rect, CornerRadius::same(8), fill);
    text(p, rect.center(), Align2::CENTER_CENTER, s, f, color);
    rect
}

/// shadcn progress: a rounded well with a rounded fill.
pub fn bar(p: &Painter, rect: Rect, frac: f32, color: Color32, track: Color32) {
    let r = CornerRadius::same((rect.height() / 2.0).round() as u8);
    p.rect_filled(rect, r, track);
    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.0 {
        let w = (rect.width() * frac).max(rect.height());
        p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(w, rect.height())), r, color);
    }
}

/// A horizontal gradient strip (three stops).
pub fn hgrad(p: &Painter, rect: Rect, a: Color32, b: Color32, c: Color32) {
    let mut mesh = Mesh::default();
    let xs = [rect.left(), rect.center().x, rect.right()];
    for (x, col) in xs.iter().zip([a, b, c]) {
        mesh.colored_vertex(Pos2::new(*x, rect.top()), col);
        mesh.colored_vertex(Pos2::new(*x, rect.bottom()), col);
    }
    for i in 0..2u32 {
        let k = i * 2;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    p.add(Shape::mesh(mesh));
}

/// An arc from `from` to `to` radians (0 = east, clockwise on screen).
pub fn arc(p: &Painter, center: Pos2, r: f32, from: f32, to: f32, stroke: Stroke) {
    let n = (((to - from).abs() * r / 3.0).ceil() as usize).clamp(2, 128);
    let points = (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            center + Vec2::new(a.cos(), a.sin()) * r
        })
        .collect::<Vec<_>>();
    p.add(Shape::line(points, stroke));
}

/// The band's loader: a 3/4 ring turning once every 0.9 s.
pub fn spinner(p: &Painter, center: Pos2, r: f32, color: Color32, now: f32) {
    let start = now * std::f32::consts::TAU / 0.9;
    arc(p, center, r, start, start + std::f32::consts::PI * 1.5, Stroke::new((r * 0.32).max(1.5), color));
}

/// A check mark drawn on over `progress` (0..1).
pub fn check(p: &Painter, center: Pos2, size: f32, progress: f32, stroke: Stroke) {
    let a = center + Vec2::new(-0.32, 0.02) * size;
    let b = center + Vec2::new(-0.08, 0.26) * size;
    let c = center + Vec2::new(0.34, -0.22) * size;
    let first = (a - b).length();
    let second = (c - b).length();
    let reach = progress.clamp(0.0, 1.0) * (first + second);
    if reach <= first {
        p.line_segment([a, a + (b - a) * (reach / first)], stroke);
    } else {
        p.line_segment([a, b], stroke);
        p.line_segment([b, b + (c - b) * ((reach - first) / second)], stroke);
    }
}

/// shadcn ghost icon button with a tooltip.
pub fn ghost(d: &mut Draw, rect: Rect, key: &str, glyph: LucideIcon, tip: &str, on: bool) -> egui::Response {
    let response = d.ui.interact(rect, d.id(key), Sense::click()).on_hover_text(tip);
    crate::pip::hit::hot(rect);
    let hover = d.m.spring(&format!("ghost-{key}"), if response.hovered() { 1.0 } else { 0.0 }, 400.0);
    let fill = if on { d.t.muted } else { d.t.muted.gamma_multiply(hover) };
    d.p.rect_filled(rect, CornerRadius::same(R_SM), fill);
    let color = if on { d.t.fg } else { mix(d.t.muted_fg, d.t.fg, hover) };
    icon(&d.p, rect.center(), glyph, 14.0, color);
    if response.hovered() {
        d.ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// A row that highlights on hover and can be clicked.
pub fn row_hover(d: &mut Draw, rect: Rect, key: &str) -> egui::Response {
    let response = d.ui.interact(rect, d.id(key), Sense::click());
    crate::pip::hit::hot(rect);
    let hover = d.m.spring(&format!("row-{key}"), if response.hovered() { 1.0 } else { 0.0 }, 400.0);
    if hover > 0.01 {
        d.p.rect_filled(rect.expand2(Vec2::new(4.0, 1.0)), CornerRadius::same(R_SM), d.t.muted.gamma_multiply(hover));
    }
    if response.hovered() {
        d.ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}
