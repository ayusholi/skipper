//! Quick reactions: sensing the pointer, clicks, dragging and the user coming back,
//! and doing what the reflex says.

use std::time::{Duration, Instant};

use skipper_protocol::{BodyEvent, Outcome, Place, ReflexKind};

use crate::act::place::{Stage, away_spot, resolve, route};
use crate::act::reflex::{Reflex, Senses, click_is_on_me, interrupts};
use crate::act::script::Speed;
use crate::render::animation::{Body, Expression, Facing};
use crate::render::arm::{Move, Side};
use crate::sound::{Cue, Sound};
use crate::watch::zone::REFLEX_STALE;
use crate::window::geometry::{Rect, figure_rect};
use crate::window::hitbox::hitbox;

use super::perform::{Moving, POLL_IDLE, moving_for, travel_at};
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
    /// A follow, which gives up if the work zone comes over him or his path.
    follows: Option<(i32, i32)>,
    next_zone_check: Instant,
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

/// The user counts as idle (for Follow and the look at him) after this long without input.
const IDLE_AFTER: Duration = Duration::from_secs(5);
/// How often a follow checks the work zone.
const ZONE_CHECK: Duration = Duration::from_secs(1);

/// Whether the work zone covers his figure or the straight way from `at` to `to`
/// (judged by the box round both ends). Window positions, physical px.
fn path_blocked(
    zone: Option<Rect>,
    at: (i32, i32),
    to: (i32, i32),
    size: (i32, i32),
    scale: f32,
) -> bool {
    let figure = |p: (i32, i32)| figure_rect(Rect::new(p.0, p.1, size.0, size.1), scale);
    zone.is_some_and(|z| z.intersects(&figure(at).union(&figure(to))))
}

/// Whether anything of higher priority holds, so reflexes aren't sensed.
fn reflexes_blocked(
    hidden: bool,
    waking_or_sleeping: bool,
    dragging: bool,
    menu_or_input: bool,
    question_or_sticky: bool,
    sticky_after_move: bool,
    on_a_trip: bool,
) -> bool {
    hidden
        || waking_or_sleeping
        || dragging
        || menu_or_input
        || question_or_sticky
        || sticky_after_move
        || on_a_trip
}

