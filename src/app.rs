//! winit application: owns the windows and wires input, drawing and platform code.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::platform::x11::{WindowAttributesExtX11, WindowType};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

use crate::animation::{Animator, Motion, Pose};
use crate::config::{self, Config};
use crate::geometry::{bottom_right, is_drag, pick_work_area, restore_position};
use crate::platform::x11::{Presenter, X11};
use crate::render::robot::{FrameKey, RobotRenderer};

/// Robot window size in logical px.
const ROBOT_SIZE: f64 = 120.0;
/// Gap between the robot and the work-area edge, logical px.
const MARGIN: f64 = 16.0;
/// Save the position this long after the last move event.
const SAVE_DELAY: Duration = Duration::from_millis(500);

struct Robot {
    window: Window,
    presenter: Presenter,
    pixmap: Pixmap,
    animator: Animator,
    motion: Motion,
    next_frame: Instant,
    /// Pose to draw on the next RedrawRequested (also used for Expose repaints).
    pose: Pose,
    renderer: RobotRenderer,
    /// Key of the last frame drawn; idle ticks that wouldn't change a pixel are skipped.
    drawn_key: Option<FrameKey>,
}

pub struct App {
    x11: Option<X11>,
    robot: Option<Robot>,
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
        App {
            x11: None,
            robot: None,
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

    fn save_config(&mut self) {
        self.save_due = None;
        if let Err(e) = self.config.save_to(&self.config_path) {
            eprintln!("skipper: couldn't save {}: {e}", self.config_path.display());
        }
    }

    fn on_mouse(&mut self, button: MouseButton, state: ElementState) {
        match (button, state) {
            (MouseButton::Left, ElementState::Pressed) => self.press = Some(self.cursor),
            // A click without a drag. Milestone 5 opens the speech bubble here.
            (MouseButton::Left, ElementState::Released) => self.press = None,
            _ => {}
        }
    }

    fn on_cursor(&mut self, pos: (f64, f64)) {
        self.cursor = pos;
        let (Some(start), Some(robot)) = (self.press, self.robot.as_ref()) else {
            return;
        };
        if is_drag(start, pos, robot.window.scale_factor()) {
            // Hand the move to the window manager. It swallows the button release,
            // so forget the press now.
            self.press = None;
            self.moved_by_user = true;
            if let Err(e) = robot.window.drag_window() {
                eprintln!("skipper: drag failed: {e}");
            }
        }
    }
}

impl App {
    fn create_robot(
        &mut self,
        event_loop: &ActiveEventLoop,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let x11 = X11::connect()?;
        let attrs = WindowAttributes::default()
            .with_title("Skipper")
            .with_inner_size(LogicalSize::new(ROBOT_SIZE, ROBOT_SIZE))
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_x11_window_type(vec![WindowType::Utility])
            .with_name("skipper", "skipper");
        let window = event_loop.create_window(attrs)?;
        let xid = x11_window_id(&window).ok_or("not an X11 window")?;

        // Where the user left it, if that spot still exists; else bottom-right of
        // the primary monitor's work area.
        let size = window.inner_size();
        let (w, h) = (size.width as i32, size.height as i32);
        let scale = window.scale_factor();
        let output = x11.primary_output().ok_or("no primary monitor found")?;
        let mut areas = x11.work_areas();
        let corner = bottom_right(
            pick_work_area(&areas, output),
            w,
            h,
            (MARGIN * scale).round() as i32,
        );
        if areas.is_empty() {
            areas.push(output);
        }
        let (x, y) = restore_position(self.config.position, (w, h), &areas, corner);
        window.set_outer_position(PhysicalPosition::new(x, y));

        x11.apply_companion_hints(xid)?;
        let presenter = Presenter::new(&x11, xid)?;
        if presenter.depth() != 32 {
            eprintln!(
                "skipper: window depth is {}, transparency will not work",
                presenter.depth()
            );
        }
        let pixmap = Pixmap::new(size.width, size.height).ok_or("bad window size")?;

        window.set_visible(true);
        window.request_redraw();
        let now = Instant::now();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        self.robot = Some(Robot {
            window,
            presenter,
            pixmap,
            animator: Animator::new(now, seed),
            motion: Motion::new(now),
            next_frame: now,
            pose: Pose::rest(),
            renderer: RobotRenderer::new(scale as f32),
            drawn_key: None,
        });
        self.x11 = Some(x11);
        Ok(())
    }

    fn redraw(&mut self) {
        let (Some(robot), Some(x11)) = (self.robot.as_mut(), self.x11.as_ref()) else {
            return;
        };
        robot.renderer.render(&mut robot.pixmap, &robot.pose);
        robot.drawn_key = Some(robot.renderer.key(&robot.pose));
        if let Err(e) = robot.presenter.present(x11, &robot.pixmap) {
            eprintln!("skipper: present failed: {e}");
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.robot.is_some() {
            return;
        }
        if let Err(e) = self.create_robot(event_loop) {
            eprintln!("skipper: could not start: {e}");
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => self.on_cursor((position.x, position.y)),
            WindowEvent::MouseInput { button, state, .. } => self.on_mouse(button, state),
            WindowEvent::Moved(p) => {
                if let Some(robot) = self.robot.as_mut() {
                    let s = robot.window.scale_factor();
                    robot
                        .motion
                        .on_moved(((p.x as f64 / s) as f32, (p.y as f64 / s) as f32));
                }
                if self.moved_by_user {
                    self.config.position = Some((p.x, p.y));
                    self.save_due = Some(Instant::now() + SAVE_DELAY);
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyQ),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } if self.modifiers.control_key() => event_loop.exit(),
            _ => {}
        }
    }

    /// Drive the animation: wake ~30×/s, redraw, then sleep (never busy-poll).
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if self.save_due.is_some_and(|t| now >= t) {
            self.save_config();
        }
        let Some(robot) = self.robot.as_mut() else {
            return;
        };
        if now >= robot.next_frame {
            robot.motion.step(now);
            robot.pose = Pose {
                head: robot.motion.head_offset(),
                tread: robot.motion.tread(),
                ..robot.animator.pose(now)
            };
            if robot.drawn_key != Some(robot.renderer.key(&robot.pose)) {
                robot.window.request_redraw();
            }
            robot.next_frame = robot.animator.next_frame(now);
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(robot.next_frame));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if self.save_due.is_some() {
            self.save_config();
        }
    }
}

fn x11_window_id(window: &Window) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}
