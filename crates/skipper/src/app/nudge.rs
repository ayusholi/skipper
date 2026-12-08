//! Coming over to tap the user about unseen mail: where to go.

use std::time::{Duration, Instant};

use crate::render::arm::{Side, tap_point};
use crate::window::geometry::{Rect, clamp_to_screen};

/// Unmoved this long while input is going on: the pointer is over a window
/// XWayland can't see, so where it says the pointer is can't be trusted.
const STALE: Duration = Duration::from_secs(30);
/// Input within this long counts as going on.
const BUSY: Duration = Duration::from_secs(5);
/// Gap between the pointer and the tapping hand, logical px.
const GAP: f32 = 8.0;

/// Where the pointer was last seen, and when it last moved.
#[derive(Default)]
pub(super) struct PointerWatch {
    at: Option<(i32, i32)>,
    moved: Option<Instant>,
}

impl PointerWatch {
    pub(super) fn saw(&mut self, now: Instant, at: Option<(i32, i32)>) {
        if at != self.at {
            self.at = at;
            self.moved = Some(now);
        }
    }

    /// The pointer, if where it seems to be can be believed. `idle`: time since
    /// the last key press or mouse move.
    pub(super) fn known(&self, now: Instant, idle: Duration) -> Option<(i32, i32)> {
        let still = now.saturating_duration_since(self.moved?);
        if idle < BUSY && still >= STALE {
            return None;
        }
        self.at
    }
}

/// Where the robot window goes to tap the user, and which arm taps. Beside the
/// pointer if it's known (to its right, else its left); otherwise the bottom
/// middle of `area`, his work area. All in physical px.
pub(super) fn nudge_spot(
    pointer: Option<(i32, i32)>,
    size: (i32, i32),
    scale: f32,
    area: Rect,
    monitors: &[Rect],
) -> ((i32, i32), Side) {
    let Some((px, py)) = pointer else {
        let x = area.x + (area.w - size.0) / 2;
        return ((x, area.y + area.h - size.1), Side::Left);
    };
    let (hx, hy) = tap_point();
    let y = (py as f32 - hy * scale).round() as i32;
    let right = ((px as f32 + GAP * scale - hx * scale).round() as i32, y);
    let screen = monitors
        .iter()
        .find(|m| (m.x..m.x + m.w).contains(&px) && (m.y..m.y + m.h).contains(&py))
        .copied()
        .unwrap_or(area);
    let (at, side) = if right.0 + size.0 <= screen.x + screen.w {
        (right, Side::Left)
    } else {
        let x = px as f32 - GAP * scale - (size.0 as f32 - hx * scale);
        ((x.round() as i32, y), Side::Right)
    };
    (clamp_to_screen(at, size, monitors), side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_pointer_is_unknown() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut w = PointerWatch::default();
        assert_eq!(w.known(t0, Duration::ZERO), None);
        w.saw(t0, Some((500, 500)));
        assert_eq!(w.known(t0 + s(10), Duration::ZERO), Some((500, 500)));
        w.saw(t0 + s(31), Some((500, 500)));
        assert_eq!(w.known(t0 + s(31), s(1)), None);
        // Idle and still: the pointer is where it was left.
        assert_eq!(w.known(t0 + s(31), s(20)), Some((500, 500)));
        w.saw(t0 + s(32), Some((600, 500)));
        assert_eq!(w.known(t0 + s(32), Duration::ZERO), Some((600, 500)));
    }

    #[test]
    fn spot_is_beside_the_pointer() {
        let m = Rect::new(0, 0, 1920, 1080);
        let ((x, y), side) = nudge_spot(Some((800, 500)), (120, 120), 1.0, m, &[m]);
        assert_eq!(side, Side::Left);
        assert!(x > 800 && x < 820 && (380..=420).contains(&y), "{x},{y}");
    }

    #[test]
    fn spot_flips_at_the_right_edge() {
        let m = Rect::new(0, 0, 1920, 1080);
        let ((x, _), side) = nudge_spot(Some((1900, 500)), (120, 120), 1.0, m, &[m]);
        assert_eq!(side, Side::Right);
        assert!(x + 120 <= 1900, "{x}");
    }

    #[test]
    fn spot_stays_on_the_pointers_monitor() {
        let (a, b) = (Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 2560, 1440));
        let ((x, y), _) = nudge_spot(Some((2000, 20)), (240, 240), 2.0, a, &[a, b]);
        assert!(b.x <= x && x + 240 <= b.x + b.w && y >= 0, "{x},{y}");
    }

    #[test]
    fn no_pointer_means_bottom_middle() {
        let area = Rect::new(0, 32, 1920, 1048);
        let screen = Rect::new(0, 0, 1920, 1080);
        let ((x, y), side) = nudge_spot(None, (120, 120), 1.0, area, &[screen]);
        assert_eq!((x, y, side), (900, 960, Side::Left));
    }
}
