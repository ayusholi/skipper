//! winit application: owns the windows and wires input, drawing and platform code.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize, Size};
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::platform::x11::{WindowAttributesExtX11, WindowType};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

use crate::animation::{Animator, Motion, Pose};
use crate::brain::{Brain, LocalLines};
use crate::config::{self, Config};
use crate::geometry::{
    BubblePlacement, Rect, area_for, bottom_right, is_drag, pick_work_area, place_bubble,
    place_menu, restore_position,
};
use crate::platform::x11::{Presenter, X11};
use crate::reactions::reaction_for;
use crate::render::bubble::{self, BubbleLayout, Reveal, Tail};
use crate::render::menu::{self, ITEMS, MenuItem};
use crate::render::robot::{FrameKey, RobotRenderer};
use crate::render::text::Text;
use crate::system::SystemEvent;

type Error = Box<dyn std::error::Error>;

/// Messages from background threads into the UI loop.
#[derive(Debug)]
pub enum UserEvent {
    /// Things that just happened on the system.
    System(Vec<SystemEvent>),
}

/// Robot window size in logical px.
const ROBOT_SIZE: f64 = 120.0;
/// Gap between the robot and the work-area edge, logical px.
const MARGIN: f64 = 16.0;
/// Save the position this long after the last move event.
const SAVE_DELAY: Duration = Duration::from_millis(500);
/// A menu the pointer never visits closes itself after this long.
const MENU_UNTOUCHED: Duration = Duration::from_secs(5);

/// A borderless, transparent, always-on-top X11 window we paint ourselves.
struct Overlay {
    window: Window,
    presenter: Presenter,
    pixmap: Pixmap,
}

impl Overlay {
    /// Created hidden; call `show()` once it's positioned.
    fn create(
        event_loop: &ActiveEventLoop,
        x11: &X11,
        title: &str,
        size: Size,
        kind: WindowType,
    ) -> Result<Overlay, Error> {
        let attrs = WindowAttributes::default()
            .with_title(title)
            .with_inner_size(size)
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_x11_window_type(vec![kind])
            .with_name("skipper", "skipper");
        let window = event_loop.create_window(attrs)?;
        let xid = x11_window_id(&window).ok_or("not an X11 window")?;
        x11.apply_companion_hints(xid)?;
        let presenter = Presenter::new(x11, xid)?;
        if presenter.depth() != 32 {
            eprintln!(
                "skipper: window depth is {}, transparency will not work",
                presenter.depth()
            );
        }
        let size = window.inner_size();
        let pixmap = Pixmap::new(size.width, size.height).ok_or("bad window size")?;
        Ok(Overlay {
            window,
            presenter,
            pixmap,
        })
    }

    fn show(&self, x: i32, y: i32) {
        self.window.set_outer_position(PhysicalPosition::new(x, y));
        self.window.set_visible(true);
        self.window.request_redraw();
    }

    fn present(&mut self, x11: &X11) {
        if let Err(e) = self.presenter.present(x11, &self.pixmap) {
            eprintln!("skipper: present failed: {e}");
        }
    }

    /// Window rectangle in X root coordinates (physical px).
    fn rect(&self) -> Rect {
        let p = self.window.outer_position().unwrap_or_default();
        let s = self.window.inner_size();
        Rect::new(p.x, p.y, s.width as i32, s.height as i32)
    }
}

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
}

struct Bubble {
    overlay: Overlay,
    layout: BubbleLayout,
    placement: BubblePlacement,
    opened: Instant,
    /// What's currently drawn (typing progress + cursor).
    shown: Reveal,
    close_at: Instant,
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
    brain: Box<dyn Brain>,
    text: Option<Text>,
    modifiers: ModifiersState,
    config_path: PathBuf,
    config: Config,
    /// Latest pointer position inside the robot window (physical px).
    cursor: (f64, f64),
    /// Where the left button went down, while it's held and no drag has started.
    press: Option<(f64, f64)>,
    /// Set once the user has dragged; only then do we persist the position.
    moved_by_user: bool,
    save_due: Option<Instant>,
}

impl App {
    pub fn new(config_path: PathBuf) -> App {
        let config = Config::load_from(&config_path);
        let text = Text::load_mono();
        if text.is_none() {
            eprintln!("skipper: no usable font found; speech bubbles are disabled");
        }
        App {
            x11: None,
            robot: None,
            bubble: None,
            menu: None,
            brain: Box::new(LocalLines::new(seed())),
            text,
            modifiers: ModifiersState::default(),
            config_path,
            config,
            cursor: (0.0, 0.0),
            press: None,
            moved_by_user: false,
            save_due: None,
        }
    }

    pub fn with_default_config() -> App {
        App::new(config::default_path())
    }

