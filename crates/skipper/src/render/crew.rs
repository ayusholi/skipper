//! The crew beside his corner: one model at half his size, told apart by paint and badge.

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::rc::Rc;

use skipper_protocol::{Duty, Hand, Mood, Paint as Coat};
use tiny_skia::{
    Color, ColorU8, GradientStop, PathBuilder, Pixmap, Point, RadialGradient, SpreadMode, Transform,
};

use super::age::{cloud, noise};
use super::animation::{Pose, Turn};
use super::figure::{Stance, groove, plate, sideways, upward};
use super::paint::*;
use super::robot::{BOX, INSET, draw_shadow, figure_ts};
use super::solid::{self, Canvas, Mat, Mesh, P2, Paint, Place, Slab, project, round_box};

pub const SIZE: f32 = 0.5;
/// Turned toward the cubes and Skipper, who are to their right, degrees.
const TOWARD_HIM: f32 = 24.0;

#[derive(Clone, Copy, Debug)]
enum Eyes {
    /// Where to, -1 to 1 each way; how far the shutters are down; how much they slope inward.
    Open {
        look: P2,
        shut: f32,
        frown: f32,
    },
    Smiling,
}

impl Eyes {
    /// `beat`, 0 to 3, is how far they are through looking left, ahead, right and ahead.
    fn of(mood: Mood, beat: u8) -> Eyes {
        let (look, shut, frown) = match mood {
            Mood::Idle => ((0.12, 0.02), 0.13, 0.0),
            Mood::Thinking => (
                [(-0.9, 0.25), (0.0, 0.25), (0.9, 0.25)][[0, 1, 2, 1][usize::from(beat % 4)]],
                0.18,
                0.0,
            ),
            Mood::Alert => ((0.0, 0.1), 0.2, -0.22),
            Mood::Annoyed => ((0.0, 0.25), 0.3, 0.32),
            Mood::Sleeping => ((0.1, 0.25), 0.66, 0.0),
            Mood::Pleased => return Eyes::Smiling,
        };
        Eyes::Open { look, shut, frown }
    }
}

/// Light, main and dark.
fn coat(c: Coat) -> [Color; 3] {
    match c {
        Coat::Blue => [
            rgb(0x7c, 0xb8, 0xee),
            rgb(0x36, 0x7c, 0xc4),
            rgb(0x1d, 0x4c, 0x82),
        ],
        Coat::Green => [
            rgb(0x8c, 0xd6, 0xae),
            rgb(0x3f, 0x9c, 0x6e),
            rgb(0x20, 0x5e, 0x40),
        ],
        Coat::Red => [
            rgb(0xf0, 0x92, 0x80),
            rgb(0xc6, 0x40, 0x34),
            rgb(0x7c, 0x22, 0x1e),
        ],
        Coat::Violet => [
            rgb(0xbe, 0xa6, 0xe4),
            rgb(0x82, 0x64, 0xb8),
            rgb(0x4e, 0x38, 0x76),
        ],
        Coat::Orange => [
            rgb(0xee, 0xa8, 0x68),
            rgb(0xcc, 0x70, 0x2a),
            rgb(0x86, 0x44, 0x16),
        ],
        Coat::Silver => [
            rgb(0xe2, 0xe7, 0xec),
            rgb(0xb2, 0xba, 0xc2),
            rgb(0x78, 0x82, 0x8c),
        ],
    }
}

fn flat(c: Color) -> Mat {
    Mat::Flat([c.red(), c.green(), c.blue()].map(|v| v * 255.0))
}

fn mixed(a: Color, b: Color, t: f32) -> Color {
    let m = |a: f32, b: f32| a + (b - a) * t;
    Color::from_rgba(
        m(a.red(), b.red()),
        m(a.green(), b.green()),
        m(a.blue(), b.blue()),
        1.0,
    )
    .unwrap()
}

const FRONT: usize = 0;
const SIDE: usize = 1;
const CHEST: usize = 2;
const FLANK: usize = 3;
const EYES: usize = 4;
const AREA: [f32; 4] = [0.0, 0.0, 120.0, 120.0];

const GRAPHITE: Color = rgb(0x4a, 0x50, 0x59);
const GRAPHITE_DEEP: Color = rgb(0x2b, 0x30, 0x37);
const SHELL: Color = rgb(0xd2, 0xd6, 0xda);
const METAL: Color = rgb(0x7c, 0x84, 0x8d);
const LENS: Color = rgb(0x9c, 0xee, 0xe2);

