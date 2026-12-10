//! Coming over to tap the user about unseen mail: where to go.

use std::time::{Duration, Instant};

use skipper_protocol::Outcome;
use winit::event_loop::ActiveEventLoop;

use skipper_protocol::Place;

use crate::act::place::{Stage, resolve};
use crate::render::arm::{Move, Side, tap_point};
use crate::render::bubble::Lifetime;
use crate::sound::Cue;
use crate::window::flight::{Flight, Phase};
use crate::window::geometry::{Rect, clamp_to_screen, figure_rect};

use crate::watch::zone::NUDGE_STALE;

use super::{App, robot_area};

/// How long he stays by the user before going home.
const STAY: Duration = Duration::from_secs(10);
/// Frame length in flight.
const STEP: Duration = Duration::from_millis(16);

/// Over by the user, or on the way there or back.
pub(super) struct Visit {
    flight: Flight,
    phase: Phase,
    side: Side,
    text: String,
}

/// Why a nudge can't be acted on right now, if it can't. `showing`: a question
/// or a line that stays is up; `clicking`: a click is about to count.
fn visit_skipped(
    hidden: bool,
    silenced: bool,
    busy: bool,
    dragging: bool,
    showing: bool,
    clicking: bool,
) -> Option<&'static str> {
    [
        (hidden, "he's hidden"),
        (silenced, "he's quiet"),
        (busy, "he's already out"),
        (dragging, "he's being dragged"),
        (showing, "something is on show"),
        (clicking, "a click is coming"),
    ]
    .into_iter()
    .find_map(|(yes, why)| yes.then_some(why))
}

/// Whether to tap and speak on arrival: not if the mail was told on the way,
/// and not over a line that stays (a reminder).
fn speak_on_arrival(mail_waiting: bool, showing_sticky: bool) -> bool {
    mail_waiting && !showing_sticky
}

impl App {
    /// Where to step to before a reminder opens, if he is over the user's work.
    pub(super) fn reminder_step_aside(&self) -> Option<(i32, i32)> {
        let robot = self.robot.as_ref()?;
        let size = robot.overlay.window.inner_size();
        let window = Rect::new(
            robot.at.0,
            robot.at.1,
            size.width as i32,
            size.height as i32,
        );
        let me = figure_rect(window, robot.overlay.window.scale_factor() as f32);
        self.with_stage(None, |stage, _| reminder_spot(me, stage))
    }

    /// Out on a trip of either kind.
    pub(super) fn flying(&self) -> bool {
        self.trip.is_some() || self.visit.is_some()
    }

    /// The brain says unseen mail is worth a visit: fly over and tap.
    pub(super) fn start_visit(&mut self, text: String) {
        let showing = self.showing_question() || self.showing_sticky();
        let clicking = self.clicks.deadline().is_some() || self.press.is_some();
        if let Some(why) = visit_skipped(
            self.hidden,
            self.silenced(),
            self.flying(),
            self.drag.is_some(),
            showing,
            clicking,
        ) {
            return log!("not nudging: {why}");
        }
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return;
        };
        let now = Instant::now();
        // The idle readings are 15 s apart: look again now.
        self.pointer.saw(now, x11.pointer());
        let at = robot.at;
        let scale = robot.overlay.window.scale_factor() as f32;
        let pointer = self.pointer.fresh(now, NUDGE_STALE);
        if pointer.is_none() {
            log!("pointer position unknown: nudging from the bottom of the screen");
        }
        let area = robot_area(x11, robot);
        let monitors = x11.monitors();
        let target = self.with_stage(pointer, |stage, rng| {
            visit_target(stage, scale, area, &monitors, rng)
        });
        let Some((target, side)) = target else {
            return log!("not nudging: nowhere to stand");
        };
        // In the air, he flies out from there and comes down to the ground in one go.
        let home = self.visit_home_now(at);
        self.stop_activity(Outcome::Interrupted);
        self.halt_reflex_move();
        self.menu = None;
        self.press = None;
        self.clicks.cancel();
        self.visit = Some(Visit {
            flight: Flight::staying(now, home, target, STAY).leaving_from(at),
            phase: Phase::Out,
            side,
            text,
        });
        self.beep(Cue::Flying);
    }

    /// Clicked while visiting: head home (the click still counts as a click).
    pub(super) fn end_visit(&mut self) {
        if let Some(visit) = self.visit.as_mut() {
            visit.flight.come_home(Instant::now());
        }
    }

    /// Move the robot along. Returns when it next needs attention.
    pub(super) fn advance_visit(
        &mut self,
        event_loop: &ActiveEventLoop,
        now: Instant,
    ) -> Option<Instant> {
        let visit = self.visit.as_ref()?;
        let (flight, was, side) = (visit.flight, visit.phase, visit.side);
        let frame = if self.hidden {
            // Fullscreen came up: go straight home, no show.
            flight.frame(now + Duration::from_secs(3600))
        } else {
            flight.frame(now)
        };
        if let Some(robot) = self.robot.as_mut() {
            robot.at = frame.at;
            robot.overlay.move_to(frame.at.0, frame.at.1);
            robot.tilt = frame.tilt;
            robot.drawn_key = None;
        }
        if was == Phase::Out
            && frame.phase == Phase::Press
            && speak_on_arrival(self.mail, self.showing_sticky())
        {
            self.gesture(Move::Tap, side, true);
            let text = self
                .visit
                .as_ref()
                .map(|v| v.text.clone())
                .unwrap_or_default();
            self.say(event_loop, &text, true);
            if let Some(bubble) = self.bubble.as_mut() {
                bubble.life = Lifetime::lasting(now, STAY);
            }
        }
        if frame.phase == Phase::Done {
            self.visit = None;
            self.land_if_owed(now);
            return None;
        }
        if let Some(visit) = self.visit.as_mut() {
            visit.phase = frame.phase;
        }
        Some(now + STEP)
    }
}

