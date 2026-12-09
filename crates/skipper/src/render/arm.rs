//! Skipper's arm: a jointed arm with a grabber that slides out of a port on his
//! torso for a task and folds back. Pure: moves are keyframes over time.
//!
//! Angles are given for the left (screen-left) arm and mirrored for the right:
//! `shoulder` is degrees from pointing straight down, turning outward then up;
//! the forearm points `shoulder + elbow` degrees the same way. Negative angles
//! swing the other way, toward the torso.

use std::time::Duration;

use tiny_skia::{Color, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

use super::paint::{AMBER, OUTLINE, STEEL_DARK, STEEL_LIGHT, fill, solid, stroke};
use super::robot::INSET;

/// Where each arm comes out of the torso, logical px.
pub(crate) const PORT_LEFT: (f32, f32) = (28.0, 96.0);
/// Mirror line: the robot box is 120 wide.
const WIDTH: f32 = 120.0;
const UPPER: f32 = 16.0;
const FOREARM: f32 = 14.0;

/// Which arm: the one on the screen-left or screen-right of him.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// Both sides, left first: the order of per-side arrays.
    pub const BOTH: [Side; 2] = [Side::Left, Side::Right];

    /// This side's place in a per-side array.
    pub const fn index(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
        }
    }
}

/// What the arm does. Each move slides out, does its thing and folds back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Move {
    /// Two or three quick pokes outward: a nudge.
    Tap,
    /// Reach up and out and close the grip on something (a close button).
    Press,
    /// Forearm up, three swings.
    Wave,
    /// Arm out toward something, held.
    Point,
    /// Hand to the side of the head, held.
    Salute,
    // The moves below are played by the activity engine (later tasks).
    /// Forearm up, grip closed, as if holding something.
    #[allow(dead_code)]
    Hold,
    /// Forearm sweeps back and forth, wiping something away.
    #[allow(dead_code)]
    Wipe,
    /// Hand up beside the head, a small wiggle.
    #[allow(dead_code)]
    Scratch,
    /// Hand rests on the torso's side.
    #[allow(dead_code)]
    HandsOnHips,
    /// Hand over the face screen.
    #[allow(dead_code)]
    CoverFace,
    /// Two quick inward jabs to the chest grille.
    #[allow(dead_code)]
    Thump,
    /// Straight up.
    #[allow(dead_code)]
    Stretch,
    /// Hand across the torso front, back and forth.
    #[allow(dead_code)]
    Rub,
}

/// How the arm sits at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmPose {
    pub side: Side,
    /// 0 = tucked in the port, 1 = fully out.
    pub out: f32,
    pub shoulder: f32,
    pub elbow: f32,
    /// 0 = open, 1 = closed.
    pub grip: f32,
}

/// One keyframe: (ms from the start, out, shoulder°, elbow°, grip).
type Key = (u32, f32, f32, f32, f32);

/// When the press closes its grip on the target.
pub const PRESS_HIT: Duration = Duration::from_millis(300);

const TAP: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (120, 1.0, 30.0, 100.0, 0.3),
    (200, 1.0, 40.0, 70.0, 0.3),
    (280, 1.0, 30.0, 100.0, 0.3),
    (360, 1.0, 40.0, 70.0, 0.3),
    (440, 1.0, 30.0, 100.0, 0.3),
    (520, 1.0, 40.0, 70.0, 0.3),
    (600, 1.0, 30.0, 100.0, 0.0),
    (700, 0.0, 0.0, 0.0, 0.0),
];

const PRESS: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (120, 1.0, 40.0, 90.0, 0.0),
    // Folded on the way up, so the hand doesn't swing wide.
    (180, 1.0, 90.0, 70.0, 0.0),
    (240, 1.0, 140.0, 10.0, 0.0),
    (PRESS_HIT.as_millis() as u32, 1.0, 140.0, 10.0, 1.0),
    (420, 1.0, 140.0, 10.0, 1.0),
    (470, 1.0, 90.0, 70.0, 0.0),
    (530, 1.0, 40.0, 90.0, 0.0),
    (600, 0.0, 0.0, 0.0, 0.0),
];

