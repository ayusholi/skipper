//! Reports which window is active and whether it is fullscreen. Event-driven: the
//! thread sleeps until the X server says a property changed.
//!
//! Under Wayland only X11 (XWayland) windows are visible here.

use std::error::Error;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;

use crate::window::x11::open_display;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Change {
    /// The keyboard moved. None: to nothing X11 can see.
    Active(Option<u32>),
    /// The active window moved or was resized, and has been still for a moment.
    Moved,
    Fullscreen(bool),
}

/// Call `send` on every change, until it returns false.
pub fn spawn(send: impl FnMut(Change) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("skipper-fullscreen".into())
        .spawn(move || {
            if let Err(e) = watch(send) {
                log!("fullscreen watcher stopped: {e}");
            }
        });
    if let Err(e) = spawned {
        log!("couldn't start the fullscreen watcher: {e}");
    }
}

fn watch(mut send: impl FnMut(Change) -> bool) -> Result<(), Box<dyn Error>> {
    let (conn, screen) = open_display(None)?;
    let root = conn.setup().roots[screen].root;
    let atoms = Atoms::new(&conn)?.reply()?;
    listen(&conn, root, EventMask::PROPERTY_CHANGE)?;
    let mut watched: Window = x11rb::NONE;
    let mut fullscreen = false;
    loop {
        let active = property(&conn, root, atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW)
            .first()
            .copied()
            .filter(|&w| w != root)
            .unwrap_or(x11rb::NONE);
        if active != watched {
            if watched != x11rb::NONE {
                listen(&conn, watched, EventMask::NO_EVENT)?;
            }
            // Listen before reading the state, so no change slips between the two.
            if active != x11rb::NONE {
                listen(
                    &conn,
                    active,
                    EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY,
                )?;
            }
            watched = active;
            if !send(Change::Active((active != x11rb::NONE).then_some(active))) {
                return Ok(());
            }
        }
        let now = watched != x11rb::NONE
            && property(&conn, watched, atoms._NET_WM_STATE, AtomEnum::ATOM)
                .contains(&atoms._NET_WM_STATE_FULLSCREEN);
        if now != fullscreen {
            fullscreen = now;
            if !send(Change::Fullscreen(now)) {
                return Ok(());
            }
        }
        conn.flush()?;
        let mut settle = Settle::default();
        loop {
            let event = if settle.waiting() {
                match conn.poll_for_event()? {
                    Some(event) => event,
                    None => {
                        if settle.due(Instant::now()) {
                            settle = Settle::default();
                            if !send(Change::Moved) {
                                return Ok(());
                            }
                        } else {
                            std::thread::sleep(SETTLE_POLL);
                        }
                        continue;
                    }
                }
            } else {
                conn.wait_for_event()?
            };
            match event {
                Event::PropertyNotify(e)
                    if (e.window == root && e.atom == atoms._NET_ACTIVE_WINDOW)
                        || (e.window == watched && e.atom == atoms._NET_WM_STATE) =>
                {
                    break;
                }
                Event::ConfigureNotify(e) if e.window == watched => settle.note(Instant::now()),
                _ => {}
            }
        }
    }
}

/// A drag sends a burst of configure events: one report once they have stopped this long.
const SETTLE: Duration = Duration::from_millis(200);
/// How often a burst is looked at; only while one is under way.
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// Waits for a burst of events to die down.
#[derive(Default)]
struct Settle {
    last: Option<Instant>,
}

impl Settle {
    fn note(&mut self, now: Instant) {
        self.last = Some(now);
    }

    fn waiting(&self) -> bool {
        self.last.is_some()
    }

    /// The burst has been quiet long enough.
    fn due(&self, now: Instant) -> bool {
        self.last
            .is_some_and(|t| now.saturating_duration_since(t) >= SETTLE)
    }
}

fn listen(conn: &RustConnection, window: Window, mask: EventMask) -> Result<(), Box<dyn Error>> {
    let aux = ChangeWindowAttributesAux::new().event_mask(mask);
    // The window may already be gone; that's not our problem.
    let _ = conn.change_window_attributes(window, &aux)?.check();
    Ok(())
}

/// A 32-bit list property; empty if it or the window doesn't exist.
fn property(conn: &RustConnection, window: Window, atom: u32, kind: AtomEnum) -> Vec<u32> {
    conn.get_property(false, window, atom, kind, 0, 1024)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|v| v.collect()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_settles_once_it_has_been_quiet() {
        let t0 = Instant::now();
        let mut s = Settle::default();
        assert!(!s.waiting() && !s.due(t0));
        s.note(t0);
        s.note(t0 + Duration::from_millis(150));
        assert!(s.waiting());
        assert!(!s.due(t0 + Duration::from_millis(300)), "still moving");
        assert!(s.due(t0 + Duration::from_millis(350)));
    }
}
