//! Where a click lands on Skipper and where it falls through to the window below.
//! Pure: the pose goes in, rectangles in physical window px come out.

use super::geometry::Rect;
use crate::render::animation::{Facing, Pose};
use crate::render::arm::{self, ArmPose};
use crate::render::robot::{BOX, FIGURE, INSET, arm_ts, body_ts, head_ts};
use tiny_skia::{Point, Transform};

/// Head, ears and antenna with room for the bulb's glow and sway, figure coords:
/// (left, top, right, bottom).
const HEAD: (f32, f32, f32, f32) = (8.0, 0.0, 112.0, 88.0);
/// Torso, neck and treads.
const TORSO: (f32, f32, f32, f32) = (26.0, 84.0, 94.0, 114.0);
/// Margin round the arm's joints for the stroke, grabber and the key's rounding, logical px.
const ARM_MARGIN: f32 = 6.0;
/// The arm box moves in steps of this many logical px.
const ARM_STEP: f32 = 4.0;

/// What the shape is built from; see [`input_key`].
pub type InputKey = (i32, i32, i32, [Option<[i32; 4]>; 2], (Facing, bool));

/// The arms that are actually out. Shared by the boxes and the key.
fn arms_out(pose: &Pose) -> [Option<&ArmPose>; 2] {
    pose.arms
        .each_ref()
        .map(|a| a.as_ref().filter(|a| a.out > 0.02))
}

/// Bounding box of the arm's joints, figure coords: (left, top, right, bottom).
fn arm_bounds(a: &ArmPose) -> (f32, f32, f32, f32) {
    let j = arm::joints(a);
    let xs = j.map(|p| p.0);
    let ys = j.map(|p| p.1);
    let lo = |v: [f32; 3]| v.into_iter().fold(f32::MAX, f32::min);
    let hi = |v: [f32; 3]| v.into_iter().fold(f32::MIN, f32::max);
    (lo(xs), lo(ys), hi(xs), hi(ys))
}

/// Rectangles that take clicks, relative to the window. Each arm out gets a box
/// that wraps its joints and follows it. A figure that is crouched, leaning, tilted,
/// turning or lying has moved off the standing boxes, so it takes clicks as a whole.
pub fn hitbox(pose: &Pose, scale: f32) -> Vec<Rect> {
    let bob = (pose.bob - pose.body.hop).round();
    let head = (pose.head.0.round(), pose.head.1.round());
    // Facing mirrors the figure about its middle, boxes and lag with it.
    let flip = pose.body.facing == Facing::Left;
    let place = |b: (f32, f32, f32, f32), dx: f32, dy: f32| {
        if flip {
            figure_rect((FIGURE.0 - b.2, b.1, FIGURE.0 - b.0, b.3), -dx, dy, scale)
        } else {
            figure_rect(b, dx, dy, scale)
        }
    };
    let mut rects: Vec<Rect> = if pose.body.is_upright() {
        vec![place(HEAD, head.0, head.1 + bob), place(TORSO, 0.0, bob)]
    } else {
        // Wherever the renderer's transforms put the figure box and the head box.
        let body = body_ts(&pose.body, Transform::identity());
        let head = head_ts(pose, body);
        vec![
            figure_rect(moved(body, (0.0, 0.0, FIGURE.0, FIGURE.1)), 0.0, bob, scale),
            figure_rect(moved(head, HEAD), 0.0, bob, scale),
        ]
    };
    for a in arms_out(pose).into_iter().flatten() {
        let b = arm_bounds(a);
        let m = ARM_MARGIN;
        let b = (b.0 - m, b.1 - m, b.2 + m, b.3 + m);
        if pose.body.is_upright() {
            rects.push(place(b, 0.0, bob));
        } else {
            let t = arm_ts(pose, body_ts(&pose.body, Transform::identity()));
            rects.push(figure_rect(moved(t, b), 0.0, bob, scale));
        }
    }
    rects
}

/// The shape only needs resending when this changes: rounded bob (hop included),
/// rounded head offset, each arm's joints' box (if it's out) in [`ARM_STEP`] steps,
/// and whether the body is posed and which way it faces.
pub fn input_key(pose: &Pose) -> InputKey {
    let q = |v: f32| (v / ARM_STEP).floor() as i32;
    let arms = arms_out(pose).map(|a| {
        a.map(|a| {
            let b = arm_bounds(a);
            [q(b.0), q(b.1), q(b.2), q(b.3)]
        })
    });
    (
        (pose.bob - pose.body.hop).round() as i32,
        pose.head.0.round() as i32,
        pose.head.1.round() as i32,
        arms,
        (pose.body.facing, !pose.body.is_upright()),
    )
}

