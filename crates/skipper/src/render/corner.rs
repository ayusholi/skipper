//! What stands beside him: the crew at work, cubes, the plant, the crate and Sunday's painting. And his desk.
//! Shapes as in `docs/superpowers/mockups/yard`, drawn up from the floor at y = 0.

use skipper_protocol::{Hand, Mood};
use tiny_skia::{Color, Path, PathBuilder, Pixmap, PixmapPaint, Transform};

use super::crew;
use super::paint::{dot, fill, line, poly, rgb, solid, stroke};
use super::robot::{FIGURE, INSET, figure_ts};

const INK: Color = rgb(0x2b, 0x2a, 0x2e);
const WOOD: Color = rgb(0xb2, 0x86, 0x55);
const WOOD_DARK: Color = rgb(0x7d, 0x5a, 0x35);
const PAPER: Color = rgb(0xf7, 0xf3, 0xdf);
const GREEN: Color = rgb(0x2f, 0xb3, 0x9b);
const STEM: Color = rgb(0x3f, 0x7d, 0x31);
const PETAL: Color = rgb(0xff, 0x7a, 0x5c);
const SUN: Color = rgb(0xff, 0xc9, 0x3c);

/// Between one thing and the next, logical px.
const GAP: f32 = 7.0;
/// Room under the floor line for the cubes' front corners, and over the tallest thing.
const UNDER: f32 = 6.0;
const OVER: f32 = 2.0;
/// One cube's place in a row, and how much higher each row sits.
const CUBE_W: f32 = 26.0;
const CUBE_UP: f32 = 21.0;
const CUBE_H: f32 = 25.0;
/// shortcut: ten cubes are drawn at most, more rows if days with eleven tasks turn up.
const CUBES_MAX: usize = 10;
const PLANT_W: f32 = 40.0;
const PLANT_H: [f32; 5] = [20.0, 31.0, 45.0, 62.0, 72.0];
const CRATE_W: f32 = 43.0;
const EASEL_W: f32 = 64.0;
const EASEL_H: f32 = 74.0;
/// shortcut: four of the crew stand there at most; the panel shows all.
const CREW_MAX: usize = 4;
const HAND_W: f32 = FIGURE.0 * crew::SIZE;
/// Up to the light round their lamp.
const HAND_H: f32 = 60.0;
/// From the top of a member's picture to where their treads stand.
const HAND_FEET: f32 = 67.0;

/// What stands there, as the brain told it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stands {
    /// Oldest first; true for a main task.
    pub cubes: Vec<bool>,
    pub plant: u8,
    pub kept: u32,
    /// Minutes of focus by day, or empty.
    pub painting: Vec<u32>,
    pub crew: Vec<Hand>,
}

impl Stands {
    fn cubes(&self) -> &[bool] {
        &self.cubes[..self.cubes.len().min(CUBES_MAX)]
    }

    /// Cubes in the bottom row: the fewest that hold them all with one less in each row.
    fn base(&self) -> usize {
        let n = self.cubes().len();
        (0..).find(|b| b * (b + 1) / 2 >= n).unwrap_or(0)
    }

    fn plant(&self) -> usize {
        usize::from(self.plant).min(PLANT_H.len() - 1)
    }

    fn crew(&self) -> &[Hand] {
        &self.crew[..self.crew.len().min(CREW_MAX)]
    }

    /// Someone is at work, and looks about.
    pub fn moves(&self) -> bool {
        self.crew().iter().any(|h| h.mood == Mood::Thinking)
    }

    /// Logical size of all of it.
    pub fn size(&self) -> (f32, f32) {
        let mut wide = PLANT_W;
        let mut high = PLANT_H[self.plant()];
        let mut add = |w: f32, h: f32| {
            wide += GAP + w;
            high = high.max(h);
        };
        for _ in self.crew() {
            add(HAND_W, HAND_H);
        }
        if !self.painting.is_empty() {
            add(EASEL_W, EASEL_H);
        }
        if self.kept > 0 {
            add(CRATE_W, 34.0);
        }
        if let base @ 1.. = self.base() {
            let mut left = self.cubes().len();
            let rows = (1..=base).rev().take_while(|row| {
                let any = left > 0;
                left = left.saturating_sub(*row);
                any
            });
            let up = (rows.count() - 1) as f32 * CUBE_UP;
            add(base as f32 * CUBE_W + 2.0, up + CUBE_H);
        }
        (wide, high + UNDER + OVER)
    }

