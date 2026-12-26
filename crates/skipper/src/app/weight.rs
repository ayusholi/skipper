//! His weight: springs that turn him, tip him as he sets off and brakes, press him down as
//! he lands and whip his antenna. Pure: where he is and where he should face go in, a
//! [`Turn`] comes out. Positions are in logical px.

use std::time::{Duration, Instant};

use crate::render::animation::{self, Turn};
use crate::window::geometry::area_for;

use super::App;

/// Standing about he is turned this much toward the middle of the screen, degrees.
const AT_REST: f32 = 18.0;
/// On the move, or with his back to something: side on, but with his face in view.
const SIDE_ON: f32 = 60.0;
/// The head turns this far after his eyes, and bends this far.
const HEAD_AFTER_EYES: f32 = 35.0;
const NOD: f32 = 8.0;

/// What he's doing, as far as facing goes. `f32`: -1 for left, 1 for right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Facing {
    /// Standing, turned a little that way.
    Rest(f32),
    /// Squarely to us, so his hands land where they should.
    Square,
    Side(f32),
}

/// Where the springs pull him, degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    body: f32,
    head: f32,
    nod: f32,
}

impl Aim {
    /// `look`: where his eyes are, each axis from -1 to 1.
    pub fn new(facing: Facing, look: (f32, f32)) -> Aim {
        let body = match facing {
            Facing::Rest(way) => AT_REST * way,
            Facing::Square => 0.0,
            Facing::Side(way) => SIDE_ON * way,
        };
        let head = match look.0 {
            0.0 => body,
            x => x.clamp(-1.0, 1.0) * HEAD_AFTER_EYES,
        };
        Aim {
            body,
            head,
            nod: look.1.clamp(-1.0, 1.0) * NOD,
        }
    }
}

/// A big turn starts with the head; the body comes once the head is this near, degrees.
const HEAD_FIRST: f32 = 15.0;
const BIG_TURN: f32 = 25.0;
/// His speed and how it changes are read off a point that trails him this stiffly.
const TRAIL_HZ: f32 = 3.5;
/// Harder shoves than this (logical px per second, per second) feel the same.
const SHOVE_MAX: f32 = 620.0;
const LEAN_MAX: f32 = 9.0;
const SQUASH: (f32, f32) = (-0.05, 0.10);
const SWAY_MAX: f32 = 8.0;
const SUBSTEP: f32 = 0.004;

#[derive(Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    /// `k` pulls it to `to`, `c` slows it, `push` shoves it.
    fn step(&mut self, to: f32, (k, c): (f32, f32), push: f32, dt: f32) {
        self.v += ((to - self.x) * k - self.v * c + push) * dt;
        self.x += self.v * dt;
    }

    fn clamp(&mut self, lo: f32, hi: f32) {
        if self.x < lo || self.x > hi {
            self.x = self.x.clamp(lo, hi);
            self.v = 0.0;
        }
    }

    /// At `to`, give or take `near`, and as good as still.
    fn there(&self, to: f32, near: f32) -> bool {
        (self.x - to).abs() < near && self.v.abs() < near * 8.0
    }
}

pub struct Weight {
    last: Instant,
    at: Option<(f32, f32)>,
    /// Where he was at the last step. The window moves in jumps; he goes smoothly between.
    was: Option<(f32, f32)>,
    trail: [Spring; 2],
    body: Spring,
    head: Spring,
    nod: Spring,
    lean: Spring,
    squash: Spring,
    sway: Spring,
    tread: f32,
    settled: bool,
}

impl Weight {
    pub fn new(now: Instant) -> Weight {
        let still = Spring::default();
        Weight {
            last: now,
            at: None,
            was: None,
            trail: [still; 2],
            body: still,
            head: still,
            nod: still,
            lean: still,
            squash: still,
            sway: still,
            tread: 0.0,
            settled: true,
        }
    }