const WAVE: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (150, 1.0, 60.0, 100.0, 0.0),
    (270, 1.0, 60.0, 80.0, 0.0),
    (390, 1.0, 60.0, 120.0, 0.0),
    (510, 1.0, 60.0, 80.0, 0.0),
    (630, 1.0, 60.0, 120.0, 0.0),
    (750, 1.0, 60.0, 100.0, 0.0),
    (900, 0.0, 0.0, 0.0, 0.0),
];

const POINT: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (150, 1.0, 45.0, 80.0, 1.0),
    (650, 1.0, 45.0, 80.0, 1.0),
    (800, 0.0, 0.0, 0.0, 0.0),
];

const SALUTE: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (150, 1.0, 120.0, 30.0, 0.0),
    (260, 1.0, 150.0, 20.0, 0.0),
    (600, 1.0, 150.0, 20.0, 0.0),
    (800, 0.0, 0.0, 0.0, 0.0),
];

const HOLD: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (200, 1.0, 25.0, 110.0, 1.0),
    (1300, 1.0, 25.0, 110.0, 1.0),
    (1500, 0.0, 0.0, 0.0, 0.0),
];

/// The forearm swings 25 degrees either side of 40.
const WIPE: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (150, 1.0, 150.0, 40.0, 0.0),
    (270, 1.0, 150.0, 65.0, 0.0),
    (390, 1.0, 150.0, 15.0, 0.0),
    (510, 1.0, 150.0, 65.0, 0.0),
    (630, 1.0, 150.0, 15.0, 0.0),
    (750, 1.0, 150.0, 40.0, 0.0),
    (900, 0.0, 0.0, 0.0, 0.0),
];

const SCRATCH: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (200, 1.0, 140.0, 45.0, 0.0),
    (320, 1.0, 140.0, 57.0, 0.0),
    (440, 1.0, 140.0, 33.0, 0.0),
    (560, 1.0, 140.0, 57.0, 0.0),
    (680, 1.0, 140.0, 33.0, 0.0),
    (800, 1.0, 140.0, 45.0, 0.0),
    (1100, 0.0, 0.0, 0.0, 0.0),
];

/// The elbow bends back so the hand lands on the torso side.
const HANDS_ON_HIPS: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (200, 1.0, 45.0, -105.0, 0.0),
    (1000, 1.0, 45.0, -105.0, 0.0),
    (1200, 0.0, 0.0, 0.0, 0.0),
];

const COVER_FACE: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (250, 1.0, 175.0, 75.0, 0.0),
    (750, 1.0, 175.0, 75.0, 0.0),
    (1000, 0.0, 0.0, 0.0, 0.0),
];

const THUMP: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (60, 1.0, -40.0, -50.0, 0.5),
    (130, 1.0, -80.0, -10.0, 0.5),
    (190, 1.0, -40.0, -50.0, 0.5),
    (250, 1.0, -80.0, -10.0, 0.5),
    (330, 1.0, -40.0, -50.0, 0.5),
    (500, 0.0, 0.0, 0.0, 0.0),
];

const STRETCH: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (250, 1.0, 175.0, 0.0, 0.0),
    (650, 1.0, 175.0, 0.0, 0.0),
    (900, 0.0, 0.0, 0.0, 0.0),
];

const RUB: &[Key] = &[
    (0, 0.0, 0.0, 0.0, 0.0),
    (150, 1.0, -85.0, 0.0, 0.0),
    (300, 1.0, -30.0, -60.0, 0.0),
    (450, 1.0, -85.0, 0.0, 0.0),
    (600, 1.0, -30.0, -60.0, 0.0),
    (750, 1.0, -85.0, 0.0, 0.0),
    (1000, 0.0, 0.0, 0.0, 0.0),
];

