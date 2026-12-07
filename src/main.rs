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
    let demo = std::env::args().any(|a| a == "--demo");

    // Wayland won't let a normal window pick its position or stay on top, and GNOME
    // has no layer-shell, so Skipper always runs through XWayland.
    let event_loop = match EventLoop::<app::UserEvent>::with_user_event()
        .with_x11()
        .build()
    {
        Ok(el) => el,
        Err(e) => {
            eprintln!("skipper: cannot open an X11 display (is XWayland running?): {e}");
            std::process::exit(1);
        }
    };

    let proxy = event_loop.create_proxy();
    let send = move |snapshot, events| {
        proxy
            .send_event(app::UserEvent::System(snapshot, events))
            .is_ok()
    };
    if demo {
        eprintln!("skipper: demo mode, cycling through every reaction every 4 s");
        system::spawn_demo(std::time::Duration::from_secs(4), send);
    } else {
        system::spawn_watcher("/sys/class".into(), std::time::Duration::from_secs(2), send);
    }

    if let Err(e) = event_loop.run_app(&mut app::App::with_default_config()) {
        eprintln!("skipper: event loop error: {e}");
        std::process::exit(1);
    }
}
