#[macro_use]
mod logging;

mod app;
mod config;
mod instance;
mod render;
mod sound;
mod tasks;
mod tray;
mod voice;
mod watch;
mod window;

use winit::event_loop::{EventLoop, EventLoopProxy};
use winit::platform::x11::EventLoopBuilderExtX11;

use crate::render::animation::Expression;

/// How often to ask how long input has been quiet.
const IDLE_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

/// How often to look at which apps are open.
const APPS_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

fn main() {
    let demo = std::env::args().any(|a| a == "--demo");
    let demo_moods = std::env::args().any(|a| a == "--demo-moods");
    logging::init(logging::default_path());
    // What the app watcher can see right now, then exit.
    if std::env::args().any(|a| a == "--list-windows") {
        let config = config::Config::load_or_create(&config::default_path());
        watch::apps::print_windows(config.never_flag);
        return;
    }
    // Ignores sound_enabled and quiet hours: asking to hear them is the point.
    // Runs beside a Skipper that's already up.
    if std::env::args().any(|a| a == "--demo-sounds") {
        sound::demo(config::Config::load_or_create(&config::default_path()).sound_volume);
        return;
    }

    // Bound to a name so the lock is held until main returns.
    let _instance = match instance::claim(&instance::name()) {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            log!("already running, exiting");
            return;
        }
        Err(e) => {
            log!("can't check for another Skipper, starting anyway: {e}");
            None
        }
    };
    log!("started");

    // Wayland won't let a normal window pick its position or stay on top, and GNOME
    // has no layer-shell, so Skipper always runs through XWayland.
    let event_loop = match EventLoop::<app::UserEvent>::with_user_event()
        .with_x11()
        .build()
    {
        Ok(el) => el,
        Err(e) => {
            log!("cannot open an X11 display (is XWayland running?): {e}");
            std::process::exit(1);
        }
    };

    let proxy = event_loop.create_proxy();
    let send = move |events| proxy.send_event(app::UserEvent::System(events)).is_ok();
    if demo {
        log!("demo mode, cycling through every reaction every 4 s");
        watch::system::spawn_demo(std::time::Duration::from_secs(4), send);
    } else {
        watch::system::spawn_watcher("/sys/class".into(), std::time::Duration::from_secs(2), send);
    }

    let proxy = event_loop.create_proxy();
    watch::idle::spawn(IDLE_EVERY, move |idle| {
        proxy.send_event(app::UserEvent::Idle(idle)).is_ok()
    });

    let proxy = event_loop.create_proxy();
    watch::fullscreen::spawn(move |change| {
        use watch::fullscreen::Change;
        proxy
            .send_event(match change {
                Change::Active(window) => app::UserEvent::Active(window),
                Change::Fullscreen(on) => app::UserEvent::Fullscreen(on),
            })
            .is_ok()
    });
    if demo_moods {
        spawn_mood_demo(event_loop.create_proxy());
    }

    let proxy = event_loop.create_proxy();
    let tray = tray::Tray::spawn(move |action| {
        let _ = proxy.send_event(app::UserEvent::Tray(action));
    });

    let config_path = config::default_path();
    let config = config::Config::load_or_create(&config_path);
    let proxy = event_loop.create_proxy();
    watch::apps::spawn(config.never_flag.clone(), APPS_EVERY, move |scan| {
        proxy.send_event(app::UserEvent::Apps(scan)).is_ok()
    });
    if let Err(e) = event_loop.run_app(&mut app::App::new(config_path, config, tray)) {
        log!("event loop error: {e}");
        std::process::exit(1);
    }
    log!("stopped");
}

/// `--demo-moods`: a new mood every 3 s.
fn spawn_mood_demo(proxy: EventLoopProxy<app::UserEvent>) {
    let spawned = std::thread::Builder::new()
        .name("skipper-mood-demo".into())
        .spawn(move || {
            for &mood in Expression::MOODS.iter().cycle() {
                std::thread::sleep(std::time::Duration::from_secs(3));
                log!("demo mood: {mood:?}");
                if proxy.send_event(app::UserEvent::Mood(mood)).is_err() {
                    return;
                }
            }
        });
    if let Err(e) = spawned {
        log!("couldn't start the mood demo: {e}");
    }
}
