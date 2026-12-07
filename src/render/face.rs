//! The face screen: every expression Skipper can pull, plus the little status icons.
//!
//! Default is Smug — one eye half-lidded, the other eyebrow cocked, lopsided smirk.

use tiny_skia::{Color, PathBuilder, Pixmap, Transform};

use super::paint::*;
use crate::animation::{Expression, Icon, Pose};

/// Eye geometry, logical px.
const EYE_W: f32 = 14.0;
const EYE_H: f32 = 16.0;
const LEFT_EYE: (f32, f32) = (44.0, 59.0);
const RIGHT_EYE: (f32, f32) = (76.0, 59.0);
/// How far the smug right eyelid droops (fraction of eye height).
const RIGHT_LID: f32 = 0.4;

pub(super) fn draw_face(pm: &mut Pixmap, pose: &Pose, ts: Transform) {
    let open = pose.eye_open.clamp(0.0, 1.0);
    let (lx, ly) = (
        pose.look.0.clamp(-1.0, 1.0) * 3.0,
        pose.look.1.clamp(-1.0, 1.0) * 2.0,
    );
    let face = ts.pre_translate(lx, ly);

    match pose.expression {
        Expression::Smug => {
            draw_smug_eyes(pm, open, face);
            draw_smirk(pm, face);
        }
        Expression::Talking => {
            draw_smug_eyes(pm, open, face);
            draw_talking_mouth(pm, pose.mouth, face);
        }
        Expression::Notice(icon) => {
            // Glance up at the icon.
            let glance = face.pre_translate(0.0, -1.5);
            draw_smug_eyes(pm, open, glance);
            draw_smirk(pm, face);
            draw_icon(pm, icon, ts);
        }
        Expression::Charged => {
            for c in [LEFT_EYE, RIGHT_EYE] {
                draw_bolt(pm, c, face);
            }
            draw_grin(pm, face);
        }
        Expression::Startled => {
            for c in [LEFT_EYE, RIGHT_EYE] {
                draw_ring_eye(pm, c, 8.0, face);
            }
            draw_brow(pm, (36.0, 46.0), (44.0, 40.5), (52.0, 45.0), face);
            draw_brow(pm, (68.0, 45.0), (76.0, 40.5), (84.0, 46.0), face);
            if let Some(o) = PathBuilder::from_circle(61.0, 73.5, 3.6) {
                glow_stroke(pm, &o, 2.0, face);
            }
        }
        Expression::Tired => {
            // Both lids heavy and drooping outward.
            draw_eye(pm, LEFT_EYE, 0.55, open, face, false);
            draw_eye(pm, RIGHT_EYE, 0.55, open, face, false);
            let lid_y = LEFT_EYE.1 - EYE_H / 2.0 + EYE_H * 0.55;
            // Outer corners sag: sleepy, not cross.
            glow_stroke(pm, &line(36.0, lid_y + 3.0, 52.0, lid_y - 2.0), 2.2, face);
            glow_stroke(pm, &line(68.0, lid_y - 2.0, 84.0, lid_y + 3.0), 2.2, face);
            draw_wavy_mouth(pm, 1.2, face);
            draw_battery(pm, 0.15, AMBER, ts);
            draw_sweat(pm, ts);
        }
        Expression::Panic => {
            for (cx, cy) in [LEFT_EYE, RIGHT_EYE] {
                if let Some(p) = PathBuilder::from_circle(cx, cy + 1.0, 3.2) {
                    fill(pm, &p, solid(GLOW), face);
                }
                draw_ring_eye(pm, (cx, cy + 1.0), 7.0, face);
            }
            // Worried brows: raised in the middle.
            glow_stroke(pm, &line(36.0, 48.0, 51.0, 43.5), 2.2, face);
            glow_stroke(pm, &line(69.0, 43.5, 84.0, 48.0), 2.2, face);
            draw_zigzag_mouth(pm, face);
            draw_battery(pm, 0.06, ALERT, ts);
            draw_sweat(pm, ts);
        }
        Expression::Happy => {
            for (cx, cy) in [LEFT_EYE, RIGHT_EYE] {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - 7.0, cy + 3.0);
                pb.quad_to(cx, cy - 9.0, cx + 7.0, cy + 3.0);
                if let Some(p) = pb.finish() {
                    glow_stroke(pm, &p, 3.0, face);
                }
            }
            draw_grin(pm, face);
        }
        Expression::Dizzy => {
            for (cx, cy) in [LEFT_EYE, RIGHT_EYE] {
                glow_stroke(pm, &line(cx - 6.0, cy - 6.0, cx + 6.0, cy + 6.0), 2.6, face);
                glow_stroke(pm, &line(cx - 6.0, cy + 6.0, cx + 6.0, cy - 6.0), 2.6, face);
            }
            draw_wavy_mouth(pm, 2.0, face);
            draw_icon(pm, Icon::WifiOff, ts);
        }
    }
}

