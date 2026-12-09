//! Quick reactions: sensing the pointer, clicks, dragging and the user coming back,
//! and doing what the reflex says.

use std::time::{Duration, Instant};

use skipper_protocol::{BodyEvent, Outcome, Place, ReflexKind};

use crate::act::place::{Route, Stage, away_spot, resolve, route};
use crate::act::reflex::{Reflex, Senses, interrupts};
use crate::act::script::Speed;
use crate::render::animation::{Body, Expression, Facing};
use crate::render::arm::{Move, Side};
use crate::sound::{Cue, Sound};
use crate::watch::zone::REFLEX_STALE;
use crate::window::flight::Flight;
use crate::window::geometry::figure_rect;

use super::perform::{Moving, POLL_IDLE, travel_at};
use super::{App, seed};

/// Frame length while he runs.
const STEP: Duration = Duration::from_millis(33);
/// How far a flee takes him, px.
const FLEE_DIST: i32 = 250;
/// How long the eyes hold on what they looked at.
const LOOK_FOR: Duration = Duration::from_millis(1500);
const LOOK_USER_FOR: Duration = Duration::from_secs(2);
/// Faces.
const ALERT_AFTER_FLEE: Duration = Duration::from_millis(800);
const FLINCH_FACE: Duration = Duration::from_millis(600);
const WAVE_FACE: Duration = Duration::from_millis(1200);
/// Held while dragged: well past any drag, replaced when he is put down.
const DRAG_FACE: Duration = Duration::from_secs(600);
/// The wobble after a drop.
const WOBBLE: Duration = Duration::from_millis(600);

/// Running away from or towards the pointer.
pub(super) struct ReflexMove {
    moving: Moving,
    body: Body,
    /// The face once he has got there.
    then: (Expression, Duration),
}

impl ReflexMove {
    /// The body pose for the frame.
    pub(super) fn body(&self) -> Body {
        self.body
    }
}

/// Whether anything of higher priority holds, so reflexes aren't sensed.
#[allow(clippy::too_many_arguments)]
fn reflexes_blocked(
    hidden: bool,
    waking_or_sleeping: bool,
    dragging: bool,
    menu_or_input: bool,
    question_or_sticky: bool,
    on_a_trip: bool,
) -> bool {
    hidden || waking_or_sleeping || dragging || menu_or_input || question_or_sticky || on_a_trip
}

impl App {
    /// Look at the world and let a reflex fire, if one is due. Called when the pointer has
    /// just been read, or the idle watcher or the focus has reported.
    pub(super) fn sense_reflexes(&mut self, now: Instant) {
        let clicked = self.pointer.clicked();
        let presence = self.pending_presence.take();
        let window = self.pending_look.take();
        if reflexes_blocked(
            self.hidden,
            self.waking(now) || self.sleeping(),
            self.drag.is_some(),
            self.menu.is_some() || self.input.is_some(),
            self.showing_question() || self.showing_sticky(),
            self.flying(),
        ) {
            return;
        }
        let Some(robot) = &self.robot else {
            return;
        };
        let user_idle = self.last_idle >= POLL_IDLE;
        let senses = Senses {
            me: figure_rect(robot.overlay.rect(), self.scale()),
            // A pointer left lying while the user is away means nothing.
            pointer: if user_idle {
                None
            } else {
                self.pointer.fresh(now, REFLEX_STALE)
            },
            velocity: self.pointer.velocity(),
            clicked,
            came_back: presence == Some(true),
            went_away: presence == Some(false),
            active_changed_to: window,
            quiet: self.silenced(),
            user_idle,
        };
        if let Some(reflex) = self.reflexes.sense(now, &senses) {
            self.do_reflex(now, reflex);
        }
    }

    fn do_reflex(&mut self, now: Instant, reflex: Reflex) {
        log!("reflex: {reflex:?}");
        if interrupts(reflex) {
            self.stop_activity(Outcome::Interrupted);
        }
        match reflex {
            Reflex::Flee { from } => {
                self.report(ReflexKind::Fled);
                let dist = (FLEE_DIST as f32 * self.scale()).round() as i32;
                let to = self.spot(|stage, _| away_spot(stage, from, dist));
                self.run_to(now, to, Speed::Run, (Expression::Alert, ALERT_AFTER_FLEE));
            }
            Reflex::Follow { to: pointer } => {
                self.report(ReflexKind::Followed);
                let to = self.spot_near(pointer);
                self.run_to(now, to, Speed::Walk, (Expression::Idle, Duration::ZERO));
            }
            Reflex::Track { look } | Reflex::LookAt { look } => self.look(now, look, LOOK_FOR),
            Reflex::LookAtUser => self.look(now, (0.0, 0.0), LOOK_USER_FOR),
            Reflex::Poke { side } => {
                self.report(ReflexKind::Poked);
                self.gesture(Move::Tap, side, true);
            }
            Reflex::Flinch => {
                self.report(ReflexKind::Flinched);
                if let Some(robot) = self.robot.as_mut() {
                    robot.animator.react(now, Expression::Alert, FLINCH_FACE);
                    robot.animator.flinch(now);
                    robot.next_frame = now;
                }
                self.beep(Cue::Own(Sound::Boing));
            }
            Reflex::WaveHello => {
                self.report(ReflexKind::WavedHello);
                self.gesture(Move::Wave, Side::Right, true);
                self.face(now, Expression::Pleased, WAVE_FACE);
            }
            Reflex::WaveGoodbye => {
                self.report(ReflexKind::WavedGoodbye);
                self.gesture(Move::Wave, Side::Right, true);
                self.face(now, Expression::Idle, WAVE_FACE);
            }
        }
    }

