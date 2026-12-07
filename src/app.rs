//! winit application: owns the windows and wires input, drawing and platform code.

use std::time::Instant;

use tiny_skia::Pixmap;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::platform::x11::{WindowAttributesExtX11, WindowType};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

use crate::animation::{Animator, Pose};
use crate::geometry::{bottom_right, pick_work_area};
use crate::platform::x11::{Presenter, X11};
use crate::render::robot::{FrameKey, RobotRenderer};

/// Robot window size in logical px.
const ROBOT_SIZE: f64 = 120.0;
/// Gap between the robot and the work-area edge, logical px.
const MARGIN: f64 = 16.0;

struct Robot {
    window: Window,
    presenter: Presenter,
    pixmap: Pixmap,
    animator: Animator,
    next_frame: Instant,
    /// Pose to draw on the next RedrawRequested (also used for Expose repaints).
    pose: Pose,
    renderer: RobotRenderer,
    /// Key of the last frame drawn; idle ticks that wouldn't change a pixel are skipped.
    drawn_key: Option<FrameKey>,
}

#[derive(Default)]
pub struct App {
    x11: Option<X11>,
    robot: Option<Robot>,
    modifiers: ModifiersState,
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

        // Place bottom-right of the primary monitor's work area.
        let size = window.inner_size();
        let scale = window.scale_factor();
        let output = x11.primary_output().ok_or("no primary monitor found")?;
        let area = pick_work_area(&x11.work_areas(), output);
        let (x, y) = bottom_right(
            area,
            size.width as i32,
            size.height as i32,
            (MARGIN * scale).round() as i32,
        );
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
        let Some(robot) = self.robot.as_mut() else {
            return;
        };
        let now = Instant::now();
        if now >= robot.next_frame {
            robot.pose = robot.animator.pose(now);
            if robot.drawn_key != Some(robot.renderer.key(&robot.pose)) {
                robot.window.request_redraw();
            }
            robot.next_frame = robot.animator.next_frame(now);
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(robot.next_frame));
    }
}

fn x11_window_id(window: &Window) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}