impl Move {
    /// The move called `name` in snake_case (as written in activity scripts).
    #[allow(dead_code)]
    pub fn from_name(name: &str) -> Option<Move> {
        Some(match name {
            "tap" => Move::Tap,
            "press" => Move::Press,
            "wave" => Move::Wave,
            "point" => Move::Point,
            "salute" => Move::Salute,
            "hold" => Move::Hold,
            "wipe" => Move::Wipe,
            "scratch" => Move::Scratch,
            "hands_on_hips" => Move::HandsOnHips,
            "cover_face" => Move::CoverFace,
            "thump" => Move::Thump,
            "stretch" => Move::Stretch,
            "rub" => Move::Rub,
            _ => return None,
        })
    }

    /// Every move, for tests and previews.
    #[cfg(test)]
    pub const ALL: [Move; 13] = [
        Move::Tap,
        Move::Press,
        Move::Wave,
        Move::Point,
        Move::Salute,
        Move::Hold,
        Move::Wipe,
        Move::Scratch,
        Move::HandsOnHips,
        Move::CoverFace,
        Move::Thump,
        Move::Stretch,
        Move::Rub,
    ];

    const fn keys(self) -> &'static [Key] {
        match self {
            Move::Tap => TAP,
            Move::Press => PRESS,
            Move::Wave => WAVE,
            Move::Point => POINT,
            Move::Salute => SALUTE,
            Move::Hold => HOLD,
            Move::Wipe => WIPE,
            Move::Scratch => SCRATCH,
            Move::HandsOnHips => HANDS_ON_HIPS,
            Move::CoverFace => COVER_FACE,
            Move::Thump => THUMP,
            Move::Stretch => STRETCH,
            Move::Rub => RUB,
        }
    }

    pub const fn length(self) -> Duration {
        let keys = self.keys();
        Duration::from_millis(keys[keys.len() - 1].0 as u64)
    }
}

/// Slow, fast, slow.
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// The arm `elapsed` into `m`; `None` once the move is over.
pub fn pose_at(m: Move, side: Side, elapsed: Duration) -> Option<ArmPose> {
    let ms = elapsed.as_secs_f32() * 1000.0;
    let keys = m.keys();
    let i = keys.windows(2).position(|w| ms < w[1].0 as f32)?;
    let (a, b) = (keys[i], keys[i + 1]);
    let t = smooth(((ms - a.0 as f32) / (b.0 - a.0) as f32).clamp(0.0, 1.0));
    let mix = |x: f32, y: f32| x + (y - x) * t;
    Some(ArmPose {
        side,
        out: mix(a.1, b.1),
        shoulder: mix(a.2, b.2),
        elbow: mix(a.3, b.3),
        grip: mix(a.4, b.4),
    })
}

/// Port, elbow and hand, logical robot coordinates.
pub fn joints(p: &ArmPose) -> [(f32, f32); 3] {
    // A unit step `deg` from straight down, turning outward (left) then up.
    let step = |deg: f32, len: f32| {
        let r = deg.to_radians();
        (-r.sin() * len * p.out, r.cos() * len * p.out)
    };
    let (u, f) = (step(p.shoulder, UPPER), step(p.shoulder + p.elbow, FOREARM));
    let port = PORT_LEFT;
    let elbow = (port.0 + u.0, port.1 + u.1);
    let hand = (elbow.0 + f.0, elbow.1 + f.1);
    let flip = |(x, y): (f32, f32)| match p.side {
        Side::Left => (x, y),
        Side::Right => (WIDTH - x, y),
    };
    [flip(port), flip(elbow), flip(hand)]
}

/// Arm stroke widths: dark outline under a steel core.
const ARM_OUTLINE: f32 = 5.0;
const ARM_CORE: f32 = 3.0;
const ELBOW_R: f32 = 2.5;
const FINGER: f32 = 4.5;

