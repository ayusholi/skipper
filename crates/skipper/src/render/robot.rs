//! Skipper himself, drawn with vector shapes in a 120×120 logical box, set inside a
//! roomier window (see [`BOX`] and [`INSET`]).

//!
//! Personality lives in the asymmetry: one eye half-lidded, the other eyebrow
//! cocked, and a lopsided smirk. Default expression: "unimpressed, but amused".

use std::collections::HashMap;

use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, Paint, PathBuilder, Pixmap, Point, RadialGradient,
    SpreadMode, Transform,
};

use super::arm::{self, ArmPose, Side};
use super::corner;
use super::face::draw_face;
use super::paint::*;
use crate::render::animation::{Body, Expression, Facing, Pose};

/// The window, logical px.
pub const BOX: (f32, f32) = (160.0, 140.0);
/// The figure's own box, logical px.
pub const FIGURE: (f32, f32) = (120.0, 120.0);
/// Where the 120×120 figure box sits inside [`BOX`], logical px. Every renderer
/// draws in figure coordinates under this offset.
pub const INSET: (f32, f32) = (20.0, 20.0);

/// Distance between tread cleats, logical px. The tread pattern repeats every cleat.
pub const TREAD_SPACING: f32 = 6.0;
const TREAD_LEFT: f32 = 27.0;
const TREAD_RIGHT: f32 = 93.0;
/// Cleats on the tread loop. The loop is exactly as long as the band, so one lap is
/// `TREAD_CLEATS * TREAD_SPACING` of travel.
pub const TREAD_CLEATS: usize = ((TREAD_RIGHT - TREAD_LEFT) / TREAD_SPACING) as usize;
/// The cleat that isn't there. It rolls round with the tread.
const MISSING_CLEAT: usize = 5;
/// Extra sideways sway of the antenna tip relative to the head's own lag.
const ANTENNA_SWAY: f32 = 0.7;
/// Bend in the antenna stalk, degrees.
const ANTENNA_KINK: f32 = 12.0;
/// Max cached sprites (each is one full frame) before the cache is flushed.
const SPRITE_CACHE_MAX: usize = 32;

/// Reference renderer (tests and previews): draw Skipper into `pm` from scratch.
#[cfg(test)]
pub fn draw_robot(pm: &mut Pixmap, pose: &Pose, scale: f32) {
    pm.fill(Color::TRANSPARENT);
    draw_shadow(pm, pose.bob, scale, BlendMode::SourceOver);
    let ts = figure_ts(scale).pre_translate(0.0, pose.bob);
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
    from: Expression,
    blend: u8,
    mouth: i32,
    frame: u8,
    crackle: u8,
    /// Bolt progress in 1/60ths, if one is falling.
    bolt: Option<i32>,
    thruster: u8,
    /// Left then right arm.
    arms: [Option<ArmKey>; 2],
    body: BodyKey,
    carry: Option<bool>,
    desk: bool,
}

/// Facing, then head tilt, lean (whole degrees), crouch, lie and spin (5% steps), jolt (whole px).
type BodyKey = (Facing, i32, i32, i32, i32, i32, i32);

/// Side, out ×20, shoulder and elbow in whole degrees, grip ×10.
type ArmKey = (Side, i32, i32, i32, i32);

/// Cross-fade steps drawn between two faces.
const BLEND_STEPS: f32 = 8.0;

/// Everything about a frame except its vertical bob (the blit handles that).
type SpriteKey = (
    i32,
    (i32, i32),
    i32,
    (Expression, Expression, u8),
    i32,
    u8,
    u8,
    Facing,
);

