//! Where a click lands on Skipper and where it falls through to the window below.
//! Pure: the pose goes in, rectangles in physical window px come out.

use super::geometry::Rect;
use crate::render::animation::Pose;
use crate::render::figure::Stance;
use crate::render::robot::{BOX, INSET};

/// The boxes grow outward to a grid of this many logical px, so they are not resent for
/// every little move.
const STEP: f32 = 2.0;

/// Rectangles that take clicks, relative to the window: one round each part of him, where
/// it shows for this pose. An arm or a cube in his hands has its own.
pub fn hitbox(pose: &Pose, scale: f32) -> Vec<Rect> {
    let lift = pose.bob - pose.body.hop;
    let out = |lo: f32, hi: f32, most: f32| {
        let lo = (lo / STEP).floor() * STEP * scale;
        let hi = (hi / STEP).ceil() * STEP * scale;
        let within = |v: f32| v.clamp(0.0, (most * scale).ceil());
        (within(lo.floor()) as i32, within(hi.ceil()) as i32)
    };
    Stance::of(pose)
        .boxes(pose)
        .into_iter()
        .map(|(left, top, right, bottom)| {
            let (x0, x1) = out(left + INSET.0, right + INSET.0, BOX.0);
            let (y0, y1) = out(top + lift + INSET.1, bottom + lift + INSET.1, BOX.1);
            Rect::new(x0, y0, x1 - x0, y1 - y0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::animation::{Body, Facing, Turn};
    use crate::render::arm::{self, ArmPose, Move, Side, pose_at};
    use crate::render::robot::draw_robot;

    fn inside(rects: &[Rect], x: f32, y: f32) -> bool {
        let (x, y) = (x.round() as i32, y.round() as i32);
        rects
            .iter()
            .any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
    }

    fn wave_out(side: Side) -> ArmPose {
        ArmPose {
            side,
            out: 1.0,
            shoulder: 60.0,
            elbow: 100.0,
            grip: 0.0,
        }
    }

    fn turned(body: f32, head: f32) -> Turn {
        Turn {
            body,
            head,
            ..Turn::default()
        }
    }

    #[test]
    fn at_rest_he_takes_clicks_and_what_is_beside_him_does_not() {
        for scale in [1.0, 2.0] {
            for turn in [turned(0.0, 0.0), turned(18.0, 18.0), turned(-60.0, -60.0)] {
                let pose = Pose {
                    turn,
                    ..Pose::rest()
                };
                let r = hitbox(&pose, scale);
                let hit = |x: f32, y: f32| inside(&r, x * scale, y * scale);
                assert!(hit(80.0, 70.0) && hit(80.0, 122.0), "{turn:?}");
                // The window's corners, and either side of the antenna.
                for (x, y) in [(2.0, 2.0), (158.0, 2.0), (2.0, 138.0), (50.0, 32.0)] {
                    assert!(!hit(x, y), "{turn:?} ({x},{y})");
                }
                assert!(!hit(112.0, 32.0), "{turn:?}");
            }
        }
    }

    #[test]
    fn each_arm_out_adds_a_box() {
        let mut pose = Pose::rest();
        let none = hitbox(&pose, 1.0).len();
        for (i, side) in Side::BOTH.into_iter().enumerate() {
            pose.arms[i] = Some(wave_out(side));
            let r = hitbox(&pose, 1.0);
            assert_eq!(r.len(), none + i + 1);
            let hand = Stance::of(&pose).joints(&wave_out(side))[2];
            assert!(inside(&r, hand.0 + INSET.0, hand.1 + INSET.1), "{side:?}");
        }
        pose.arms = [
            Some(ArmPose {
                out: 0.01,
                ..wave_out(Side::Left)
            }),
            None,
        ];
        assert_eq!(hitbox(&pose, 1.0), hitbox(&Pose::rest(), 1.0));
    }

    #[test]
    fn small_moves_change_nothing_and_a_bob_moves_it_all() {
        let rest = hitbox(&Pose::rest(), 1.0);
        let at = |bob| {
            hitbox(
                &Pose {
                    bob,
                    ..Pose::rest()
                },
                1.0,
            )
        };
        assert_eq!(at(0.01), rest);
        for (a, b) in at(4.0).iter().zip(&rest) {
            assert_eq!((a.x, a.y), (b.x, b.y + 4));
        }
    }

    /// Every solid pixel takes clicks.
    fn all_of_him_clicks(pose: &Pose, scale: f32) {
        let r = hitbox(pose, scale);
        let size = |v: f32| (v * scale) as u32;
        let mut pm = tiny_skia::Pixmap::new(size(BOX.0), size(BOX.1)).unwrap();
        draw_robot(&mut pm, pose, scale);
        for y in 0..pm.height() {
            for x in 0..pm.width() {
                // The shadow and the glow are faint.
                if pm.pixel(x, y).unwrap().alpha() > 170 {
                    assert!(
                        inside(&r, x as f32, y as f32),
                        "{:?} {:?} scale {scale}: pixel ({x},{y}) not clickable",
                        pose.body,
                        pose.turn,
                    );
                }
            }
        }
    }

    #[test]
    fn he_clicks_wherever_he_is_drawn() {
        let n = Body::NEUTRAL;
        let mut bodies = vec![n];
        for v in [-1.0, 1.0] {
            bodies.push(Body {
                lean: 25.0 * v,
                ..n
            });
            bodies.push(Body {
                head_tilt: 30.0 * v,
                lean: -25.0 * v,
                ..n
            });
        }
        bodies.push(Body { lie: 1.0, ..n });
        bodies.push(Body { lie: 0.5, ..n });
        bodies.push(Body { spin: 0.3, ..n });
        for flip in [0.1, 0.35, 0.6] {
            bodies.push(Body { flip, ..n });
        }
        bodies.push(Body {
            spin: 0.2,
            cable: 1.0,
            ..n
        });
        bodies.push(Body { crouch: 1.0, ..n });
        bodies.push(Body {
            lie: 1.0,
            facing: Facing::Left,
            ..n
        });
        let yaws = [(0.0, 0.0), (18.0, -35.0), (-60.0, -60.0), (90.0, 60.0)];
        std::thread::scope(|s| {
            for (body_yaw, head_yaw) in yaws {
                let bodies = &bodies;
                s.spawn(move || {
                    for (&body, scale) in bodies.iter().flat_map(|b| [(b, 1.0), (b, 2.0)]) {
                        let mut pose = Pose {
                            body,
                            turn: turned(body_yaw, head_yaw),
                            carry: (scale == 2.0).then_some(true),
                            ..Pose::rest()
                        };
                        pose.arms[0] = Some(wave_out(Side::Left));
                        all_of_him_clicks(&pose, scale);
                    }
                });
            }
        });
    }

    #[test]
    fn every_arm_move_clicks_along_its_length() {
        for m in Move::ALL {
            for side in Side::BOTH {
                for quarter in 1..4 {
                    let mut pose = Pose {
                        turn: turned(18.0, 18.0),
                        ..Pose::rest()
                    };
                    pose.arms[side.index()] = pose_at(m, side, m.length() * quarter / 4);
                    all_of_him_clicks(&pose, 1.0);
                }
            }
        }
        // And the hand that closes a window, squarely in front.
        let mut pose = Pose::rest();
        pose.arms[1] = pose_at(Move::Press, Side::Right, arm::PRESS_HIT);
        let (x, y) = arm::press_hit_point();
        assert!(inside(&hitbox(&pose, 2.0), x * 2.0, y * 2.0));
    }
}
