//! Charts in the shadcn chart style: sparklines with a soft area, the
//! kind-of-work bar and donut, plan limits and system meters.

use eframe::egui::{Align2, Color32, CornerRadius, Mesh, Pos2, Rect, Shape, Stroke, Vec2};

use super::{arc, bar, icon, label, text, Draw};
use crate::pip::data::{gb, span, Limit, Live, Sys};
use crate::pip::theme::{font, kind, meter};

/// A line with a fading area under it. `values` are 0..`max`.
pub fn spark(d: &Draw, rect: Rect, values: &[f32], max: f32, color: Color32) {
    if values.len() < 2 || rect.width() < 4.0 {
        return;
    }
    let max = max.max(1e-3);
    let n = values.len();
    let point = |i: usize, v: f32| {
        Pos2::new(
            rect.left() + rect.width() * i as f32 / (n - 1) as f32,
            rect.bottom() - rect.height() * (v / max).clamp(0.0, 1.0),
        )
    };
    let mut mesh = Mesh::default();
    let top = color.gamma_multiply(0.32);
    let bottom = color.gamma_multiply(0.0);
    for (i, v) in values.iter().enumerate() {
        let p = point(i, *v);
        mesh.colored_vertex(p, top);
        mesh.colored_vertex(Pos2::new(p.x, rect.bottom()), bottom);
        if i > 0 {
            let k = (i as u32 - 1) * 2;
            mesh.add_triangle(k, k + 1, k + 2);
            mesh.add_triangle(k + 1, k + 3, k + 2);
        }
    }
    d.p.add(Shape::mesh(mesh));
    let line: Vec<Pos2> = values.iter().enumerate().map(|(i, v)| point(i, *v)).collect();
    let last = *line.last().unwrap_or(&rect.center());
    d.p.add(Shape::line(line, Stroke::new(1.5, color)));
    d.p.circle_filled(last, 2.2, color);
}

/// Kind-of-work counts, plan steps left out, largest first.
pub fn mix_counts(live: &Live) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> =
        live.counts.iter().filter(|(c, n)| c.as_str() != "plan" && **n > 0).map(|(c, n)| (c.clone(), *n)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

/// A segmented bar of the kinds of work; segments tween to their new widths.
pub fn mix_bar(d: &mut Draw, rect: Rect, live: &Live) {
    let mix_list = mix_counts(live);
    let total: u32 = mix_list.iter().map(|(_, n)| n).sum();
    if total == 0 {
        d.p.rect_filled(rect, CornerRadius::same(2), d.t.muted);
        return;
    }
    let gap = 2.0;
    let span_w = rect.width() - gap * (mix_list.len() as f32 - 1.0);
    let mut x = rect.left();
    for (cat, n) in &mix_list {
        let w = d.m.spring(&format!("mix-{cat}"), span_w * *n as f32 / total as f32, 140.0);
        if w > 0.5 {
            let seg = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, rect.height()));
            d.p.rect_filled(seg, CornerRadius::same((rect.height() / 2.0) as u8), kind(cat).0);
        }
        x += w + gap;
    }
}

/// A donut of the kinds of work with the total in the middle.
pub fn donut(d: &mut Draw, center: Pos2, r: f32, live: &Live) {
    let mix_list = mix_counts(live);
    let total: u32 = mix_list.iter().map(|(_, n)| n).sum();
    let w = (r * 0.3).max(5.0);
    d.p.circle_stroke(center, r, Stroke::new(w, d.t.muted));
    let tau = std::f32::consts::TAU;
    let mut a = -std::f32::consts::FRAC_PI_2;
    let grow = d.m.spring("donut-grow", 1.0, 30.0);
    for (cat, n) in &mix_list {
        let sweep = d.m.spring(&format!("donut-{cat}"), *n as f32 / total.max(1) as f32 * tau, 120.0) * grow;
        if sweep > 0.04 {
            arc(&d.p, center, r, a + 0.03, a + sweep - 0.03, Stroke::new(w, kind(cat).0));
        }
        a += sweep;
    }
    let shown = d.m.spring("donut-total", total as f32, 90.0).round() as u32;
    text(&d.p, center + Vec2::new(0.0, -4.0), Align2::CENTER_CENTER, &shown.to_string(), font(r * 0.55, true), d.t.fg);
    text(&d.p, center + Vec2::new(0.0, r * 0.38), Align2::CENTER_CENTER, "tools", font(9.5, false), d.t.muted_fg);
}

/// The donut's legend: icon, kind, count, as many rows as fit.
pub fn legend(d: &mut Draw, rect: Rect, live: &Live) {
    let row = 17.0;
    let mut y = rect.top() + row / 2.0;
    for (cat, n) in mix_counts(live) {
        if y > rect.bottom() - row / 2.0 + 1.0 {
            break;
        }
        let (color, glyph, name) = kind(&cat);
        icon(&d.p, Pos2::new(rect.left() + 6.0, y), glyph, 11.0, color);
        label(&d.p, rect.left() + 17.0, y, name, font(11.5, false), d.t.fg, rect.width() - 50.0);
        text(&d.p, Pos2::new(rect.right(), y), Align2::RIGHT_CENTER, &n.to_string(), font(11.5, true), d.t.fg);
        y += row;
    }
}

