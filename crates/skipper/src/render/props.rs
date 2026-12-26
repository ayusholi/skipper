//! The things beside him, built and lit as he is: cubes, the plant, the crate, Sunday's painting and his desk.

use std::cell::RefCell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

use super::age::{aged, cloud, near, noise};
use super::crew::{grain, mixed, screw};
use super::figure::{
    CUBE, CUBE_AREA, FLOOR, HELD, MIDDLE, cube, flat, groove, paint_main, paint_scrap, painted,
    plate, sideways, upward,
};
use super::paint::*;
use super::robot::{BOX, soft_shadow};
use super::solid::{
    self, Canvas, Mat, Mesh, P2, Paint, Place, Slab, V3, curve, round_box, sub, turned,
};

/// We look down on them a little, degrees, or no one would see what's in the crate.
const ABOVE: f32 = 6.0;
/// None of it is polished.
const GLOSS: f32 = 0.22;

pub(super) const WOOD: [Color; 2] = [rgb(0xb9, 0x90, 0x60), rgb(0x73, 0x50, 0x2f)];
pub(super) const OLD_WOOD: Color = rgb(0x86, 0x62, 0x3e);
pub(super) const PAPER: Color = rgb(0xef, 0xe8, 0xd2);
pub(super) const CORAL: [Color; 2] = [rgb(0xe8, 0x86, 0x66), rgb(0xa8, 0x3c, 0x2a)];
const LEAF: [Color; 2] = [rgb(0x78, 0xa8, 0x4c), rgb(0x3a, 0x66, 0x2c)];
const STEM: Color = rgb(0x5c, 0x78, 0x38);
pub(super) const TEAL: Color = rgb(0x2c, 0x92, 0x80);

/// Wood is painted long along x, eight planks, one to every `ROW` of y.
const ROW: f32 = 8.0;
/// Round the pot, and down it.
const POT: P2 = (11.0, 14.0);

/// Turned by `yaw` on the spot, and seen from a little above.
pub(super) fn stood(yaw: f32) -> impl Fn(V3) -> V3 {
    move |[x, y, z]| {
        let (z, x) = turned((z, x), yaw);
        let (y, z) = turned((y, z), -ABOVE);
        [MIDDLE + x, FLOOR + y, z]
    }
}

/// Things that stand on one floor and throw their shadows on each other. Each is made round
/// the spot it stands on: x to the right, y down, z toward us.
pub struct Scene {
    on: Canvas,
    paints: Vec<Paint>,
    scale: f32,
    /// Where the thing being put there stands on the picture, logical px.
    foot: P2,
    /// Under what: the middle and half the width.
    shadows: Vec<(P2, f32)>,
}

impl Scene {
    /// For a picture of `w` by `h` px.
    pub fn new(w: u32, h: u32, scale: f32) -> Scene {
        Scene {
            on: Canvas::new(w, h),
            paints: vec![],
            scale,
            foot: (0.0, 0.0),
            shadows: vec![],
        }
    }

    /// Lays all of it over `pm`, which is as large as the scene.
    pub fn onto(mut self, pm: &mut Pixmap) {
        self.on.shade(self.scale);
        self.on.onto(pm);
        let ts = Transform::from_scale(self.scale, self.scale);
        for ((x, y), wide) in self.shadows {
            soft_shadow(pm, (x, y + 0.8), (wide, (wide * 0.2).clamp(2.6, 5.0)), ts);
        }
    }

    fn stand(&mut self, foot: P2, shadow: f32) {
        self.foot = foot;
        self.shadows.push((foot, shadow));
    }

    fn paint(&mut self, area: [f32; 4], draw: impl Fn(&mut Pixmap, Transform)) -> Mat {
        let fine = (self.scale * 2.0).clamp(2.0, 8.0);
        let pm = painted(area, fine, draw);
        self.paints.push(Paint::new(&pm, (area[0], area[1]), fine));
        Mat::Painted(self.paints.len() - 1)
    }

