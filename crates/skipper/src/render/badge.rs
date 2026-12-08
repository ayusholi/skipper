//! The small badges that pop up beside the robot, and the "brain offline" dot.

use std::time::Duration;

use skipper_protocol::IconKind;
use tiny_skia::{Color, Path, PathBuilder, Pixmap, Transform};

use super::paint::{
    ALERT, AMBER, AMBER_HOT, BOLT, GLOW, OUTLINE, SCREEN_BOTTOM, SCREEN_TOP, STEEL_DARK,
    STEEL_LIGHT, STEEL_SHADOW, fill, line, rgb, rrect, solid, stroke, vgrad,
};

/// Logical size of a badge.
pub const SIZE: f32 = 24.0;
/// Logical size of its window: room to overshoot and hop.
pub const CELL: (f32, f32) = (30.0, 34.0);
/// How long it takes to pop up and settle.
pub const POP: Duration = Duration::from_millis(500);

/// Size (1 = full) and height above rest (logical px), `since` it appeared.
pub fn bounce(since: Duration) -> (f32, f32) {
    let t = since.as_secs_f32() / POP.as_secs_f32();
    if t >= 1.0 {
        return (1.0, 0.0);
    }
    // Ease out past full size and back, with a hop that dies away.
    const BACK: f32 = 1.70158;
    let u = t - 1.0;
    let size = 1.0 + (BACK + 1.0) * u * u * u + BACK * u * u;
    let lift = 6.0 * (t * std::f32::consts::TAU).sin().abs() * (1.0 - t);
    (size.max(0.0), lift)
}

/// Draw a badge into a `CELL`-sized pixmap.
pub fn draw(pm: &mut Pixmap, kind: IconKind, scale: f32, since: Duration) {
    pm.fill(Color::TRANSPARENT);
    let (size, lift) = bounce(since);
    if size < 0.01 {
        return;
    }
    // Grows from the middle of its bottom edge.
    let ts = Transform::from_scale(scale, scale)
        .pre_translate(CELL.0 / 2.0, CELL.1 - 1.0 - lift)
        .pre_scale(size, size)
        .pre_translate(-SIZE / 2.0, -SIZE);
    let plate = rrect(0.8, 0.8, SIZE - 1.6, SIZE - 1.6, 6.0);
    fill(pm, &plate, vgrad(0.0, SIZE, STEEL_LIGHT, STEEL_DARK), ts);
    stroke(pm, &plate, OUTLINE, 1.6, ts);
    let screen = rrect(3.4, 3.4, SIZE - 6.8, SIZE - 6.8, 3.5);
    fill(pm, &screen, vgrad(3.0, 21.0, SCREEN_TOP, SCREEN_BOTTOM), ts);
    glyph(pm, kind, ts);
}

/// A small grey dot on the robot: no brain.
pub fn offline_dot(pm: &mut Pixmap, scale: f32) {
    let ts = Transform::from_scale(scale, scale);
    // On the top right corner of the head.
    let Some(dot) = PathBuilder::from_circle(100.0, 32.0, 4.0) else {
        return;
    };
    fill(pm, &dot, solid(rgb(0x8c, 0x93, 0x9b)), ts);
    stroke(pm, &dot, OUTLINE, 1.4, ts);
}

