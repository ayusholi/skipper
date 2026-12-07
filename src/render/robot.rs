//! Skipper himself, drawn with vector shapes in a 120×120 logical box.

//!
//! Personality lives in the asymmetry: one eye half-lidded, the other eyebrow
//! cocked, and a lopsided smirk. Default expression: "unimpressed, but amused".

use std::collections::HashMap;

use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LinearGradient, Paint, Path, PathBuilder,
    Pixmap, Point, RadialGradient, Shader, SpreadMode, Stroke, Transform,
};

use crate::animation::{Expression, Pose};

// Palette.
const OUTLINE: Color = rgb(0x1b, 0x24, 0x30);
const STEEL_LIGHT: Color = rgb(0xa9, 0xbc, 0xcf);
const STEEL_DARK: Color = rgb(0x62, 0x77, 0x8e);
const STEEL_SHADOW: Color = rgb(0x3c, 0x4a, 0x5a);
const SCREEN_TOP: Color = rgb(0x18, 0x25, 0x30);
const SCREEN_BOTTOM: Color = rgb(0x0a, 0x10, 0x16);
const GLOW: Color = rgb(0x72, 0xf5, 0xd6);
const AMBER: Color = rgb(0xff, 0xb2, 0x38);
const AMBER_HOT: Color = rgb(0xff, 0xe8, 0xb0);

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    // SAFETY: every component is u8/255, so always within 0.0..=1.0.
    unsafe { Color::from_rgba_unchecked(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0) }
}

fn with_alpha(c: Color, a: f32) -> Color {
    let mut c = c;
    c.set_alpha(a);
    c
}

/// Eye geometry, logical px.
const EYE_W: f32 = 14.0;
const EYE_H: f32 = 16.0;
const LEFT_EYE: (f32, f32) = (44.0, 59.0);
const RIGHT_EYE: (f32, f32) = (76.0, 59.0);
/// How far the smug right eyelid droops (fraction of eye height).
const RIGHT_LID: f32 = 0.4;
/// Distance between tread cleats, logical px. The tread pattern repeats every cleat.
pub const TREAD_SPACING: f32 = 6.0;
const TREAD_LEFT: f32 = 27.0;
const TREAD_RIGHT: f32 = 93.0;
/// Extra sideways sway of the antenna tip relative to the head's own lag.
const ANTENNA_SWAY: f32 = 0.7;
/// Max cached sprites (each is one full frame) before the cache is flushed.
const SPRITE_CACHE_MAX: usize = 32;

/// Reference renderer (tests and previews): draw Skipper into `pm` from scratch.
#[cfg(test)]
pub fn draw_robot(pm: &mut Pixmap, pose: &Pose, scale: f32) {
    pm.fill(Color::TRANSPARENT);
    draw_shadow(pm, pose.bob, scale, BlendMode::SourceOver);
    let ts = Transform::from_scale(scale, scale).pre_translate(0.0, pose.bob);
    draw_figure(pm, pose, ts);
}

/// What changes on screen between frames: bob, head offset and tread position in
/// whole physical px, eye openness in 5% steps, gaze in 10% steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameKey {
    bob_px: i32,
    head_px: (i32, i32),
    tread_px: i32,
    eye: i32,
    look: (i32, i32),
    expression: Expression,
    mouth: i32,
}

/// Everything about a frame except its vertical bob (the blit handles that).
type SpriteKey = (i32, (i32, i32), i32, Expression, i32);

impl FrameKey {
    fn sprite(self) -> SpriteKey {
        (
            self.eye,
            self.look,
            self.tread_px,
            self.expression,
            self.mouth,
        )
    }
}

/// Fast path for the animation loop: when the head is centred, the figure is rendered
/// once per eye/gaze/tread state and then copied at the bob offset, so an idle frame
/// is a shadow plus one blit. While the head is swinging we draw from scratch.
pub struct RobotRenderer {
    scale: f32,
    sprites: HashMap<SpriteKey, Pixmap>,
}

impl RobotRenderer {
    pub fn new(scale: f32) -> RobotRenderer {
        RobotRenderer {
            scale,
            sprites: HashMap::new(),
        }
    }