    fn report(&self, kind: ReflexKind) {
        if self.brain.online() {
            self.brain.send(BodyEvent::Reflex { kind });
        }
    }

    fn face(&mut self, now: Instant, expression: Expression, duration: Duration) {
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.react(now, expression, duration);
            robot.next_frame = now;
        }
    }

    fn look(&mut self, now: Instant, look: (f32, f32), duration: Duration) {
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.look_at(now, look, duration);
            robot.next_frame = now;
        }
    }

    /// A spot for him, by `pick`, on the stage the activities use: outside the work zone.
    fn spot(
        &self,
        pick: impl FnOnce(&Stage, &mut fastrand::Rng) -> Option<(i32, i32)>,
    ) -> Option<(i32, i32)> {
        self.with_stage(None, pick)
    }

    /// A spot beside the pointer, outside the work zone.
    fn spot_near(&self, pointer: (i32, i32)) -> Option<(i32, i32)> {
        self.with_stage(Some(pointer), |stage, rng| {
            resolve(Place::NearPointer, stage, rng)
        })
    }

    fn with_stage<T>(
        &self,
        pointer: Option<(i32, i32)>,
        f: impl FnOnce(&Stage, &mut fastrand::Rng) -> Option<T>,
    ) -> Option<T> {
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return None;
        };
        let size = robot.overlay.window.inner_size();
        let areas = x11.work_areas();
        let stage = Stage {
            areas: &areas,
            zone: self.work_zone(),
            pointer,
            home: robot.at,
            at: robot.at,
            size: (size.width as i32, size.height as i32),
        };
        f(
            &stage,
            &mut fastrand::Rng::with_seed(seed() ^ 0x2f6b_1d93_c4a7_e085),
        )
    }

    /// Head for `to` at `speed`, then show `then`. No spot, or nowhere to go: the face
    /// comes at once.
    fn run_to(
        &mut self,
        now: Instant,
        to: Option<(i32, i32)>,
        speed: Speed,
        then: (Expression, Duration),
    ) {
        let scale = self.scale();
        let started = to.and_then(|to| {
            let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
                return None;
            };
            let at = robot.at;
            let size = robot.overlay.window.inner_size();
            let areas = x11.work_areas();
            let stage = Stage {
                areas: &areas,
                zone: self.work_zone(),
                pointer: None,
                home: at,
                at,
                size: (size.width as i32, size.height as i32),
            };
            let moving = match route(at, to, &stage) {
                Route::Stay => return None,
                Route::Drive { to } => Moving::Drive {
                    from: at,
                    to,
                    started: now,
                    px_per_s: speed.px_per_sec() * scale,
                },
                Route::Fly { to } => {
                    self.beep(Cue::Flying);
                    Moving::Fly(Flight::staying(now, at, to, Duration::ZERO))
                }
            };
            let facing = if to.0 < at.0 {
                Facing::Left
            } else {
                Facing::Right
            };
            Some(ReflexMove {
                moving,
                body: Body {
                    facing,
                    ..Body::NEUTRAL
                },
                then,
            })
        });
        match started {
            Some(m) => {
                self.reflex_move = Some(m);
                if let Some(robot) = self.robot.as_mut() {
                    robot.next_frame = now;
                }
            }
            None => {
                if then.1 > Duration::ZERO {
                    self.face(now, then.0, then.1);
                }
            }
        }
    }

    /// Move him along a flee or follow. Returns when it next needs attention.
    pub(super) fn advance_reflex_move(&mut self, now: Instant) -> Option<Instant> {
        let (at, tilt, done) = travel_at(&self.reflex_move.as_ref()?.moving, now);
        if let Some(robot) = self.robot.as_mut()
            && at != robot.at
        {
            robot.at = at;
            robot.overlay.move_to(at.0, at.1);
        }
        self.set_tilt(tilt);
        if !done {
            return Some(now + STEP);
        }
        let m = self.reflex_move.take()?;
        self.set_tilt(0.0);
        if m.then.1 > Duration::ZERO {
            self.face(now, m.then.0, m.then.1);
        }
        None
    }

    /// Stop a flee or follow where he stands.
    pub(super) fn cancel_reflex_move(&mut self) {
        if self.reflex_move.take().is_some() {
            self.set_tilt(0.0);
        }
    }

    /// He's been picked up: eyes wide, arms dangling.
    pub(super) fn reflex_picked_up(&mut self, now: Instant) {
        self.cancel_reflex_move();
        self.report(ReflexKind::Dragged);
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.react(now, Expression::Alert, DRAG_FACE);
            robot.animator.both(now, Move::Stretch, Move::Stretch);
            robot.next_frame = now;
        }
    }

    /// He's been put down: a short wobble.
    pub(super) fn reflex_put_down(&mut self, now: Instant) {
        self.report(ReflexKind::Dropped);
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.react(now, Expression::Alert, WOBBLE);
            robot.animator.wobble(now);
            robot.next_frame = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anything_of_higher_priority_blocks_reflexes() {
        assert!(!reflexes_blocked(false, false, false, false, false, false));
        for i in 0..6 {
            let f = |n| i == n;
            assert!(reflexes_blocked(f(0), f(1), f(2), f(3), f(4), f(5)), "{i}");
        }
    }
}
