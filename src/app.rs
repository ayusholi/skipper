//! winit application: owns the windows and wires input, drawing and platform code.

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::platform::x11::{WindowAttributesExtX11, WindowType};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

use crate::geometry::{bottom_right, pick_work_area};
use crate::platform::x11::{Presenter, X11};

/// Robot window size in logical px.
const ROBOT_SIZE: f64 = 120.0;
/// Gap between the robot and the work-area edge, logical px.
const MARGIN: f64 = 16.0;

struct Robot {
    #[expect(dead_code, reason = "keeps the window alive; read from milestone 4 on")]
    window: Window,
    presenter: Presenter,
    pixmap: Pixmap,
}

#[derive(Default)]
pub struct App {
    x11: Option<X11>,
    robot: Option<Robot>,
    modifiers: ModifiersState,
}

impl App {
    fn create_robot(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn std::error::Error>> {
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
            eprintln!("skipper: window depth is {}, transparency will not work", presenter.depth());
        }
        let pixmap = Pixmap::new(size.width, size.height).ok_or("bad window size")?;

        window.set_visible(true);
        window.request_redraw();
        self.robot = Some(Robot { window, presenter, pixmap });
        self.x11 = Some(x11);
        Ok(())
    }

    fn redraw(&mut self) {
        let (Some(robot), Some(x11)) = (self.robot.as_mut(), self.x11.as_ref()) else {
            return;
        };
        draw_placeholder(&mut robot.pixmap);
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
}

fn x11_window_id(window: &Window) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// Milestone-1 stand-in: a translucent teal disc, to prove per-pixel alpha works.
fn draw_placeholder(pm: &mut Pixmap) {
    pm.fill(Color::TRANSPARENT);
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let Some(path) = PathBuilder::from_circle(w / 2.0, h / 2.0, w * 0.4) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(0, 170, 170, 160);
    paint.anti_alias = true;
    pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
}
