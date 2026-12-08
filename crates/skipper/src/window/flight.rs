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
/// How far the press dips, and how high the arc may bulge (physical px).
const PRESS_PX: f32 = 10.0;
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
    started: Instant,
}

impl Flight {
    pub fn new(now: Instant, home: (i32, i32), target: (i32, i32)) -> Flight {
        Flight {
            home,
            target,
            started: now,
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
        let rightward = (self.target.0 - self.home.0).signum() as f32;
        if elapsed < LEG {
            let t = share(Duration::ZERO, LEG);
            Frame {
                phase: Phase::Out,
                at: self.along(ease(t)),
                tilt: LEAN * rightward * (PI * t).sin(),
            }
        } else if elapsed < LEG + PRESS {
            let dip = PRESS_PX * (PI * share(LEG, PRESS)).sin();
            Frame {
                phase: Phase::Press,
                at: (self.target.0, self.target.1 + dip.round() as i32),
                tilt: 0.0,
            }
        } else if elapsed < LEG + PRESS + LEG {
            let t = share(LEG + PRESS, LEG);
            Frame {
                phase: Phase::Home,
                at: self.along(1.0 - ease(t)),
                tilt: -LEAN * rightward * (PI * t).sin(),
            }
        } else {
            Frame {
                phase: Phase::Done,
                at: self.home,
                tilt: 0.0,
            }
        }
    }

    /// The point a share `t` of the way from home to target, on an upward arc.
    fn along(&self, t: f32) -> (i32, i32) {
        let (a, b) = (
            (self.home.0 as f32, self.home.1 as f32),
            (self.target.0 as f32, self.target.1 as f32),
        );
        let lift = ((b.0 - a.0).hypot(b.1 - a.1) * 0.25).min(MAX_LIFT);
        let control = ((a.0 + b.0) / 2.0, a.1.min(b.1) - lift);
        let u = 1.0 - t;
        let curve =
            |a: f32, c: f32, b: f32| (u * u * a + 2.0 * u * t * c + t * t * b).round() as i32;
        (curve(a.0, control.0, b.0), curve(a.1, control.1, b.1))
    }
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
    fn the_press_dips_and_returns() {
        let dip = at(600 + 90).at.1;
        assert!(dip > at(600).at.1, "{dip}");
        assert_eq!(at(1199).at.1, 100);
    }

    #[test]
    fn hit_falls_inside_the_press() {
        let t0 = Instant::now();
        let f = Flight::new(t0, (1000, 800), (200, 100));
        assert_eq!(f.frame(f.hit()).phase, Phase::Press);
        assert_eq!(f.hit(), t0 + LEG + crate::render::arm::PRESS_HIT);
    }
}