/// The picture on the badge's little screen, which spans 3.4..20.6.
fn glyph(pm: &mut Pixmap, kind: IconKind, ts: Transform) {
    match kind {
        IconKind::Mail => {
            stroke(pm, &rrect(6.0, 8.0, 12.0, 8.5, 1.0), GLOW, 1.3, ts);
            let flap = poly(&[(6.4, 8.6), (12.0, 13.0), (17.6, 8.6)], false);
            stroke(pm, &flap, GLOW, 1.3, ts);
        }
        // A receipt, torn off at the bottom.
        IconKind::MailBill => {
            let slip = poly(
                &[
                    (7.5, 5.8),
                    (16.5, 5.8),
                    (16.5, 18.2),
                    (15.0, 16.8),
                    (13.5, 18.2),
                    (12.0, 16.8),
                    (10.5, 18.2),
                    (9.0, 16.8),
                    (7.5, 18.2),
                ],
                true,
            );
            fill(pm, &slip, solid(AMBER), ts);
            for (y, to) in [(8.8, 14.5), (11.4, 14.5), (14.0, 12.0)] {
                stroke(pm, &line(9.5, y, to, y), SCREEN_BOTTOM, 1.2, ts);
            }
        }
        // A box with tape across it.
        IconKind::MailParcel => {
            let carton = rgb(0xc9, 0x8d, 0x55);
            fill(pm, &rrect(6.0, 9.0, 12.0, 9.0, 1.0), solid(carton), ts);
            let lid = poly(&[(6.0, 9.0), (8.0, 6.0), (16.0, 6.0), (18.0, 9.0)], true);
            fill(pm, &lid, solid(rgb(0xe0, 0xad, 0x74)), ts);
            fill(pm, &rrect(10.8, 6.0, 2.4, 8.0, 0.3), solid(AMBER_HOT), ts);
            stroke(pm, &line(6.0, 9.0, 18.0, 9.0), OUTLINE, 0.9, ts);
        }
        // A shield with a warning mark.
        IconKind::MailSecurity => {
            let shield = poly(
                &[
                    (12.0, 5.4),
                    (17.6, 7.4),
                    (16.8, 14.2),
                    (12.0, 18.8),
                    (7.2, 14.2),
                    (6.4, 7.4),
                ],
                true,
            );
            fill(pm, &shield, solid(ALERT), ts);
            stroke(pm, &line(12.0, 8.6, 12.0, 12.8), AMBER_HOT, 1.8, ts);
            stroke(pm, &line(12.0, 15.6, 12.0, 15.7), AMBER_HOT, 1.9, ts);
        }
        // A calendar page: two rings, a header and days.
        IconKind::MailCalendar => {
            fill(
                pm,
                &rrect(6.0, 7.0, 12.0, 11.4, 1.4),
                solid(rgb(0xe8, 0xef, 0xf4)),
                ts,
            );
            fill(pm, &rrect(6.0, 7.0, 12.0, 3.4, 1.4), solid(ALERT), ts);
            for x in [9.0, 15.0] {
                stroke(pm, &line(x, 5.6, x, 8.0), STEEL_LIGHT, 1.4, ts);
            }
            for (x, y) in [
                (8.0, 11.8),
                (11.2, 11.8),
                (14.4, 11.8),
                (8.0, 15.0),
                (11.2, 15.0),
            ] {
                fill(pm, &rrect(x, y, 1.8, 1.8, 0.3), solid(SCREEN_BOTTOM), ts);
            }
        }
        // A page with a folded corner.
        IconKind::Note => {
            let page = poly(
                &[
                    (7.0, 5.8),
                    (14.0, 5.8),
                    (17.2, 9.0),
                    (17.2, 18.4),
                    (7.0, 18.4),
                ],
                true,
            );
            fill(pm, &page, solid(rgb(0xe8, 0xef, 0xf4)), ts);
            let fold = poly(&[(14.0, 5.8), (14.0, 9.0), (17.2, 9.0)], true);
            fill(pm, &fold, solid(STEEL_DARK), ts);
            for (y, to) in [(11.0, 15.2), (13.6, 15.2), (16.2, 12.6)] {
                stroke(pm, &line(9.0, y, to, y), STEEL_SHADOW, 1.2, ts);
            }
        }
        // A light bulb, lit.
        IconKind::Idea => {
            if let Some(bulb) = PathBuilder::from_circle(12.0, 10.6, 4.4) {
                fill(pm, &bulb, solid(BOLT), ts);
            }
            fill(
                pm,
                &rrect(10.0, 14.4, 4.0, 3.6, 0.8),
                solid(STEEL_LIGHT),
                ts,
            );
            stroke(pm, &line(10.2, 16.2, 13.8, 16.2), STEEL_SHADOW, 0.8, ts);
            for (x0, y0, x1, y1) in [
                (6.0, 6.0, 7.2, 7.1),
                (18.0, 6.0, 16.8, 7.1),
                (12.0, 4.2, 12.0, 4.9),
            ] {
                stroke(pm, &line(x0, y0, x1, y1), AMBER_HOT, 1.1, ts);
            }
        }
    }
}