    fn put(&mut self, all: &[Mesh], f: impl Fn(V3) -> V3) {
        let place = Place::of(f);
        for m in all {
            self.draw(m, m.mat, &place);
        }
    }

    fn draw(&mut self, m: &Mesh, mat: Mat, place: &Place) {
        let inset = (self.foot.0 - MIDDLE, self.foot.1 - FLOOR);
        self.on.gloss = GLOSS;
        self.on
            .draw(m, mat, &self.paints, place, 0.0, self.scale, inset);
    }

    /// A round bar from one point to the next.
    fn bar(&mut self, points: &[V3], r: f32, mat: Mat, f: impl Fn(V3) -> V3) {
        let tube = solid::tube();
        for ends in points.windows(2) {
            self.draw(&tube, mat, &Place::between(f(ends[0]), f(ends[1]), r));
        }
    }

    /// For planks up to `long`, their middle at 0.
    fn wood(&mut self, long: f32) -> Mat {
        let half = long / 2.0 + 1.0;
        self.paint([-half, 0.0, half, 8.0 * ROW], paint_wood)
    }

    /// Rows from the bottom up, `wide` cubes in the lowest and one less in each after it.
    /// `next` and `up`: from one to the next, and to the row above.
    pub fn cubes(&mut self, cubes: &[bool], wide: usize, (next, up): P2, foot: P2) {
        self.stand(foot, wide as f32 * next / 2.0 + 0.5);
        let scrap =
            [71, 72, 73].map(|seed| self.paint(CUBE_AREA, move |pm, ts| paint_scrap(pm, seed, ts)));
        let main = self.paint(CUBE_AREA, paint_main);
        let meshes = cube();
        let places = (1..=wide)
            .rev()
            .enumerate()
            .flat_map(|(row, n)| (0..n).map(move |i| (row, i as f32 - (n - 1) as f32 / 2.0)));
        for (i, ((row, across), is_main)) in places.zip(cubes).enumerate() {
            // Put down by hand, so none stands quite like the last.
            let yaw = [-13.0, -8.0, -15.0, -10.0, -6.0][i % 5];
            let mat = if *is_main { main } else { scrap[i % 3] };
            let place = Place::of(|p| {
                let [x, y, z] = sub(p, HELD);
                let (z, x) = turned((z, x), yaw);
                let y = y - CUBE / 2.0 - row as f32 * up;
                stood(0.0)([x + across * next, y, z])
            });
            for m in &meshes {
                self.draw(m, mat, &place);
            }
        }
    }

