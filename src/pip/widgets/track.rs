//! The progress rail with its step dots, the finish flag, and Pip, the pixel
//! robot that walks from step to step.

use eframe::egui::{Align2, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use lucide_icons::Icon as LucideIcon;

use super::{check, hgrad, icon, text, Draw};
use crate::pip::anim::{ease_out_back, ease_out_cubic};
use crate::pip::data::Live;
use crate::pip::theme::{font, hex, kind, shade, DONE, PLAN};

/// Where a step sits along the track (0..1). Past the last step there is room
/// for Pip and its bubble before the flag.
pub fn step_x(i: usize, n: usize) -> f32 {
    match n {
        0 => 0.05,
        _ if i >= n => 0.86,
        1 => 0.03,
        _ => 0.03 + i as f32 * 0.74 / (n - 1) as f32,
    }
}

pub struct Mood {
    pub color: Color32,
    pub bubble: LucideIcon,
    pub walking: bool,
    pub asleep: bool,
    /// Seconds since the plan was finished, for the victory hop.
    pub cheer: Option<f32>,
}

const PIP: [&str; 9] = [
    ".....aa.....",
    "......o.....",
    "..oooooooo..",
    ".obbbbbbbbo.",
    ".obwwbbwwbo.",
    ".obwkbbwkbo.",
    ".obbbbbbbbo.",
    ".obbbmmbbbo.",
    "..oooooooo..",
];
const LEGS_A: [&str; 2] = ["...oo..oo...", "...oo..oo..."];
const LEGS_B: [&str; 2] = ["..oo....oo..", ".oo......oo."];

/// Pip with its feet centred on `feet`.
fn pip(d: &Draw, feet: Pos2, px: f32, mood: &Mood, now: f32) {
    let color = mood.color;
    let pal = |ch: char| match ch {
        'o' => Some(shade(color, -0.55)),
        'b' => Some(color),
        'w' => Some(Color32::WHITE),
        'k' => Some(hex(0x1A1A1A)),
        'm' => Some(shade(color, -0.65)),
        'a' => Some(shade(color, 0.55)),
        _ => None,
    };
    let phase = (now / 0.2) as u32 % 2 == 1;
    let breathe = if mood.asleep { ((now * 1.3).sin() * 0.5 + 0.5) * px * 0.5 } else { 0.0 };
    let bob = if mood.walking && phase { -px * 0.5 } else { 0.0 } + breathe;
    let origin = Pos2::new(feet.x - 6.0 * px, feet.y - 11.0 * px);
    let put = |rows: &[&str], y0: usize, dy: f32| {
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                if let Some(c) = pal(ch) {
                    let min = origin + Vec2::new(x as f32 * px, (y0 + y) as f32 * px + dy);
                    d.p.rect_filled(Rect::from_min_size(min, Vec2::splat(px)), 0, c);
                }
            }
        }
    };
    // Antenna light blinks while working.
    put(&PIP, 0, bob);
    if mood.walking && (now * 2.0).fract() < 0.5 {
        let min = origin + Vec2::new(5.0 * px, bob);
        d.p.rect_filled(Rect::from_min_size(min, Vec2::new(2.0 * px, px)), 0, Color32::WHITE.gamma_multiply(0.8));
    }
    put(if mood.walking && phase { &LEGS_B } else { &LEGS_A }, 9, 0.0);
    let lids = mood.asleep || now % 3.4 > 3.18;
    if lids {
        let min = origin + Vec2::new(2.0 * px, 4.0 * px + bob);
        d.p.rect_filled(Rect::from_min_size(min, Vec2::new(8.0 * px, 2.0 * px)), 0, color);
        if mood.asleep {
            for eye in [2.0, 6.0] {
                let min = origin + Vec2::new((eye + 0.0) * px, 5.0 * px + bob);
                d.p.rect_filled(Rect::from_min_size(min, Vec2::new(2.0 * px, px * 0.6)), 0, shade(color, -0.6));
            }
        }
    }
}

