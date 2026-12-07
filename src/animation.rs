//! Animation state. Pure: time comes in from outside, so it can be unit-tested.

use std::time::{Duration, Instant};

/// Everything the renderer needs to know about how Skipper looks right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// 1.0 = eyes fully open, 0.0 = closed.
    pub eye_open: f32,
    /// Vertical offset in logical px (+ = down).
    pub bob: f32,
    /// Pupil/gaze offset, each axis in -1.0..=1.0.
    pub look: (f32, f32),
}

impl Pose {
    pub fn rest() -> Pose {
        Pose {
            eye_open: 1.0,
            bob: 0.0,
            look: (0.0, 0.0),
        }
    }
}

/// Bob amplitude (logical px) and period.
const BOB_PX: f32 = 2.0;
const BOB_PERIOD_S: f32 = 3.0;
/// Eyelid closes fast, opens a bit slower.
const CLOSE: Duration = Duration::from_millis(80);
const OPEN: Duration = Duration::from_millis(120);
/// Random gap between blinks, start to start.
const GAP_MIN_MS: u64 = 2500;
const GAP_MAX_MS: u64 = 6000;
/// A double blink's second blink starts this long after the first.
const DOUBLE_GAP: Duration = Duration::from_millis(300);
/// One blink in this many is a double blink.
const DOUBLE_ODDS: u32 = 6;
const FRAME: Duration = Duration::from_millis(33);

/// Idle animation clock: breathing bob plus randomised blinking.
pub struct Animator {
    start: Instant,
    rng: fastrand::Rng,
    blink_start: Option<Instant>,
    next_blink: Instant,
    /// True when `next_blink` is the second half of a double blink.
    double_pending: bool,
}

impl Animator {
    pub fn new(start: Instant, seed: u64) -> Animator {
        let mut rng = fastrand::Rng::with_seed(seed);
        let next_blink = start + Duration::from_millis(rng.u64(GAP_MIN_MS..=GAP_MAX_MS));
        Animator {
            start,
            rng,
            blink_start: None,
            next_blink,
            double_pending: false,
        }
    }

    pub fn pose(&mut self, now: Instant) -> Pose {
        // Catch up on any blinks that came due (also handles long sleeps gracefully).
        while now >= self.next_blink {
            let started = self.next_blink;
            self.blink_start = Some(started);
            if !self.double_pending && self.rng.u32(0..DOUBLE_ODDS) == 0 {
                self.double_pending = true;
                self.next_blink = started + DOUBLE_GAP;
            } else {
                self.double_pending = false;
                self.next_blink =
                    started + Duration::from_millis(self.rng.u64(GAP_MIN_MS..=GAP_MAX_MS));
            }
        }

        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let bob = BOB_PX * (std::f32::consts::TAU * t / BOB_PERIOD_S).sin();
        Pose {
            eye_open: self.eye_open(now),
            bob,
            ..Pose::rest()
        }
    }

    pub fn next_frame(&self, now: Instant) -> Instant {
        now + FRAME
    }

    fn eye_open(&self, now: Instant) -> f32 {
        let Some(start) = self.blink_start else {
            return 1.0;
        };
        let t = now.saturating_duration_since(start);
        if t < CLOSE {
            1.0 - t.as_secs_f32() / CLOSE.as_secs_f32()
        } else if t < CLOSE + OPEN {
            (t - CLOSE).as_secs_f32() / OPEN.as_secs_f32()
        } else {
            1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sample the animator every 10 ms for `secs` seconds.
    fn sample(secs: u64) -> Vec<(f64, Pose)> {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 42);
        (0..secs * 100)
            .map(|i| {
                let now = t0 + Duration::from_millis(i * 10);
                ((i as f64) / 100.0, a.pose(now))
            })
            .collect()
    }

    #[test]
    fn bob_stays_within_two_px() {
        assert!(sample(10).iter().all(|(_, p)| p.bob.abs() <= 2.0));
        assert!(
            sample(10).iter().any(|(_, p)| p.bob.abs() > 1.5),
            "it should actually move"
        );
    }

    #[test]
    fn eyes_open_most_of_the_time() {
        let s = sample(60);
        let open = s.iter().filter(|(_, p)| p.eye_open == 1.0).count();
        let shut = s.iter().filter(|(_, p)| p.eye_open < 0.2).count();
        assert!(
            open as f64 >= 0.9 * s.len() as f64,
            "open {open}/{}",
            s.len()
        );
        assert!(shut >= 8, "only {shut} nearly-closed samples");
    }

    #[test]
    fn blink_gap_in_range() {
        let s = sample(120);
        let starts: Vec<f64> = s
            .windows(2)
            .filter(|w| w[0].1.eye_open == 1.0 && w[1].1.eye_open < 1.0)
            .map(|w| w[1].0)
            .collect();
        assert!(starts.len() >= 15, "too few blinks: {}", starts.len());
        let mut doubles = 0;
        for g in starts.windows(2).map(|w| w[1] - w[0]) {
            if g <= 0.4 {
                doubles += 1;
            } else {
                assert!((2.5..=6.02).contains(&g), "gap {g:.2}s out of range");
            }
        }
        assert!(
            doubles >= 1,
            "expected at least one double blink in 2 minutes"
        );
    }

    #[test]
    fn next_frame_is_about_30fps() {
        let t0 = Instant::now();
        let a = Animator::new(t0, 1);
        assert_eq!(a.next_frame(t0), t0 + Duration::from_millis(33));
    }
}
