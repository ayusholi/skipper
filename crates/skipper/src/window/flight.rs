//! The trip to a window and back: where the robot is at each moment. Pure.

use std::f32::consts::PI;
use std::time::{Duration, Instant};

use crate::render::arm::{Move, PRESS_HIT};

/// One leg, out or home.
pub const LEG: Duration = Duration::from_millis(600);
/// The press on arrival: as long as the arm's press.
pub const PRESS: Duration = Move::Press.length();
/// Most the robot leans, radians.
const LEAN: f32 = 0.28;
/// How high the arc may bulge (physical px).
const MAX_LIFT: f32 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Out,
    Press,
    Home,
    Done,
}

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub phase: Phase,
    pub at: (i32, i32),
    /// Clockwise lean in radians, towards the direction of travel.
    pub tilt: f32,
}

#[derive(Clone, Copy)]
pub struct Flight {
    pub home: (i32, i32),
    pub target: (i32, i32),
    /// Where he takes off from: his home, unless he left from mid-air.
    start: (i32, i32),
    started: Instant,
    /// How long he stays at the target.
    stay: Duration,
}

impl Flight {
    pub fn new(now: Instant, home: (i32, i32), target: (i32, i32)) -> Flight {
        Flight::staying(now, home, target, PRESS)
    }

    /// Out to `target`, stay there for `stay`, and home.
    pub fn staying(now: Instant, home: (i32, i32), target: (i32, i32), stay: Duration) -> Flight {
        Flight {
            home,
            target,
            start: home,
            started: now,
            stay,
        }
    }

    /// Take off from `start` (mid-air) instead of home; he still comes home to the ground.
    pub fn leaving_from(mut self, start: (i32, i32)) -> Flight {
        self.start = start;
        self
    }

    /// Head home from wherever he is now. Already on his way home: no change.
    pub fn come_home(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.started);
        if elapsed < LEG {
            // Turn round where he is: as if he'd arrived here and stayed no time.
            self.target = self.frame(now).at;
            self.started = now.checked_sub(LEG).unwrap_or(now);
            self.stay = Duration::ZERO;
        } else if elapsed < LEG + self.stay {
            self.stay = elapsed - LEG;
        }
    }

    /// When the hand closes on the target: the moment to send the close.
    pub fn hit(&self) -> Instant {
        self.started + LEG + PRESS_HIT
    }

    pub fn frame(&self, now: Instant) -> Frame {
        let elapsed = now.saturating_duration_since(self.started);
        let share = |from: Duration, length: Duration| {
            (elapsed.saturating_sub(from).as_secs_f32() / length.as_secs_f32()).min(1.0)
        };
        let rightward = (self.target.0 - self.start.0).signum() as f32;
        let homeward = (self.target.0 - self.home.0).signum() as f32;
        if elapsed < LEG {
            let t = share(Duration::ZERO, LEG);
            Frame {
                phase: Phase::Out,
                at: arc(self.start, self.target, ease(t)),
                tilt: LEAN * rightward * (PI * t).sin(),
            }
        } else if elapsed < LEG + self.stay {
            // Still: the hand does the pressing, and a dip would pull it off target.
            Frame {
                phase: Phase::Press,
                at: self.target,
                tilt: 0.0,
            }
        } else if elapsed < LEG + self.stay + LEG {
            let t = share(LEG + self.stay, LEG);
            Frame {
                phase: Phase::Home,
                at: arc(self.home, self.target, 1.0 - ease(t)),
                tilt: -LEAN * homeward * (PI * t).sin(),
            }
        } else {
            Frame {
                phase: Phase::Done,
                at: self.home,
                tilt: 0.0,
            }
        }
    }
}

/// The point a share `t` of the way from `a` to `b`, on an upward arc.
fn arc(a: (i32, i32), b: (i32, i32), t: f32) -> (i32, i32) {
    let lift = arc_lift(a, b);
    let (a, b) = ((a.0 as f32, a.1 as f32), (b.0 as f32, b.1 as f32));
    let control = ((a.0 + b.0) / 2.0, a.1.min(b.1) - lift);
    let u = 1.0 - t;
    let curve = |a: f32, c: f32, b: f32| (u * u * a + 2.0 * u * t * c + t * t * b).round() as i32;
    (curve(a.0, control.0, b.0), curve(a.1, control.1, b.1))
}

/// How far the control point of the arc between two points sits above the higher end.
fn arc_lift(a: (i32, i32), b: (i32, i32)) -> f32 {
    (((b.0 - a.0) as f32).hypot((b.1 - a.1) as f32) * 0.25).min(MAX_LIFT)
}

