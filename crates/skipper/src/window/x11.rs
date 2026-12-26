//! Everything that talks to the X server directly. The rest of the app stays OS-free.
//!
//! winit owns the windows; we open a second, pure-Rust connection (x11rb) to set
//! EWMH hints, read work areas, and push premultiplied ARGB pixels with PutImage.

use std::cell::RefCell;
use std::error::Error;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};

use tiny_skia::Pixmap;
use x11rb::CURRENT_TIME;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ConnectError;
use x11rb::properties::WmHints;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ClipOrdering, ConnectionExt as _, CreateGCAux, EventMask,
    Gcontext, ImageFormat, KeyButMask, PropMode, Rectangle, Window,
};
use x11rb::reexports::x11rb_protocol::parse_display::parse_display;
use x11rb::reexports::x11rb_protocol::xauth::get_auth;
use x11rb::rust_connection::{DefaultStream, RustConnection};
use x11rb::wrapper::ConnectionExt as _;

use crate::window::geometry::Rect;

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_CURRENT_DESKTOP,
        _NET_WM_STATE,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_STICKY,
        _NET_WM_DESKTOP,
        _NET_WM_USER_TIME,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_CLOSE_WINDOW,
        _NET_FRAME_EXTENTS,
        _GTK_FRAME_EXTENTS,
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
    }
}

/// Open the display called `name`, or the one in `DISPLAY`.
///
/// x11rb knows only the socket file in `/tmp`, which another X server can replace or leave
/// dead. Asking the abstract socket first, as winit's Xlib does, reaches the same server.
pub fn open_display(
    name: Option<&str>,
) -> std::result::Result<(RustConnection, usize), ConnectError> {
    let display = parse_display(name)?;
    let local = display.host.is_empty() && display.protocol.is_none();
    let Some(stream) = local.then(|| abstract_socket(display.display)).flatten() else {
        return RustConnection::connect(name);
    };
    let (stream, (family, address)) = DefaultStream::from_unix_stream(stream)?;
    // Without a readable cookie, try without one: the server says no if it needs it.
    let (auth_name, auth_data) = get_auth(family, &address, display.display)
        .ok()
        .flatten()
        .unwrap_or_default();
    let screen = display.screen.into();
    let conn =
        RustConnection::connect_to_stream_with_auth_info(stream, screen, auth_name, auth_data)?;
    Ok((conn, screen))
}

fn abstract_socket(display: u16) -> Option<UnixStream> {
    let name = SocketAddr::from_abstract_name(format!("/tmp/.X11-unix/X{display}")).ok()?;
    UnixStream::connect_addr(&name).ok()
}

pub struct X11 {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
    /// One graphics context per window depth, shared by every Presenter. A GC isn't
    /// tied to the window it was created on, so it outlives closed bubbles and menus.
    gcs: RefCell<Vec<(u8, Gcontext)>>,
}

impl X11 {
    pub fn connect() -> Result<X11> {
        let (conn, screen_num) = open_display(None)?;
        let root = conn.setup().roots[screen_num].root;
        let atoms = Atoms::new(&conn)?.reply()?;
        Ok(X11 {
            conn,
            root,
            atoms,
            gcs: RefCell::new(Vec::new()),
        })
    }

    /// Bounds of the primary RandR output in root coordinates (physical px).
    pub fn primary_output(&self) -> Option<Rect> {
        let output = self
            .conn
            .randr_get_output_primary(self.root)
            .ok()?
            .reply()
            .ok()?
            .output;
        let crtc = self
            .conn
            .randr_get_output_info(output, CURRENT_TIME)
            .ok()?
            .reply()
            .ok()?
            .crtc;
        let c = self
            .conn
            .randr_get_crtc_info(crtc, CURRENT_TIME)
            .ok()?
            .reply()
            .ok()?;
        (c.width > 0).then(|| Rect::new(c.x.into(), c.y.into(), c.width.into(), c.height.into()))
    }

    /// The primary monitor, or the first active one when none is marked primary
    /// (common on plain X11 without `xrandr --primary`).
    pub fn primary_or_first(&self) -> Option<Rect> {
        self.primary_output()
            .or_else(|| self.monitors().into_iter().next())
    }

    /// How wide the whole X11 screen is, in physical px.
    pub fn width(&self) -> Option<i32> {
        let size = self.conn.get_geometry(self.root).ok()?.reply().ok()?;
        Some(size.width.into())
    }