/// The signature look: left eye wide under a cocked brow, right eye half-lidded.
fn draw_smug_eyes(pm: &mut Pixmap, open: f32, face: Transform) {
    draw_eye(pm, LEFT_EYE, 0.0, open, face, true);
    draw_brow(pm, (36.5, 49.0), (41.0, 41.0), (51.5, 45.5), face);
    draw_eye(pm, RIGHT_EYE, RIGHT_LID, open, face, false);
    let lid_y = RIGHT_EYE.1 - EYE_H / 2.0 + EYE_H * RIGHT_LID;
    glow_stroke(pm, &line(68.0, lid_y - 3.0, 85.0, lid_y - 1.5), 2.2, face);
}

fn draw_brow(pm: &mut Pixmap, a: (f32, f32), ctrl: (f32, f32), b: (f32, f32), ts: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.quad_to(ctrl.0, ctrl.1, b.0, b.1);
    if let Some(p) = pb.finish() {
        glow_stroke(pm, &p, 2.2, ts);
    }
}

/// Wide open grin.
fn draw_grin(pm: &mut Pixmap, ts: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(50.0, 70.0);
    pb.quad_to(61.0, 74.0, 72.0, 70.0);
    pb.quad_to(61.0, 82.0, 50.0, 70.0);
    pb.close();
    if let Some(p) = pb.finish() {
        fill(pm, &p, solid(with_alpha(GLOW, 0.35)), ts);
        glow_stroke(pm, &p, 2.0, ts);
    }
}

fn draw_wavy_mouth(pm: &mut Pixmap, amp: f32, ts: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(52.0, 73.5);
    for i in 0..4 {
        let x = 52.0 + i as f32 * 4.5;
        let dir = if i % 2 == 0 { -1.0 } else { 1.0 };
        pb.quad_to(x + 2.25, 73.5 + dir * amp * 2.0, x + 4.5, 73.5);
    }
    if let Some(p) = pb.finish() {
        glow_stroke(pm, &p, 2.0, ts);
    }
}

fn draw_zigzag_mouth(pm: &mut Pixmap, ts: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(51.0, 74.0);
    for i in 1..=6 {
        let y = if i % 2 == 0 { 74.0 } else { 70.5 };
        pb.line_to(51.0 + i as f32 * 3.4, y);
    }
    if let Some(p) = pb.finish() {
        glow_stroke(pm, &p, 1.8, ts);
    }
}

/// Round outline eye.
fn draw_ring_eye(pm: &mut Pixmap, (cx, cy): (f32, f32), r: f32, ts: Transform) {
    if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
        fill(pm, &p, solid(with_alpha(GLOW, 0.12)), ts);
        glow_stroke(pm, &p, 2.2, ts);
    }
}

/// Lightning-bolt eye.
fn draw_bolt(pm: &mut Pixmap, (cx, cy): (f32, f32), ts: Transform) {
    let pts = [
        (2.0, -10.0),
        (-5.0, 1.5),
        (-0.5, 1.5),
        (-2.5, 10.0),
        (5.5, -2.0),
        (1.0, -2.0),
    ];
    let mut pb = PathBuilder::new();
    pb.move_to(cx + pts[0].0, cy + pts[0].1);
    for (x, y) in &pts[1..] {
        pb.line_to(cx + x, cy + y);
    }
    pb.close();
    if let Some(p) = pb.finish() {
        stroke(pm, &p, with_alpha(BOLT, 0.25), 5.0, ts);
        fill(pm, &p, solid(BOLT), ts);
    }
}

/// A sweat drop on the side of the head.
fn draw_sweat(pm: &mut Pixmap, ts: Transform) {
    let (x, y) = (97.0, 38.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x, y - 5.5);
    pb.quad_to(x + 4.0, y + 0.5, x, y + 3.5);
    pb.quad_to(x - 4.0, y + 0.5, x, y - 5.5);
    pb.close();
    if let Some(p) = pb.finish() {
        fill(pm, &p, solid(SWEAT), ts);
        stroke(pm, &p, OUTLINE, 1.2, ts);
    }
}