    /// `size`: 0, a seed, to 4, in flower. `dry`: how far its leaves hang, 0 to 1.
    pub fn plant(&mut self, size: usize, dry: f32, foot: P2) {
        self.stand(foot, 16.0);
        let (r, tall) = POT;
        let round = TAU * r;
        let tin = self.paint([0.0, 0.0, round, tall], paint_pot);
        let rim = flat(rgb(0x97, 0x99, 0x94));
        let soil = self.paint([-r, -r, r, r], paint_soil);
        let o = round_box(-r, -r, 2.0 * r, 2.0 * r, r, 8);
        let mut pot = Slab {
            taper: 0.74,
            ..Slab::new(&o, (0.0, 0.0), (tall, 0.0), 0.6, tin)
        }
        .build();
        for v in &mut pot[1].verts {
            v.uv.1 = tall - v.p[2];
        }
        let (wide, mouth) = (r + 1.4, r - 0.4);
        let o = round_box(-wide, -wide, 2.0 * wide, 2.0 * wide, wide, 8);
        let hole = round_box(-mouth, -mouth, 2.0 * mouth, 2.0 * mouth, mouth, 8);
        let lip = Slab {
            window: Some((&hole, 1.6, soil)),
            ..Slab::new(&o, (0.0, 0.0), (tall + 3.0, tall - 0.6), 1.1, rim)
        };
        pot.extend(lip.build());
        self.put(&upward(pot, [0.0; 3]), stood(0.0));

        // How tall, how far it bends, and each leaf: where it joins, how large (below 0: to
        // the left), how far it points up, and how far it comes toward us, degrees.
        type Leaf = (f32, f32, f32, f32);
        let (top, bend, leaves): (f32, f32, &[Leaf]) = match size {
            0 => return,
            1 => (
                -22.5,
                0.5,
                &[(-22.0, 0.55, 24.0, 20.0), (-22.0, -0.55, 28.0, 10.0)],
            ),
            2 => (
                -36.0,
                1.5,
                &[
                    (-26.0, 0.78, 12.0, 30.0),
                    (-30.5, -0.8, 18.0, 16.0),
                    (-35.0, 0.55, 50.0, -10.0),
                    (-35.5, -0.42, 58.0, 30.0),
                ],
            ),
            _ => (
                -53.0,
                2.6,
                &[
                    (-24.5, 0.98, 6.0, 32.0),
                    (-29.0, -0.98, 10.0, 24.0),
                    (-37.0, 0.88, 22.0, 5.0),
                    (-42.0, -0.82, 26.0, 28.0),
                    (-49.0, 0.6, 44.0, 24.0),
                    (-51.0, -0.5, 52.0, -10.0),
                ],
            ),
        };
        let (from, over) = (-tall - 1.0, stood(0.0));
        // The stem leans out to one side and back.
        let stem = |y: f32| {
            let t = (y - from) / (top - from);
            [
                bend * (t * PI).sin() + 9.0 * dry * t * t,
                y * (1.0 - 0.12 * dry * t),
                0.0,
            ]
        };
        let mut points: Vec<V3> = (0..=6)
            .map(|i| stem(from + (top - from) * i as f32 / 6.0))
            .collect();
        if size >= 4 {
            points.push([0.4, -59.0, 1.0]);
        }
        self.bar(&points, 1.15, flat(STEM), &over);
        let green = self.paint([0.0, -8.0, 19.0, 8.0], paint_leaf);
        let halves = leaf(green);
        for &(y, grown, rise, toward) in leaves {
            let joint = stem(y);
            self.put(&halves, |[x, y, z]| {
                let (y, z) = turned((y, z), 34.0);
                let (x, y) = turned((x + 1.5, y), 75.0 * dry - rise);
                let (z, x) = turned((z, x), toward);
                let g = grown.abs();
                over([joint[0] + x * grown, joint[1] + y * g, joint[2] + z * g])
            });
        }
        if size >= 4 {
            self.flower([0.4, -59.6, 2.0], over);
        }
    }

    fn flower(&mut self, at: V3, over: impl Fn(V3) -> V3) {
        let coral = self.paint([-4.5, -10.0, 4.5, 0.0], paint_petal);
        let o: Vec<P2> = curve((0.0, 0.0), (-4.2, -3.0), (-4.6, -9.2), (0.0, -9.4), 8)
            .chain(curve((0.0, -9.4), (4.6, -9.2), (4.2, -3.0), (0.0, 0.0), 8))
            .collect();
        let petal = Slab::new(&o, (0.0, -5.5), (0.3, -0.3), 0.25, coral).build();
        // Two rings of five, the one in front smaller and more upright.
        for (size, cup, first) in [(1.02, 14.0, 0.0), (0.74, 34.0, 36.0)] {
            for i in 0..5 {
                self.put(&petal, |[x, y, z]| {
                    let (y, z) = turned((y, z), -cup);
                    let (x, y) = turned((x, y - 1.0), first + 72.0 * i as f32);
                    let (y, z) = turned((y, z), 16.0);
                    over([at[0] + x * size, at[1] + y * size, at[2] + z * size])
                });
            }
        }
        let [x, y, z] = at;
        let middle = Place::ball(over([x, y, z + 1.4]), 2.7);
        self.draw(&solid::ball(), flat(rgb(0xd2, 0x9a, 0x2c)), &middle);
    }

