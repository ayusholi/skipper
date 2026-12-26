//! The things he uses in his activities, built and lit as he is: what he holds is drawn with
//! him, and what stands or flies beside him is drawn on the yard.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use serde::Deserialize;
use tiny_skia::{Color, PathBuilder, Pixmap, PixmapPaint, Transform};

use super::age::{cloud, noise};
use super::animation::Pose;
use super::arm::{self, ArmPose, Side};
use super::crew::mixed;
use super::face::DIGITS;
use super::figure::{FLOOR, HELD, MIDDLE, Stance, flat, painted, plate, sideways, upward};
use super::paint::*;
use super::props::{CORAL, OLD_WOOD, PAPER, Scene, TEAL, WOOD, each, paint_wood, plank, stood};
use super::robot::soft_shadow;
use super::solid::{self, Canvas, Mat, Mesh, P2, Paint, Place, Slab, V3, round_box, sub, turned};

/// He holds this many things at most.
pub const HELD_MOST: usize = 4;
const GLOSS: f32 = 0.22;
/// Pictures of things on the yard kept at most; a rolling ball has many.
const KEPT_MOST: usize = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thing {
    Broom,
    Mop,
    Vacuum,
    Rag,
    Bag,
    Bin,
    /// `mark`: 0 paper, 1 a tin.
    Rubbish,
    Dust,
    Puddle,
    Can,
    Drop,
    /// `mark`: how far it hangs, 0 upright to 10.
    Plant,
    Ball,
    Basketball,
    Hoop,
    /// `mark`: how far the painting is, 0 to 4.
    Easel,
    Brush,
    /// `mark`: its colour.
    Block,
    /// `mark`: 1 with a page turning.
    Book,
    Piano,
    Dumbbell,
    /// `mark`: 0 the float is out, 1 there's a bolt on the hook, 2 nothing on it.
    Rod,
    Plane,
    Ladder,
    /// The third finger of his grabber, up.
    Thumb,
    /// `mark`: 0 all clear, 1 mail, 2 a reminder, 3 a break.
    Sign,
    /// `mark`: the time, in minutes since midnight.
    Clock,
    /// `mark`: percent.
    Battery,
    Lens,
    /// `mark`: 1 when open.
    Gift,
    /// `mark`: 1 while it charges.
    Pad,
}

/// Where a thing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    Left,
    Right,
    Chest,
    Yard,
}

/// A thing as it is at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub thing: Thing,
    pub n: u8,
    pub at: Spot,
    /// Logical px from there, + ahead of him and + down.
    pub x: f32,
    pub y: f32,
    /// Degrees.
    pub turn: f32,
    pub size: f32,
    pub mark: u16,
    /// He faces left, and all of it with him.
    pub flip: bool,
}

/// What of it is drawn: where in px, whole degrees, size in 5% steps.
pub type GearKey = (Thing, Spot, [i32; 4], u16, bool);

impl Placed {
    pub fn new(thing: Thing, n: u8) -> Placed {
        Placed {
            thing,
            n,
            at: Spot::Yard,
            x: 0.0,
            y: 0.0,
            turn: 0.0,
            size: 1.0,
            mark: 0,
            flip: false,
        }
    }

    /// For when he faces left: in the other hand, and the other way round.
    pub fn mirrored(self) -> Placed {
        let at = match self.at {
            Spot::Left => Spot::Right,
            Spot::Right => Spot::Left,
            other => other,
        };
        Placed {
            at,
            flip: !self.flip,
            ..self
        }
    }

    pub fn key(&self, scale: f32) -> GearKey {
        let q = |v: f32, steps: f32| (v * steps).round() as i32;
        let turn = q(self.turn.rem_euclid(360.0), 1.0) % 360;
        let how = [q(self.x, scale), q(self.y, scale), turn, q(self.size, 20.0)];
        (self.thing, self.at, how, self.mark, self.flip)
    }

    pub fn of_key((thing, at, [x, y, turn, size], mark, flip): GearKey, scale: f32) -> Placed {
        Placed {
            thing,
            n: 0,
            at,
            x: x as f32 / scale,
            y: y as f32 / scale,
            turn: turn as f32,
            size: size as f32 / 20.0,
            mark,
            flip,
        }
    }

    fn way(&self) -> f32 {
        if self.flip { -1.0 } else { 1.0 }
    }

    /// A point of the thing, turned, sized and shifted.
    fn local(&self, [x, y, z]: V3) -> V3 {
        // What has to be read is not mirrored.
        let reads = matches!(self.thing, Thing::Sign | Thing::Clock | Thing::Battery);
        let x = if reads { x * self.way() } else { x };
        let (x, y) = turned((x * self.size, y * self.size), self.turn);
        [(x + self.x) * self.way(), y + self.y, z * self.size]
    }

    /// Where he holds it, on his torso; None if it isn't in his hands.
    fn held(&self, pose: &Pose) -> Option<V3> {
        let hand = |i: usize| {
            let arm = pose.arms[i].filter(|a| a.out > 0.5)?;
            Some(arm::reaching(&arm)[2])
        };
        match self.at {
            Spot::Left => hand(0),
            Spot::Right => hand(1),
            Spot::Chest => Some(HELD),
            Spot::Yard => None,
        }
    }

    fn place(&self, pose: &Pose, stance: &Stance) -> Option<Place> {
        let from = self.held(pose)?;
        Some(Place::of(|p| {
            let p = self.local(p);
            stance.torso.at([0, 1, 2].map(|i| from[i] + p[i]))
        }))
    }
}

/// Arms and things the other way round, for when what is ahead is to his left.
pub fn mirror(arms: &mut [Option<ArmPose>; 2], gear: &mut [Placed]) {
    arms.swap(0, 1);
    for (arm, side) in arms.iter_mut().zip(Side::BOTH) {
        if let Some(arm) = arm {
            arm.side = side;
        }
    }
    gear.iter_mut().for_each(|p| *p = p.mirrored());
}

/// Puts what he holds on the picture of him.
pub fn draw_held(on: &mut Canvas, pose: &Pose, stance: &Stance, scale: f32, inset: P2) {
    for p in pose.gear.iter().flatten() {
        if let Some(place) = p.place(pose, stance) {
            let made = made(p.thing, p.mark, scale);
            for m in &made.all {
                on.draw(m, m.mat, &made.paints, &place, 0.0, scale, inset);
            }
        }
    }
}

/// The corners of what he holds before his chest, on his torso: it takes clicks as he does.
/// The rest is thin, and clicks go past it.
pub fn chest_corners(pose: &Pose) -> Option<Vec<V3>> {
    let gear = pose.gear.iter().flatten();
    let held: Vec<V3> = gear
        .filter(|p| p.at == Spot::Chest)
        .flat_map(|p| {
            let all = made(p.thing, p.mark, 1.0);
            let corner = |v: V3| {
                let v = p.local(v);
                [0, 1, 2].map(|i| HELD[i] + v[i])
            };
            let verts = all.all.iter().flat_map(|m| &m.verts);
            verts.map(|v| corner(v.p)).collect::<Vec<_>>()
        })
        .collect();
    (!held.is_empty()).then_some(held)
}

