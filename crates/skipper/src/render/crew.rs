//! The crew beside his corner: his own drawing at half his size, in another paint.

use std::cell::RefCell;
use std::rc::Rc;

use skipper_protocol::{Hand, Paint};
use tiny_skia::{ColorU8, Pixmap};

use super::animation::{Expression, Pose, Turn};
use super::robot::{BOX, RobotRenderer};

pub const SIZE: f32 = 0.5;

/// Hue from 0 to 1, and how much of his own yellow's strength and light it keeps.
fn coat(paint: Paint) -> (f32, f32, f32) {
    match paint {
        Paint::Blue => (0.575, 0.95, 1.0),
        Paint::Green => (0.40, 0.80, 0.86),
        Paint::Red => (0.015, 0.95, 1.0),
        Paint::Violet => (0.74, 0.70, 0.95),
        Paint::Orange => (0.055, 1.15, 1.08),
        Paint::Silver => (0.57, 0.12, 1.0),
    }
}

/// His yellow and its shade become `paint`. Bolts, rust and steel stay as they are.
pub fn repaint(pm: &mut Pixmap, paint: Paint) {
    for pixel in pm.pixels_mut() {
        *pixel = repainted(pixel.demultiply(), paint).premultiply();
    }
}

/// `c` in `paint`, if it's his yellow or its shade.
pub fn repainted(c: ColorU8, paint: Paint) -> ColorU8 {
    let (hue, strength, light) = coat(paint);
    let (h, s, v) = hsv(c);
    if (0.085..0.135).contains(&h) && (0.42..0.86).contains(&s) && v > 0.3 {
        let [r, g, b] = rgb(hue, (s * strength).min(1.0), (v * light).min(1.0));
        return ColorU8::from_rgba(r, g, b, c.alpha());
    }
    c
}

fn hsv(c: ColorU8) -> (f32, f32, f32) {
    let [r, g, b] = [c.red(), c.green(), c.blue()].map(|x| f32::from(x) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let range = most - least;
    if range == 0.0 {
        return (0.0, 0.0, most);
    }
    let h = if most == r {
        (g - b) / range
    } else if most == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    ((h / 6.0).rem_euclid(1.0), range / most, most)
}

fn rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + h * 6.0) % 6.0;
        let c = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
        (c * 255.0).round() as u8
    })
}

/// Turned toward the cubes and Skipper, who are to their right, degrees.
const TOWARD_HIM: f32 = 24.0;

/// What one of them looks like: paint, face, reels and scale.
type Look = (Paint, Expression, u8, f32);

/// One of them, on a picture of their own. `reel`: how far the tape reels have turned, 0 to 3.
/// Each picture is drawn once and kept: there are few, and their reels turn all day.
pub fn drawn(hand: Hand, face: Expression, reel: u8, scale: f32) -> Rc<Pixmap> {
    thread_local!(static KEPT: RefCell<Vec<(Look, Rc<Pixmap>)>> = RefCell::default());
    let look = (hand.paint, face, reel, scale);
    KEPT.with_borrow_mut(|kept| {
        // Another screen, another size: the old ones are no use.
        kept.retain(|(l, _)| l.3 == scale);
        if let Some((_, pm)) = kept.iter().find(|(l, _)| *l == look) {
            return pm.clone();
        }
        let pm = Rc::new(draw(look));
        kept.push((look, pm.clone()));
        pm
    })
}

fn draw((paint, face, reel, scale): Look) -> Pixmap {
    let scale = scale * SIZE;
    let side = |logical: f32| (logical * scale).ceil().max(1.0) as u32;
    let mut pm = Pixmap::new(side(BOX.0), side(BOX.1)).expect("size is never zero");
    let pose = Pose {
        expression: face,
        from: face,
        frame: reel,
        turn: Turn {
            body: TOWARD_HIM,
            head: TOWARD_HIM,
            ..Turn::default()
        },
        ..Pose::rest()
    };
    RobotRenderer::painted(scale, Some(paint)).render(&mut pm, &pose);
    pm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::figure::Figure;
    use crate::render::robot::Antenna;
    use skipper_protocol::Mood;

    const ALL: [(Paint, &str); 6] = [
        (Paint::Blue, "blue"),
        (Paint::Green, "green"),
        (Paint::Red, "red"),
        (Paint::Violet, "violet"),
        (Paint::Orange, "orange"),
        (Paint::Silver, "silver"),
    ];

    #[test]
    fn colours_survive_the_way_there_and_back() {
        for c in [[217, 165, 49], [10, 200, 90], [0, 0, 0], [255, 255, 255]] {
            let (h, s, v) = hsv(ColorU8::from_rgba(c[0], c[1], c[2], 255));
            assert_eq!(rgb(h, s, v), c);
        }
    }

    #[test]
    fn only_the_paint_changes() {
        let draw = |paint| {
            let mood = Mood::Thinking;
            drawn(Hand { paint, mood }, Expression::Thinking, 0, 4.0)
        };
        let (blue, red) = (draw(Paint::Blue), draw(Paint::Red));
        let at = |pm: &Pixmap, x, y| pm.pixel(x, y).unwrap().demultiply();
        // The top of his head, and the middle of his screen.
        let (head, screen) = ((160, 100), (160, 130));
        let (b, r) = (at(&blue, head.0, head.1), at(&red, head.0, head.1));
        assert!(b.blue() > b.red() && r.red() > r.blue(), "{b:?} {r:?}");
        assert_eq!(at(&blue, screen.0, screen.1), at(&red, screen.0, screen.1));
        // His lamp is in his paint too, but for a mood of its own.
        let blue = Figure::new(1.0, Some(Paint::Blue));
        let lamp = |expression| {
            let pose = Pose {
                expression,
                from: expression,
                ..Pose::rest()
            };
            blue.antenna(&pose).bulb
        };
        assert!(lamp(Expression::Idle).blue() > lamp(Expression::Idle).red());
        assert_eq!(
            lamp(Expression::Annoyed),
            Antenna::now(&Pose {
                expression: Expression::Annoyed,
                from: Expression::Annoyed,
                ..Pose::rest()
            })
            .bulb
        );
    }

    /// The panel's pictures: `SKIPPER_PREVIEW=/folder cargo test crew_pictures -- --ignored`
    #[test]
    #[ignore = "writes pictures"]
    fn crew_pictures() {
        let folder = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        for (paint, name) in ALL {
            let mood = Mood::Idle;
            let pm = drawn(Hand { paint, mood }, Expression::Idle, 0, 4.0);
            pm.save_png(format!("{folder}/{name}.png")).unwrap();
        }
        let mut pm = Pixmap::new(640, 560).unwrap();
        let mut pose = Pose::rest();
        (pose.turn.body, pose.turn.head) = (18.0, 18.0);
        RobotRenderer::new(4.0).render(&mut pm, &pose);
        pm.save_png(format!("{folder}/skipper.png")).unwrap();
    }
}