    /// The more is in it, up to three things, the more sticks out.
    pub fn crate_box(&mut self, kept: u32, foot: P2) {
        self.stand(foot, 21.0);
        let (wide, deep, tall) = (35.0, 22.0, 19.0);
        let wood = self.wood(wide);
        let over = stood(-13.0);
        let mut all = upward(
            plank((wide - 2.0, deep - 2.0), 1.0, 7, wood),
            [0.0, -1.0, 0.0],
        );
        for row in 0..3 {
            let y = -3.1 - 6.35 * row as f32;
            let long = plank((wide, 5.7), 1.5, row, wood);
            all.extend(solid::moved(long, |p| p, [0.0, y, deep / 2.0]));
            let long = plank((wide, 5.7), 1.5, row + 3, wood);
            all.extend(solid::moved(long, |p| p, [0.0, y, -deep / 2.0]));
            for x in [-1.0, 1.0] {
                let short = plank((deep - 1.4, 5.7), 1.5, row + 4, wood);
                all.extend(sideways(short, [x * (wide / 2.0 - 0.8), y, 0.0]));
            }
        }
        for (x, z) in [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
            let post = plank((2.8, tall - 1.0), 2.8, 6, wood);
            let at = [x * (wide / 2.0 - 3.0), -tall / 2.0, z * (deep / 2.0 - 2.2)];
            all.extend(solid::moved(post, |p| p, at));
        }
        self.put(&all, &over);

        // Leaning on the back, in the order they came.
        let note = self.paint([-6.0, -9.0, 6.0, 9.0], paint_note);
        let mut leaning = vec![(note, (10.0, 17.0), [-9.0, -22.0, -2.0], -7.0)];
        if kept > 1 {
            let card = self.paint([-6.0, -7.0, 6.0, 7.0], paint_card);
            leaning.push((card, (11.0, 13.0), [2.5, -21.0, 1.0], 11.0));
        }
        for (mat, (w, h), at, askew) in leaning {
            let o = round_box(-w / 2.0, -h / 2.0, w, h, 0.5, 2);
            let sheet = Slab::new(&o, (0.0, 0.0), (0.3, -0.3), 0.2, mat).build();
            self.put(&sheet, |[x, y, z]| {
                let (x, y) = turned((x, y), askew);
                let (y, z) = turned((y, z), 9.0);
                over([x + at[0], y + at[1], z + at[2]])
            });
        }
        if kept > 2 {
            let at = Place::ball(over([11.0, -20.0, 2.5]), 5.0);
            self.draw(&solid::ball(), flat(CORAL[0]), &at);
        }
    }

    /// `art`: what is on the canvas, 58 by 43 round its middle.
    pub fn easel(&mut self, art: impl Fn(&mut Pixmap, Transform), foot: P2) {
        self.stand(foot, 22.0);
        let (over, old, wood) = (stood(5.0), flat(OLD_WOOD), self.wood(40.0));
        for leg in [
            [[0.0, -1.0, -15.0], [0.0, -69.0, 0.0]],
            [[-15.0, 0.0, 6.0], [-0.8, -71.5, 0.6]],
            [[15.0, 0.0, 6.0], [0.8, -71.5, 0.6]],
            [[-11.5, -15.0, 5.0], [11.5, -15.0, 5.0]],
        ] {
            self.bar(&leg, 1.5, old, &over);
        }
        let ledge = plank((40.0, 2.6), 5.0, 2, wood);
        self.put(&solid::moved(ledge, |p| p, [0.0, -21.2, 7.0]), &over);
        let art = self.paint([-29.0, -21.5, 29.0, 21.5], art);
        let o = round_box(-28.5, -21.0, 57.0, 42.0, 0.6, 2);
        let linen = flat(rgb(0xc8, 0xbc, 0x9e));
        let canvas = Slab {
            mats: [art, linen, linen],
            ..Slab::new(&o, (0.0, 0.0), (1.4, -1.4), 0.5, art)
        };
        self.put(&canvas.build(), |[x, y, z]| {
            let (y, z) = turned((y - 21.0, z), 5.0);
            over([x, y - 22.6, z + 7.4])
        });
    }

