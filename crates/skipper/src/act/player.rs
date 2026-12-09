//! Plays an activity script over time: one `Beat` per frame says what the script adds to it.

use std::time::{Duration, Instant};

use super::script::{BodyTo, Effect, Gait, Script, SideName, Speed, Step};
use crate::render::animation::{Body, Expression};
use crate::render::arm::{Move, Side};
use crate::sound::Sound;

/// A `Go` that has not arrived after this long is skipped.
const GO_TIMEOUT: Duration = Duration::from_secs(20);
/// Time to settle back to `Body::NEUTRAL` once the script has run out.
const SETTLE: Duration = Duration::from_millis(300);
/// Most flattened steps one script may expand to (a runaway `repeat` is cut off).
const MAX_ITEMS: usize = 2000;

/// What an activity adds to the frame. None = leave the base pose alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beat {
    pub face: Option<Expression>,
    /// Full body, tweened.
    pub body: Option<Body>,
    /// Moves to start this frame (each fires once).
    pub gestures: Vec<(Side, Move)>,
    /// Cues to play this frame (each fires once).
    pub sounds: Vec<Sound>,
    /// Effects to start this frame (each fires once).
    pub effects: Vec<Effect>,
    /// Window movement wanted now.
    pub travel: Option<Travel>,
    /// Flip which way he faces (fires once).
    pub turn: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Travel {
    ToPlace {
        speed: Speed,
        gait: Gait,
    },
    By {
        dx: f32,
        dy: f32,
        ms: u32,
        gait: Gait,
        offscreen: bool,
    },
}

/// A step with its choices made: no `Random`, no `Repeat`, names resolved.
#[derive(Clone, Debug)]
enum Item {
    Go {
        speed: Speed,
        gait: Gait,
    },
    Nudge {
        dx: f32,
        dy: f32,
        ms: u32,
        gait: Gait,
        offscreen: bool,
    },
    Face {
        expression: Option<Expression>,
        ms: u32,
    },
    Gestures(Vec<(Side, Move)>),
    Sound(Sound),
    Effect(Effect),
    Body {
        ms: u32,
        to: BodyTo,
    },
    Wait {
        ms: u32,
    },
    Turn,
}

pub struct Player {
    items: Vec<Item>,
    cursor: usize,
    /// Whether the item at `cursor` has been entered.
    entered: bool,
    /// When the current item started (or, between items, when the next one will).
    at: Instant,
    face: Option<Expression>,
    /// The body tween: `from` to `to` over `dur` starting at `start`.
    tween: Tween,
    body_touched: bool,
    settling: bool,
    finished: bool,
}

#[derive(Clone, Copy)]
struct Tween {
    from: Body,
    to: Body,
    start: Instant,
    dur: Duration,
}

impl Tween {
    fn value(&self, now: Instant) -> Body {
        let t = if self.dur.is_zero() {
            1.0
        } else {
            let done = now.saturating_duration_since(self.start).as_secs_f32();
            (done / self.dur.as_secs_f32()).clamp(0.0, 1.0)
        };
        if t >= 1.0 {
            return self.to;
        }
        let s = t * t * (3.0 - 2.0 * t);
        let mix = |a: f32, b: f32| a + (b - a) * s;
        Body {
            facing: self.from.facing,
            head_tilt: mix(self.from.head_tilt, self.to.head_tilt),
            crouch: mix(self.from.crouch, self.to.crouch),
            lean: mix(self.from.lean, self.to.lean),
            hop: mix(self.from.hop, self.to.hop),
            spin: mix(self.from.spin, self.to.spin),
            lie: mix(self.from.lie, self.to.lie),
            jolt: mix(self.from.jolt, self.to.jolt),
            tread_speed: mix(self.from.tread_speed, self.to.tread_speed),
        }
    }

    fn ends(&self) -> Instant {
        self.start + self.dur
    }
}

impl Player {
    /// Random and Repeat are expanded here, with `seed`.
    pub fn new(script: &Script, start: Instant, seed: u64) -> Player {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut items = Vec::new();
        flatten(&script.steps, &mut rng, &mut items);
        Player {
            items,
            cursor: 0,
            entered: false,
            at: start,
            face: None,
            tween: Tween {
                from: Body::NEUTRAL,
                to: Body::NEUTRAL,
                start,
                dur: Duration::ZERO,
            },
            body_touched: false,
            settling: false,
            finished: false,
        }
    }