const EYE: [P2; 2] = [(43.5, 59.5), (76.5, 59.5)];
const EYE_R: f32 = 11.5;

fn picture(fine: f32, draw: impl Fn(&mut Pixmap, Transform)) -> Paint {
    let [x0, y0, x1, y1] = AREA;
    let mut pm = Pixmap::new(((x1 - x0) * fine) as u32, ((y1 - y0) * fine) as u32).unwrap();
    draw(
        &mut pm,
        Transform::from_scale(fine, fine).pre_translate(-x0, -y0),
    );
    Paint::new(&pm, (x0, y0), fine)
}

/// Fresh paint isn't quite even: a fine grain, and faint smudges.
fn grain(pm: &mut Pixmap, ts: Transform, seed: u32) {
    let w = pm.width() as usize;
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let x = ((i % w) as f32 + 0.5) / ts.sx;
        let y = ((i / w) as f32 + 0.5) / ts.sy;
        let k = 1.0
            + 0.05 * (noise(x * 3.1, y * 3.1, seed) - 0.5)
            + 0.13 * (cloud(x * 0.05, y * 0.05, seed + 5) - 0.5);
        let c = px.demultiply();
        let [r, g, b] = [c.red(), c.green(), c.blue()].map(|v| (f32::from(v) * k).min(255.0) as u8);
        *px = ColorU8::from_rgba(r, g, b, c.alpha()).premultiply();
    }
}

fn screw(pm: &mut Pixmap, x: f32, y: f32, ts: Transform) {
    dot(pm, x + 0.2, y + 0.4, 1.8, with_alpha(Color::BLACK, 0.4), ts);
    dot(pm, x, y, 1.45, rgb(0x8e, 0x96, 0x9e), ts);
    dot(
        pm,
        x - 0.35,
        y - 0.4,
        0.7,
        with_alpha(Color::WHITE, 0.6),
        ts,
    );
    stroke(
        pm,
        &line(x - 0.8, y + 0.5, x + 0.8, y - 0.5),
        with_alpha(Color::BLACK, 0.6),
        0.45,
        ts,
    );
}

fn paint_front(pm: &mut Pixmap, [_, main, deep]: [Color; 3], ts: Transform) {
    fill(
        pm,
        &rrect(0.0, 0.0, 120.0, 120.0, 1.0),
        vgrad(30.0, 90.0, main, mixed(main, deep, 0.3)),
        ts,
    );
    grain(pm, ts, 3);
    // A lid over the brow, and a chin plate.
    let lid = poly(
        &[(37.0, 26.0), (40.0, 38.0), (80.0, 38.0), (83.0, 26.0)],
        false,
    );
    groove(pm, &lid, 0.7, ts);
    groove(pm, &line(16.0, 83.4, 104.0, 83.4), 0.6, ts);
    for x in [27.0, 93.0] {
        screw(pm, x, 38.4, ts);
    }
}

fn paint_side(pm: &mut Pixmap, [_, main, deep]: [Color; 3], ts: Transform) {
    fill(
        pm,
        &rrect(0.0, 0.0, 120.0, 120.0, 1.0),
        vgrad(30.0, 90.0, main, mixed(main, deep, 0.35)),
        ts,
    );
    grain(pm, ts, 9);
    groove(pm, &line(47.0, 20.0, 47.0, 100.0), 0.7, ts);
    groove(pm, &line(47.0, 83.4, 100.0, 83.4), 0.6, ts);
    for i in 0..3 {
        groove(
            pm,
            &line(64.0, 74.0 + 3.0 * i as f32, 74.0, 74.0 + 3.0 * i as f32),
            1.2,
            ts,
        );
    }
    for (x, y) in [(52.0, 38.0), (75.0, 38.0)] {
        screw(pm, x, y, ts);
    }
}

