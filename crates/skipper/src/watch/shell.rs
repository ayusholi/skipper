//! The windows as GNOME itself sees them, Wayland ones included, from Skipper's own
//! GNOME add-on (`gnome-extension/`). Without it, or on a locked screen, there is
//! nothing here and the X11 view stands in.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;
use zbus::blocking::connection::{Builder, Connection};
use zbus::blocking::{MessageIterator, fdo::DBusProxy};
use zbus::{MatchRule, message};

use super::fullscreen::Change;
use crate::window::geometry::Rect;

const NAME: &str = "io.github.skipper.Shell";
const PATH: &str = "/io/github/skipper/Shell";
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Desktop {
    /// The whole screen area, in the units of the frames below.
    stage: [i32; 2],
    pub front: Option<u32>,
    pub windows: Vec<Win>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Win {
    pub id: u32,
    pub pid: i32,
    pub class: String,
    pub name: String,
    frame: [i32; 4],
    pub fullscreen: bool,
    #[serde(default)]
    pub minimized: bool,
    pub closable: bool,
}

impl Win {
    pub fn is_skipper(&self) -> bool {
        self.class.eq_ignore_ascii_case("skipper")
    }
}

impl Desktop {
    pub fn window(&self, id: u32) -> Option<&Win> {
        self.windows.iter().find(|w| w.id == id)
    }

    pub fn front(&self) -> Option<&Win> {
        self.window(self.front?)
    }

    /// A window's frame in X11 px, where the X11 screen is `width` across.
    pub fn frame(&self, win: &Win, width: i32) -> Option<Rect> {
        let scale = f64::from(width) / f64::from(self.stage[0]);
        let [x, y, w, h] = win.frame.map(|v| (f64::from(v) * scale).round() as i32);
        (scale.is_finite() && w > 0 && h > 0).then(|| Rect::new(x, y, w, h))
    }
}

static DESKTOP: Mutex<Option<Desktop>> = Mutex::new(None);
static SEEN: AtomicBool = AtomicBool::new(false);

/// The latest view. None: no add-on, or the screen is locked.
pub fn current() -> Option<Desktop> {
    DESKTOP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn present() -> bool {
    DESKTOP.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// The add-on was here and has gone: the screen is locked.
pub fn locked() -> bool {
    SEEN.load(Ordering::Relaxed) && !present()
}

/// Bring a window to the front.
pub fn activate(id: u32) {
    ask("Activate", id);
}

/// Ask a window to close, as its close button would.
pub fn close(id: u32) {
    ask("Close", id);
}

/// On a thread of its own: the robot doesn't wait for the desktop.
fn ask(method: &'static str, id: u32) {
    std::thread::spawn(move || {
        let asked = connect().and_then(|bus| call(&bus, method, &(id,)));
        if let Err(e) = asked {
            log!("the GNOME add-on didn't take {method}: {e}");
        }
    });
}

fn connect() -> zbus::Result<Connection> {
    Builder::session()?.method_timeout(PATIENCE).build()
}

fn call<B: serde::Serialize + zbus::zvariant::DynamicType>(
    bus: &Connection,
    method: &str,
    body: &B,
) -> zbus::Result<message::Message> {
    bus.call_method(Some(NAME), PATH, Some(NAME), method, body)
}

/// Keep [`current`] up to date and call `send` on every change, until it returns false.
pub fn spawn(send: impl FnMut(Change) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("skipper-shell".into())
        .spawn(move || {
            if let Err(e) = watch(send) {
                log!("GNOME add-on watcher stopped: {e}");
            }
            *DESKTOP.lock().unwrap_or_else(|e| e.into_inner()) = None;
        });
    if let Err(e) = spawned {
        log!("couldn't start the GNOME add-on watcher: {e}");
    }
}

fn watch(mut send: impl FnMut(Change) -> bool) -> zbus::Result<()> {
    let bus = connect()?;
    // Listen before asking, so nothing slips between the two.
    let names = DBusProxy::new(&bus)?;
    let signal = || MatchRule::builder().msg_type(message::Type::Signal);
    names.add_match_rule(signal().path(PATH)?.interface(NAME)?.build())?;
    names.add_match_rule(
        signal()
            .sender("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .add_arg(NAME)?
            .build(),
    )?;
    let messages = MessageIterator::from(&bus);
    if !update(ask_state(&bus), &mut send) {
        return Ok(());
    }
    for message in messages {
        let message = message?;
        let header = message.header();
        let member = header.member().map(|m| m.as_str());
        let new = match member {
            Some("Changed") => message.body().deserialize::<String>().ok().and_then(read),
            Some("NameOwnerChanged") => {
                match message.body().deserialize::<(String, String, String)>() {
                    Ok((name, _, owner)) if name == NAME => {
                        if owner.is_empty() {
                            None
                        } else {
                            ask_state(&bus)
                        }
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        if !update(new, &mut send) {
            return Ok(());
        }
    }
    Ok(())
}

fn ask_state(bus: &Connection) -> Option<Desktop> {
    // An error only means the add-on isn't there.
    let reply = call(bus, "State", &()).ok()?;
    read(reply.body().deserialize::<String>().ok()?)
}

fn read(json: String) -> Option<Desktop> {
    serde_json::from_str(&json)
        .inspect_err(|e| log!("can't read the GNOME add-on's report: {e}"))
        .ok()
}

/// Store the new view and pass on what is different about it.
fn update(new: Option<Desktop>, send: &mut impl FnMut(Change) -> bool) -> bool {
    if new.is_some() && !SEEN.swap(true, Ordering::Relaxed) {
        log!("the GNOME add-on is here: all windows are visible");
    }
    let old = {
        let mut kept = DESKTOP.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *kept, new.clone())
    };
    changes(old.as_ref(), new.as_ref()).into_iter().all(send)
}

fn changes(old: Option<&Desktop>, new: Option<&Desktop>) -> Vec<Change> {
    let front = |d: Option<&Desktop>| d.and_then(Desktop::front).cloned();
    let (was, is) = (front(old), front(new));
    let id = |w: &Option<Win>| w.as_ref().map(|w| w.id);
    let full = |w: &Option<Win>| w.as_ref().is_some_and(|w| w.fullscreen);
    let mut out = Vec::new();
    if id(&was) != id(&is) || old.is_some() != new.is_some() {
        out.push(Change::Active(id(&is)));
    } else if was.as_ref().map(|w| w.frame) != is.as_ref().map(|w| w.frame) {
        out.push(Change::Moved);
    }
    if full(&was) != full(&is) {
        out.push(Change::Fullscreen(full(&is)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the add-on wrote it.
    const JSON: &str = r#"{"stage":[1536,864],"front":7,"windows":[{"id":7,"pid":1,
        "class":"org.gnome.Calculator","name":"Calculator","frame":[460,68,360,616],
        "fullscreen":false,"minimized":false,"closable":true}]}"#;

    fn desktop() -> Desktop {
        read(JSON.into()).unwrap()
    }

    #[test]
    fn frames_come_out_in_x11_pixels() {
        let d = desktop();
        let frame = d.frame(d.front().unwrap(), 3072);
        assert_eq!(frame, Some(Rect::new(920, 136, 720, 1232)));
        let broken = Desktop {
            stage: [0, 0],
            ..d.clone()
        };
        assert_eq!(broken.frame(d.front().unwrap(), 3072), None);
        assert_eq!(read("{}".into()), None);
    }

    #[test]
    fn only_what_changed_is_passed_on() {
        use Change::*;
        let a = desktop();
        assert!(matches!(changes(None, Some(&a))[..], [Active(Some(7))]));
        assert!(changes(Some(&a), Some(&a)).is_empty());
        let mut b = a.clone();
        b.windows[0].frame[0] += 5;
        assert!(matches!(changes(Some(&a), Some(&b))[..], [Moved]));
        b.windows[0].fullscreen = true;
        assert!(matches!(
            changes(Some(&a), Some(&b))[..],
            [Moved, Fullscreen(true)]
        ));
        assert!(matches!(
            changes(Some(&b), None)[..],
            [Active(None), Fullscreen(false)]
        ));
    }
}
