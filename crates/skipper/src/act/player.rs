//! Plays an activity script over time: one `Beat` per frame says what the script adds to it.

use std::time::{Duration, Instant};

use skipper_protocol::Place;

use super::script::{BodyTo, Effect, Gait, Script, SideName, Speed, Step, Way};
use crate::render::animation::{Body, Expression};
use crate::render::arm::{ArmPose, Move, Side};
use crate::render::gear::{Placed, Spot, Thing};
use crate::sound::Sound;

/// A `Go` that has not arrived after this long is skipped.
const GO_TIMEOUT: Duration = Duration::from_secs(20);
/// Time to settle back to `Body::NEUTRAL` once the script has run out.
const SETTLE: Duration = Duration::from_millis(300);
/// An arm kept out folds away in this long.
const FOLD: Duration = Duration::from_millis(200);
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
    /// Change which way he faces (fires once).
    pub turn: Option<Way>,
    /// Arms kept out by `reach`, left then right.
    pub arms: [Option<ArmPose>; 2],
    /// The things that are out now, those brought out first in front of the list.
    pub gear: Vec<Placed>,
    /// Say the line now (fires once).
    pub say: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Travel {
    ToPlace {
        /// None: the place the activity was given.
        to: Option<Place>,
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
        to: Option<Place>,
        speed: Speed,
        gait: Gait,
    },
    Nudge {
        dx: f32,
        dy: f32,
        ms: u32,
        gait: Gait,
        offscreen: bool,
        along: bool,
    },
    Face {
        expression: Option<Expression>,
        ms: u32,
        along: bool,
    },
    Gestures(Vec<(Side, Move)>),
    Sound(Sound),
    Effect(Effect),
    Body {
        ms: u32,
        to: BodyTo,
        along: bool,
    },
    Wait {
        ms: u32,
    },
    Turn(Way),
    /// Each side's arm fully out, at these angles.
    Reach {
        sides: Vec<Side>,
        shoulder: f32,
        elbow: f32,
        grip: f32,
        ms: u32,
        along: bool,
    },
    LetGo,
    Prop {
        thing: Thing,
        n: u8,
        to: PropTo,
        ms: u32,
        along: bool,
    },
    PutAway {
        thing: Thing,
        n: u8,
    },
    AwaitClick {
        ms: u32,
        then: Vec<Item>,
        otherwise: Vec<Item>,
    },
    Say,
}

/// What a `Prop` step says about its thing. None: as it was.
#[derive(Clone, Copy, Debug)]
struct PropTo {
    at: Option<Spot>,
    x: Option<f32>,
    y: Option<f32>,
    turn: Option<f32>,
    size: Option<f32>,
    mark: Option<u16>,
    arc: f32,
}

/// Something on its way from one state to another.
#[derive(Clone, Copy)]
struct Shift<T> {
    from: T,
    to: T,
    start: Instant,
    dur: Duration,
    /// How far up it flies on the way.
    arc: f32,
}

impl<T: Copy> Shift<T> {
    /// How far along it is, 0..=1.
    fn part(&self, now: Instant) -> f32 {
        if self.dur.is_zero() {
            return 1.0;
        }
        let done = now.saturating_duration_since(self.start).as_secs_f32();
        (done / self.dur.as_secs_f32()).clamp(0.0, 1.0)
    }

    fn ends(&self) -> Instant {
        self.start + self.dur
    }
}

impl Shift<ArmPose> {
    fn value(&self, now: Instant) -> ArmPose {
        let t = self.part(now);
        let s = t * t * (3.0 - 2.0 * t);
        let mix = |a: f32, b: f32| a + (b - a) * s;
        ArmPose {
            side: self.to.side,
            out: mix(self.from.out, self.to.out),
            shoulder: mix(self.from.shoulder, self.to.shoulder),
            elbow: mix(self.from.elbow, self.to.elbow),
            grip: mix(self.from.grip, self.to.grip),
        }
    }
}

