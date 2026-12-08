//! Offering to close an idle app, and the trip over there to do it.
//!
//! Nothing is closed except from the Close button, and only by asking the window.

use std::time::{Duration, Instant};

use winit::event_loop::ActiveEventLoop;

use crate::config::TimeOfDay;
use crate::sound::Cue;
use crate::voice::Event;
use crate::watch::apps::{Offer, Scan};
use crate::window::flight::{Flight, Phase};
use crate::window::geometry::clamp_to_screen;

use super::App;

/// An unanswered question goes away after this, and counts as "leave it".
const QUESTION_STAYS: Duration = Duration::from_secs(60);
/// How long a window gets to close before it's handed back to the user.
const CLOSE_WAIT: Duration = Duration::from_secs(5);
const CLOSE_CHECK: Duration = Duration::from_millis(250);
/// Frame length in flight.
const FLIGHT_STEP: Duration = Duration::from_millis(16);
/// Don't ask an empty chair.
const PRESENT: Duration = Duration::from_secs(60);
const BUTTONS: [&str; 2] = ["Close", "Leave it"];

/// A confirmed close that's under way.
pub(super) struct Trip {
    offer: Offer,
    flight: Flight,
    phase: Phase,
}

/// A window that has been asked to close.
pub(super) struct Closing {
    window: u32,
    name: String,
    give_up: Instant,
    next_check: Instant,
    /// Set once the outcome is known, until it can be said.
    outcome: Option<Event>,
}

impl App {
    pub(super) fn on_scan(&mut self, event_loop: &ActiveEventLoop, scan: Scan) {
        let now = Instant::now();
        self.tracker.observe(now, &scan);
        let busy = self.hidden
            || self.bubble.is_some()
            || self.input.is_some()
            || self.trip.is_some()
            || self.closing.is_some()
            || !self.alarms.is_empty();
        let away = self.last_idle.is_some_and(|idle| idle >= PRESENT);
        if busy || away || self.voice.is_silenced(TimeOfDay::local_now()) {
            return;
        }
        let idle = Duration::from_secs(u64::from(self.config.app_idle_minutes) * 60);
        let min_mb = u64::from(self.config.app_min_memory_mb);
        if let Some(offer) = self.tracker.candidate(now, &scan, idle, min_mb) {
            self.ask_to_close(event_loop, offer);
        }
    }

    fn ask_to_close(&mut self, event_loop: &ActiveEventLoop, offer: Offer) {
        let (minutes, mb) = (offer.minutes.to_string(), offer.mb.to_string());
        let vars = [
            ("app", offer.name.as_str()),
            ("minutes", minutes.as_str()),
            ("mb", mb.as_str()),
        ];
        let Some(mut line) = self
            .voice
            .line(Event::AppIdle, TimeOfDay::local_now(), &vars)
        else {
            return;
        };
        if offer.windows > 1 {
            line.push_str(&format!(
                "\nIt has {} windows. I'd close the last one you used.",
                offer.windows
            ));
        }
        self.say_with(event_loop, &line, true, &BUTTONS);
        let Some(bubble) = self.bubble.as_mut() else {
            return;
        };
        bubble.life = crate::render::bubble::Lifetime::lasting(Instant::now(), QUESTION_STAYS);
        self.tracker.offered(Instant::now(), &offer.app);
        log!("asked about closing {}", offer.name);
        bubble.offer = Some(offer);
        self.beep(Cue::Line(Event::AppIdle));
    }

    /// A button in the question was clicked.
    pub(super) fn choose(&mut self, event_loop: &ActiveEventLoop, button: usize) {
        let offer = self.bubble.as_mut().and_then(|b| b.offer.take());
        self.close_bubble();
        match offer {
            Some(offer) if button == 0 => self.start_close(event_loop, offer),
            _ => {}
        }
    }

    /// The window offered is still there and still belongs to that app.
    fn still_that_window(&self, offer: &Offer) -> Option<bool> {
        let x11 = self.x11.as_ref()?;
        let listed = x11.client_list()?.contains(&offer.window);
        Some(
            listed
                && x11
                    .class_of(offer.window)
                    .is_some_and(|c| c.to_lowercase() == offer.app),
        )
    }

