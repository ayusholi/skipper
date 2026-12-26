//! How long since the last key press or mouse movement.
//!
//! The X11 ScreenSaver extension answers on an Xorg session. XWayland doesn't have
//! it, so on Wayland GNOME's idle monitor is asked over the session bus.

use std::process::Command;
use std::time::Duration;

use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::screensaver::{self, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

use crate::window::x11::open_display;

/// Call `send` with the idle time every `every`, until it returns false.
pub fn spawn(every: Duration, mut send: impl FnMut(Duration) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("skipper-idle".into())
        .spawn(move || {
            let x11 = X11Idle::open();
            let read = || match &x11 {
                Some(x) => x.read(),
                None => gnome_idle(),
            };
            log!(
                "idle time from {}",
                if x11.is_some() {
                    "the X11 ScreenSaver extension"
                } else {
                    "GNOME (no X11 ScreenSaver extension here)"
                }
            );
            let mut warned = false;
            loop {
                std::thread::sleep(every);
                match read() {
                    Some(idle) => {
                        if !send(idle) {
                            return;
                        }
                    }
                    None if !warned => {
                        log!("can't read the idle time; no break nudges until it works");
                        warned = true;
                    }
                    None => {}
                }
            }
        });
    if let Err(e) = spawned {
        log!("couldn't start the idle watcher: {e}");
    }
}

struct X11Idle {
    conn: RustConnection,
    root: u32,
}

impl X11Idle {
    /// None when the server doesn't have the extension.
    fn open() -> Option<X11Idle> {
        let (conn, screen) = open_display(None).ok()?;
        conn.extension_information(screensaver::X11_EXTENSION_NAME)
            .ok()??;
        let root = conn.setup().roots.get(screen)?.root;
        Some(X11Idle { conn, root })
    }

    fn read(&self) -> Option<Duration> {
        let info = self
            .conn
            .screensaver_query_info(self.root)
            .ok()?
            .reply()
            .ok()?;
        Some(Duration::from_millis(info.ms_since_user_input.into()))
    }
}

/// Mutter's idle monitor, through `gdbus` (part of GLib, always there on GNOME).
fn gnome_idle() -> Option<Duration> {
    let out = Command::new("gdbus")
        .args(["call", "--session", "--timeout", "5"])
        .args(["--dest", "org.gnome.Mutter.IdleMonitor"])
        .args(["--object-path", "/org/gnome/Mutter/IdleMonitor/Core"])
        .args(["--method", "org.gnome.Mutter.IdleMonitor.GetIdletime"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| parse_reply(&String::from_utf8_lossy(&out.stdout)))?
}

/// Parse `gdbus`'s reply, e.g. `(uint64 1234,)`.
fn parse_reply(reply: &str) -> Option<Duration> {
    let number = reply.trim().strip_prefix("(uint64 ")?.strip_suffix(",)")?;
    number.parse().ok().map(Duration::from_millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a desktop session: `cargo test live_idle -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_idle() {
        let idle = X11Idle::open().and_then(|x| x.read()).or_else(gnome_idle);
        eprintln!("idle for {idle:?}");
        assert!(idle.is_some());
    }

    #[test]
    fn reads_gnomes_reply() {
        assert_eq!(
            parse_reply("(uint64 1234,)\n"),
            Some(Duration::from_millis(1234))
        );
        assert_eq!(parse_reply("(uint64 0,)"), Some(Duration::ZERO));
        for junk in ["", "()", "Error: no such name", "(uint64 ,)"] {
            assert_eq!(parse_reply(junk), None, "{junk:?}");
        }
    }
}