/// How far above the higher end the arc between two points peaks (physical px, rounded up).
pub fn arc_peak(a: (i32, i32), b: (i32, i32)) -> i32 {
    (arc_lift(a, b) / 2.0).ceil() as i32
}

/// Slow, fast, slow.
fn ease(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Frame {
        let t0 = Instant::now();
        Flight::new(t0, (1000, 800), (200, 100)).frame(t0 + Duration::from_millis(ms))
    }

    #[test]
    fn out_press_home_done() {
        assert_eq!((at(0).phase, at(0).at), (Phase::Out, (1000, 800)));
        assert_eq!(at(599).phase, Phase::Out);
        assert_eq!(at(600).phase, Phase::Press);
        assert_eq!(at(600).at.0, 200);
        assert_eq!(at(1199).phase, Phase::Press);
        assert_eq!(at(1200).phase, Phase::Home);
        assert_eq!((at(1800).phase, at(1800).at), (Phase::Done, (1000, 800)));
    }

    #[test]
    fn leans_the_way_it_goes_and_stands_up_at_the_ends() {
        assert!(at(300).tilt < -0.1, "flying left: {}", at(300).tilt);
        assert!(at(1500).tilt > 0.1, "flying right: {}", at(1500).tilt);
        for ms in [0, 700, 1800] {
            assert!(at(ms).tilt.abs() < 0.01, "{ms}: {}", at(ms).tilt);
        }
    }

    #[test]
    fn eases_in_and_arcs_upward() {
        // Slow to start...
        assert!(1000 - at(60).at.0 < 20, "{:?}", at(60).at);
        // ...and above the straight line half way.
        let mid = at(300).at;
        assert!(mid.1 < 450, "{mid:?}");
    }

    #[test]
    fn holds_still_while_the_hand_presses() {
        for ms in [600, 900, 1199] {
            assert_eq!(at(ms).at, (200, 100), "{ms}");
        }
    }

    #[test]
    fn a_long_stay_ends_early_when_called_home() {
        let t0 = Instant::now();
        let mut f = Flight::staying(t0, (1000, 800), (200, 100), Duration::from_secs(10));
        assert_eq!(f.frame(t0 + Duration::from_secs(5)).phase, Phase::Press);
        f.come_home(t0 + Duration::from_secs(5));
        assert_eq!(f.frame(t0 + Duration::from_millis(5100)).phase, Phase::Home);
        assert_eq!(f.frame(t0 + Duration::from_secs(6)).phase, Phase::Done);
    }

    #[test]
    fn called_home_on_the_way_out_turns_round() {
        let t0 = Instant::now();
        let mut f = Flight::staying(t0, (1000, 800), (200, 100), Duration::from_secs(10));
        let mid = f.frame(t0 + Duration::from_millis(300)).at;
        f.come_home(t0 + Duration::from_millis(300));
        let next = f.frame(t0 + Duration::from_millis(310));
        assert_eq!(next.phase, Phase::Home);
        assert!((next.at.0 - mid.0).abs() < 30, "{mid:?} {next:?}");
        let done = t0 + Duration::from_millis(300) + LEG;
        assert_eq!(f.frame(done).phase, Phase::Done);
    }

    #[test]
    fn leaving_from_mid_air_still_comes_home() {
        let t0 = Instant::now();
        let f = Flight::new(t0, (1000, 900), (200, 100)).leaving_from((600, 300));
        assert_eq!(f.frame(t0).at, (600, 300));
        assert_eq!(f.frame(t0 + LEG).at, (200, 100));
        let end = t0 + LEG + PRESS + LEG;
        assert_eq!(
            (f.frame(end).phase, f.frame(end).at),
            (Phase::Done, (1000, 900))
        );
    }

    #[test]
    fn come_home_from_a_leaving_from_flight() {
        let t0 = Instant::now();
        let mut f = Flight::staying(t0, (1000, 900), (200, 100), Duration::from_secs(10))
            .leaving_from((600, 300));
        let cut = t0 + Duration::from_millis(300);
        let before = f.frame(cut).at;
        f.come_home(cut);
        let after = f.frame(cut);
        assert_eq!(after.phase, Phase::Home);
        assert!(
            (after.at.0 - before.0).abs() <= 2 && (after.at.1 - before.1).abs() <= 2,
            "no jump: {before:?} {:?}",
            after.at
        );
        let end = f.frame(cut + LEG);
        assert_eq!((end.phase, end.at), (Phase::Done, (1000, 900)));
    }

    #[test]
    fn hit_falls_inside_the_press() {
        let t0 = Instant::now();
        let f = Flight::new(t0, (1000, 800), (200, 100));
        assert_eq!(f.frame(f.hit()).phase, Phase::Press);
        assert_eq!(f.hit(), t0 + LEG + crate::render::arm::PRESS_HIT);
    }
}
