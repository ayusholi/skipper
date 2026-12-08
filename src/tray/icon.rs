//! The tray icon: the robot himself, drawn small.

use tiny_skia::Pixmap;

use crate::render::animation::Pose;
use crate::render::robot::RobotRenderer;

/// The robot window's side in logical px: what the robot is drawn on at scale 1.
const CANVAS: u32 = 120;

/// One size of the icon, as the tray protocol wants it: ARGB bytes, not premultiplied.
pub fn render(size: u32) -> Option<ksni::Icon> {
    // The window has clear margins; measure the robot so he can fill the icon.
    let full = drawn(CANVAS, 1.0)?;
    let (left, top, right, bottom) = bounds(&full)?;
    let side = (right - left).max(bottom - top);
    let scale = size as f32 / side as f32;
    let big = drawn((CANVAS as f32 * scale).ceil() as u32, scale)?;
    // Where the icon square starts on that canvas, centred on the robot.
    let start = |lo: u32, hi: u32| (((lo + hi) as f32 * scale - size as f32) / 2.0).round() as i64;
    let (x0, y0) = (start(left, right), start(top, bottom));

    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..i64::from(size) {
        for x in 0..i64::from(size) {
            let pixel = u32::try_from(x0 + x)
                .ok()
                .zip(u32::try_from(y0 + y).ok())
                .and_then(|(x, y)| big.pixel(x, y))
                .map(|p| p.demultiply());
            match pixel {
                Some(p) => data.extend([p.alpha(), p.red(), p.green(), p.blue()]),
                None => data.extend([0; 4]),
            }
        }
    }
    Some(ksni::Icon {
        width: size as i32,
        height: size as i32,
        data,
    })
}

fn drawn(side: u32, scale: f32) -> Option<Pixmap> {
    let mut pm = Pixmap::new(side, side)?;
    RobotRenderer::new(scale).render(&mut pm, &Pose::rest());
    Some(pm)
}

/// Left, top, right, bottom of the solid pixels (right and bottom excluded).
fn bounds(pm: &Pixmap) -> Option<(u32, u32, u32, u32)> {
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for y in 0..pm.height() {
        for x in 0..pm.width() {
            if pm.pixel(x, y).is_some_and(|p| p.alpha() > 128) {
                let (l, t, r, b) = found.unwrap_or((x, y, x + 1, y + 1));
                found = Some((l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_square_it_is_asked_for() {
        for size in [22, 32, 48] {
            let icon = render(size).unwrap();
            assert_eq!((icon.width, icon.height), (size as i32, size as i32));
            assert_eq!(icon.data.len(), (size * size * 4) as usize);
            let solid = |p: &[u8]| p[0] > 200;
            let opaque = icon.data.chunks(4).filter(|p| solid(p)).count();
            assert!(
                opaque as u32 > size * size / 4,
                "{size}: only {opaque} solid pixels"
            );
            // Reaches (nearly) from side to side, not lost in the window's margin.
            let columns: Vec<u32> = (0..size)
                .filter(|x| (0..size).any(|y| solid(&icon.data[((y * size + x) * 4) as usize..])))
                .collect();
            assert!(
                columns.len() as u32 >= size * 3 / 4,
                "{size}: {}",
                columns.len()
            );
        }
    }
}