fn paint_chest(pm: &mut Pixmap, duty: Duty, [_, main, deep]: [Color; 3], ts: Transform) {
    fill(
        pm,
        &rrect(0.0, 80.0, 120.0, 40.0, 1.0),
        vgrad(88.0, 112.0, GRAPHITE, GRAPHITE_DEEP),
        ts,
    );
    grain(pm, ts, 15);
    fill(pm, &rrect(10.0, 107.6, 100.0, 2.2, 0.3), solid(main), ts);
    for x in [44.0, 76.0] {
        groove(pm, &line(x, 86.0, x, 106.5), 0.6, ts);
    }
    for i in 0..3 {
        let y = 95.5 + 3.0 * i as f32;
        groove(pm, &line(35.0, y, 40.0, y), 1.1, ts);
    }
    screw(pm, 82.0, 94.0, ts);
    screw(pm, 82.0, 103.5, ts);
    // The badge: enamel in a metal rim.
    let (x, y, r) = (60.0, 98.2, 8.2);
    dot(
        pm,
        x + 0.3,
        y + 0.8,
        r + 0.5,
        with_alpha(Color::BLACK, 0.5),
        ts,
    );
    dot(pm, x, y, r, METAL, ts);
    if let Some(p) = PathBuilder::from_circle(x, y - 0.1, r - 0.4) {
        stroke(pm, &p, with_alpha(Color::WHITE, 0.45), 0.5, ts);
    }
    dot(pm, x, y, r - 1.1, rgb(0xee, 0xef, 0xec), ts);
    // Dark enough to be read on silver too.
    sign(pm, duty, (x, y), mixed(deep, GRAPHITE_DEEP, 0.4), ts);
}

fn sign(pm: &mut Pixmap, duty: Duty, (x, y): P2, ink: Color, ts: Transform) {
    match duty {
        Duty::Research => {
            if let Some(p) = PathBuilder::from_circle(x - 1.0, y - 1.0, 2.9) {
                stroke(pm, &p, ink, 1.5, ts);
            }
            stroke(pm, &line(x + 1.4, y + 1.4, x + 4.1, y + 4.1), ink, 2.1, ts);
        }
        Duty::CatchUp => {
            for (i, w) in [6.4, 6.4, 3.8].into_iter().enumerate() {
                let y = y - 3.0 + 3.0 * i as f32;
                dot(pm, x - 3.6, y, 0.9, ink, ts);
                stroke(pm, &line(x - 1.4, y, x - 2.4 + w, y), ink, 1.4, ts);
            }
        }
        Duty::Fix => {
            stroke(pm, &line(x - 3.2, y + 3.4, x + 1.2, y - 1.0), ink, 2.2, ts);
            dot(pm, x + 2.0, y - 1.9, 2.9, ink, ts);
            stroke(
                pm,
                &line(x + 2.4, y - 2.3, x + 5.2, y - 5.1),
                rgb(0xee, 0xef, 0xec),
                2.1,
                ts,
            );
        }
        Duty::Several => {
            for i in 0..8 {
                let (s, c) = (i as f32 * TAU / 8.0).sin_cos();
                stroke(
                    pm,
                    &line(x + 2.6 * c, y + 2.6 * s, x + 4.4 * c, y + 4.4 * s),
                    ink,
                    1.6,
                    ts,
                );
            }
            dot(pm, x, y, 3.4, ink, ts);
            dot(pm, x, y, 1.4, rgb(0xee, 0xef, 0xec), ts);
        }
    }
}

fn glow(pm: &mut Pixmap, (x, y): P2, r: f32, stops: &[(f32, Color, f32)], ts: Transform) {
    let at = Point::from_xy(x, y);
    let stops = stops
        .iter()
        .map(|&(p, c, a)| GradientStop::new(p, with_alpha(c, a)))
        .collect();
    let light = RadialGradient::new(
        at,
        0.0,
        at,
        r,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    );
    if let (Some(o), Some(l)) = (PathBuilder::from_circle(x, y, r), light) {
        fill(pm, &o, l, ts);
    }
}