    /// Every active monitor (CRTC with a mode), in root coordinates.
    pub fn monitors(&self) -> Vec<Rect> {
        let Some(res) = self
            .conn
            .randr_get_screen_resources_current(self.root)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return Vec::new();
        };
        res.crtcs
            .iter()
            .filter_map(|&crtc| {
                let c = self
                    .conn
                    .randr_get_crtc_info(crtc, res.config_timestamp)
                    .ok()?
                    .reply()
                    .ok()?;
                (c.width > 0)
                    .then(|| Rect::new(c.x.into(), c.y.into(), c.width.into(), c.height.into()))
            })
            .collect()
    }

    /// Per-monitor work areas (excluding top bar / dock) for the current desktop.
    /// Empty if the WM doesn't publish `_GTK_WORKAREAS_D<n>`.
    pub fn work_areas(&self) -> Vec<Rect> {
        let desktop = self
            .cardinals(self.atoms._NET_CURRENT_DESKTOP)
            .and_then(|v| v.first().copied())
            .unwrap_or(0);
        let Some(atom) = self.intern(&format!("_GTK_WORKAREAS_D{desktop}")) else {
            return Vec::new();
        };
        self.cardinals(atom)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|q| Rect::new(q[0] as i32, q[1] as i32, q[2] as i32, q[3] as i32))
            .collect()
    }

    /// Keep the window out of the dock/Alt-Tab, above others, on every workspace.
    /// Unless `typing`, also tell the WM it must never be given the keyboard.
    /// Must be called while the window is still unmapped (the WM reads these on map).
    pub fn apply_companion_hints(&self, win: Window, typing: bool) -> Result<()> {
        let a = &self.atoms;
        let state = [
            a._NET_WM_STATE_SKIP_TASKBAR,
            a._NET_WM_STATE_SKIP_PAGER,
            a._NET_WM_STATE_ABOVE,
            a._NET_WM_STATE_STICKY,
        ];
        self.conn.change_property32(
            PropMode::REPLACE,
            win,
            a._NET_WM_STATE,
            AtomEnum::ATOM,
            &state,
        )?;
        self.conn.change_property32(
            PropMode::REPLACE,
            win,
            a._NET_WM_DESKTOP,
            AtomEnum::CARDINAL,
            &[0xFFFF_FFFF],
        )?;
        if !typing {
            // Zero asks the WM not to focus the window when it's mapped, and the
            // input hint not to focus it later either, clicks included.
            self.conn.change_property32(
                PropMode::REPLACE,
                win,
                a._NET_WM_USER_TIME,
                AtomEnum::CARDINAL,
                &[0],
            )?;
            let mut hints = WmHints::new();
            hints.input = Some(false);
            hints.set(&self.conn, win)?;
        }
        self.conn.flush()?;
        Ok(())
    }

    /// Let clicks outside `rects` (window px) fall through to whatever is below.
    /// An empty list would make the window unclickable, so it's ignored.
    pub fn set_input_shape(&self, win: Window, rects: &[Rect]) {
        if rects.is_empty() {
            return;
        }
        let rects: Vec<_> = rects
            .iter()
            .map(|r| Rectangle {
                x: r.x.clamp(0, i16::MAX as i32) as i16,
                y: r.y.clamp(0, i16::MAX as i32) as i16,
                width: r.w.clamp(0, u16::MAX as i32) as u16,
                height: r.h.clamp(0, u16::MAX as i32) as u16,
            })
            .collect();
        self.shape_input(win, &rects);
    }

    /// Let every click fall through.
    pub fn click_through(&self, win: Window) {
        self.shape_input(win, &[]);
    }

    fn shape_input(&self, win: Window, rects: &[Rectangle]) {
        let sent = || -> Result<()> {
            self.conn
                .shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, win, 0, 0, rects)?
                .check()?;
            Ok(())
        };
        if let Err(e) = sent() {
            log!("couldn't set the input shape: {e}");
        }
    }

    /// The X11 window with the keyboard. None for a native Wayland one.
    pub fn active_window(&self) -> Option<Window> {
        self.conn
            .get_property(
                false,
                self.root,
                self.atoms._NET_ACTIVE_WINDOW,
                AtomEnum::WINDOW,
                0,
                1,
            )
            .ok()?
            .reply()
            .ok()?
            .value32()?
            .next()
            .filter(|&w| w != x11rb::NONE)
    }

    /// Every window the WM manages. None if the list can't be read.
    pub fn client_list(&self) -> Option<Vec<Window>> {
        let reply = self
            .conn
            .get_property(
                false,
                self.root,
                self.atoms._NET_CLIENT_LIST,
                AtomEnum::WINDOW,
                0,
                4096,
            )
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32().map(Iterator::collect).unwrap_or_default())
    }

    /// The class part of WM_CLASS.
    pub fn class_of(&self, win: Window) -> Option<String> {
        let reply = self
            .conn
            .get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
            .ok()?
            .reply()
            .ok()?;
        let class = reply.value.split(|&b| b == 0).nth(1)?;
        Some(String::from_utf8_lossy(class).into_owned())
    }

    /// The window as it looks on screen, title bar included, shadows excluded.
    pub fn frame_rect(&self, win: Window) -> Option<Rect> {
        let size = self.conn.get_geometry(win).ok()?.reply().ok()?;
        let origin = self
            .conn
            .translate_coordinates(win, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let mut r = Rect::new(
            origin.dst_x.into(),
            origin.dst_y.into(),
            size.width.into(),
            size.height.into(),
        );
        // Left, right, top, bottom: a frame adds to the window, a shadow is inside it.
        for (atom, sign) in [
            (self.atoms._NET_FRAME_EXTENTS, 1),
            (self.atoms._GTK_FRAME_EXTENTS, -1),
        ] {
            let e: Vec<i32> = self
                .numbers(win, atom)
                .iter()
                .map(|&v| sign * v as i32)
                .collect();
            if let [left, right, top, bottom] = e[..] {
                r = Rect::new(
                    r.x - left,
                    r.y - top,
                    r.w + left + right,
                    r.h + top + bottom,
                );
            }
        }
        Some(r)
    }

    /// Whether `win` can be asked to close. Without this the WM would answer a close
    /// request by cutting the program off, which is as good as killing it.
    pub fn takes_close_requests(&self, win: Window) -> bool {
        self.numbers_of(win, self.atoms.WM_PROTOCOLS, AtomEnum::ATOM)
            .contains(&self.atoms.WM_DELETE_WINDOW)
    }

    /// Politely ask for `win` to be closed, exactly as its close button would.
    pub fn request_close(&self, win: Window) {
        if !self.takes_close_requests(win) {
            log!("not closing a window that can't be asked politely");
            return;
        }
        // Timestamp, then source 2 ("a pager": the user's doing).
        self.ask_wm(
            win,
            self.atoms._NET_CLOSE_WINDOW,
            [CURRENT_TIME, 2, 0, 0, 0],
        );
    }

    fn numbers(&self, win: Window, atom: u32) -> Vec<u32> {
        self.numbers_of(win, atom, AtomEnum::CARDINAL)
    }

    fn numbers_of(&self, win: Window, atom: u32, kind: AtomEnum) -> Vec<u32> {
        self.conn
            .get_property(false, win, atom, kind, 0, 64)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect()))
            .unwrap_or_default()
    }

    /// Ask the WM to give `win` the keyboard.
    pub fn activate(&self, win: Window) {
        // Source 2 ("a pager") says this is the user's doing.
        self.ask_wm(
            win,
            self.atoms._NET_ACTIVE_WINDOW,
            [2, CURRENT_TIME, 0, 0, 0],
        );
    }

    /// An EWMH request: a client message sent to the root window.
    fn ask_wm(&self, win: Window, message: u32, data: [u32; 5]) {
        let event = ClientMessageEvent::new(32, win, message, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let sent = self
            .conn
            .send_event(false, self.root, mask, event)
            .map(drop)
            .and_then(|()| self.conn.flush());
        if let Err(e) = sent {
            log!("couldn't send a request to the window manager: {e}");
        }
    }

    /// Pointer position in root coordinates, and whether the left button is down.
    pub fn pointer(&self) -> Option<((i32, i32), bool)> {
        let p = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        let held = u16::from(p.mask) & u16::from(KeyButMask::BUTTON1) != 0;
        Some(((p.root_x.into(), p.root_y.into()), held))
    }

    /// Bit depth of a window's visual (32 means per-pixel alpha is available).
    pub fn depth(&self, win: Window) -> Result<u8> {
        Ok(self.conn.get_geometry(win)?.reply()?.depth)
    }

    /// The shared GC for drawables of `depth`, created (on `win`) the first time.
    fn gc_for(&self, depth: u8, win: Window) -> Result<Gcontext> {
        let mut gcs = self.gcs.borrow_mut();
        if let Some(&(_, gc)) = gcs.iter().find(|(d, _)| *d == depth) {
            return Ok(gc);
        }
        let gc = self.conn.generate_id()?;
        self.conn
            .create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0))?;
        gcs.push((depth, gc));
        Ok(gc)
    }

    fn intern(&self, name: &str) -> Option<u32> {
        Some(
            self.conn
                .intern_atom(true, name.as_bytes())
                .ok()?
                .reply()
                .ok()?
                .atom,
        )
        .filter(|&a| a != 0)
    }

    fn cardinals(&self, atom: u32) -> Option<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, self.root, atom, AtomEnum::CARDINAL, 0, 4096)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32()?.collect())
    }
}

