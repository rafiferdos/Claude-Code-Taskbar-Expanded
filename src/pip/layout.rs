//! Size tiers. Every tier is dense; a bigger window adds sections rather than
//! spreading the same ones out.

use eframe::egui::{Pos2, Rect, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Track, step, clock, now-line, mix bar.
    Xs,
    /// Adds the stat strip, recent activity, limits and system.
    S,
    /// Plan and activity side by side, work mix, files, limits.
    M,
    /// Adds subagents, sessions, kind bars and system charts.
    L,
}

pub fn tier(size: Vec2) -> Tier {
    let (w, h) = (size.x, size.y);
    if w < 340.0 || h < 150.0 {
        Tier::Xs
    } else if w < 520.0 || h < 260.0 {
        Tier::S
    } else if w < 780.0 || h < 420.0 {
        Tier::M
    } else {
        Tier::L
    }
}

pub struct Scale {
    pub pad: f32,
    pub gap: f32,
    pub track_h: f32,
    pub pip_px: f32,
    pub title: f32,
    pub clock: f32,
    pub hero_h: f32,
}

pub fn scale(tier: Tier) -> Scale {
    match tier {
        Tier::Xs => Scale { pad: 10.0, gap: 6.0, track_h: 38.0, pip_px: 2.0, title: 15.0, clock: 24.0, hero_h: 54.0 },
        Tier::S => Scale { pad: 14.0, gap: 10.0, track_h: 44.0, pip_px: 2.0, title: 18.0, clock: 34.0, hero_h: 66.0 },
        Tier::M => Scale { pad: 16.0, gap: 12.0, track_h: 54.0, pip_px: 3.0, title: 21.0, clock: 42.0, hero_h: 78.0 },
        Tier::L => Scale { pad: 18.0, gap: 12.0, track_h: 58.0, pip_px: 3.0, title: 24.0, clock: 50.0, hero_h: 88.0 },
    }
}

/// Splits `rect` into `n` columns with `gap` between them, by weight.
pub fn columns(rect: Rect, weights: &[f32], gap: f32) -> Vec<Rect> {
    let total: f32 = weights.iter().sum();
    let free = rect.width() - gap * (weights.len() as f32 - 1.0);
    let mut x = rect.left();
    weights
        .iter()
        .map(|w| {
            let width = free * w / total;
            let r = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(width, rect.height()));
            x += width + gap;
            r
        })
        .collect()
}

/// Takes `h` off the top of `rect` (and the gap after it), if it fits.
pub fn take_top(rect: &mut Rect, h: f32, gap: f32) -> Option<Rect> {
    if rect.height() < h {
        return None;
    }
    let top = Rect::from_min_size(rect.min, Vec2::new(rect.width(), h));
    rect.min.y += h + gap;
    Some(top)
}

/// Takes `h` off the bottom of `rect` (and the gap before it), if it fits.
pub fn take_bottom(rect: &mut Rect, h: f32, gap: f32) -> Option<Rect> {
    if rect.height() < h {
        return None;
    }
    let bottom = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - h), rect.max);
    rect.max.y -= h + gap;
    Some(bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_follow_window_size() {
        assert_eq!(tier(Vec2::new(320.0, 130.0)), Tier::Xs);
        assert_eq!(tier(Vec2::new(460.0, 250.0)), Tier::S);
        assert_eq!(tier(Vec2::new(700.0, 360.0)), Tier::M);
        assert_eq!(tier(Vec2::new(960.0, 520.0)), Tier::L);
        assert_eq!(tier(Vec2::new(960.0, 200.0)), Tier::S, "short and wide stays compact");
    }

    #[test]
    fn columns_tile_without_overlap() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 100.0));
        let cols = columns(rect, &[1.0, 2.0, 1.0], 10.0);
        assert_eq!(cols.len(), 3);
        for pair in cols.windows(2) {
            assert!((pair[1].left() - pair[0].right() - 10.0).abs() < 1e-3);
        }
        assert!((cols[2].right() - 500.0).abs() < 1e-3);
        let mut area = rect;
        assert!(take_top(&mut area, 30.0, 5.0).is_some());
        assert!((area.top() - 35.0).abs() < 1e-3);
        assert!(take_bottom(&mut area, 100.0, 5.0).is_none());
    }
}