/// The bounding box of `b`'s four corners under `t`.
fn moved(t: Transform, b: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let mut pts = [
        Point::from_xy(b.0, b.1),
        Point::from_xy(b.2, b.1),
        Point::from_xy(b.0, b.3),
        Point::from_xy(b.2, b.3),
    ];
    t.map_points(&mut pts);
    let xs = pts.map(|p| p.x);
    let ys = pts.map(|p| p.y);
    let lo = |v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min);
    let hi = |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max);
    (lo(xs), lo(ys), hi(xs), hi(ys))
}

/// A figure-coordinate box moved by (dx, dy), inset into the window and scaled to
/// physical px, rounded outward and cut at the window's top-left edge.
fn figure_rect(b: (f32, f32, f32, f32), dx: f32, dy: f32, scale: f32) -> Rect {
    let x0 = ((b.0 + dx + INSET.0) * scale).floor().max(0.0) as i32;
    let y0 = ((b.1 + dy + INSET.1) * scale).floor().max(0.0) as i32;
    let x1 = ((b.2 + dx + INSET.0) * scale)
        .ceil()
        .clamp(0.0, (BOX.0 * scale).ceil()) as i32;
    let y1 = ((b.3 + dy + INSET.1) * scale)
        .ceil()
        .clamp(0.0, (BOX.1 * scale).ceil()) as i32;
    Rect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::arm::{ArmPose, Side};

    fn inside(rects: &[Rect], x: f32, y: f32) -> bool {
        let (x, y) = (x.round() as i32, y.round() as i32);
        rects
            .iter()
            .any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
    }

    fn wave_out() -> ArmPose {
        ArmPose {
            side: Side::Left,
            out: 1.0,
            shoulder: 60.0,
            elbow: 100.0,
            grip: 0.0,
        }
    }

    #[test]
    fn rest_pose_covers_head_and_torso() {
        for scale in [1.0, 2.0] {
            let r = hitbox(&Pose::rest(), scale);
            assert!(inside(&r, 80.0 * scale, 60.0 * scale), "scale {scale}");
            assert!(!inside(&r, 2.0 * scale, 2.0 * scale), "scale {scale}");
            assert!(!inside(&r, 158.0 * scale, 2.0 * scale), "scale {scale}");
        }
    }

    #[test]
    fn an_arm_out_adds_a_box() {
        let mut pose = Pose::rest();
        pose.arms[0] = Some(wave_out());
        let r = hitbox(&pose, 1.0);
        assert_eq!(r.len(), 3);
        let [_, _, hand] = arm::joints(&wave_out());
        assert!(inside(&r, hand.0 + INSET.0, hand.1 + INSET.1));
        let key = input_key(&pose).3;
        assert!(key[0].is_some() && key[1].is_none());
        assert_eq!(input_key(&Pose::rest()).3, [None, None]);
    }

    #[test]
    fn two_arms_out_add_two_boxes() {
        let right = ArmPose {
            side: Side::Right,
            ..wave_out()
        };
        let mut pose = Pose::rest();
        pose.arms = [Some(wave_out()), Some(right)];
        let r = hitbox(&pose, 1.0);
        assert_eq!(r.len(), 4);
        for a in [wave_out(), right] {
            let [_, _, hand] = arm::joints(&a);
            assert!(
                inside(&r, hand.0 + INSET.0, hand.1 + INSET.1),
                "{:?}",
                a.side
            );
        }
        let key = input_key(&pose).3;
        assert!(key[0].is_some() && key[1].is_some());
        assert_ne!(key[0], key[1]);
        // One arm folding away changes the key.
        let mut one = pose;
        one.arms[1] = None;
        assert_ne!(input_key(&one), input_key(&pose));
    }

    #[test]
    fn bob_moves_the_boxes() {
        let rest = hitbox(&Pose::rest(), 1.0);
        let mut pose = Pose::rest();
        pose.bob = 4.0;
        let bobbed = hitbox(&pose, 1.0);
        assert_eq!(bobbed[1].y, rest[1].y + 4);
        assert_eq!(bobbed[0].y, rest[0].y + 4);
        assert_ne!(input_key(&pose), input_key(&Pose::rest()));
    }

    #[test]
    fn a_posed_body_clicks_wherever_it_is_drawn() {
        use crate::render::animation::{Body, Facing};
        use crate::render::robot::draw_robot;
        let n = Body::NEUTRAL;
        let mut bodies = vec![];
        for v in [-25.0, 25.0] {
            bodies.push(Body { lean: v, ..n });
        }
        for v in [-30.0, 30.0] {
            bodies.push(Body { head_tilt: v, ..n });
            bodies.push(Body {
                head_tilt: v,
                lean: -v.signum() * 25.0,
                ..n
            });
        }
        bodies.push(Body { lie: 1.0, ..n });
        bodies.push(Body { lie: 0.5, ..n });
        bodies.push(Body { spin: 0.25, ..n });
        bodies.push(Body { spin: 0.75, ..n });
        bodies.push(Body { crouch: 1.0, ..n });
        bodies.push(Body {
            lean: 25.0,
            head_tilt: 30.0,
            facing: Facing::Left,
            ..n
        });
        for body in bodies {
            for scale in [1.0, 2.0] {
                let mut pose = Pose::rest();
                pose.body = body;
                pose.arms[0] = Some(wave_out());
                let r = hitbox(&pose, scale);
                let mut pm =
                    tiny_skia::Pixmap::new((160.0 * scale) as u32, (140.0 * scale) as u32).unwrap();
                draw_robot(&mut pm, &pose, scale);
                for y in 0..pm.height() {
                    for x in 0..pm.width() {
                        // Solid pixels only: the shadow and glow are faint.
                        if pm.pixel(x, y).unwrap().alpha() > 100 {
                            assert!(
                                inside(&r, x as f32, y as f32),
                                "{body:?} scale {scale}: pixel ({x},{y}) not clickable"
                            );
                        }
                    }
                }
            }
        }
        let mut pose = Pose::rest();
        pose.body.lie = 1.0;
        assert_ne!(input_key(&pose), input_key(&Pose::rest()));
        // Sub-step lean is still upright: the usual head and torso boxes.
        let mut pose = Pose::rest();
        pose.body.lean = 0.2;
        assert_eq!(hitbox(&pose, 1.0).len(), 2);
        assert_eq!(input_key(&pose), input_key(&Pose::rest()));
        // Facing only mirrors the boxes; the head lag swings the other way.
        let mut right = Pose::rest();
        right.head.0 = 6.0;
        let mut left = right;
        left.body.facing = Facing::Left;
        let (r, l) = (hitbox(&right, 1.0), hitbox(&left, 1.0));
        assert_eq!(l[0].x, 160 - (r[0].x + r[0].w));
        assert_eq!(l[0].w, r[0].w);
        assert_ne!(input_key(&left), input_key(&right));
    }

    #[test]
    fn a_retracted_arm_adds_no_box() {
        let mut pose = Pose::rest();
        pose.arms[0] = Some(ArmPose {
            out: 0.01,
            ..wave_out()
        });
        assert_eq!(hitbox(&pose, 1.0).len(), 2);
        assert_eq!(input_key(&pose), input_key(&Pose::rest()));
    }

    #[test]
    fn every_joint_is_covered_across_every_move() {
        use crate::render::arm::{Move, pose_at};
        for m in Move::ALL {
            for side in [Side::Left, Side::Right] {
                for quarter in 0..4 {
                    let at = m.length() * quarter / 4;
                    let mut pose = Pose::rest();
                    pose.arms[side.index()] = pose_at(m, side, at);
                    let Some(a) = pose.arms[side.index()] else {
                        continue;
                    };
                    if a.out <= 0.02 {
                        continue;
                    }
                    let rects = hitbox(&pose, 1.0);
                    for (x, y) in arm::joints(&a) {
                        assert!(
                            inside(&rects, x + INSET.0, y + INSET.1),
                            "{m:?} {side:?} {at:?}"
                        );
                    }
                }
            }
        }
        let hit = pose_at(Move::Press, Side::Left, arm::PRESS_HIT).unwrap();
        let mut pose = Pose::rest();
        pose.arms[0] = Some(hit);
        let rects = hitbox(&pose, 2.0);
        let [_, _, hand] = arm::joints(&hit);
        assert!(inside(
            &rects,
            (hand.0 + INSET.0) * 2.0,
            (hand.1 + INSET.1) * 2.0
        ));
    }
}