/// Pushes tiny-skia pixmaps onto one depth-32 window.
pub struct Presenter {
    win: Window,
    gc: Gcontext,
    depth: u8,
    scratch: Vec<u8>,
}

impl Presenter {
    pub fn new(x: &X11, win: Window) -> Result<Presenter> {
        let depth = x.depth(win)?;
        Ok(Presenter {
            win,
            gc: x.gc_for(depth, win)?,
            depth,
            scratch: Vec::new(),
        })
    }

    pub fn depth(&self) -> u8 {
        self.depth
    }

    pub fn present(&mut self, x: &X11, pm: &Pixmap) -> Result<()> {
        // tiny-skia: premultiplied RGBA bytes. X (little-endian ARGB32): B,G,R,A bytes.
        self.scratch.clear();
        self.scratch.extend_from_slice(pm.data());
        for px in self.scratch.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }

        let w = pm.width() as usize;
        let row_bytes = w * 4;
        // Leave room for the request header; split by whole rows.
        let max_rows = ((x.conn.maximum_request_bytes() - 64) / row_bytes).max(1);
        for (i, chunk) in self.scratch.chunks(row_bytes * max_rows).enumerate() {
            let rows = chunk.len() / row_bytes;
            x.conn.put_image(
                ImageFormat::Z_PIXMAP,
                self.win,
                self.gc,
                w as u16,
                rows as u16,
                0,
                (i * max_rows) as i16,
                0,
                self.depth,
                chunk,
            )?;
        }
        x.conn.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Needs a running X server: `cargo test live_x11 -- --ignored`
    #[test]
    #[ignore]
    fn live_x11_monitors() {
        let x = X11::connect().unwrap();
        let monitors = x.monitors();
        eprintln!("monitors: {monitors:?}, primary: {:?}", x.primary_output());
        assert!(!monitors.is_empty());
        let primary = x.primary_or_first().unwrap();
        assert!(monitors.contains(&primary));
    }