    fn desk(&mut self, foot: P2) {
        let (over, wood) = (stood(0.0), self.wood(116.0));
        for x in [-52.0, 52.0] {
            self.shadows.push(((foot.0 + x, foot.1), 9.0));
        }
        self.foot = foot;
        let mut all = vec![];
        for (row, z) in [(0, 7.3), (3, 0.0), (5, -7.3)] {
            all.extend(upward(plank((116.0, 7.0), 3.4, row, wood), [0.0, -28.0, z]));
        }
        for (x, z) in [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
            let leg = plank((4.6, 27.0), 4.6, 6, wood);
            all.extend(solid::moved(leg, |p| p, [x * 52.0, -13.5, z * 7.0]));
        }
        self.put(&all, &over);

        // His laptop, its back to us.
        let lid = self.paint([-15.5, -9.0, 15.5, 9.0], paint_lid);
        let dark = flat(rgb(0x3c, 0x41, 0x47));
        let o = round_box(-15.0, -8.5, 30.0, 17.0, 1.4, 3);
        let slab = |mat| Slab::new(&o, (0.0, 0.0), (0.6, -0.6), 0.45, mat).build();
        let base = upward(slab(dark), [36.0, -30.4, -3.6]);
        self.put(&base, &over);
        self.put(&slab(lid), |[x, y, z]| {
            let (y, z) = turned((y - 8.5, z), -14.0);
            over([x + 36.0, y - 30.8, z + 4.6])
        });

        // An enamel mug.
        let (white, blue) = (flat(rgb(0xdc, 0xdc, 0xd2)), flat(rgb(0x34, 0x50, 0x74)));
        let coffee = flat(rgb(0x2e, 0x1c, 0x12));
        let (r, tall) = (4.3, 9.4);
        let o = round_box(-r, -r, 2.0 * r, 2.0 * r, r, 7);
        let hole = round_box(-3.7, -3.7, 7.4, 7.4, 3.7, 7);
        let mut mug = upward(
            Slab {
                window: Some((&hole, 3.0, coffee)),
                ..Slab::new(&o, (0.0, 0.0), (tall, 0.0), 0.5, white)
            }
            .build(),
            [0.0; 3],
        );
        mug.extend(upward(
            plate(r + 0.15, 0.9, 0.3, blue),
            [0.0, -tall + 0.9, 0.0],
        ));
        let at = |[x, y, z]: V3| over([x - 47.0, y - 29.7, z + 1.0]);
        self.put(&mug, at);
        let handle: Vec<V3> = (0..=6)
            .map(|i| {
                let (s, c) = (PI * (i as f32 / 6.0 - 0.5)).sin_cos();
                [r - 0.3 + 3.0 * c, -4.8 + 2.9 * s, 1.0]
            })
            .collect();
        self.bar(&handle, 0.75, white, at);
    }
}

/// The desk he sits at in focus, in front of the figure in his own window. Drawn once and kept.
pub fn desk(pm: &mut Pixmap, scale: f32) {
    /// Only the low part of his window has any of it.
    const TOP: f32 = 78.0;
    thread_local!(static KEPT: RefCell<Option<(f32, Rc<Pixmap>)>> = const { RefCell::new(None) });
    let top = (TOP * scale).round();
    let kept = KEPT.with_borrow_mut(|kept| match kept {
        Some((at, picture)) if *at == scale => picture.clone(),
        _ => {
            let px = |v: f32| (v.ceil() as u32).max(1);
            let (w, h) = (px(BOX.0 * scale), px(BOX.1 * scale - top));
            let mut picture = Pixmap::new(w, h).expect("never zero");
            let mut scene = Scene::new(w, h, scale);
            scene.desk((93.5, 136.0 - top / scale));
            scene.onto(&mut picture);
            let picture = Rc::new(picture);
            *kept = Some((scale, picture.clone()));
            picture
        }
    });
    let (paint, ts) = (PixmapPaint::default(), Transform::identity());
    pm.draw_pixmap(0, top as i32, (*kept).as_ref(), &paint, ts, None);
}