/// Two lenses: coated glass, a lit iris behind it, and shutters.
fn paint_eyes(pm: &mut Pixmap, eyes: Eyes, ts: Transform) {
    let black = rgb(0x07, 0x0a, 0x0e);
    fill(pm, &rrect(0.0, 0.0, 120.0, 120.0, 1.0), solid(black), ts);
    for (i, (cx, cy)) in EYE.into_iter().enumerate() {
        let r = EYE_R;
        glow(
            pm,
            (cx, cy),
            r + 1.0,
            &[
                (0.0, rgb(0x16, 0x22, 0x2c), 1.0),
                (0.75, rgb(0x0c, 0x13, 0x1a), 1.0),
                (1.0, black, 1.0),
            ],
            ts,
        );
        match eyes {
            Eyes::Open { look, shut, frown } => {
                let (x, y) = (cx + look.0 * r * 0.34, cy + look.1 * r * 0.34);
                let teal = rgb(0x2a, 0x7c, 0x82);
                let pale = rgb(0xd8, 0xf8, 0xf2);
                glow(
                    pm,
                    (x, y),
                    r * 1.0,
                    &[(0.0, teal, 0.6), (0.6, teal, 0.45), (1.0, teal, 0.0)],
                    ts,
                );
                glow(
                    pm,
                    (x, y),
                    r * 0.64,
                    &[
                        (0.0, pale, 1.0),
                        (0.5, LENS, 1.0),
                        (0.8, rgb(0x54, 0xb4, 0xb0), 1.0),
                        (0.93, teal, 0.9),
                        (1.0, teal, 0.0),
                    ],
                    ts,
                );
                for k in 0..18 {
                    let (s, c) = (k as f32 * TAU / 18.0).sin_cos();
                    stroke(
                        pm,
                        &line(
                            x + c * r * 0.34,
                            y + s * r * 0.34,
                            x + c * r * 0.56,
                            y + s * r * 0.56,
                        ),
                        with_alpha(rgb(0x1a, 0x5a, 0x60), 0.28),
                        0.35,
                        ts,
                    );
                }
                glow(
                    pm,
                    (x, y),
                    r * 0.32,
                    &[(0.0, black, 1.0), (0.78, black, 1.0), (1.0, black, 0.0)],
                    ts,
                );
                let inward = if i == 0 { 1.0 } else { -1.0 };
                let top = cy - r + shut * 2.0 * r;
                let tip = frown * r * inward;
                if shut > 0.0 {
                    let blade = poly(
                        &[
                            (cx - r - 2.0, top - tip),
                            (cx + r + 2.0, top + tip),
                            (cx + r + 2.0, cy - r - 4.0),
                            (cx - r - 2.0, cy - r - 4.0),
                        ],
                        true,
                    );
                    fill(
                        pm,
                        &blade,
                        vgrad(
                            cy - r,
                            top + 1.0,
                            rgb(0x33, 0x39, 0x41),
                            rgb(0x59, 0x61, 0x6b),
                        ),
                        ts,
                    );
                    let edge = line(cx - r - 2.0, top - tip, cx + r + 2.0, top + tip);
                    stroke(
                        pm,
                        &edge,
                        with_alpha(Color::BLACK, 0.7),
                        1.2,
                        ts.pre_translate(0.0, 0.7),
                    );
                    stroke(pm, &edge, rgb(0x8f, 0x99, 0xa4), 0.6, ts);
                }
            }
            Eyes::Smiling => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - r * 0.52, cy + r * 0.22);
                pb.quad_to(cx, cy - r * 0.66, cx + r * 0.52, cy + r * 0.22);
                if let Some(p) = pb.finish() {
                    for (w, a) in [(6.5, 0.12), (4.4, 0.22), (2.5, 1.0)] {
                        stroke(pm, &p, with_alpha(LENS, a), w, ts);
                    }
                }
            }
        }
        // The room, in the coating.
        glow(
            pm,
            (cx - r * 0.36, cy - r * 0.42),
            r * 0.36,
            &[
                (0.0, Color::WHITE, 0.55),
                (0.55, Color::WHITE, 0.22),
                (1.0, Color::WHITE, 0.0),
            ],
            ts,
        );
        glow(
            pm,
            (cx + r * 0.42, cy + r * 0.5),
            r * 0.3,
            &[
                (0.0, rgb(0x9a, 0xb4, 0xff), 0.28),
                (1.0, rgb(0x9a, 0xb4, 0xff), 0.0),
            ],
            ts,
        );
    }
}

fn box_(
    o: &[P2],
    middle: P2,
    z: P2,
    bevel: f32,
    taper: f32,
    mats: [Mat; 3],
    window: Option<(&[P2], f32, Mat)>,
) -> Vec<Mesh> {
    let mut all = Slab {
        taper,
        mats,
        window,
        ..Slab::new(o, middle, z, bevel, mats[0])
    }
    .build();
    for v in &mut all[1].verts {
        v.uv = (60.0 - v.p[2], v.p[1]);
    }
    all
}

/// A round thing in front of the face, its middle at `(x, y)`.
fn disc((x, y): P2, r: f32, z: P2, bevel: f32, mats: [Mat; 3]) -> Vec<Mesh> {
    let o = round_box(x - r, y - r, 2.0 * r, 2.0 * r, r, 8);
    Slab {
        mats,
        ..Slab::new(&o, (x, y), z, bevel, mats[0])
    }
    .build()
}

