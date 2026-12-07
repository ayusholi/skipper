//! winit application: owns the windows and wires input, drawing and platform code.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::platform::x11::WindowType;
use winit::window::WindowId;

use crate::config::{self, Config, TimeOfDay};
use crate::render::animation::{Animator, Expression, Motion, Pose};
use crate::render::bubble::{self, BubbleLayout, Lifetime, Reveal, Tail};
use crate::render::menu::{self, ITEMS, MenuItem};
use crate::render::reactions::reaction_for;
use crate::render::robot::{FrameKey, RobotRenderer};
use crate::render::text::Text;
use crate::voice::{Event, Voice};
use crate::watch::system::SystemEvent;
use crate::window::geometry::{
    BubblePlacement, Rect, area_for, clamp_to_screen, is_drag, place_bubble, place_menu,
};
use crate::window::x11::X11;
use crate::window::{Overlay, start_position};

type Error = Box<dyn std::error::Error>;

/// Messages from background threads into the UI loop.
#[derive(Debug)]
pub enum UserEvent {
    /// Things that just happened on the system.
    System(Vec<SystemEvent>),
    /// The active window became, or stopped being, fullscreen.
    Fullscreen(bool),
    /// Change Skipper's lasting mood.
    Mood(Expression),
}

/// Robot window size in logical px.
const ROBOT_SIZE: f64 = 120.0;
/// How often the window catches up with the pointer during a drag. Motion events
/// alone won't do: moving the window under the pointer can swallow the next one.
const DRAG_STEP: Duration = Duration::from_millis(16);
/// A menu the pointer never visits closes itself after this long.
const MENU_UNTOUCHED: Duration = Duration::from_secs(5);
/// How often to look at the clock for the start and end of quiet hours.
const QUIET_CHECK: Duration = Duration::from_secs(5);

struct Robot {
    overlay: Overlay,
    animator: Animator,
    motion: Motion,
    next_frame: Instant,
    /// Pose to draw on the next RedrawRequested (also used for Expose repaints).
    pose: Pose,
    renderer: RobotRenderer,
    /// Key of the last frame drawn; idle ticks that wouldn't change a pixel are skipped.
    drawn_key: Option<FrameKey>,
    /// Where we last put the window (the WM moves it asynchronously).
    at: (i32, i32),
}

struct Bubble {
    overlay: Overlay,
    layout: BubbleLayout,
    placement: BubblePlacement,
    opened: Instant,
    /// What's currently drawn (typing progress + cursor).
    shown: Reveal,
    life: Lifetime,
}

struct Menu {
    overlay: Overlay,
    hovered: Option<usize>,
    /// The pointer has been inside; leaving again closes the menu.
    entered: bool,
    opened: Instant,
}

pub struct App {
    x11: Option<X11>,
    robot: Option<Robot>,
    bubble: Option<Bubble>,
    menu: Option<Menu>,
    voice: Voice,
    /// The mood to show outside quiet hours.
    mood: Expression,
    next_quiet_check: Instant,
    text: Option<Text>,
    modifiers: ModifiersState,
    config_path: PathBuf,
    config: Config,
    /// Latest pointer position inside the robot window (physical px).
    cursor: (f64, f64),
    /// Where the left button went down, while it's held and no drag has started.
    press: Option<(f64, f64)>,
    /// While dragging: where in the window the pointer grabbed it.
    drag: Option<(i32, i32)>,
    /// Out of the way because something is fullscreen.
    hidden: bool,
}

impl App {
    pub fn new(config_path: PathBuf, config: Config) -> App {
        let text = Text::load_mono();
        if text.is_none() {
            log!("no usable font found; speech bubbles are disabled");
        }
        let voice = Voice::new(
            config.sass_level,
            config.quiet_hours.clone(),
            config.stand_down,
            seed(),
        );
        App {
            x11: None,
            robot: None,
            bubble: None,
            menu: None,
            voice,
            mood: Expression::Idle,
            next_quiet_check: Instant::now(),
            text,
            modifiers: ModifiersState::default(),
            config_path,
            config,
            cursor: (0.0, 0.0),
            press: None,
            drag: None,
            hidden: false,
        }
    }