    pub fn key(&self, pose: &Pose) -> FrameKey {
        let q = |v: f32, steps: f32| (v * steps).round() as i32;
        let spacing_px = q(TREAD_SPACING, self.scale);
        FrameKey {
            bob_px: q(pose.bob, self.scale),
            head_px: (q(pose.head.0, self.scale), q(pose.head.1, self.scale)),
            tread_px: q(pose.tread, self.scale).rem_euclid(spacing_px),
            eye: q(pose.eye_open, 20.0),
            look: (q(pose.look.0, 10.0), q(pose.look.1, 10.0)),
            expression: pose.expression,
            mouth: q(pose.mouth, 10.0),
        }
    }

    /// The pose this key stands for (everything snapped to what's actually drawn).
    fn snapped(&self, key: FrameKey) -> Pose {
        let s = self.scale;
        Pose {
            eye_open: key.eye as f32 / 20.0,
            look: (key.look.0 as f32 / 10.0, key.look.1 as f32 / 10.0),
            bob: key.bob_px as f32 / s,
            head: (key.head_px.0 as f32 / s, key.head_px.1 as f32 / s),
            tread: key.tread_px as f32 / s,
            expression: key.expression,
            mouth: key.mouth as f32 / 10.0,
        }
    }

    /// Render `pose` into `pm`, bob snapped to whole physical pixels.
    pub fn render(&mut self, pm: &mut Pixmap, pose: &Pose) {
        let key = self.key(pose);
        let scale = self.scale;
        let snapped = self.snapped(key);
        if key.head_px != (0, 0) {
            // Head mid-swing: changes every frame, not worth caching.
            pm.fill(Color::TRANSPARENT);
            draw_shadow(pm, snapped.bob, scale, BlendMode::SourceOver);
            let ts = Transform::from_scale(scale, scale).pre_translate(0.0, snapped.bob);
            draw_figure(pm, &snapped, ts);
            return;
        }
        if self.sprites.len() >= SPRITE_CACHE_MAX && !self.sprites.contains_key(&key.sprite()) {
            self.sprites.clear();
        }
        let sprite = self.sprites.entry(key.sprite()).or_insert_with(|| {
            let mut sp = Pixmap::new(pm.width(), pm.height()).expect("pixmap size is non-zero");
            let unbobbed = Pose {
                bob: 0.0,
                ..snapped
            };
            draw_figure(&mut sp, &unbobbed, Transform::from_scale(scale, scale));
            sp
        });
        shift_rows(sprite, pm, key.bob_px);
        // Shadow goes *under* the figure, touching only its own small area.
        draw_shadow(
            pm,
            key.bob_px as f32 / scale,
            scale,
            BlendMode::DestinationOver,
        );
    }
}

/// Ground shadow stays put; it grows a little as Skipper sinks toward it.
fn draw_shadow(pm: &mut Pixmap, bob: f32, scale: f32, blend_mode: BlendMode) {
    let rx = 32.0 + bob;
    if let Some(r) = tiny_skia::Rect::from_xywh(60.0 - rx, 112.0, rx * 2.0, 6.5)
        && let Some(p) = PathBuilder::from_oval(r)
    {
        let paint = Paint {
            shader: solid(Color::from_rgba8(0, 0, 0, 55)),
            anti_alias: true,
            blend_mode,
            ..Paint::default()
        };
        pm.fill_path(
            &p,
            &paint,
            FillRule::Winding,
            Transform::from_scale(scale, scale),
            None,
        );
    }
}

/// Copy `src` into `dst` moved down by `dy` rows (up if negative); uncovered rows are cleared.
fn shift_rows(src: &Pixmap, dst: &mut Pixmap, dy: i32) {
    let row = src.width() as usize * 4;
    let h = src.height() as i32;
    let (s, d) = (src.data(), dst.data_mut());
    for y in 0..h {
        let sy = y - dy;
        let out = &mut d[y as usize * row..][..row];
        if (0..h).contains(&sy) {
            out.copy_from_slice(&s[sy as usize * row..][..row]);
        } else {
            out.fill(0);
        }
    }
}

fn draw_figure(pm: &mut Pixmap, pose: &Pose, ts: Transform) {
    draw_body(pm, pose.tread, ts);
    // Head, antenna and face hang on the springy neck.
    let head_ts = ts.pre_translate(pose.head.0, pose.head.1);
    draw_antenna(pm, pose.head.0 * ANTENNA_SWAY, head_ts);
    draw_head(pm, head_ts);
    draw_face(pm, pose, head_ts);
}