/// Horizontal bars per kind of work, for the largest layout.
pub fn kind_bars(d: &mut Draw, rect: Rect, live: &Live) {
    let list = mix_counts(live);
    let max = list.first().map_or(1, |(_, n)| *n).max(1);
    let row = 18.0;
    let mut y = rect.top() + row / 2.0;
    for (cat, n) in list {
        if y > rect.bottom() - row / 2.0 + 1.0 {
            break;
        }
        let (color, glyph, name) = kind(&cat);
        icon(&d.p, Pos2::new(rect.left() + 6.0, y), glyph, 11.0, color);
        label(&d.p, rect.left() + 17.0, y, name, font(11.0, false), d.t.muted_fg, 52.0);
        let track = Rect::from_min_max(Pos2::new(rect.left() + 72.0, y - 3.0), Pos2::new(rect.right() - 26.0, y + 3.0));
        let frac = d.m.spring(&format!("kbar-{cat}"), n as f32 / max as f32, 90.0);
        bar(&d.p, track, frac, color, d.t.well);
        text(&d.p, Pos2::new(rect.right(), y), Align2::RIGHT_CENTER, &n.to_string(), font(11.0, true), d.t.fg);
        y += row;
    }
}

/// Plan limits: label, bar, percent and when it resets.
pub fn limits(d: &mut Draw, rect: Rect, list: &[Limit], compact: bool) {
    let row = if compact { 16.0 } else { 30.0 };
    let mut y = rect.top();
    for limit in list {
        if y + row > rect.bottom() + 2.0 {
            break;
        }
        let color = meter(limit.percent, &d.t);
        let frac = d.m.spring(&format!("limit-{}", limit.label), limit.percent / 100.0, 60.0);
        if compact {
            let mid = y + row / 2.0;
            label(&d.p, rect.left(), mid, limit.label, font(10.5, true), d.t.muted_fg, 34.0);
            let track = Rect::from_min_max(Pos2::new(rect.left() + 34.0, mid - 2.5), Pos2::new(rect.right() - 34.0, mid + 2.5));
            bar(&d.p, track, frac, color, d.t.well);
            text(&d.p, Pos2::new(rect.right(), mid), Align2::RIGHT_CENTER, &format!("{:.0}%", limit.percent), font(10.5, true), d.t.fg);
        } else {
            let head = y + 7.0;
            label(&d.p, rect.left(), head, limit.label, font(11.5, true), d.t.fg, 60.0);
            let reset = limit.resets_in.map(|r| format!("{:.0}%  ·  resets {}", limit.percent, span(r))).unwrap_or(format!("{:.0}%", limit.percent));
            text(&d.p, Pos2::new(rect.right(), head), Align2::RIGHT_CENTER, &reset, font(10.5, false), d.t.muted_fg);
            let track = Rect::from_min_max(Pos2::new(rect.left(), y + 16.0), Pos2::new(rect.right(), y + 21.0));
            bar(&d.p, track, frac, color, d.t.well);
        }
        y += row;
    }
}

/// CPU and memory: value, label and a sparkline each.
pub fn system(d: &mut Draw, rect: Rect, sys: &Sys, ctx_percent: f32) {
    if !sys.is_live {
        label(&d.p, rect.left(), rect.top() + 8.0, "System sampler not running", font(11.0, false), d.t.muted_fg, rect.width());
        return;
    }
    let rows = [
        ("CPU", format!("{:.0}%", sys.cpu), sys.cpu_hist.clone(), d.t.chart[1]),
        ("RAM", format!("{} / {} GB", gb(sys.used), gb(sys.total)), sys.mem_hist.clone(), d.t.chart[4]),
        ("Context", format!("{ctx_percent:.0}%"), Vec::new(), meter(ctx_percent, &d.t)),
    ];
    let row = ((rect.height()) / rows.len() as f32).clamp(18.0, 34.0);
    for (i, (name, value, hist, color)) in rows.into_iter().enumerate() {
        let y = rect.top() + row * i as f32;
        if y + 16.0 > rect.bottom() + 2.0 {
            break;
        }
        let mid = y + row / 2.0;
        label(&d.p, rect.left(), mid, name, font(11.0, false), d.t.muted_fg, 56.0);
        let value_rect = text(&d.p, Pos2::new(rect.right(), mid), Align2::RIGHT_CENTER, &value, font(11.5, true), d.t.fg);
        let area = Rect::from_min_max(Pos2::new(rect.left() + 58.0, y + 3.0), Pos2::new(value_rect.left() - 8.0, y + row - 3.0));
        if hist.is_empty() {
            let frac = d.m.spring("sys-ctx", ctx_percent / 100.0, 60.0);
            let track = Rect::from_center_size(area.center(), Vec2::new(area.width(), 5.0));
            bar(&d.p, track, frac, color, d.t.well);
        } else {
            spark(d, area, &hist, 100.0, color);
        }
    }
}

/// Small stacked CPU/RAM sparklines with values, for tight layouts.
pub fn system_mini(d: &mut Draw, rect: Rect, sys: &Sys) {
    if !sys.is_live {
        return;
    }
    let mem = if sys.total > 0.0 { (sys.used / sys.total * 100.0) as f32 } else { 0.0 };
    let half = rect.height() / 2.0;
    for (i, (name, v, hist, color)) in
        [("CPU", sys.cpu, &sys.cpu_hist, d.t.chart[1]), ("RAM", mem, &sys.mem_hist, d.t.chart[4])].into_iter().enumerate()
    {
        let mid = rect.top() + half * i as f32 + half / 2.0;
        label(&d.p, rect.left(), mid, name, font(10.5, true), d.t.muted_fg, 30.0);
        let value = text(&d.p, Pos2::new(rect.right(), mid), Align2::RIGHT_CENTER, &format!("{v:.0}%"), font(10.5, true), d.t.fg);
        let area = Rect::from_min_max(Pos2::new(rect.left() + 32.0, mid - half / 2.0 + 2.0), Pos2::new(value.left() - 6.0, mid + half / 2.0 - 2.0));
        spark(d, area, hist, 100.0, color);
    }
}