fn track(x: f32) -> Vec<Mesh> {
    let o = round_box(-24.0, -7.0, 48.0, 14.0, 7.0, 5);
    let rubber = flat(rgb(0x26, 0x29, 0x2e));
    let cleats = [[90.0, 104.0, 120.0], [41.0, 48.0, 59.0]];
    let mut all = Slab {
        mats: [rubber, Mat::Track(cleats), rubber],
        ..Slab::new(&o, (0.0, 0.0), (8.0, -8.0), 1.8, rubber)
    }
    .build();
    for v in &mut all[1].verts {
        v.uv.0 *= solid::CLEATS as f32 / super::figure::TRACK_LOOP;
    }
    for z in [-16.5, 0.0, 16.5] {
        for (r, wide, c) in [
            (4.6, 17.6, METAL),
            (3.1, 18.4, GRAPHITE_DEEP),
            (1.5, 19.4, SHELL),
        ] {
            all.extend(solid::moved(
                plate(r, wide, 0.7, flat(c)),
                |v| v,
                [z, 0.0, 0.0],
            ));
        }
    }
    sideways(all, [60.0 + x, 107.0, 0.0])
}

/// Who it is, how far through looking about, and the scale.
type Look = (Hand, u8, f32);

/// One of them, on a picture of their own. `beat`: 0 to 3, what moves while they work.
/// Each picture is drawn once and kept: there are few, and they look about all day.
pub fn drawn(hand: Hand, beat: u8, scale: f32) -> Rc<Pixmap> {
    thread_local!(static KEPT: RefCell<Vec<(Look, Rc<Pixmap>)>> = RefCell::default());
    let look = (hand, beat, scale);
    KEPT.with_borrow_mut(|kept| {
        // Another screen, another size: the old ones are no use.
        kept.retain(|(l, _)| l.2 == scale);
        if let Some((_, pm)) = kept.iter().find(|(l, _)| *l == look) {
            return pm.clone();
        }
        let pm = Rc::new(draw(hand, beat, scale * SIZE));
        kept.push((look, pm.clone()));
        pm
    })
}