fn draw_body(pm: &mut Pixmap, tread: f32, ts: Transform) {
    // Torso: a sturdy little box, nearly as wide as the face screen.
    let torso = rrect(29.0, 88.0, 62.0, 24.0, 10.0);
    fill(pm, &torso, vgrad(88.0, 112.0, STEEL_DARK, STEEL_SHADOW), ts);
    // Top-edge sheen so it reads as a rounded shoulder line.
    stroke(
        pm,
        &line(37.0, 91.5, 60.0, 91.5),
        with_alpha(Color::WHITE, 0.25),
        1.6,
        ts,
    );
    stroke(pm, &torso, OUTLINE, 2.2, ts);
    // Vent slots.
    for i in 0..3 {
        let y = 94.5 + i as f32 * 3.6;
        stroke(
            pm,
            &line(38.0, y, 52.0, y),
            with_alpha(OUTLINE, 0.7),
            1.8,
            ts,
        );
    }
    // Status LED.
    if let Some(p) = PathBuilder::from_circle(79.0, 98.0, 2.6) {
        fill(pm, &p, solid(AMBER), ts);
        stroke(pm, &p, with_alpha(OUTLINE, 0.6), 1.0, ts);
    }
    draw_tread(pm, tread, ts);
    // Neck.
    let neck = rrect(50.0, 84.0, 20.0, 7.0, 2.0);
    fill(pm, &neck, solid(STEEL_SHADOW), ts);
    stroke(pm, &neck, OUTLINE, 1.6, ts);
}

/// Rubber tread band along the bottom; cleats scroll with horizontal travel.
fn draw_tread(pm: &mut Pixmap, tread: f32, ts: Transform) {
    let (top, h) = (104.0, 9.5);
    let band = rrect(TREAD_LEFT, top, TREAD_RIGHT - TREAD_LEFT, h, h / 2.0);
    fill(
        pm,
        &band,
        vgrad(top, top + h, rgb(0x33, 0x3c, 0x48), rgb(0x1e, 0x25, 0x2e)),
        ts,
    );
    // Cleats, fading out where the band curves round at each end.
    let phase = tread.rem_euclid(TREAD_SPACING);
    let mut x = TREAD_LEFT + phase - TREAD_SPACING;
    while x < TREAD_RIGHT {
        let edge = (x - TREAD_LEFT).min(TREAD_RIGHT - x);
        let a = ((edge - 2.5) / 5.0).clamp(0.0, 1.0);
        if a > 0.0 {
            let cleat = line(x, top + 2.2, x, top + h - 2.2);
            stroke(pm, &cleat, with_alpha(rgb(0x5a, 0x68, 0x78), a), 2.0, ts);
        }
        x += TREAD_SPACING;
    }
    stroke(pm, &band, OUTLINE, 2.0, ts);
}

