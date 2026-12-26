//! His corner: one small window beside his home that shows what the brain says stands
//! there. It takes no clicks, and makes way for whatever window covers the spot.

use std::time::{Duration, Instant};

use skipper_protocol::Hand;
use winit::dpi::PhysicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::platform::x11::WindowType;
use winit::window::WindowId;

use crate::render::corner::Stands;
use crate::watch::shell;
use crate::window::geometry::{Rect, area_for, figure_rect, place_corner};
use crate::window::{Overlay, start_position};

use super::App;

/// How long it shows, at a moment that matters, over a window that covers its spot.
const SHOWN_FOR: Duration = Duration::from_secs(10);
/// The crew look left, ahead, right and ahead again, this long each.
const BEAT: Duration = Duration::from_millis(600);
/// How often to look whether something covers the spot.
const LOOK_EVERY: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct Corner {
    /// The latest from the brain; None until it has said.
    told: Option<Stands>,
    /// What to draw: `told`, unless he is still busy putting it there.
    stands: Option<Stands>,
    held: bool,
    /// He has a cube in his hands.
    carrying: bool,
    /// Show it until then, covered or not.
    until: Option<Instant>,
    covered: bool,
    next_look: Option<Instant>,
    spot: Option<Rect>,
    overlay: Option<Overlay>,
    /// Where the window was last put.
    at: (i32, i32),
    /// The crew beside it, as the brain told it.
    crew: Vec<Hand>,
    /// How far through looking about they are, 0 to 3, and when that goes on.
    beat: u8,
    next_beat: Option<Instant>,
    /// What the window has on it, and how far through looking about they are there.
    drawn: Option<(Stands, u8)>,
    /// Its window couldn't be made; don't keep trying.
    failed: bool,
}

impl Corner {
    pub(super) fn tell(&mut self, stands: Stands, show: bool, now: Instant) {
        let crew = self.crew.clone();
        self.told = Some(Stands { crew, ..stands });
        if show {
            self.until = Some(now + SHOWN_FOR);
        }
    }

    pub(super) fn crew(&mut self, members: Vec<Hand>) {
        if let Some(told) = &mut self.told {
            told.crew.clone_from(&members);
        }
        self.crew = members;
    }

    /// Keep it as it was until `let_go`.
    pub(super) fn hold(&mut self, cube: bool) {
        self.held = true;
        self.carrying = cube;
    }

    pub(super) fn let_go(&mut self, now: Instant) {
        if !std::mem::take(&mut self.held) {
            return;
        }
        self.carrying = false;
        // The ten seconds are for what he just put there.
        self.until = self.until.map(|_| now + SHOWN_FOR);
    }

    /// Take up the latest. Once a frame, after the activity: word of a new cube comes
    /// together with the activity that carries it over, before that has begun to hold.
    fn settle(&mut self) {
        if !self.held && self.stands != self.told {
            self.stands.clone_from(&self.told);
            self.next_look = None;
        }
    }

    fn look_about(&mut self, now: Instant) {
        if !self.stands.as_ref().is_some_and(Stands::moves) {
            (self.beat, self.next_beat) = (0, None);
        } else if self.next_beat.is_none_or(|t| now >= t) {
            self.beat = (self.beat + 1) % 4;
            self.next_beat = Some(now + BEAT);
        }
    }

    /// The cube in his hands: true if it's a main task's.
    pub(super) fn cube(&self) -> Option<bool> {
        let newest = self.told.as_ref().and_then(|t| t.cubes.last());
        self.carrying.then(|| newest.copied().unwrap_or(false))
    }

    fn wanted(&self, now: Instant) -> bool {
        let moment = self.until.is_some_and(|until| self.held || now < until);
        self.stands.is_some() && (moment || !self.covered)
    }

    pub(super) fn is(&self, id: WindowId) -> bool {
        self.overlay.as_ref().is_some_and(|o| o.window.id() == id)
    }

    /// Where it is, while it's on show.
    pub(super) fn rect(&self) -> Option<Rect> {
        self.overlay.as_ref().and(self.spot)
    }

