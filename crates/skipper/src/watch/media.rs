//! Whether anything is playing, as media players say over MPRIS (the same thing the
//! desktop's own play/pause controls use). It can't tell music from video.

use std::time::Duration;

use zbus::blocking::connection::{Builder, Connection};
use zbus::blocking::fdo::DBusProxy;
use zbus::zvariant::OwnedValue;

const EVERY: Duration = Duration::from_secs(2);
const PLAYERS: &str = "org.mpris.MediaPlayer2.";
/// A player that hasn't answered by now is taken to be hung.
const PATIENCE: Duration = Duration::from_secs(5);

/// Calls `changed` when playing starts or stops, until it returns false.
pub fn spawn(changed: impl Fn(bool) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("skipper-media".into())
        .spawn(move || {
            if let Err(e) = watch(&changed) {
                log!("can't watch for music, carrying on without: {e}");
            }
        });
    if let Err(e) = spawned {
        log!("couldn't start the music watcher: {e}");
    }
}

fn watch(changed: &impl Fn(bool) -> bool) -> zbus::Result<()> {
    let bus = connect()?;
    let names = DBusProxy::new(&bus)?;
    let mut was = false;
    let mut told = false;
    loop {
        let players = names.list_names()?;
        let now = players
            .iter()
            .map(|n| n.as_str())
            .filter(|n| n.starts_with(PLAYERS))
            // One that has just quit or won't answer isn't playing.
            .any(|n| match status(&bus, n) {
                Ok(s) => s == "Playing",
                Err(e) => {
                    // A sandboxed player turns away a Skipper started from
                    // inside another sandbox (a snap's terminal, say).
                    if !std::mem::replace(&mut told, true) {
                        log!("{n} won't say what it's playing: {e}");
                    }
                    false
                }
            });
        if now != was {
            was = now;
            if !changed(now) {
                return Ok(());
            }
        }
        std::thread::sleep(EVERY);
    }
}

fn connect() -> zbus::Result<Connection> {
    Builder::session()?.method_timeout(PATIENCE).build()
}

fn status(bus: &Connection, player: &str) -> zbus::Result<String> {
    let reply = bus.call_method(
        Some(player),
        "/org/mpris/MediaPlayer2",
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &("org.mpris.MediaPlayer2.Player", "PlaybackStatus"),
    )?;
    let value: OwnedValue = reply.body().deserialize()?;
    Ok(String::try_from(value)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a session bus: `cargo test -p skipper -- --ignored a_hung_player`.
    #[test]
    #[ignore]
    fn a_hung_player_is_given_up_on() {
        // Holds the name and never answers.
        let hung = Connection::session().unwrap();
        let name = format!("{PLAYERS}skippertest{}", std::process::id());
        hung.request_name(name.as_str()).unwrap();
        let bus = connect().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(status(&bus, &name).is_err()));
        assert_eq!(rx.recv_timeout(PATIENCE * 2), Ok(true));
    }

    /// Needs a session bus: `cargo test -p skipper -- --ignored what_is_playing --nocapture`.
    #[test]
    #[ignore]
    fn what_is_playing() {
        let bus = Connection::session().unwrap();
        for name in DBusProxy::new(&bus).unwrap().list_names().unwrap() {
            if name.as_str().starts_with(PLAYERS) {
                println!("{name}: {:?}", status(&bus, name.as_str()));
            }
        }
    }
}