/// `sway`: extra sideways offset of the bulb (logical px), so the antenna whips.
fn draw_antenna(pm: &mut Pixmap, sway: f32, ts: Transform) {
    // Base cap.
    let cap = rrect(54.0, 24.0, 12.0, 6.0, 2.0);
    fill(pm, &cap, solid(STEEL_SHADOW), ts);
    stroke(pm, &cap, OUTLINE, 1.6, ts);
    // Slightly bent stalk, like it's been sat on once.
    let mut pb = PathBuilder::new();
    pb.move_to(60.0, 25.0);
    pb.cubic_to(60.0, 19.0, 66.5 + sway * 0.5, 18.0, 64.5 + sway, 13.0);
    if let Some(p) = pb.finish() {
        stroke(pm, &p, OUTLINE, 2.6, ts);
    }
    // Bulb with a warm glow.
    let (bx, by) = (64.5 + sway, 10.5 + sway.abs() * 0.15);
    if let Some(halo) = PathBuilder::from_circle(bx, by, 8.5) {
        let shader = RadialGradient::new(
            Point::from_xy(bx, by),
            0.0,
            Point::from_xy(bx, by),
            8.5,
            vec![
                GradientStop::new(0.0, with_alpha(AMBER, 0.55)),
                GradientStop::new(1.0, with_alpha(AMBER, 0.0)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        );
        if let Some(s) = shader {
            fill(pm, &halo, s, ts);
        }
    }
    if let Some(bulb) = PathBuilder::from_circle(bx, by, 4.6) {
        let shader = RadialGradient::new(
            Point::from_xy(bx - 1.5, by - 1.5),
            0.0,
            Point::from_xy(bx - 1.5, by - 1.5),
            5.5,
            vec![
                GradientStop::new(0.0, AMBER_HOT),
                GradientStop::new(1.0, AMBER),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        );
        fill(pm, &bulb, shader.unwrap_or(solid(AMBER)), ts);
        stroke(pm, &bulb, OUTLINE, 1.6, ts);
    }
}

fn draw_head(pm: &mut Pixmap, ts: Transform) {
    // Ear bolts behind the head.
    for x in [12.0, 101.0] {
        let ear = rrect(x, 47.0, 7.0, 20.0, 3.0);
        fill(pm, &ear, solid(STEEL_SHADOW), ts);
        stroke(pm, &ear, OUTLINE, 1.8, ts);
    }

    let head = rrect(18.0, 28.0, 84.0, 60.0, 13.0);
    fill(pm, &head, vgrad(28.0, 88.0, STEEL_LIGHT, STEEL_DARK), ts);
    // Top-left sheen.
    stroke(
        pm,
        &line(27.0, 33.5, 58.0, 33.5),
        with_alpha(Color::WHITE, 0.45),
        2.2,
        ts,
    );
    // Battle scuffs, top right.
    stroke(
        pm,
        &line(87.0, 34.0, 93.0, 39.0),
        with_alpha(OUTLINE, 0.35),
        1.2,
        ts,
    );
    stroke(
        pm,
        &line(91.0, 33.0, 96.0, 37.5),
        with_alpha(OUTLINE, 0.25),
        1.0,
        ts,
    );
    // Rivets.
    for x in [24.0, 96.0] {
        if let Some(p) = PathBuilder::from_circle(x, 83.0, 1.6) {
            fill(pm, &p, solid(STEEL_SHADOW), ts);
        }
    }
    stroke(pm, &head, OUTLINE, 2.6, ts);

    // Face screen.
    let screen = rrect(26.0, 40.0, 68.0, 40.0, 9.0);
    fill(
        pm,
        &screen,
        vgrad(40.0, 80.0, SCREEN_TOP, SCREEN_BOTTOM),
        ts,
    );
    stroke(pm, &screen, rgb(0x2b, 0x3a, 0x48), 1.6, ts);
}

fn draw_face(pm: &mut Pixmap, pose: &Pose, ts: Transform) {
    let open = pose.eye_open.clamp(0.0, 1.0);
    let (lx, ly) = (
        pose.look.0.clamp(-1.0, 1.0) * 3.0,
        pose.look.1.clamp(-1.0, 1.0) * 2.0,
    );
    let face = ts.pre_translate(lx, ly);

    // Left eye: wide open, eyebrow cocked up.
    draw_eye(pm, LEFT_EYE, 0.0, open, face, true);
    let mut brow = PathBuilder::new();
    brow.move_to(36.5, 49.0);
    brow.quad_to(41.0, 41.0, 51.5, 45.5);
    if let Some(p) = brow.finish() {
        glow_stroke(pm, &p, 2.2, face);
    }

    // Right eye: half-lidded, with a flat, slightly tilted lid line. Smug.
    draw_eye(pm, RIGHT_EYE, RIGHT_LID, open, face, false);
    let lid_y = RIGHT_EYE.1 - EYE_H / 2.0 + EYE_H * RIGHT_LID;
    glow_stroke(pm, &line(68.0, lid_y - 3.0, 85.0, lid_y - 1.5), 2.2, face);

    match pose.expression {
        Expression::Smug => draw_smirk(pm, face),
        Expression::Talking => draw_talking_mouth(pm, pose.mouth, face),
    }
}

/// Lopsided smirk, pulled up on the right, with a little dimple tick.
fn draw_smirk(pm: &mut Pixmap, ts: Transform) {
    let mut mouth = PathBuilder::new();
    mouth.move_to(52.0, 73.5);
    mouth.cubic_to(56.0, 76.0, 63.0, 76.0, 68.5, 71.5);
    if let Some(p) = mouth.finish() {
        glow_stroke(pm, &p, 2.2, ts);
    }
    glow_stroke(pm, &line(68.5, 71.5, 70.5, 69.8), 1.5, ts);
}

/// Open, slightly off-centre mouth; `open` 0 = shut line, 1 = wide.
fn draw_talking_mouth(pm: &mut Pixmap, open: f32, ts: Transform) {
    let open = open.clamp(0.0, 1.0);
    let (cx, cy, w) = (61.5, 73.0, 14.0);
    let h = 2.0 + 8.0 * open;
    if h < 3.0 {
        glow_stroke(pm, &line(cx - w / 2.0, cy, cx + w / 2.0, cy - 1.0), 2.2, ts);
        return;
    }
    let m = rrect(cx - w / 2.0, cy - h / 2.0, w, h, (h / 2.0).min(5.0));
    fill(pm, &m, solid(with_alpha(GLOW, 0.35)), ts);
    glow_stroke(pm, &m, 2.0, ts);
}

/// A glowing screen-eye. `lid` hides the top fraction; `open` closes it from the top.
fn draw_eye(
    pm: &mut Pixmap,
    (cx, cy): (f32, f32),
    lid: f32,
    open: f32,
    ts: Transform,
    sparkle: bool,
) {
    let bottom = cy + EYE_H / 2.0;
    let visible = EYE_H * (1.0 - lid) * open;
    if visible < 2.0 {
        // Closed: a short glowing line where the eye sits.
        glow_stroke(
            pm,
            &line(
                cx - EYE_W / 2.0 + 1.0,
                bottom - 2.0,
                cx + EYE_W / 2.0 - 1.0,
                bottom - 2.0,
            ),
            2.2,
            ts,
        );
        return;
    }
    let top = bottom - visible;
    let r = (visible / 2.0).min(5.5);
    // Soft halo: two faint, rounder layers so it reads as light, not a box.
    for (grow, a) in [(3.0, 0.07), (1.5, 0.12)] {
        let halo = rrect(
            cx - EYE_W / 2.0 - grow,
            top - grow,
            EYE_W + grow * 2.0,
            visible + grow * 2.0,
            r + grow,
        );
        fill(pm, &halo, solid(with_alpha(GLOW, a)), ts);
    }
    let eye = rrect(cx - EYE_W / 2.0, top, EYE_W, visible, r);
    fill(pm, &eye, solid(GLOW), ts);
    if sparkle
        && visible > 8.0
        && let Some(p) = PathBuilder::from_circle(cx - 2.5, top + 4.0, 1.8)
    {
        fill(pm, &p, solid(with_alpha(Color::WHITE, 0.9)), ts);
    }
}

// ---- small drawing helpers -------------------------------------------------

fn solid(c: Color) -> Shader<'static> {
    Shader::SolidColor(c)
}

fn vgrad(y0: f32, y1: f32, top: Color, bottom: Color) -> Shader<'static> {
    LinearGradient::new(
        Point::from_xy(0.0, y0),
        Point::from_xy(0.0, y1),
        vec![GradientStop::new(0.0, top), GradientStop::new(1.0, bottom)],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap_or(Shader::SolidColor(bottom))
}

fn fill(pm: &mut Pixmap, path: &Path, shader: Shader<'static>, ts: Transform) {
    let paint = Paint {
        shader,
        anti_alias: true,
        ..Paint::default()
    };
    pm.fill_path(path, &paint, FillRule::Winding, ts, None);
}

fn stroke(pm: &mut Pixmap, path: &Path, color: Color, width: f32, ts: Transform) {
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

/// A stroke with a soft glow underneath, for the face screen.
fn glow_stroke(pm: &mut Pixmap, path: &Path, width: f32, ts: Transform) {
    stroke(pm, path, with_alpha(GLOW, 0.2), width + 3.5, ts);
    stroke(pm, path, GLOW, width, ts);
}

fn line(x0: f32, y0: f32, x1: f32, y1: f32) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    pb.finish().expect("two distinct points make a path")
}

/// Rounded rectangle path (cubic-approximated corners).
fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(pm: &Pixmap, x: u32, y: u32) -> u8 {
        pm.pixel(x, y).unwrap().alpha()
    }

    #[test]
    fn robot_corners_transparent_center_opaque() {
        let mut pm = Pixmap::new(240, 240).unwrap();
        draw_robot(&mut pm, &Pose::rest(), 2.0);
        for (x, y) in [(0, 0), (239, 0), (0, 239), (239, 239)] {
            assert_eq!(alpha(&pm, x, y), 0, "corner ({x},{y}) should be clear");
        }
        assert_eq!(alpha(&pm, 120, 120), 255, "face should be opaque");
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/x.png cargo test preview -- --ignored`
    #[test]
    #[ignore]
    fn preview_png() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let mut pm = Pixmap::new(480, 480).unwrap();
        draw_robot(&mut pm, &Pose::rest(), 4.0);
        pm.save_png(&path).unwrap();
        let swing = Pose {
            head: (-6.0, 1.5),
            tread: 3.0,
            ..Pose::rest()
        };
        draw_robot(&mut pm, &swing, 4.0);
        pm.save_png(path.replace(".png", "-moving.png")).unwrap();
    }

    #[test]
    fn cached_renderer_matches_direct_draw() {
        let mut r = RobotRenderer::new(2.0);
        for pose in [
            Pose::rest(),
            Pose {
                bob: 1.5,
                ..Pose::rest()
            },
            Pose {
                bob: -2.0,
                eye_open: 0.3,
                ..Pose::rest()
            },
            Pose {
                tread: 3.2,
                ..Pose::rest()
            },
            Pose {
                head: (4.3, -1.2),
                tread: -17.0,
                bob: 1.0,
                ..Pose::rest()
            },
        ] {
            let px = |v: f32| (v * 2.0).round() / 2.0;
            let snapped = Pose {
                bob: px(pose.bob),
                eye_open: (pose.eye_open * 20.0).round() / 20.0,
                head: (px(pose.head.0), px(pose.head.1)),
                tread: px(pose.tread),
                ..pose
            };
            let mut direct = Pixmap::new(240, 240).unwrap();
            draw_robot(&mut direct, &snapped, 2.0);
            let mut cached = Pixmap::new(240, 240).unwrap();
            r.render(&mut cached, &pose);
            let worst = direct
                .data()
                .iter()
                .zip(cached.data())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(worst <= 3, "cached frame differs by {worst} for {pose:?}");
        }
    }

    fn render(pose: Pose) -> Pixmap {
        let mut pm = Pixmap::new(240, 240).unwrap();
        draw_robot(&mut pm, &pose, 2.0);
        pm
    }

    #[test]
    fn head_offset_moves_head_not_body() {
        let rest = render(Pose::rest());
        let moved = render(Pose {
            head: (5.0, 0.0),
            ..Pose::rest()
        });
        assert_ne!(rest.data(), moved.data(), "head should move");
        // Torso pixel (logical 34,98) is untouched.
        assert_eq!(rest.pixel(68, 196), moved.pixel(68, 196));
    }

    #[test]
    fn talking_mouth_opens() {
        let talk = |mouth| {
            render(Pose {
                expression: Expression::Talking,
                mouth,
                ..Pose::rest()
            })
        };
        let glow = |pm: &Pixmap| {
            pm.pixels()
                .iter()
                .filter(|p| p.green() > 200 && p.red() < 160)
                .count()
        };
        let (smug, shut, open) = (render(Pose::rest()), talk(0.0), talk(1.0));
        assert_ne!(
            smug.data(),
            shut.data(),
            "talking face differs from the smirk"
        );
        assert!(glow(&open) > glow(&shut), "an open mouth shows more glow");
    }

    #[test]
    fn tread_scrolls_and_repeats() {
        let a = render(Pose::rest());
        let b = render(Pose {
            tread: 3.0,
            ..Pose::rest()
        });
        let c = render(Pose {
            tread: TREAD_SPACING,
            ..Pose::rest()
        });
        let d = render(Pose {
            tread: -TREAD_SPACING * 7.0,
            ..Pose::rest()
        });
        assert_ne!(a.data(), b.data(), "moving should scroll the tread");
        assert_eq!(a.data(), c.data(), "one full cleat later looks the same");
        assert_eq!(a.data(), d.data(), "backwards works too");
    }

    #[test]
    fn closed_eyes_draw_less_glow() {
        let lit = |eye_open| {
            let mut pm = Pixmap::new(240, 240).unwrap();
            draw_robot(
                &mut pm,
                &Pose {
                    eye_open,
                    ..Pose::rest()
                },
                2.0,
            );
            pm.pixels()
                .iter()
                .filter(|p| p.green() > 200 && p.red() < 160)
                .count()
        };
        assert!(
            lit(0.0) < lit(1.0),
            "closing the eyes should hide glow pixels"
        );
    }
}

#[cfg(test)]
mod bench {
    use super::*;
    /// `cargo test --release bench_draw -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_draw() {
        let mut pm = Pixmap::new(240, 240).unwrap();
        let t = std::time::Instant::now();
        for _ in 0..200 {
            draw_robot(&mut pm, &Pose::rest(), 2.0);
        }
        eprintln!("draw_robot: {:?} per frame", t.elapsed() / 200);
        let mut r = RobotRenderer::new(2.0);
        let t = std::time::Instant::now();
        for i in 0..200 {
            r.render(
                &mut pm,
                &Pose {
                    bob: (i % 9) as f32 * 0.5 - 2.0,
                    ..Pose::rest()
                },
            );
        }
        eprintln!("RobotRenderer: {:?} per frame", t.elapsed() / 200);
    }
}