/// Where to stand for a visit, and which arm taps. First the spot by the pointer (or the
/// bottom middle with no pointer), but only if his figure there misses the work zone;
/// else beside the work; else beside the pointer; else a bottom corner (nowhere only
/// with no monitors). Physical px.
pub(super) fn visit_target(
    stage: &Stage,
    scale: f32,
    area: Rect,
    monitors: &[Rect],
    rng: &mut fastrand::Rng,
) -> Option<((i32, i32), Side)> {
    let (at, side) = nudge_spot(stage.pointer, stage.size, scale, area, monitors);
    let window = Rect::new(at.0, at.1, stage.size.0, stage.size.1);
    let clear = stage
        .zone
        .is_none_or(|z| !z.intersects(&figure_rect(window, scale)));
    if clear {
        return Some((at, side));
    }
    let spot = resolve(Place::NearWork, stage, rng)
        .or_else(|| resolve(Place::NearPointer, stage, rng))
        .or_else(|| corner_spot(stage, scale, area, monitors))?;
    // Tap toward the work, or toward the pointer when there is no zone.
    let toward = stage.zone.map(|z| z.centre()).or(stage.pointer)?;
    let mid = spot.0 + stage.size.0 / 2;
    let side = if toward.0 < mid {
        Side::Left
    } else {
        Side::Right
    };
    Some((spot, side))
}

/// The last resort when the work leaves no free spot (a maximized window): the bottom
/// corner of the pointer's work area (his own with no pointer) that his figure overlaps
/// the zone least at, the one nearer the pointer on a tie. None only with no monitors.
fn corner_spot(stage: &Stage, scale: f32, area: Rect, monitors: &[Rect]) -> Option<(i32, i32)> {
    if monitors.is_empty() {
        return None;
    }
    let (w, h) = stage.size;
    let screen = stage
        .pointer
        .and_then(|p| stage.areas.iter().find(|a| a.contains_point(p)))
        .copied()
        .unwrap_or(area);
    let y = screen.y + screen.h - h;
    let corners = [(screen.x + screen.w - w, y), (screen.x, y)];
    let covered = |p: (i32, i32)| {
        let fig = figure_rect(Rect::new(p.0, p.1, w, h), scale);
        stage.zone.map_or(0, |z| overlap(&z, &fig))
    };
    let from_pointer = |p: (i32, i32)| {
        stage.pointer.map_or(0, |(px, py)| {
            let (cx, cy) = (p.0 + w / 2, p.1 + h / 2);
            (cx - px) as i64 * (cx - px) as i64 + (cy - py) as i64 * (cy - py) as i64
        })
    };
    corners
        .into_iter()
        .min_by_key(|&p| (covered(p), from_pointer(p)))
}

/// Area two rectangles share.
fn overlap(a: &Rect, b: &Rect) -> i64 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    w.max(0) as i64 * h.max(0) as i64
}

/// Where a line that stays should move him first: beside the work, if his figure `me`
/// is over the work zone and there is a spot. None: open the bubble where he is.
pub(super) fn reminder_spot(me: Rect, stage: &Stage) -> Option<(i32, i32)> {
    let zone = stage.zone?;
    if !zone.intersects(&me) {
        return None;
    }
    let mut rng = fastrand::Rng::with_seed((stage.at.0 as u64) << 32 ^ stage.at.1 as u64);
    resolve(Place::NearWork, stage, &mut rng)
}