/// Status icons sit top-centre on the face screen, between the brows.
const ICON: (f32, f32) = (60.5, 46.5);

fn draw_icon(pm: &mut Pixmap, icon: Icon, ts: Transform) {
    let (x, y) = ICON;
    match icon {
        Icon::BatteryFull => draw_battery(pm, 1.0, GLOW, ts),
        Icon::Wifi | Icon::WifiOff => {
            for r in [2.5, 5.0, 7.5] {
                let mut pb = PathBuilder::new();
                pb.move_to(x - r * 0.8, y + 3.0 - r * 0.55);
                pb.quad_to(x, y + 3.0 - r * 1.25, x + r * 0.8, y + 3.0 - r * 0.55);
                if let Some(p) = pb.finish() {
                    glow_stroke(pm, &p, 1.4, ts);
                }
            }
            if let Some(p) = PathBuilder::from_circle(x, y + 3.5, 1.2) {
                fill(pm, &p, solid(GLOW), ts);
            }
            if icon == Icon::WifiOff {
                slash(pm, ts);
            }
        }
        Icon::Bluetooth | Icon::BluetoothOff => {
            let mut pb = PathBuilder::new();
            pb.move_to(x - 3.0, y - 2.5);
            pb.line_to(x + 3.0, y + 2.5);
            pb.line_to(x, y + 5.5);
            pb.line_to(x, y - 5.5);
            pb.line_to(x + 3.0, y - 2.5);
            pb.line_to(x - 3.0, y + 2.5);
            if let Some(p) = pb.finish() {
                glow_stroke(pm, &p, 1.4, ts);
            }
            if icon == Icon::BluetoothOff {
                slash(pm, ts);
            }
        }
        Icon::Plane => {
            let pts = [
                (0.0, -6.0),
                (1.2, -2.0),
                (6.0, 1.0),
                (6.0, 2.2),
                (1.2, 0.8),
                (1.0, 4.0),
                (2.8, 5.5),
                (2.8, 6.3),
                (0.0, 5.5),
                (-2.8, 6.3),
                (-2.8, 5.5),
                (-1.0, 4.0),
                (-1.2, 0.8),
                (-6.0, 2.2),
                (-6.0, 1.0),
                (-1.2, -2.0),
            ];
            let mut pb = PathBuilder::new();
            pb.move_to(x + pts[0].0, y + pts[0].1);
            for (px, py) in &pts[1..] {
                pb.line_to(x + px, y + py);
            }
            pb.close();
            if let Some(p) = pb.finish() {
                stroke(pm, &p, with_alpha(GLOW, 0.2), 3.0, ts);
                fill(pm, &p, solid(GLOW), ts);
            }
        }
    }
}

/// Battery outline with a `level` (0..=1) fill.
fn draw_battery(pm: &mut Pixmap, level: f32, color: Color, ts: Transform) {
    let (x, y) = ICON;
    let (w, h) = (12.0, 7.0);
    let body = rrect(x - w / 2.0, y - h / 2.0, w, h, 1.5);
    stroke(pm, &body, with_alpha(color, 0.25), 3.5, ts);
    stroke(pm, &body, color, 1.3, ts);
    let nub = rrect(x + w / 2.0 + 0.4, y - 1.5, 1.6, 3.0, 0.6);
    fill(pm, &nub, solid(color), ts);
    let fill_w = (w - 3.0) * level.clamp(0.0, 1.0);
    if fill_w > 0.3 {
        let bar = rrect(x - w / 2.0 + 1.5, y - h / 2.0 + 1.5, fill_w, h - 3.0, 0.6);
        fill(pm, &bar, solid(color), ts);
    }
}

fn slash(pm: &mut Pixmap, ts: Transform) {
    let (x, y) = ICON;
    stroke(
        pm,
        &line(x - 6.0, y + 6.0, x + 6.0, y - 6.0),
        SCREEN_TOP,
        3.4,
        ts,
    );
    stroke(
        pm,
        &line(x - 6.0, y + 6.0, x + 6.0, y - 6.0),
        ALERT,
        1.6,
        ts,
    );
}

/// Lopsided smirk, pulled up on the right, with a little dimple tick.
fn draw_smirk(pm: &mut Pixmap, ts: Transform) {
    let mut mouth = PathBuilder::new();
    mouth.move_to(52.0, 73.5);
    mouth.cubic_to(56.0, 76.0, 63.0, 76.0, 68.5, 71.5);
    if let Some(p) = mouth.finish() {
        glow_stroke(pm, &p, 2.2, ts);
    }
    glow_stroke(pm, &line(68.5, 71.5, 70.5, 69.8), 1.5, ts);
}