/// Draws the yard over all of `pm`. `floor`: the spot the things are measured from, logical px.
pub fn draw_yard(pm: &mut Pixmap, things: &[Placed], floor: P2, scale: f32) {
    pm.fill(Color::TRANSPARENT);
    let (paint, ts) = (PixmapPaint::default(), Transform::identity());
    let px = |v: f32| (v * scale).round() as i32;
    let out = |p: &&Placed| p.at == Spot::Yard && p.size > 0.02;
    for p in things.iter().filter(out) {
        let picture = picture(p, scale);
        let [left, top, ..] = room(p.thing);
        let (x, y) = (floor.0 + p.x * p.way(), floor.1 + p.y);
        pm.draw_pixmap(
            px(x + left),
            px(y + top),
            (*picture).as_ref(),
            &paint,
            ts,
            None,
        );
    }
    let scaled = Transform::from_scale(scale, scale);
    for p in things.iter().filter(out) {
        // Smaller the higher up it is, and gone before it's far.
        let up = (1.0 + (p.y + low(p.thing)) / 70.0).clamp(0.0, 1.0);
        let wide = shadow(p.thing) * p.size * up;
        if wide > 1.0 {
            let at = (floor.0 + p.x * p.way(), floor.1 + 0.8);
            soft_shadow(pm, at, (wide, (wide * 0.2).clamp(1.0, 5.0)), scaled);
        }
    }
}

/// Room round where a thing is measured from, however it's turned: left, top, right, bottom.
fn room(thing: Thing) -> [f32; 4] {
    match thing {
        Thing::Bin | Thing::Bag => [-34.0, -36.0, 34.0, 34.0],
        Thing::Plant => [-24.0, -66.0, 24.0, 6.0],
        Thing::Hoop => [-44.0, -128.0, 44.0, 6.0],
        Thing::Easel => [-34.0, -76.0, 34.0, 6.0],
        Thing::Ladder => [-24.0, -128.0, 24.0, 6.0],
        Thing::Pad => [-62.0, -14.0, 62.0, 12.0],
        Thing::Puddle => [-20.0, -6.0, 20.0, 5.0],
        Thing::Dust => [-7.0, -7.0, 7.0, 7.0],
        Thing::Drop => [-3.0, -3.0, 3.0, 3.0],
        Thing::Ball | Thing::Basketball | Thing::Rubbish => [-11.0, -11.0, 11.0, 11.0],
        Thing::Plane | Thing::Block => [-17.0, -17.0, 17.0, 17.0],
        Thing::Rod | Thing::Broom => [-64.0, -64.0, 64.0, 64.0],
        _ => [-34.0, -34.0, 34.0, 34.0],
    }
}

/// Half the width of its shadow; and how far its lowest point is under where it's measured from.
fn shadow(thing: Thing) -> f32 {
    match thing {
        Thing::Ball | Thing::Basketball => 8.0,
        Thing::Plane | Thing::Block | Thing::Gift => 9.0,
        Thing::Bin | Thing::Bag | Thing::Ladder => 13.0,
        Thing::Plant => 16.0,
        Thing::Hoop => 12.0,
        Thing::Easel => 22.0,
        Thing::Pad => 52.0,
        Thing::Rubbish => 4.5,
        _ => 0.0,
    }
}

fn low(thing: Thing) -> f32 {
    match thing {
        Thing::Ball | Thing::Basketball => 8.0,
        Thing::Bag => 27.0,
        Thing::Rubbish => 4.0,
        Thing::Gift => 9.0,
        _ => 0.0,
    }
}

/// A thing of the yard on its own, turned in steps of 3 degrees. The latest are kept.
fn picture(p: &Placed, scale: f32) -> Rc<Pixmap> {
    type Key = (Thing, u16, i32, i32, bool, u32);
    thread_local!(static KEPT: RefCell<HashMap<Key, Rc<Pixmap>>> = RefCell::default());
    let step = (p.turn.rem_euclid(360.0) / 3.0).round() as i32 % 120;
    let size = (p.size * 20.0).round() as i32;
    let key = (p.thing, p.mark, step, size, p.flip, scale.to_bits());
    KEPT.with_borrow_mut(|kept| {
        if kept.len() >= KEPT_MOST && !kept.contains_key(&key) {
            kept.clear();
        }
        let new = || {
            let snapped = Placed {
                x: 0.0,
                y: 0.0,
                turn: step as f32 * 3.0,
                size: size as f32 / 20.0,
                ..*p
            };
            Rc::new(draw_alone(&snapped, scale))
        };
        kept.entry(key).or_insert_with(new).clone()
    })
}

fn draw_alone(p: &Placed, scale: f32) -> Pixmap {
    let [left, top, right, bottom] = room(p.thing);
    let side = |a: f32, b: f32| (((b - a) * scale).ceil() as u32).max(1);
    let (w, h) = (side(left, right), side(top, bottom));
    let mut pm = Pixmap::new(w, h).expect("never zero");
    let foot = (-left, -top);
    match p.thing {
        Thing::Plant => {
            let mut scene = Scene::new(w, h, scale);
            scene.plant(3, f32::from(p.mark.min(10)) / 10.0, foot);
            scene.onto(&mut pm);
        }
        Thing::Easel => {
            let mut scene = Scene::new(w, h, scale);
            let art = |pm: &mut Pixmap, ts: Transform| paint_view(pm, p.mark, ts);
            scene.easel(art, foot);
            scene.onto(&mut pm);
        }
        _ => {
            let made = made(p.thing, p.mark, scale);
            let mut on = Canvas::new(w, h);
            on.gloss = GLOSS;
            let over = stood(0.0);
            let place = Place::of(|v| over(p.local(v)));
            let inset = (foot.0 - MIDDLE, foot.1 - FLOOR);
            for m in &made.all {
                on.draw(m, m.mat, &made.paints, &place, 0.0, scale, inset);
            }
            on.shade(scale);
            on.onto(&mut pm);
        }
    }
    pm
}

/// A thing put together: x is ahead, y down and z toward us, from where it's held or stands.
struct Made {
    all: Vec<Mesh>,
    paints: Vec<Paint>,
}

fn made(thing: Thing, mark: u16, scale: f32) -> Rc<Made> {
    type Key = (Thing, u16, u32);
    thread_local!(static KEPT: RefCell<HashMap<Key, Rc<Made>>> = RefCell::default());
    KEPT.with_borrow_mut(|kept| {
        // A new clock face every minute adds up.
        if kept.len() >= KEPT_MOST {
            kept.clear();
        }
        let new = || Rc::new(Kit::new(scale).make(thing, mark));
        kept.entry((thing, mark, scale.to_bits()))
            .or_insert_with(new)
            .clone()
    })
}

const STEEL: Color = rgb(0xa3, 0xa0, 0x98);
const IRON: Color = rgb(0x3a, 0x3c, 0x40);
const STRAW: Color = rgb(0xc8, 0xa2, 0x58);
const WATER: Color = rgb(0x6c, 0xa6, 0xc4);
const LINEN: Color = rgb(0xd8, 0xd2, 0xc0);
const SACK: Color = rgb(0x38, 0x3e, 0x46);
const GREEN: Color = rgb(0x46, 0xdd, 0x5a);

fn same(v: V3) -> V3 {
    v
}

/// Puts one thing together.
struct Kit {
    fine: f32,
    made: Made,
}

