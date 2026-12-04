//! Rows: the stat strip, the plan, the activity timeline, subagents, other
//! sessions and changed files.

use eframe::egui::{Align2, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use lucide_icons::Icon as LucideIcon;

use super::charts::spark;
use super::numbers::{count, ring};
use super::{badge, check, icon, label, row_hover, runs, spinner, text, text_width, tile, Draw};
use crate::pip::anim::{ease_out_back, ease_out_cubic};
use crate::pip::data::{duration, now_ms, span, tokens, Live, Session};
use crate::pip::theme::{font, kind, meter, DONE, PLAN, WARN};
use crate::tasks::TaskStatus;

/// One line of quick facts; items that do not fit are left out.
pub fn stats(d: &mut Draw, rect: Rect, live: &Live) {
    let y = rect.center().y;
    let mut x = rect.left();
    let ctx = live.ctx.percent;
    if live.ctx.window > 0 {
        let color = meter(ctx, &d.t);
        ring(d, "stat-ctx", Pos2::new(x + 8.0, y), 7.0, ctx, color, false);
        let r = runs(&d.p, Pos2::new(x + 20.0, y - 8.0), &[(&format!("{ctx:.0}%"), font(12.0, true), d.t.fg), (" context", font(11.5, false), d.t.muted_fg)], 120.0);
        x = r.right() + 14.0;
    }
    let tools = count(d, "stat-tools", live.tools as f32).round() as u64;
    let tok = count(d, "stat-tokens", live.tokens as f32).max(0.0) as u64;
    let pace = live.tools_per_minute();
    let noun = |n: usize, one: &'static str, many: &'static str| if n == 1 { one } else { many };
    let (files, agents) = (live.changed().len(), live.agents.iter().filter(|a| a.is_live).count());
    let items: Vec<(LucideIcon, String, &str, Color32)> = vec![
        (LucideIcon::Coins, tokens(tok), "tokens", d.t.muted_fg),
        (LucideIcon::Wrench, tools.to_string(), noun(tools as usize, "tool", "tools"), d.t.muted_fg),
        (LucideIcon::Gauge, format!("{pace:.1}"), "/min", d.t.muted_fg),
        (LucideIcon::FilePen, files.to_string(), noun(files, "file", "files"), d.t.muted_fg),
        (LucideIcon::CircleX, live.errors.to_string(), noun(live.errors as usize, "error", "errors"), if live.errors > 0 { d.t.destructive } else { d.t.muted_fg }),
        (LucideIcon::Bot, agents.to_string(), noun(agents, "agent", "agents"), d.t.muted_fg),
    ];
    for (glyph, value, name, color) in items {
        let need = 16.0 + text_width(&d.p, &value, font(12.0, true)) + text_width(&d.p, name, font(11.5, false)) + 18.0;
        if x + need > rect.right() {
            break;
        }
        icon(&d.p, Pos2::new(x + 6.0, y), glyph, 12.0, color);
        let r = runs(&d.p, Pos2::new(x + 16.0, y - 8.0), &[(&value, font(12.0, true), d.t.fg), (&format!(" {name}"), font(11.5, false), d.t.muted_fg)], need);
        x = r.right() + 14.0;
    }
}

/// Every step: done ones draw their check on, the current one spins and
/// shimmers. A long plan shows a window around the current step.
pub fn plan(d: &mut Draw, rect: Rect, live: &Live) {
    let row = 22.0;
    let n = live.steps.len();
    if n == 0 {
        label(&d.p, rect.left(), rect.top() + 10.0, "No plan this turn", font(12.0, false), d.t.muted_fg, rect.width());
        return;
    }
    let fits = ((rect.height() / row).floor() as usize).max(1);
    let current = live.current().min(n - 1);
    let start = current.saturating_sub(1).min(n.saturating_sub(fits));
    let end = (start + fits).min(n);
    for (slot, i) in (start..end).enumerate() {
        let step = &live.steps[i];
        let y = rect.top() + row * slot as f32 + row / 2.0;
        let c = Pos2::new(rect.left() + 8.0, y);
        let more = slot == fits - 1 && end < n;
        if more {
            label(&d.p, rect.left() + 22.0, y, &format!("+{} more", n - end + 1), font(11.5, false), d.t.muted_fg, rect.width());
            break;
        }
        let max_w = rect.width() - 24.0;
        match step.status.as_str() {
            "completed" => {
                let age = d.m.age(&format!("plan-done-{i}-{}", step.text));
                let pop = if age < 0.4 { ease_out_back(age / 0.4) } else { 1.0 };
                d.p.circle_filled(c, 7.0 * pop.max(0.3), PLAN.gamma_multiply(0.2));
                check(&d.p, c, 10.0, ease_out_cubic((age - 0.1) / 0.35), Stroke::new(1.7, PLAN));
                label(&d.p, rect.left() + 22.0, y, &step.text, font(12.0, false), d.t.muted_fg, max_w);
            }
            "in_progress" => {
                let color = if live.is_working { kind(live.now_act().map_or("plan", |a| a.cat.as_str())).0 } else { d.t.muted_fg };
                if live.is_working {
                    spinner(&d.p, c, 6.0, color, d.m.now);
                } else {
                    d.p.circle_stroke(c, 6.0, Stroke::new(1.8, color));
                }
                // The current row carries a soft light sweeping across it.
                let band_row = Rect::from_min_max(Pos2::new(rect.left() - 4.0, y - row / 2.0 + 1.0), Pos2::new(rect.right() + 4.0, y + row / 2.0 - 1.0));
                d.p.rect_filled(band_row, CornerRadius::same(6), color.gamma_multiply(0.08));
                if live.is_working && d.m.enabled {
                    let w = band_row.width();
                    let head = band_row.left() + (d.m.now * 0.4).fract() * (w + 120.0) - 60.0;
                    let glow = Rect::from_min_max(Pos2::new(head - 60.0, band_row.top()), Pos2::new(head + 60.0, band_row.bottom())).intersect(band_row);
                    if glow.width() > 1.0 {
                        let clip = d.p.with_clip_rect(glow);
                        let c = color.gamma_multiply(0.16);
                        super::hgrad(&clip, Rect::from_min_max(Pos2::new(head - 60.0, glow.top()), Pos2::new(head + 60.0, glow.bottom())), Color32::TRANSPARENT, c, Color32::TRANSPARENT);
                    }
                }
                label(&d.p, rect.left() + 22.0, y, &step.text, font(12.5, true), d.t.fg, max_w);
            }
            _ => {
                icon(&d.p, c, LucideIcon::CircleDashed, 13.0, d.t.ring);
                label(&d.p, rect.left() + 22.0, y, &step.text, font(12.0, false), d.t.muted_fg, max_w);
            }
        }
    }
}

/// Recent actions, newest first: kind tile, verb, target, time, and a bar of
/// how long it took. New rows slide in; a failure shakes once.
pub fn timeline(d: &mut Draw, rect: Rect, live: &Live) {
    let row = 22.0;
    let fits = ((rect.height() / row).floor() as usize).max(1);
    let max_ms = live.log.iter().map(|a| a.ms).max().unwrap_or(1).max(1) as f32;
    if live.log.is_empty() {
        label(&d.p, rect.left(), rect.top() + 10.0, "Waiting for the first tool call", font(12.0, false), d.t.muted_fg, rect.width());
        return;
    }
    for (slot, act) in live.log.iter().rev().take(fits).enumerate() {
        let key = format!("act-{}-{}-{}", act.at, act.verb, act.target);
        let age = d.m.age(&key);
        let enter = ease_out_cubic(age / 0.35);
        let mut dx = (1.0 - enter) * 14.0;
        if act.is_error {
            let err_age = d.m.age(&format!("{key}-err"));
            if err_age < 0.5 {
                dx += (err_age * 50.0).sin() * 4.0 * (1.0 - err_age / 0.5);
            }
        }
        let y = rect.top() + row * slot as f32;
        let p = d.p.clone();
        let mut p = p;
        p.multiply_opacity(enter);
        let (color, glyph, _) = kind(&act.cat);
        let mid = y + row / 2.0;
        let tile_r = Rect::from_center_size(Pos2::new(rect.left() + 9.0 + dx, mid), Vec2::splat(18.0));
        let glow = if act.is_live { (d.m.now * 4.0).sin() * 0.5 + 0.5 } else { 0.0 };
        tile(&p, tile_r, color, glyph, glow);
        // Right side: spinner while running, else its duration or an error mark.
        let right = rect.right();
        let tail_w = if act.is_live {
            spinner(&p, Pos2::new(right - 6.0, mid), 5.0, color, d.m.now);
            14.0
        } else if act.is_error {
            icon(&p, Pos2::new(right - 6.0, mid), LucideIcon::CircleX, 13.0, d.t.destructive);
            let r = text(&p, Pos2::new(right - 16.0, mid), Align2::RIGHT_CENTER, &duration(act.ms), font(11.0, false), d.t.destructive);
            right - r.left() + 2.0
        } else {
            let s = if act.ms > 0 { duration(act.ms) } else { ago(act.at) };
            let r = text(&p, Pos2::new(right, mid), Align2::RIGHT_CENTER, &s, font(11.0, false), d.t.muted_fg);
            right - r.left()
        };
        let x = rect.left() + 24.0 + dx;
        // How long it took against the slowest shown, as a small meter by the time.
        let meter_w = if rect.width() > 300.0 { 34.0 } else { 0.0 };
        if meter_w > 0.0 {
            let frac = if act.is_live { ((now_ms().saturating_sub(act.at)) as f32 / max_ms).min(1.0) } else { act.ms as f32 / max_ms };
            let grown = d.m.spring(&format!("{key}-bar"), frac, 70.0);
            let track = Rect::from_min_size(Pos2::new(right - tail_w - 8.0 - meter_w, mid - 1.5), Vec2::new(meter_w, 3.0));
            super::bar(&p, track, grown, color.gamma_multiply(0.85), d.t.well);
        }
        let target = format!("  {}", act.target);
        runs(&p, Pos2::new(x, mid - 8.0), &[(&act.verb, font(12.0, true), if act.is_error { d.t.destructive } else { color }), (&target, font(12.0, false), d.t.fg)], rect.right() - x - tail_w - meter_w - 18.0);
    }
}

fn ago(at: u64) -> String {
    if at == 0 {
        return String::new();
    }
    span(std::time::Duration::from_millis(now_ms().saturating_sub(at)))
}

/// Subagents: type, task, their token sparkline, tokens and running time.
pub fn agents(d: &mut Draw, rect: Rect, live: &Live) {
    let row = 36.0;
    if live.agents.is_empty() {
        label(&d.p, rect.left(), rect.top() + 10.0, "No subagents this turn", font(12.0, false), d.t.muted_fg, rect.width());
        return;
    }
    let pink = kind("agent").0;
    for (slot, a) in live.agents.iter().rev().enumerate() {
        let y = rect.top() + row * slot as f32;
        if y + row - 6.0 > rect.bottom() {
            break;
        }
        let color = if a.is_failed { d.t.destructive } else if a.is_live { pink } else { d.t.muted_fg };
        let age = d.m.age(&format!("agent-{}-{}", a.kind, a.start_time));
        let mut p = d.p.clone();
        p.multiply_opacity(ease_out_cubic(age / 0.35));
        tile(&p, Rect::from_min_size(Pos2::new(rect.left(), y + 2.0), Vec2::splat(22.0)), color, LucideIcon::Bot, if a.is_live { (d.m.now * 3.0).sin() * 0.5 + 0.5 } else { 0.0 });
        let end = if a.is_live { now_ms() } else { a.ended_at.max(a.start_time) };
        let took = span_secs(end.saturating_sub(a.start_time) / 1000);
        let right = text(&p, Pos2::new(rect.right(), y + 9.0), Align2::RIGHT_CENTER, &format!("{} tok", tokens(a.tokens)), font(11.0, true), d.t.fg);
        text(&p, Pos2::new(rect.right(), y + 24.0), Align2::RIGHT_CENTER, &took, font(10.5, false), d.t.muted_fg);
        let spark_r = Rect::from_min_max(Pos2::new(right.left() - 62.0, y + 4.0), Pos2::new(right.left() - 8.0, y + 28.0));
        let samples: Vec<f32> = a.samples.iter().map(|v| *v as f32).collect();
        let max = samples.iter().cloned().fold(1.0, f32::max);
        if samples.len() > 1 && spark_r.width() > 20.0 {
            spark(d, spark_r, &samples, max, color);
        }
        let text_w = spark_r.left() - rect.left() - 36.0;
        let state = if a.is_failed { "failed" } else if a.is_live { "running" } else { "done" };
        runs(&p, Pos2::new(rect.left() + 30.0, y + 1.0), &[(&a.kind, font(12.0, true), d.t.fg), (&format!("  {state}"), font(11.0, false), color)], text_w);
        runs(&p, Pos2::new(rect.left() + 30.0, y + 17.0), &[(&a.desc, font(11.0, false), d.t.muted_fg)], text_w);
    }
}

fn span_secs(secs: u64) -> String {
    if secs < 60 { format!("{secs}s") } else { crate::pip::data::duration(secs * 1000) }
}

pub fn status_color(status: TaskStatus, d: &Draw) -> Color32 {
    match status {
        TaskStatus::Working => DONE,
        TaskStatus::Waiting => WARN,
        TaskStatus::Permission | TaskStatus::Error => d.t.destructive,
        TaskStatus::Finished => d.t.muted_fg,
        TaskStatus::Idle => d.t.ring,
    }
}

/// Every Claude Code session the hooks know about; a click brings it forward.
pub fn sessions(d: &mut Draw, rect: Rect, list: &[Session], this_session: &str) {
    let row = 24.0;
    if list.is_empty() {
        label(&d.p, rect.left(), rect.top() + 10.0, "No other sessions", font(12.0, false), d.t.muted_fg, rect.width());
        return;
    }
    for (slot, s) in list.iter().enumerate() {
        let y = rect.top() + row * slot as f32;
        if y + row > rect.bottom() + 2.0 {
            break;
        }
        let r = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), row - 2.0));
        if row_hover(d, r, &format!("session-{}", s.record.session_id)).clicked() {
            let _ = crate::tasks::focus_session(&s.record);
        }
        let mid = r.center().y;
        let color = status_color(s.status, d);
        let pulsing = matches!(s.status, TaskStatus::Working | TaskStatus::Waiting | TaskStatus::Permission);
        let pulse = if pulsing { (d.m.now * 3.0).sin() * 0.5 + 0.5 } else { 0.0 };
        d.p.circle_filled(Pos2::new(r.left() + 5.0, mid), 5.0 + pulse * 2.0, color.gamma_multiply(0.18 * pulse));
        d.p.circle_filled(Pos2::new(r.left() + 5.0, mid), 3.5, color);
        let state = s.status.label();
        let state_r = text(&d.p, Pos2::new(r.right(), mid), Align2::RIGHT_CENTER, state, font(10.5, true), color);
        let mut x = r.left() + 16.0;
        if s.record.session_id == this_session {
            x = badge(&d.p, Pos2::new(x, mid), "this", d.t.fg, d.t.muted).right() + 6.0;
        }
        let task = if s.record.detail.is_empty() { s.record.task.clone() } else { s.record.detail.clone() };
        runs(&d.p, Pos2::new(x, mid - 8.0), &[(&s.project, font(12.0, true), d.t.fg), (&format!("  {task}"), font(11.5, false), d.t.muted_fg)], state_r.left() - x - 8.0);
    }
}