    fn create_robot(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Error> {
        let x11 = X11::connect()?;
        let size = LogicalSize::new(ROBOT_SIZE, ROBOT_SIZE).into();
        let overlay = Overlay::create(event_loop, &x11, "Skipper", size, WindowType::Utility)?;

        // Where the user left it, if that spot still exists; else bottom-right of
        // the primary monitor's work area.
        let scale = overlay.window.scale_factor();
        let (w, h) = (
            overlay.pixmap.width() as i32,
            overlay.pixmap.height() as i32,
        );
        let output = x11.primary_or_first().ok_or("no monitor found")?;
        let mut areas = x11.work_areas();
        let margin = (MARGIN * scale).round() as i32;
        let corner = bottom_right(pick_work_area(&areas, output), w, h, margin);
        if areas.is_empty() {
            areas = x11.monitors();
            areas.push(output);
        }
        let (x, y) = restore_position(self.config.position, (w, h), &areas, corner);
        overlay.show(x, y);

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
        });
        self.x11 = Some(x11);
        Ok(())
    }

    fn save_config(&mut self) {
        self.save_due = None;
        if let Err(e) = self.config.save_to(&self.config_path) {
            eprintln!("skipper: couldn't save {}: {e}", self.config_path.display());
        }
    }

    // ---- robot input ---------------------------------------------------------

    fn on_mouse(&mut self, event_loop: &ActiveEventLoop, button: MouseButton, state: ElementState) {
        match (button, state) {
            (MouseButton::Left, ElementState::Pressed) => {
                self.menu = None;
                self.press = Some(self.cursor);
            }
            (MouseButton::Right, ElementState::Pressed) => self.toggle_menu(event_loop),
            // Released without having become a drag: that's a click.
            (MouseButton::Left, ElementState::Released) if self.press.take().is_some() => {
                self.toggle_bubble(event_loop);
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
            // Hand the move to the window manager. It swallows the button release,
            // so forget the press now.
            self.press = None;
            self.moved_by_user = true;
            if let Err(e) = robot.overlay.window.drag_window() {
                eprintln!("skipper: drag failed: {e}");
            }
        }
    }

    fn on_robot_moved(&mut self, p: PhysicalPosition<i32>) {
        if let Some(robot) = self.robot.as_mut() {
            let s = robot.overlay.window.scale_factor();
            robot
                .motion
                .on_moved(((p.x as f64 / s) as f32, (p.y as f64 / s) as f32));
        }
        if self.moved_by_user {
            self.config.position = Some((p.x, p.y));
            self.save_due = Some(Instant::now() + SAVE_DELAY);
        }
        self.follow_robot();
    }

    // ---- right-click menu ------------------------------------------------------

    fn toggle_menu(&mut self, event_loop: &ActiveEventLoop) {
        if self.menu.take().is_some() {
            return;
        }
        if let Err(e) = self.open_menu(event_loop) {
            eprintln!("skipper: couldn't open menu: {e}");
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
                    Some(MenuItem::Talk) => {
                        let line = self.brain.on_click();
                        self.say(event_loop, &line, true);
                    }
                    Some(MenuItem::Quit) => event_loop.exit(),
                    None => {}
                }
            }
            _ => {}
        }
    }

    // ---- speech bubble -------------------------------------------------------

    fn toggle_bubble(&mut self, event_loop: &ActiveEventLoop) {
        if self.bubble.is_some() {
            self.close_bubble();
        } else {
            let line = self.brain.on_click();
            self.say(event_loop, &line, true);
        }
    }

    /// Show `line` in a bubble (replacing any open one). `talk` flaps the mouth.
    fn say(&mut self, event_loop: &ActiveEventLoop, line: &str, talk: bool) {
        self.bubble = None;
        if let Err(e) = self.open_bubble(event_loop, line, talk) {
            eprintln!("skipper: couldn't open speech bubble: {e}");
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
        let chars = line.chars().count() as u32;
        let typing = layout.typing_time();
        if talk {
            // Mouth flaps while the text types out.
            robot.animator.talk(now, typing.max(ms(600)));
        }
        let read_time = (ms(2500) + Duration::from_millis(55) * chars).clamp(ms(3500), ms(9000));
        self.bubble = Some(Bubble {
            overlay,
            layout,
            placement,
            opened: now,
            shown,
            close_at: now + typing + read_time,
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
        if (placement.tail_x, placement.tail_up)
            != (bubble.placement.tail_x, bubble.placement.tail_up)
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
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.robot.is_some() {
            return;
        }
        if let Err(e) = self.create_robot(event_loop) {
            eprintln!("skipper: could not start: {e}");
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
            Target::Bubble => {
                match event {
                    WindowEvent::RedrawRequested => {
                        if let (Some(b), Some(x11)) = (self.bubble.as_mut(), self.x11.as_ref()) {
                            b.overlay.present(x11);
                        }
                    }
                    // Clicking the bubble dismisses it.
                    WindowEvent::MouseInput {
                        state: ElementState::Released,
                        ..
                    } => self.close_bubble(),
                    _ => {}
                }
                return;
            }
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
        if self.save_due.is_some_and(|t| now >= t) {
            self.save_config();
        }
        if self.bubble.as_ref().is_some_and(|b| now >= b.close_at) {
            self.close_bubble();
        }
        let menu_wake = match &self.menu {
            Some(m) if !m.entered && now >= m.opened + MENU_UNTOUCHED => {
                self.menu = None;
                None
            }
            Some(m) if !m.entered => Some(m.opened + MENU_UNTOUCHED),
            _ => None,
        };
        let bubble_wake = self.type_bubble(now);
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
        let wake = [bubble_wake, menu_wake]
            .into_iter()
            .flatten()
            .fold(robot.next_frame, Instant::min);
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if self.save_due.is_some() {
            self.save_config();
        }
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
        x: p.tail_x as f32,
        up: p.tail_up,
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

fn x11_window_id(window: &Window) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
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