impl Kit {
    fn new(scale: f32) -> Kit {
        Kit {
            fine: (scale * 2.0).clamp(2.0, 8.0),
            made: Made {
                all: vec![],
                paints: vec![],
            },
        }
    }

    fn paint(&mut self, area: [f32; 4], draw: impl Fn(&mut Pixmap, Transform)) -> Mat {
        let pm = painted(area, self.fine, draw);
        let paint = Paint::new(&pm, (area[0], area[1]), self.fine);
        self.made.paints.push(paint);
        Mat::Painted(self.made.paints.len() - 1)
    }

    fn add(&mut self, all: Vec<Mesh>) {
        self.made.all.extend(all);
    }

    /// A flat shape round its middle, `f` turning it and `at` putting it there.
    fn slab(&mut self, o: &[P2], thick: f32, bevel: f32, mat: Mat, f: impl Fn(V3) -> V3, at: V3) {
        let n = o.len() as f32;
        let sum = o.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
        let middle = (sum.0 / n, sum.1 / n);
        let half = thick / 2.0;
        let all = Slab::new(o, middle, (half, -half), bevel, mat).build();
        self.add(solid::moved(all, f, at));
    }

    /// `(w, h, d)` round `at`, with a picture on its front.
    fn board(&mut self, (w, h, d): (f32, f32, f32), art: Mat, edge: Color, at: V3) {
        let o = round_box(-w / 2.0, -h / 2.0, w, h, 1.6, 3);
        let edge = flat(edge);
        let slab = Slab {
            mats: [art, edge, edge],
            ..Slab::new(&o, (0.0, 0.0), (d / 2.0, -d / 2.0), 0.8, art)
        };
        self.add(solid::moved(slab.build(), same, at));
    }

    fn ball(&mut self, at: V3, r: f32, c: Color) {
        let mut ball = solid::ball();
        ball.mat = flat(c);
        self.add(solid::moved(vec![ball], |v| v.map(|c| c * r), at));
    }

    /// A round bar through `points`, its ends and bends rounded.
    fn bar(&mut self, points: &[V3], r: f32, c: Color) {
        for ends in points.windows(2) {
            let place = Place::between(ends[0], ends[1], r);
            let mut tube = solid::tube();
            tube.mat = flat(c);
            self.add(solid::moved(
                vec![tube],
                |v| sub(place.at(v), ends[0]),
                ends[0],
            ));
        }
        for p in points {
            self.ball(*p, r, c);
        }
    }

    /// A ring of bars round `at`, in the plane `f` turns it to.
    fn ring(&mut self, big: f32, r: f32, c: Color, f: impl Fn(V3) -> V3, at: V3) {
        let points: Vec<V3> = (0..=18)
            .map(|i| {
                let (s, c) = (i as f32 / 18.0 * TAU).sin_cos();
                let p = f([big * c, big * s, 0.0]);
                [0, 1, 2].map(|i| p[i] + at[i])
            })
            .collect();
        self.bar(&points, r, c);
    }

    fn make(mut self, thing: Thing, mark: u16) -> Made {
        match thing {
            Thing::Broom => self.broom(),
            Thing::Mop => self.mop(),
            Thing::Vacuum => self.vacuum(),
            Thing::Rag => self.rag(),
            Thing::Bag => self.bag(),
            Thing::Bin => self.bin(),
            Thing::Rubbish => self.rubbish(mark),
            Thing::Dust => self.dust(),
            Thing::Puddle => self.puddle(),
            Thing::Can => self.can(),
            Thing::Drop => self.ball([0.0; 3], 1.5, WATER),
            // Drawn as the ones in his corner are.
            Thing::Plant | Thing::Easel => {}
            Thing::Ball => self.football(),
            Thing::Basketball => self.basketball(),
            Thing::Hoop => self.hoop(),
            Thing::Brush => self.brush(),
            Thing::Block => self.block(mark),
            Thing::Book => self.book(mark),
            Thing::Piano => self.piano(),
            Thing::Dumbbell => self.dumbbell(),
            Thing::Rod => self.fishing_rod(mark),
            Thing::Plane => self.plane(),
            Thing::Ladder => self.ladder(),
            Thing::Thumb => {
                // Three fingers curled round, and the thumb up from behind them.
                for y in [-2.6, 0.6, 3.8] {
                    self.bar(&[[-4.0, y, 2.0], [3.6, y, 2.0]], 1.7, STEEL);
                    self.ball([3.6, y, 2.0], 1.7, STEEL);
                }
                self.bar(&[[-2.6, 2.0, 0.5], [-2.2, -10.0, 0.5]], 2.1, STEEL);
                self.ball([-2.2, -10.0, 0.5], 2.1, STEEL);
            }
            Thing::Sign => self.sign(mark),
            Thing::Clock => self.clock(mark),
            Thing::Battery => self.battery(mark),
            Thing::Lens => self.lens(),
            Thing::Gift => self.gift(mark),
            Thing::Pad => self.pad(mark),
        }
        self.made.all = solid::merged(self.made.all);
        self.made
    }

    fn stick(&mut self) {
        self.bar(&[[9.0, -42.0, 0.0], [2.0, 9.0, 0.0]], 1.25, OLD_WOOD);
    }

    fn broom(&mut self) {
        self.stick();
        let straw = self.paint([-10.0, 4.0, 10.0, 20.0], |pm, ts| {
            pm.fill(STRAW);
            for i in 0..18 {
                let x = -9.0 + i as f32;
                let dark = with_alpha(rgb(0x6e, 0x50, 0x24), 0.25 + 0.4 * noise(x, 0.0, 5));
                stroke(pm, &line(x * 0.6, 4.0, x, 20.0), dark, 0.45, ts);
            }
            for y in [8.4, 10.0] {
                stroke(pm, &line(-10.0, y, 10.0, y), CORAL[1], 0.7, ts);
            }
        });
        let o = [
            (-3.0, 6.0),
            (3.0, 6.0),
            (6.0, 11.0),
            (8.0, 19.0),
            (-7.0, 19.0),
            (-5.4, 11.0),
        ];
        self.slab(&o, 5.0, 1.0, straw, same, [2.0, 0.0, 0.0]);
        self.add(solid::moved(
            upward(plate(2.2, 3.6, 0.6, flat(STEEL)), [0.0; 3]),
            same,
            [2.0, 7.0, 0.0],
        ));
    }

    fn mop(&mut self) {
        self.stick();
        for i in 0..9 {
            let (s, c) = (i as f32 * 2.4).sin_cos();
            let out = [2.0 + 7.0 * c, 18.4, 3.6 * s];
            let mid = [2.0 + 5.4 * c, 12.5, 2.8 * s];
            let tone = mixed(LINEN, rgb(0x9c, 0x98, 0x88), noise(i as f32, 0.3, 8));
            self.bar(&[[2.0, 8.5, 0.0], mid, out], 1.3, tone);
        }
        let head = plate(3.0, 3.0, 0.8, flat(TEAL));
        self.add(upward(head, [2.0, 8.4, 0.0]));
    }