impl App {
    /// Look at the world and let a reflex fire, if one is due. Called when the pointer has
    /// just been read, or the idle watcher or the focus has reported.
    pub(super) fn sense_reflexes(&mut self, now: Instant) {
        // A click on anything of his is meant for him, not a fright.
        let mine = self.my_rects();
        let clicked = self
            .pointer
            .clicked()
            .filter(|&p| !click_is_on_me(p, &mine));
        let presence = self.pending_presence.take();
        let window = self.pending_look.take();
        if reflexes_blocked(
            self.hidden,
            self.waking(now) || self.sleeping(),
            self.drag.is_some(),
            self.menu.is_some() || self.input.is_some(),
            self.showing_question() || self.showing_sticky(),
            self.ring_after_move.is_some(),
            self.flying(),
        ) {
            return;
        }
        let Some(robot) = &self.robot else {
            return;
        };
        let user_idle = self.last_idle >= IDLE_AFTER;
        let senses = Senses {
            me: figure_rect(robot.overlay.rect(), self.scale()),
            // A pointer left lying while the user is away means nothing.
            pointer: if self.last_idle >= POLL_IDLE {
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
            // A coming or going waits for the next look if something else got in first.
            if !matches!(reflex, Reflex::WaveHello | Reflex::WaveGoodbye) {
                self.pending_presence = presence;
            }
            self.do_reflex(now, reflex);
        }
    }

    /// Everything of his a click can land on, screen px: his figure and arms out, the
    /// badges beside him and the open bubble.
    fn my_rects(&self) -> Vec<Rect> {
        let mut rects = Vec::new();
        if let Some(robot) = &self.robot {
            let window = robot.overlay.rect();
            let scale = self.scale();
            rects.push(figure_rect(window, scale));
            rects.extend(
                hitbox(&robot.pose, scale)
                    .into_iter()
                    .map(|r| Rect::new(window.x + r.x, window.y + r.y, r.w, r.h)),
            );
        }
        rects.extend(self.bubble_anchor());
        rects.extend(self.badge_rects());
        rects.extend(self.bubble.as_ref().map(|b| b.overlay.rect()));
        rects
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
                self.run_to(
                    now,
                    to,
                    Speed::Run,
                    (Expression::Alert, ALERT_AFTER_FLEE),
                    false,
                );
            }
            Reflex::Follow { to: pointer } => {
                self.report(ReflexKind::Followed);
                let to = self.spot_near(pointer);
                self.run_to(
                    now,
                    to,
                    Speed::Walk,
                    (Expression::Idle, Duration::ZERO),
                    true,
                );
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

    pub(super) fn with_stage<T>(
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
    /// comes at once. `follows`: a follow, which the work zone can call off.
    pub(super) fn run_to(
        &mut self,
        now: Instant,
        to: Option<(i32, i32)>,
        speed: Speed,
        then: (Expression, Duration),
        follows: bool,
    ) {
        let px_per_s = speed.px_per_sec() * self.scale();
        let started = to.and_then(|to| {
            let robot = self.robot.as_ref()?;
            let at = robot.at;
            let route = self.with_stage(None, |stage, _| Some(route(at, to, stage)))?;
            let moving = moving_for(route, at, now, px_per_s)?;
            if matches!(moving, Moving::Fly(_)) {
                self.beep(Cue::Flying);
            }
            let facing = if to.0 < at.0 {
                Facing::Left
            } else {
                Facing::Right
            };
            Some(ReflexMove {
                moving,
                follows: follows.then_some(to),
                next_zone_check: now + ZONE_CHECK,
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
        let m = self.reflex_move.as_mut()?;
        if let Some(to) = m.follows
            && now >= m.next_zone_check
        {
            m.next_zone_check = now + ZONE_CHECK;
            let size = self.robot.as_ref()?.overlay.window.inner_size();
            let at = self.robot.as_ref()?.at;
            let zone = self.work_zone();
            if path_blocked(
                zone,
                at,
                to,
                (size.width as i32, size.height as i32),
                self.scale(),
            ) {
                log!("the work zone is in the way: he stops following");
                self.cancel_reflex_move();
                return None;
            }
        }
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
            robot.animator.dangle(now);
            robot.next_frame = now;
        }
    }

    /// He's been put down: the drag face and arms go, and he wobbles unless he is hidden.
    pub(super) fn reflex_put_down(&mut self, now: Instant, wobble: bool) {
        self.report(ReflexKind::Dropped);
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.release();
            robot.animator.react(
                now,
                Expression::Alert,
                if wobble { WOBBLE } else { Duration::ZERO },
            );
            if wobble {
                robot.animator.wobble(now);
            }
            robot.next_frame = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zone_over_him_or_his_path_calls_off_a_follow() {
        let size = (160, 140);
        let at = (100, 500);
        let to = (900, 500);
        assert!(!path_blocked(None, at, to, size, 1.0));
        // Beside the path.
        assert!(!path_blocked(
            Some(Rect::new(300, 0, 200, 300)),
            at,
            to,
            size,
            1.0
        ));
        // Across the path.
        assert!(path_blocked(
            Some(Rect::new(400, 400, 100, 300)),
            at,
            to,
            size,
            1.0
        ));
        // Over him.
        assert!(path_blocked(
            Some(Rect::new(120, 520, 50, 50)),
            at,
            to,
            size,
            1.0
        ));
    }

    #[test]
    fn anything_of_higher_priority_blocks_reflexes() {
        assert!(!reflexes_blocked(
            false, false, false, false, false, false, false
        ));
        for i in 0..7 {
            let f = |n| i == n;
            assert!(
                reflexes_blocked(f(0), f(1), f(2), f(3), f(4), f(5), f(6)),
                "{i}"
            );
        }
    }
}
