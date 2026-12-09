//! A window we paint ourselves, and where the robot's window starts out.

use tiny_skia::Pixmap;
use winit::dpi::{PhysicalPosition, Size};
use winit::event_loop::ActiveEventLoop;
use winit::platform::x11::{WindowAttributesExtX11, WindowType};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes, WindowLevel};

use super::geometry::{Rect, bottom_right, clamp_to_screen, pick_work_area};
use super::x11::{Presenter, X11};

type Error = Box<dyn std::error::Error>;

/// Gap between the robot and the work-area edge, logical px.
const MARGIN: f64 = 16.0;

/// A borderless, transparent, always-on-top X11 window we paint ourselves.
pub struct Overlay {
    pub window: Window,
    xid: u32,
    presenter: Presenter,
    pub pixmap: Pixmap,
}

impl Overlay {
    /// Created hidden; call `show()` once it's positioned. Never takes the keyboard.
    pub fn create(
        event_loop: &ActiveEventLoop,
        x11: &X11,
        title: &str,
        size: Size,
        kind: WindowType,
    ) -> Result<Overlay, Error> {
        Overlay::build(event_loop, x11, title, size, kind, false)
    }

    /// A window that can be typed into.
    pub fn create_typing(
        event_loop: &ActiveEventLoop,
        x11: &X11,
        title: &str,
        size: Size,
        kind: WindowType,
    ) -> Result<Overlay, Error> {
        Overlay::build(event_loop, x11, title, size, kind, true)
    }

    fn build(
        event_loop: &ActiveEventLoop,
        x11: &X11,
        title: &str,
        size: Size,
        kind: WindowType,
        typing: bool,
    ) -> Result<Overlay, Error> {
        let attrs = WindowAttributes::default()
            .with_title(title)
            .with_inner_size(size)
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_active(typing)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_x11_window_type(vec![kind])
            .with_name("skipper", "skipper");
        let window = event_loop.create_window(attrs)?;
        let xid = x11_window_id(&window).ok_or("not an X11 window")?;
        x11.apply_companion_hints(xid, typing)?;
        let presenter = Presenter::new(x11, xid)?;
        if presenter.depth() != 32 {
            log!(
                "window depth is {}, transparency will not work",
                presenter.depth()
            );
        }
        let size = window.inner_size();
        let pixmap = Pixmap::new(size.width, size.height).ok_or("bad window size")?;
        Ok(Overlay {
            window,
            xid,
            presenter,
            pixmap,
        })
    }

    pub fn xid(&self) -> u32 {
        self.xid
    }

    /// Only meaningful for a typing window that's on screen.
    pub fn take_focus(&self, x11: &X11) {
        x11.activate(self.xid);
    }

    pub fn show(&self, x: i32, y: i32) {
        self.move_to(x, y);
        self.window.set_visible(true);
        self.window.request_redraw();
    }

    pub fn move_to(&self, x: i32, y: i32) {
        self.window.set_outer_position(PhysicalPosition::new(x, y));
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    /// Show again after `hide`. The WM forgets our hints when a window is unmapped.
    pub fn reshow(&self, x11: &X11, x: i32, y: i32) {
        if let Err(e) = x11.apply_companion_hints(self.xid, false) {
            log!("couldn't restore window hints: {e}");
        }
        self.show(x, y);
    }

    pub fn present(&mut self, x11: &X11) {
        if let Err(e) = self.presenter.present(x11, &self.pixmap) {
            log!("present failed: {e}");
        }
    }

    /// Window rectangle in X root coordinates (physical px).
    pub fn rect(&self) -> Rect {
        let p = self.window.outer_position().unwrap_or_default();
        let s = self.window.inner_size();
        Rect::new(p.x, p.y, s.width as i32, s.height as i32)
    }
}

/// Where the user left it, pulled back on screen if need be; with nothing saved,
/// the bottom-right of the primary monitor's work area. None if there's no monitor.
pub fn start_position(
    x11: &X11,
    saved: Option<(i32, i32)>,
    size: (i32, i32),
    scale: f64,
) -> Option<(i32, i32)> {
    let output = x11.primary_or_first()?;
    if let Some(saved) = saved {
        return Some(clamp_to_screen(saved, size, &x11.monitors()));
    }
    let margin = (MARGIN * scale).round() as i32;
    let area = pick_work_area(&x11.work_areas(), output);
    Some(bottom_right(area, size.0, size.1, margin))
}

fn x11_window_id(window: &Window) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}