/// Draw the arm. Nothing when it's tucked in.
pub fn draw_arm(pm: &mut Pixmap, p: &ArmPose, ts: Transform) {
    if p.out < 0.02 {
        return;
    }
    let [port, elbow, hand] = joints(p);
    let mut pb = PathBuilder::new();
    pb.move_to(port.0, port.1);
    pb.line_to(elbow.0, elbow.1);
    pb.line_to(hand.0, hand.1);
    let Some(limb) = pb.finish() else {
        return;
    };
    thick(pm, &limb, OUTLINE, ARM_OUTLINE, ts);
    thick(pm, &limb, STEEL_DARK, ARM_CORE, ts);
    // Grabber: two fingers along the forearm, spread wider the looser the grip.
    let (dx, dy) = (hand.0 - elbow.0, hand.1 - elbow.1);
    let along = dy.atan2(dx);
    let spread = (15.0 + 25.0 * (1.0 - p.grip.clamp(0.0, 1.0))).to_radians();
    let reach = FINGER * p.out;
    let mut pb = PathBuilder::new();
    for a in [along - spread, along + spread] {
        pb.move_to(hand.0, hand.1);
        pb.line_to(hand.0 + reach * a.cos(), hand.1 + reach * a.sin());
    }
    if let Some(fingers) = pb.finish() {
        thick(pm, &fingers, OUTLINE, 3.2, ts);
        thick(pm, &fingers, STEEL_LIGHT, 1.4, ts);
    }
    for (at, r, color) in [(hand, 2.2, STEEL_LIGHT), (elbow, ELBOW_R, AMBER)] {
        if let Some(c) = PathBuilder::from_circle(at.0, at.1, r) {
            fill(pm, &c, solid(color), ts);
            stroke(pm, &c, OUTLINE, 1.2, ts);
        }
    }
}

/// A round-capped, round-jointed stroke.
fn thick(pm: &mut Pixmap, path: &Path, color: Color, width: f32, ts: Transform) {
    let paint = Paint {
        shader: solid(color),
        anti_alias: true,
        ..Paint::default()
    };
    let s = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pm.stroke_path(path, &paint, &s, ts, None);
}

/// Where the left hand reaches at the far end of a tap's poke.
pub fn tap_point() -> (f32, f32) {
    let p = pose_at(Move::Tap, Side::Left, Duration::from_millis(200)).expect("inside the tap");
    let (x, y) = joints(&p)[2];
    (x + INSET.0, y + INSET.1)
}

/// Where the right hand closes its grip in a press.
pub fn press_hit_point() -> (f32, f32) {
    let p = pose_at(Move::Press, Side::Right, PRESS_HIT).expect("the hit is inside the press");
    let (x, y) = joints(&p)[2];
    (x + INSET.0, y + INSET.1)
}

#[cfg(test)]
mod tests {

    /// `BatteryLow` -> `battery_low`.
    fn snake(debug: String) -> String {
        let mut out = String::new();
        for (i, c) in debug.chars().enumerate() {
            if c.is_uppercase() && i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        }
        out
    }

    #[test]
    fn move_round_trips_through_its_snake_case_name() {
        for v in Move::ALL {
            assert_eq!(Move::from_name(&snake(format!("{v:?}"))), Some(v));
        }
        assert_eq!(Move::from_name("nonsense"), None);
    }
    use super::*;
    use std::time::Duration;

    const ALL: [Move; 13] = Move::ALL;

    fn samples(m: Move) -> impl Iterator<Item = Duration> {
        (0..=m.length().as_millis() as u64)
            .step_by(10)
            .map(Duration::from_millis)
    }

    #[test]
    fn every_move_starts_and_ends_tucked_in() {
        for m in ALL {
            assert_eq!(
                pose_at(m, Side::Left, Duration::ZERO).unwrap().out,
                0.0,
                "{m:?}"
            );
            let last = pose_at(m, Side::Left, m.length() - Duration::from_millis(1)).unwrap();
            assert!(last.out < 0.05, "{m:?}: {}", last.out);
            assert!(pose_at(m, Side::Left, m.length()).is_none(), "{m:?}");
        }
    }