    /// From left to right: crew, painting, plant, crate, and the cubes nearest to him.
    /// `beat`: how far the crew are through looking about, 0 to 3.
    pub fn draw(&self, pm: &mut Pixmap, beat: u8, scale: f32) {
        pm.fill(Color::TRANSPARENT);
        let floor = self.size().1 - UNDER;
        let at = |x: f32| Transform::from_scale(scale, scale).pre_translate(x, floor);
        let mut x = 0.0;
        for hand in self.crew() {
            let picture = crew::drawn(*hand, beat, scale);
            let left = ((x - INSET.0 * crew::SIZE) * scale).round() as i32;
            let top = ((floor - HAND_FEET) * scale).round() as i32;
            let (paint, ts) = (PixmapPaint::default(), Transform::identity());
            pm.draw_pixmap(left, top, (*picture).as_ref(), &paint, ts, None);
            x += HAND_W + GAP;
        }
        if !self.painting.is_empty() {
            easel(pm, &self.painting, at(x + 8.0));
            x += EASEL_W + GAP;
        }
        plant(pm, self.plant(), at(x + PLANT_W / 2.0));
        x += PLANT_W + GAP;
        if self.kept > 0 {
            crate_box(pm, self.kept, at(x + 1.0));
            x += CRATE_W + GAP;
        }
        let mut cubes = self.cubes().iter();
        for (row, wide) in (1..=self.base()).rev().enumerate() {
            let inset = row as f32 * CUBE_W / 2.0 + 1.0;
            for (i, main) in cubes.by_ref().take(wide).enumerate() {
                let up = row as f32 * CUBE_UP;
                let ts = at(x + inset + i as f32 * CUBE_W).pre_translate(0.0, -up);
                cube(pm, *main, ts);
            }
        }
    }
}

/// 24 wide, its top corner 25 up and its front one 5 below.
fn cube(pm: &mut Pixmap, main: bool, ts: Transform) {
    let [left, top, right] = match main {
        true => [GREEN, rgb(0x72, 0xf5, 0xd6), rgb(0x1f, 0x85, 0x73)],
        false => [
            rgb(0xc9, 0x8f, 0x1d),
            rgb(0xf2, 0xbf, 0x45),
            rgb(0xa8, 0x73, 0x14),
        ],
    };
    let sides = [
        ([(0.0, -20.0), (12.0, -15.0), (12.0, 5.0), (0.0, 0.0)], left),
        (
            [(12.0, -15.0), (24.0, -20.0), (24.0, 0.0), (12.0, 5.0)],
            right,
        ),
        (
            [(0.0, -20.0), (12.0, -15.0), (24.0, -20.0), (12.0, -25.0)],
            top,
        ),
    ];
    for (side, color) in sides {
        shape(pm, &poly(&side, true), color, INK, 1.3, ts);
    }
    if !main {
        // Dents: it's pressed scrap.
        let dent = rgb(0x7a, 0x53, 0x10);
        stroke(pm, &line(3.0, -12.0, 9.0, -9.5), dent, 1.3, ts);
        stroke(pm, &line(3.0, -7.0, 7.0, -5.4), dent, 1.3, ts);
    }
}

fn shape(pm: &mut Pixmap, path: &Path, inside: Color, edge: Color, width: f32, ts: Transform) {
    fill(pm, path, solid(inside), ts);
    stroke(pm, path, edge, width, ts);
}

/// Where it joins, how big (below 0: to the left), and turned by how much.
type Leaf = (f32, f32, f32, f32);

