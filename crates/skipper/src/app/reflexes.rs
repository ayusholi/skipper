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
use crate::window::geometry::{Rect, clamp_to_screen, figure_rect};
use crate::window::hitbox::hitbox;

use super::perform::{Moving, POLL_IDLE, Running, moving_for, travel_at};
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
    /// Coming down after a flight was cut short: cancelling it doesn't land him again.
    landing: bool,
}

impl ReflexMove {
    /// The body pose for the frame.
    pub(super) fn body(&self) -> Body {
        self.body
    }

    /// Whether this move is a flight.
    pub(super) fn flies(&self) -> bool {
        matches!(self.moving, Moving::Fly(..))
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

/// Bottom spots tried when landing; the nearest is taken.
const LANDING_TRIES: usize = 8;

/// Whether a move stopped part way has to land him: a flight does, unless it was
/// itself a landing.
fn lands_after(flying: bool, landing: bool) -> bool {
    flying && !landing
}

/// A visit, trip or hide begins: a landing is owed if he was in the air, and stays
/// owed until it is paid.
fn owe_landing(pending: &mut bool, in_air: bool) {
    *pending |= in_air;
}

/// Whether to land him now and clear what is owed: only once nothing of his own is
/// out any more and he is on show.
fn pay_landing(pending: &mut bool, still_out: bool, hidden: bool) -> bool {
    let due = *pending && !still_out && !hidden;
    if due {
        *pending = false;
    }
    due
}

/// Where a visit or trip comes home to, and whether a landing is still owed. In the air with a
/// ground spot to hand he flies out from mid-air and comes down there in one go; in the air
/// with none, he comes home hovering and a landing stays owed; on the ground, home is where
/// he stood.
pub(super) fn visit_home(
    in_air: bool,
    at: (i32, i32),
    landing: Option<(i32, i32)>,
) -> ((i32, i32), bool) {
    match (in_air, landing) {
        (true, Some(spot)) => (spot, false),
        (true, None) => (at, true),
        (false, _) => (at, false),
    }
}

/// The user picks him up: he is put where they want him, so nothing is left to land from.
pub(super) fn drag_clears_pending(pending: &mut bool) {
    *pending = false;
}

/// Where he comes down when a flight is cut short: the nearest free spot on the bottom
/// of his monitor, else an edge, else where he is, pulled back on screen.
fn landing_spot(stage: &Stage, monitors: &[Rect], rng: &mut fastrand::Rng) -> (i32, i32) {
    ground_spot(stage, rng).unwrap_or_else(|| clamp_to_screen(stage.at, stage.size, monitors))
}

/// The nearest free bottom or edge spot, if there is one.
fn ground_spot(stage: &Stage, rng: &mut fastrand::Rng) -> Option<(i32, i32)> {
    let at = stage.at;
    let dist2 = |p: &(i32, i32)| {
        let (dx, dy) = ((p.0 - at.0) as i64, (p.1 - at.1) as i64);
        dx * dx + dy * dy
    };
    let nearest = |place: Place, rng: &mut fastrand::Rng| {
        (0..LANDING_TRIES)
            .filter_map(|_| resolve(place, stage, rng))
            .min_by_key(dist2)
    };
    nearest(Place::Bottom, rng).or_else(|| nearest(Place::Edge, rng))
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
        let clicked = self.pointer.clicked();
        let clicked = clicked.filter(|&p| !click_is_on_me(p, &self.my_rects()));
        let presence = self.pending_presence.take();
        let window = self.pending_look.take();
        if reflexes_blocked(
            self.hidden,
            self.waking(now) || self.sleeping(),
            self.drag.is_some(),
            self.menu.is_some() || self.input.is_some(),
            self.showing_question() || self.showing_sticky(),
            self.ring_after_move.is_some(),
            // Reaching for the hand he holds out is no fright.
            self.flying() || self.running.as_ref().is_some_and(Running::invites),
        ) {
            return;
        }
        let Some(robot) = &self.robot else {
            return;
        };
        let user_idle = self.last_idle >= IDLE_AFTER;
        let senses = Senses {
            me: figure_rect(robot.rect(), self.scale()),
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
            quiet: self.silenced() || self.focusing(),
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
        // Track is every pointer move: logging it rotates everything else away.
        if !matches!(reflex, Reflex::Track { .. }) {
            log!("reflex: {reflex:?}");
        }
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
        self.start_move(now, to, speed, then, follows, false);
    }

    /// A flight was cut short: come down on the nearest allowed spot. Quietly, and as a
    /// move of its own, so activities wait and a drag or hiding stops it.
    pub(super) fn land(&mut self, now: Instant) {
        let Some(x11) = &self.x11 else {
            return;
        };
        let monitors = x11.monitors();
        let to = self.with_stage(None, |stage, rng| Some(landing_spot(stage, &monitors, rng)));
        self.start_move(
            now,
            to,
            Speed::Run,
            (Expression::Idle, Duration::ZERO),
            false,
            true,
        );
    }

    fn start_move(
        &mut self,
        now: Instant,
        to: Option<(i32, i32)>,
        speed: Speed,
        then: (Expression, Duration),
        follows: bool,
        landing: bool,
    ) {
        let px_per_s = speed.px_per_sec() * self.scale();
        let started = to.and_then(|to| {
            let robot = self.robot.as_ref()?;
            let at = robot.at;
            let route = self.with_stage(None, |stage, _| Some(route(at, to, stage)))?;
            let moving = moving_for(route, at, now, px_per_s)?;
            if matches!(moving, Moving::Fly(..)) && !landing {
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
                landing,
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
                // A flight cut short comes down.
                return self.reflex_move.as_ref().map(|_| now + STEP);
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

    /// Stop a flee, follow or step aside. In the air, he lands.
    pub(super) fn cancel_reflex_move(&mut self) {
        let Some(m) = self.reflex_move.take() else {
            return;
        };
        self.set_tilt(0.0);
        if lands_after(matches!(m.moving, Moving::Fly(..)), m.landing) {
            log!("a flight was cut short: he lands");
            self.land(Instant::now());
        }
    }

    /// A visit, trip or hide is about to cut whatever he is doing: if that is a flight
    /// (even a landing), he is owed a landing once it is over. Call before stopping.
    pub(super) fn owe_landing_if_flying(&mut self) {
        let in_air = self.in_air();
        owe_landing(&mut self.land_pending, in_air);
    }

    /// Whether an activity or reflex flight is in progress (even a landing).
    fn in_air(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(super::perform::Running::flies)
            || self.reflex_move.as_ref().is_some_and(ReflexMove::flies)
    }

    /// Where a visit or trip starting now comes home to. Call before stopping the flight.
    /// A landing still owed (no ground spot free) is marked, so the visit's end retries.
    pub(super) fn visit_home_now(&mut self, at: (i32, i32)) -> (i32, i32) {
        let in_air = self.in_air();
        let landing = if in_air {
            self.with_stage(None, ground_spot)
        } else {
            None
        };
        let (home, owes) = visit_home(in_air, at, landing);
        owe_landing(&mut self.land_pending, owes);
        home
    }

    /// Land him if a landing is owed and the visit, trip or hide that cut his flight
    /// is over.
    pub(super) fn land_if_owed(&mut self, now: Instant) {
        let out = self.flying();
        if pay_landing(&mut self.land_pending, out, self.hidden) {
            log!("a flight was cut short: he lands");
            self.land(now);
        }
    }

    /// Stop any move where he stands, in the air or not: he's picked up, hidden or
    /// off on a trip of his own.
    pub(super) fn halt_reflex_move(&mut self) {
        if self.reflex_move.take().is_some() {
            self.set_tilt(0.0);
        }
    }

    /// He's been picked up: eyes wide, arms dangling.
    pub(super) fn reflex_picked_up(&mut self, now: Instant) {
        self.halt_reflex_move();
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
    use crate::window::flight::LEG;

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
    fn drag_clears_pending() {
        let mut pending = true;
        super::drag_clears_pending(&mut pending);
        assert!(!pending);
        // And nothing is owed afterwards.
        assert!(!pay_landing(&mut pending, false, false));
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

    const SCREEN: Rect = Rect::new(0, 0, 1920, 1080);

    fn hovering(areas: &[Rect], zone: Option<Rect>) -> Stage<'_> {
        Stage {
            areas,
            zone,
            pointer: None,
            home: (1700, 940),
            at: (900, 300),
            size: (160, 140),
        }
    }

    fn land(st: &Stage) -> (i32, i32) {
        landing_spot(st, &[SCREEN], &mut fastrand::Rng::with_seed(7))
    }

    #[test]
    fn a_cut_short_flight_lands_on_the_bottom_out_of_the_work() {
        let areas = [SCREEN];
        let at = land(&hovering(&areas, None));
        assert_eq!(at.1, 940, "{at:?}");
        let zone = Rect::new(300, 0, 1000, 1080);
        let at = land(&hovering(&areas, Some(zone)));
        assert_eq!(at.1, 940, "{at:?}");
        assert!(!zone.intersects(&Rect::new(at.0, at.1, 160, 140)), "{at:?}");
    }

    #[test]
    fn owed_landing_waits_for_what_is_out() {
        let mut pending = false;
        owe_landing(&mut pending, true);
        assert!(pending);
        // Something of his own is still out: not yet.
        assert!(!pay_landing(&mut pending, true, false));
        assert!(pending);
        // It is over.
        assert!(pay_landing(&mut pending, false, false));
        assert!(!pending);
        assert!(!pay_landing(&mut pending, false, false));
    }

    #[test]
    fn airborne_visit_comes_home_to_the_ground() {
        let home = visit_home(true, (900, 300), Some((850, 940)));
        assert_eq!(home, ((850, 940), false));
    }

    #[test]
    fn grounded_visit_comes_home_where_it_was() {
        for landing in [Some((850, 940)), None] {
            assert_eq!(visit_home(false, (900, 940), landing), ((900, 940), false));
        }
    }

    #[test]
    fn airborne_visit_with_no_ground_spot_still_owes_a_landing() {
        let (home, owes) = visit_home(true, (900, 300), None);
        assert_eq!((home, owes), ((900, 300), true));
        let mut pending = false;
        owe_landing(&mut pending, owes);
        assert!(
            pay_landing(&mut pending, false, false),
            "retried at the end"
        );
    }

    #[test]
    fn a_full_screen_work_zone_leaves_no_ground_spot() {
        let areas = [SCREEN];
        let st = hovering(&areas, Some(SCREEN));
        assert_eq!(ground_spot(&st, &mut fastrand::Rng::with_seed(7)), None);
    }

    #[test]
    fn a_cut_second_leg_of_a_multi_leg_flight_still_lands() {
        let t0 = Instant::now();
        let reflex = |landing| {
            let route = crate::act::place::Route::Fly {
                to: (1000, 100),
                via: vec![(0, 0), (500, 0)],
            };
            let moving = moving_for(route, (0, 900), t0, 100.0).unwrap();
            assert!(matches!(&moving, Moving::Fly(legs) if legs.len() == 3));
            ReflexMove {
                moving,
                follows: None,
                next_zone_check: t0,
                body: Body::NEUTRAL,
                then: (Expression::Idle, Duration::ZERO),
                landing,
            }
        };
        assert!(reflex(false).flies());
        // Well into the second leg: still in the air, not yet arrived.
        let (_, _, done) = travel_at(&reflex(false).moving, t0 + LEG + LEG / 2);
        assert!(!done);
        assert!(lands_after(reflex(false).flies(), false));
        // A landing that is cut doesn't land him again.
        assert!(!lands_after(reflex(true).flies(), true));
    }

    #[test]
    fn hide_cut_flight_lands_on_unhide() {
        let mut pending = false;
        owe_landing(&mut pending, true);
        assert!(!pay_landing(&mut pending, false, true));
        assert!(pending);
        assert!(pay_landing(&mut pending, false, false));
    }

    #[test]
    fn grounded_start_needs_no_landing() {
        let mut pending = false;
        owe_landing(&mut pending, false);
        assert!(!pending);
        assert!(!pay_landing(&mut pending, false, false));
        // A later grounded start doesn't cancel what is owed.
        owe_landing(&mut pending, true);
        owe_landing(&mut pending, false);
        assert!(pending);
    }

    #[test]
    fn a_cut_short_flight_lands_nearby() {
        let areas = [SCREEN];
        // Several bottom spots are tried and the nearest taken.
        let at = land(&hovering(&areas, None));
        assert!((at.0 - 900).abs() < 500, "{at:?}");
    }

    #[test]
    fn with_the_bottom_taken_he_lands_on_an_edge() {
        let areas = [SCREEN];
        let zone = Rect::new(-24, 700, 1968, 400);
        let at = land(&hovering(&areas, Some(zone)));
        assert!(at.0 == 0 || at.0 == 1760, "{at:?}");
        assert!(!zone.intersects(&Rect::new(at.0, at.1, 160, 140)), "{at:?}");
    }

    #[test]
    fn with_nowhere_free_he_stays_on_screen_where_he_is() {
        let areas = [SCREEN];
        let mut st = hovering(&areas, Some(Rect::new(-24, -24, 1968, 1128)));
        assert_eq!(land(&st), (900, 300));
        st.at = (1850, 300);
        assert_eq!(land(&st), (1760, 300));
    }

    #[test]
    fn only_a_cut_short_flight_lands_and_a_landing_never_lands_again() {
        assert!(lands_after(true, false));
        assert!(!lands_after(false, false), "a drive just stops");
        assert!(!lands_after(true, true), "cancelling a landing");
    }
}