    #[test]
    fn every_move_starts_and_ends_tucked() {
        for m in ALL {
            let keys = m.keys();
            assert_eq!(keys[0].0, 0, "{m:?}");
            assert_eq!(keys[0].1, 0.0, "{m:?}");
            assert_eq!(keys[keys.len() - 1].1, 0.0, "{m:?}");
        }
    }

    #[test]
    fn new_moves_run_for_their_lengths() {
        for (m, ms) in [
            (Move::Hold, 1500),
            (Move::Wipe, 900),
            (Move::Scratch, 1100),
            (Move::HandsOnHips, 1200),
            (Move::CoverFace, 1000),
            (Move::Thump, 500),
            (Move::Stretch, 900),
            (Move::Rub, 1000),
        ] {
            assert_eq!(m.length(), Duration::from_millis(ms), "{m:?}");
        }
    }

    #[test]
    fn stays_inside_the_robot_box() {
        for m in ALL {
            for side in [Side::Left, Side::Right] {
                for t in samples(m) {
                    let p = pose_at(m, side, t)
                        .unwrap_or_else(|| pose_at(m, side, t - Duration::from_millis(1)).unwrap());
                    for (x, y) in joints(&p) {
                        assert!(
                            (0.0..=120.0).contains(&x) && (0.0..=120.0).contains(&y),
                            "{m:?} {side:?} {t:?}: {x},{y}"
                        );
                    }
                    // Room for the fingers past the hand.
                    let (x, y) = joints(&p)[2];
                    assert!(
                        (4.0..=116.0).contains(&x) && (4.0..=116.0).contains(&y),
                        "{m:?} {side:?} {t:?} hand: {x},{y}"
                    );
                }
            }
        }
    }

    #[test]
    fn tap_point_is_inside_the_bigger_box() {
        let p = pose_at(Move::Tap, Side::Left, Duration::from_millis(200)).unwrap();
        let old = joints(&p)[2];
        let new = tap_point();
        assert!((new.0 - (old.0 + INSET.0)).abs() < 0.01, "{new:?} {old:?}");
        assert!((new.1 - (old.1 + INSET.1)).abs() < 0.01, "{new:?} {old:?}");
    }

    #[test]
    fn right_is_the_mirror_of_left() {
        for m in ALL {
            for t in samples(m).take_while(|t| *t < m.length()) {
                let l = joints(&pose_at(m, Side::Left, t).unwrap());
                let r = joints(&pose_at(m, Side::Right, t).unwrap());
                for (a, b) in l.iter().zip(r.iter()) {
                    assert!(
                        (a.0 - (120.0 - b.0)).abs() < 0.01 && (a.1 - b.1).abs() < 0.01,
                        "{m:?} {t:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn press_grips_at_the_hit_and_not_before() {
        let at = |ms| {
            pose_at(
                Move::Press,
                Side::Right,
                PRESS_HIT + Duration::from_millis(ms),
            )
            .unwrap()
            .grip
        };
        assert!(at(0) > 0.95);
        let before = PRESS_HIT - Duration::from_millis(100);
        assert!(pose_at(Move::Press, Side::Right, before).unwrap().grip < 0.5);
        assert!(PRESS_HIT < Move::Press.length());
        let (x, y) = press_hit_point();
        assert!(
            x - INSET.0 > 92.0 && y - INSET.1 < 80.0,
            "reaches up and out: {x},{y}"
        );
    }

    #[test]
    fn salute_brings_the_hand_beside_the_head() {
        let mid = Move::Salute.length() / 2;
        let hand = joints(&pose_at(Move::Salute, Side::Left, mid).unwrap())[2];
        assert!(hand.1 < 75.0, "{hand:?}");
        // At the edge of the head (which starts near x 17), not over the screen.
        assert!(hand.0 < 20.0, "{hand:?}");
    }
}
