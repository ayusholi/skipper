//! Reporting unused apps, and the trip over to close one.
//!
//! The brain decides whether to offer. Nothing is closed without the user's yes,
//! and only by asking the window.

use std::time::{Duration, Instant};

use skipper_protocol::{BodyEvent, Outcome};
use winit::event_loop::ActiveEventLoop;

use crate::lines;
use crate::render::arm::{Move, Side, press_hit_point};
use crate::render::robot::INSET;
use crate::sound::{Cue, Sound};
use crate::watch::apps::{Offer, Scan};
use crate::watch::shell;
use crate::window::flight::{Flight, Phase};
use crate::window::geometry::{Rect, clamp_to_screen};

use super::App;

/// How long a window gets to close before it's handed back to the user.
const CLOSE_WAIT: Duration = Duration::from_secs(5);
const CLOSE_CHECK: Duration = Duration::from_millis(250);
/// How far in from the window's top-right corner the hand presses, logical px:
/// about where GNOME draws the close button.
const CLOSE_INSET: f32 = 14.0;
/// Frame length in flight.
const FLIGHT_STEP: Duration = Duration::from_millis(16);
pub(super) const BUTTONS: [&str; 2] = ["Close", "Leave it"];

/// What came of a confirmed close.
pub(super) enum Start {
    Flying,
    AlreadyGone,
    Failed(&'static str),
}

/// A confirmed close that's under way.
pub(super) struct Trip {
    offer: Offer,
    flight: Flight,
    phase: Phase,
    /// The close request has gone out.
    sent: bool,
}

/// A window that has been asked to close.
pub(super) struct Closing {
    window: u32,
    app: String,
    name: String,
    give_up: Instant,
    next_check: Instant,
    /// Whether it closed, once known and until it has been dealt with.
    outcome: Option<bool>,
    /// The app still has another window.
    more: bool,
}

impl App {
    /// Report the apps sitting unused. Nothing is decided here.
    pub(super) fn on_scan(&mut self, scan: Scan) {
        let now = Instant::now();
        self.note_front_app(&scan);
        self.tracker.observe(now, &scan);
        for app in self.tracker.idle_apps(now, &scan) {
            let class = scan.windows.iter().find(|w| w.id == app.window);
            self.brain.send(BodyEvent::AppIdle {
                window_id: app.window,
                wm_class: class.map_or_else(|| app.app.clone(), |w| w.class.clone()),
                // Titles can be private, and the brain has no use for them.
                title: String::new(),
                pid: None,
                idle_minutes: app.minutes,
                memory_mb: app.mb,
                windows: u32::try_from(app.windows).unwrap_or(u32::MAX),
            });
        }
    }

    /// The window offered is still there and still belongs to that app.
    fn still_that_window(&self, offer: &Offer) -> Option<bool> {
        if let Some(desktop) = shell::current() {
            let found = desktop.window(offer.window);
            return Some(found.is_some_and(|w| w.class.to_lowercase() == offer.app));
        }
        let x11 = self.x11.as_ref()?;
        let listed = x11.client_list()?.contains(&offer.window);
        Some(
            listed
                && x11
                    .class_of(offer.window)
                    .is_some_and(|c| c.to_lowercase() == offer.app),
        )
    }

    pub(super) fn start_close(&mut self, offer: Offer) -> Start {
        if self.visit.is_some() {
            return Start::Failed("busy with something else");
        }
        match self.still_that_window(&offer) {
            Some(true) => {}
            Some(false) => return Start::AlreadyGone,
            None => return Start::Failed("couldn't look at the window"),
        }
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return Start::Failed("the robot isn't up");
        };
        let desktop = shell::current();
        let seen = desktop
            .as_ref()
            .and_then(|d| Some((d, d.window(offer.window)?)));
        let closable = seen.map_or_else(
            || x11.takes_close_requests(offer.window),
            |(_, w)| w.closable,
        );
        if !closable {
            return Start::Failed("it doesn't take close requests");
        }
        log!("closing {}, as asked", offer.name);
        let size = robot.overlay.window.inner_size();
        let size = (size.width as i32, size.height as i32);
        let scale = robot.overlay.window.scale_factor() as f32;
        // Perched so the hand lands on the window's close corner.
        let at = robot.at;
        let frame = match seen {
            Some((d, w)) => x11.width().and_then(|width| d.frame(w, width)),
            None => x11.frame_rect(offer.window),
        };
        let target = frame.map_or(at, |f| {
            perch_on_screen((f.x + f.w, f.y), size, scale, &x11.monitors())
        });
        // In the air, he flies out from there and comes down to the ground in one go.
        let home = self.visit_home_now(at);
        self.stop_activity(Outcome::Interrupted);
        self.halt_reflex_move();
        self.menu = None;
        self.press = None;
        self.clicks.cancel();
        self.trip = Some(Trip {
            flight: Flight::new(Instant::now(), home, target).leaving_from(at),
            phase: Phase::Out,
            sent: false,
            offer,
        });
        self.beep(Cue::Flying);
        Start::Flying
    }