    /// Call every frame. `arrived` = the window reached the travel target (the app tells it).
    pub fn step(&mut self, now: Instant, arrived: bool) -> Beat {
        let mut beat = Beat::default();
        if self.finished {
            return beat;
        }
        while self.cursor < self.items.len() {
            let just_entered = !self.entered;
            if just_entered {
                self.entered = true;
                self.enter(&mut beat);
            }
            let ms = match &self.items[self.cursor] {
                Item::Go { speed, gait } => {
                    let (speed, gait) = (*speed, *gait);
                    // `arrived` may be stale on the frame the Go starts: ignore it then.
                    let give_up = now.saturating_duration_since(self.at) >= GO_TIMEOUT;
                    if !just_entered && (arrived || give_up) {
                        self.at = now;
                        self.advance();
                        continue;
                    }
                    beat.travel = Some(Travel::ToPlace { speed, gait });
                    break;
                }
                Item::Nudge { ms, .. } | Item::Face { ms, .. } | Item::Body { ms, .. } => *ms,
                Item::Wait { ms } => *ms,
                Item::Gestures(_) | Item::Sound(_) | Item::Effect(_) | Item::Turn => {
                    self.advance();
                    continue;
                }
            };
            let end = self.at + Duration::from_millis(u64::from(ms));
            if now < end {
                break;
            }
            self.at = end;
            if matches!(self.items[self.cursor], Item::Face { .. }) {
                self.face = None;
            }
            self.advance();
        }

        if self.cursor >= self.items.len() {
            if !self.settling {
                self.settling = true;
                if self.body_touched {
                    self.tween = Tween {
                        from: self.tween.to,
                        to: Body {
                            facing: self.tween.to.facing,
                            ..Body::NEUTRAL
                        },
                        start: self.at,
                        dur: SETTLE,
                    };
                }
            }
            if !self.body_touched || now >= self.tween.ends() {
                self.finished = true;
            }
        }

        beat.face = self.face;
        if self.body_touched {
            beat.body = Some(self.tween.value(now));
        }
        beat
    }

    pub fn done(&self) -> bool {
        self.finished
    }

    fn advance(&mut self) {
        self.cursor += 1;
        self.entered = false;
    }

    /// Start the item at the cursor: set the face, begin the tween, queue the one-shots.
    fn enter(&mut self, beat: &mut Beat) {
        match &self.items[self.cursor] {
            Item::Go { .. } | Item::Wait { .. } => {}
            Item::Turn => beat.turn = true,
            Item::Nudge {
                dx,
                dy,
                ms,
                gait,
                offscreen,
            } => {
                beat.travel = Some(Travel::By {
                    dx: *dx,
                    dy: *dy,
                    ms: *ms,
                    gait: *gait,
                    offscreen: *offscreen,
                });
            }
            Item::Face { expression, .. } => self.face = *expression,
            Item::Gestures(list) => beat.gestures.extend(list.iter().copied()),
            Item::Sound(s) => beat.sounds.push(*s),
            Item::Effect(e) => beat.effects.push(*e),
            Item::Body { ms, to } => {
                let from = self.tween.to;
                self.tween = Tween {
                    from,
                    to: Body {
                        facing: from.facing,
                        head_tilt: to.head_tilt.unwrap_or(from.head_tilt),
                        crouch: to.crouch.unwrap_or(from.crouch),
                        lean: to.lean.unwrap_or(from.lean),
                        hop: to.hop.unwrap_or(from.hop),
                        spin: to.spin.unwrap_or(from.spin),
                        lie: to.lie.unwrap_or(from.lie),
                        jolt: to.jolt.unwrap_or(from.jolt),
                        tread_speed: from.tread_speed,
                    },
                    start: self.at,
                    dur: Duration::from_millis(u64::from(*ms)),
                };
                self.body_touched = true;
            }
        }
    }
}

fn side(name: SideName, rng: &mut fastrand::Rng) -> Side {
    match name {
        SideName::Left => Side::Left,
        SideName::Right => Side::Right,
        SideName::Any if rng.bool() => Side::Left,
        SideName::Any => Side::Right,
    }
}