    /// The window moved to `pos` (any origin). `on_wall`: it's going up that turns his tracks.
    pub fn on_moved(&mut self, pos: (f32, f32), on_wall: bool) {
        let Some(prev) = self.at.replace(pos) else {
            // Just where we start: no jolt.
            self.trail = [pos.0, pos.1].map(|x| Spring { x, v: 0.0 });
            return;
        };
        self.tread += if on_wall {
            prev.1 - pos.1
        } else {
            pos.0 - prev.0
        };
        if pos != prev {
            self.settled = false;
        }
    }

    pub fn step(&mut self, now: Instant, aim: Aim) {
        let dt = now.saturating_duration_since(self.last);
        self.last = now;
        self.settled &= self.is_at(aim);
        if self.settled {
            return;
        }
        let dt = dt.min(Duration::from_millis(100)).as_secs_f32();
        let from = self.was.or(self.at).unwrap_or_default();
        let to = self.at.unwrap_or_default();
        let steps = (dt / SUBSTEP).ceil();
        for i in 1..=steps as usize {
            let t = i as f32 / steps;
            let at = [from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t];
            self.substep(aim, at, dt / steps);
        }
        self.was = self.at;
        let still = self.trail[0].v.hypot(self.trail[1].v) < 1.0
            && self
                .at
                .is_none_or(|at| (self.trail[0].x - at.0).hypot(self.trail[1].x - at.1) < 0.1);
        let up =
            self.lean.there(0.0, 0.2) && self.squash.there(0.0, 0.004) && self.sway.there(0.0, 0.2);
        let faces = self.body.there(aim.body, 0.25)
            && self.head.there(aim.head, 0.25)
            && self.nod.there(aim.nod, 0.25);
        if still && up && faces {
            let to = |x| Spring { x, v: 0.0 };
            (self.body, self.head, self.nod) = (to(aim.body), to(aim.head), to(aim.nod));
            (self.lean, self.squash, self.sway) = (to(0.0), to(0.0), to(0.0));
            if let Some(at) = self.at {
                self.trail = [to(at.0), to(at.1)];
            }
            self.settled = true;
        }
    }

    fn is_at(&self, aim: Aim) -> bool {
        (self.body.x, self.head.x, self.nod.x) == (aim.body, aim.head, aim.nod)
    }

    fn substep(&mut self, aim: Aim, at: [f32; 2], h: f32) {
        let mut shove = [0.0; 2];
        // Just enough drag not to swing past, so at a steady speed there is no shove.
        let w = std::f32::consts::TAU * TRAIL_HZ;
        for ((trail, to), shove) in self.trail.iter_mut().zip(at).zip(&mut shove) {
            let before = trail.v;
            trail.step(to, (w * w, 2.0 * w), 0.0, h);
            *shove = ((trail.v - before) / h).clamp(-SHOVE_MAX, SHOVE_MAX);
        }
        let [x, y] = shove;
        self.head.step(aim.head, (190.0, 21.0), 0.0, h);
        let far = (aim.body - self.body.x).abs() > BIG_TURN;
        let waits = far && (aim.head - self.head.x).abs() > HEAD_FIRST;
        let to = if waits { self.body.x } else { aim.body };
        self.body.step(to, (120.0, 17.0), 0.0, h);
        self.nod.step(aim.nod, (120.0, 20.0), 0.0, h);
        // Back as he sets off, forward as he brakes.
        self.lean.step(0.0, (130.0, 11.0), -x * 1.8, h);
        self.lean.clamp(-LEAN_MAX, LEAN_MAX);
        // Down as he lands or pushes off.
        let press = x.abs() * 0.0085 - y * 0.017;
        self.squash.step(0.0, (150.0, 13.0), press, h);
        self.squash.clamp(SQUASH.0, SQUASH.1);
        let whip = -x * 0.9 - self.head.v * 0.5;
        self.sway.step(0.0, (260.0, 7.0), whip, h);
        self.sway.clamp(-SWAY_MAX, SWAY_MAX);
    }