    fn vacuum(&mut self) {
        // The hose goes back to him.
        let hose: Vec<V3> = (0..=9)
            .map(|i| {
                let t = i as f32 / 9.0;
                [
                    3.0 - 41.0 * t,
                    -12.0 - 13.0 * (t * PI).sin() + 14.0 * t,
                    3.0 + 20.0 * t,
                ]
            })
            .collect();
        self.bar(&hose, 2.1, IRON);
        self.bar(&[[3.0, -12.0, 3.0], [1.0, 16.0, 0.0]], 1.7, STEEL);
        let o = round_box(-9.0, -2.4, 18.0, 5.4, 1.8, 3);
        self.slab(&o, 9.0, 1.2, flat(CORAL[1]), same, [2.0, 16.4, 0.0]);
        let o = round_box(-9.4, -0.7, 18.8, 1.4, 0.6, 2);
        self.slab(&o, 9.6, 0.4, flat(IRON), same, [2.0, 18.9, 0.0]);
    }

    fn rag(&mut self) {
        let cloth = self.paint([-9.0, -8.0, 9.0, 8.0], |pm, ts| {
            pm.fill(rgb(0x5c, 0x86, 0xa4));
            for i in 0..5 {
                let at = -7.0 + 3.5 * i as f32;
                let pale = with_alpha(PAPER, 0.4);
                stroke(pm, &line(-9.0, at, 9.0, at + 0.6), pale, 0.7, ts);
                stroke(pm, &line(at, -8.0, at + 0.5, 8.0), pale, 0.7, ts);
            }
            each(pm, ts, |c, x, y| {
                mixed(c, rgb(0x2c, 0x40, 0x54), 0.5 * cloud(x * 0.3, y * 0.3, 15))
            });
        });
        let o: Vec<P2> = (0..24)
            .map(|i| {
                let (s, c) = (i as f32 / 24.0 * TAU).sin_cos();
                let wavy = 1.0 + 0.12 * (i as f32 * 1.9).sin();
                (c * 7.6 * wavy, s * 6.0 * wavy)
            })
            .collect();
        self.slab(&o, 2.2, 0.8, cloth, same, [0.0, 0.0, 3.4]);
    }

    fn bag(&mut self) {
        let sack = self.paint([-14.0, 0.0, 14.0, 30.0], |pm, ts| {
            pm.fill(SACK);
            for i in 0..9 {
                let x = -11.0 + 2.8 * i as f32;
                let fold = with_alpha(Color::WHITE, 0.05 + 0.12 * noise(x, 1.0, 9));
                stroke(pm, &line(x * 0.2, 1.0, x, 24.0), fold, 0.9, ts);
            }
        });
        let o: Vec<P2> = solid::curve((-1.6, 3.0), (-9.0, 8.0), (-14.0, 18.0), (-10.0, 26.0), 8)
            .chain([(-10.0, 26.0), (-3.0, 27.0), (4.0, 27.0), (10.0, 26.0)])
            .chain(solid::curve(
                (11.0, 24.0),
                (13.0, 17.0),
                (9.0, 8.0),
                (1.6, 3.0),
                8,
            ))
            .collect();
        self.slab(&o, 17.0, 6.0, sack, same, [0.0; 3]);
        // Tied, with its ears up.
        self.ball([0.0, 2.6, 0.0], 2.2, CORAL[1]);
        for x in [-3.4, 3.4] {
            self.bar(&[[0.0, 2.0, 0.0], [x, -2.4, 1.0]], 1.2, SACK);
        }
    }

    fn bin(&mut self) {
        let round = TAU * 11.0;
        let tin = self.paint([0.0, 0.0, round, 27.0], |pm, ts| {
            let side = rrect(-1.0, -1.0, round + 2.0, 29.0, 0.1);
            let steel = vgrad(0.0, 27.0, rgb(0x9a, 0xa6, 0xac), rgb(0x6a, 0x74, 0x7c));
            fill(pm, &side, steel, ts);
            for i in 0..14 {
                let x = i as f32 * round / 14.0;
                let rib = with_alpha(rgb(0x3a, 0x42, 0x4a), 0.45);
                stroke(pm, &line(x, 4.0, x, 25.0), rib, 0.8, ts);
            }
        });
        let ring = |r: f32| round_box(-r, -r, 2.0 * r, 2.0 * r, r, 8);
        let (o, hole) = (ring(11.0), ring(9.8));
        let mut all = Slab {
            window: Some((&hole, 8.0, flat(rgb(0x20, 0x24, 0x28)))),
            taper: 0.8,
            ..Slab::new(&o, (0.0, 0.0), (26.0, 0.0), 0.6, tin)
        }
        .build();
        for v in &mut all[1].verts {
            v.uv.1 = 26.0 - v.p[2];
        }
        self.add(upward(all, [0.0; 3]));
        self.add(upward(plate(11.4, 1.6, 0.6, flat(STEEL)), [0.0, -1.0, 0.0]));
    }

    fn rubbish(&mut self, mark: u16) {
        if mark == 1 {
            let tin = |r, h, c| sideways(plate(r, h, 0.6, flat(c)), [0.0; 3]);
            self.add(tin(3.0, 8.0, CORAL[1]));
            self.add(tin(3.1, 2.4, PAPER));
            self.add(tin(2.6, 8.6, STEEL));
            return;
        }
        let mut ball = solid::ball();
        ball.mat = flat(PAPER);
        let crumpled = |v: V3| {
            let far = 3.4 + 1.9 * noise(v[0] * 2.6 + 9.0, v[1] * 2.6 + v[2] * 1.7 + 9.0, 3);
            v.map(|c| c * far)
        };
        self.add(solid::moved(vec![ball], crumpled, [0.0; 3]));
    }

    fn dust(&mut self) {
        let spots = [
            ([-2.8, -1.0, 0.0], 1.5),
            ([0.4, -1.6, 1.0], 2.1),
            ([3.0, -0.8, 0.0], 1.3),
            ([0.8, -3.6, 0.0], 1.0),
        ];
        for (i, (at, r)) in spots.into_iter().enumerate() {
            let grey = mixed(
                rgb(0xa8, 0x9c, 0x88),
                rgb(0x6e, 0x64, 0x56),
                i as f32 * 0.25,
            );
            self.ball(at, r, grey);
        }
    }

    fn puddle(&mut self) {
        let o: Vec<P2> = (0..20)
            .map(|i| {
                let (s, c) = (i as f32 / 20.0 * TAU).sin_cos();
                let far = 15.0 + 2.4 * (i as f32 * 1.3).sin();
                (c * far, s * far)
            })
            .collect();
        let flat = Slab::new(&o, (0.0, 0.0), (0.4, 0.0), 0.2, flat(WATER));
        self.add(upward(flat.build(), [0.0; 3]));
    }

    fn can(&mut self) {
        let green = rgb(0x4e, 0x7c, 0x62);
        // Measured from its handle.
        let at = [0.0, 12.0, 0.0];
        self.add(upward(plate(7.4, 13.0, 1.0, flat(green)), at));
        self.add(upward(plate(5.8, 13.4, 0.6, flat(IRON)), at));
        let handle: Vec<V3> = (0..=6)
            .map(|i| {
                let (s, c) = (PI * i as f32 / 6.0).sin_cos();
                [-6.4 * c, 6.0 - 6.0 * s, 0.0]
            })
            .collect();
        self.bar(&handle, 0.9, green);
        self.bar(&[[6.0, 15.0, 0.0], [17.0, 4.6, 0.0]], 1.4, green);
        let rose = sideways(plate(2.8, 2.2, 0.5, flat(STEEL)), [0.0; 3]);
        let tip = |[x, y, z]: V3| {
            let (x, y) = turned((x, y), -42.0);
            [x, y, z]
        };
        self.add(solid::moved(rose, tip, [17.4, 4.2, 0.0]));
    }