impl FrameKey {
    fn sprite(self) -> SpriteKey {
        (
            self.eye,
            self.look,
            self.tread_px,
            (self.expression, self.from, self.blend),
            self.mouth,
            self.frame,
            self.crackle,
            self.body.0,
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
        let lap_px = q(TREAD_SPACING * TREAD_CLEATS as f32, self.scale);
        let blend = q(pose.blend.clamp(0.0, 1.0), BLEND_STEPS) as u8;
        let body = pose.body.snapped();
        FrameKey {
            // A hop is a lift on top of the bob.
            bob_px: q(pose.bob - pose.body.hop, self.scale),
            head_px: (q(pose.head.0, self.scale), q(pose.head.1, self.scale)),
            tread_px: q(pose.tread * pose.body.tread_speed, self.scale).rem_euclid(lap_px),
            eye: q(pose.eye_open, 20.0),
            look: (q(pose.look.0, 10.0), q(pose.look.1, 10.0)),
            expression: pose.expression,
            // A finished fade looks the same wherever it came from.
            from: if blend < BLEND_STEPS as u8 {
                pose.from
            } else {
                pose.expression
            },
            blend,
            mouth: q(pose.mouth, 10.0),
            frame: pose.frame,
            crackle: pose.crackle,
            bolt: pose.bolt.map(|p| q(p.clamp(0.0, 1.0), 60.0)),
            thruster: pose.thruster,
            arms: pose.arms.map(|arm| {
                arm.map(|a| {
                    (
                        a.side,
                        q(a.out, 20.0),
                        q(a.shoulder, 1.0),
                        q(a.elbow, 1.0),
                        q(a.grip, 10.0),
                    )
                })
            }),
            body: (
                body.facing,
                body.head_tilt as i32,
                body.lean as i32,
                q(body.crouch, 20.0),
                q(body.lie, 20.0),
                q(body.spin, 20.0),
                body.jolt as i32,
            ),
            carry: pose.carry,
            desk: pose.desk,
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
            from: key.from,
            blend: key.blend as f32 / BLEND_STEPS,
            mouth: key.mouth as f32 / 10.0,
            frame: key.frame,
            crackle: key.crackle,
            bolt: key.bolt.map(|b| b as f32 / 60.0),
            thruster: key.thruster,
            arms: key.arms.map(|arm| {
                arm.map(|(side, out, shoulder, elbow, grip)| ArmPose {
                    side,
                    out: out as f32 / 20.0,
                    shoulder: shoulder as f32,
                    elbow: elbow as f32,
                    grip: grip as f32 / 10.0,
                })
            }),
            body: Body {
                facing: key.body.0,
                head_tilt: key.body.1 as f32,
                lean: key.body.2 as f32,
                crouch: key.body.3 as f32 / 20.0,
                lie: key.body.4 as f32 / 20.0,
                spin: key.body.5 as f32 / 20.0,
                jolt: key.body.6 as f32,
                // Already folded into bob and tread.
                ..Body::NEUTRAL
            },
            carry: key.carry,
            desk: key.desk,
        }
    }

    /// Render `pose` into `pm`, bob snapped to whole physical pixels.
    pub fn render(&mut self, pm: &mut Pixmap, pose: &Pose) {
        self.render_figure(pm, pose);
        if pose.desk {
            corner::desk(pm, self.scale);
        }
    }

    fn render_figure(&mut self, pm: &mut Pixmap, pose: &Pose) {
        let key = self.key(pose);
        let scale = self.scale;
        let snapped = self.snapped(key);
        let upright = key.body.1 == 0
            && key.body.2 == 0
            && key.body.3 == 0
            && key.body.4 == 0
            && key.body.5 == 0
            && key.body.6 == 0;
        if key.head_px != (0, 0)
            || key.bolt.is_some()
            || key.thruster > 0
            || key.arms.iter().any(Option::is_some)
            || key.carry.is_some()
            || !upright
        {
            // Head mid-swing, arm moving or body posed: changes every frame, not worth caching.
            pm.fill(Color::TRANSPARENT);
            draw_shadow(pm, snapped.bob, scale, BlendMode::SourceOver);
            let ts = figure_ts(scale).pre_translate(0.0, snapped.bob);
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
            draw_figure(&mut sp, &unbobbed, figure_ts(scale));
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
        pm.fill_path(&p, &paint, FillRule::Winding, figure_ts(scale), None);
    }
}

/// Figure coordinates (the 120 box) to physical px inside the window.
pub fn figure_ts(scale: f32) -> Transform {
    Transform::from_scale(scale, scale).pre_translate(INSET.0, INSET.1)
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

/// Where the figure turns, leans and crouches from: the tread centre (figure coords).
const PIVOT: (f32, f32) = (60.0, 114.0);
/// Where the head tilts from: the middle of the neck.
const NECK: (f32, f32) = (60.0, 88.0);
/// How far the head sinks at full crouch, logical px.
const CROUCH_DROP: f32 = 10.0;
/// How tall the torso is left at full crouch.
const CROUCH_TORSO: f32 = 0.85;
/// Lying: where the figure lands after tipping about the tread's left end, so it
/// stays inside the window (shift right, and up so the side rests on the ground).
const LIE_SHIFT: (f32, f32) = (88.0, -15.0);

/// The whole-body transform: figure coords to figure coords, then under `ts`.
/// A jolt shifts it all sideways; mirror and spin come next, then lean, then lying down.
pub fn body_ts(b: &Body, ts: Transform) -> Transform {
    let flip = if b.facing == Facing::Left { -1.0 } else { 1.0 };
    let turn = (b.spin.clamp(0.0, 1.0) * std::f32::consts::PI).cos();
    // Edge-on would be a singular matrix: stay a hair wide.
    let sx = flip * if turn.abs() < 0.02 { 0.02 } else { turn };
    let lie = b.lie.clamp(0.0, 1.0);
    // Leaning about the tread centre would sink the low end below the window, so
    // lift by what it sinks: he tips over the end of the tread that stays down.
    let lean = b.lean.clamp(-25.0, 25.0);
    let lift = (TREAD_RIGHT - TREAD_LEFT) / 2.0 * lean.abs().to_radians().sin();
    ts.pre_translate(b.jolt.clamp(-6.0, 6.0), 0.0)
        .pre_translate(PIVOT.0, 0.0)
        .pre_scale(sx, 1.0)
        .pre_translate(-PIVOT.0, 0.0)
        .pre_translate(0.0, -lift)
        .pre_concat(Transform::from_rotate_at(lean, PIVOT.0, PIVOT.1))
        .pre_translate(LIE_SHIFT.0 * lie, LIE_SHIFT.1 * lie)
        .pre_concat(Transform::from_rotate_at(-90.0 * lie, TREAD_LEFT, PIVOT.1))
}

/// The head's transform inside the body's `ts`: lag, crouch drop, then tilt about the neck.
pub fn head_ts(pose: &Pose, ts: Transform) -> Transform {
    let crouch = pose.body.crouch.clamp(0.0, 1.0);
    ts.pre_translate(pose.head.0, pose.head.1 + crouch * CROUCH_DROP)
        .pre_concat(Transform::from_rotate_at(
            pose.body.head_tilt.clamp(-30.0, 30.0),
            NECK.0,
            NECK.1,
        ))
}

/// The arms' transform inside the body's `ts`: the ports sink with a crouching torso.
pub fn arm_ts(pose: &Pose, ts: Transform) -> Transform {
    let crouch = pose.body.crouch.clamp(0.0, 1.0);
    ts.pre_translate(
        0.0,
        (PIVOT.1 - arm::PORT_LEFT.1) * (1.0 - CROUCH_TORSO) * crouch,
    )
}

fn draw_figure(pm: &mut Pixmap, pose: &Pose, ts: Transform) {
    let crouch = pose.body.crouch.clamp(0.0, 1.0);
    let ts = body_ts(&pose.body, ts);
    if pose.thruster > 0 {
        draw_thruster(pm, pose.thruster, ts);
    }
    draw_body(pm, pose.tread, pose.crackle, crouch, ts);
    // Head, antenna and face hang on the springy neck, and tilt about it.
    let head_ts = head_ts(pose, ts);
    let antenna = Antenna::of(pose.from).mix(Antenna::of(pose.expression), pose.blend);
    draw_antenna(pm, antenna, pose.head.0 * ANTENNA_SWAY, head_ts);
    draw_head(pm, head_ts);
    draw_face(pm, pose, head_ts);
    // In front of the head, so a salute or a reach past it shows.
    let arm_ts = arm_ts(pose, ts);
    if let Some(main) = pose.carry {
        corner::cube(pm, main, arm_ts.pre_translate(48.0, 109.0));
    }
    for a in pose.arms.iter().flatten() {
        arm::draw_arm(pm, a, arm_ts);
    }
    if let Some(p) = pose.bolt {
        draw_bolt(pm, p, ts);
    }
}

/// Where the bolt rests on the ground, figure coords (its centre).
const BOLT_FLOOR: f32 = 114.5;
/// Where it pops out, at the torso's right side.
const BOLT_START: (f32, f32) = (90.0, 96.0);

/// Where a bolt is at progress `p` (0..=1): centre, turn in degrees and opacity.
/// It drops with a rising pace, bounces once and lies still, fading over the last quarter.
fn bolt_at(p: f32) -> ((f32, f32), f32, f32) {
    let p = p.clamp(0.0, 1.0);
    let (fall, bounce) = (0.5, 0.75);
    let y = if p < fall {
        let u = p / fall;
        BOLT_START.1 + (BOLT_FLOOR - BOLT_START.1) * u * u
    } else if p < bounce {
        let v = (p - fall) / (bounce - fall);
        BOLT_FLOOR - 3.0 * 4.0 * v * (1.0 - v)
    } else {
        BOLT_FLOOR
    };
    let x = BOLT_START.0 + 9.0 * (p / bounce).min(1.0);
    let alpha = if p < 0.75 { 1.0 } else { (1.0 - p) / 0.25 };
    ((x, y), p * 300.0, alpha)
}

/// A small steel hex bolt, dropped from the torso.
fn draw_bolt(pm: &mut Pixmap, p: f32, ts: Transform) {
    let ((x, y), turn, alpha) = bolt_at(p);
    let ts = ts.pre_translate(x, y).pre_rotate(turn);
    let mut pb = PathBuilder::new();
    for i in 0..6 {
        let a = i as f32 * std::f32::consts::TAU / 6.0;
        let (px, py) = (a.cos() * 2.6, a.sin() * 2.6);
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    pb.close();
    if let Some(hex) = pb.finish() {
        fill(
            pm,
            &hex,
            vgrad(
                -2.6,
                2.6,
                with_alpha(STEEL_LIGHT, alpha),
                with_alpha(STEEL_DARK, alpha),
            ),
            ts,
        );
        stroke(pm, &hex, with_alpha(OUTLINE, alpha), 0.8, ts);
    }
    dot(pm, 0.0, 0.0, 0.9, with_alpha(STEEL_SHADOW, alpha), ts);
}

/// A small warm flame under each end of the tread; the two frames differ in length.
fn draw_thruster(pm: &mut Pixmap, frame: u8, ts: Transform) {
    let len = if frame == 1 { 5.0 } else { 3.5 };
    for x in [TREAD_LEFT + 13.0, TREAD_RIGHT - 13.0] {
        let top = 113.0;
        let mut pb = PathBuilder::new();
        pb.move_to(x - 2.6, top);
        pb.quad_to(x - 2.0, top + len * 0.7, x, top + len);
        pb.quad_to(x + 2.0, top + len * 0.7, x + 2.6, top);
        pb.close();
        if let Some(flame) = pb.finish() {
            fill(
                pm,
                &flame,
                vgrad(
                    top,
                    top + len,
                    with_alpha(AMBER, 0.9),
                    with_alpha(ALERT, 0.0),
                ),
                ts,
            );
        }
        dot(pm, x, top + 0.8, 1.2, with_alpha(AMBER_HOT, 0.9), ts);
    }
}

fn draw_body(pm: &mut Pixmap, tread: f32, crackle: u8, crouch: f32, base: Transform) {
    // Crouching squashes the torso (and what's on it) down toward the tread.
    let ts = base
        .pre_translate(0.0, PIVOT.1)
        .pre_scale(1.0, 1.0 - (1.0 - CROUCH_TORSO) * crouch)
        .pre_translate(0.0, -PIVOT.1);
    // Torso: a sturdy little box, nearly as wide as the face screen, in old yellow paint.
    let torso = rrect(29.0, 88.0, 62.0, 24.0, 10.0);
    fill(pm, &torso, vgrad(88.0, 112.0, PAINT, PAINT_SHADE), ts);
    // Grime where the rain runs off the shoulders.
    stroke(
        pm,
        &line(36.0, 90.6, 84.0, 90.6),
        with_alpha(Color::WHITE, 0.22),
        1.4,
        ts,
    );
    // Vent slots.
    for i in 0..3 {
        let y = 94.5 + i as f32 * 3.6;
        stroke(
            pm,
            &line(38.0, y, 52.0, y),
            with_alpha(RUST_DARK, 0.75),
            1.8,
            ts,
        );
    }
    // Scratches through the paint.
    for (a, b) in [((40.0, 102.0), (47.0, 99.5)), ((67.0, 91.5), (72.5, 92.0))] {
        stroke(
            pm,
            &line(a.0, a.1, b.0, b.1),
            with_alpha(BARE, 0.85),
            0.9,
            ts,
        );
    }
    // Mismatched grey plate, bolted over a patched hole, lower right.
    let plate = rrect(68.0, 93.5, 20.0, 10.5, 1.8);
    fill(pm, &plate, vgrad(93.5, 104.0, STEEL_LIGHT, STEEL_DARK), ts);
    stroke(pm, &plate, OUTLINE, 1.3, ts);
    for (x, y) in [(70.6, 96.0), (85.4, 96.0), (70.6, 101.6), (85.4, 101.6)] {
        dot(pm, x, y, 1.1, STEEL_SHADOW, ts);
    }
    stroke(pm, &torso, OUTLINE, 2.2, ts);
    // Paint rubbed through to bare steel on the top corners.
    for mirror in [false, true] {
        let x = |v: f32| if mirror { 120.0 - v } else { v };
        let mut pb = PathBuilder::new();
        pb.move_to(x(30.9), 97.0);
        pb.cubic_to(x(30.9), 92.0, x(34.0), 89.8, x(40.0), 89.8);
        if let Some(p) = pb.finish() {
            stroke(pm, &p, BARE, 2.0, ts);
        }
    }
    // Rivets, each weeping a little rust.
    for (x, y, len) in [(34.0, 92.8, 5.5), (86.5, 92.0, 4.0), (34.0, 100.5, 3.0)] {
        stroke(
            pm,
            &line(x + 0.4, y + 1.0, x + 0.4, y + len),
            with_alpha(RUST, 0.9),
            1.2,
            ts,
        );
        dot(pm, x, y, 1.5, STEEL_SHADOW, ts);
        dot(pm, x - 0.3, y - 0.3, 0.6, BARE, ts);
    }
    // Rust blooming along the bottom of the paint.
    for (x, y, r) in [(33.0, 101.0, 3.0), (51.0, 104.5, 2.2), (90.0, 100.0, 2.8)] {
        dot(pm, x, y, r, with_alpha(RUST, 0.6), ts);
        dot(
            pm,
            x + 0.4,
            y + 0.6,
            r * 0.5,
            with_alpha(RUST_DARK, 0.6),
            ts,
        );
    }
    // Arm ports, one on each side.
    for x in [arm::PORT_LEFT.0, 120.0 - arm::PORT_LEFT.0] {
        let port = rrect(x - 3.0, arm::PORT_LEFT.1 - 3.5, 6.0, 7.0, 2.0);
        fill(pm, &port, solid(STEEL_SHADOW), ts);
        stroke(pm, &port, OUTLINE, 1.4, ts);
    }
    draw_grille(pm, crackle, ts);
    // Status LED.
    dot(pm, 78.0, 98.5, 2.4, AMBER, ts);
    if let Some(p) = PathBuilder::from_circle(78.0, 98.5, 2.4) {
        stroke(pm, &p, with_alpha(OUTLINE, 0.6), 1.0, ts);
    }
    draw_tread(pm, tread, base);
    // Neck.
    let neck = rrect(50.0, 84.0, 20.0, 7.0, 2.0);
    fill(pm, &neck, solid(STEEL_SHADOW), ts);
    stroke(pm, &neck, OUTLINE, 1.6, ts);
}

/// Where the speaker grille sits on the chest (old-box coords), and its radius.
const GRILLE: (f32, f32, f32) = (60.0, 99.0, 6.0);

/// The round speaker grille: four slots, a dent across it, and, while it's
/// crackling, a few sparks around the rim (a different arrangement per frame).
fn draw_grille(pm: &mut Pixmap, crackle: u8, ts: Transform) {
    let (cx, cy, r) = GRILLE;
    dot(pm, cx, cy, r, STEEL_SHADOW, ts);
    for i in 0..4 {
        let dy = -3.6 + i as f32 * 2.4;
        let half = (r * r - (dy * dy + 1.0)).max(0.0).sqrt() - 0.8;
        stroke(
            pm,
            &line(cx - half, cy + dy, cx + half, cy + dy),
            with_alpha(OUTLINE, 0.85),
            1.0,
            ts,
        );
    }
    if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
        stroke(pm, &p, OUTLINE, 1.4, ts);
    }
    // The dent: a bright edge and a dark one, slanting across the slots.
    stroke(
        pm,
        &line(cx - 5.2, cy + 2.6, cx + 5.0, cy - 2.4),
        with_alpha(BARE, 0.9),
        0.9,
        ts,
    );
    stroke(
        pm,
        &line(cx - 5.0, cy + 3.5, cx + 5.2, cy - 1.5),
        with_alpha(OUTLINE, 0.9),
        0.9,
        ts,
    );
    // Sparks: short ticks pointing away from the grille.
    let ticks: &[(f32, f32)] = match crackle {
        1 => &[(-60.0, 9.0), (-160.0, 9.0), (15.0, 8.5)],
        2 => &[(-20.0, 9.0), (-110.0, 9.5), (175.0, 8.5)],
        3 => &[(-85.0, 9.5), (-140.0, 9.0), (-5.0, 9.0)],
        _ => &[],
    };
    for (deg, from) in ticks {
        let (sin, cos) = deg.to_radians().sin_cos();
        stroke(
            pm,
            &line(
                cx + cos * from,
                cy + sin * from,
                cx + cos * (from + 3.0),
                cy + sin * (from + 3.0),
            ),
            BOLT,
            1.3,
            ts,
        );
    }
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
    // Cleats ride a loop as long as the band, so the same one is always the missing one.
    // They fade out where the band curves round at each end.
    let width = TREAD_RIGHT - TREAD_LEFT;
    let lap = TREAD_SPACING * TREAD_CLEATS as f32;
    for i in (0..TREAD_CLEATS).filter(|&i| i != MISSING_CLEAT) {
        let pos = (tread + i as f32 * TREAD_SPACING).rem_euclid(lap);
        let a = ((pos.min(width - pos) - 2.5) / 5.0).clamp(0.0, 1.0);
        if a > 0.0 {
            let x = TREAD_LEFT + pos;
            let cleat = line(x, top + 2.2, x, top + h - 2.2);
            stroke(pm, &cleat, with_alpha(rgb(0x5a, 0x68, 0x78), a), 2.0, ts);
        }
    }
    stroke(pm, &band, OUTLINE, 2.0, ts);
    // Rusty rollers at each end.
    for x in [TREAD_LEFT + h / 2.0, TREAD_RIGHT - h / 2.0] {
        let y = top + h / 2.0;
        dot(pm, x, y, 3.3, RUST_DARK, ts);
        if let Some(p) = PathBuilder::from_circle(x, y, 3.3) {
            stroke(pm, &p, OUTLINE, 1.1, ts);
        }
        dot(pm, x, y, 1.1, RUST, ts);
        dot(pm, x - 0.3, y - 0.3, 0.5, BARE, ts);
    }
}

/// The antenna's share of a mood.
#[derive(Clone, Copy)]
struct Antenna {
    /// Bulb offset from its resting spot, logical px.
    lean: (f32, f32),
    bulb: Color,
    /// Halo opacity.
    glow: f32,
}

impl Antenna {
    fn of(expression: Expression) -> Antenna {
        let (lean, bulb, glow) = match expression {
            Expression::Alert => ((-4.5, -2.0), AMBER_HOT, 0.9),
            Expression::Pleased => ((1.5, -1.0), GLOW, 0.6),
            Expression::Annoyed => ((7.0, 4.0), ALERT, 0.65),
            Expression::Sleeping => ((12.0, 9.0), STEEL_DARK, 0.0),
            Expression::Thinking => ((-10.0, 1.5), BOLT, 0.7),
            Expression::Sad | Expression::Crying => ((10.0, 7.0), STEEL_DARK, 0.15),
            _ => ((0.0, 0.0), AMBER, 0.55),
        };
        Antenna { lean, bulb, glow }
    }

    /// `t` = 0 is `self`, 1 is `to`.
    fn mix(self, to: Antenna, t: f32) -> Antenna {
        if t >= 1.0 {
            return to;
        }
        let f = |a: f32, b: f32| a + (b - a) * t.max(0.0);
        let color = Color::from_rgba(
            f(self.bulb.red(), to.bulb.red()),
            f(self.bulb.green(), to.bulb.green()),
            f(self.bulb.blue(), to.bulb.blue()),
            1.0,
        );
        Antenna {
            lean: (f(self.lean.0, to.lean.0), f(self.lean.1, to.lean.1)),
            bulb: color.unwrap_or(to.bulb),
            glow: f(self.glow, to.glow),
        }
    }
}

/// `sway`: extra sideways offset of the bulb (logical px), so the antenna whips.
fn draw_antenna(pm: &mut Pixmap, antenna: Antenna, sway: f32, ts: Transform) {
    let Antenna {
        lean: (dx, dy),
        bulb: color,
        glow,
    } = antenna;
    // Base cap.
    let cap = rrect(54.0, 24.0, 12.0, 6.0, 2.0);
    fill(pm, &cap, solid(STEEL_SHADOW), ts);
    stroke(pm, &cap, OUTLINE, 1.6, ts);
    // Stalk with a kink halfway up, like it's been sat on once: two halves, 12 degrees apart.
    let (base, tip) = ((60.0_f32, 25.0_f32), (64.5 + sway + dx, 13.0 + dy));
    let (cx, cy) = (tip.0 - base.0, tip.1 - base.1);
    let (len, heading) = (cx.hypot(cy), cy.atan2(cx));
    let first = heading - ANTENNA_KINK.to_radians() / 2.0;
    let mid = (
        base.0 + first.cos() * len / 2.0,
        base.1 + first.sin() * len / 2.0,
    );
    let mut pb = PathBuilder::new();
    pb.move_to(base.0, base.1);
    pb.line_to(mid.0, mid.1);
    pb.line_to(tip.0, tip.1);
    if let Some(p) = pb.finish() {
        stroke(pm, &p, OUTLINE, 2.6, ts);
        stroke(pm, &p, with_alpha(BARE, 0.55), 0.8, ts);
    }
    // Bulb with its glow.
    let (bx, by) = (64.5 + sway + dx, 10.5 + sway.abs() * 0.15 + dy);
    if let Some(halo) = PathBuilder::from_circle(bx, by, 8.5) {
        let shader = RadialGradient::new(
            Point::from_xy(bx, by),
            0.0,
            Point::from_xy(bx, by),
            8.5,
            vec![
                GradientStop::new(0.0, with_alpha(color, glow)),
                GradientStop::new(1.0, with_alpha(color, 0.0)),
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
                // The highlight fades with the glow, so a dark bulb looks off.
                GradientStop::new(0.0, if glow > 0.0 { AMBER_HOT } else { color }),
                GradientStop::new(1.0, color),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        );
        fill(pm, &bulb, shader.unwrap_or(solid(color)), ts);
        stroke(pm, &bulb, OUTLINE, 1.6, ts);
    }
}

/// The head's outline: a rounded box with a dent punched into the top-left corner.
fn head_path() -> tiny_skia::Path {
    let mut pb = PathBuilder::new();
    pb.move_to(31.0, 28.0);
    pb.line_to(89.0, 28.0);
    pb.cubic_to(96.2, 28.0, 102.0, 33.8, 102.0, 41.0);
    pb.line_to(102.0, 75.0);
    pb.cubic_to(102.0, 82.2, 96.2, 88.0, 89.0, 88.0);
    pb.line_to(31.0, 88.0);
    pb.cubic_to(23.8, 88.0, 18.0, 82.2, 18.0, 75.0);
    pb.line_to(18.0, 41.0);
    // The dent: the corner is knocked in toward the screen.
    pb.cubic_to(18.0, 38.0, 19.0, 36.0, 21.0, 34.5);
    pb.line_to(26.5, 37.0);
    pb.line_to(25.0, 31.0);
    pb.cubic_to(27.0, 29.0, 28.5, 28.0, 31.0, 28.0);
    pb.close();
    pb.finish().expect("head outline has area")
}

fn draw_head(pm: &mut Pixmap, ts: Transform) {
    // Ear bolts behind the head.
    for x in [12.0, 101.0] {
        let ear = rrect(x, 47.0, 7.0, 20.0, 3.0);
        fill(pm, &ear, solid(STEEL_SHADOW), ts);
        stroke(pm, &ear, OUTLINE, 1.8, ts);
    }

    let head = head_path();
    fill(pm, &head, vgrad(28.0, 88.0, PAINT, PAINT_SHADE), ts);
    // Top sheen.
    stroke(
        pm,
        &line(34.0, 32.8, 62.0, 32.8),
        with_alpha(Color::WHITE, 0.3),
        2.0,
        ts,
    );
    // A long scratch through the paint to the steel, and a few chips.
    stroke(
        pm,
        &line(44.0, 36.0, 56.0, 31.2),
        with_alpha(BARE, 0.9),
        0.9,
        ts,
    );
    for (x, y, r) in [(70.0, 35.0, 1.1), (37.0, 85.0, 1.0), (82.0, 85.0, 1.3)] {
        dot(pm, x, y, r, BARE, ts);
    }
    // Battle scuffs, top right.
    stroke(
        pm,
        &line(87.0, 34.0, 93.0, 39.0),
        with_alpha(RUST_DARK, 0.55),
        1.2,
        ts,
    );
    stroke(
        pm,
        &line(91.0, 33.0, 96.0, 37.5),
        with_alpha(RUST_DARK, 0.4),
        1.0,
        ts,
    );
    // Rust creeping up from the bottom edge, and running down from the scuffs.
    for (x, y, r, a) in [
        (22.5, 80.0, 3.4, 0.55),
        (28.0, 85.0, 2.8, 0.6),
        (41.0, 86.2, 2.2, 0.5),
        (98.5, 70.0, 2.6, 0.5),
        (93.0, 79.0, 3.0, 0.55),
    ] {
        dot(pm, x, y, r, with_alpha(RUST, a), ts);
        dot(pm, x, y + 0.5, r * 0.5, with_alpha(RUST_DARK, a), ts);
    }
    stroke(
        pm,
        &line(90.5, 39.5, 91.3, 47.0),
        with_alpha(RUST, 0.7),
        1.2,
        ts,
    );
    // Rivets, one with a rust streak below it.
    stroke(
        pm,
        &line(96.4, 84.0, 96.4, 87.0),
        with_alpha(RUST, 0.8),
        1.1,
        ts,
    );
    for x in [24.0, 96.0] {
        dot(pm, x, 83.0, 1.6, STEEL_SHADOW, ts);
    }
    stroke(pm, &head, OUTLINE, 2.6, ts);
    // Paint rubbed through to bare steel along the top-right corner, and the dent's rim.
    let mut pb = PathBuilder::new();
    pb.move_to(88.0, 29.7);
    pb.cubic_to(94.0, 29.7, 100.3, 34.0, 100.3, 40.0);
    if let Some(p) = pb.finish() {
        stroke(pm, &p, BARE, 1.8, ts);
    }
    stroke(
        pm,
        &line(21.6, 35.6, 26.0, 37.7),
        with_alpha(RUST_DARK, 0.8),
        1.0,
        ts,
    );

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sad_and_crying_droop_the_antenna() {
        let rest = Antenna::of(Expression::Idle);
        for e in [Expression::Sad, Expression::Crying] {
            let a = Antenna::of(e);
            assert!(a.lean.0 > rest.lean.0 && a.lean.1 > rest.lean.1, "{e:?}");
            assert!(a.glow < rest.glow, "{e:?}");
        }
    }
    use crate::render::arm::{Move, Side, pose_at};
    use std::time::Duration;

    #[test]
    fn no_arm_means_the_same_key_as_before() {
        let r = RobotRenderer::new(2.0);
        assert_eq!(
            r.key(&Pose::rest()),
            r.key(&Pose {
                arms: [None, None],
                ..Pose::rest()
            })
        );
        assert!(r.key(&Pose::rest()).arms.iter().all(Option::is_none));
    }

    #[test]
    fn arm_changes_the_frame() {
        let arm = pose_at(Move::Wave, Side::Left, Duration::from_millis(400));
        let (mut a, mut b) = (
            Pixmap::new(320, 280).unwrap(),
            Pixmap::new(320, 280).unwrap(),
        );
        draw_robot(&mut a, &Pose::rest(), 2.0);
        draw_robot(
            &mut b,
            &Pose {
                arms: [arm, None],
                ..Pose::rest()
            },
            2.0,
        );
        assert_ne!(a.data(), b.data());
    }

    #[test]
    fn renders_with_arm_and_head_offset() {
        let mut r = RobotRenderer::new(2.0);
        let mut pm = Pixmap::new(320, 280).unwrap();
        let arm = pose_at(Move::Tap, Side::Left, Duration::from_millis(300));
        r.render(
            &mut pm,
            &Pose {
                arms: [arm, None],
                head: (4.0, 1.0),
                ..Pose::rest()
            },
        );
        let with_lag = pm.data().to_vec();
        r.render(
            &mut pm,
            &Pose {
                arms: [arm, None],
                ..Pose::rest()
            },
        );
        assert_ne!(with_lag, pm.data());
        // The arm is drawn even on the cached path's turf.
        let mut plain = Pixmap::new(320, 280).unwrap();
        r.render(&mut plain, &Pose::rest());
        assert_ne!(plain.data(), pm.data());
    }

    fn with_body(body: Body) -> Pose {
        Pose {
            body,
            ..Pose::rest()
        }
    }

    /// Opaque bounding box: (left, top, right, bottom), inclusive.
    fn opaque_box(pm: &Pixmap) -> (u32, u32, u32, u32) {
        let mut b = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..pm.height() {
            for x in 0..pm.width() {
                if alpha(pm, x, y) > 0 {
                    b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
                }
            }
        }
        b
    }

    #[test]
    fn facing_left_is_a_mirror() {
        let right = render(with_body(Body::NEUTRAL));
        let left = render(with_body(Body {
            facing: Facing::Left,
            ..Body::NEUTRAL
        }));
        let (w, h) = (right.width(), right.height());
        let same = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| alpha(&right, w - 1 - x, y) > 0 || alpha(&left, x, y) > 0)
            .collect::<Vec<_>>();
        let total = same.len();
        let same = same
            .into_iter()
            .filter(|&(x, y)| right.pixel(w - 1 - x, y) == left.pixel(x, y))
            .count();
        assert!(total > 5000, "figure should cover many pixels");
        assert!(
            same as f32 >= 0.98 * total as f32,
            "only {same} of {total} figure pixels match"
        );
        assert_ne!(right.data(), left.data());
    }

    #[test]
    fn crouch_lowers_the_head() {
        let top = |crouch| {
            opaque_box(&render(with_body(Body {
                crouch,
                ..Body::NEUTRAL
            })))
            .1
        };
        let (up, down) = (top(0.0), top(1.0));
        assert!(down >= up + 6, "top row {up} -> {down}");
    }

    #[test]
    fn lying_is_wider_than_tall() {
        let b = opaque_box(&render(with_body(Body {
            lie: 1.0,
            ..Body::NEUTRAL
        })));
        let (w, h) = (b.2 - b.0, b.3 - b.1);
        assert!(w > h, "{w} x {h}");
        // And he stays inside the window.
        assert!(b.0 > 0 && b.2 < 319 && b.3 < 279, "{b:?}");
    }

    #[test]
    fn lean_and_tilt_move_things_and_clamp() {
        let at = |body| render(with_body(body));
        let rest = at(Body::NEUTRAL);
        for body in [
            Body {
                lean: 20.0,
                ..Body::NEUTRAL
            },
            Body {
                head_tilt: 20.0,
                ..Body::NEUTRAL
            },
            Body {
                spin: 0.3,
                ..Body::NEUTRAL
            },
        ] {
            assert_ne!(rest.data(), at(body).data(), "{body:?}");
        }
        let (a, b) = (
            at(Body {
                lean: 25.0,
                ..Body::NEUTRAL
            }),
            at(Body {
                lean: 90.0,
                ..Body::NEUTRAL
            }),
        );
        assert_eq!(a.data(), b.data(), "lean clamps at 25");
        // Edge-on still draws something.
        let edge = at(Body {
            spin: 0.5,
            ..Body::NEUTRAL
        });
        assert!(opaque_box(&edge).2 > 0);
    }

    #[test]
    fn spin_past_half_is_mirrored() {
        let at = |spin| {
            render(with_body(Body {
                spin,
                ..Body::NEUTRAL
            }))
        };
        let (a, b) = (at(0.25), at(0.75));
        let (w, h) = (a.width(), a.height());
        let covered: Vec<_> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| alpha(&a, w - 1 - x, y) > 0 || alpha(&b, x, y) > 0)
            .collect();
        let same = covered
            .iter()
            .filter(|&&(x, y)| a.pixel(w - 1 - x, y) == b.pixel(x, y))
            .count();
        assert!(covered.len() > 3000, "figure should cover many pixels");
        assert!(same as f32 >= 0.98 * covered.len() as f32);
    }

    #[test]
    fn the_sprite_path_serves_neutral_bodies_and_matches_a_direct_draw() {
        let mut r = RobotRenderer::new(2.0);
        let posed = [
            Body {
                facing: Facing::Left,
                ..Body::NEUTRAL
            },
            Body {
                crouch: 0.6,
                hop: 3.0,
                ..Body::NEUTRAL
            },
            Body {
                lean: -12.0,
                head_tilt: 9.0,
                ..Body::NEUTRAL
            },
            Body {
                lie: 0.5,
                spin: 0.2,
                ..Body::NEUTRAL
            },
        ];
        for body in posed {
            let pose = with_body(body);
            let mut cached = Pixmap::new(320, 280).unwrap();
            r.render(&mut cached, &pose);
            let snapped = Pose {
                bob: -body.hop,
                body: Body {
                    hop: 0.0,
                    ..body.snapped()
                },
                ..Pose::rest()
            };
            let direct = render(snapped);
            let worst = direct
                .data()
                .iter()
                .zip(cached.data())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(worst <= 3, "{body:?} differs by {worst}");
        }
        // Only facing joins the sprite cache; a posed body is drawn fresh.
        assert_eq!(r.sprites.len(), 1);
    }

    #[test]
    fn body_changes_the_key_only_when_it_is_drawn_differently() {
        let r = RobotRenderer::new(2.0);
        let key = |b| r.key(&with_body(b));
        assert_eq!(key(Body::NEUTRAL), r.key(&Pose::rest()));
        assert_eq!(
            key(Body {
                lean: 0.3,
                ..Body::NEUTRAL
            }),
            key(Body::NEUTRAL)
        );
        assert_ne!(
            key(Body {
                lean: 1.0,
                ..Body::NEUTRAL
            }),
            key(Body::NEUTRAL)
        );
        assert_ne!(
            key(Body {
                facing: Facing::Left,
                ..Body::NEUTRAL
            }),
            key(Body::NEUTRAL)
        );
        // A hop lifts the bob.
        assert_ne!(
            key(Body {
                hop: 4.0,
                ..Body::NEUTRAL
            }),
            key(Body::NEUTRAL)
        );
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/body.png cargo test -p skipper body_sheet -- --ignored`
    #[test]
    #[ignore]
    fn body_sheet() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let n = Body::NEUTRAL;
        let rows: [(&str, [Body; 3]); 6] = [
            (
                "facing",
                [
                    n,
                    Body {
                        facing: Facing::Left,
                        ..n
                    },
                    n,
                ],
            ),
            (
                "crouch",
                [Body { crouch: 0.5, ..n }, Body { crouch: 1.0, ..n }, n],
            ),
            (
                "lean",
                [
                    Body { lean: 12.0, ..n },
                    Body { lean: 25.0, ..n },
                    Body { lean: -25.0, ..n },
                ],
            ),
            (
                "tilt",
                [
                    Body {
                        head_tilt: 15.0,
                        ..n
                    },
                    Body {
                        head_tilt: 30.0,
                        ..n
                    },
                    Body {
                        head_tilt: -30.0,
                        ..n
                    },
                ],
            ),
            (
                "spin",
                [
                    Body { spin: 0.25, ..n },
                    Body { spin: 0.5, ..n },
                    Body { spin: 0.75, ..n },
                ],
            ),
            (
                "lie",
                [
                    Body { lie: 0.5, ..n },
                    Body { lie: 1.0, ..n },
                    Body {
                        lie: 1.0,
                        facing: Facing::Left,
                        ..n
                    },
                ],
            ),
        ];
        let mut sheet = Pixmap::new(320 * 3, 280 * rows.len() as u32).unwrap();
        sheet.fill(Color::from_rgba8(0xd8, 0xdd, 0xe3, 255));
        for (row, (_, bodies)) in rows.iter().enumerate() {
            for (col, body) in bodies.iter().enumerate() {
                let arm = pose_at(Move::Wave, Side::Left, Duration::from_millis(400));
                let pose = Pose {
                    arms: [arm, None],
                    body: *body,
                    ..Pose::rest()
                };
                sheet.draw_pixmap(
                    col as i32 * 320,
                    row as i32 * 280,
                    render(pose).as_ref(),
                    &Default::default(),
                    Default::default(),
                    None,
                );
            }
        }
        sheet.save_png(path).unwrap();
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/arms.png cargo test -p skipper arm_sheet -- --ignored`
    #[test]
    #[ignore]
    fn arm_sheet() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        // Every move at a quarter, the midpoint on each side and on both at once,
        // and three quarters.
        let cols = 5u32;
        let mut sheet = Pixmap::new(320 * cols, 280 * Move::ALL.len() as u32).unwrap();
        sheet.fill(Color::from_rgba8(0xd8, 0xdd, 0xe3, 255));
        for (row, m) in Move::ALL.iter().enumerate() {
            let at = |num: u32| m.length() * num / 4;
            let shots = [
                [pose_at(*m, Side::Left, at(1)), None],
                [pose_at(*m, Side::Left, at(2)), None],
                [None, pose_at(*m, Side::Right, at(2))],
                [
                    pose_at(*m, Side::Left, at(2)),
                    pose_at(*m, Side::Right, at(2)),
                ],
                [pose_at(*m, Side::Left, at(3)), None],
            ];
            for (col, arms) in shots.into_iter().enumerate() {
                let mut pm = Pixmap::new(320, 280).unwrap();
                draw_robot(
                    &mut pm,
                    &Pose {
                        arms,
                        ..Pose::rest()
                    },
                    2.0,
                );
                sheet.draw_pixmap(
                    (col as u32 * 320) as i32,
                    (row * 280) as i32,
                    pm.as_ref(),
                    &Default::default(),
                    Default::default(),
                    None,
                );
            }
        }
        sheet.save_png(path).unwrap();
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/faces.png cargo test -p skipper face_sheet -- --ignored`
    #[test]
    #[ignore]
    fn face_sheet() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let faces = [
            Expression::Idle,
            Expression::Alert,
            Expression::Pleased,
            Expression::Annoyed,
            Expression::Sleeping,
            Expression::Thinking,
        ];
        let mut sheet = Pixmap::new(320 * faces.len() as u32, 280).unwrap();
        sheet.fill(Color::from_rgba8(0xd8, 0xdd, 0xe3, 255));
        for (col, e) in faces.iter().enumerate() {
            let mut pm = Pixmap::new(320, 280).unwrap();
            let pose = Pose {
                expression: *e,
                from: *e,
                blend: 1.0,
                eye_open: if *e == Expression::Sleeping { 0.0 } else { 1.0 },
                ..Pose::rest()
            };
            draw_robot(&mut pm, &pose, 2.0);
            sheet.draw_pixmap(
                col as i32 * 320,
                0,
                pm.as_ref(),
                &Default::default(),
                Default::default(),
                None,
            );
        }
        sheet.save_png(path).unwrap();
    }

    fn alpha(pm: &Pixmap, x: u32, y: u32) -> u8 {
        pm.pixel(x, y).unwrap().alpha()
    }

    #[test]
    fn figure_is_centred_horizontally() {
        let mut pm = Pixmap::new(BOX.0 as u32, BOX.1 as u32).unwrap();
        draw_robot(&mut pm, &Pose::rest(), 1.0);
        let cols: Vec<u32> = (0..pm.width())
            .filter(|&x| (0..pm.height()).any(|y| alpha(&pm, x, y) > 0))
            .collect();
        let (first, last) = (*cols.first().unwrap(), *cols.last().unwrap());
        assert!(first >= 15, "left edge at {first}");
        assert!(pm.width() - 1 - last >= 15, "right edge at {last}");
    }

    #[test]
    fn robot_corners_transparent_center_opaque() {
        let mut pm = Pixmap::new(320, 280).unwrap();
        draw_robot(&mut pm, &Pose::rest(), 2.0);
        for (x, y) in [(0, 0), (319, 0), (0, 279), (319, 279)] {
            assert_eq!(alpha(&pm, x, y), 0, "corner ({x},{y}) should be clear");
        }
        assert_eq!(alpha(&pm, 160, 140), 255, "face should be opaque");
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/x.png cargo test preview -- --ignored`
    #[test]
    #[ignore]
    fn preview_png() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let mut pm = Pixmap::new(640, 560).unwrap();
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
            let mut direct = Pixmap::new(320, 280).unwrap();
            draw_robot(&mut direct, &snapped, 2.0);
            let mut cached = Pixmap::new(320, 280).unwrap();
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

    #[test]
    fn bolt_and_thruster_draw_and_leave_the_cache_alone() {
        let rest = render(Pose::rest());
        let bolt = render(Pose {
            bolt: Some(0.3),
            ..Pose::rest()
        });
        let fire = |thruster| {
            render(Pose {
                thruster,
                ..Pose::rest()
            })
        };
        assert_ne!(rest.data(), bolt.data());
        assert_ne!(rest.data(), fire(1).data());
        assert_ne!(fire(1).data(), fire(2).data());
        // The cached renderer draws them too.
        let mut r = RobotRenderer::new(2.0);
        let mut pm = Pixmap::new(320, 280).unwrap();
        r.render(
            &mut pm,
            &Pose {
                thruster: 1,
                ..Pose::rest()
            },
        );
        assert_eq!(pm.data(), fire(1).data());
    }

    fn render(pose: Pose) -> Pixmap {
        let mut pm = Pixmap::new(320, 280).unwrap();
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
        // Torso pixel (logical 54,118 in the window) is untouched.
        assert_eq!(rest.pixel(108, 236), moved.pixel(108, 236));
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
    fn crackle_frames_draw_sparks_and_differ() {
        let quiet = render(Pose::rest());
        let sparked: Vec<Pixmap> = (1..=3)
            .map(|c| {
                render(Pose {
                    crackle: c,
                    ..Pose::rest()
                })
            })
            .collect();
        for (i, a) in sparked.iter().enumerate() {
            assert_ne!(a.data(), quiet.data(), "frame {}", i + 1);
            for b in &sparked[i + 1..] {
                assert_ne!(a.data(), b.data());
            }
        }
        let r = RobotRenderer::new(1.0);
        assert_ne!(
            r.key(&Pose::rest()),
            r.key(&Pose {
                crackle: 2,
                ..Pose::rest()
            })
        );
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/x.png cargo test crackle_sheet -- --ignored`
    #[test]
    #[ignore]
    fn crackle_sheet() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let mut sheet = Pixmap::new(4 * 320, 280).unwrap();
        for c in 0..4u8 {
            let mut pm = Pixmap::new(320, 280).unwrap();
            draw_robot(
                &mut pm,
                &Pose {
                    crackle: c,
                    ..Pose::rest()
                },
                2.0,
            );
            sheet.draw_pixmap(
                c as i32 * 320,
                0,
                pm.as_ref(),
                &tiny_skia::PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        sheet.save_png(path).unwrap();
    }

    #[test]
    fn body_is_painted_yellow() {
        let pm = render_at_1(Pose::rest());
        // Torso, clear of the grille, vents and tread: old-box (45, 101) plus the inset.
        let p = pm.pixel(65, 121).unwrap();
        assert!(
            p.red() as i32 > p.blue() as i32 + 60,
            "torso should be yellow, got {p:?}"
        );
    }

    fn render_at_1(pose: Pose) -> Pixmap {
        let mut pm = Pixmap::new(BOX.0 as u32, BOX.1 as u32).unwrap();
        draw_robot(&mut pm, &pose, 1.0);
        pm
    }

    /// The tread band's rows (old-box 104..114 plus the inset) as raw bytes.
    fn tread_band(tread: f32) -> Vec<u8> {
        let pm = render_at_1(Pose {
            tread,
            ..Pose::rest()
        });
        let row = pm.width() as usize * 4;
        pm.data()[122 * row..137 * row].to_vec()
    }

    #[test]
    fn missing_cleat_rolls_with_the_tread() {
        let rest = tread_band(0.0);
        assert_ne!(rest, tread_band(TREAD_SPACING * 2.0), "the gap moves");
        assert_eq!(
            rest,
            tread_band(TREAD_SPACING * TREAD_CLEATS as f32),
            "a full lap puts the gap back"
        );
    }

    #[test]
    fn tread_scrolls_and_repeats() {
        let a = render(Pose::rest());
        let b = render(Pose {
            tread: 3.0,
            ..Pose::rest()
        });
        let lap = TREAD_SPACING * TREAD_CLEATS as f32;
        let c = render(Pose {
            tread: lap,
            ..Pose::rest()
        });
        let d = render(Pose {
            tread: -lap * 3.0,
            ..Pose::rest()
        });
        assert_ne!(a.data(), b.data(), "moving should scroll the tread");
        assert_eq!(a.data(), c.data(), "one full lap later looks the same");
        assert_eq!(a.data(), d.data(), "backwards works too");
    }

    #[test]
    fn closed_eyes_draw_less_glow() {
        let lit = |eye_open| {
            let mut pm = Pixmap::new(320, 280).unwrap();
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
        let mut pm = Pixmap::new(320, 280).unwrap();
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
