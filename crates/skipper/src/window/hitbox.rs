//! Where a click lands on Skipper and where it falls through to the window below.
//! Pure: the pose goes in, rectangles in physical window px come out.

use super::geometry::Rect;
use crate::render::animation::Pose;
use crate::render::arm::{self, Side};
use crate::render::robot::INSET;

/// Head, ears and antenna with room for the bulb's glow and sway, figure coords:
/// (left, top, right, bottom).
const HEAD: (f32, f32, f32, f32) = (8.0, 0.0, 112.0, 88.0);
/// Torso, neck and treads.
const TORSO: (f32, f32, f32, f32) = (26.0, 84.0, 94.0, 114.0);
/// How far an arm can reach from its port: both segments, the fingers and the stroke.
const ARM_REACH: f32 = 37.0;

/// Rectangles that take clicks, relative to the window. The arm's box covers its
/// whole reach (not just where it is now), so it only changes when an arm goes out
/// or folds in; see [`input_key`].
pub fn hitbox(pose: &Pose, scale: f32) -> Vec<Rect> {
    let (bob, head) = (pose.bob.round(), (pose.head.0.round(), pose.head.1.round()));
    let mut rects = vec![
        figure_rect(HEAD, head.0, head.1 + bob, scale),
        figure_rect(TORSO, 0.0, bob, scale),
    ];
    if let Some(a) = &pose.arm {
        let [port, ..] = arm::joints(a);
        let r = ARM_REACH;
        let area = (port.0 - r, port.1 - r, port.0 + r, port.1 + r);
        rects.push(figure_rect(area, 0.0, bob, scale));
    }
    rects
}

/// The shape only needs resending when this changes: rounded bob, rounded head
/// offset, and which arms are out.
pub fn input_key(pose: &Pose) -> (i32, i32, i32, u8) {
    let arms = match &pose.arm {
        Some(a) if a.out > 0.02 => match a.side {
            Side::Left => 1,
            Side::Right => 2,
        },
        _ => 0,
    };
    (
        pose.bob.round() as i32,
        pose.head.0.round() as i32,
        pose.head.1.round() as i32,
        arms,
    )
}

/// A figure-coordinate box moved by (dx, dy), inset into the window and scaled to
/// physical px, rounded outward and cut at the window's top-left edge.
fn figure_rect(b: (f32, f32, f32, f32), dx: f32, dy: f32, scale: f32) -> Rect {
    let x0 = ((b.0 + dx + INSET.0) * scale).floor().max(0.0) as i32;
    let y0 = ((b.1 + dy + INSET.1) * scale).floor().max(0.0) as i32;
    let x1 = ((b.2 + dx + INSET.0) * scale).ceil().max(0.0) as i32;
    let y1 = ((b.3 + dy + INSET.1) * scale).ceil().max(0.0) as i32;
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
        pose.arm = Some(wave_out());
        let r = hitbox(&pose, 1.0);
        assert_eq!(r.len(), 3);
        let [_, _, hand] = arm::joints(&wave_out());
        assert!(inside(&r, hand.0 + INSET.0, hand.1 + INSET.1));
        assert_eq!(input_key(&pose).3, 1);
        assert_eq!(input_key(&Pose::rest()).3, 0);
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
}
