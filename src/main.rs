mod animation;
mod app;
mod brain;
mod config;
mod geometry;
mod lines;
mod platform;
mod reactions;
mod render;
mod system;

use winit::event_loop::EventLoop;
use winit::platform::x11::EventLoopBuilderExtX11;

fn main() {
    // Wayland won't let a normal window pick its position or stay on top, and GNOME
    // has no layer-shell, so Skipper always runs through XWayland.
    let event_loop = match EventLoop::builder().with_x11().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("skipper: cannot open an X11 display (is XWayland running?): {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = event_loop.run_app(&mut app::App::with_default_config()) {
        eprintln!("skipper: event loop error: {e}");
        std::process::exit(1);
    }
}