    /// Move the robot along. Returns when it next needs attention.
    pub(super) fn advance_trip(&mut self, now: Instant) -> Option<Instant> {
        let trip = self.trip.as_ref()?;
        let (flight, window, was) = (trip.flight, trip.offer.window, trip.phase);
        // Hidden mid-flight (a fullscreen window came up): skip the show, not the job.
        let at = if self.hidden {
            now + Duration::from_secs(60)
        } else {
            now
        };
        let frame = flight.frame(at);
        let passed = |p: Phase| order(was) < order(p) && order(frame.phase) >= order(p);
        let raise = passed(Phase::Press);
        let close = due_to_send(trip.sent, at, flight.hit());
        if let (Some(x11), Some(robot)) = (&self.x11, &mut self.robot) {
            if raise {
                if shell::present() {
                    shell::activate(window);
                } else {
                    x11.activate(window);
                }
                if !self.hidden {
                    robot.animator.gesture(now, Move::Press, Side::Right);
                }
            }
            robot.at = frame.at;
            robot.overlay.move_to(frame.at.0, frame.at.1);
            robot.tilt = frame.tilt;
            robot.drawn_key = None;
        }
        if raise {
            self.beep(Cue::Own(Sound::Chirp));
        }
        if close {
            if let Some(trip) = self.trip.as_mut() {
                trip.sent = true;
            }
            self.send_close();
        }
        if frame.phase == Phase::Done {
            self.trip = None;
            self.land_if_owed(now);
            return None;
        }
        if let Some(trip) = self.trip.as_mut() {
            trip.phase = frame.phase;
        }
        Some(now + FLIGHT_STEP)
    }

    fn send_close(&mut self) {
        let Some(trip) = &self.trip else {
            return;
        };
        // Check again: this is the moment it counts.
        if self.still_that_window(&trip.offer) == Some(true)
            && let Some(x11) = &self.x11
        {
            if shell::present() {
                shell::close(trip.offer.window);
            } else {
                x11.request_close(trip.offer.window);
            }
        }
        let now = Instant::now();
        self.closing = Some(Closing {
            window: trip.offer.window,
            app: trip.offer.app.clone(),
            name: trip.offer.name.clone(),
            give_up: now + CLOSE_WAIT,
            next_check: now + CLOSE_CHECK,
            outcome: None,
            more: false,
        });
    }

    /// Did it close? Returns when to look again.
    pub(super) fn check_closing(
        &mut self,
        event_loop: &ActiveEventLoop,
        now: Instant,
    ) -> Option<Instant> {
        // Called every frame: don't bother the X server unless something is closing.
        let closing = self.closing.as_mut()?;
        if closing.outcome.is_none() && now >= closing.next_check {
            closing.next_check = now + CLOSE_CHECK;
            let listed = match shell::current() {
                Some(d) => Some(d.windows.iter().map(|w| w.id).collect()),
                None => self.x11.as_ref().and_then(|x| x.client_list()),
            };
            if listed.is_some_and(|l| !l.contains(&closing.window)) {
                closing.outcome = Some(true);
            } else if now >= closing.give_up {
                closing.outcome = Some(false);
            }
            if let Some(closed) = closing.outcome {
                let (app, window) = (closing.app.clone(), closing.window);
                let more = closed && self.more_windows(&app, window);
                self.brain.closed(closed, more);
                self.closing.as_mut()?.more = more;
            }
        }
        let closing = self.closing.as_ref()?;
        let next = closing.next_check;
        if let Some(closed) = closing.outcome {
            // The brain has the words. Without it, say it plainly once home.
            if self.brain.online() {
                self.closing = None;
                return None;
            }
            if self.trip.is_none() && !self.hidden {
                let (line, sound) = if closed && closing.more {
                    (lines::one_closed(&closing.name), Sound::Trill)
                } else if closed {
                    (lines::closed(&closing.name), Sound::Trill)
                } else {
                    (lines::still_open(&closing.name), Sound::Hmm)
                };
                self.closing = None;
                self.say(event_loop, &line, true);
                self.beep(Cue::Own(sound));
                return None;
            }
        }
        Some(next.max(now + CLOSE_CHECK))
    }
}