/// Gap between the pointer and the tapping hand, logical px.
const GAP: f32 = 8.0;

/// Where the robot window goes to tap the user, and which arm taps. Beside the
/// pointer if it's known (to its right, else its left); otherwise the bottom
/// middle of `area`, his work area. All in physical px.
pub(super) fn nudge_spot(
    pointer: Option<(i32, i32)>,
    size: (i32, i32),
    scale: f32,
    area: Rect,
    monitors: &[Rect],
) -> ((i32, i32), Side) {
    let Some((px, py)) = pointer else {
        let x = area.x + (area.w - size.0) / 2;
        return ((x, area.y + area.h - size.1), Side::Left);
    };
    let (hx, hy) = tap_point();
    let y = (py as f32 - hy * scale).round() as i32;
    let right = ((px as f32 + GAP * scale - hx * scale).round() as i32, y);
    let screen = monitors
        .iter()
        .find(|m| (m.x..m.x + m.w).contains(&px) && (m.y..m.y + m.h).contains(&py))
        .copied()
        .unwrap_or(area);
    let (at, side) = if right.0 + size.0 <= screen.x + screen.w {
        (right, Side::Left)
    } else {
        let x = px as f32 - GAP * scale - (size.0 as f32 - hx * scale);
        ((x.round() as i32, y), Side::Right)
    };
    // On the pointer's own monitor, not straddling two.
    (clamp_to_screen(at, size, &[screen]), side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_one_reason_skips_the_visit() {
        assert_eq!(
            visit_skipped(false, false, false, false, false, false),
            None
        );
        for i in 0..6 {
            let f = |n| i == n;
            let skip = visit_skipped(f(0), f(1), f(2), f(3), f(4), f(5));
            assert!(skip.is_some(), "{i}");
        }
    }

    #[test]
    fn says_nothing_on_arrival_once_the_mail_is_told_or_a_line_stays_up() {
        assert!(speak_on_arrival(true, false));
        assert!(!speak_on_arrival(false, false), "mail already told");
        assert!(!speak_on_arrival(true, true), "a reminder is showing");
    }

    #[test]
    fn spot_is_beside_the_pointer() {
        let m = Rect::new(0, 0, 1920, 1080);
        let ((x, y), side) = nudge_spot(Some((800, 500)), (160, 140), 1.0, m, &[m]);
        assert_eq!(side, Side::Left);
        // The hand, not the window's transparent margin, lands beside the pointer.
        let (hx, hy) = tap_point();
        let hand = (x as f32 + hx, y as f32 + hy);
        assert!(hand.0 > 800.0 && hand.0 < 820.0, "{hand:?}");
        assert!((hand.1 - 500.0).abs() < 1.0, "{hand:?}");
    }

    #[test]
    fn spot_flips_at_the_right_edge() {
        let m = Rect::new(0, 0, 1920, 1080);
        let ((x, _), side) = nudge_spot(Some((1900, 500)), (160, 140), 1.0, m, &[m]);
        assert_eq!(side, Side::Right);
        let hand_x = x as f32 + 160.0 - tap_point().0;
        assert!(hand_x <= 1900.0, "{hand_x}");
    }

    #[test]
    fn spot_stays_on_the_pointers_monitor() {
        let (a, b) = (Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 2560, 1440));
        let ((x, y), _) = nudge_spot(Some((2000, 20)), (320, 280), 2.0, a, &[a, b]);
        assert!(b.x <= x && x + 320 <= b.x + b.w && y >= 0, "{x},{y}");
    }

    #[test]
    fn no_pointer_means_bottom_middle() {
        let area = Rect::new(0, 32, 1920, 1048);
        let screen = Rect::new(0, 0, 1920, 1080);
        let ((x, y), side) = nudge_spot(None, (160, 140), 1.0, area, &[screen]);
        assert_eq!((x, y, side), (880, 940, Side::Left));
    }

    fn stage<'a>(areas: &'a [Rect], zone: Option<Rect>, pointer: Option<(i32, i32)>) -> Stage<'a> {
        Stage {
            areas,
            zone,
            pointer,
            home: (1700, 900),
            at: (1700, 900),
            size: (160, 140),
        }
    }

    const SCREEN: Rect = Rect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
    };

    fn target(st: &Stage, seed: u64) -> Option<((i32, i32), Side)> {
        visit_target(
            st,
            1.0,
            SCREEN,
            &[SCREEN],
            &mut fastrand::Rng::with_seed(seed),
        )
    }

    #[test]
    fn visit_goes_to_pointer_outside_zone() {
        let areas = [SCREEN];
        let zone = Rect::new(100, 100, 600, 500);
        let st = stage(&areas, Some(zone), Some((1200, 500)));
        let want = nudge_spot(Some((1200, 500)), (160, 140), 1.0, SCREEN, &[SCREEN]);
        assert_eq!(target(&st, 1), Some(want));
    }

    #[test]
    fn visit_with_no_zone_is_unchanged() {
        let areas = [SCREEN];
        for pointer in [Some((800, 500)), None] {
            let st = stage(&areas, None, pointer);
            let want = nudge_spot(pointer, (160, 140), 1.0, SCREEN, &[SCREEN]);
            assert_eq!(target(&st, 3), Some(want));
        }
    }

    #[test]
    fn visit_stops_beside_the_zone_when_pointer_inside() {
        let areas = [SCREEN];
        let zone = Rect::new(600, 100, 600, 500);
        let st = stage(&areas, Some(zone), Some((800, 300)));
        let (at, side) = target(&st, 5).expect("a spot");
        let fig = figure_rect(Rect::new(at.0, at.1, 160, 140), 1.0);
        assert!(!zone.intersects(&fig), "{at:?}");
        let toward_right = zone.centre().0 > at.0 + 80;
        assert_eq!(
            side,
            if toward_right {
                Side::Right
            } else {
                Side::Left
            }
        );
    }

    #[test]
    fn visit_never_lands_in_zone() {
        let areas = [SCREEN];
        let zone = Rect::new(500, 200, 900, 700);
        let mut found = 0;
        for seed in 0..200u64 {
            let pointer = Some((600 + (seed as i32 * 3) % 700, 300 + (seed as i32 * 7) % 500));
            let st = stage(&areas, Some(zone), pointer);
            if let Some((at, _)) = target(&st, seed) {
                found += 1;
                let fig = figure_rect(Rect::new(at.0, at.1, 160, 140), 1.0);
                assert!(!zone.intersects(&fig), "{seed}: {at:?}");
            }
        }
        assert!(found > 0, "never found a spot");
    }

    #[test]
    fn visit_skipped_when_nowhere() {
        // No monitors at all: nowhere to stand.
        let st = stage(&[], Some(Rect::new(0, 0, 1920, 1080)), Some((800, 500)));
        let got = visit_target(&st, 1.0, SCREEN, &[], &mut fastrand::Rng::with_seed(9));
        assert_eq!(got, None);
    }

    #[test]
    fn visit_with_maximized_window_uses_a_corner() {
        // The work fills the whole screen: no side, no pointer spot, so a bottom corner.
        let areas = [SCREEN];
        let zone = Some(Rect::new(-24, -24, 1968, 1128));
        let st = stage(&areas, zone, Some((800, 500)));
        // Nearer the pointer, tapping toward the work.
        assert_eq!(target(&st, 9), Some(((0, 940), Side::Right)));
        let st = stage(&areas, zone, Some((1500, 500)));
        assert_eq!(target(&st, 9), Some(((1760, 940), Side::Left)));
        // The corner the work covers least wins over the nearer one.
        let zone = Some(Rect::new(100, -24, 1844, 1128));
        let st = stage(&areas, zone, Some((1500, 500)));
        assert_eq!(target(&st, 9).map(|t| t.0), Some((0, 940)));
        // No pointer: a corner of his own monitor.
        let st = stage(&areas, Some(Rect::new(-24, -24, 1968, 1128)), None);
        let (at, _) = target(&st, 9).expect("a corner");
        assert!(at == (0, 940) || at == (1760, 940), "{at:?}");
    }

    #[test]
    fn reminder_moves_him_off_the_work() {
        let areas = [SCREEN];
        let zone = Rect::new(1500, 600, 400, 400);
        let mut st = stage(&areas, Some(zone), None);
        st.at = (1600, 900);
        let me = figure_rect(Rect::new(1600, 900, 160, 140), 1.0);
        let at = reminder_spot(me, &st).expect("a spot");
        let fig = figure_rect(Rect::new(at.0, at.1, 160, 140), 1.0);
        assert!(!zone.intersects(&fig), "{at:?}");
    }

    #[test]
    fn reminder_stays_put_when_clear_or_idle_or_boxed_in() {
        let areas = [SCREEN];
        let zone = Rect::new(100, 100, 400, 400);
        let mut st = stage(&areas, Some(zone), None);
        let clear = figure_rect(Rect::new(1700, 900, 160, 140), 1.0);
        assert_eq!(reminder_spot(clear, &st), None, "not over the work");
        st.zone = None;
        let over = figure_rect(Rect::new(200, 200, 160, 140), 1.0);
        assert_eq!(reminder_spot(over, &st), None, "user idle");
        st.zone = Some(SCREEN);
        assert_eq!(reminder_spot(over, &st), None, "nowhere to stand");
    }
}
