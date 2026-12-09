//! Coming over to tap the user about unseen mail: where to go.

use std::time::{Duration, Instant};

use skipper_protocol::Outcome;
use winit::event_loop::ActiveEventLoop;

use crate::render::arm::{Move, Side, tap_point};
use crate::render::bubble::Lifetime;
use crate::sound::Cue;
use crate::window::flight::{Flight, Phase};
use crate::window::geometry::{Rect, clamp_to_screen};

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
        self.pointer.saw(now, x11.pointer().map(|(p, _)| p));
        let at = robot.at;
        let size = robot.overlay.window.inner_size();
        let size = (size.width as i32, size.height as i32);
        let scale = robot.overlay.window.scale_factor() as f32;
        let pointer = self.pointer.known(now, self.last_idle);
        if pointer.is_none() {
            log!("pointer position unknown: nudging from the bottom of the screen");
        }
        let (target, side) = nudge_spot(
            pointer,
            size,
            scale,
            robot_area(x11, robot),
            &x11.monitors(),
        );
        self.stop_activity(Outcome::Interrupted);
        self.menu = None;
        self.press = None;
        self.clicks.cancel();
        self.visit = Some(Visit {
            flight: Flight::staying(now, at, target, STAY),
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
            return None;
        }
        if let Some(visit) = self.visit.as_mut() {
            visit.phase = frame.phase;
        }
        Some(now + STEP)
    }
}

/// Unmoved this long while input is going on: the pointer is over a window
/// XWayland can't see, so where it says the pointer is can't be trusted.
const STALE: Duration = Duration::from_secs(30);
/// Input within this long counts as going on.
const BUSY: Duration = Duration::from_secs(5);
/// Gap between the pointer and the tapping hand, logical px.
const GAP: f32 = 8.0;

/// Where the pointer was last seen, and when it last moved.
#[derive(Default)]
pub(super) struct PointerWatch {
    at: Option<(i32, i32)>,
    moved: Option<Instant>,
}

impl PointerWatch {
    pub(super) fn saw(&mut self, now: Instant, at: Option<(i32, i32)>) {
        if at != self.at {
            self.at = at;
            self.moved = Some(now);
        }
    }

    /// The pointer, if where it seems to be can be believed. `idle`: time since
    /// the last key press or mouse move.
    pub(super) fn known(&self, now: Instant, idle: Duration) -> Option<(i32, i32)> {
        let still = now.saturating_duration_since(self.moved?);
        if idle < BUSY && still >= STALE {
            return None;
        }
        self.at
    }
}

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
    fn stale_pointer_is_unknown() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut w = PointerWatch::default();
        assert_eq!(w.known(t0, Duration::ZERO), None);
        w.saw(t0, Some((500, 500)));
        assert_eq!(w.known(t0 + s(10), Duration::ZERO), Some((500, 500)));
        w.saw(t0 + s(31), Some((500, 500)));
        assert_eq!(w.known(t0 + s(31), s(1)), None);
        // Idle and still: the pointer is where it was left.
        assert_eq!(w.known(t0 + s(31), s(20)), Some((500, 500)));
        w.saw(t0 + s(32), Some((600, 500)));
        assert_eq!(w.known(t0 + s(32), Duration::ZERO), Some((600, 500)));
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
}
