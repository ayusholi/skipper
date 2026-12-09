//! Where the user is working, and where the pointer really is.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::window::geometry::Rect;

/// How far the zone reaches past the active window's frame, px.
const MARGIN: i32 = 24;
/// Input newer than this counts as input happening.
const BUSY: Duration = Duration::from_secs(5);
/// Nudges and `NearPointer` trust a still pointer this long while input is happening.
pub const NUDGE_STALE: Duration = Duration::from_secs(30);
/// Reflexes, which need the pointer where it is now, trust it this long.
#[allow(dead_code)] // used by the reflexes in a later task
pub const REFLEX_STALE: Duration = Duration::from_secs(3);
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
    /// True if the pointer has moved since the last reading.
    pub fn saw(&mut self, now: Instant, reading: Option<((i32, i32), bool)>) -> bool {
        let at = reading.map(|(p, _)| p);
        let moved = at != self.at && self.at.is_some() && at.is_some();
        if at != self.at {
            self.at = at;
            self.moved = Some(now);
        }
        let Some((p, held)) = reading else {
            self.samples.clear();
            // After a gap a held button is not a fresh press.
            self.down = true;
            return moved;
        };
        let first = self.samples.is_empty();
        if self.samples.len() == SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back((now, p));
        if held && !self.down && !first {
            self.click = Some(p);
        }
        self.down = held;
        moved
    }

    /// Time since the last key press or mouse move, from the idle watcher.
    pub fn set_input_idle(&mut self, idle: Duration) {
        self.idle = idle;
    }

    /// The pointer, if where it seems to be can be believed: not still for `limit` while
    /// input is happening.
    pub fn fresh(&self, now: Instant, limit: Duration) -> Option<(i32, i32)> {
        let still = now.saturating_duration_since(self.moved?);
        if self.idle < BUSY && still >= limit {
            return None;
        }
        self.at
    }

    /// Px per second along x and y, over the last few readings.
    #[allow(dead_code)] // read by the reflexes in a later task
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

    /// Where a button went down since the last call, once.
    #[allow(dead_code)] // read by the reflexes in a later task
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
        assert_eq!(f.fresh(t0, REFLEX_STALE), None);
        f.saw(t0, Some(((500, 500), false)));
        assert_eq!(f.fresh(t0 + secs(2), REFLEX_STALE), Some((500, 500)));
        f.saw(t0 + secs(4), Some(((500, 500), false)));
        assert_eq!(f.fresh(t0 + secs(4), REFLEX_STALE), None);
        // Idle and still: the pointer is where it was left.
        f.set_input_idle(secs(20));
        assert_eq!(f.fresh(t0 + secs(31), REFLEX_STALE), Some((500, 500)));
        f.set_input_idle(Duration::ZERO);
        f.saw(t0 + secs(32), Some(((600, 500), false)));
        assert_eq!(f.fresh(t0 + secs(32), REFLEX_STALE), Some((600, 500)));
    }

    #[test]
    fn nudges_trust_a_resting_pointer_for_30_seconds() {
        let t0 = Instant::now();
        let mut f = PointerFeed::default();
        f.saw(t0, Some(((500, 500), false)));
        // Typing, mouse resting.
        assert_eq!(f.fresh(t0 + secs(10), NUDGE_STALE), Some((500, 500)));
        assert_eq!(f.fresh(t0 + secs(31), NUDGE_STALE), None);
        f.set_input_idle(secs(20));
        assert_eq!(f.fresh(t0 + secs(31), NUDGE_STALE), Some((500, 500)));
        f.set_input_idle(Duration::ZERO);
        f.saw(t0 + secs(32), Some(((600, 500), false)));
        assert_eq!(f.fresh(t0 + secs(32), NUDGE_STALE), Some((600, 500)));
    }

    #[test]
    fn saw_says_whether_the_pointer_moved() {
        let t0 = Instant::now();
        let mut f = PointerFeed::default();
        assert!(!f.saw(t0, Some(((1, 1), false))));
        assert!(!f.saw(t0, Some(((1, 1), false))));
        assert!(f.saw(t0, Some(((2, 1), false))));
    }

    #[test]
    fn a_button_already_down_is_not_a_click() {
        let t0 = Instant::now();
        let mut f = PointerFeed::default();
        f.saw(t0, Some(((5, 5), true)));
        assert_eq!(f.clicked(), None);
        f.saw(t0, None);
        f.saw(t0, Some(((5, 5), true)));
        assert_eq!(f.clicked(), None);
        f.saw(t0, Some(((5, 5), false)));
        f.saw(t0, Some(((5, 5), true)));
        assert_eq!(f.clicked(), Some((5, 5)));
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
