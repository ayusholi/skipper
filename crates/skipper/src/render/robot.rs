//! Skipper himself, as put on his window: which pose is which picture, the pictures kept,
//! and the flat things round the figure: shadow, glow, flames, sparks and a dropped bolt.
//! His shape is in [`super::figure`].
//!
//! Personality lives in the asymmetry: one eye half-lidded, the other eyebrow
//! cocked, and a lopsided smirk. Default expression: "unimpressed, but amused".

use std::collections::HashMap;

use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, Paint, PathBuilder, Pixmap, Point, RadialGradient,
    SpreadMode, Transform,
};

use super::arm::{ArmPose, Side};
use super::crew::mixed;
use super::figure::{Figure, GRILLE, Stance, TRACK_LOOP};
use super::gear::{GearKey, HELD_MOST, Placed};
use super::paint::*;
use super::props;
use crate::render::animation::{Body, CHARGE_STEPS, Expression, Facing, Pose, Turn};

/// The window, logical px.
pub const BOX: (f32, f32) = (160.0, 140.0);
/// The figure's own box, logical px.
pub const FIGURE: (f32, f32) = (120.0, 120.0);
/// Where the 120×120 figure box sits inside [`BOX`], logical px. Every renderer
/// draws in figure coordinates under this offset.
pub const INSET: (f32, f32) = (20.0, 20.0);

/// Max cached sprites (each is one full frame) before the cache is flushed.
const SPRITE_CACHE_MAX: usize = 32;

/// The same through a renderer that has drawn nothing yet but its paint (tests and previews).
#[cfg(test)]
pub fn draw_robot(pm: &mut Pixmap, pose: &Pose, scale: f32) {
    use std::cell::RefCell;
    thread_local!(static KEPT: RefCell<HashMap<u32, RobotRenderer>> = RefCell::default());
    KEPT.with_borrow_mut(|kept| {
        let r = kept
            .entry(scale.to_bits())
            .or_insert_with(|| RobotRenderer::new(scale));
        r.forget();
        r.render(pm, pose);
    });
}

/// What changes on screen between frames: bob, head offset, sway and track position in
/// whole physical px, turns in half degrees, eye openness in 5% steps, gaze in 10% steps.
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
    turn: TurnKey,
    carry: Option<bool>,
    gear: [Option<GearKey>; HELD_MOST],
    desk: bool,
    dark: bool,
    charge: u8,
}

/// Facing, then head tilt, lean, head turn and nod (whole degrees), jolt (whole px), and in
/// 5% steps: crouch, lie, spin, flip, cable and aloft.
type BodyKey = (Facing, [i32; 11]);

/// Body, head, nod and lean (half degrees), squash (1% steps), sway (px), tilt (half degrees).
type TurnKey = [i32; 7];

/// Side, out ×20, shoulder and elbow in whole degrees, grip ×10.
type ArmKey = (Side, i32, i32, i32, i32);

/// Cross-fade steps drawn between two faces.
const BLEND_STEPS: f32 = 8.0;

impl FrameKey {
    /// Everything about a frame except its bob, which only moves the picture.
    fn still(self) -> FrameKey {
        FrameKey { bob_px: 0, ..self }
    }

    /// A picture likely to be wanted again: he stands, and only his face is busy.
    fn lasts(&self) -> bool {
        self.head_px == (0, 0)
            && self.bolt.is_none()
            && self.thruster == 0
            && self.arms.iter().all(Option::is_none)
            && self.carry.is_none()
            && self.gear.iter().all(Option::is_none)
            && self.body.1 == [0; 11]
            && self.turn[3..] == [0; 4]
    }
}

/// Draws him at one size. A picture is made once per face and turn and then copied at the
/// bob offset, so an idle frame is a shadow plus one copy.
pub struct RobotRenderer {
    scale: f32,
    figure: Figure,
    sprites: HashMap<FrameKey, Pixmap>,
    /// The latest picture not worth keeping.
    passing: Option<(FrameKey, Pixmap)>,
    /// How he was turned in the last frame.
    turned: Option<TurnKey>,
}

impl RobotRenderer {
    pub fn new(scale: f32) -> RobotRenderer {
        RobotRenderer {
            scale,
            figure: Figure::new(scale),
            sprites: HashMap::new(),
            passing: None,
            turned: None,
        }
    }

    #[cfg(test)]
    fn forget(&mut self) {
        self.sprites.clear();
        self.passing = None;
    }