fn draw(Hand { paint, mood, duty }: Hand, beat: u8, scale: f32) -> Pixmap {
    let eyes = Eyes::of(mood, beat);
    let tones = coat(paint);
    let fine = (scale * 2.0).clamp(2.0, 8.0);
    let paints = [
        picture(fine, |pm, ts| paint_front(pm, tones, ts)),
        picture(fine, |pm, ts| paint_side(pm, tones, ts)),
        picture(fine, |pm, ts| paint_chest(pm, duty, tones, ts)),
        picture(fine, |pm, ts| {
            fill(
                pm,
                &rrect(0.0, 80.0, 120.0, 40.0, 1.0),
                vgrad(88.0, 112.0, GRAPHITE, GRAPHITE_DEEP),
                ts,
            );
            grain(pm, ts, 21);
            fill(pm, &rrect(0.0, 107.6, 120.0, 2.2, 0.3), solid(tones[1]), ts);
        }),
        picture(fine, |pm, ts| paint_eyes(pm, eyes, ts)),
    ];
    let (front, side) = (Mat::Painted(FRONT), Mat::Painted(SIDE));
    let (metal, dark, main) = (flat(METAL), flat(GRAPHITE_DEEP), flat(tones[1]));

    let o = round_box(30.0, 88.0, 60.0, 24.0, 8.0, 5);
    let mut torso = box_(
        &o,
        (60.0, 100.0),
        (19.0, -19.0),
        4.0,
        1.0,
        [
            Mat::Painted(CHEST),
            Mat::Painted(FLANK),
            Mat::Painted(FLANK),
        ],
        None,
    );
    torso.extend(upward(
        plate(13.0, 7.0, 1.4, flat(SHELL)),
        [60.0, 87.0, 0.0],
    ));
    for x in [28.5, 91.5] {
        torso.extend(sideways(plate(6.2, 6.0, 1.8, main), [x, 96.5, 0.0]));
        torso.extend(sideways(plate(3.0, 7.6, 0.8, metal), [x, 96.5, 0.0]));
    }

    let o = round_box(20.0, 31.0, 80.0, 57.0, 15.0, 6);
    let visor = round_box(26.5, 43.0, 67.0, 33.0, 14.0, 6);
    let mut head = box_(
        &o,
        (60.0, 59.5),
        (25.0, -22.0),
        6.5,
        0.92,
        [front, side, side],
        Some((&visor, 3.0, flat(rgb(0x15, 0x18, 0x1d)))),
    );
    for (x, inner) in [(17.5, 20.5), (102.5, 99.5)] {
        head.extend(sideways(plate(10.4, 5.0, 1.0, dark), [inner, 59.5, 0.0]));
        head.extend(sideways(plate(9.0, 7.0, 2.0, metal), [x, 59.5, 0.0]));
        head.extend(sideways(plate(5.6, 8.4, 0.8, main), [x, 59.5, 0.0]));
    }
    // The lamp on top sits in this.
    head.extend(upward(plate(9.5, 4.0, 1.0, dark), [60.0, 31.5, 0.0]));
    for at in EYE {
        head.extend(disc(at, EYE_R + 2.6, (27.6, 20.0), 1.4, [metal; 3]));
        head.extend(disc(at, EYE_R + 0.9, (28.0, 20.0), 0.5, [dark; 3]));
    }
    let lenses: Vec<Mesh> = EYE
        .into_iter()
        .flat_map(|at| disc(at, EYE_R, (30.4, 22.0), 2.8, [Mat::Glass(EYES), dark, dark]))
        .collect();
    let tracks: Vec<Mesh> = [-29.0, 29.0].into_iter().flat_map(track).collect();

    let turn = Turn {
        body: TOWARD_HIM,
        head: TOWARD_HIM,
        ..Turn::default()
    };
    let pose = Pose {
        turn,
        ..Pose::rest()
    };
    let stance = Stance::of(&pose);
    let px = |l: f32| (l * scale).ceil().max(1.0) as u32;
    let mut pm = Pixmap::new(px(BOX.0), px(BOX.1)).unwrap();
    let ts = figure_ts(scale);
    let mut on = Canvas::new(pm.width(), pm.height());
    let mut put = |all: Vec<Mesh>, at: &Place, gloss: f32| {
        on.gloss = gloss;
        for m in solid::merged(all) {
            on.draw(&m, m.mat, &paints, at, 0.0, scale, INSET);
        }
    };
    put(tracks, &stance.tracks, 0.5);
    put(torso, &stance.torso, 0.85);
    put(head, &stance.head, 1.0);
    // The lamp on top glows and fades while they work.
    let lamp = match mood {
        Mood::Thinking => [0.25, 0.65, 1.0, 0.65][usize::from(beat % 4)],
        _ => 0.12,
    };
    let dome = upward(
        plate(
            7.4,
            11.0,
            4.4,
            flat(mixed(tones[1], mixed(tones[0], Color::WHITE, 0.12), lamp)),
        ),
        [60.0, 29.5, 0.0],
    );
    put(dome, &stance.head, 0.45);
    on.shade(scale);
    // After the shading, as a light takes no shadow.
    on.gloss = 1.0;
    for m in solid::merged(lenses) {
        on.draw(&m, m.mat, &paints, &stance.head, 0.0, scale, INSET);
    }
    let [x, y, _] = project(stance.head.at([60.0, 27.0, 0.0]));
    glow(
        &mut pm,
        (x, y),
        17.0,
        &[(0.0, tones[0], 0.55 * lamp), (1.0, tones[0], 0.0)],
        ts,
    );
    on.onto(&mut pm);
    draw_shadow(&mut pm, &pose, scale);
    pm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::robot::RobotRenderer;

    const PAINTS: [Coat; 6] = [
        Coat::Blue,
        Coat::Green,
        Coat::Red,
        Coat::Violet,
        Coat::Orange,
        Coat::Silver,
    ];
    const DUTIES: [Duty; 4] = [Duty::Research, Duty::CatchUp, Duty::Fix, Duty::Several];
    const MOODS: [Mood; 6] = [
        Mood::Idle,
        Mood::Alert,
        Mood::Pleased,
        Mood::Annoyed,
        Mood::Sleeping,
        Mood::Thinking,
    ];

    fn hand(paint: Coat, mood: Mood, duty: Duty) -> Hand {
        Hand { paint, mood, duty }
    }

    /// How many px differ by more than a trace.
    fn apart(a: &Pixmap, b: &Pixmap) -> usize {
        let far = |(a, b): (&[u8; 4], &[u8; 4])| (0..4).any(|i| a[i].abs_diff(b[i]) > 24);
        let px = |pm: &Pixmap| pm.data().as_chunks::<4>().0.to_vec();
        px(a).iter().zip(&px(b)).filter(|p| far(*p)).count()
    }

    #[test]
    fn each_paint_and_badge_differs() {
        // As small as they get.
        let at = |paint, duty| drawn(hand(paint, Mood::Idle, duty), 0, 1.0);
        for (i, a) in PAINTS.into_iter().enumerate() {
            for b in &PAINTS[i + 1..] {
                assert!(
                    apart(&at(a, Duty::Fix), &at(*b, Duty::Fix)) > 300,
                    "{a:?} {b:?}"
                );
            }
        }
        for (i, a) in DUTIES.into_iter().enumerate() {
            for b in &DUTIES[i + 1..] {
                let n = apart(&at(Coat::Blue, a), &at(Coat::Blue, *b));
                assert!((3..200).contains(&n), "{a:?} {b:?} {n}");
            }
        }
    }

    #[test]
    fn eyes_show_at_the_smallest_size() {
        let at = |mood, beat| drawn(hand(Coat::Red, mood, Duty::Fix), beat, 1.0);
        let left = at(Mood::Thinking, 0);
        assert!(apart(&left, &at(Mood::Thinking, 2)) > 25);
        for mood in MOODS {
            if mood != Mood::Thinking {
                assert!(apart(&left, &at(mood, 0)) > 15, "{mood:?}");
            }
        }
    }

    #[test]
    fn only_work_moves() {
        for mood in MOODS {
            let at = |beat| drawn(hand(Coat::Green, mood, Duty::CatchUp), beat, 2.0);
            assert_eq!(at(0) != at(2), mood == Mood::Thinking, "{mood:?}");
        }
    }

    #[test]
    fn nothing_is_cut_off() {
        for scale in [1.0, 1.25, 2.0, 3.0] {
            for (i, mood) in MOODS.into_iter().enumerate() {
                let pm = drawn(hand(PAINTS[i], mood, DUTIES[i % 4]), 2, scale);
                let (w, h) = (pm.width(), pm.height());
                // The shadow on the floor may fade out there.
                let clear = |x, y| pm.pixel(x, y).unwrap().alpha() < 30;
                assert!(
                    (0..w).all(|x| clear(x, 0) && clear(x, h - 1)),
                    "{mood:?} {scale}"
                );
                assert!(
                    (0..h).all(|y| clear(0, y) && clear(w - 1, y)),
                    "{mood:?} {scale}"
                );
            }
        }
    }

    /// The panel's pictures: `SKIPPER_PREVIEW=/folder cargo test crew_pictures -- --ignored`
    /// It keeps `crew.png` as a webp, a fifth of the size.
    #[test]
    #[ignore = "writes pictures"]
    fn crew_pictures() {
        let folder = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let sheet = |across: usize, all: Vec<Rc<Pixmap>>, name: &str| {
            let (w, h) = (all[0].width(), all[0].height());
            let down = all.len().div_ceil(across) as u32;
            let mut on = Pixmap::new(w * across as u32, h * down).unwrap();
            for (i, pm) in all.iter().enumerate() {
                let at = ((i % across) as u32 * w, (i / across) as u32 * h);
                let (paint, ts) = (Default::default(), Transform::identity());
                on.draw_pixmap(at.0 as i32, at.1 as i32, (**pm).as_ref(), &paint, ts, None);
            }
            on.save_png(format!("{folder}/{name}.png")).unwrap();
        };
        // Paints across and badges down, as the panel's page looks them up.
        let every = DUTIES.into_iter().flat_map(|d| PAINTS.map(|p| (p, d)));
        let every = every.map(|(p, d)| drawn(hand(p, Mood::Idle, d), 0, 6.0));
        sheet(6, every.collect(), "crew");
        let moods = MOODS.into_iter().flat_map(|m| (0..4).map(move |b| (m, b)));
        let moods = moods.map(|(m, b)| drawn(hand(Coat::Red, m, Duty::Fix), b, 2.0));
        sheet(4, moods.collect(), "moods");
        let mut pm = Pixmap::new(640, 560).unwrap();
        let mut pose = Pose::rest();
        (pose.turn.body, pose.turn.head) = (18.0, 18.0);
        RobotRenderer::new(4.0).render(&mut pm, &pose);
        pm.save_png(format!("{folder}/skipper.png")).unwrap();
    }
}
