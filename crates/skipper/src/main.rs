#[macro_use]
mod logging;

mod act;
mod app;
mod config;
mod instance;
mod lines;
mod link;
mod open;
mod quiet;
mod render;
mod sound;
mod sun;
mod tray;
mod watch;
mod window;

#[cfg(test)]
mod testutil;

use std::io::IsTerminal;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use winit::event_loop::{EventLoop, EventLoopProxy};
use winit::platform::x11::EventLoopBuilderExtX11;

use crate::render::animation::Expression;

/// How often to ask how long input has been quiet.
const IDLE_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

/// How often to look at which apps are open.
const APPS_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// How long `--sleep` waits for him to go.
const SLEEP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

const USAGE: &str = "skipper                 start (frees the terminal)
skipper --sleep         close the running Skipper
skipper --foreground    start and stay attached, showing the log
skipper --list-windows  show which app windows he can see
skipper --demo-sounds   play every sound";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return;
    }
    if args.iter().any(|a| a == "--sleep") {
        return sleep();
    }
    // Typed at a terminal with nothing else asked: start him and hand the terminal back.
    if args.is_empty() && std::io::stdout().is_terminal() {
        return start_detached();
    }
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

    // Only the one that holds the lock takes requests.
    if _instance.is_some()
        && let Some(path) = instance::control_path()
    {
        let proxy = event_loop.create_proxy();
        let listening = instance::listen(&path, move || {
            let _ = proxy.send_event(app::UserEvent::Sleep);
        });
        if let Err(e) = listening {
            log!("`skipper --sleep` won't work: {e}");
        }
    }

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
    watch::media::spawn(move |playing| proxy.send_event(app::UserEvent::Music(playing)).is_ok());

    let proxy = event_loop.create_proxy();
    // The GNOME add-on sees every window; while it's there, X11's partial view is ignored.
    watch::fullscreen::spawn(move |change| {
        watch::shell::present() || proxy.send_event(window_event(change)).is_ok()
    });
    let proxy = event_loop.create_proxy();
    watch::shell::spawn(move |change| proxy.send_event(window_event(change)).is_ok());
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
    let link = connect_brain(&config.brain_url, event_loop.create_proxy());
    let proxy = event_loop.create_proxy();
    let sound = sound::Player::new(
        config.sound_volume,
        config.voice,
        Box::new(move |id, length| {
            let _ = proxy.send_event(app::UserEvent::Voice(id, length));
        }),
    );
    let app = &mut app::App::new(config_path, config, tray, link, sound);
    if let Err(e) = event_loop.run_app(app) {
        log!("event loop error: {e}");
        std::process::exit(1);
    }
    log!("stopped");
}

fn window_event(change: watch::fullscreen::Change) -> app::UserEvent {
    use watch::fullscreen::Change;
    match change {
        Change::Active(window) => app::UserEvent::Active(window),
        Change::Moved => app::UserEvent::ActiveMoved,
        Change::Fullscreen(on) => app::UserEvent::Fullscreen(on),
    }
}

/// Start the link, unless `brain_url` is empty.
fn connect_brain(url: &str, proxy: EventLoopProxy<app::UserEvent>) -> Option<link::Link> {
    let url = url.trim();
    if url.is_empty() {
        log!("no brain_url set; running without a brain");
        return None;
    }
    let local = ["ws://127.", "ws://localhost", "ws://[::1]"];
    if !local.iter().any(|prefix| url.starts_with(prefix)) {
        log!("the brain is not on this machine: the token and messages travel unencrypted");
    }
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    link::Link::start(
        url.to_string(),
        format!("laptop-{}", host.trim()),
        link::token::read,
        link::Timing::default(),
        move |news| proxy.send_event(app::UserEvent::Link(news)).is_ok(),
    )
}

/// `--sleep`: ask the running Skipper to quit.
fn sleep() {
    let Some(path) = instance::control_path() else {
        println!("No XDG_RUNTIME_DIR here, so I can't reach a running Skipper.");
        std::process::exit(1);
    };
    match instance::request_sleep(&path, SLEEP_WAIT) {
        Ok(true) => println!("Skipper is asleep."),
        Ok(false) => println!("Skipper isn't running."),
        Err(e) => {
            println!("Skipper didn't answer: {e}");
            std::process::exit(1);
        }
    }
}

/// Start a copy that outlives this terminal. Its output goes to the log file.
fn start_detached() {
    // The lock is only tested here; the new copy takes it for itself.
    if matches!(instance::claim(&instance::name()), Ok(None)) {
        println!("Skipper is already running.");
        return;
    }
    let started = std::env::current_exe().and_then(|program| {
        Command::new(program)
            .arg("--foreground")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Its own group, so Ctrl+C and closing the terminal don't reach it.
            .process_group(0)
            .spawn()
    });
    match started {
        Ok(_) => println!("Skipper is up. `skipper --sleep` closes him."),
        Err(e) => {
            println!("Couldn't start Skipper: {e}");
            std::process::exit(1);
        }
    }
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