fn poly(points: &[(f32, f32)], closed: bool) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        pb.line_to(x, y);
    }
    if closed {
        pb.close();
    }
    pb.finish().expect("a few distinct points make a path")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [IconKind; 7] = [
        IconKind::Mail,
        IconKind::MailBill,
        IconKind::MailParcel,
        IconKind::MailSecurity,
        IconKind::MailCalendar,
        IconKind::Note,
        IconKind::Idea,
    ];

    fn cell(kind: IconKind, scale: f32, since: Duration) -> Pixmap {
        let (w, h) = (CELL.0 * scale, CELL.1 * scale);
        let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
        draw(&mut pm, kind, scale, since);
        pm
    }

    fn painted(pm: &Pixmap) -> usize {
        pm.pixels().iter().filter(|p| p.alpha() > 0).count()
    }

    #[test]
    fn every_kind_looks_different() {
        let drawn: Vec<Pixmap> = ALL.iter().map(|&k| cell(k, 2.0, POP)).collect();
        for (i, a) in drawn.iter().enumerate() {
            assert!(painted(a) > 1000, "{:?}", ALL[i]);
            for (j, b) in drawn.iter().enumerate().skip(i + 1) {
                assert_ne!(a.data(), b.data(), "{:?} and {:?}", ALL[i], ALL[j]);
            }
        }
    }

    #[test]
    fn it_pops_up_overshoots_and_settles() {
        assert!(bounce(Duration::ZERO).0 < 0.2);
        assert_eq!(bounce(POP), (1.0, 0.0));
        assert_eq!(bounce(POP * 10), (1.0, 0.0));
        let frames: Vec<(f32, f32)> = (0..=500)
            .step_by(10)
            .map(|t| bounce(Duration::from_millis(t)))
            .collect();
        assert!(frames.iter().any(|f| f.0 > 1.02), "overshoot");
        assert!(frames.iter().any(|f| f.1 > 1.0), "hop");
        // Nothing leaves the window.
        for (size, lift) in frames {
            assert!(
                size * SIZE <= CELL.0 && size * SIZE + lift <= CELL.1,
                "{size} {lift}"
            );
        }
    }

    #[test]
    fn the_dot_is_small_and_grey() {
        let mut pm = Pixmap::new(240, 240).unwrap();
        offline_dot(&mut pm, 2.0);
        let n = painted(&pm);
        assert!((30..600).contains(&n), "{n}");
        let solid = pm.pixels().iter().filter(|p| p.alpha() == 255);
        for p in solid {
            let (r, g, b) = (p.red() as i32, p.green() as i32, p.blue() as i32);
            assert!((r - g).abs() < 30 && (g - b).abs() < 30, "{r} {g} {b}");
        }
    }

    #[test]
    #[ignore = "writes a picture: SKIPPER_PREVIEW=/path.png cargo test badge_preview -- --ignored"]
    fn badge_preview() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let scale = 4.0;
        let one = cell(IconKind::Mail, scale, POP);
        let mut sheet = Pixmap::new(one.width() * 7, one.height()).unwrap();
        sheet.fill(tiny_skia::Color::from_rgba8(110, 110, 110, 255));
        for (i, &kind) in ALL.iter().enumerate() {
            let pm = cell(kind, scale, POP);
            sheet.draw_pixmap(
                (i as u32 * pm.width()) as i32,
                0,
                pm.as_ref(),
                &Default::default(),
                Default::default(),
                None,
            );
        }
        sheet.save_png(path).unwrap();
    }
}
