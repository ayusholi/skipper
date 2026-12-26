//! Shared palette and small drawing helpers for Skipper's renderers.

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LinearGradient, Paint, Path, PathBuilder, Pixmap,
    Point, Shader, SpreadMode, Stroke, Transform,
};

// Palette.
pub(crate) const OUTLINE: Color = rgb(0x1b, 0x24, 0x30);
pub(crate) const STEEL_LIGHT: Color = rgb(0xa9, 0xbc, 0xcf);
pub(crate) const STEEL_DARK: Color = rgb(0x62, 0x77, 0x8e);
pub(crate) const STEEL_SHADOW: Color = rgb(0x3c, 0x4a, 0x5a);
/// Worn work-bot paint: yellow over ochre, rubbed through to bare steel, with rust.
pub(crate) const PAINT: Color = rgb(0xd9, 0xa5, 0x31);
pub(crate) const PAINT_SHADE: Color = rgb(0xa8, 0x74, 0x1f);
pub(crate) const BARE: Color = rgb(0x8c, 0x92, 0x98);
pub(crate) const RUST: Color = rgb(0x8a, 0x4a, 0x24);
pub(crate) const RUST_DARK: Color = rgb(0x5c, 0x2e, 0x17);
pub(crate) const SCREEN_TOP: Color = rgb(0x18, 0x25, 0x30);
pub(crate) const SCREEN_BOTTOM: Color = rgb(0x0a, 0x10, 0x16);
pub(crate) const GLOW: Color = rgb(0x72, 0xf5, 0xd6);
pub(crate) const AMBER: Color = rgb(0xff, 0xb2, 0x38);
pub(crate) const AMBER_HOT: Color = rgb(0xff, 0xe8, 0xb0);
pub(crate) const ALERT: Color = rgb(0xff, 0x5a, 0x4f);
pub(crate) const BOLT: Color = rgb(0xff, 0xd2, 0x3f);

pub(crate) const fn rgb(r: u8, g: u8, b: u8) -> Color {
    // SAFETY: every component is u8/255, so always within 0.0..=1.0.
    unsafe { Color::from_rgba_unchecked(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0) }
}

pub(crate) fn with_alpha(c: Color, a: f32) -> Color {
    let mut c = c;
    c.set_alpha(a);
    c
}

pub(crate) fn solid(c: Color) -> Shader<'static> {
    Shader::SolidColor(c)
}

pub(crate) fn vgrad(y0: f32, y1: f32, top: Color, bottom: Color) -> Shader<'static> {
    LinearGradient::new(
        Point::from_xy(0.0, y0),
        Point::from_xy(0.0, y1),
        vec![GradientStop::new(0.0, top), GradientStop::new(1.0, bottom)],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap_or(Shader::SolidColor(bottom))
}

pub(crate) fn fill(pm: &mut Pixmap, path: &Path, shader: Shader<'static>, ts: Transform) {
    let paint = Paint {
        shader,
        anti_alias: true,
        ..Paint::default()
    };
    pm.fill_path(path, &paint, FillRule::Winding, ts, None);
}

pub(crate) fn stroke(pm: &mut Pixmap, path: &Path, color: Color, width: f32, ts: Transform) {
    let paint = Paint {
        shader: solid(color),
        anti_alias: true,
        ..Paint::default()
    };
    let s = Stroke {
        width,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    pm.stroke_path(path, &paint, &s, ts, None);
}

pub(crate) fn line(x0: f32, y0: f32, x1: f32, y1: f32) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    pb.finish().expect("two distinct points make a path")
}

/// Rounded rectangle path (cubic-approximated corners).
pub(crate) fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = r * 0.552_284_8; // circle-to-cubic control distance
    let (x1, y1) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish().expect("rounded rect with positive size")
}

/// Filled circle, for rivets and hubs.
pub(crate) fn dot(pm: &mut Pixmap, x: f32, y: f32, r: f32, color: Color, ts: Transform) {
    if let Some(p) = PathBuilder::from_circle(x, y, r) {
        fill(pm, &p, solid(color), ts);
    }
}

/// Straight lines through `points`, joined up at the end if `closed`.
pub(crate) fn poly(points: &[(f32, f32)], closed: bool) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        pb.line_to(x, y);
    }
    if closed {
        pb.close();
    }
    pb.finish().expect("a few distinct points make a path")
}