    fn create_robot(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Error> {
        let x11 = X11::connect()?;
        let size = LogicalSize::new(ROBOT_SIZE, ROBOT_SIZE).into();
        let overlay = Overlay::create(event_loop, &x11, "Skipper", size, WindowType::Utility)?;

        let scale = overlay.window.scale_factor();
        let size = (
            overlay.pixmap.width() as i32,
            overlay.pixmap.height() as i32,
        );
        let (x, y) =
            start_position(&x11, self.config.position, size, scale).ok_or("no monitor found")?;
        if !self.hidden {
            overlay.show(x, y);
        }

        let now = Instant::now();
        let animator = Animator::new(now, seed());
        self.robot = Some(Robot {
            overlay,
            animator,
            motion: Motion::new(now),
            next_frame: now,
            pose: Pose::rest(),
            renderer: RobotRenderer::new(scale as f32),
            drawn_key: None,
            at: (x, y),
        });
        self.x11 = Some(x11);
        Ok(())
    }

    fn save_config(&mut self) {
        let Some(position) = self.config.position else {
            return;
        };
        if let Err(e) = config::save_position(&self.config_path, position) {
            log!("couldn't save {}: {e}", self.config_path.display());
        }
    }

    // ---- robot input ---------------------------------------------------------

    fn on_mouse(&mut self, event_loop: &ActiveEventLoop, button: MouseButton, state: ElementState) {
        match (button, state) {
            (MouseButton::Left, ElementState::Pressed) => {
                self.menu = None;
                self.press = Some(self.cursor);
            }
            (MouseButton::Right, ElementState::Pressed) if self.drag.is_none() => {
                self.toggle_menu(event_loop)
            }
            (MouseButton::Left, ElementState::Released) => {
                if self.drag.is_some() {
                    self.drag_to_pointer();
                    self.end_drag();
                } else if self.press.take().is_some() {
                    // Released without having become a drag: that's a click.
                    self.toggle_bubble(event_loop);
                }
            }
            _ => {}
        }
    }

    fn on_cursor(&mut self, pos: (f64, f64)) {
        self.cursor = pos;
        let (Some(start), Some(robot)) = (self.press, self.robot.as_ref()) else {
            return;
        };
        if is_drag(start, pos, robot.overlay.window.scale_factor()) {
            // From here `about_to_wait` follows the pointer.
            self.press = None;
            self.drag = Some((start.0.round() as i32, start.1.round() as i32));
        }
    }

    /// Move the window under the pointer. False if the left button isn't held.
    fn drag_to_pointer(&mut self) -> bool {
        let (Some(grab), Some(x11), Some(robot)) = (self.drag, &self.x11, &mut self.robot) else {
            return false;
        };
        let Some((pointer, held)) = x11.pointer() else {
            return false;
        };
        let at = (pointer.0 - grab.0, pointer.1 - grab.1);
        if at != robot.at {
            robot.at = at;
            robot.overlay.move_to(at.0, at.1);
        }
        held
    }

    /// Drop the robot: pull it back on screen if need be, and remember the spot.
    fn end_drag(&mut self) {
        if self.drag.take().is_none() {
            return;
        }
        let (Some(x11), Some(robot)) = (&self.x11, &mut self.robot) else {
            return;
        };
        let size = robot.overlay.window.inner_size();
        let size = (size.width as i32, size.height as i32);
        let at = clamp_to_screen(robot.at, size, &x11.monitors());
        if at != robot.at {
            robot.at = at;
            robot.overlay.move_to(at.0, at.1);
        }
        self.config.position = Some(at);
        self.save_config();
    }

    fn on_robot_moved(&mut self, p: PhysicalPosition<i32>) {
        if let Some(robot) = self.robot.as_mut() {
            let s = robot.overlay.window.scale_factor();
            robot
                .motion
                .on_moved(((p.x as f64 / s) as f32, (p.y as f64 / s) as f32));
        }
        self.follow_robot();
    }

    // ---- fullscreen ------------------------------------------------------------

    /// Get out of the way while something is fullscreen, and come back after.
    fn set_hidden(&mut self, hidden: bool) {
        if hidden == self.hidden {
            return;
        }
        self.hidden = hidden;
        if hidden {
            log!("hiding while a window is fullscreen");
            self.end_drag();
            self.press = None;
            self.menu = None;
            self.close_bubble();
            if let Some(robot) = self.robot.as_ref() {
                robot.overlay.hide();
            }
        } else if let (Some(x11), Some(robot)) = (&self.x11, &mut self.robot) {
            log!("fullscreen over, coming back");
            robot.overlay.reshow(x11, robot.at.0, robot.at.1);
            robot.drawn_key = None;
            robot.next_frame = Instant::now();
        }
    }

    // ---- right-click menu ------------------------------------------------------

    fn toggle_menu(&mut self, event_loop: &ActiveEventLoop) {
        if self.menu.take().is_some() {
            return;
        }
        if let Err(e) = self.open_menu(event_loop) {
            log!("couldn't open menu: {e}");
        }
    }

    fn open_menu(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Error> {
        let (Some(x11), Some(robot), Some(text)) = (&self.x11, &self.robot, &self.text) else {
            return Ok(());
        };
        let scale = robot.overlay.window.scale_factor() as f32;
        let (w, h) = menu::menu_size(scale);
        let r = robot.overlay.rect();
        let at = (r.x + self.cursor.0 as i32, r.y + self.cursor.1 as i32);
        let (x, y) = place_menu(at, (w as i32, h as i32), robot_area(x11, robot));
        let mut overlay = Overlay::create(
            event_loop,
            x11,
            "Skipper menu",
            PhysicalSize::new(w, h).into(),
            WindowType::PopupMenu,
        )?;
        menu::draw_menu(&mut overlay.pixmap, text, None, scale);
        overlay.show(x, y);
        self.menu = Some(Menu {
            overlay,
            hovered: None,
            entered: false,
            opened: Instant::now(),
        });
        Ok(())
    }

    fn menu_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        let (Some(m), Some(x11)) = (self.menu.as_mut(), self.x11.as_ref()) else {
            return;
        };
        let scale = m.overlay.window.scale_factor();
        let hover = |m: &mut Menu, row: Option<usize>| {
            if row != m.hovered {
                m.hovered = row;
                if let Some(text) = &self.text {
                    menu::draw_menu(&mut m.overlay.pixmap, text, row, scale as f32);
                }
                m.overlay.window.request_redraw();
            }
        };
        match event {
            WindowEvent::RedrawRequested => m.overlay.present(x11),
            WindowEvent::CursorEntered { .. } => m.entered = true,
            WindowEvent::CursorMoved { position, .. } => {
                m.entered = true;
                hover(m, menu::hit_test(position.y / scale));
            }
            WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false) => self.menu = None,
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::Escape),
                        ..
                    },
                ..
            } => self.menu = None,
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            } => {
                let choice = m.hovered.map(|i| ITEMS[i].0);
                self.menu = None;
                match choice {
                    Some(MenuItem::Talk) => self.speak(event_loop, Event::Click, &[]),
                    Some(MenuItem::Quit) => event_loop.exit(),
                    None => {}
                }
            }
            _ => {}
        }
    }

    // ---- speech bubble -------------------------------------------------------

    /// Hovering holds the bubble open; clicking it pins it.
    fn bubble_event(&mut self, event: WindowEvent) {
        let (Some(b), Some(x11)) = (self.bubble.as_mut(), self.x11.as_ref()) else {
            return;
        };
        match event {
            WindowEvent::RedrawRequested => b.overlay.present(x11),
            WindowEvent::CursorEntered { .. } | WindowEvent::CursorMoved { .. } => {
                b.life.hover(Instant::now(), true)
            }
            WindowEvent::CursorLeft { .. } => b.life.hover(Instant::now(), false),
            WindowEvent::MouseInput {
                state: ElementState::Released,
                ..
            } => b.life.pin(),
            _ => {}
        }
    }

    fn toggle_bubble(&mut self, event_loop: &ActiveEventLoop) {
        if self.bubble.is_some() {
            self.close_bubble();
        } else {
            self.speak(event_loop, Event::Click, &[]);
        }
    }

    /// Say something about `event`, unless Skipper is meant to be silent.
    fn speak(&mut self, event_loop: &ActiveEventLoop, event: Event, vars: &[(&str, &str)]) {
        if let Some(line) = self.voice.line(event, TimeOfDay::local_now(), vars) {
            self.say(event_loop, &line, true);
        }
    }

    // ---- quiet -----------------------------------------------------------------

    /// Silence everything but the user's own reminders until switched off again.
    #[allow(dead_code)] // The tray menu will call this.
    fn set_stand_down(&mut self, event_loop: &ActiveEventLoop, on: bool) {
        if on {
            // Acknowledge first; once it's on, this line would be silenced too.
            self.speak(event_loop, Event::QuietModeOn, &[]);
        }
        self.voice.set_stand_down(on);
        self.config.stand_down = on;
        if let Err(e) = config::save_stand_down(&self.config_path, on) {
            log!("couldn't save {}: {e}", self.config_path.display());
        }
    }

    /// Asleep during quiet hours, otherwise the usual mood.
    fn apply_mood(&mut self, now: Instant) {
        let quiet = self.voice.is_quiet(TimeOfDay::local_now());
        if let Some(robot) = self.robot.as_mut() {
            let mood = if quiet {
                Expression::Sleeping
            } else {
                self.mood
            };
            robot.animator.set_mood(now, mood);
        }
    }

    /// Show `line` in a bubble (replacing any open one). `talk` flaps the mouth.
    fn say(&mut self, event_loop: &ActiveEventLoop, line: &str, talk: bool) {
        self.bubble = None;
        if let Err(e) = self.open_bubble(event_loop, line, talk) {
            log!("couldn't open speech bubble: {e}");
        }
    }

    fn open_bubble(
        &mut self,
        event_loop: &ActiveEventLoop,
        line: &str,
        talk: bool,
    ) -> Result<(), Error> {
        let (Some(x11), Some(robot), Some(text)) = (&self.x11, &mut self.robot, &self.text) else {
            return Ok(());
        };
        let scale = robot.overlay.window.scale_factor() as f32;
        let layout = bubble::layout(text, line, scale);
        let size = (layout.width as i32, layout.height as i32);
        let placement = place_bubble(robot.overlay.rect(), size, robot_area(x11, robot));

        let px = PhysicalSize::new(layout.width, layout.height).into();
        let mut overlay =
            Overlay::create(event_loop, x11, "Skipper says", px, WindowType::Tooltip)?;
        let shown = layout.reveal_at(Duration::ZERO);
        draw_bubble_into(&mut overlay, text, &layout, placement, scale, shown);
        overlay.show(placement.x, placement.y);

        let now = Instant::now();
        let typing = layout.typing_time();
        if talk {
            // Mouth flaps while the text types out.
            robot.animator.talk(now, typing.max(ms(600)));
        }
        self.bubble = Some(Bubble {
            overlay,
            layout,
            placement,
            opened: now,
            shown,
            life: Lifetime::new(now, typing),
        });
        Ok(())
    }

    /// Advance the bubble's typing/cursor; returns when it next needs a redraw.
    fn type_bubble(&mut self, now: Instant) -> Option<Instant> {
        let (Some(b), Some(text), Some(robot)) = (self.bubble.as_mut(), &self.text, &self.robot)
        else {
            return None;
        };
        let elapsed = now.saturating_duration_since(b.opened);
        let reveal = b.layout.reveal_at(elapsed);
        if reveal != b.shown {
            b.shown = reveal;
            let scale = robot.overlay.window.scale_factor() as f32;
            draw_bubble_into(&mut b.overlay, text, &b.layout, b.placement, scale, reveal);
            b.overlay.window.request_redraw();
        }
        Some(now + b.layout.next_change(elapsed))
    }

    fn close_bubble(&mut self) {
        self.bubble = None; // dropping the window destroys it
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.hush();
        }
    }

    /// Keep the bubble next to the robot while it's dragged.
    fn follow_robot(&mut self) {
        let (Some(x11), Some(robot), Some(bubble), Some(text)) =
            (&self.x11, &self.robot, &mut self.bubble, &self.text)
        else {
            return;
        };
        let size = (bubble.layout.width as i32, bubble.layout.height as i32);
        let placement = place_bubble(robot.overlay.rect(), size, robot_area(x11, robot));
        if placement == bubble.placement {
            return;
        }
        let w = &bubble.overlay.window;
        w.set_outer_position(PhysicalPosition::new(placement.x, placement.y));
        if (placement.tail_y, placement.tail_right)
            != (bubble.placement.tail_y, bubble.placement.tail_right)
        {
            let scale = w.scale_factor() as f32;
            draw_bubble_into(
                &mut bubble.overlay,
                text,
                &bubble.layout,
                placement,
                scale,
                bubble.shown,
            );
            bubble.overlay.window.request_redraw();
        }
        bubble.placement = placement;
    }

    fn redraw_robot(&mut self) {
        let (Some(robot), Some(x11)) = (self.robot.as_mut(), self.x11.as_ref()) else {
            return;
        };
        robot
            .renderer
            .render(&mut robot.overlay.pixmap, &robot.pose);
        robot.drawn_key = Some(robot.renderer.key(&robot.pose));
        robot.overlay.present(x11);
    }
}