/// A plank `(w, h)` across and `thick`, round the origin, its grain along the longer side.
pub(super) fn plank((w, h): P2, thick: f32, row: usize, wood: Mat) -> Vec<Mesh> {
    let o = round_box(-w / 2.0, -h / 2.0, w, h, 0.5, 2);
    let half = thick / 2.0;
    let mut all = Slab::new(&o, (0.0, 0.0), (half, -half), 0.4, wood).build();
    for v in all.iter_mut().flat_map(|m| &mut m.verts) {
        let [x, y, z] = v.p;
        let (along, across) = if h > w { (y, x) } else { (x, y) };
        // Round the edge onto the next bit of wood.
        let across = (across + half - z).rem_euclid(ROW);
        v.uv = (along, (row % 8) as f32 * ROW + across);
    }
    all
}

/// A leaf 18 long, folded along its rib, which starts at the origin and points right.
fn leaf(green: Mat) -> Vec<Mesh> {
    [-1.0, 1.0]
        .into_iter()
        .flat_map(|side| {
            let o: Vec<P2> = curve((0.0, 0.0), (6.0, 0.0), (12.0, 0.0), (18.0, 0.0), 6)
                .chain(curve(
                    (18.0, 0.0),
                    (12.5, side * 6.6),
                    (4.5, side * 8.2),
                    (0.0, 0.0),
                    9,
                ))
                .collect();
            let half = Slab::new(&o, (8.0, side * 2.2), (0.2, -0.2), 0.15, green).build();
            let fold = side * 20.0;
            solid::moved(
                half,
                |[x, y, z]| {
                    let (y, z) = turned((y, z), fold);
                    [x, y, z]
                },
                [0.0; 3],
            )
        })
        .collect()
}

/// Goes over every px of `pm` with what it shows and where it is.
pub(super) fn each(pm: &mut Pixmap, ts: Transform, f: impl Fn(Color, f32, f32) -> Color) {
    let wide = pm.width() as usize;
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let x = ((i % wide) as f32 + 0.5 - ts.tx) / ts.sx;
        let y = ((i / wide) as f32 + 0.5 - ts.ty) / ts.sy;
        let c = px.demultiply();
        let c = Color::from_rgba8(c.red(), c.green(), c.blue(), c.alpha());
        *px = f(c, x, y).premultiply().to_color_u8();
    }
}

/// Eight planks above each other: grain, dirt, dark ends, and nails.
pub(super) fn paint_wood(pm: &mut Pixmap, ts: Transform) {
    pm.fill(WOOD[0]);
    each(pm, ts, |c, x, y| {
        let row = (y / ROW) as u32;
        // The grain wanders, and closes up in places.
        let y = y + 1.6 * noise(x * 0.06, row as f32 * 3.7, 11 + row);
        let lines = 0.55 * noise(x * 0.05, y * 1.5, 20 + row) + 0.45 * noise(x * 0.16, y * 4.2, 31);
        let dirt = cloud(x * 0.07, y * 0.12, 47 + row);
        let much = 0.95 * (lines - 0.2) + 0.55 * (dirt - 0.35) + 0.05 * (row % 3) as f32;
        mixed(c, WOOD[1], much.clamp(0.0, 1.0))
    });
    for row in 0..3 {
        let y = row as f32 * ROW + 3.6;
        for x in [-14.6, 14.6] {
            dot(pm, x, y + 0.2, 1.1, with_alpha(RUST_DARK, 0.45), ts);
            dot(pm, x, y, 0.65, rgb(0x4a, 0x40, 0x3a), ts);
        }
    }
}

