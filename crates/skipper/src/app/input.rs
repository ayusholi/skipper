//! The command box: the one window of ours that takes the keyboard.

use std::time::{Duration, Instant};

use winit::dpi::PhysicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::platform::x11::WindowType;

use crate::render::input::{self, Field};
use crate::window::Overlay;
use crate::window::geometry::{figure_rect, place_bubble};

use super::{App, Error, robot_area};

/// Focus can flicker while the window is settling; ignore a loss this early.
const SETTLE: Duration = Duration::from_millis(200);

pub(super) struct InputBox {
    pub(super) overlay: Overlay,
    field: Field,
    /// We've asked the window manager for the keyboard.
    asked: bool,
    focused: Option<Instant>,
    /// The window that had the keyboard before, if it was an X11 one.
    previous: Option<u32>,
}

impl App {
    pub(super) fn open_input(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(e) = self.create_input(event_loop) {
            log!("couldn't open the input box: {e}");
        }
    }

    fn create_input(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Error> {
        self.cancel_reflex_move();
        self.stop_activity(skipper_protocol::Outcome::Interrupted);
        self.menu = None;
        self.close_bubble();
        let (Some(x11), Some(robot), Some(text)) = (&self.x11, &self.robot, &self.text) else {
            return Ok(());
        };
        let previous = x11.active_window();
        let scale = robot.overlay.window.scale_factor() as f32;
        let (w, h) = input::size(scale);
        let at = place_bubble(
            figure_rect(robot.overlay.rect(), scale),
            (w as i32, h as i32),
            robot_area(x11, robot),
            None,
        );
        let mut overlay = Overlay::create_typing(
            event_loop,
            x11,
            "Skipper input",
            PhysicalSize::new(w, h).into(),
            WindowType::Utility,
        )?;
        let field = Field::default();
        input::draw(&mut overlay.pixmap, text, &field, scale);
        overlay.show(at.x, at.y);
        self.input = Some(InputBox {
            overlay,
            field,
            asked: false,
            focused: None,
            previous,
        });
        Ok(())
    }

    /// Close the box; `give_back` returns the keyboard to whoever had it.
    pub(super) fn close_input(&mut self, give_back: bool) {
        let Some(closed) = self.input.take() else {
            return;
        };
        let previous = closed.previous;
        drop(closed); // destroys the window; the window manager refocuses
        if give_back && let (Some(x11), Some(window)) = (&self.x11, previous) {
            x11.activate(window);
        }
    }

    pub(super) fn input_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        let ctrl = self.modifiers.control_key();
        let (Some(input), Some(x11)) = (self.input.as_mut(), self.x11.as_ref()) else {
            return;
        };
        match event {
            WindowEvent::RedrawRequested => {
                input.overlay.present(x11);
                // It's on screen by now, so it can be given the keyboard.
                if !input.asked {
                    input.asked = true;
                    input.overlay.take_focus(x11);
                }
            }
            WindowEvent::Focused(true) => input.focused = Some(Instant::now()),
            // Clicked elsewhere: put the box away, and leave focus where it went.
            WindowEvent::Focused(false) if input.focused.is_some_and(|t| t.elapsed() > SETTLE) => {
                self.close_input(false);
            }
            WindowEvent::CloseRequested => self.close_input(true),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        text,
                        state: ElementState::Pressed,
                        ..
                    },
                is_synthetic: false,
                ..
            } => {
                match logical_key {
                    Key::Named(NamedKey::Escape) => return self.close_input(true),
                    Key::Named(NamedKey::Enter) => {
                        let typed = input.field.text().to_string();
                        self.close_input(true);
                        return self.on_typed(event_loop, &typed);
                    }
                    Key::Named(NamedKey::Backspace) if ctrl => input.field.clear(),
                    Key::Named(NamedKey::Backspace) => input.field.backspace(),
                    Key::Character(c) if ctrl && c.as_str() == "u" => input.field.clear(),
                    _ if ctrl => return,
                    _ => match text {
                        Some(typed) => input.field.insert(&typed),
                        None => return,
                    },
                }
                if let Some(font) = &self.text {
                    let scale = input.overlay.window.scale_factor() as f32;
                    input::draw(&mut input.overlay.pixmap, font, &input.field, scale);
                    input.overlay.window.request_redraw();
                }
            }
            _ => {}
        }
    }
}