    /// Every bubble/menu window gets a Presenter; they must not each leak a GC.
    #[test]
    #[ignore]
    fn live_x11_presenters_share_one_gc() {
        use x11rb::protocol::xproto::{CreateWindowAux, WindowClass};
        let x = X11::connect().unwrap();
        let make = || {
            let w = x.conn.generate_id().unwrap();
            let aux = CreateWindowAux::new();
            x.conn
                .create_window(
                    0,
                    w,
                    x.root,
                    0,
                    0,
                    10,
                    10,
                    0,
                    WindowClass::INPUT_OUTPUT,
                    0,
                    &aux,
                )
                .unwrap()
                .check()
                .unwrap();
            w
        };
        let (a, b) = (
            Presenter::new(&x, make()).unwrap(),
            Presenter::new(&x, make()).unwrap(),
        );
        assert_eq!(a.gc, b.gc);
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::net::UnixListener;

    use super::*;

    /// A test desktop can leave a dead socket file, or none, where the real one was.
    #[test]
    fn a_display_is_reached_without_its_socket_file() {
        let display = 40_000 + std::process::id() % 20_000;
        let name = SocketAddr::from_abstract_name(format!("/tmp/.X11-unix/X{display}")).unwrap();
        let server = UnixListener::bind_addr(&name).unwrap();
        // Turns every client away, which is enough to show it was asked.
        let turned_away = std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            // Refused, 4 letters of reason, version 11.0, 1 word to follow.
            let [major, words] = [11u16, 1].map(u16::to_ne_bytes);
            let reply = [&[0, 4], &major[..], &[0, 0], &words, b"busy"].concat();
            client.write_all(&reply).unwrap();
            client
        });
        let answer = open_display(Some(&format!(":{display}")));
        assert!(
            matches!(answer, Err(ConnectError::SetupFailed(_))),
            "{:?}",
            answer.err()
        );
        turned_away.join().unwrap();
    }
}