/// A tin with two ridges, rusting from the bottom up.
fn paint_pot(pm: &mut Pixmap, ts: Transform) {
    let (round, tall) = (TAU * POT.0, POT.1);
    let tin = vgrad(0.0, tall, rgb(0x9a, 0xa6, 0xac), rgb(0x74, 0x7e, 0x84));
    fill(
        pm,
        &rrect(-1.0, -1.0, round + 2.0, tall + 2.0, 0.1),
        tin,
        ts,
    );
    aged(pm, ts, 83, 1.0, |_, y| {
        near(tall - y, 3.0) * 0.85 + near(y, 2.0) * 0.3
    });
    for y in [4.6, 8.4] {
        groove(pm, &line(-1.0, y, round + 1.0, y), 0.7, ts);
    }
}

fn paint_soil(pm: &mut Pixmap, ts: Transform) {
    pm.fill(rgb(0x4c, 0x38, 0x28));
    each(pm, ts, |c, x, y| {
        mixed(c, rgb(0x20, 0x16, 0x10), cloud(x * 0.5, y * 0.5, 91))
    });
}

fn paint_leaf(pm: &mut Pixmap, ts: Transform) {
    pm.fill(LEAF[0]);
    each(pm, ts, |c, x, y| {
        // Darker at the foot and the edge, and never quite even.
        let much = 0.55 * near(x, 6.0) + 0.09 * y.abs() + 0.5 * (cloud(x * 0.2, y * 0.2, 61) - 0.4);
        mixed(c, LEAF[1], much.clamp(0.0, 1.0))
    });
    let vein = with_alpha(rgb(0xc4, 0xd6, 0x92), 0.4);
    for i in 0..5 {
        let x = 2.0 + 3.0 * i as f32;
        for side in [-1.0, 1.0] {
            stroke(pm, &line(x, 0.0, x + 3.4, side * 5.0), vein, 0.3, ts);
        }
    }
    stroke(
        pm,
        &line(0.0, 0.0, 17.5, 0.0),
        with_alpha(vein, 0.85),
        0.7,
        ts,
    );
}

fn paint_petal(pm: &mut Pixmap, ts: Transform) {
    pm.fill(CORAL[0]);
    each(pm, ts, |c, x, y| {
        let streak = 0.35 * (noise(x * 2.6, y * 0.15, 66) - 0.4);
        mixed(c, CORAL[1], (near(-y, 3.2) + streak).clamp(0.0, 1.0))
    });
}

fn paint_note(pm: &mut Pixmap, ts: Transform) {
    pm.fill(PAPER);
    each(pm, ts, |c, x, y| {
        mixed(
            c,
            rgb(0xb4, 0x9c, 0x6c),
            0.5 * cloud(x * 0.25, y * 0.25, 77),
        )
    });
    for i in 0..5 {
        let (y, long) = (-6.0 + 2.1 * i as f32, [6.6, 7.0, 5.0, 6.8, 3.6][i]);
        let ink = with_alpha(rgb(0x3a, 0x42, 0x52), 0.7);
        stroke(pm, &line(-3.6, y, -3.6 + long, y), ink, 0.6, ts);
    }
}

fn paint_card(pm: &mut Pixmap, ts: Transform) {
    pm.fill(rgb(0x5e, 0x92, 0xb2));
    grain(pm, ts, 12);
    let edge = with_alpha(PAPER, 0.75);
    stroke(pm, &rrect(-4.3, -5.3, 8.6, 10.6, 0.6), edge, 0.6, ts);
}

