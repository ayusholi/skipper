//! Where the user is working, and where the pointer really is.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::window::geometry::Rect;

/// How far the zone reaches past the active window's frame, px.
const MARGIN: i32 = 24;
/// Input newer than this counts as input happening.
const BUSY: Duration = Duration::from_secs(5);
/// A pointer this long unchanged, while input is happening, is over a window X can't see.
const STALE: Duration = Duration::from_secs(3);
/// Samples kept for the speed.
const SAMPLES: usize = 3;

/// The part of the screen he stays out of. None when the user isn't at work.
/// `active`: the focused window's frame, if known; `monitor`: the one he is on.
pub fn work_zone(
    active: Option<Rect>,
    monitor: Rect,
    user_active_within_2min: bool,
) -> Option<Rect> {
    if !user_active_within_2min {
        return None;
    }
    Some(match active {
        Some(f) => Rect::new(
            f.x - MARGIN,
            f.y - MARGIN,
            f.w + 2 * MARGIN,
            f.h + 2 * MARGIN,
        ),
        // Unknown (a Wayland-native window): the middle third, full height.
        None => Rect::new(
            monitor.x + monitor.w / 3,
            monitor.y,
            monitor.w / 3,
            monitor.h,
        ),
    })
}

/// Whether he has to move: the zone covers where he stands.
pub fn must_leave(at: Rect, zone: Option<Rect>) -> bool {
    zone.is_some_and(|z| z.intersects(&at))
}

/// What the pointer has been doing, from the polled readings.
#[derive(Default)]
pub struct PointerFeed {
    at: Option<(i32, i32)>,
    moved: Option<Instant>,
    samples: VecDeque<(Instant, (i32, i32))>,
    down: bool,
    click: Option<(i32, i32)>,
    idle: Duration,
}

impl PointerFeed {
    /// A reading: the position and whether a button is down. None: X couldn't say.
    pub fn saw(&mut self, now: Instant, reading: Option<((i32, i32), bool)>) {
        let at = reading.map(|(p, _)| p);
        if at != self.at {
            self.at = at;
            self.moved = Some(now);
        }
        let Some((p, held)) = reading else {
            self.samples.clear();
            self.down = false;
            return;
        };
        if self.samples.len() == SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back((now, p));
        if held && !self.down {
            self.click = Some(p);
        }
        self.down = held;
    }

    /// Time since the last key press or mouse move, from the idle watcher.
    pub fn set_input_idle(&mut self, idle: Duration) {
        self.idle = idle;
    }

    /// The pointer, if where it seems to be can be believed.
    pub fn fresh(&self, now: Instant) -> Option<(i32, i32)> {
        let still = now.saturating_duration_since(self.moved?);
        if self.idle < BUSY && still >= STALE {
            return None;
        }
        self.at
    }

    #[allow(dead_code)] // read by the reflexes in a later task
    /// Px per second along x and y, over the last few readings.
    pub fn velocity(&self) -> (f32, f32) {
        let (Some(&(t0, a)), Some(&(t1, b))) = (self.samples.front(), self.samples.back()) else {
            return (0.0, 0.0);
        };
        let dt = t1.saturating_duration_since(t0).as_secs_f32();
        if dt <= 0.0 {
            return (0.0, 0.0);
        }
        ((b.0 - a.0) as f32 / dt, (b.1 - a.1) as f32 / dt)
    }

    #[allow(dead_code)] // read by the reflexes in a later task
    /// Where a button went down since the last call, once.
    pub fn clicked(&mut self) -> Option<(i32, i32)> {
        self.click.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Rect = Rect::new(0, 0, 1920, 1080);

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn zone_inflates_the_active_frame() {
        let frame = Rect::new(300, 200, 800, 600);
        assert_eq!(
            work_zone(Some(frame), MONITOR, true),
            Some(Rect::new(276, 176, 848, 648))
        );
    }

    #[test]
    fn no_zone_when_idle() {
        assert_eq!(
            work_zone(Some(Rect::new(0, 0, 100, 100)), MONITOR, false),
            None
        );
        assert_eq!(work_zone(None, MONITOR, false), None);
    }

    #[test]
    fn unknown_window_uses_middle_third() {
        let m = Rect::new(1920, 0, 2400, 1200);
        assert_eq!(
            work_zone(None, m, true),
            Some(Rect::new(2720, 0, 800, 1200))
        );
    }

    #[test]
    fn must_leave_only_when_the_zone_covers_him() {
        let zone = Some(Rect::new(100, 100, 400, 400));
        assert!(must_leave(Rect::new(450, 450, 120, 120), zone));
        assert!(!must_leave(Rect::new(500, 100, 120, 120), zone));
        assert!(!must_leave(Rect::new(450, 450, 120, 120), None));
    }

    #[test]
    fn pointer_goes_stale_when_still_while_active() {
        let t0 = Instant::now();
        let mut f = PointerFeed::default();
        assert_eq!(f.fresh(t0), None);
        f.saw(t0, Some(((500, 500), false)));
        assert_eq!(f.fresh(t0 + secs(2)), Some((500, 500)));
        f.saw(t0 + secs(4), Some(((500, 500), false)));
        assert_eq!(f.fresh(t0 + secs(4)), None);
        // Idle and still: the pointer is where it was left.
        f.set_input_idle(secs(20));
        assert_eq!(f.fresh(t0 + secs(31)), Some((500, 500)));
        f.set_input_idle(Duration::ZERO);
        f.saw(t0 + secs(32), Some(((600, 500), false)));
        assert_eq!(f.fresh(t0 + secs(32)), Some((600, 500)));
    }

    #[test]
    fn velocity_from_samples() {
        let t0 = Instant::now();
        let mut f = PointerFeed::default();
        assert_eq!(f.velocity(), (0.0, 0.0));
        let ms = Duration::from_millis;
        f.saw(t0, Some(((0, 0), false)));
        f.saw(t0 + ms(100), Some(((10, 0), false)));
        f.saw(t0 + ms(200), Some(((20, -10), false)));
        assert_eq!(f.velocity(), (100.0, -50.0));
        // Only the last three count.
        f.saw(t0 + ms(300), Some(((20, -10), false)));
        assert_eq!(f.velocity(), (50.0, -50.0));
    }

    #[test]
    fn click_edge_reported_once() {
        let t0 = Instant::now();
        let mut f = PointerFeed::default();
        f.saw(t0, Some(((5, 5), false)));
        assert_eq!(f.clicked(), None);
        f.saw(t0 + Duration::from_millis(50), Some(((6, 5), true)));
        f.saw(t0 + Duration::from_millis(100), Some(((7, 5), true)));
        assert_eq!(f.clicked(), Some((6, 5)));
        assert_eq!(f.clicked(), None);
        f.saw(t0 + Duration::from_millis(150), Some(((7, 5), false)));
        f.saw(t0 + Duration::from_millis(200), Some(((8, 5), true)));
        assert_eq!(f.clicked(), Some((8, 5)));
    }
}
