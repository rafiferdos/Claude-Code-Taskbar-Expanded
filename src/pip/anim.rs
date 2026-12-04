//! Motion: springs for anything that tweens, first-seen times for one-shot
//! entrances, confetti, and the system's reduced-motion setting.

use std::collections::HashMap;

use eframe::egui::{Color32, Painter, Pos2, Rect, Vec2};
use windows::core::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// Windows' "Animation effects" switch (Settings > Accessibility > Visual effects).
pub fn motion_allowed() -> bool {
    let mut enabled = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    enabled.as_bool()
}

pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Overshoots a little, then settles: for things that pop in.
pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (c1, c3) = (1.70158, 2.70158);
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// A critically damped spring toward a moving target.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    pub pos: f32,
    vel: f32,
    started: bool,
}

impl Spring {
    pub fn step(&mut self, target: f32, dt: f32, stiffness: f32) -> f32 {
        if !self.started {
            *self = Self { pos: target, vel: 0.0, started: true };
            return target;
        }
        // Semi-implicit Euler in small slices keeps a long frame stable.
        let damping = 2.0 * stiffness.sqrt();
        let mut left = dt.min(0.25);
        while left > 0.0 {
            let h = left.min(1.0 / 120.0);
            let accel = stiffness * (target - self.pos) - damping * self.vel;
            self.vel += accel * h;
            self.pos += self.vel * h;
            left -= h;
        }
        if (target - self.pos).abs() < 1e-4 && self.vel.abs() < 1e-3 {
            self.pos = target;
            self.vel = 0.0;
        }
        self.pos
    }

    pub fn settled(&self, target: f32) -> bool {
        (target - self.pos).abs() < 1e-3 && self.vel.abs() < 1e-2
    }
}

/// Springs and first-seen times by key, kept across frames.
#[derive(Default)]
pub struct Motion {
    springs: HashMap<String, Spring>,
    seen: HashMap<String, f32>,
    pub now: f32,
    pub dt: f32,
    /// False when the person turned animations off: everything snaps.
    pub enabled: bool,
    /// Set while any spring is still travelling, so the card keeps repainting.
    pub busy: bool,
}

impl Motion {
    pub fn frame(&mut self, now: f32, dt: f32, enabled: bool) {
        self.now = now;
        self.dt = dt;
        self.enabled = enabled;
        self.busy = false;
    }

    /// The value of spring `key` this frame, moving toward `target`.
    pub fn spring(&mut self, key: &str, target: f32, stiffness: f32) -> f32 {
        let spring = self.springs.entry(key.to_string()).or_default();
        if !self.enabled {
            *spring = Spring { pos: target, vel: 0.0, started: true };
            return target;
        }
        let value = spring.step(target, self.dt, stiffness);
        if !spring.settled(target) {
            self.busy = true;
        }
        value
    }

    pub fn peek(&self, key: &str) -> Option<f32> {
        self.springs.get(key).map(|s| s.pos)
    }

    /// Moves a spring and its target frame by `by`, keeping its speed (a digit wrapping).
    pub fn shift(&mut self, key: &str, by: f32) {
        if let Some(spring) = self.springs.get_mut(key) {
            spring.pos += by;
        }
    }

    /// Seconds since `key` was first seen (0 on its first frame).
    pub fn age(&mut self, key: &str) -> f32 {
        let now = self.now;
        let first = *self.seen.entry(key.to_string()).or_insert(now);
        let age = now - first;
        if age < 1.0 && self.enabled {
            self.busy = true;
        }
        if self.enabled { age } else { 10.0 }
    }

    /// Forget keys that were not touched for a while (rows that scrolled away).
    pub fn sweep(&mut self) {
        if self.seen.len() > 400 {
            let now = self.now;
            self.seen.retain(|_, first| now - *first < 600.0);
        }
    }
}

struct Particle {
    pos: Pos2,
    vel: Vec2,
    spin: f32,
    angle: f32,
    size: Vec2,
    color: Color32,
    life: f32,
}

/// Confetti for a finished plan.
#[derive(Default)]
pub struct Confetti {
    parts: Vec<Particle>,
    seed: u32,
}

impl Confetti {
    fn rand(&mut self) -> f32 {
        // xorshift: plenty for confetti.
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed % 10_000) as f32 / 10_000.0
    }

    pub fn burst(&mut self, at: Pos2, colors: &[Color32]) {
        self.seed = self.seed.max(0x9E37_79B9);
        for i in 0..46 {
            let angle = -std::f32::consts::FRAC_PI_2 + (self.rand() - 0.5) * 2.4;
            let speed = 90.0 + self.rand() * 150.0;
            let color = colors[i % colors.len()];
            let size = Vec2::new(3.0 + self.rand() * 3.0, 2.0 + self.rand() * 2.0);
            let spin = (self.rand() - 0.5) * 16.0;
            let life = 1.6 + self.rand() * 0.6;
            self.parts.push(Particle {
                pos: at,
                vel: Vec2::new(angle.cos() * speed, angle.sin() * speed),
                spin,
                angle: 0.0,
                size,
                color,
                life,
            });
        }
    }

    pub fn is_active(&self) -> bool {
        !self.parts.is_empty()
    }

    pub fn paint(&mut self, painter: &Painter, dt: f32, bounds: Rect) {
        for p in &mut self.parts {
            p.vel.y += 260.0 * dt;
            p.vel *= 1.0 - 0.9 * dt;
            p.pos += p.vel * dt;
            p.angle += p.spin * dt;
            p.life -= dt;
            let alpha = (p.life / 0.5).clamp(0.0, 1.0);
            let (s, c) = p.angle.sin_cos();
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
                let v = Vec2::new(x * p.size.x / 2.0, y * p.size.y / 2.0);
                p.pos + Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
            });
            painter.add(eframe::egui::Shape::convex_polygon(
                corners.to_vec(),
                p.color.gamma_multiply(alpha),
                eframe::egui::Stroke::NONE,
            ));
        }
        self.parts.retain(|p| p.life > 0.0 && p.pos.y < bounds.bottom() + 20.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles_on_target() {
        let mut spring = Spring::default();
        spring.step(0.0, 0.016, 120.0);
        for _ in 0..240 {
            spring.step(1.0, 1.0 / 60.0, 120.0);
        }
        assert!(spring.settled(1.0), "pos {}", spring.pos);
    }

    #[test]
    fn easing_ends_where_it_should() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert!((ease_out_cubic(1.0) - 1.0).abs() < 1e-6);
        assert!((ease_out_back(1.0) - 1.0).abs() < 1e-5);
        assert!(ease_out_back(0.7) > 1.0, "overshoots");
    }
}
