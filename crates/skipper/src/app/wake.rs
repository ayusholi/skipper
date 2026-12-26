//! Switching on and off, and the first word after waking.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use skipper_protocol::{BodyEvent, Outcome, Work};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use winit::event_loop::ActiveEventLoop;

use crate::lines;
use crate::render::animation::Expression;
use crate::render::power::{self, CENTRE, Look, Phase, Power};
use crate::render::robot::{BOX, INSET};
use crate::sound::{Cue, Sound};
use crate::watch::apps::{Scan, pretty_name};
use crate::watch::shell;
use crate::watch::work;

use super::{App, Robot};

/// After waking, how long to give the brain before he speaks for himself.
const OFFLINE_GRACE: Duration = Duration::from_secs(4);

impl App {
    /// Start switching on. Called once the robot window exists.
    pub(super) fn begin_waking(&mut self, now: Instant) {
        let Some(robot) = self.robot.as_mut() else {
            return;
        };
        let power = Power::waking(now);
        robot.power = Some(power);
        robot.look = power.look(now);
        // Eyes shut until he's properly on.
        robot
            .animator
            .react(now, Expression::Sleeping, power::EYES_SHUT);
        self.beep(Cue::Own(Sound::Whirr));
    }

    /// Doze off and switch off, then quit. Where that can't be shown (hidden,
    /// or out on a trip), quit at once.
    pub(super) fn go_to_sleep(&mut self, event_loop: &ActiveEventLoop) {
        // Before the activity stops, so a landing it starts isn't cut off.
        self.cancel_reflex_move();
        self.stop_activity(Outcome::Interrupted);
        let busy = self.trip.is_some() || self.visit.is_some();
        if self.hidden || busy || self.robot.is_none() {
            return event_loop.exit();
        }
        if self.sleeping() {
            return;
        }
        log!("going to sleep");
        self.end_drag();
        self.press = None;
        self.menu = None;
        self.close_input(false);
        self.close_bubble();
        self.badges.clear();
        let now = Instant::now();
        if let Some(robot) = self.robot.as_mut() {
            robot.power = Some(Power::sleeping(now));
            robot.animator.react(
                now,
                Expression::Sleeping,
                power::SLEEP + Duration::from_secs(1),
            );
            robot.next_frame = now;
        }
        self.beep(Cue::Own(Sound::Sleepy));
    }

    /// Switching off: input is ignored and nothing new is shown.
    pub(super) fn sleeping(&self) -> bool {
        self.robot
            .as_ref()
            .and_then(|r| r.power)
            .is_some_and(|p| p.phase == Phase::Sleeping)
    }

    /// Still switching on: the brain's lines wait until he's up.
    pub(super) fn waking(&self, now: Instant) -> bool {
        self.robot
            .as_ref()
            .and_then(|r| r.power)
            .is_some_and(|p| p.phase == Phase::Waking && !p.done(now))
    }

    /// Advance switching on or off. False: he has switched off and the app should end.
    pub(super) fn step_power(robot: &mut Robot, now: Instant) -> bool {
        let Some(power) = robot.power else {
            return true;
        };
        robot.look = power.look(now);
        robot.overlay.window.request_redraw();
        if power.done(now) {
            match power.phase {
                Phase::Sleeping => return false,
                Phase::Waking => {
                    robot.power = None;
                    robot.look = Look::NORMAL;
                    robot.drawn_key = None;
                }
            }
        }
        true
    }

    /// Once he's up, tell the brain, which answers with a greeting. Without a
    /// brain he says a line of his own.
    pub(super) fn report_awake(&mut self, event_loop: &ActiveEventLoop, now: Instant) {
        if self.said_awake || self.waking(now) || self.sleeping() {
            return;
        }
        if self.brain.online() {
            self.said_awake = true;
            log!("awake; telling the brain");
            let work = self.work();
            self.brain.send(BodyEvent::Awake { work });
            return;
        }
        let waited = now.saturating_duration_since(self.started) >= power::WAKE + OFFLINE_GRACE;
        if self.brain.linked() && !waited {
            return;
        }
        self.said_awake = true;
        if self.silenced() || self.hidden {
            return;
        }
        let line = if self.brain.linked() {
            lines::AWAKE_OFFLINE
        } else {
            lines::AWAKE_ALONE
        };
        self.say(event_loop, line, true);
    }

    /// Remember which app is in front, by name.
    pub(super) fn note_front_app(&mut self, scan: &Scan) {
        // The add-on's own names are better, and set as the focus moves.
        if !shell::present() {
            self.front_app = front_app(scan);
        }
    }

    pub(super) fn work(&self) -> Work {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let dirs: Vec<PathBuf> = self
            .config
            .work_dirs
            .iter()
            .filter_map(|d| work::expand(d, home.as_deref()))
            .collect();
        Work {
            repo: work::latest_repo(&dirs, SystemTime::now()),
            app: self.front_app.clone(),
        }
    }
}

/// The focused app's name, unless it's Skipper or the desktop.
fn front_app(scan: &Scan) -> Option<String> {
    let active = scan.active?;
    scan.windows
        .iter()
        .find(|w| w.id == active)
        .filter(|w| !matches!(w.ignored, Some("Skipper itself" | "desktop")))
        .map(|w| pretty_name(&w.class))
}

/// Draw him upright off to one side, then lay that on the window leaning by
/// `tilt` and sized by `look`, with the glow over it.
pub(super) fn render_shaped(robot: &mut Robot) {
    let look = robot.look;
    let target = &mut robot.overlay.pixmap;
    let scale = robot.overlay.window.scale_factor() as f32;
    target.fill(tiny_skia::Color::TRANSPARENT);
    let (sx, sy) = look.scale;
    if sx * sy > 1e-4
        && let Some(mut upright) = Pixmap::new(target.width(), target.height())
    {
        robot.renderer.render(&mut upright, &robot.pose);
        let (gx, gy) = ((CENTRE.0 + INSET.0) * scale, (CENTRE.1 + INSET.1) * scale);
        let shape = Transform::from_rotate_at(robot.tilt.to_degrees(), gx, gy)
            .pre_translate(gx, gy)
            .pre_scale(sx, sy)
            .pre_translate(-gx, -gy);
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        target.draw_pixmap(0, 0, upright.as_ref(), &paint, shape, None);
    }
    power::draw_glow(target, &look, BOX.0 - 2.0 * INSET.0, scale);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::apps::AppWindow;

    fn window(id: u32, class: &str, ignored: Option<&'static str>) -> AppWindow {
        AppWindow {
            id,
            class: class.into(),
            ignored,
            ..AppWindow::default()
        }
    }

    #[test]
    fn front_app_is_the_focused_one_by_name() {
        let mut scan = Scan {
            windows: vec![
                window(1, "code", None),
                window(2, "skipper", Some("Skipper itself")),
                window(3, "Gimp", Some("never_flag")),
            ],
            active: Some(1),
            ..Scan::default()
        };
        assert_eq!(front_app(&scan).as_deref(), Some("Code"));
        // Never offered for closing, but still what they're using.
        scan.active = Some(3);
        assert_eq!(front_app(&scan).as_deref(), Some("Gimp"));
        scan.active = Some(2);
        assert_eq!(front_app(&scan), None);
        scan.active = None;
        assert_eq!(front_app(&scan), None);
    }
}