/// Expand `steps` into flat items. Bad names are logged and skipped.
fn flatten(steps: &[Step], rng: &mut fastrand::Rng, out: &mut Vec<Item>) {
    for step in steps {
        if out.len() >= MAX_ITEMS {
            log!("activity script: too long, cut at {MAX_ITEMS} steps");
            return;
        }
        match step {
            Step::Go { speed, facing } => out.push(Item::Go {
                speed: *speed,
                gait: *facing,
            }),
            Step::Nudge {
                dx,
                dy,
                ms,
                facing,
                offscreen,
            } => out.push(Item::Nudge {
                dx: *dx,
                dy: *dy,
                ms: *ms,
                gait: *facing,
                offscreen: *offscreen,
            }),
            Step::Face { expression, ms } => {
                let expression = if expression == "keep" {
                    None
                } else if let Some(e) = Expression::from_name(expression) {
                    Some(e)
                } else {
                    log!("activity script: unknown face {expression}, skipped");
                    continue;
                };
                out.push(Item::Face {
                    expression,
                    ms: *ms,
                });
            }
            Step::Arm { side: name, r#move } => match Move::from_name(r#move) {
                Some(m) => out.push(Item::Gestures(vec![(side(*name, rng), m)])),
                None => log!("activity script: unknown move {}, skipped", r#move),
            },
            Step::Arms { left, right } => match (Move::from_name(left), Move::from_name(right)) {
                (Some(l), Some(r)) => {
                    out.push(Item::Gestures(vec![(Side::Left, l), (Side::Right, r)]))
                }
                _ => log!("activity script: unknown arm move {left}/{right}, skipped"),
            },
            Step::Body { ms, .. } => {
                if let Some(to) = step.body_to() {
                    out.push(Item::Body { ms: *ms, to });
                }
            }
            Step::Sound { cue } => match Sound::from_name(cue) {
                Some(s) => out.push(Item::Sound(s)),
                None => log!("activity script: unknown sound {cue}, skipped"),
            },
            Step::Effect { name } => match Effect::from_name(name) {
                Some(e) => out.push(Item::Effect(e)),
                None => log!("activity script: unknown effect {name}, skipped"),
            },
            Step::Wait { ms } => out.push(Item::Wait { ms: *ms }),
            Step::Turn => out.push(Item::Turn),
            Step::Repeat { times, steps } => {
                for _ in 0..*times {
                    if out.len() >= MAX_ITEMS {
                        break;
                    }
                    flatten(steps, rng, out);
                }
            }
            Step::Random { of } => {
                if !of.is_empty() {
                    flatten(&of[rng.usize(..of.len())], rng, out);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn script(steps: Vec<Step>) -> Script {
        Script {
            id: "t".into(),
            quiet_ok: false,
            steps,
        }
    }

    fn face(name: &str, ms: u32) -> Step {
        Step::Face {
            expression: name.into(),
            ms,
        }
    }

    fn body(ms: u32, crouch: f32) -> Step {
        Step::Body {
            ms,
            head_tilt: None,
            crouch: Some(crouch),
            lean: None,
            hop: None,
            spin: None,
            lie: None,
            jolt: None,
        }
    }

    fn go() -> Step {
        Step::Go {
            speed: Speed::Walk,
            facing: Gait::Forward,
        }
    }

    #[test]
    fn steps_run_in_order() {
        let t0 = Instant::now();
        let mut p = Player::new(
            &script(vec![
                face("alert", 100),
                Step::Wait { ms: 100 },
                face("idle", 100),
            ]),
            t0,
            1,
        );
        assert_eq!(p.step(t0, false).face, Some(Expression::Alert));
        assert_eq!(p.step(t0 + ms(99), false).face, Some(Expression::Alert));
        assert_eq!(p.step(t0 + ms(100), false).face, None);
        assert_eq!(p.step(t0 + ms(199), false).face, None);
        assert_eq!(p.step(t0 + ms(200), false).face, Some(Expression::Idle));
        assert!(!p.done());
        assert_eq!(p.step(t0 + ms(300), false).face, None);
        assert!(p.done());
    }

    #[test]
    fn face_keep_leaves_face_but_takes_time() {
        let t0 = Instant::now();
        let mut p = Player::new(&script(vec![face("keep", 100), face("alert", 50)]), t0, 1);
        assert_eq!(p.step(t0, false).face, None);
        assert_eq!(p.step(t0 + ms(99), false).face, None);
        assert_eq!(p.step(t0 + ms(100), false).face, Some(Expression::Alert));
    }

    #[test]
    fn go_waits_for_arrival() {
        let t0 = Instant::now();
        let mut p = Player::new(&script(vec![go(), face("alert", 100)]), t0, 1);
        for t in [0, 1000, 5000] {
            let b = p.step(t0 + ms(t), false);
            assert!(matches!(b.travel, Some(Travel::ToPlace { .. })));
            assert_eq!(b.face, None);
        }
        // A stale `arrived` on the very first frame does not skip the Go.
        let mut q = Player::new(&script(vec![go(), face("alert", 100)]), t0, 1);
        assert!(q.step(t0, true).travel.is_some());
        let b = p.step(t0 + ms(6000), true);
        assert_eq!(b.travel, None);
        assert_eq!(b.face, Some(Expression::Alert));
        // The next step times from the arrival.
        assert_eq!(p.step(t0 + ms(6100), false).face, None);
        assert!(p.done());
    }

    #[test]
    fn go_gives_up_after_20s() {
        let t0 = Instant::now();
        let mut p = Player::new(&script(vec![go(), face("alert", 100)]), t0, 1);
        p.step(t0, false);
        let b = p.step(t0 + ms(19_999), false);
        assert!(b.travel.is_some());
        let b = p.step(t0 + ms(20_000), false);
        assert_eq!(b.travel, None);
        assert_eq!(b.face, Some(Expression::Alert));
    }

    #[test]
    fn nudge_travels_once_then_waits() {
        let t0 = Instant::now();
        let mut p = Player::new(
            &script(vec![
                Step::Nudge {
                    dx: 10.0,
                    dy: -2.0,
                    ms: 200,
                    facing: Gait::Side,
                    offscreen: true,
                },
                face("alert", 50),
            ]),
            t0,
            1,
        );
        assert_eq!(
            p.step(t0, false).travel,
            Some(Travel::By {
                dx: 10.0,
                dy: -2.0,
                ms: 200,
                gait: Gait::Side,
                offscreen: true
            })
        );
        assert_eq!(p.step(t0 + ms(100), false).travel, None);
        assert_eq!(p.step(t0 + ms(199), false).face, None);
        assert_eq!(p.step(t0 + ms(200), false).face, Some(Expression::Alert));
    }

    #[test]
    fn body_tweens_and_returns_to_neutral() {
        let t0 = Instant::now();
        let mut p = Player::new(&script(vec![body(400, 1.0)]), t0, 1);
        assert_eq!(p.step(t0, false).body.unwrap().crouch, 0.0);
        let mid = p.step(t0 + ms(200), false).body.unwrap().crouch;
        assert!((mid - 0.5).abs() < 1e-5, "{mid}");
        assert_eq!(p.step(t0 + ms(400), false).body.unwrap().crouch, 1.0);
        assert!(!p.done());
        // The 300 ms settle: halfway back is 0.5 again.
        let back = p.step(t0 + ms(550), false).body.unwrap().crouch;
        assert!((back - 0.5).abs() < 1e-5, "{back}");
        assert!(!p.done());
        let end = p.step(t0 + ms(700), false);
        assert_eq!(end.body, Some(Body::NEUTRAL));
        assert!(p.done());
    }

    #[test]
    fn body_none_fields_keep_their_value() {
        let t0 = Instant::now();
        let mut p = Player::new(
            &script(vec![
                body(100, 0.8),
                Step::Body {
                    ms: 100,
                    head_tilt: Some(10.0),
                    crouch: None,
                    lean: None,
                    hop: None,
                    spin: None,
                    lie: None,
                    jolt: None,
                },
            ]),
            t0,
            1,
        );
        p.step(t0, false);
        let b = p.step(t0 + ms(200), false).body.unwrap();
        assert_eq!(b.crouch, 0.8);
        assert_eq!(b.head_tilt, 10.0);
    }

    #[test]
    fn script_without_body_never_touches_it() {
        let t0 = Instant::now();
        let mut p = Player::new(&script(vec![Step::Wait { ms: 10 }]), t0, 1);
        assert_eq!(p.step(t0, false).body, None);
        assert_eq!(p.step(t0 + ms(10), false).body, None);
        assert!(p.done());
    }

    #[test]
    fn gestures_and_sounds_fire_once() {
        let t0 = Instant::now();
        let mut p = Player::new(
            &script(vec![
                Step::Arm {
                    side: SideName::Left,
                    r#move: "tap".into(),
                },
                Step::Arms {
                    left: "tap".into(),
                    right: "press".into(),
                },
                Step::Sound {
                    cue: "chirp".into(),
                },
                Step::Wait { ms: 100 },
            ]),
            t0,
            1,
        );
        let b = p.step(t0, false);
        assert_eq!(
            b.gestures,
            vec![
                (Side::Left, Move::Tap),
                (Side::Left, Move::Tap),
                (Side::Right, Move::Press)
            ]
        );
        assert_eq!(b.sounds, vec![Sound::Chirp]);
        let b = p.step(t0 + ms(50), false);
        assert!(b.gestures.is_empty() && b.sounds.is_empty());
    }

    fn random_script() -> Script {
        script(vec![Step::Random {
            of: (0..8).map(|i| vec![face("alert", 100 + i)]).collect(),
        }])
    }

    fn picked(seed: u64) -> Vec<Item> {
        let mut out = Vec::new();
        flatten(
            &random_script().steps,
            &mut fastrand::Rng::with_seed(seed),
            &mut out,
        );
        out
    }

    #[test]
    fn random_picks_one_branch_and_is_seeded() {
        let a = picked(7);
        assert_eq!(a.len(), 1);
        assert_eq!(format!("{a:?}"), format!("{:?}", picked(7)));
        assert!(
            (0..20).any(|s| format!("{:?}", picked(s)) != format!("{a:?}")),
            "seeds should reach different branches"
        );
    }

    #[test]
    fn repeat_repeats() {
        let t0 = Instant::now();
        let mut p = Player::new(
            &script(vec![Step::Repeat {
                times: 3,
                steps: vec![
                    Step::Sound {
                        cue: "chirp".into(),
                    },
                    Step::Wait { ms: 100 },
                ],
            }]),
            t0,
            1,
        );
        let mut chirps = 0;
        for t in (0..=300).step_by(50) {
            chirps += p.step(t0 + ms(t), false).sounds.len();
        }
        assert_eq!(chirps, 3);
        assert!(p.done());
    }

    #[test]
    fn bad_names_are_skipped() {
        let t0 = Instant::now();
        let mut p = Player::new(
            &script(vec![face("nope", 100), Step::Sound { cue: "nope".into() }]),
            t0,
            1,
        );
        assert_eq!(p.step(t0, false), Beat::default());
        assert!(p.done());
    }

    #[test]
    fn effect_fires_once() {
        let t0 = Instant::now();
        let mut p = Player::new(
            &script(vec![
                Step::Effect {
                    name: "bolt".into(),
                },
                Step::Wait { ms: 100 },
            ]),
            t0,
            1,
        );
        assert_eq!(p.step(t0, false).effects, vec![Effect::Bolt]);
        assert!(p.step(t0 + ms(50), false).effects.is_empty());
        assert!(p.step(t0 + ms(150), false).effects.is_empty());
    }

    #[test]
    fn unknown_effect_is_skipped() {
        let t0 = Instant::now();
        let mut p = Player::new(
            &script(vec![Step::Effect {
                name: "confetti".into(),
            }]),
            t0,
            1,
        );
        assert_eq!(p.step(t0, false), Beat::default());
        assert!(p.done());
    }

    #[test]
    fn jolt_tweens_and_settles() {
        let t0 = Instant::now();
        let step = Step::Body {
            ms: 100,
            head_tilt: None,
            crouch: None,
            lean: None,
            hop: None,
            spin: None,
            lie: None,
            jolt: Some(4.0),
        };
        let mut p = Player::new(&script(vec![step]), t0, 1);
        p.step(t0, false);
        let mid = p.step(t0 + ms(50), false).body.unwrap().jolt;
        assert!((mid - 2.0).abs() < 1e-5, "{mid}");
        assert_eq!(p.step(t0 + ms(100), false).body.unwrap().jolt, 4.0);
        assert_eq!(p.step(t0 + ms(400), false).body.unwrap().jolt, 0.0);
        assert!(p.done());
    }

    #[test]
    fn turn_fires_once() {
        let t0 = Instant::now();
        let mut p = Player::new(&script(vec![Step::Turn, face("alert", 100)]), t0, 1);
        assert!(p.step(t0, false).turn);
        assert!(!p.step(t0 + ms(10), false).turn);
    }
}