    pub fn key(&self, pose: &Pose) -> FrameKey {
        let q = |v: f32, steps: f32| (v * steps).round() as i32;
        let lap_px = q(TRACK_LOOP, self.scale);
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
                [
                    body.head_tilt as i32,
                    body.lean as i32,
                    body.head_turn as i32,
                    body.nod as i32,
                    body.jolt as i32,
                    q(body.crouch, 20.0),
                    q(body.lie, 20.0),
                    q(body.spin, 20.0),
                    q(body.flip, 20.0),
                    q(body.cable, 20.0),
                    q(body.aloft, 20.0),
                ],
            ),
            turn: [
                q(pose.turn.body, 2.0),
                q(pose.turn.head, 2.0),
                q(pose.turn.nod, 2.0),
                q(pose.turn.lean, 2.0),
                q(pose.turn.squash, 100.0),
                q(pose.turn.sway, self.scale),
                q(pose.turn.tilt, 2.0),
            ],
            carry: pose.carry,
            gear: pose.gear.map(|g| g.map(|g| g.key(self.scale))),
            desk: pose.desk,
            dark: pose.dark,
            charge: pose.charge,
        }
    }

    /// The pose this key stands for (everything snapped to what's actually drawn).
    fn snapped(&self, key: FrameKey) -> Pose {
        let s = self.scale;
        let (facing, [head_tilt, lean, head_turn, nod, jolt, parts @ ..]) = key.body;
        let [crouch, lie, spin, flip, cable, aloft] = parts.map(|v| v as f32 / 20.0);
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
                facing,
                head_tilt: head_tilt as f32,
                lean: lean as f32,
                head_turn: head_turn as f32,
                nod: nod as f32,
                jolt: jolt as f32,
                crouch,
                lie,
                spin,
                flip,
                cable,
                aloft,
                // Already folded into bob and tread.
                ..Body::NEUTRAL
            },
            turn: {
                let [body, head, nod, lean, squash, sway, tilt] = key.turn.map(|v| v as f32);
                Turn {
                    body: body / 2.0,
                    head: head / 2.0,
                    nod: nod / 2.0,
                    lean: lean / 2.0,
                    squash: squash / 100.0,
                    sway: sway / s,
                    tilt: tilt / 2.0,
                }
            },
            carry: key.carry,
            gear: key.gear.map(|g| g.map(|g| Placed::of_key(g, s))),
            desk: key.desk,
            dark: key.dark,
            charge: key.charge,
        }
    }

    /// Render `pose` into `pm`, bob snapped to whole physical pixels.
    pub fn render(&mut self, pm: &mut Pixmap, pose: &Pose) {
        self.render_figure(pm, pose);
        if pose.desk {
            props::desk(pm, self.scale);
        }
    }

    fn render_figure(&mut self, pm: &mut Pixmap, pose: &Pose) {
        let key = self.key(pose);
        let (scale, snapped) = (self.scale, self.snapped(key));
        let kept = key.still();
        let size = (pm.width(), pm.height());
        let mut draw = |mut on: Pixmap| {
            on.fill(Color::TRANSPARENT);
            draw_figure(&mut self.figure, &mut on, &snapped, scale);
            on
        };
        let blank = || Pixmap::new(size.0, size.1).expect("pixmap size is non-zero");
        // Every angle he only turns through would push out the pictures worth keeping.
        let held = self.turned.replace(key.turn) == Some(key.turn);
        let picture = if self.sprites.contains_key(&kept) || held && key.lasts() {
            if self.sprites.len() >= SPRITE_CACHE_MAX && !self.sprites.contains_key(&kept) {
                self.sprites.clear();
            }
            self.sprites.entry(kept).or_insert_with(|| draw(blank()))
        } else {
            let (_, picture) = match self.passing.take() {
                Some(same) if same.0 == kept => self.passing.insert(same),
                old => {
                    let on = old.map_or_else(blank, |(_, pm)| pm);
                    self.passing.insert((kept, draw(on)))
                }
            };
            picture
        };
        shift_rows(picture, pm, key.bob_px);
        // The shadow goes *under* the figure, touching only its own small area.
        draw_shadow(pm, &snapped, scale);
    }
}

/// His lamp when it's off, and its light while he sleeps.
const LAMP_GLASS: Color = rgb(0x8c, 0x88, 0x7c);
const CHARGE: Color = rgb(0x46, 0xdd, 0x5a);

/// Ground shadow stays put; it grows a little as Skipper sinks toward it, and is as wide
/// as his tracks are, turned as they are.
pub(super) fn draw_shadow(pm: &mut Pixmap, pose: &Pose, scale: f32) {
    let (s, c) = pose.turn.body.to_radians().sin_cos();
    let standing = (38.0 * c).hypot(25.0 * s) + 3.0;
    let rx = (standing + (54.0 - standing) * pose.body.lie + pose.bob) * (1.0 - pose.body.aloft);
    if rx < 1.0 {
        return;
    }
    soft_shadow(pm, (60.0, 113.6), (rx, 5.6), figure_ts(scale));
}