    fn football(&mut self) {
        self.ball([0.0; 3], 8.0, rgb(0xe4, 0xde, 0xcc));
        // Dark patches, spread evenly over it.
        let golden = (1.0 + 5.0_f32.sqrt()) / 2.0;
        for (a, b) in [
            (1.0, golden),
            (1.0, -golden),
            (-1.0, golden),
            (-1.0, -golden),
        ] {
            for way in [[0.0, a, b], [a, b, 0.0], [b, 0.0, a]] {
                let d = solid::norm(way);
                let mut patch = solid::ball();
                patch.mat = flat(rgb(0x2a, 0x2c, 0x30));
                // Sunk in, so only a round cap shows.
                let at = d.map(|c| c * 5.5);
                self.add(solid::moved(vec![patch], |v| v.map(|c| c * 3.0), at));
            }
        }
    }

    fn basketball(&mut self) {
        self.ball([0.0; 3], 8.0, rgb(0xc8, 0x6a, 0x2c));
        let seam = rgb(0x2e, 0x20, 0x18);
        self.ring(7.9, 0.4, seam, |[x, y, _]| [0.0, y, x], [0.0; 3]);
        self.ring(7.9, 0.4, seam, |[x, y, _]| [x, 0.0, y], [0.0; 3]);
        for side in [-1.0, 1.0] {
            let at = [side * 4.6, 0.0, 0.0];
            self.ring(6.4, 0.4, seam, |[x, y, _]| [0.0, y, x], at);
        }
    }

    /// The ball goes in 90 up, right over the spot.
    fn hoop(&mut self) {
        let post = [18.0, 0.0, -7.0];
        self.bar(&[[18.0, -1.0, -7.0], [18.0, -110.0, -7.0]], 1.8, STEEL);
        self.add(upward(plate(9.0, 2.6, 0.8, flat(IRON)), [18.0, -1.3, -7.0]));
        let art = self.paint([-19.0, -14.0, 19.0, 14.0], |pm, ts| {
            pm.fill(PAPER);
            let red = CORAL[1];
            stroke(pm, &rrect(-16.6, -11.8, 33.2, 23.6, 0.8), red, 1.5, ts);
            stroke(pm, &rrect(-6.0, -2.0, 12.0, 9.0, 0.4), red, 1.2, ts);
        });
        // The board looks at him, and a little at us.
        let o = round_box(-18.0, -13.0, 36.0, 26.0, 1.0, 3);
        let board = Slab::new(&o, (0.0, 0.0), (0.9, -0.9), 0.5, art).build();
        let to_him = |[x, y, z]: V3| {
            let (z, x) = turned((z, x), -62.0);
            [x, y, z]
        };
        self.add(solid::moved(board, to_him, [post[0] - 3.0, -100.0, -4.0]));
        let orange = rgb(0xd0, 0x58, 0x28);
        self.ring(
            10.0,
            0.9,
            orange,
            |[x, y, _]| [x, 0.0, y],
            [0.0, -90.0, 0.0],
        );
        self.bar(&[[10.0, -90.0, 0.0], [15.0, -92.0, -3.0]], 1.2, orange);
        for i in 0..8 {
            let (s, c) = (i as f32 / 8.0 * TAU).sin_cos();
            let (s2, c2) = ((i as f32 + 1.0) / 8.0 * TAU).sin_cos();
            let net = [
                [10.0 * c, -90.0, 10.0 * s],
                [7.6 * c2, -82.0, 7.6 * s2],
                [6.4 * c, -74.0, 6.4 * s],
            ];
            self.bar(&net, 0.35, LINEN);
        }
    }

    fn brush(&mut self) {
        self.bar(&[[-3.0, 8.0, 3.0], [3.0, -7.0, 3.0]], 0.9, OLD_WOOD);
        self.bar(&[[3.0, -7.0, 3.0], [4.4, -10.4, 3.0]], 1.3, STEEL);
        self.bar(&[[4.6, -11.0, 3.0], [5.8, -14.0, 3.0]], 1.3, CORAL[0]);
    }

    fn block(&mut self, mark: u16) {
        const SIDE: f32 = 14.0;
        let colour = [CORAL[0], TEAL, AMBER, rgb(0x5e, 0x92, 0xb2)][usize::from(mark % 4)];
        let half = SIDE / 2.0;
        let art = self.paint([-half, -half, half, half], |pm, ts| {
            pm.fill(WOOD[0]);
            let face = rrect(-5.4, -5.4, 10.8, 10.8, 1.4);
            fill(pm, &face, solid_colour(colour), ts);
            each(pm, ts, |c, x, y| {
                let worn = 0.7 * (cloud(x * 0.4, y * 0.4, 33 + u32::from(mark)) - 0.35);
                mixed(c, WOOD[1], worn.clamp(0.0, 0.6))
            });
        });
        // Each side is a thin board of its own, so all of them are painted.
        let o = round_box(-half, -half, SIDE, SIDE, 1.0, 2);
        let middle = [0.0, -half, 0.0];
        for (f, at) in [
            (same as fn(V3) -> V3, [0.0, 0.0, half - 0.5]),
            (|[x, y, z]: V3| [z, y, -x], [half - 0.5, 0.0, 0.0]),
            (|[x, y, z]: V3| [-z, y, x], [0.5 - half, 0.0, 0.0]),
            (|[x, y, z]: V3| [x, -z, y], [0.0, 0.5 - half, 0.0]),
            (|[x, y, z]: V3| [x, z, -y], [0.0, half - 0.5, 0.0]),
        ] {
            let at = [0, 1, 2].map(|i| at[i] + middle[i]);
            self.slab(&o, 1.0, 0.4, art, f, at);
        }
    }

    fn book(&mut self, mark: u16) {
        let cover = self.paint([-1.0, -12.0, 21.0, 12.0], |pm, ts| {
            pm.fill(rgb(0x2e, 0x5a, 0x48));
            let gold = with_alpha(rgb(0xd8, 0xb0, 0x58), 0.85);
            stroke(pm, &rrect(2.0, -9.6, 15.0, 19.2, 0.8), gold, 0.6, ts);
            stroke(pm, &line(6.0, -4.0, 13.0, -4.0), gold, 1.2, ts);
            stroke(pm, &line(7.0, -1.0, 12.0, -1.0), gold, 0.7, ts);
        });
        let (o, inner) = (
            round_box(0.0, -11.0, 19.0, 22.0, 0.8, 2),
            round_box(0.6, -10.2, 17.4, 20.0, 0.5, 2),
        );
        for side in [-1.0, 1.0] {
            // Its two halves open toward him, so we see the covers.
            let open = |[x, y, z]: V3| {
                let (x, z) = turned((x, z), -24.0);
                let (y, z) = turned((y, z), -14.0);
                [x * side, y, z]
            };
            self.slab(&o, 1.0, 0.4, cover, open, [0.0, 0.0, 2.0]);
            self.slab(&inner, 2.6, 0.4, flat(PAPER), open, [0.0, -0.4, 0.2]);
        }
        self.bar(
            &[[0.0, -10.6, 0.0], [0.0, 10.6, 4.6]],
            1.3,
            rgb(0x24, 0x48, 0x3a),
        );
        if mark == 1 {
            let page = |[x, y, z]: V3| {
                let (x, z) = turned((x, z), -80.0);
                let (y, z) = turned((y, z), -14.0);
                [x, y - 3.0, z - 2.0]
            };
            self.slab(&inner, 0.4, 0.1, flat(PAPER), page, [0.0, -5.0, 0.0]);
        }
    }