/// Where the robot window goes so the pressing hand lands `CLOSE_INSET` in from
/// a window's top-right `corner`. Physical px.
pub(super) fn perch(corner: (i32, i32), scale: f32) -> (i32, i32) {
    let (hx, hy) = press_hit_point();
    let x = corner.0 as f32 - CLOSE_INSET * scale - hx * scale;
    let y = corner.1 as f32 + CLOSE_INSET * scale - hy * scale;
    (x.round() as i32, y.round() as i32)
}

/// [`perch`], kept on screen. Only the figure has to be visible: the transparent
/// margin around it may hang off the edge, so he can still reach a top corner.
pub(super) fn perch_on_screen(
    corner: (i32, i32),
    window: (i32, i32),
    scale: f32,
    monitors: &[Rect],
) -> (i32, i32) {
    let (ix, iy) = (
        (INSET.0 * scale).round() as i32,
        (INSET.1 * scale).round() as i32,
    );
    let at = perch(corner, scale);
    let figure = (window.0 - 2 * ix, window.1 - 2 * iy);
    let (x, y) = clamp_to_screen((at.0 + ix, at.1 + iy), figure, monitors);
    (x - ix, y - iy)
}

/// Time to send the close request: the hand has hit, and it hasn't gone yet.
fn due_to_send(sent: bool, at: Instant, hit: Instant) -> bool {
    !sent && at >= hit
}

fn order(phase: Phase) -> u8 {
    match phase {
        Phase::Out => 0,
        Phase::Press => 1,
        Phase::Home => 2,
        Phase::Done => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::arm::press_hit_point;
    use crate::render::robot::BOX;

    #[test]
    fn perch_puts_the_hand_on_the_corner_at_scale_2() {
        let (hx, hy) = press_hit_point();
        let at = perch((1000, 200), 2.0);
        let hand = (at.0 as f32 + hx * 2.0, at.1 as f32 + hy * 2.0);
        assert!((hand.0 - (1000.0 - 28.0)).abs() <= 1.0, "{hand:?}");
        assert!((hand.1 - (200.0 + 28.0)).abs() <= 1.0, "{hand:?}");
    }

    /// A maximized window sits right under GNOME's top bar, so he can't perch
    /// above it: the hand must still land in its header bar (46 logical px).
    #[test]
    fn press_lands_in_a_maximized_windows_header_bar() {
        use crate::window::geometry::Rect;
        for scale in [1.0f32, 2.0] {
            let s = |v: f32| (v * scale) as i32;
            let monitor = Rect::new(0, 0, s(1920.0), s(1080.0));
            let top = s(32.0);
            let corner = (monitor.w, top);
            let size = (s(BOX.0), s(BOX.1));
            let target = perch_on_screen(corner, size, scale, &[monitor]);
            let t0 = Instant::now();
            let f = Flight::new(t0, (0, s(900.0)), target);
            let body_y = f.frame(f.hit()).at.1;
            let hand_y = body_y as f32 + press_hit_point().1 * scale;
            let into_header = hand_y - top as f32;
            assert!(
                (0.0..=42.0 * scale).contains(&into_header),
                "scale {scale}: hand {into_header} px into the header"
            );
        }
    }

    #[test]
    fn close_fires_once_even_when_hidden() {
        let t0 = Instant::now();
        let f = Flight::new(t0, (0, 0), (10, 10));
        assert!(!due_to_send(false, t0, f.hit()));
        // Hidden: advance_trip looks 60 s ahead.
        assert!(due_to_send(false, t0 + Duration::from_secs(60), f.hit()));
        assert!(!due_to_send(true, t0 + Duration::from_secs(60), f.hit()));
    }
}