    /// He was put somewhere else: look for the spot again.
    pub(super) fn moved(&mut self) {
        self.next_look = None;
    }
}

impl App {
    /// Where he lives: his window's top left when he's at home, physical px.
    pub(super) fn home(&self) -> Option<(i32, i32)> {
        let (x11, robot) = (self.x11.as_ref()?, self.robot.as_ref()?);
        let size = robot.rect();
        let scale = robot.overlay.window.scale_factor();
        // On a screen that is there: the one he was left on may be unplugged.
        start_position(x11, self.config.position, (size.w, size.h), scale).or(Some(robot.at))
    }

    /// Show, hide, move and draw the corner. Returns when to come back.
    pub(super) fn sync_corner(
        &mut self,
        event_loop: &ActiveEventLoop,
        now: Instant,
    ) -> Option<Instant> {
        if self.corner.failed || !self.config.corner {
            return None;
        }
        let before = self.corner.rect();
        self.corner.settle();
        if self.corner.until.is_some_and(|t| now >= t) && !self.corner.held {
            self.corner.until = None;
        }
        if !self.hidden && self.corner.next_look.is_none_or(|t| now >= t) {
            self.corner.next_look = Some(now + LOOK_EVERY);
            self.corner.spot = self.corner_spot();
            self.corner.covered = self.corner.spot.is_none_or(|spot| self.covered(&spot));
        }
        self.corner.look_about(now);
        if self.hidden || !self.corner.wanted(now) {
            self.corner.overlay = None;
            self.corner.drawn = None;
        } else if let Err(e) = self.draw_corner(event_loop) {
            log!("couldn't show his corner: {e}");
            self.corner.overlay = None;
            self.corner.failed = true;
        }
        if self.corner.rect() != before {
            // The bubble and the input box sit above it.
            self.follow_input();
            self.follow_robot();
        }
        let turn = self.corner.next_beat;
        let turn = self.corner.overlay.as_ref().and(turn);
        let until = self.corner.until.filter(|t| *t > now);
        until.into_iter().chain(turn).min()
    }

    fn draw_corner(&mut self, event_loop: &ActiveEventLoop) -> Result<(), super::Error> {
        let scale = self.scale();
        let (Some(x11), Some(spot), Some(stands)) =
            (&self.x11, self.corner.spot, &self.corner.stands)
        else {
            return Ok(());
        };
        let wanted = (stands.clone(), self.corner.beat);
        if let Some(overlay) = &mut self.corner.overlay
            && (overlay.pixmap.width(), overlay.pixmap.height()) == (spot.w as u32, spot.h as u32)
        {
            if self.corner.at != (spot.x, spot.y) {
                overlay.move_to(spot.x, spot.y);
                self.corner.at = (spot.x, spot.y);
            }
            if self.corner.drawn.as_ref() != Some(&wanted) {
                stands.draw(&mut overlay.pixmap, wanted.1, scale);
                overlay.window.request_redraw();
                self.corner.drawn = Some(wanted);
            }
            return Ok(());
        }
        let px = PhysicalSize::new(spot.w as u32, spot.h as u32).into();
        let title = "Skipper corner";
        let mut overlay = Overlay::create(event_loop, x11, title, px, WindowType::Utility)?;
        x11.click_through(overlay.xid());
        stands.draw(&mut overlay.pixmap, wanted.1, scale);
        overlay.show(spot.x, spot.y);
        self.corner.at = (spot.x, spot.y);
        self.corner.drawn = Some(wanted);
        self.corner.overlay = Some(overlay);
        Ok(())
    }

    fn corner_spot(&self) -> Option<Rect> {
        let (w, h) = self.corner.stands.as_ref()?.size();
        let (x11, robot) = (self.x11.as_ref()?, self.robot.as_ref()?);
        let scale = self.scale();
        let size = ((w * scale).ceil() as i32, (h * scale).ceil() as i32);
        let home = self.home()?;
        let window = Rect::new(home.0, home.1, robot.rect().w, robot.rect().h);
        let area = area_for(&x11.work_areas(), &x11.monitors(), window);
        Some(place_corner(figure_rect(window, scale), size, area))
    }