/// Paints the track into `rect`; returns where Pip's feet are.
pub fn track(d: &mut Draw, rect: Rect, live: &Live, mood: &Mood, px: f32) -> Pos2 {
    let t = d.t;
    let n = live.steps.len();
    let here = if live.all_done() || (!live.is_working && n == 0) { n } else { live.current() };
    let (x0, x1) = (rect.left() + 6.0, rect.right() - 6.0);
    let at = |f: f32| x0 + f * (x1 - x0);
    let rail_y = rect.bottom() - 10.0;
    let dot = if px > 2.5 { 8.0 } else { 7.0 };

    // Rail, done segment, and a highlight flowing along it while working.
    let line = |from: f32, to: f32, color: Color32, w: f32| {
        d.p.line_segment([Pos2::new(from, rail_y), Pos2::new(to, rail_y)], Stroke::new(w, color));
        d.p.circle_filled(Pos2::new(from, rail_y), w / 2.0, color);
        d.p.circle_filled(Pos2::new(to, rail_y), w / 2.0, color);
    };
    line(at(0.01), at(0.97), t.muted, 3.0);
    let target = step_x(here, n);
    let pos = d.m.spring("pip-x", target, 22.0);
    let done_to = at(pos.max(0.012));
    line(at(0.01), done_to, PLAN, 3.0);
    if live.is_working && d.m.enabled && done_to - at(0.01) > 40.0 {
        let span = done_to - at(0.01);
        let head = at(0.01) + (d.m.now * 0.45).fract() * (span + 60.0) - 30.0;
        let glint = Rect::from_center_size(Pos2::new(head, rail_y), Vec2::new(46.0, 3.0)).intersect(Rect::from_x_y_ranges(at(0.01)..=done_to, rail_y - 2.0..=rail_y + 2.0));
        if glint.width() > 1.0 {
            let c = Color32::from_rgba_unmultiplied(255, 236, 220, 150);
            hgrad(&d.p, glint, Color32::TRANSPARENT, c, Color32::TRANSPARENT);
        }
    }

    let (accent, _, _) = kind(live.now_act().map_or("plan", |a| a.cat.as_str()));
    for (i, step) in live.steps.iter().enumerate() {
        let c = Pos2::new(at(step_x(i, n)), rail_y);
        match step.status.as_str() {
            "completed" => {
                let age = d.m.age(&format!("done-{i}-{}", step.text));
                let pop = if age < 0.45 { ease_out_back(age / 0.45) } else { 1.0 };
                d.p.circle_filled(c, dot * pop.max(0.2), PLAN);
                let draw_on = ((age - 0.15) / 0.35).clamp(0.0, 1.0);
                check(&d.p, c, dot * 1.25, ease_out_cubic(draw_on), Stroke::new(1.8, Color32::WHITE));
            }
            "in_progress" => {
                let color = if live.is_working { accent } else { t.muted_fg };
                let pulse = (d.m.now * 2.2).sin() * 0.5 + 0.5;
                if live.is_working {
                    d.p.circle_filled(c, dot + 2.0 + pulse * 3.0, color.gamma_multiply(0.07 + 0.12 * (1.0 - pulse)));
                }
                d.p.circle_filled(c, dot, t.surface);
                d.p.circle_stroke(c, dot - 1.0, Stroke::new(2.0, color));
                d.p.circle_filled(c, dot * 0.36, color);
            }
            _ => {
                d.p.circle_filled(c, dot - 2.0, t.surface);
                d.p.circle_stroke(c, dot - 2.5, Stroke::new(1.5, t.ring));
            }
        }
    }
    let flag_c = Pos2::new(at(0.97), rail_y - 9.0);
    let all = live.all_done();
    icon(&d.p, flag_c, LucideIcon::Flag, if px > 2.5 { 17.0 } else { 14.0 }, if all { DONE } else { t.muted_fg });
    if all {
        let age = d.m.age("flag-sparkle");
        let a = (1.0 - (age - 1.2).max(0.0) / 2.0).clamp(0.35, 1.0) * ease_out_cubic(age / 0.4);
        icon(&d.p, flag_c + Vec2::new(-3.0, -14.0), LucideIcon::Sparkles, 11.0, PLAN.gamma_multiply(a));
    }

    // Pip, its hop, its bubble, and its sleep.
    let mut feet = Pos2::new(at(pos), rail_y - dot - 2.0);
    if let Some(cheer) = mood.cheer {
        if cheer < 0.9 {
            let k = (cheer / 0.45).min(2.0);
            feet.y -= (k * std::f32::consts::PI).sin().abs() * 10.0 * (1.0 - cheer / 0.9);
        }
    }
    pip(d, feet, px, mood, d.m.now);
    let float = if d.m.enabled { (d.m.now * 3.0).sin() * 1.2 } else { 0.0 };
    let b = 8.0 * px;
    let bubble = Rect::from_min_size(Pos2::new(feet.x + 7.0 * px, feet.y - 8.0 * px - b / 2.0 + float), Vec2::splat(b));
    if mood.asleep {
        for k in 0..3 {
            let phase = ((d.m.now * 0.5) + k as f32 / 3.0).fract();
            let p = Pos2::new(feet.x + 7.0 * px + phase * 10.0, feet.y - 8.0 * px - phase * 14.0);
            text(&d.p, p, Align2::CENTER_CENTER, "z", font(8.0 + phase * 5.0, true), t.muted_fg.gamma_multiply(1.0 - phase));
        }
    } else {
        d.p.rect_filled(bubble, CornerRadius::same((b * 0.3) as u8), mood.color.gamma_multiply(0.22));
        icon(&d.p, bubble.center(), mood.bubble, b * 0.66, mood.color);
    }
    feet
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_leave_room_for_the_flag() {
        assert!((step_x(4, 5) - 0.77).abs() < 1e-5);
        assert!(step_x(5, 5) < 0.9, "Pip's finish spot stays clear of the flag at 0.97");
        assert!(step_x(0, 0) > 0.0);
    }
}