    fn start_close(&mut self, event_loop: &ActiveEventLoop, offer: Offer) {
        match self.still_that_window(&offer) {
            Some(true) => {}
            // Gone already: nothing to do but say so.
            Some(false) => return self.report(event_loop, Event::AppClosed, &offer.name),
            None => return self.report(event_loop, Event::Error, &offer.name),
        }
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return;
        };
        if !x11.takes_close_requests(offer.window) {
            return self.report(event_loop, Event::AppStillOpen, &offer.name);
        }
        log!("closing {}, as asked", offer.name);
        let size = robot.overlay.window.inner_size();
        let size = (size.width as i32, size.height as i32);
        // Perched on the window's top-right corner.
        let target = x11.frame_rect(offer.window).map_or(robot.at, |f| {
            let at = (f.x + f.w - size.0 * 3 / 4, f.y - size.1 / 4);
            clamp_to_screen(at, size, &x11.monitors())
        });
        self.menu = None;
        self.press = None;
        self.clicks.cancel();
        self.trip = Some(Trip {
            flight: Flight::new(Instant::now(), robot.at, target),
            phase: Phase::Out,
            offer,
        });
        self.beep(Cue::Flying);
    }

    /// Move the robot along. Returns when it next needs attention.
    pub(super) fn advance_trip(&mut self, now: Instant) -> Option<Instant> {
        let trip = self.trip.as_ref()?;
        let (flight, window, was) = (trip.flight, trip.offer.window, trip.phase);
        // Hidden mid-flight (a fullscreen window came up): skip the show, not the job.
        let frame = flight.frame(if self.hidden {
            now + Duration::from_secs(60)
        } else {
            now
        });
        let passed = |p: Phase| order(was) < order(p) && order(frame.phase) >= order(p);
        let (raise, close) = (passed(Phase::Press), passed(Phase::Home));
        if let (Some(x11), Some(robot)) = (&self.x11, &mut self.robot) {
            if raise {
                x11.activate(window);
            }
            robot.at = frame.at;
            robot.overlay.move_to(frame.at.0, frame.at.1);
            robot.tilt = frame.tilt;
            robot.drawn_key = None;
        }
        if raise {
            self.beep(Cue::Line(Event::Click));
        }
        if close {
            self.send_close();
        }
        if frame.phase == Phase::Done {
            self.trip = None;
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
            x11.request_close(trip.offer.window);
        }
        let now = Instant::now();
        self.closing = Some(Closing {
            window: trip.offer.window,
            name: trip.offer.name.clone(),
            give_up: now + CLOSE_WAIT,
            next_check: now + CLOSE_CHECK,
            outcome: None,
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
            let listed = self.x11.as_ref().and_then(|x| x.client_list());
            if listed.is_some_and(|l| !l.contains(&closing.window)) {
                closing.outcome = Some(Event::AppClosed);
            } else if now >= closing.give_up {
                closing.outcome = Some(Event::AppStillOpen);
            }
        }
        let next = closing.next_check;
        // Say it once he's home and on screen.
        if let Some(event) = closing.outcome
            && self.trip.is_none()
            && !self.hidden
            && self.alarms.is_empty()
        {
            let name = closing.name.clone();
            self.closing = None;
            self.report(event_loop, event, &name);
            return None;
        }
        Some(next.max(now + CLOSE_CHECK))
    }

    /// The answer to something the user clicked.
    fn report(&mut self, event_loop: &ActiveEventLoop, event: Event, app: &str) {
        if let Some(line) = self.voice.reply(event, &[("app", app)]) {
            self.say(event_loop, &line, true);
            self.beep(Cue::Line(event));
        }
    }
}

fn order(phase: Phase) -> u8 {
    match phase {
        Phase::Out => 0,
        Phase::Press => 1,
        Phase::Home => 2,
        Phase::Done => 3,
    }
}