impl Shift<Placed> {
    fn value(&self, now: Instant) -> Placed {
        let t = self.part(now);
        // What flies goes at an even pace; what is moved by hand sets off and stops softly.
        let s = if self.arc == 0.0 {
            t * t * (3.0 - 2.0 * t)
        } else {
            t
        };
        let mix = |a: f32, b: f32| a + (b - a) * s;
        Placed {
            x: mix(self.from.x, self.to.x),
            y: mix(self.from.y, self.to.y) - self.arc * 4.0 * t * (1.0 - t),
            turn: mix(self.from.turn, self.to.turn),
            size: mix(self.from.size, self.to.size),
            ..self.to
        }
    }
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
    arms: [Option<Shift<ArmPose>>; 2],
    gear: Vec<Shift<Placed>>,
    /// He was clicked while he waited for it.
    clicked: bool,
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
            flip: mix(self.from.flip, self.to.flip),
            lie: mix(self.from.lie, self.to.lie),
            jolt: mix(self.from.jolt, self.to.jolt),
            cable: mix(self.from.cable, self.to.cable),
            head_turn: mix(self.from.head_turn, self.to.head_turn),
            nod: mix(self.from.nod, self.to.nod),
            aloft: mix(self.from.aloft, self.to.aloft),
            tread_speed: mix(self.from.tread_speed, self.to.tread_speed),
        }
    }

    fn ends(&self) -> Instant {
        self.start + self.dur
    }

    /// Where he is at `at` and where he was heading, with the turns he has done taken off
    /// both, so he doesn't unwind them.
    fn hand_over(&self, at: Instant) -> (Body, Body) {
        let (mut from, mut to) = (self.value(at), self.to);
        let (spun, flipped) = (from.spin.trunc(), from.flip.trunc());
        for b in [&mut from, &mut to] {
            b.spin -= spun;
            b.flip -= flipped;
        }
        (from, to)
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
            arms: [None; 2],
            gear: Vec::new(),
            clicked: false,
            settling: false,
            finished: false,
        }
    }

    /// Whether a click on him is what he's waiting for now.
    pub fn awaits_click(&self) -> bool {
        self.entered && matches!(self.items.get(self.cursor), Some(Item::AwaitClick { .. }))
    }

    /// He was clicked. True if the script takes it.
    pub fn click(&mut self) -> bool {
        self.clicked = self.awaits_click();
        self.clicked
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
                Item::Go { to, speed, gait } => {
                    let (to, speed, gait) = (*to, *speed, *gait);
                    // `arrived` may be stale on the frame the Go starts: ignore it then.
                    let give_up = now.saturating_duration_since(self.at) >= GO_TIMEOUT;
                    if !just_entered && (arrived || give_up) {
                        self.at = now;
                        self.advance();
                        continue;
                    }
                    beat.travel = Some(Travel::ToPlace { to, speed, gait });
                    break;
                }
                Item::AwaitClick { ms, .. } => {
                    let end = self.at + Duration::from_millis(u64::from(*ms));
                    let clicked = std::mem::take(&mut self.clicked);
                    if !clicked && now < end {
                        break;
                    }
                    self.at = if clicked { now } else { end };
                    let gone =
                        std::mem::replace(&mut self.items[self.cursor], Item::Wait { ms: 0 });
                    if let Item::AwaitClick {
                        then, otherwise, ..
                    } = gone
                    {
                        let next = self.cursor + 1;
                        let branch = if clicked { then } else { otherwise };
                        self.items.splice(next..next, branch);
                    }
                    self.advance();
                    continue;
                }
                Item::Nudge { along: true, .. }
                | Item::Face { along: true, .. }
                | Item::Body { along: true, .. }
                | Item::Reach { along: true, .. }
                | Item::Prop { along: true, .. } => {
                    self.advance();
                    continue;
                }
                Item::Nudge { ms, .. }
                | Item::Face { ms, .. }
                | Item::Body { ms, .. }
                | Item::Reach { ms, .. }
                | Item::Prop { ms, .. }
                | Item::Wait { ms } => *ms,
                Item::Gestures(_)
                | Item::Sound(_)
                | Item::Effect(_)
                | Item::Turn(_)
                | Item::LetGo
                | Item::PutAway { .. }
                | Item::Say => {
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
                self.face = None;
                self.gear.clear();
                self.let_go();
                if self.body_touched {
                    let (from, _) = self.tween.hand_over(self.at);
                    self.tween = Tween {
                        from,
                        to: Body {
                            facing: from.facing,
                            ..Body::NEUTRAL
                        },
                        start: self.at,
                        dur: SETTLE,
                    };
                }
            }
            let folded = self.arms.iter().flatten().all(|a| now >= a.ends());
            if folded && (!self.body_touched || now >= self.tween.ends()) {
                self.finished = true;
            }
        }

        beat.face = self.face;
        if self.body_touched {
            beat.body = Some(self.tween.value(now));
        }
        beat.arms = self.arms.map(|a| {
            let arm = a?.value(now);
            (arm.out > 0.0).then_some(arm)
        });
        beat.gear = self.gear.iter().map(|g| g.value(now)).collect();
        beat
    }

    /// Fold away the arms that were kept out.
    fn let_go(&mut self) {
        for arm in self.arms.iter_mut().flatten() {
            let from = arm.value(self.at);
            *arm = Shift {
                from,
                to: ArmPose { out: 0.0, ..from },
                start: self.at,
                dur: FOLD,
                arc: 0.0,
            };
        }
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
            // A click from before he held his hand out doesn't count.
            Item::AwaitClick { .. } => self.clicked = false,
            Item::Turn(way) => beat.turn = Some(*way),
            Item::Say => beat.say = true,
            Item::LetGo => self.let_go(),
            Item::PutAway { thing, n } => {
                self.gear.retain(|g| (g.to.thing, g.to.n) != (*thing, *n));
            }
            Item::Reach {
                sides,
                shoulder,
                elbow,
                grip,
                ms,
                ..
            } => {
                for &side in sides {
                    let to = ArmPose {
                        side,
                        out: 1.0,
                        shoulder: *shoulder,
                        elbow: *elbow,
                        grip: *grip,
                    };
                    let slot = &mut self.arms[side.index()];
                    // From the port it slides straight out to where it's wanted.
                    let from = slot
                        .map(|arm| arm.value(self.at))
                        .filter(|arm| arm.out > 0.0)
                        .unwrap_or(ArmPose { out: 0.0, ..to });
                    *slot = Some(Shift {
                        from,
                        to,
                        start: self.at,
                        dur: Duration::from_millis(u64::from(*ms)),
                        arc: 0.0,
                    });
                }
            }
            Item::Prop {
                thing, n, to, ms, ..
            } => {
                let mine = |g: &Shift<Placed>| (g.to.thing, g.to.n) == (*thing, *n);
                let i = self.gear.iter().position(mine);
                let was = i.map(|i| (self.gear[i].value(self.at), self.gear[i].to));
                let (from, last) = was.unwrap_or_else(|| {
                    let new = Placed::new(*thing, *n);
                    (new, new)
                });
                let next = Placed {
                    at: to.at.unwrap_or(last.at),
                    x: to.x.unwrap_or(last.x),
                    y: to.y.unwrap_or(last.y),
                    turn: to.turn.unwrap_or(last.turn),
                    size: to.size.unwrap_or(last.size),
                    mark: to.mark.unwrap_or(last.mark),
                    ..last
                };
                // Brought out, or put into another hand, it's there at once.
                let from = if was.is_none() || from.at != next.at {
                    next
                } else {
                    from
                };
                let shift = Shift {
                    from,
                    to: next,
                    start: self.at,
                    dur: Duration::from_millis(u64::from(*ms)),
                    arc: to.arc,
                };
                match i {
                    Some(i) => self.gear[i] = shift,
                    None => self.gear.push(shift),
                }
            }
            Item::Nudge {
                dx,
                dy,
                ms,
                gait,
                offscreen,
                ..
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
            Item::Body { ms, to, .. } => {
                let (from, was) = self.tween.hand_over(self.at);
                self.tween = Tween {
                    from,
                    to: Body {
                        facing: from.facing,
                        head_tilt: to.head_tilt.unwrap_or(was.head_tilt),
                        crouch: to.crouch.unwrap_or(was.crouch),
                        lean: to.lean.unwrap_or(was.lean),
                        hop: to.hop.unwrap_or(was.hop),
                        spin: to.spin.unwrap_or(was.spin),
                        flip: to.flip.unwrap_or(was.flip),
                        lie: to.lie.unwrap_or(was.lie),
                        jolt: to.jolt.unwrap_or(was.jolt),
                        cable: to.cable.unwrap_or(was.cable),
                        head_turn: to.head_turn.unwrap_or(was.head_turn),
                        nod: to.nod.unwrap_or(was.nod),
                        aloft: to.aloft.unwrap_or(was.aloft),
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

fn sides(name: SideName, rng: &mut fastrand::Rng) -> Vec<Side> {
    match name {
        SideName::Left => vec![Side::Left],
        SideName::Right => vec![Side::Right],
        SideName::Any if rng.bool() => vec![Side::Left],
        SideName::Any => vec![Side::Right],
        SideName::Both => Side::BOTH.to_vec(),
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
            Step::Go { to, speed, facing } => out.push(Item::Go {
                to: *to,
                speed: *speed,
                gait: *facing,
            }),
            Step::Nudge {
                dx,
                dy,
                ms,
                facing,
                offscreen,
                along,
            } => out.push(Item::Nudge {
                dx: *dx,
                dy: *dy,
                ms: *ms,
                gait: *facing,
                offscreen: *offscreen,
                along: *along,
            }),
            Step::Face {
                expression,
                ms,
                along,
            } => {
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
                    along: *along,
                });
            }
            Step::Arm { side: name, r#move } => match Move::from_name(r#move) {
                Some(m) => {
                    let sides = sides(*name, rng);
                    out.push(Item::Gestures(sides.into_iter().map(|s| (s, m)).collect()));
                }
                None => log!("activity script: unknown move {}, skipped", r#move),
            },
            Step::Arms { left, right } => match (Move::from_name(left), Move::from_name(right)) {
                (Some(l), Some(r)) => {
                    out.push(Item::Gestures(vec![(Side::Left, l), (Side::Right, r)]))
                }
                _ => log!("activity script: unknown arm move {left}/{right}, skipped"),
            },
            Step::Body { ms, along, .. } => {
                if let Some(to) = step.body_to() {
                    let (ms, along) = (*ms, *along);
                    out.push(Item::Body { ms, to, along });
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
            Step::Turn { to } => out.push(Item::Turn(*to)),
            Step::Reach {
                side,
                shoulder,
                elbow,
                grip,
                ms,
                along,
            } => out.push(Item::Reach {
                sides: sides(*side, rng),
                shoulder: *shoulder,
                elbow: *elbow,
                grip: *grip,
                ms: *ms,
                along: *along,
            }),
            Step::LetGo => out.push(Item::LetGo),
            Step::Prop {
                thing,
                n,
                at,
                x,
                y,
                turn,
                size,
                mark,
                arc,
                ms,
                along,
            } => out.push(Item::Prop {
                thing: *thing,
                n: *n,
                to: PropTo {
                    at: *at,
                    x: *x,
                    y: *y,
                    turn: *turn,
                    size: *size,
                    mark: *mark,
                    arc: *arc,
                },
                ms: *ms,
                along: *along,
            }),
            Step::PutAway { thing, n } => out.push(Item::PutAway {
                thing: *thing,
                n: *n,
            }),
            Step::AwaitClick {
                ms,
                then,
                otherwise,
            } => {
                let mut branch = |steps| {
                    let mut items = Vec::new();
                    flatten(steps, rng, &mut items);
                    items
                };
                let (then, otherwise) = (branch(then), branch(otherwise));
                out.push(Item::AwaitClick {
                    ms: *ms,
                    then,
                    otherwise,
                });
            }
            Step::Say => out.push(Item::Say),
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
            room: false,
            steps,
        }
    }

    fn face(name: &str, ms: u32) -> Step {
        Step::Face {
            expression: name.into(),
            ms,
            along: false,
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
            flip: None,
            lie: None,
            jolt: None,
            cable: None,
            head_turn: None,
            nod: None,
            aloft: None,
            along: false,
        }
    }

    fn go() -> Step {
        Step::Go {
            to: None,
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
                    along: false,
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
                    flip: None,
                    lie: None,
                    jolt: None,
                    cable: None,
                    head_turn: None,
                    nod: None,
                    aloft: None,
                    along: false,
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
            flip: None,
            lie: None,
            jolt: Some(4.0),
            cable: None,
            head_turn: None,
            nod: None,
            aloft: None,
            along: false,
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
        let mut p = Player::new(
            &script(vec![Step::Turn { to: Way::Round }, face("alert", 100)]),
            t0,
            1,
        );
        assert_eq!(p.step(t0, false).turn, Some(Way::Round));
        assert_eq!(p.step(t0 + ms(10), false).turn, None);
    }

    fn steps(toml: &str) -> Script {
        let c = super::super::script::Catalogue::parse(&format!("[t]\nsteps = [{toml}]"));
        c.get("t").expect("the steps parse").clone()
    }

    #[test]
    fn turns_add_up_and_are_never_unwound() {
        let t0 = Instant::now();
        let twice = steps(
            r#"{ do = "body", ms = 100, spin = 2.0 }, { do = "body", ms = 100, spin = 1.0 },
               { do = "body", ms = 100, flip = 1.0 }"#,
        );
        let mut p = Player::new(&twice, t0, 1);
        let mut spin = |at| p.step(t0 + ms(at), false).body.unwrap().spin;
        assert_eq!((spin(0), spin(50)), (0.0, 1.0));
        assert!((spin(150) - 0.5).abs() < 1e-5, "one more turn, from nought");
        // Settled, he stands as he did: no turning back.
        for at in [200, 250, 300, 400, 600] {
            let b = p.step(t0 + ms(at), false).body.unwrap();
            assert_eq!(b.spin, 0.0, "{at}");
            assert!(at < 300 || b.flip == 0.0, "{at}: {}", b.flip);
        }
        assert!(p.done());
    }

    #[test]
    fn along_goes_straight_on() {
        let t0 = Instant::now();
        let both = steps(
            r#"{ do = "face", expression = "dizzy", along = true },
               { do = "body", ms = 200, spin = 1.0, along = true },
               { do = "nudge", dx = 5.0, ms = 100 }, { do = "body", ms = 200, crouch = 1.0 },
               { do = "face", expression = "alert", ms = 100 }"#,
        );
        let mut p = Player::new(&both, t0, 1);
        let b = p.step(t0, false);
        assert_eq!(b.face, Some(Expression::Dizzy));
        assert!(b.travel.is_some(), "he moves off while he turns");
        // Half round when the crouch starts: the turn goes on to its end.
        let at = |p: &mut Player, t| p.step(t0 + ms(t), false);
        let b = at(&mut p, 100).body.unwrap();
        assert!((b.spin - 0.5).abs() < 1e-5 && b.crouch == 0.0, "{b:?}");
        let b = at(&mut p, 299);
        assert!(b.body.unwrap().spin > 0.99 && b.face == Some(Expression::Dizzy));
        assert_eq!(at(&mut p, 300).face, Some(Expression::Alert));
        assert_eq!(at(&mut p, 400).face, None);
    }

    #[test]
    fn a_face_left_on_goes_when_the_script_does() {
        let t0 = Instant::now();
        let left = steps(
            r#"{ do = "face", expression = "out", along = true },
               { do = "body", ms = 100, crouch = 1.0 }"#,
        );
        let mut p = Player::new(&left, t0, 1);
        assert_eq!(p.step(t0, false).face, Some(Expression::Out));
        assert_eq!(p.step(t0 + ms(100), false).face, None);
    }

    /// Talking would light his screen again.
    #[test]
    fn he_says_nothing_until_his_power_is_back() {
        let scenes = crate::act::script::Catalogue::builtin();
        for id in ["play_dead", "slip"] {
            let t0 = Instant::now();
            let mut p = Player::new(scenes.get(id).unwrap(), t0, 1);
            let (mut off, mut said) = (None, None);
            for n in 0..600 {
                let beat = p.step(t0 + ms(n * 33), true);
                if beat.face == Some(Expression::Out) {
                    off = Some(n);
                }
                if beat.say {
                    said = Some(n);
                }
            }
            assert!(off.is_some() && said > off, "{id}: {off:?}, {said:?}");
        }
    }

    #[test]
    fn a_reaching_arm_stays_out_until_he_lets_go() {
        let t0 = Instant::now();
        let hold = steps(
            r#"{ do = "reach", side = "right", shoulder = 40.0, elbow = 90.0, ms = 100 },
               { do = "wait", ms = 5000 },
               { do = "reach", side = "right", shoulder = 60.0, elbow = 90.0, ms = 100 }"#,
        );
        let mut p = Player::new(&hold, t0, 1);
        assert_eq!(p.step(t0, false).arms, [None; 2]);
        let arm = p.step(t0 + ms(5000), false).arms[1].unwrap();
        assert_eq!((arm.out, arm.shoulder), (1.0, 40.0));
        assert!((p.step(t0 + ms(5150), false).arms[1].unwrap().shoulder - 50.0).abs() < 1e-3);
        // The script is over: it folds away, and only then is he done.
        let arm = p.step(t0 + ms(5300), false).arms[1].unwrap();
        assert!(arm.out < 1.0 && !p.done(), "{arm:?}");
        assert_eq!(p.step(t0 + ms(5400), false).arms, [None; 2]);
        assert!(p.done());
    }

    #[test]
    fn things_move_fly_and_go_when_the_script_does() {
        let t0 = Instant::now();
        let throw = steps(
            r#"{ do = "prop", thing = "ball", at = "right", y = -8.0 },
               { do = "wait", ms = 100 },
               { do = "prop", thing = "ball", at = "yard", x = 40.0, y = -50.0 },
               { do = "prop", thing = "ball", x = 140.0, y = 0.0, arc = 30.0, ms = 200 },
               { do = "put_away", thing = "ball" }, { do = "wait", ms = 100 },
               { do = "prop", thing = "ball", n = 1 }"#,
        );
        let mut p = Player::new(&throw, t0, 1);
        let mut at = |t| p.step(t0 + ms(t), false).gear;
        let held = at(0)[0];
        assert_eq!((held.at, held.x, held.y), (Spot::Right, 0.0, -8.0));
        // Out of his hand it starts where it's put, not on its way there.
        let ball = at(100)[0];
        assert_eq!((ball.at, ball.x, ball.y), (Spot::Yard, 40.0, -50.0));
        let ball = at(200)[0];
        assert_eq!(
            (ball.x, ball.y),
            (90.0, -55.0),
            "half way, on top of its arc"
        );
        assert!(at(300).is_empty() && at(400).is_empty());
        assert!(p.done());
    }

    #[test]
    fn a_click_or_none_decides_how_it_goes_on() {
        let t0 = Instant::now();
        let ask = steps(
            r#"{ do = "wait", ms = 100 },
               { do = "await_click", ms = 1000, then = [{ do = "say" },
                 { do = "face", expression = "pleased", ms = 100 }],
                 otherwise = [{ do = "face", expression = "sad", ms = 100 }] },
               { do = "face", expression = "alert", ms = 100 }"#,
        );
        let mut p = Player::new(&ask, t0, 1);
        p.step(t0, false);
        assert!(!p.click(), "he isn't waiting yet");
        p.step(t0 + ms(200), false);
        assert!(p.awaits_click() && p.click());
        let b = p.step(t0 + ms(250), false);
        assert_eq!((b.face, b.say), (Some(Expression::Pleased), true));
        assert_eq!(p.step(t0 + ms(350), false).face, Some(Expression::Alert));
        // Left hanging.
        let mut p = Player::new(&ask, t0, 1);
        p.step(t0, false);
        assert_eq!(p.step(t0 + ms(1099), false).face, None);
        assert_eq!(p.step(t0 + ms(1100), false).face, Some(Expression::Sad));
        assert_eq!(p.step(t0 + ms(1200), false).face, Some(Expression::Alert));
    }
}
