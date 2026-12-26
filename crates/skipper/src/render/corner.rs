//! What stands beside him, and where: the crew at work, Sunday's painting, the plant, the crate and cubes.

use std::cell::RefCell;
use std::rc::Rc;

use skipper_protocol::{Hand, Mood};
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

use super::crew;
use super::props::{Scene, paint_week};
use super::robot::{FIGURE, INSET};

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
        let (paint, ts) = (PixmapPaint::default(), Transform::identity());
        let mut x = 0.0;
        for hand in self.crew() {
            let picture = crew::drawn(*hand, beat, scale);
            let left = ((x - INSET.0 * crew::SIZE) * scale).round() as i32;
            let top = ((floor - HAND_FEET) * scale).round() as i32;
            pm.draw_pixmap(left, top, (*picture).as_ref(), &paint, ts, None);
            x += HAND_W + GAP;
        }
        let still = Stands {
            crew: vec![],
            ..self.clone()
        };
        let picture = still.kept_still(scale);
        let top = pm.height() as i32 - picture.height() as i32;
        let left = (x * scale).round() as i32;
        pm.draw_pixmap(left, top, (*picture).as_ref(), &paint, ts, None);
    }

    /// All but the crew. Drawn once and kept, as they look about all day beside it.
    fn kept_still(self, scale: f32) -> Rc<Pixmap> {
        thread_local!(static KEPT: RefCell<Option<(Stands, f32, Rc<Pixmap>)>> =
            const { RefCell::new(None) });
        KEPT.with_borrow_mut(|kept| match kept {
            Some((stands, at, picture)) if *at == scale && *stands == self => picture.clone(),
            _ => {
                let picture = Rc::new(self.draw_still(scale));
                *kept = Some((self, scale, picture.clone()));
                picture
            }
        })
    }

    fn draw_still(&self, scale: f32) -> Pixmap {
        let (w, h) = self.size();
        let px = |v: f32| ((v * scale).ceil() as u32).max(1);
        let mut pm = Pixmap::new(px(w), px(h)).expect("never zero");
        let mut scene = Scene::new(pm.width(), pm.height(), scale);
        let floor = h - UNDER;
        let mut x = 0.0;
        // Each stands in the middle of its room.
        let mut next = |wide: f32| {
            x += wide + GAP;
            (x - GAP - wide / 2.0, floor)
        };
        if !self.painting.is_empty() {
            let week = |pm: &mut Pixmap, ts| paint_week(pm, &self.painting, ts);
            scene.easel(week, next(EASEL_W));
        }
        scene.plant(self.plant(), 0.0, next(PLANT_W));
        if self.kept > 0 {
            scene.crate_box(self.kept, next(CRATE_W));
        }
        if let base @ 1.. = self.base() {
            let foot = next(base as f32 * CUBE_W + 2.0);
            scene.cubes(self.cubes(), base, (CUBE_W, CUBE_UP), foot);
        }
        scene.onto(&mut pm);
        pm
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::paint::rgb;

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
    fn each_thing_shows_at_the_smallest_size() {
        let (plain, mut other) = (stands(5, 2, 1, true), vec![]);
        for plant in [0, 1, 3, 4] {
            other.push(Stands {
                plant,
                ..plain.clone()
            });
        }
        for kept in [0, 2, 3] {
            other.push(Stands {
                kept,
                ..plain.clone()
            });
        }
        other.push(stands(5, 2, 1, false));
        other.push(stands(6, 2, 1, true));
        // Another task was the main one, and another day the busiest.
        let mut s = plain.clone();
        s.cubes.reverse();
        other.push(s);
        let mut s = plain.clone();
        s.painting.reverse();
        other.push(s);
        for (i, s) in other.iter().enumerate() {
            assert!(drawn(s, 1.0) != drawn(&plain, 1.0), "{i}");
        }
        // The same again, after others: what is kept is never the wrong one.
        assert!(drawn(&plain, 1.0) == drawn(&plain, 1.0));
        assert!(drawn(&plain, 2.0) == plain.draw_still(2.0));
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
        let mut sheet = Pixmap::new(1040, 1230).unwrap();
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
                stands(5, 4, 3, false),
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
                crate::render::props::desk(&mut him, scale);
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