/// The week in paint: a column for each day, brushed on, and the sun. `week`: minutes of
/// focus by day.
pub(super) fn paint_week(pm: &mut Pixmap, week: &[u32], ts: Transform) {
    pm.fill(PAPER);
    let sun = rgb(0xe0, 0xa4, 0x38);
    for i in 0..9 {
        let (s, c) = (i as f32 * 2.4).sin_cos();
        let far = 0.55 * (i as f32).sqrt();
        let tone = mixed(sun, rgb(0xf0, 0xcc, 0x78), noise(i as f32, 0.5, 3));
        dot(pm, 21.0 + far * c, -13.6 + far * s, 2.9, tone, ts);
    }
    let most = week.iter().copied().max().unwrap_or(0).max(1) as f32;
    for (i, minutes) in week.iter().take(7).enumerate() {
        let left = -25.6 + i as f32 * 7.6;
        // A day without focus still has its place.
        let high = (30.0 * *minutes as f32 / most).max(0.8);
        for k in 0..7 {
            let any = |n: f32| noise(k as f32 * 1.7 + n, i as f32 * 2.3, 5);
            let x = left + 0.55 + k as f32 * 0.72;
            let end = 16.0 - high + 0.3 + 1.4 * any(0.0) * (high / 8.0).min(1.0);
            let tone = mixed(TEAL, rgb(0x6c, 0xc0, 0xaa), 0.9 * any(9.0) - 0.15);
            stroke(pm, &line(x, 16.0, x + 0.2, end.min(15.6)), tone, 1.15, ts);
        }
    }
    stroke(
        pm,
        &line(-26.6, 16.9, 26.2, 16.6),
        with_alpha(OLD_WOOD, 0.75),
        0.7,
        ts,
    );
    // The weave shows through all of it, and it has yellowed.
    each(pm, ts, |c, x, y| {
        let weave = 0.05 * ((x * 5.0).sin() * (y * 5.0).sin() + 1.0);
        let old = 0.3 * cloud(x * 0.06, y * 0.06, 19) + 0.25 * near(28.5 - x.abs(), 4.0);
        mixed(c, rgb(0x9a, 0x82, 0x56), weave + old * 0.6)
    });
}

/// A laptop's back: dark metal, scuffed, with a small light.
fn paint_lid(pm: &mut Pixmap, ts: Transform) {
    let all = rrect(-16.0, -9.5, 32.0, 19.0, 0.1);
    fill(
        pm,
        &all,
        vgrad(-9.0, 9.0, rgb(0x5c, 0x64, 0x6c), rgb(0x3e, 0x45, 0x4c)),
        ts,
    );
    grain(pm, ts, 28);
    for (x, y) in [(-9.0, -4.0), (6.0, 5.0), (9.5, -6.0)] {
        let scuff = with_alpha(Color::WHITE, 0.16);
        stroke(pm, &line(x, y, x + 3.6, y - 1.1), scuff, 0.4, ts);
    }
    dot(pm, 0.0, 0.0, 3.0, with_alpha(GLOW, 0.16), ts);
    dot(pm, 0.0, 0.0, 1.5, GLOW, ts);
    for x in [-13.0, 13.0] {
        screw(pm, x, 6.6, ts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desk_fits_his_window() {
        for scale in [1.0, 1.25, 2.0, 3.0] {
            let px = |v: f32| (v * scale) as u32;
            let mut pm = Pixmap::new(px(BOX.0), px(BOX.1)).unwrap();
            desk(&mut pm, scale);
            let (w, h) = (pm.width(), pm.height());
            // The shadow on the floor may fade out there.
            let clear = |x, y| pm.pixel(x, y).unwrap().alpha() < 30;
            assert!((0..h).all(|y| clear(0, y) && clear(w - 1, y)), "{scale}");
            assert!((0..w).all(|x| clear(x, h - 1)), "{scale}");
            // His face stays free, but there is a desk.
            let face = (0..px(20.0 + 81.0)).all(|y| clear(px(80.0), y));
            assert!(face && !clear(px(80.0), px(109.0)), "{scale}");
        }
    }
}