/// Files changed this turn with how many edits each took.
pub fn files(d: &mut Draw, rect: Rect, live: &Live) {
    let row = 20.0;
    let list = live.changed();
    if list.is_empty() {
        label(&d.p, rect.left(), rect.top() + 9.0, "No files changed yet", font(12.0, false), d.t.muted_fg, rect.width());
        return;
    }
    let green = kind("edit").0;
    for (slot, (name, edits)) in list.iter().enumerate() {
        let y = rect.top() + row * slot as f32 + row / 2.0;
        if y + row / 2.0 > rect.bottom() + 2.0 {
            break;
        }
        let age = d.m.age(&format!("file-{name}"));
        let mut p = d.p.clone();
        p.multiply_opacity(ease_out_cubic(age / 0.35));
        icon(&p, Pos2::new(rect.left() + 7.0, y), LucideIcon::FilePen, 12.0, green);
        let edits_s = format!("×{edits}");
        let b = text_width(&p, &edits_s, font(10.5, true)) + 12.0;
        badge(&p, Pos2::new(rect.right() - b, y), &edits_s, green, green.gamma_multiply(0.16));
        label(&p, rect.left() + 20.0, y, name, font(12.0, false), d.t.fg, rect.width() - 28.0 - b);
    }
}

/// Pace and the slowest call, for the summary rows.
pub fn pace(d: &mut Draw, rect: Rect, live: &Live) {
    let mut parts: Vec<String> = Vec::new();
    if let Some(avg) = live.average_ms() {
        parts.push(format!("avg {}", duration(avg)));
    }
    if live.slowest.ms > 0 {
        parts.push(format!("slowest: {} {} in {}", live.slowest.verb.to_lowercase(), live.slowest.target, duration(live.slowest.ms)));
    }
    if parts.is_empty() {
        return;
    }
    icon(&d.p, Pos2::new(rect.left() + 6.0, rect.center().y), LucideIcon::Timer, 12.0, d.t.muted_fg);
    label(&d.p, rect.left() + 17.0, rect.center().y, &parts.join("  ·  "), font(11.0, false), d.t.muted_fg, rect.width() - 18.0);
}