    /// Before his chest, its keys tipped toward us; it stands on his tracks.
    fn piano(&mut self) {
        let keys = self.paint([-34.0, -8.0, 34.0, 8.0], |pm, ts| {
            pm.fill(rgb(0x2c, 0x30, 0x36));
            let white = rgb(0xec, 0xe8, 0xdc);
            fill(
                pm,
                &rrect(-31.0, -3.6, 62.0, 10.6, 0.3),
                solid_colour(white),
                ts,
            );
            for i in 0..=14 {
                let x = -31.0 + 62.0 / 14.0 * i as f32;
                stroke(pm, &line(x, -3.6, x, 7.0), rgb(0x70, 0x6c, 0x64), 0.4, ts);
                if i < 14 && ![2, 6, 9, 13].contains(&i) {
                    let black = rrect(x + 3.2, -3.6, 2.5, 6.4, 0.3);
                    fill(pm, &black, solid_colour(rgb(0x1c, 0x1e, 0x22)), ts);
                }
            }
            for (i, c) in [CORAL[0], AMBER, GLOW].into_iter().enumerate() {
                dot(pm, -28.0 + 3.4 * i as f32, -5.8, 0.9, c, ts);
            }
        });
        let tip = |[x, y, z]: V3| {
            let (y, z) = turned((y, z), 52.0);
            [x, y, z]
        };
        let o = round_box(-33.0, -8.0, 66.0, 16.0, 1.4, 3);
        let dark = flat(IRON);
        let top = Slab {
            mats: [keys, dark, dark],
            ..Slab::new(&o, (0.0, 0.0), (2.4, -2.4), 0.7, keys)
        };
        self.add(solid::moved(top.build(), tip, [0.0, 3.0, 0.0]));
        for x in [-22.0, 22.0] {
            self.bar(&[[x, 4.0, -2.0], [x, 14.0, -2.0]], 1.2, STEEL);
        }
    }

    fn dumbbell(&mut self) {
        self.bar(&[[-7.0, 0.0, 0.0], [7.0, 0.0, 0.0]], 1.1, STEEL);
        for side in [-1.0, 1.0] {
            for (x, r) in [(5.4, 4.8), (7.8, 3.8)] {
                let disc = plate(r, 2.2, 0.7, flat(IRON));
                self.add(sideways(disc, [side * x, 0.0, 0.0]));
            }
        }
    }

    fn fishing_rod(&mut self, mark: u16) {
        let way = [
            [-5.0, 7.0, 3.0],
            [6.0, -12.0, 3.0],
            [15.0, -28.0, 3.0],
            [23.0, -38.0, 3.0],
        ];
        for (i, ends) in way.windows(2).enumerate() {
            self.bar(ends, 1.3 - 0.35 * i as f32, OLD_WOOD);
        }
        self.add(
            plate(3.0, 3.0, 0.6, flat(STEEL))
                .into_iter()
                .fold(vec![], |mut all, m| {
                    all.extend(solid::moved(vec![m], same, [1.0, -2.0, 6.0]));
                    all
                }),
        );
        let end = if mark == 0 { 15.0 } else { -14.0 };
        self.bar(&[[23.0, -38.0, 3.0], [23.0, end, 3.0]], 0.3, LINEN);
        match mark {
            0 => {
                self.ball([23.0, end, 3.0], 2.3, CORAL[1]);
                self.ball([23.0, end - 1.6, 3.0], 1.9, PAPER);
            }
            1 => {
                self.add(solid::moved(
                    plate(4.0, 2.8, 0.5, flat(STEEL)),
                    same,
                    [23.0, end + 1.0, 3.0],
                ));
                self.bar(
                    &[[23.0, end + 2.0, 3.0], [23.0, end + 11.0, 3.0]],
                    1.7,
                    STEEL,
                );
            }
            _ => self.bar(
                &[
                    [23.0, end, 3.0],
                    [23.0, end + 3.0, 3.0],
                    [21.0, end + 4.4, 3.0],
                    [19.6, end + 2.6, 3.0],
                ],
                0.5,
                STEEL,
            ),
        }
    }

    fn plane(&mut self) {
        let wing = [(12.0, 0.0), (-9.0, 8.0), (-9.0, 0.0)];
        for (fold, tone) in [(-78.0, 0.0), (78.0, 0.35), (4.0, 0.6)] {
            let c = mixed(PAPER, rgb(0xa8, 0xa4, 0x94), tone);
            let about_nose = |[x, y, z]: V3| {
                let (y, z) = turned((y, z), fold);
                [x, y, z]
            };
            self.slab(&wing, 0.5, 0.15, flat(c), about_nose, [0.0; 3]);
        }
    }

    fn ladder(&mut self) {
        let wood = self.paint([-62.0, 0.0, 62.0, 64.0], paint_wood);
        // Seen from its corner, leaning a little away from him.
        let over = |[x, y, z]: V3| {
            let (z, x) = turned((z, x), 38.0);
            [x - y * 0.05, y, z]
        };
        for x in [-9.0, 9.0] {
            let rail = solid::moved(plank((3.0, 122.0), 2.6, 1, wood), same, [x, -61.0, 0.0]);
            self.add(solid::moved(rail, over, [0.0; 3]));
        }
        for i in 0..9 {
            let y = -9.0 - 13.4 * i as f32;
            let (a, b) = (over([-9.0, y, 0.0]), over([9.0, y, 0.0]));
            self.bar(&[a, b], 1.3, OLD_WOOD);
        }
    }

    fn sign(&mut self, mark: u16) {
        self.bar(&[[0.0, 9.0, 2.0], [0.0, -22.0, 2.0]], 1.2, OLD_WOOD);
        let art = self.paint([-15.0, -12.0, 15.0, 12.0], |pm, ts| {
            pm.fill(PAPER);
            stroke(
                pm,
                &rrect(-12.8, -9.8, 25.6, 19.6, 1.0),
                with_alpha(INK, 0.35),
                0.6,
                ts,
            );
            match mark {
                1 => {
                    stroke(pm, &rrect(-8.0, -5.5, 16.0, 11.0, 0.8), INK, 1.4, ts);
                    let flap = poly(&[(-8.0, -5.0), (0.0, 1.0), (8.0, -5.0)], false);
                    stroke(pm, &flap, INK, 1.4, ts);
                }
                2 => {
                    let mut bell = PathBuilder::new();
                    bell.move_to(-6.4, 4.0);
                    bell.cubic_to(-3.6, 1.0, -5.6, -6.6, 0.0, -6.6);
                    bell.cubic_to(5.6, -6.6, 3.6, 1.0, 6.4, 4.0);
                    bell.close();
                    if let Some(bell) = bell.finish() {
                        fill(pm, &bell, solid_colour(INK), ts);
                    }
                    dot(pm, 0.0, 5.8, 1.7, INK, ts);
                    dot(pm, 0.0, -7.0, 1.2, INK, ts);
                }
                3 => {
                    fill(pm, &rrect(-6.0, -2.0, 9.6, 8.6, 1.6), solid_colour(INK), ts);
                    stroke(pm, &rrect(2.0, -0.4, 5.0, 4.6, 2.0), INK, 1.2, ts);
                    for x in [-3.8, 0.0] {
                        let steam = poly(&[(x, -3.6), (x + 1.4, -5.4), (x, -7.4)], false);
                        stroke(pm, &steam, INK, 0.9, ts);
                    }
                }
                _ => {
                    let tick = poly(&[(-6.0, 0.4), (-1.6, 4.8), (6.6, -5.0)], false);
                    stroke(pm, &tick, TEAL, 2.4, ts);
                }
            }
        });
        self.board((28.0, 22.0, 2.0), art, WOOD[1], [0.0, -32.0, 3.6]);
    }