    /// Is a window over the spot?
    /// shortcut: the add-on doesn't say which workspace a window is on, so one elsewhere
    /// hides the corner too; add it there if that turns out to matter.
    fn covered(&self, spot: &Rect) -> bool {
        let desktop = shell::current();
        let width = self.x11.as_ref().and_then(|x| x.width());
        match (desktop, width) {
            (Some(desktop), Some(width)) => desktop
                .windows
                .iter()
                .filter(|w| !w.minimized && !w.is_skipper())
                .filter_map(|w| desktop.frame(w, width))
                .any(|frame| frame.intersects(spot)),
            // Without the add-on, only the window in front is known.
            _ => self.active_rect.is_some_and(|r| r.intersects(spot)),
        }
    }

    pub(super) fn paint_corner(&mut self) {
        if let (Some(overlay), Some(x11)) = (&mut self.corner.overlay, &self.x11) {
            overlay.present(x11);
        }
    }

    /// At his desk: in focus, with nowhere to be.
    pub(super) fn at_desk(&self) -> bool {
        let powered = self.robot.as_ref().is_some_and(|r| r.power.is_none());
        self.focusing()
            && powered
            && self.running.is_none()
            && self.reflex_move.is_none()
            && self.drag.is_none()
            && !self.flying()
    }
}

#[cfg(test)]
mod tests {
    use skipper_protocol::Mood;

    use super::*;

    fn cubes(n: usize) -> Stands {
        Stands {
            cubes: vec![true; n],
            ..Stands::default()
        }
    }

    #[test]
    fn a_new_cube_shows_once_he_has_put_it_down() {
        let t0 = Instant::now();
        let mut c = Corner::default();
        assert!(!c.wanted(t0));
        c.tell(cubes(1), false, t0);
        c.settle();
        // Both in one frame, the message first.
        c.tell(cubes(2), true, t0);
        c.hold(true);
        c.settle();
        assert_eq!((c.stands.clone(), c.cube()), (Some(cubes(1)), Some(true)));
        c.covered = true;
        // Covered or not, it's on show for as long as he takes, then ten seconds more.
        let put = t0 + Duration::from_secs(30);
        assert!(c.wanted(put));
        c.let_go(put);
        c.settle();
        assert_eq!((c.stands.clone(), c.cube()), (Some(cubes(2)), None));
        assert!(c.wanted(put + Duration::from_secs(9)));
        assert!(!c.wanted(put + Duration::from_secs(10)));
        c.covered = false;
        assert!(c.wanted(put + Duration::from_secs(99)));
    }

    #[test]
    fn the_crew_stay_when_the_rest_changes_and_look_about() {
        let t0 = Instant::now();
        let hand = |mood| Hand {
            paint: skipper_protocol::Paint::Blue,
            mood,
            duty: skipper_protocol::Duty::Fix,
        };
        let mut c = Corner::default();
        c.crew(vec![hand(Mood::Thinking)]);
        c.tell(cubes(1), false, t0);
        c.settle();
        assert_eq!(c.stands.as_ref().unwrap().crew.len(), 1);
        c.look_about(t0);
        c.look_about(t0 + BEAT / 2);
        assert_eq!((c.beat, c.next_beat), (1, Some(t0 + BEAT)));
        c.look_about(t0 + BEAT);
        assert_eq!(c.beat, 2);
        // Back and pleased: nothing moves, and nothing wakes him for it.
        c.crew(vec![hand(Mood::Pleased)]);
        c.settle();
        c.look_about(t0 + BEAT * 9);
        assert_eq!((c.beat, c.next_beat), (0, None));
    }

    #[test]
    fn letting_go_of_nothing_shows_nothing() {
        let t0 = Instant::now();
        let mut c = Corner::default();
        c.tell(cubes(1), true, t0);
        c.let_go(t0 + Duration::from_secs(9));
        assert_eq!(c.until, Some(t0 + SHOWN_FOR));
    }
}