/// Open, slightly off-centre mouth; `open` 0 = shut line, 1 = wide.
fn draw_talking_mouth(pm: &mut Pixmap, open: f32, ts: Transform) {
    let open = open.clamp(0.0, 1.0);
    let (cx, cy, w) = (61.5, 73.0, 14.0);
    let h = 2.0 + 8.0 * open;
    if h < 3.0 {
        glow_stroke(pm, &line(cx - w / 2.0, cy, cx + w / 2.0, cy - 1.0), 2.2, ts);
        return;
    }
    let m = rrect(cx - w / 2.0, cy - h / 2.0, w, h, (h / 2.0).min(5.0));
    fill(pm, &m, solid(with_alpha(GLOW, 0.35)), ts);
    glow_stroke(pm, &m, 2.0, ts);
}

/// A glowing screen-eye. `lid` hides the top fraction; `open` closes it from the top.
fn draw_eye(
    pm: &mut Pixmap,
    (cx, cy): (f32, f32),
    lid: f32,
    open: f32,
    ts: Transform,
    sparkle: bool,
) {
    let bottom = cy + EYE_H / 2.0;
    let visible = EYE_H * (1.0 - lid) * open;
    if visible < 2.0 {
        // Closed: a short glowing line where the eye sits.
        glow_stroke(
            pm,
            &line(
                cx - EYE_W / 2.0 + 1.0,
                bottom - 2.0,
                cx + EYE_W / 2.0 - 1.0,
                bottom - 2.0,
            ),
            2.2,
            ts,
        );
        return;
    }
    let top = bottom - visible;
    let r = (visible / 2.0).min(5.5);
    // Soft halo: two faint, rounder layers so it reads as light, not a box.
    for (grow, a) in [(3.0, 0.07), (1.5, 0.12)] {
        let halo = rrect(
            cx - EYE_W / 2.0 - grow,
            top - grow,
            EYE_W + grow * 2.0,
            visible + grow * 2.0,
            r + grow,
        );
        fill(pm, &halo, solid(with_alpha(GLOW, a)), ts);
    }
    let eye = rrect(cx - EYE_W / 2.0, top, EYE_W, visible, r);
    fill(pm, &eye, solid(GLOW), ts);
    if sparkle
        && visible > 8.0
        && let Some(p) = PathBuilder::from_circle(cx - 2.5, top + 4.0, 1.8)
    {
        fill(pm, &p, solid(with_alpha(Color::WHITE, 0.9)), ts);
    }
}

#[cfg(test)]
mod tests {
    use super::super::robot::draw_robot;
    use crate::animation::{Expression, Pose};
    use tiny_skia::Pixmap;

    fn face(expression: Expression) -> Pixmap {
        let mut pm = Pixmap::new(240, 240).unwrap();
        let mouth = if expression == Expression::Talking {
            0.8
        } else {
            0.0
        };
        draw_robot(
            &mut pm,
            &Pose {
                expression,
                mouth,
                ..Pose::rest()
            },
            2.0,
        );
        pm
    }

    #[test]
    fn every_expression_is_distinct() {
        let faces: Vec<(Expression, Pixmap)> =
            Expression::ALL.iter().map(|&e| (e, face(e))).collect();
        for (i, (ea, a)) in faces.iter().enumerate() {
            for (eb, b) in &faces[i + 1..] {
                assert_ne!(a.data(), b.data(), "{ea:?} looks identical to {eb:?}");
            }
        }
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/faces.png cargo test contact_sheet -- --ignored`
    #[test]
    #[ignore]
    fn contact_sheet() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let cols = 5;
        let rows = Expression::ALL.len().div_ceil(cols) as u32;
        let mut sheet = Pixmap::new(240 * cols as u32, 240 * rows).unwrap();
        sheet.fill(tiny_skia::Color::from_rgba8(0xd8, 0xdd, 0xe3, 255));
        for (i, &e) in Expression::ALL.iter().enumerate() {
            let (x, y) = ((i % cols) as i32 * 240, (i / cols) as i32 * 240);
            let f = face(e);
            sheet.draw_pixmap(
                x,
                y,
                f.as_ref(),
                &Default::default(),
                Default::default(),
                None,
            );
        }
        sheet.save_png(path).unwrap();
    }
}