    /// Four figures in lamps, as on his own screen.
    fn clock(&mut self, minutes: u16) {
        let art = self.paint([-24.0, -11.0, 24.0, 11.0], |pm, ts| {
            pm.fill(rgb(0x12, 0x18, 0x1e));
            let (h, m) = (minutes / 60 % 24, minutes % 60);
            let mut x = -18.4;
            for (i, d) in [h / 10, h % 10, m / 10, m % 10].into_iter().enumerate() {
                if i == 2 {
                    for y in [-2.2, 2.2] {
                        dot(pm, x + 0.4, y, 1.0, AMBER, ts);
                    }
                    x += 3.6;
                }
                figures(pm, d, (x, -5.2), AMBER, ts);
                x += 8.6;
            }
        });
        self.board(
            (46.0, 20.0, 5.0),
            art,
            rgb(0x5a, 0x4a, 0x38),
            [0.0, 0.0, 0.0],
        );
        for x in [-14.0, 14.0] {
            self.bar(&[[x, -10.0, 0.0], [x, -12.4, 0.0]], 1.6, STEEL);
        }
    }

    fn battery(&mut self, percent: u16) {
        let level = percent.min(100);
        let light = match level {
            0..=10 => ALERT,
            11..=20 => AMBER,
            _ => GREEN,
        };
        let art = self.paint([-24.0, -11.0, 24.0, 11.0], |pm, ts| {
            pm.fill(rgb(0x12, 0x18, 0x1e));
            stroke(pm, &rrect(-21.0, -8.0, 42.0, 16.0, 1.4), STEEL, 0.8, ts);
            let long = 40.0 * f32::from(level) / 100.0;
            let bar = rrect(-20.0, -7.0, long.max(0.8), 14.0, 0.8);
            fill(pm, &bar, solid_colour(with_alpha(light, 0.38)), ts);
            let digits: Vec<u16> = match level {
                100 => vec![1, 0, 0],
                10.. => vec![level / 10, level % 10],
                _ => vec![level],
            };
            let mut x = -(digits.len() as f32 * 8.6 - 2.0) / 2.0;
            for d in digits {
                figures(pm, d, (x, -5.2), light, ts);
                x += 8.6;
            }
        });
        self.board((46.0, 20.0, 12.0), art, IRON, [0.0; 3]);
        let nub = sideways(plate(3.6, 3.0, 0.8, flat(STEEL)), [24.0, 0.0, 0.0]);
        self.add(nub);
    }

    fn lens(&mut self) {
        self.bar(&[[0.0, 7.0, 3.0], [0.0, -5.0, 3.0]], 1.6, OLD_WOOD);
        self.ring(9.0, 1.2, rgb(0xb4, 0x8a, 0x3c), same, [0.0, -14.6, 3.0]);
    }

    fn gift(&mut self, mark: u16) {
        let wrap = self.paint([-13.0, -10.0, 13.0, 10.0], |pm, ts| {
            pm.fill(CORAL[0]);
            each(pm, ts, |c, x, y| {
                mixed(c, CORAL[1], 0.5 * cloud(x * 0.2, y * 0.2, 21))
            });
            fill(
                pm,
                &rrect(-2.0, -11.0, 4.0, 22.0, 0.1),
                solid_colour(PAPER),
                ts,
            );
        });
        let o = round_box(-11.0, -6.0, 22.0, 15.0, 0.8, 2);
        let around = flat(CORAL[1]);
        let mats = [wrap, around, around];
        let body = Slab {
            mats,
            ..Slab::new(&o, (0.0, 1.5), (9.0, -9.0), 0.6, wrap)
        };
        self.add(body.build());
        let o = round_box(-12.0, -2.4, 24.0, 4.8, 0.8, 2);
        let mut lid = Slab {
            mats,
            ..Slab::new(&o, (0.0, 0.0), (10.0, -10.0), 0.6, wrap)
        }
        .build();
        // Closed, or thrown back with what was in it on its spring.
        let open = mark == 1;
        let at = if open {
            [-13.0, -15.0, -6.0]
        } else {
            [0.0, -7.0, 0.0]
        };
        let tip = |[x, y, z]: V3| {
            let (x, y) = turned((x, y), if open { -58.0 } else { 0.0 });
            [x, y, z]
        };
        lid = solid::moved(lid, tip, at);
        self.add(lid);
        for x in [-2.6, 2.6] {
            let bow = tip([x, -4.0, 0.0]);
            self.ball([0, 1, 2].map(|i| bow[i] + at[i]), 2.4, PAPER);
        }
        if open {
            let spring: Vec<V3> = (0..=20)
                .map(|i| {
                    let (s, c) = (i as f32 * 1.26).sin_cos();
                    [3.0 * c, -5.0 - 0.75 * i as f32, 3.0 * s]
                })
                .collect();
            self.bar(&spring, 0.5, STEEL);
            self.ball([0.0, -23.0, 0.0], 4.0, AMBER);
            self.ball([0.0, -23.0, 0.0], 0.1, PAPER);
        }
    }

    fn pad(&mut self, mark: u16) {
        let light = if mark == 1 {
            GREEN
        } else {
            rgb(0x3c, 0x58, 0x44)
        };
        let slab = |half: f32, deep: f32, (top, low): P2, c: Color| {
            let o = round_box(-half, -deep, 2.0 * half, 2.0 * deep, deep * 0.8, 6);
            let all = Slab::new(&o, (0.0, 0.0), (top, low), 0.5, flat(c)).build();
            upward(all, [0.0; 3])
        };
        self.add(slab(52.0, 30.0, (2.4, 0.0), IRON));
        self.add(slab(47.0, 26.0, (3.0, 1.0), light));
        self.add(slab(44.0, 23.0, (3.4, 1.0), rgb(0x54, 0x58, 0x5c)));
    }
}

const INK: Color = rgb(0x2a, 0x34, 0x40);

fn solid_colour(c: Color) -> tiny_skia::Shader<'static> {
    super::paint::solid(c)
}

/// One figure in square dots, its top left at `at`.
fn figures(pm: &mut Pixmap, digit: u16, at: P2, c: Color, ts: Transform) {
    for (row, dots) in DIGITS[usize::from(digit % 10)].iter().enumerate() {
        for (col, _) in dots.bytes().enumerate().filter(|(_, b)| *b == b'#') {
            let (x, y) = (at.0 + 2.2 * col as f32, at.1 + 2.2 * row as f32);
            fill(pm, &rrect(x, y, 1.8, 1.8, 0.2), solid_colour(c), ts);
        }
    }
}