fn plant(pm: &mut Pixmap, size: usize, ts: Transform) {
    let (top, bend, leaves): (f32, f32, &[Leaf]) = match size {
        0 => (0.0, 0.0, &[]),
        1 => (
            -24.0,
            0.0,
            &[(0.0, -23.0, 0.55, 0.0), (0.0, -23.0, -0.55, 0.0)],
        ),
        2 => (
            -38.0,
            1.0,
            &[
                (0.0, -27.0, 0.75, 0.0),
                (0.0, -32.0, -0.75, 0.0),
                (0.0, -37.0, 0.5, -40.0),
            ],
        ),
        _ => (
            -54.0,
            2.0,
            &[
                (1.0, -26.0, 1.0, 0.0),
                (1.0, -33.0, -1.0, 0.0),
                (1.0, -42.0, 0.8, 0.0),
                (0.0, -48.0, -0.7, 0.0),
                (0.0, -53.0, 0.5, -50.0),
            ],
        ),
    };
    let curve = |from: (f32, f32), mid: (f32, f32), to: (f32, f32)| {
        let mut pb = PathBuilder::new();
        pb.move_to(from.0, from.1);
        pb.quad_to(mid.0, mid.1, to.0, to.1);
        pb.finish()
    };
    if size > 0
        && let Some(stem) = curve((0.0, -17.0), (bend, (top - 17.0) / 2.0), (0.0, top))
    {
        stroke(pm, &stem, STEM, 2.5, ts);
    }
    for &(x, y, grown, turned) in leaves {
        let leaf_ts = ts
            .pre_translate(x, y)
            .pre_scale(grown, grown.abs())
            .pre_concat(Transform::from_rotate(turned));
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, 0.0);
        pb.cubic_to(3.0, -9.0, 12.0, -11.0, 17.0, -8.0);
        pb.cubic_to(14.0, -1.0, 7.0, 2.0, 0.0, 0.0);
        pb.close();
        if let Some(leaf) = pb.finish() {
            let edge = rgb(0x24, 0x40, 0x1f);
            shape(pm, &leaf, rgb(0x5f, 0xb5, 0x48), edge, 1.3, leaf_ts);
        }
    }
    if size >= 4 {
        let middle = ts.pre_translate(0.0, -60.0);
        for (x, y) in [
            (0.0, -6.0),
            (6.0, -1.5),
            (3.6, 5.0),
            (-3.6, 5.0),
            (-6.0, -1.5),
        ] {
            dot(pm, x, y, 5.1, rgb(0x7a, 0x2a, 0x1a), middle);
            dot(pm, x, y, 4.1, PETAL, middle);
        }
        dot(pm, 0.0, 0.0, 4.1, rgb(0x7a, 0x53, 0x10), middle);
        dot(pm, 0.0, 0.0, 3.1, SUN, middle);
    }
    let pot = poly(
        &[(-11.0, -13.0), (11.0, -13.0), (8.0, 1.0), (-8.0, 1.0)],
        true,
    );
    shape(pm, &pot, rgb(0x7d, 0x8b, 0x99), INK, 1.6, ts);
    let rim = poly(
        &[(-12.5, -17.0), (12.5, -17.0), (12.5, -12.0), (-12.5, -12.0)],
        true,
    );
    shape(pm, &rim, rgb(0xa5, 0xb2, 0xbd), INK, 1.6, ts);
    if let Some(soil) = curve((-8.0, -17.0), (0.0, -22.0), (8.0, -17.0)) {
        fill(pm, &soil, solid(rgb(0x4a, 0x3a, 0x2c)), ts);
    }
    for x in [-6.0, 6.0] {
        dot(pm, x, -6.0, 1.1, INK, ts);
    }
}

/// The more is in it, up to three things, the more sticks out.
fn crate_box(pm: &mut Pixmap, kept: u32, ts: Transform) {
    let note = poly(
        &[(5.0, -18.0), (5.0, -31.0), (14.0, -33.0), (14.0, -18.0)],
        true,
    );
    shape(pm, &note, PAPER, INK, 1.1, ts);
    if kept > 1 {
        let card = poly(
            &[(15.0, -18.0), (18.0, -30.0), (27.0, -27.0), (25.0, -18.0)],
            true,
        );
        shape(pm, &card, rgb(0x72, 0xc7, 0xf5), INK, 1.1, ts);
    }
    if kept > 2 {
        dot(pm, 32.0, -23.0, 6.0, INK, ts);
        dot(pm, 32.0, -23.0, 5.0, PETAL, ts);
    }
    let slat = |top: f32, bottom: f32| {
        let corners = [(0.0, top), (40.0, top), (40.0, bottom), (0.0, bottom)];
        poly(&corners, true)
    };
    shape(pm, &slat(-20.0, 0.0), rgb(0x9a, 0x71, 0x46), INK, 1.6, ts);
    stroke(
        pm,
        &line(1.0, -6.5, 39.0, -6.5),
        rgb(0x5d, 0x42, 0x26),
        1.2,
        ts,
    );
    shape(pm, &slat(-20.0, -13.0), WOOD, INK, 1.6, ts);
}

