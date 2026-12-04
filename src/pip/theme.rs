//! Design tokens for the progress card.
//!
//! Surfaces and text come from shadcn/ui's "stone" theme (the registry item
//! `@shadcn/theme-stone`), kept as the oklch values the registry publishes and
//! converted here. The kind-of-work colours are the pulse mod's own, so the
//! card and the in-app band read the same.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, Color32, FontFamily, FontId};
use lucide_icons::Icon as LucideIcon;

/// sRGB from an oklch colour (L 0..1, C, hue in degrees).
pub fn oklch(l: f32, c: f32, h: f32) -> Color32 {
    oklch_a(l, c, h, 1.0)
}

pub fn oklch_a(l: f32, c: f32, h: f32, alpha: f32) -> Color32 {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_.powi(3), m_.powi(3), s_.powi(3));
    let r = 4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3;
    let g = -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3;
    let bl = -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3;
    let encode = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        let v = if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    };
    Color32::from_rgba_unmultiplied(encode(r), encode(g), encode(bl), (alpha * 255.0).round() as u8)
}

pub const fn hex(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

/// `a` moved toward `b` by `t`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

/// Darker (`t` < 0) or lighter (`t` > 0), as the pulse mod's `shade`.
pub fn shade(color: Color32, t: f32) -> Color32 {
    if t < 0.0 { mix(color, Color32::BLACK, -t) } else { mix(color, Color32::WHITE, t) }
}

#[derive(Clone, Copy)]
pub struct Tokens {
    pub dark: bool,
    /// The window itself (`card`).
    pub surface: Color32,
    /// Insets: panels, tiles, rails (`muted`).
    pub muted: Color32,
    /// Deepest wells: bar tracks (`background`).
    pub well: Color32,
    pub fg: Color32,
    pub muted_fg: Color32,
    pub ring: Color32,
    pub destructive: Color32,
    pub chart: [Color32; 5],
}

impl Tokens {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                surface: oklch(0.216, 0.006, 56.043),
                muted: oklch(0.268, 0.007, 34.298),
                well: oklch(0.147, 0.004, 49.25),
                fg: oklch(0.985, 0.001, 106.423),
                muted_fg: oklch(0.709, 0.01, 56.259),
                ring: oklch(0.553, 0.013, 58.071),
                destructive: oklch(0.704, 0.191, 22.216),
                chart: CHART,
            }
        } else {
            Self {
                dark,
                surface: oklch(1.0, 0.0, 0.0),
                muted: oklch(0.97, 0.001, 106.424),
                well: oklch(0.923, 0.003, 48.717),
                fg: oklch(0.147, 0.004, 49.25),
                muted_fg: oklch(0.553, 0.013, 58.071),
                ring: oklch(0.709, 0.01, 56.259),
                destructive: oklch(0.577, 0.245, 27.325),
                chart: CHART,
            }
        }
    }
}

/// The stone theme's chart colours (light set; they read on both surfaces).
const CHART: [Color32; 5] = [hex(0xF54A00), hex(0x009689), hex(0x104E64), hex(0xFFB900), hex(0xFE9A00)];

/// shadcn radius scale for `--radius: 0.625rem` (sm and md; the card itself has no border).
pub const R_SM: u8 = 6;
pub const R_MD: u8 = 8;

pub const PLAN: Color32 = hex(0xD97757);
pub const DONE: Color32 = hex(0x4ADE80);
pub const WARN: Color32 = hex(0xFBBF24);

/// Colour, icon and label per kind of work, the same as the pulse mod's CATS.
pub fn kind(cat: &str) -> (Color32, LucideIcon, &'static str) {
    match cat {
        "read" => (hex(0x60A5FA), LucideIcon::FileText, "Read"),
        "search" => (hex(0x22D3EE), LucideIcon::Search, "Search"),
        "edit" => (hex(0x4ADE80), LucideIcon::Pencil, "Edit"),
        "shell" => (hex(0xA78BFA), LucideIcon::Terminal, "Shell"),
        "web" => (hex(0xFBBF24), LucideIcon::Globe, "Web"),
        "agent" => (hex(0xF472B6), LucideIcon::Bot, "Agent"),
        "skill" => (hex(0xE879F9), LucideIcon::Zap, "Skill"),
        "ask" => (hex(0xFDA4AF), LucideIcon::MessageCircleQuestion, "Ask"),
        "plan" => (PLAN, LucideIcon::ListChecks, "Plan"),
        "mcp" => (hex(0x818CF8), LucideIcon::Plug, "MCP"),
        _ => (hex(0x9CA3AF), LucideIcon::CircleDot, "Other"),
    }
}

/// Green under 60 %, amber under 85 %, then red: for meters that fill up.
pub fn meter(percent: f32, t: &Tokens) -> Color32 {
    if percent < 60.0 { DONE } else if percent < 85.0 { WARN } else { t.destructive }
}

static HAS_SEMIBOLD: AtomicBool = AtomicBool::new(false);

/// Segoe UI Semibold, the weight Windows uses for its own headings.
pub fn add_semibold(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let Some(windir) = std::env::var_os("WINDIR") else { return };
    let Ok(bytes) = std::fs::read(PathBuf::from(windir).join("Fonts").join("seguisb.ttf")) else { return };
    ctx.add_font(FontInsert::new(
        "semibold",
        egui::FontData::from_owned(bytes),
        vec![InsertFontFamily { family: FontFamily::Name("semibold".into()), priority: FontPriority::Highest }],
    ));
    HAS_SEMIBOLD.store(true, Ordering::Relaxed);
}

pub fn font(size: f32, strong: bool) -> FontId {
    if strong && HAS_SEMIBOLD.load(Ordering::Relaxed) {
        FontId::new(size, FontFamily::Name("semibold".into()))
    } else {
        FontId::proportional(size)
    }
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("lucide".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_matches_known_srgb() {
        // stone-950 / white / stone-900 from Tailwind's published hex values.
        assert_eq!(oklch(0.147, 0.004, 49.25), hex(0x0C0A09));
        assert_eq!(oklch(1.0, 0.0, 0.0), hex(0xFFFFFF));
        let c = oklch(0.216, 0.006, 56.043);
        assert!((c.r() as i32 - 0x1C).abs() <= 1 && (c.g() as i32 - 0x19).abs() <= 1 && (c.b() as i32 - 0x17).abs() <= 1);
    }
}