/// What he paints for himself: sky, then hills, then the sun, then a plant. `stage` of 4 are done.
fn paint_view(pm: &mut Pixmap, stage: u16, ts: Transform) {
    pm.fill(PAPER);
    let strokes = |pm: &mut Pixmap, from: Color, to: Color, seed: u32, top: &dyn Fn(f32) -> P2| {
        for i in 0..36 {
            let x = -27.0 + 1.5 * i as f32 + 0.6 * noise(i as f32, 0.7, seed);
            let (y0, y1) = top(x);
            let tone = mixed(from, to, noise(i as f32 * 0.9, 2.0, seed));
            stroke(pm, &line(x, y0, x + 0.8, y1), tone, 2.0, ts);
        }
    };
    if stage >= 1 {
        let sky = (rgb(0x9c, 0xc8, 0xd8), rgb(0xc8, 0xde, 0xde));
        strokes(pm, sky.0, sky.1, 3, &|_| (-19.5, 5.0));
    }
    if stage >= 2 {
        let hill = |x: f32| (3.0 - 5.0 * (x * 0.11 + 1.0).sin(), 19.0);
        strokes(pm, TEAL, rgb(0x6c, 0xa8, 0x70), 5, &hill);
    }
    if stage >= 3 {
        dot(pm, 14.0, -10.0, 5.0, AMBER, ts);
        dot(pm, 13.4, -10.6, 3.6, rgb(0xf4, 0xd0, 0x7c), ts);
    }
    if stage >= 4 {
        let stem = line(-12.0, 15.0, -11.0, -4.0);
        stroke(pm, &stem, rgb(0x3a, 0x66, 0x2c), 1.4, ts);
        for (x, y) in [(-15.0, 4.0), (-8.0, 1.0), (-11.0, -5.0)] {
            dot(pm, x, y, 2.6, CORAL[0], ts);
            dot(pm, x, y, 1.0, AMBER_HOT, ts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const ALL: [Thing; 31] = [
        Thing::Broom,
        Thing::Mop,
        Thing::Vacuum,
        Thing::Rag,
        Thing::Bag,
        Thing::Bin,
        Thing::Rubbish,
        Thing::Dust,
        Thing::Puddle,
        Thing::Can,
        Thing::Drop,
        Thing::Plant,
        Thing::Ball,
        Thing::Basketball,
        Thing::Hoop,
        Thing::Easel,
        Thing::Brush,
        Thing::Block,
        Thing::Book,
        Thing::Piano,
        Thing::Dumbbell,
        Thing::Rod,
        Thing::Plane,
        Thing::Ladder,
        Thing::Thumb,
        Thing::Sign,
        Thing::Clock,
        Thing::Battery,
        Thing::Lens,
        Thing::Gift,
        Thing::Pad,
    ];

    /// Turned any way it may be, a thing of the yard is wholly on its own picture.
    #[test]
    fn nothing_on_the_yard_is_cut_off() {
        for thing in ALL {
            let still = matches!(
                thing,
                Thing::Plant
                    | Thing::Hoop
                    | Thing::Easel
                    | Thing::Ladder
                    | Thing::Pad
                    | Thing::Puddle
            );
            let loose = matches!(thing, Thing::Dust | Thing::Drop | Thing::Rod | Thing::Broom);
            let held = shadow(thing) == 0.0 && !loose;
            if held && !still {
                continue;
            }
            for turn in if still {
                vec![0.0]
            } else {
                vec![0.0, 45.0, 120.0, 270.0]
            } {
                for flip in [false, true] {
                    let p = Placed {
                        turn,
                        flip,
                        ..Placed::new(thing, 0)
                    };
                    let pm = draw_alone(&p, 1.0);
                    let (w, h) = (pm.width(), pm.height());
                    let solid = |x, y| pm.pixel(x, y).unwrap().alpha() > 90;
                    assert!(pm.pixels().iter().any(|p| p.alpha() > 200), "{thing:?}");
                    let across = (0..w).any(|x| solid(x, 0) || solid(x, h - 1));
                    let down = (0..h).any(|y| solid(0, y) || solid(w - 1, y));
                    assert!(!across && !down, "{thing:?} turned {turn}, {flip}");
                }
            }
        }
    }

    #[test]
    fn a_key_gives_back_what_is_drawn_and_figures_are_never_mirrored() {
        let clock = Placed {
            at: Spot::Chest,
            x: 3.0,
            turn: -10.0,
            mark: 754,
            ..Placed::new(Thing::Clock, 0)
        };
        let key = clock.key(2.0);
        assert_eq!(Placed::of_key(key, 2.0).key(2.0), key);
        let ahead = |p: Placed| p.local([10.0, 0.0, 0.0])[0] - p.local([0.0; 3])[0];
        assert!(ahead(clock) > 0.0 && ahead(clock.mirrored()) > 0.0);
        let broom = Placed::new(Thing::Broom, 0);
        assert!(ahead(broom) > 0.0 && ahead(broom.mirrored()) < 0.0);
        let left = Placed {
            at: Spot::Left,
            ..broom
        };
        assert_eq!(left.mirrored().at, Spot::Right);
    }

    /// Dev aid: `SKIPPER_PREVIEW=/path.png cargo test -p skipper gear_sheet -- --ignored`
    #[test]
    #[ignore = "writes a picture"]
    fn gear_sheet() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let marks = |t: Thing| match t {
            Thing::Easel => vec![1, 4],
            Thing::Plant => vec![0, 10],
            Thing::Rod => vec![0, 1, 2],
            Thing::Sign => vec![0, 1, 2, 3],
            Thing::Clock => vec![754],
            Thing::Battery => vec![8, 73, 100],
            Thing::Block => vec![0, 1, 2],
            Thing::Rubbish | Thing::Book | Thing::Gift | Thing::Pad => vec![0, 1],
            _ => vec![0],
        };
        let all: Vec<Placed> = ALL
            .into_iter()
            .flat_map(|t| marks(t).into_iter().map(move |mark| (t, mark)))
            .map(|(t, mark)| Placed {
                mark,
                ..Placed::new(t, 0)
            })
            .collect();
        const CELL: (u32, u32) = (300, 330);
        let across = 8;
        let down = all.len().div_ceil(across) as u32;
        let mut sheet = Pixmap::new(CELL.0 * across as u32, CELL.1 * down).unwrap();
        sheet.fill(Color::from_rgba8(0x5b, 0x7f, 0xa6, 255));
        for (i, p) in all.iter().enumerate() {
            let pm = draw_alone(p, if room(p.thing)[1] < -100.0 { 2.3 } else { 3.5 });
            let (x, y) = ((i % across) as i32, (i / across) as i32);
            let x = x * CELL.0 as i32 + (CELL.0 as i32 - pm.width() as i32) / 2;
            let y = y * CELL.1 as i32 + (CELL.1 as i32 - pm.height() as i32) / 2;
            let (paint, ts) = (Default::default(), Transform::identity());
            sheet.draw_pixmap(x, y, pm.as_ref(), &paint, ts, None);
        }
        sheet.save_png(path).unwrap();
    }
}