    pub fn turn(&self) -> Turn {
        Turn {
            body: self.body.x,
            head: self.head.x,
            nod: self.nod.x,
            lean: self.lean.x,
            squash: self.squash.x,
            sway: self.sway.x,
            tilt: 0.0,
        }
    }

    /// How far he has rolled to the right, all told.
    pub fn tread(&self) -> f32 {
        self.tread
    }

    /// Nothing left to animate.
    pub fn is_settled(&self) -> bool {
        self.settled
    }
}

/// How often to ask where the middle of the screen is, while he moves.
const LOOK_EVERY: Duration = Duration::from_millis(500);

impl App {
    /// How he stands for what he's doing.
    pub(super) fn facing(&mut self, now: Instant) -> Facing {
        let inward = self.look_inward(now);
        if self.flying() || self.at_desk() {
            // His hand is about to land on something, or his desk is in front of him.
            Facing::Square
        } else if let Some(run) = &self.running {
            run.stands()
        } else if let Some(m) = &self.reflex_move {
            match m.body().facing {
                animation::Facing::Left => Facing::Side(-1.0),
                animation::Facing::Right => Facing::Side(1.0),
            }
        } else {
            Facing::Rest(inward)
        }
    }

    /// Which way the middle of his screen is. Asks X11 only when he has moved, and then
    /// not at every step.
    fn look_inward(&mut self, now: Instant) -> f32 {
        let (Some(x11), Some(robot)) = (&self.x11, &mut self.robot) else {
            return 1.0;
        };
        let due = robot
            .inward_at
            .is_none_or(|(at, when)| at != robot.at && now >= when + LOOK_EVERY);
        if due {
            let me = robot.rect();
            let area = area_for(&x11.work_areas(), &x11.monitors(), me);
            let left = me.x + me.w / 2 < area.x + area.w / 2;
            robot.inward = if left { 1.0 } else { -1.0 };
            robot.inward_at = Some((robot.at, now));
        }
        robot.inward
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: Duration = Duration::from_millis(33);
    const LOOKING_AHEAD: (f32, f32) = (0.0, 0.0);

    struct Run {
        w: Weight,
        t: Instant,
        x: f32,
        y: f32,
    }

    impl Run {
        /// At rest, facing right.
        fn new() -> Run {
            let t = Instant::now();
            let mut w = Weight::new(t);
            w.on_moved((500.0, 300.0), false);
            let mut r = Run {
                w,
                t,
                x: 500.0,
                y: 300.0,
            };
            r.go(Aim::new(Facing::Rest(1.0), LOOKING_AHEAD), (0.0, 0.0), 90);
            assert!(r.w.is_settled());
            r
        }

        /// `frames` frames at `speed` px a second.
        fn go(&mut self, aim: Aim, speed: (f32, f32), frames: usize) -> Vec<Turn> {
            (0..frames)
                .map(|_| {
                    self.t += DT;
                    self.x += speed.0 * DT.as_secs_f32();
                    self.y += speed.1 * DT.as_secs_f32();
                    if speed != (0.0, 0.0) {
                        self.w.on_moved((self.x, self.y), false);
                    }
                    self.w.step(self.t, aim);
                    self.w.turn()
                })
                .collect()
        }
    }

    #[test]
    fn standing_still_changes_nothing() {
        let mut r = Run::new();
        let before = r.w.turn();
        assert_eq!((before.body, before.head), (AT_REST, AT_REST));
        let aim = Aim::new(Facing::Rest(1.0), LOOKING_AHEAD);
        assert!(r.go(aim, (0.0, 0.0), 30).iter().all(|t| *t == before));
        assert_eq!(r.w.tread(), 0.0);
    }

    #[test]
    fn he_leans_back_setting_off_and_forward_braking() {
        for way in [1.0, -1.0] {
            let mut r = Run::new();
            let aim = Aim::new(Facing::Side(way), LOOKING_AHEAD);
            let off = r.go(aim, (220.0 * way, 0.0), 45);
            assert!(off[..8].iter().any(|t| t.lean * way < -3.0), "{off:?}");
            assert!(off[..8].iter().any(|t| t.sway * way < -1.0), "{off:?}");
            // At a steady speed he's upright again.
            assert!(off[44].lean.abs() < 0.5, "{:?}", off[44]);
            let brake = r.go(aim, (0.0, 0.0), 8);
            assert!(brake.iter().any(|t| t.lean * way > 3.0), "{brake:?}");
            assert!((r.w.tread() - way * 220.0 * 45.0 * 0.033).abs() < 1.0);
        }
    }

    #[test]
    fn he_sinks_as_he_lands() {
        let mut r = Run::new();
        let aim = Aim::new(Facing::Rest(1.0), LOOKING_AHEAD);
        r.go(aim, (0.0, 220.0), 20);
        let land = r.go(aim, (0.0, 0.0), 10);
        assert!(land.iter().any(|t| t.squash > 0.02), "{land:?}");
    }

    #[test]
    fn the_head_goes_first() {
        let mut r = Run::new();
        let turn = r.go(Aim::new(Facing::Side(-1.0), LOOKING_AHEAD), (0.0, 0.0), 60);
        let half = |of: fn(&Turn) -> f32| turn.iter().position(|t| of(t) < -20.0).unwrap();
        assert!(half(|t| t.head) + 2 <= half(|t| t.body));
        assert_eq!((turn[59].body, turn[59].head), (-SIDE_ON, -SIDE_ON));
    }

    #[test]
    fn looking_turns_only_the_head_and_no_further_than_it_goes() {
        let mut r = Run::new();
        for x in [-3.0, -1.0] {
            let aim = Aim::new(Facing::Rest(1.0), (x, 1.0));
            let t = *r.go(aim, (0.0, 0.0), 90).last().unwrap();
            assert_eq!((t.body, t.head, t.nod), (AT_REST, -35.0, NOD));
        }
    }

    #[test]
    fn he_is_square_by_the_time_he_presses() {
        let mut r = Run::new();
        r.go(
            Aim::new(Facing::Side(-1.0), LOOKING_AHEAD),
            (-220.0, 0.0),
            60,
        );
        let square = Aim::new(Facing::Square, LOOKING_AHEAD);
        let t = r.go(square, (0.0, 0.0), 25)[24];
        assert!(t.body.abs() < 2.0 && t.lean.abs() < 2.0, "{t:?}");
    }

    #[test]
    fn whatever_happens_he_comes_to_rest_within_bounds() {
        let mut rng = fastrand::Rng::with_seed(3);
        for _ in 0..40 {
            let mut r = Run::new();
            let mut seen = vec![];
            for _ in 0..12 {
                let some = |rng: &mut fastrand::Rng, most: f32| (rng.f32() * 2.0 - 1.0) * most;
                let way = if rng.bool() { 1.0 } else { -1.0 };
                let facing = match rng.u8(0..3) {
                    0 => Facing::Rest(way),
                    1 => Facing::Side(way),
                    _ => Facing::Square,
                };
                let look = (some(&mut rng, 1.0), some(&mut rng, 1.0));
                let speed = (some(&mut rng, 9000.0), some(&mut rng, 9000.0));
                seen.extend(r.go(Aim::new(facing, look), speed, rng.usize(1..9)));
            }
            for t in &seen {
                assert!(
                    t.lean.abs() <= LEAN_MAX && t.sway.abs() <= SWAY_MAX,
                    "{t:?}"
                );
                assert!((SQUASH.0..=SQUASH.1).contains(&t.squash), "{t:?}");
                assert!(t.body.abs() < 75.0 && t.head.abs() < 75.0, "{t:?}");
            }
            r.go(Aim::new(Facing::Rest(-1.0), LOOKING_AHEAD), (0.0, 0.0), 120);
            assert!(r.w.is_settled(), "{:?}", r.w.turn());
            let at_rest = Turn {
                body: -AT_REST,
                head: -AT_REST,
                ..Turn::default()
            };
            assert_eq!(r.w.turn(), at_rest);
        }
    }
}