/// A shadow on the floor, behind what's drawn: its middle, and half its width and height.
pub(super) fn soft_shadow(
    pm: &mut Pixmap,
    (x, y): (f32, f32),
    (rx, ry): (f32, f32),
    ts: Transform,
) {
    if let Some(r) = tiny_skia::Rect::from_xywh(x - rx, y - ry, rx * 2.0, ry * 2.0)
        && let Some(p) = PathBuilder::from_oval(r)
    {
        let at = Point::from_xy(0.0, 0.0);
        let dark = |a: f32| Color::from_rgba(0.0, 0.0, 0.0, a).unwrap();
        let stops = vec![
            GradientStop::new(0.0, dark(0.62)),
            GradientStop::new(0.62, dark(0.46)),
            GradientStop::new(1.0, dark(0.0)),
        ];
        let flat = Transform::from_translate(x, y).pre_scale(1.0, ry / rx);
        let paint = Paint {
            shader: RadialGradient::new(at, 0.0, at, rx, stops, SpreadMode::Pad, flat).unwrap(),
            anti_alias: true,
            blend_mode: BlendMode::DestinationOver,
            ..Paint::default()
        };
        pm.fill_path(&p, &paint, FillRule::Winding, ts, None);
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

/// Him and what's round him, but for the bob and the shadow.
fn draw_figure(figure: &mut Figure, pm: &mut Pixmap, pose: &Pose, scale: f32) {
    let ts = figure_ts(scale);
    let stance = Stance::of(pose);
    if pose.thruster > 0 {
        for under in stance.under() {
            draw_flame(pm, pose.thruster, ts.pre_concat(under));
        }
    }
    let antenna = Antenna::now(pose);
    draw_glow(pm, &antenna, stance.lamp(&antenna, pose.turn.sway), ts);
    figure.draw(pm, pose, &stance);
    if let Some(chest) = stance.chest() {
        draw_sparks(pm, pose.crackle, ts.pre_concat(chest));
    }
    if let Some(p) = pose.bolt {
        // From the side of him that is to the right.
        let (s, c) = pose.turn.body.to_radians().sin_cos();
        let side = 31.0 * c.abs() + 19.0 * s.abs();
        draw_bolt(pm, p, ts.pre_translate(side - 31.0, 0.0));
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

/// A small warm flame, straight down from the origin; the two frames differ in length.
fn draw_flame(pm: &mut Pixmap, frame: u8, ts: Transform) {
    let len = if frame == 1 { 5.0 } else { 3.5 };
    let mut pb = PathBuilder::new();
    pb.move_to(-2.6, 0.0);
    pb.quad_to(-2.0, len * 0.7, 0.0, len);
    pb.quad_to(2.0, len * 0.7, 2.6, 0.0);
    pb.close();
    if let Some(flame) = pb.finish() {
        let (hot, gone) = (with_alpha(AMBER, 0.9), with_alpha(ALERT, 0.0));
        fill(pm, &flame, vgrad(0.0, len, hot, gone), ts);
    }
    dot(pm, 0.0, 0.8, 1.2, with_alpha(AMBER_HOT, 0.9), ts);
}

/// While his voice crackles: short ticks pointing away from the grille, at the origin, a
/// different arrangement per frame.
fn draw_sparks(pm: &mut Pixmap, crackle: u8, ts: Transform) {
    let ticks: &[(f32, f32)] = match crackle {
        1 => &[(-60.0, 9.0), (-160.0, 9.0), (15.0, 8.5)],
        2 => &[(-20.0, 9.0), (-110.0, 9.5), (175.0, 8.5)],
        3 => &[(-85.0, 9.5), (-140.0, 9.0), (-5.0, 9.0)],
        _ => &[],
    };
    for (deg, from) in ticks {
        let (sin, cos) = deg.to_radians().sin_cos();
        let to = from + GRILLE.2 / 2.0;
        let tick = line(cos * from, sin * from, cos * to, sin * to);
        stroke(pm, &tick, BOLT, 1.3, ts);
    }
}

/// The antenna, and the lamp on it.
#[derive(Clone, Copy)]
pub struct Antenna {
    /// Lamp offset from its resting spot, logical px.
    pub lean: (f32, f32),
    /// The colour of its glass, and how brightly it's lit, 0 to 1.
    pub glass: Color,
    pub lit: f32,
}

impl Antenna {
    /// As it is now, between two moods or not.
    pub fn now(pose: &Pose) -> Antenna {
        let of = |e| Antenna::of(e, pose.dark, pose.charge);
        of(pose.from).mix(of(pose.expression), pose.blend)
    }

    /// Lit once the sun is down, in the colour of his mood. Asleep, green at any hour.
    fn of(expression: Expression, dark: bool, charge: u8) -> Antenna {
        let (lean, light, lit) = match expression {
            Expression::Alert => ((-4.5, -2.0), AMBER_HOT, 1.0),
            Expression::Pleased => ((1.5, -1.0), GLOW, 0.8),
            Expression::Annoyed => ((7.0, 4.0), ALERT, 0.85),
            Expression::Sleeping => {
                let lit = f32::from(charge) / f32::from(CHARGE_STEPS);
                ((12.0, 9.0), CHARGE, lit)
            }
            Expression::Thinking => ((-10.0, 1.5), BOLT, 0.85),
            Expression::Sad | Expression::Crying => ((10.0, 7.0), AMBER, 0.25),
            Expression::Out => ((12.0, 9.0), AMBER, 0.0),
            _ => ((0.0, 0.0), AMBER, 0.8),
        };
        let on = dark || expression == Expression::Sleeping;
        let lit = if on { lit } else { 0.0 };
        Antenna {
            lean,
            // Even a little light colours all of the glass.
            glass: mixed(LAMP_GLASS, light, lit.sqrt()),
            lit,
        }
    }

    /// `t` = 0 is `self`, 1 is `to`.
    fn mix(self, to: Antenna, t: f32) -> Antenna {
        if t >= 1.0 {
            return to;
        }
        let t = t.max(0.0);
        let f = |a: f32, b: f32| a + (b - a) * t;
        Antenna {
            lean: (f(self.lean.0, to.lean.0), f(self.lean.1, to.lean.1)),
            glass: mixed(self.glass, to.glass, t),
            lit: f(self.lit, to.lit),
        }
    }
}

/// The light round his lamp, at `(x, y)`.
fn draw_glow(pm: &mut Pixmap, antenna: &Antenna, (x, y): (f32, f32), ts: Transform) {
    const R: f32 = 15.0;
    if antenna.lit <= 0.0 {
        return;
    }
    let at = Point::from_xy(x, y);
    let stop = |at, a: f32| GradientStop::new(at, with_alpha(antenna.glass, a * antenna.lit));
    let stops = vec![stop(0.0, 0.9), stop(0.35, 0.5), stop(1.0, 0.0)];
    let light = RadialGradient::new(
        at,
        0.0,
        at,
        R,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    );
    if let (Some(halo), Some(light)) = (PathBuilder::from_circle(x, y, R), light) {
        fill(pm, &halo, light, ts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::arm::{Move, Side, pose_at};
    use crate::render::gear;
    use crate::render::solid::CLEATS;
    use std::time::{Duration, Instant};

    fn render_at(pose: Pose, scale: f32) -> Pixmap {
        let size = |v: f32| (v * scale) as u32;
        let mut pm = Pixmap::new(size(BOX.0), size(BOX.1)).unwrap();
        draw_robot(&mut pm, &pose, scale);
        pm
    }

    fn render(pose: Pose) -> Pixmap {
        render_at(pose, 2.0)
    }

    fn alpha(pm: &Pixmap, x: u32, y: u32) -> u8 {
        pm.pixel(x, y).unwrap().alpha()
    }

    fn with_body(body: Body) -> Pose {
        Pose {
            body,
            ..Pose::rest()
        }
    }

    fn facing(body: f32, head: f32) -> Turn {
        Turn {
            body,
            head,
            ..Turn::default()
        }
    }

    fn turned(body: f32, head: f32) -> Pose {
        Pose {
            turn: facing(body, head),
            ..Pose::rest()
        }
    }

    /// Solid bounding box: (left, top, right, bottom), inclusive.
    fn solid_box(pm: &Pixmap) -> (u32, u32, u32, u32) {
        let mut b = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..pm.height() {
            for x in 0..pm.width() {
                if alpha(pm, x, y) > 128 {
                    b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
                }
            }
        }
        b
    }

    fn glowing(pm: &Pixmap) -> usize {
        let glow = |p: &&tiny_skia::PremultipliedColorU8| p.green() > 200 && p.red() < 160;
        pm.pixels().iter().filter(glow).count()
    }

    #[test]
    fn he_turns_and_his_face_goes_with_his_head() {
        let lit = |body, head| glowing(&render(turned(body, head)));
        let ahead = lit(0.0, 0.0);
        assert!(ahead > 500);
        assert!(lit(60.0, 60.0) > ahead / 4, "still in view side on");
        assert_eq!(lit(180.0, 180.0), 0, "and gone from behind");
        assert!(lit(180.0, 0.0) > ahead / 2, "whichever way the body is");
        // Side on he shows less of his width.
        let wide = |yaw| {
            let b = solid_box(&render(turned(yaw, yaw)));
            b.2 - b.0
        };
        assert!(wide(90.0) + 40 < wide(0.0));
    }

    #[test]
    fn his_dent_stays_on_his_own_side() {
        // What he faces for a script doesn't flip him any more.
        let left = with_body(Body {
            facing: Facing::Left,
            ..Body::NEUTRAL
        });
        assert_eq!(render(left).data(), render(Pose::rest()).data());
        // Only which way he leans.
        let lean = |facing| {
            let body = Body {
                facing,
                lean: 20.0,
                ..Body::NEUTRAL
            };
            let b = solid_box(&render(with_body(body)));
            b.0 + b.2
        };
        assert!(lean(Facing::Left) + 20 < lean(Facing::Right));
    }

    #[test]
    fn nothing_he_does_is_cut_off_by_the_window() {
        use crate::act::player::Player;
        use crate::act::script::Catalogue;
        use crate::render::animation::Animator;
        // Where he touches the edge of his window, if he does.
        let cut = |pose: Pose| {
            let pm = render_at(pose, 1.0);
            let (w, h) = (pm.width(), pm.height());
            (0..w)
                .flat_map(|x| [(x, 0), (x, h - 1)])
                .chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]))
                .find(|&(x, y)| alpha(&pm, x, y) >= 90)
        };
        let all = std::sync::Mutex::new(std::collections::BTreeMap::new());
        let catalogue = Catalogue::builtin();
        let t0 = Instant::now();
        // Each direction on its own thread: they have nothing to do with each other.
        std::thread::scope(|s| {
            for (i, yaw) in [18.0_f32, -18.0, 60.0, -60.0].into_iter().enumerate() {
                let (catalogue, cut, all) = (&catalogue, &cut, &all);
                s.spawn(move || {
                    for id in catalogue.ids() {
                        let mut player = Player::new(catalogue.get(id).unwrap(), t0, i as u64);
                        let mut animator = Animator::new(t0, 1);
                        // Two minutes at most; what repeats has shown itself by then.
                        for frame in 0..1200 {
                            let now = t0 + Duration::from_millis(frame * 100);
                            // There at once, wherever it is.
                            let beat = player.step(now, true);
                            for (side, m) in beat.gestures {
                                animator.gesture(now, m, side);
                            }
                            let base = animator.pose(now);
                            let facing = if yaw < 0.0 {
                                Facing::Left
                            } else {
                                Facing::Right
                            };
                            let (mut reach, mut gear) = (beat.arms, beat.gear);
                            if yaw < 0.0 {
                                gear::mirror(&mut reach, &mut gear);
                            }
                            let base = Pose {
                                arms: [0, 1].map(|i| reach[i].or(base.arms[i])),
                                gear: held(&gear),
                                ..base
                            };
                            let body = Body {
                                facing,
                                ..beat.body.unwrap_or(Body::NEUTRAL)
                            };
                            let busy = body
                                != with_body(Body {
                                    facing,
                                    ..Body::NEUTRAL
                                })
                                .body
                                || base.arms.iter().any(Option::is_some);
                            // A sample is enough: the moves take a second or so.
                            if busy && (frame + i as u64).is_multiple_of(4) {
                                let turn = self::facing(yaw, yaw);
                                if let Some(at) = cut(Pose { body, turn, ..base }) {
                                    let what = (id.to_string(), yaw as i32);
                                    all.lock().unwrap().entry(what).or_insert((frame, at));
                                }
                            }
                            if player.done() {
                                break;
                            }
                        }
                    }
                });
            }
        });
        // Which, turned how: on what frame, and where.
        let all = all.into_inner().unwrap();
        assert!(all.is_empty(), "{all:#?}");
        // And thrown about while he stands.
        for lean in [-9.0, 9.0] {
            for yaw in [-60.0, 0.0, 60.0] {
                let mut pose = turned(yaw, yaw);
                pose.turn.lean = lean;
                pose.turn.squash = 0.1;
                pose.turn.sway = lean;
                pose.bob = 2.0;
                assert_eq!(cut(pose), None, "thrown");
                // Flying, he tilts the way he goes.
                pose.turn.tilt = 16.0_f32.copysign(lean);
                assert_eq!(cut(pose), None, "flying");
            }
        }
    }

    #[test]
    fn a_kept_picture_is_the_same_as_a_fresh_one() {
        let mut r = RobotRenderer::new(2.0);
        let arm = pose_at(Move::Wave, Side::Left, Duration::from_millis(400));
        let lean = Turn {
            lean: -4.3,
            sway: 3.0,
            squash: 0.04,
            ..facing(60.0, 41.0)
        };
        // In an order where each keeps some part of the one before.
        let poses = [
            Pose::rest(),
            Pose {
                bob: 1.5,
                eye_open: 0.3,
                ..Pose::rest()
            },
            turned(0.0, 20.0),
            Pose {
                arms: [arm, None],
                ..turned(0.0, 20.0)
            },
            Pose {
                bob: -2.0,
                carry: Some(true),
                ..turned(0.0, 20.0)
            },
            Pose {
                expression: Expression::Annoyed,
                from: Expression::Annoyed,
                ..turned(0.0, 20.0)
            },
            Pose {
                turn: lean,
                tread: -17.0,
                ..Pose::rest()
            },
            Pose {
                turn: lean,
                tread: 3.0,
                head: (1.5, 0.0),
                ..Pose::rest()
            },
            Pose::rest(),
        ];
        for pose in poses.iter().chain(&poses) {
            let mut kept = Pixmap::new(320, 280).unwrap();
            r.render(&mut kept, pose);
            let mut fresh = Pixmap::new(320, 280).unwrap();
            RobotRenderer::new(2.0).render(&mut fresh, pose);
            assert!(kept.data() == fresh.data(), "{pose:?}");
        }
        assert!(r.sprites.len() < 6, "only what lasts is kept");
    }

    #[test]
    fn an_angle_he_only_turns_through_is_not_kept() {
        let mut r = RobotRenderer::new(1.0);
        let mut pm = Pixmap::new(160, 140).unwrap();
        for yaw in 0..60 {
            r.render(&mut pm, &turned(yaw as f32, yaw as f32));
        }
        assert_eq!(r.sprites.len(), 0);
        for _ in 0..3 {
            r.render(&mut pm, &turned(60.0, 60.0));
        }
        assert_eq!(r.sprites.len(), 1);
    }

    #[test]
    fn any_size_can_be_drawn() {
        for scale in [0.05, 0.18, 0.5, 1.25, 3.0] {
            let pm = render_at(turned(18.0, -20.0), scale);
            assert!(pm.pixels().iter().any(|p| p.alpha() > 0), "{scale}");
        }
    }

    #[test]
    fn he_is_only_drawn_again_for_what_shows() {
        let r = RobotRenderer::new(2.0);
        let rest = r.key(&Pose::rest());
        let key = |turn| {
            r.key(&Pose {
                turn,
                ..Pose::rest()
            })
        };
        assert_eq!(key(facing(0.1, -0.2)), rest);
        assert_ne!(key(facing(1.0, 0.0)), rest);
        assert_ne!(key(facing(0.0, 1.0)), rest);
        let pushed = Turn {
            lean: 1.0,
            ..Turn::default()
        };
        assert_ne!(key(pushed), rest);
    }

    #[test]
    fn lean_stops_at_its_limit() {
        let at = |lean| {
            render(with_body(Body {
                lean,
                ..Body::NEUTRAL
            }))
        };
        assert_ne!(at(0.0).data(), at(20.0).data());
        assert_eq!(at(25.0).data(), at(90.0).data());
    }

    #[test]
    fn he_stands_and_lies_on_the_floor() {
        for yaw in [-60.0, -18.0, 0.0, 18.0, 60.0] {
            let floor = |body| {
                let pose = Pose {
                    body,
                    ..turned(yaw, yaw)
                };
                solid_box(&render(pose)).3
            };
            let n = Body::NEUTRAL;
            let standing = floor(n);
            for (what, body) in [
                ("lying", Body { lie: 1.0, ..n }),
                ("starting to lie down", Body { lie: 0.25, ..n }),
                ("half lying", Body { lie: 0.5, ..n }),
                ("nearly lying", Body { lie: 0.75, ..n }),
                (
                    "lying the other way",
                    Body {
                        lie: 1.0,
                        facing: Facing::Left,
                        ..n
                    },
                ),
                ("leaning", Body { lean: 20.0, ..n }),
                ("crouched", Body { crouch: 1.0, ..n }),
            ] {
                let off = floor(body).abs_diff(standing);
                assert!(off <= 10, "{what} at {yaw}: {off} px off the floor");
            }
        }
    }

    #[test]
    fn a_backflip_and_a_loose_cable_fit_in_his_window() {
        let clear = |body: Body| {
            let pm = render(Pose {
                body,
                turn: facing(18.0, 18.0),
                ..Pose::rest()
            });
            let (w, h) = (pm.width(), pm.height());
            let edge = (0..w).flat_map(|x| [(x, 0), (x, h - 1)]);
            let mut edge = edge.chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]));
            assert!(edge.all(|(x, y)| alpha(&pm, x, y) == 0), "{body:?}");
        };
        for step in 0..20 {
            let part = step as f32 / 20.0;
            clear(Body {
                flip: part,
                hop: 15.0,
                ..Body::NEUTRAL
            });
            clear(Body {
                spin: part,
                cable: 1.0,
                ..Body::NEUTRAL
            });
        }
    }

    #[test]
    fn a_whole_turn_or_flip_leaves_him_as_he_was() {
        let r = RobotRenderer::new(1.0);
        let key = |spin, flip| {
            r.key(&with_body(Body {
                spin,
                flip,
                ..Body::NEUTRAL
            }))
        };
        assert_eq!(key(0.0, 0.0), key(3.0, -1.0));
        assert_eq!(key(0.25, 0.0), key(-0.75, 1.0));
        assert_ne!(key(0.0, 0.0), key(0.0, 0.5));
    }

    #[test]
    fn sad_and_crying_droop_the_antenna() {
        let at_night = |e| Antenna::of(e, true, 0);
        let rest = at_night(Expression::Idle);
        for e in [Expression::Sad, Expression::Crying] {
            let a = at_night(e);
            assert!(a.lean.0 > rest.lean.0 && a.lean.1 > rest.lean.1, "{e:?}");
            assert!(a.lit < rest.lit, "{e:?}");
        }
    }

    #[test]
    fn his_lamp_is_lit_after_sunset_and_green_while_he_sleeps() {
        for e in Expression::ALL {
            let lit = |dark| Antenna::of(e, dark, 0).lit > 0.0;
            assert!(!lit(false), "{e:?} by day");
            // Not asleep, and not while he plays dead.
            let out = matches!(e, Expression::Sleeping | Expression::Out);
            assert_eq!(lit(true), !out, "{e:?} at night");
        }
        // What shows in the middle of it.
        let lamp = |pose: Pose| {
            let (x, y) = Stance::of(&pose).lamp(&Antenna::now(&pose), 0.0);
            let at = |v: f32| ((v + INSET.0) * 2.0) as u32;
            let p = render(pose).pixel(at(x), at(y)).unwrap();
            [p.red(), p.green(), p.blue()].map(i32::from)
        };
        let up = |dark| Pose {
            dark,
            ..Pose::rest()
        };
        let [r, _, b] = lamp(up(false));
        assert!(r - b < 40, "plain glass by day");
        let [r, _, b] = lamp(up(true));
        assert!(r > 240 && r - b > 40, "warm light at night: {r} {b}");
        for dark in [false, true] {
            let [r, g, b] = lamp(Pose {
                expression: Expression::Sleeping,
                from: Expression::Sleeping,
                charge: CHARGE_STEPS,
                ..up(dark)
            });
            assert!(g > r + 40 && g > b + 40, "green asleep: {r} {g} {b}");
        }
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

    #[test]
    fn robot_corners_transparent_center_opaque() {
        let mut pm = Pixmap::new(320, 280).unwrap();
        draw_robot(&mut pm, &Pose::rest(), 2.0);
        for (x, y) in [(0, 0), (319, 0), (0, 279), (319, 279)] {
            assert_eq!(alpha(&pm, x, y), 0, "corner ({x},{y}) should be clear");
        }
        assert_eq!(alpha(&pm, 160, 140), 255, "face should be opaque");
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

    #[test]
    fn he_is_yellow_with_a_little_rust() {
        let pm = render_at(Pose::rest(), 2.0);
        let area = |x: std::ops::Range<u32>, y: std::ops::Range<u32>| {
            let all = y.flat_map(|y| x.clone().map(move |x| (x, y)));
            let all: Vec<_> = all.map(|(x, y)| pm.pixel(x, y).unwrap()).collect();
            let part = |f: fn(i32, i32, i32) -> bool| {
                let is = |p: &&tiny_skia::PremultipliedColorU8| {
                    f(p.red().into(), p.green().into(), p.blue().into())
                };
                all.iter().filter(is).count() as f32 / all.len() as f32
            };
            let yellow = part(|r, g, b| r > b + 60 && g > 100);
            // Redder than the paint is, even in the shade.
            (yellow, part(|r, g, b| r > b + 25 && g * 100 < r * 62))
        };
        // Over his screen; the lower corner that has rusted; the one that has not.
        let (brow, old, good) = (
            area(90..230, 98..104),
            area(80..94, 200..212),
            area(228..242, 200..212),
        );
        assert!(brow.0 > 0.6 && brow.1 < 0.1, "{brow:?}");
        assert!(old.1 > 0.3 && good.1 < 0.1, "{old:?} {good:?}");
        // Looked after, all in all.
        let whole = area(0..320, 80..280);
        assert!((0.002..0.05).contains(&whole.1), "{whole:?}");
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

    #[test]
    fn crouching_lowers_the_head() {
        let top = |crouch| {
            solid_box(&render(with_body(Body {
                crouch,
                ..Body::NEUTRAL
            })))
            .1
        };
        assert!(top(1.0) >= top(0.0) + 6);
    }

    #[test]
    fn lying_is_wider_than_tall() {
        let b = solid_box(&render(with_body(Body {
            lie: 1.0,
            ..Body::NEUTRAL
        })));
        assert!(b.2 - b.0 > b.3 - b.1, "{b:?}");
    }

    #[test]
    fn he_stands_in_the_middle() {
        let b = solid_box(&render_at(Pose::rest(), 1.0));
        assert!(b.0 >= 15 && 159 - b.2 >= 15, "{b:?}");
        assert!(b.0.abs_diff(159 - b.2) <= 3, "{b:?}");
    }

    #[test]
    fn the_tracks_roll_and_a_lap_puts_the_missing_cleat_back() {
        let at = |tread| {
            render(Pose {
                tread,
                ..turned(60.0, 60.0)
            })
        };
        let rest = at(0.0);
        assert_ne!(rest.data(), at(2.0).data());
        assert_ne!(
            rest.data(),
            at(TRACK_LOOP / CLEATS as f32).data(),
            "the gap moves"
        );
        assert_eq!(rest.data(), at(TRACK_LOOP * 3.0).data());
    }

    /// `cells` side by side on blue, `SKIPPER_PREVIEW` the file to write.
    fn sheet(cells: &[Pose], across: usize) {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let down = cells.len().div_ceil(across);
        let mut sheet = Pixmap::new(320 * across as u32, 280 * down as u32).unwrap();
        sheet.fill(Color::from_rgba8(0x5b, 0x7f, 0xa6, 255));
        for (i, pose) in cells.iter().enumerate() {
            let (x, y) = ((i % across) as i32 * 320, (i / across) as i32 * 280);
            let (paint, ts) = (Default::default(), Transform::identity());
            sheet.draw_pixmap(x, y, render(*pose).as_ref(), &paint, ts, None);
        }
        sheet.save_png(path).unwrap();
    }

    /// Dev aid: `SKIPPER_PREVIEW=/path.png cargo test -p skipper turning_sheet -- --ignored`
    #[test]
    #[ignore = "writes a picture"]
    fn turning_sheet() {
        let yaws = [0, 18, 45, 60, 90, 135, 180, 225, 270, 300, -18, 0];
        let mut cells: Vec<Pose> = yaws.iter().map(|y| turned(*y as f32, *y as f32)).collect();
        cells[11].turn.head = 35.0;
        sheet(&cells, 4);
    }

    /// Dev aid, as above: up close, for the outline.
    #[test]
    #[ignore = "writes a picture"]
    fn close_sheet() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let mut sheet = Pixmap::new(640 * 3, 560 * 2).unwrap();
        sheet.fill(Color::from_rgba8(0x5b, 0x7f, 0xa6, 255));
        for (i, yaw) in [18.0, 45.0, 60.0, 90.0, 180.0, -60.0]
            .into_iter()
            .enumerate()
        {
            let (x, y) = ((i % 3) as i32 * 640, (i / 3) as i32 * 560);
            let (paint, ts) = (Default::default(), Transform::identity());
            let him = render_at(turned(yaw, yaw), 4.0);
            sheet.draw_pixmap(x, y, him.as_ref(), &paint, ts, None);
        }
        sheet.save_png(path).unwrap();
    }

    /// Dev aid, as above: his lamp by day, by night and asleep.
    #[test]
    #[ignore = "writes a picture"]
    fn lamp_sheet() {
        use Expression::*;
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let mut sheet = Pixmap::new(480 * 4, 420 * 3).unwrap();
        for (i, (expression, dark, charge)) in [
            (Idle, false, 0),
            (Alert, false, 0),
            (Sleeping, false, 3),
            (Sleeping, false, CHARGE_STEPS),
            (Idle, true, 0),
            (Alert, true, 0),
            (Sleeping, true, 1),
            (Sleeping, true, CHARGE_STEPS),
            (Annoyed, true, 0),
            (Thinking, true, 0),
            (Pleased, true, 0),
            (Sad, true, 0),
        ]
        .into_iter()
        .enumerate()
        {
            let pose = Pose {
                expression,
                from: expression,
                dark,
                charge,
                ..turned(18.0, 18.0)
            };
            let mut cell = Pixmap::new(480, 420).unwrap();
            cell.fill(if dark {
                Color::from_rgba8(0x1c, 0x22, 0x2c, 255)
            } else {
                Color::from_rgba8(0xc9, 0xd3, 0xdc, 255)
            });
            let (paint, ts) = (Default::default(), Transform::identity());
            cell.draw_pixmap(0, 0, render_at(pose, 3.0).as_ref(), &paint, ts, None);
            let (x, y) = ((i % 4) as i32 * 480, (i / 4) as i32 * 420);
            sheet.draw_pixmap(x, y, cell.as_ref(), &paint, ts, None);
        }
        sheet.save_png(path).unwrap();
    }

    /// Dev aid, as above: every posture, turned four ways.
    #[test]
    #[ignore = "writes a picture"]
    fn body_sheet() {
        let n = Body::NEUTRAL;
        let mut cells = vec![];
        for body in [
            Body { crouch: 1.0, ..n },
            Body { lean: 20.0, ..n },
            Body { lean: -12.0, ..n },
            Body {
                head_tilt: 20.0,
                ..n
            },
            Body { lie: 0.5, ..n },
            Body { lie: 1.0, ..n },
        ] {
            for yaw in [0.0, 18.0, -18.0, 60.0, -60.0] {
                let facing = if yaw < 0.0 {
                    Facing::Left
                } else {
                    Facing::Right
                };
                let body = Body { facing, ..body };
                cells.push(Pose {
                    body,
                    ..turned(yaw, yaw)
                });
            }
        }
        sheet(&cells, 5);
    }

    fn held(gear: &[Placed]) -> [Option<Placed>; HELD_MOST] {
        let mut held = gear.iter().filter(|p| p.at != gear::Spot::Yard).copied();
        std::array::from_fn(|_| held.next())
    }

    /// Dev aid: one activity as a film strip with all that's beside him, `SKIPPER_SCENE` its id.
    /// `SKIPPER_SEED` picks among its endings, `SKIPPER_CLICK` clicks him when he waits for it,
    /// and `SKIPPER_FROM`/`SKIPPER_TO` (seconds) look closer at a part of it.
    #[test]
    #[ignore = "writes a picture"]
    fn scene_sheet() {
        use crate::act::player::{Player, Travel};
        use crate::act::script::{Catalogue, Effect, Gait};
        use crate::app::yard::{ABOVE, AHEAD, BEHIND, BELOW};
        use crate::render::animation::Animator;
        let id = std::env::var("SKIPPER_SCENE").expect("set SKIPPER_SCENE");
        let number = |name| std::env::var(name).ok().map(|s| s.parse::<f32>().unwrap());
        let seed = number("SKIPPER_SEED").unwrap_or(1.0) as u64;
        let scenes = Catalogue::builtin();
        let script = scenes.get(&id).expect("no such scene");
        let t0 = Instant::now();
        let mut player = Player::new(script, t0, seed);
        let mut him = Animator::new(t0, 1);
        let mut walked = None;
        let (mut from, mut to, mut since, mut takes) = ((0.0, 0.0), (0.0, 0.0), t0, 1.0);
        // Turned, with the yard, and where his window is; the first floor is at 0.
        let (mut frames, mut yaw, mut floor) = (vec![], 18.0_f32, None);
        for n in 0.. {
            let now = t0 + Duration::from_millis(33 * n);
            // Whatever way he has to go takes him half a second.
            let there = walked.is_some_and(|since| now >= since + Duration::from_millis(500));
            if player.awaits_click() && std::env::var("SKIPPER_CLICK").is_ok() {
                player.click();
            }
            let beat = player.step(now, there);
            let part = (now - since).as_secs_f32() / takes;
            let mix = |a: f32, b: f32| a + (b - a) * part.min(1.0);
            let at: (f32, f32) = (mix(from.0, to.0), mix(from.1, to.1));
            let mut aim = if part < 1.0 { yaw } else { 18.0 };
            walked = match beat.travel {
                Some(Travel::ToPlace { .. }) => walked.or(Some(now)),
                Some(Travel::By {
                    dx, dy, ms, gait, ..
                }) => {
                    (from, to) = (at, (at.0 + dx, at.1 + dy));
                    (since, takes) = (now, ms.max(1) as f32 / 1000.0);
                    aim = match gait {
                        Gait::Side => 18.0,
                        Gait::Forward if dx != 0.0 => 60.0_f32.copysign(dx),
                        Gait::Backward if dx != 0.0 => 60.0_f32.copysign(-dx),
                        _ => 18.0,
                    };
                    None
                }
                None => None,
            };
            yaw = aim;
            him.set_activity_face(beat.face);
            for (side, m) in beat.gestures {
                him.gesture(now, m, side);
            }
            for effect in beat.effects {
                match effect {
                    Effect::Spark => him.spark(now),
                    Effect::Bolt => him.drop_bolt(now),
                    _ => {}
                }
            }
            if beat.gear.iter().any(|p| p.at == gear::Spot::Yard) {
                floor.get_or_insert(at);
            }
            let base = him.pose(now);
            let pose = Pose {
                body: beat.body.unwrap_or(Body::NEUTRAL),
                turn: facing(yaw, yaw),
                dark: true,
                arms: [0, 1].map(|i| beat.arms[i].or(base.arms[i])),
                gear: held(&beat.gear),
                ..base
            };
            frames.push((pose, at, beat.gear, floor));
            if player.done() {
                break;
            }
        }
        println!("{id}: {:.1} s", frames.len() as f32 * 0.033);
        let frame = |name, or: usize| number(name).map_or(or, |s| (s / 0.033) as usize);
        let (first, last) = (frame("SKIPPER_FROM", 0), frame("SKIPPER_TO", usize::MAX));
        let last = last.min(frames.len() - 1);
        let wide = script.has_yard();
        let (across, down) = if wide { (5, 7) } else { (8, 4) };
        let shown = across * down;
        const SCALE: f32 = 1.25;
        let px = |v: f32| (v * SCALE) as i32;
        // Room to move about in.
        let (left, w) = if wide {
            (BEHIND + 25.0, BEHIND + AHEAD + 30.0)
        } else {
            (100.0, 200.0)
        };
        let h = if wide { ABOVE + BELOW + 6.0 } else { 150.0 };
        let base = if wide { ABOVE + 4.0 } else { 142.0 };
        let (cw, ch) = (px(w), px(h));
        let mut sheet =
            Pixmap::new((cw * across as i32) as u32, (ch * down as i32) as u32).unwrap();
        sheet.fill(Color::from_rgba8(0x5b, 0x7f, 0xa6, 255));
        let (paint, ts) = (Default::default(), Transform::identity());
        for i in 0..shown {
            let (pose, at, gear, floor) = &frames[first + i * (last - first) / (shown - 1)];
            let mut cell = Pixmap::new(cw as u32, ch as u32).unwrap();
            let shade = if (i + i / across) % 2 == 0 {
                0xa6
            } else {
                0x9c
            };
            cell.fill(Color::from_rgba8(0x5b, 0x7f, shade, 255));
            // The yard stays, and he moves; without one he is kept in view.
            let off = floor.map_or((0.0, at.1), |f: (f32, f32)| (at.0 - f.0, at.1 - f.1));
            let x = px(left + off.0 - 80.0);
            let y = px(base + off.1 - 134.0);
            cell.draw_pixmap(x, y, render_at(*pose, SCALE).as_ref(), &paint, ts, None);
            if wide {
                let mut yard = Pixmap::new(cw as u32, ch as u32).unwrap();
                gear::draw_yard(&mut yard, gear, (left, base), SCALE);
                cell.draw_pixmap(0, 0, yard.as_ref(), &paint, ts, None);
            }
            let (x, y) = ((i % across) as i32 * cw, (i / across) as i32 * ch);
            sheet.draw_pixmap(x, y, cell.as_ref(), &paint, ts, None);
        }
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        sheet.save_png(path).unwrap();
    }

    /// Dev aid, as above: every arm move halfway, and at a quarter.
    #[test]
    #[ignore = "writes a picture"]
    fn arm_sheet() {
        let mut cells = vec![];
        for m in Move::ALL {
            for (yaw, quarter) in [(0.0, 1), (0.0, 2), (18.0, 2), (-18.0, 2), (60.0, 2)] {
                let at = m.length() * quarter / 4;
                cells.push(Pose {
                    arms: Side::BOTH.map(|side| pose_at(m, side, at)),
                    ..turned(yaw, yaw)
                });
            }
        }
        for carry in [true, false] {
            for yaw in [0.0, 18.0, -18.0, 60.0, -60.0] {
                cells.push(Pose {
                    arms: crate::render::arm::carrying(),
                    carry: Some(carry),
                    ..turned(yaw, yaw)
                });
            }
        }
        for (i, yaw) in [0.0, 18.0, -18.0, 60.0, -60.0].into_iter().enumerate() {
            cells.push(Pose {
                bolt: Some(0.2 + 0.15 * i as f32),
                thruster: 1 + i as u8 % 2,
                crackle: 1 + i as u8 % 3,
                desk: false,
                ..turned(yaw, yaw)
            });
        }
        sheet(&cells, 5);
    }

    /// `cargo test --release -p skipper bench_draw -- --ignored --nocapture`
    #[test]
    #[ignore = "measures"]
    fn bench_draw() {
        use crate::render::corner;
        let t = Instant::now();
        let mut r = RobotRenderer::new(2.0);
        eprintln!(
            "his paint, once: {:.0} ms",
            t.elapsed().as_secs_f64() * 1000.0
        );
        let mut pm = Pixmap::new(320, 280).unwrap();
        let things = corner::Stands {
            cubes: vec![false; 10],
            plant: 4,
            kept: 3,
            painting: vec![90, 45, 130, 0, 60, 20, 0],
            crew: vec![],
        };
        let mut all = Pixmap::new(600, 200).unwrap();
        for what in ["once", "kept"] {
            let t = Instant::now();
            things.draw(&mut all, 0, 2.0);
            eprintln!(
                "his things, {what}: {:.2} ms",
                t.elapsed().as_secs_f64() * 1000.0
            );
            let t = Instant::now();
            props::desk(&mut pm, 2.0);
            eprintln!(
                "his desk, {what}: {:.2} ms",
                t.elapsed().as_secs_f64() * 1000.0
            );
        }
        let mut time = |what: &str, pose: fn(f32) -> Pose| {
            r.render(&mut pm, &pose(-1.0));
            // The best of a few, as other programs only ever slow it down.
            let best = (0..5).map(|n| {
                let t = Instant::now();
                for i in 0..20 {
                    r.render(&mut pm, &pose((n * 20 + i) as f32));
                }
                t.elapsed().as_secs_f64() * 50.0
            });
            let best = best.fold(f64::MAX, f64::min);
            eprintln!("{what}: {best:.2} ms a frame");
        };
        time("driving", |i| Pose {
            tread: i,
            turn: Turn {
                lean: (i * 0.3).sin() * 5.0,
                sway: 3.0,
                ..facing(60.0, 60.0)
            },
            ..Pose::rest()
        });
        time("turning", |i| turned(i * 0.7, i * 0.7 + 5.0));
        time("only the head", |i| turned(18.0, i * 0.5));
        time("only the face", |i| Pose {
            expression: Expression::Talking,
            from: Expression::Talking,
            mouth: (i * 0.1) % 1.0,
            look: ((i * 0.01) % 1.0, 0.0),
            ..turned(18.0, 18.0)
        });
        time("only an arm", |i| Pose {
            arms: [
                pose_at(
                    Move::Wave,
                    Side::Left,
                    Duration::from_millis(100 + i as u64 * 2 % 700),
                ),
                None,
            ],
            ..turned(18.0, 18.0)
        });
        time("at rest", |i| Pose {
            bob: i % 4.0,
            ..turned(18.0, 18.0)
        });
    }
}
