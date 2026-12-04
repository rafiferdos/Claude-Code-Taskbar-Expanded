//! Numbers that move: a rolling-digit odometer, counters that count up, and
//! the context gauge.

use eframe::egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};

use super::{arc, text, text_width, Draw};
use crate::pip::theme::font;

/// Digits that roll like an odometer. `text` is drawn right-aligned at
/// `right_top`; every digit column has its own spring. Returns the rect.
pub fn odometer(d: &mut Draw, key: &str, right_top: Pos2, s: &str, f: FontId, color: Color32, dim_leading: Color32) -> Rect {
    let digit_w = text_width(&d.p, "0", f.clone());
    let colon_w = text_width(&d.p, ":", f.clone());
    let width: f32 = s.chars().map(|c| if c.is_ascii_digit() { digit_w } else { colon_w }).sum();
    let h = f.size * 1.18;
    let rect = Rect::from_min_size(Pos2::new(right_top.x - width, right_top.y), Vec2::new(width, h));
    // Clipped to the digits' ink, not the line box, so a rolling digit never
    // shows in the font's padding above or below the row.
    let ink = Rect::from_x_y_ranges(rect.left() - 2.0..=rect.right() + 2.0, rect.top() + f.size * 0.14..=rect.top() + f.size * 1.02);
    let clip = d.p.with_clip_rect(ink);
    let mut x = rect.left();
    let columns = s.chars().filter(|c| c.is_ascii_digit()).count();
    let mut column = 0;
    let mut leading = true;
    for ch in s.chars() {
        if let Some(digit) = ch.to_digit(10) {
            // Keyed from the right, so a new hour column does not shift the others.
            let spring_key = format!("{key}-{}", columns - column);
            column += 1;
            let value = roll(d, &spring_key, digit);
            let base = value.floor();
            let frac = value - base;
            let this = (base as u32) % 10;
            let next = (this + 1) % 10;
            let c = if leading && digit == 0 && column < columns { dim_leading } else { color };
            if digit != 0 {
                leading = false;
            }
            let center_x = x + digit_w / 2.0;
            text(&clip, Pos2::new(center_x, rect.top() - frac * h), Align2::CENTER_TOP, &this.to_string(), f.clone(), c);
            if frac > 0.001 {
                text(&clip, Pos2::new(center_x, rect.top() + (1.0 - frac) * h), Align2::CENTER_TOP, &next.to_string(), f.clone(), c);
            }
            x += digit_w;
        } else {
            text(&d.p, Pos2::new(x + colon_w / 2.0, rect.top() - f.size * 0.04), Align2::CENTER_TOP, &ch.to_string(), f.clone(), color.gamma_multiply(0.7));
            x += colon_w;
        }
    }
    rect
}

/// A digit column's rolling value: always moves forward, wrapping 9 → 0.
fn roll(d: &mut Draw, key: &str, digit: u32) -> f32 {
    let from = d.m.peek(key).unwrap_or(digit as f32);
    let mut target = digit as f32;
    if target + 0.5 < from {
        target += 10.0;
    }
    let mut value = d.m.spring(key, target, 900.0);
    if value >= 10.0 - 1e-3 {
        d.m.shift(key, -10.0);
        value -= 10.0;
    }
    value.rem_euclid(10.0)
}

/// An integer that counts toward its new value.
pub fn count(d: &mut Draw, key: &str, value: f32) -> f32 {
    d.m.spring(key, value, 90.0)
}

/// A circular gauge (0..100) with its value in the middle when there is room.
pub fn ring(d: &mut Draw, key: &str, center: Pos2, r: f32, percent: f32, color: Color32, with_label: bool) {
    let value = d.m.spring(key, percent.clamp(0.0, 100.0), 60.0);
    let w = (r * 0.28).max(2.5);
    d.p.circle_stroke(center, r, Stroke::new(w, d.t.muted));
    if value > 0.3 {
        let start = -std::f32::consts::FRAC_PI_2;
        arc(&d.p, center, r, start, start + value / 100.0 * std::f32::consts::TAU, Stroke::new(w, color));
    }
    if with_label {
        let s = format!("{}", value.round() as i32);
        text(&d.p, center, Align2::CENTER_CENTER, &s, font(r * 0.72, true), d.t.fg);
    }
}