impl App {
    /// Events change the face only; speech is for clicks.
    fn on_system(&mut self, events: Vec<SystemEvent>) {
        let Some(robot) = self.robot.as_mut() else {
            return;
        };
        let now = Instant::now();
        for event in events {
            let r = reaction_for(event);
            robot.animator.react(now, r.expression, r.duration);
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::System(events) => self.on_system(events),
            UserEvent::Fullscreen(on) => self.set_hidden(on),
            UserEvent::Mood(mood) => {
                self.mood = mood;
                self.apply_mood(Instant::now());
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.robot.is_some() {
            return;
        }
        if let Err(e) = self.create_robot(event_loop) {
            log!("could not start: {e}");
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let id_of = |o: &Overlay| o.window.id();
        match route(
            id,
            self.robot.as_ref().map(|r| id_of(&r.overlay)),
            self.bubble.as_ref().map(|b| id_of(&b.overlay)),
            self.menu.as_ref().map(|m| id_of(&m.overlay)),
        ) {
            Target::Robot => {}
            Target::Menu => return self.menu_event(event_loop, event),
            Target::Bubble => return self.bubble_event(event),
            // A window we already closed: winit still delivers its queued input.
            Target::Stale => return,
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => self.redraw_robot(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => self.on_cursor((position.x, position.y)),
            WindowEvent::MouseInput { button, state, .. } => {
                self.on_mouse(event_loop, button, state)
            }
            WindowEvent::Moved(p) => self.on_robot_moved(p),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(key),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => match key {
                KeyCode::KeyQ if self.modifiers.control_key() => event_loop.exit(),
                KeyCode::Escape => {
                    self.menu = None;
                    self.close_bubble();
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Drive the animation: wake ~30×/s, redraw only if something changed, then sleep.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if self.hidden {
            // Nothing to animate; sleep until an event.
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let hide_at = self.bubble.as_ref().and_then(|b| b.life.deadline());
        if hide_at.is_some_and(|t| now >= t) {
            self.close_bubble();
        }
        // If the button is already up, we missed the release.
        if self.drag.is_some() && !self.drag_to_pointer() {
            self.end_drag();
        }
        let drag_wake = self.drag.map(|_| now + DRAG_STEP);
        let menu_wake = match &self.menu {
            Some(m) if !m.entered && now >= m.opened + MENU_UNTOUCHED => {
                self.menu = None;
                None
            }
            Some(m) if !m.entered => Some(m.opened + MENU_UNTOUCHED),
            _ => None,
        };
        let bubble_wake = self.type_bubble(now);
        if now >= self.next_quiet_check {
            self.next_quiet_check = now + QUIET_CHECK;
            self.apply_mood(now);
        }
        let Some(robot) = self.robot.as_mut() else {
            return;
        };
        if now >= robot.next_frame {
            robot.motion.step(now);
            let base = robot.animator.pose(now);
            let lag = robot.motion.head_offset();
            robot.pose = Pose {
                head: (base.head.0 + lag.0, base.head.1 + lag.1),
                tread: robot.motion.tread(),
                ..base
            };
            if robot.drawn_key != Some(robot.renderer.key(&robot.pose)) {
                robot.overlay.window.request_redraw();
            }
            robot.next_frame = robot.animator.next_frame(now);
        }
        let hide_at = self.bubble.as_ref().and_then(|b| b.life.deadline());
        let wake = [bubble_wake, menu_wake, hide_at, drag_wake]
            .into_iter()
            .flatten()
            .fold(robot.next_frame, Instant::min);
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.end_drag();
    }
}

fn draw_bubble_into(
    o: &mut Overlay,
    text: &Text,
    l: &BubbleLayout,
    p: BubblePlacement,
    scale: f32,
    reveal: Reveal,
) {
    let tail = Tail {
        y: p.tail_y as f32,
        right: p.tail_right,
    };
    bubble::draw_bubble(&mut o.pixmap, text, l, tail, scale, reveal);
}

/// Which of our windows an event belongs to.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    Robot,
    Bubble,
    Menu,
    /// Not a live window of ours (e.g. a bubble closed a moment ago).
    Stale,
}

fn route<T: PartialEq>(id: T, robot: Option<T>, bubble: Option<T>, menu: Option<T>) -> Target {
    let is = |w: &Option<T>| w.as_ref().is_some_and(|w| *w == id);
    if is(&menu) {
        Target::Menu
    } else if is(&bubble) {
        Target::Bubble
    } else if is(&robot) {
        Target::Robot
    } else {
        Target::Stale
    }
}

/// Work area of the monitor the robot is on (primary output as a last resort).
fn robot_area(x11: &X11, robot: &Robot) -> Rect {
    area_for(&x11.work_areas(), &x11.monitors(), robot.overlay.rect())
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_for_unknown_windows_are_dropped() {
        // Ids: robot 1, bubble 2, menu 3. A just-closed bubble's late click (id 9)
        // must not reach the robot and reopen a bubble.
        let r = |id| route(id, Some(1), Some(2), Some(3));
        assert_eq!(r(1), Target::Robot);
        assert_eq!(r(2), Target::Bubble);
        assert_eq!(r(3), Target::Menu);
        assert_eq!(r(9), Target::Stale);
        assert_eq!(
            route(2, Some(1), None, None),
            Target::Stale,
            "bubble already closed"
        );
    }
}
