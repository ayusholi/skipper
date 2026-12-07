//! Everything that talks to the X server directly. The rest of the app stays OS-free.
//!
//! winit owns the windows; we open a second, pure-Rust connection (x11rb) to set
//! EWMH hints, read work areas, and push premultiplied ARGB pixels with PutImage.

use std::error::Error;

use tiny_skia::Pixmap;
use x11rb::CURRENT_TIME;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateGCAux, Gcontext, ImageFormat, PropMode, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::geometry::Rect;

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
    }
}

pub struct X11 {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}

impl X11 {
    pub fn connect() -> Result<X11> {
        let (conn, screen_num) = RustConnection::connect(None)?;
        let root = conn.setup().roots[screen_num].root;
        let atoms = Atoms::new(&conn)?.reply()?;
        Ok(X11 { conn, root, atoms })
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
    /// Must be called while the window is still unmapped (the WM reads these on map).
    pub fn apply_companion_hints(&self, win: Window) -> Result<()> {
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
        self.conn.flush()?;
        Ok(())
    }

    /// Bit depth of a window's visual (32 means per-pixel alpha is available).
    pub fn depth(&self, win: Window) -> Result<u8> {
        Ok(self.conn.get_geometry(win)?.reply()?.depth)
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
        let gc = x.conn.generate_id()?;
        x.conn
            .create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0))?;
        Ok(Presenter {
            win,
            gc,
            depth: x.depth(win)?,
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