fn easel(pm: &mut Pixmap, week: &[u32], ts: Transform) {
    for (x0, y0, x1, y1) in [
        (10.0, 0.0, 24.0, -72.0),
        (38.0, 0.0, 24.0, -72.0),
        (24.0, -4.0, 24.0, -60.0),
    ] {
        stroke(pm, &line(x0, y0, x1, y1), WOOD_DARK, 3.4, ts);
    }
    let canvas = poly(
        &[(-6.0, -66.0), (54.0, -66.0), (54.0, -22.0), (-6.0, -22.0)],
        true,
    );
    shape(pm, &canvas, PAPER, INK, 1.8, ts);
    dot(pm, 46.0, -58.0, 4.5, SUN, ts);
    let most = week.iter().copied().max().unwrap_or(0).max(1) as f32;
    for (i, minutes) in week.iter().take(7).enumerate() {
        let x = -2.0 + i as f32 * 7.6;
        // A day without focus still has its place.
        let high = (30.0 * *minutes as f32 / most).max(1.0);
        let bar = [
            (x, -27.0),
            (x + 5.4, -27.0),
            (x + 5.4, -27.0 - high),
            (x, -27.0 - high),
        ];
        fill(pm, &poly(&bar, true), solid(GREEN), ts);
    }
}

/// The desk he sits at in focus, in front of the figure in his own window.
pub fn desk(pm: &mut Pixmap, scale: f32) {
    let ts = figure_ts(scale).pre_translate(15.0, 118.5);
    for x in [7.0, 110.0] {
        stroke(pm, &line(x, -24.0, x, -2.0), INK, 5.6, ts);
        stroke(pm, &line(x, -24.0, x, -2.4), WOOD_DARK, 3.0, ts);
    }
    // The laptop's back, and a cup.
    let lid = poly(
        &[(79.0, -30.0), (107.0, -30.0), (110.0, -45.0), (82.0, -45.0)],
        true,
    );
    shape(pm, &lid, rgb(0x33, 0x40, 0x4d), INK, 1.6, ts);
    dot(pm, 94.5, -37.5, 1.8, rgb(0x72, 0xf5, 0xd6), ts);
    let cup = poly(
        &[(5.0, -30.0), (5.0, -40.0), (14.0, -40.0), (14.0, -30.0)],
        true,
    );
    shape(pm, &cup, rgb(0xe8, 0xee, 0xf1), INK, 1.4, ts);
    let top = poly(
        &[(0.0, -31.0), (117.0, -31.0), (117.0, -23.5), (0.0, -23.5)],
        true,
    );
    shape(pm, &top, WOOD, INK, 1.6, ts);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stands(cubes: usize, plant: u8, kept: u32, painted: bool) -> Stands {
        Stands {
            cubes: (0..cubes).map(|i| i == 4).collect(),
            plant,
            kept,
            painting: match painted {
                true => vec![90, 45, 130, 0, 60, 20, 0],
                false => vec![],
            },
            crew: vec![],
        }
    }

    fn drawn(s: &Stands, scale: f32) -> Pixmap {
        let (w, h) = s.size();
        let mut pm = Pixmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32).unwrap();
        s.draw(&mut pm, 0, scale);
        pm
    }

    const HAND: Hand = Hand {
        paint: skipper_protocol::Paint::Blue,
        mood: Mood::Thinking,
        duty: skipper_protocol::Duty::Research,
    };

    #[test]
    fn everything_fits_its_window() {
        for cubes in 0..=12 {
            for plant in 0..=5 {
                for (kept, painted) in [(0, false), (1, true), (9, true)] {
                    let mut s = stands(cubes, plant, kept, painted);
                    s.crew = vec![HAND; cubes % 6];
                    let pm = drawn(&s, 1.0);
                    let (w, h) = (pm.width(), pm.height());
                    let clear = |x, y| pm.pixel(x, y).unwrap().alpha() == 0;
                    let sides = (0..h).all(|y| clear(0, y) && clear(w - 1, y));
                    assert!(sides && (0..w).all(|x| clear(x, 0)), "{w}x{h} {s:?}");
                }
            }
        }
        // As agreed: about 160 by 60 on a good day.
        let (w, h) = stands(5, 2, 2, false).size();
        assert!(w < 185.0 && h < 62.0, "{w} x {h}");
    }

    #[test]
    fn cubes_stack_up_from_a_full_row() {
        let base = |n| stands(n, 0, 0, false).base();
        assert_eq!(
            [0, 1, 2, 3, 4, 6, 7, 10, 30].map(base),
            [0, 1, 2, 2, 3, 3, 4, 4, 4]
        );
        let high = |n| stands(n, 0, 0, false).size().1;
        assert!(high(2) < high(3) && high(3) == high(5) && high(5) < high(6));
    }

    /// Dev aid: `SKIPPER_PREVIEW=/path.png cargo test corner_sheet -- --ignored`
    #[test]
    #[ignore = "writes a picture"]
    fn corner_sheet() {
        use crate::render::animation::{Expression, Pose};
        use crate::render::robot::{BOX, draw_robot};
        use skipper_protocol::{Duty, Paint};
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let mut sheet = Pixmap::new(720, 1230).unwrap();
        sheet.fill(rgb(0x5b, 0x7f, 0xa6));
        let mut y = 10;
        for (scale, s, face, carry, desk) in [
            (1.0, stands(5, 3, 3, false), Expression::Idle, None, false),
            (
                1.0,
                stands(10, 4, 1, true),
                Expression::Thinking,
                Some(false),
                false,
            ),
            (
                2.0,
                stands(5, 3, 3, false),
                Expression::Pleased,
                Some(true),
                false,
            ),
            (2.0, stands(2, 1, 1, true), Expression::Focus, None, true),
            (
                2.0,
                stands(1, 0, 0, false),
                Expression::Thinking,
                None,
                false,
            ),
        ] {
            let mut s = s;
            let all = [Paint::Blue, Paint::Green, Paint::Red, Paint::Violet];
            let moods = [Mood::Thinking, Mood::Pleased, Mood::Alert, Mood::Thinking];
            let duties = [Duty::Research, Duty::CatchUp, Duty::Fix, Duty::Several];
            let hands = all.into_iter().zip(moods).zip(duties);
            let hands = hands.map(|((paint, mood), duty)| Hand { paint, mood, duty });
            s.crew = hands.collect();
            s.crew.truncate(s.cubes.len().min(4) - 1);
            let corner = drawn(&s, scale);
            let size = BOX.0.max(BOX.1) * scale;
            let mut him = Pixmap::new(size as u32, (BOX.1 * scale) as u32).unwrap();
            let mut pose = Pose {
                expression: face,
                from: face,
                frame: 1,
                ..Pose::rest()
            };
            if !desk {
                pose.turn.body = -18.0;
                pose.turn.head = -18.0;
            }
            pose.carry = carry;
            if carry.is_some() {
                pose.arms = crate::render::arm::carrying();
            }
            draw_robot(&mut him, &pose, scale);
            if desk {
                super::desk(&mut him, scale);
            }
            let base = y + him.height() as i32;
            let paint = tiny_skia::PixmapPaint::default();
            let to = Transform::identity();
            let right = 20 + corner.width() as i32;
            let him_x = right - (32.0 * scale) as i32;
            sheet.draw_pixmap(him_x, y, him.as_ref(), &paint, to, None);
            let top = base - corner.height() as i32;
            sheet.draw_pixmap(20, top, corner.as_ref(), &paint, to, None);
            y = base + 10;
        }
        sheet.save_png(path).unwrap();
    }
}
