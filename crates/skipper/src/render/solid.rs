//! A small painter for shapes with depth: triangles, one lamp, and the shadows it throws.
//! On the processor, no graphics card. Knows nothing of Skipper himself.
//!
//! Points are x to the right, y down and z toward the viewer, in logical px.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use tiny_skia::Pixmap;

pub type P2 = (f32, f32);
pub type V3 = [f32; 3];

/// How far the eye is from the middle of the picture, and where that middle is.
const EYE: f32 = 420.0;
const MIDDLE: P2 = (60.0, 60.0);
/// Samples across one pixel, each way.
const FINE: usize = 2;
/// Cleats round one track, how much of each is raised, and the one that isn't there.
pub const CLEATS: usize = 19;
const RAISED: f32 = 0.36;
const MISSING_CLEAT: usize = 5;

/// How far a shadow falls, logical px across the picture.
const REACH: f32 = 20.0;

/// Which way the lamp is: up, to the left and in front.
fn lamp() -> V3 {
    norm([-0.45, -0.75, 0.65])
}

pub fn norm(v: V3) -> V3 {
    let l = dot(v, v).sqrt().max(1e-6);
    v.map(|c| c / l)
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `(x, y)` turned by `deg`: clockwise on screen when y is down.
pub fn turned((x, y): P2, deg: f32) -> P2 {
    let (s, c) = deg.to_radians().sin_cos();
    (x * c - y * s, x * s + y * c)
}

/// Where a point in the scene shows on the picture (z is kept, for what hides what).
pub fn project(p: V3) -> V3 {
    let k = EYE / (EYE - p[2]);
    [
        (p[0] - MIDDLE.0) * k + MIDDLE.0,
        (p[1] - MIDDLE.1) * k + MIDDLE.1,
        p[2],
    ]
}

/// Where a stiff (or evenly squashed) part of the scene is: its origin and its three axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    origin: V3,
    axes: [V3; 3],
}

impl Place {
    /// The place that does what `f` does, for an `f` that keeps straight lines straight.
    pub fn of(f: impl Fn(V3) -> V3) -> Place {
        let origin = f([0.0; 3]);
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        Place {
            origin,
            axes: axes.map(|a| sub(f(a), origin)),
        }
    }

    pub fn at(&self, p: V3) -> V3 {
        add(self.origin, self.dir(p))
    }

    fn dir(&self, v: V3) -> V3 {
        let [x, y, z] = self.axes;
        [0, 1, 2].map(|i| x[i] * v[0] + y[i] * v[1] + z[i] * v[2])
    }

    /// Something one long (0 to 1 along y) and one thick, laid from `a` to `b`, `r` thick.
    pub fn between(a: V3, b: V3, r: f32) -> Place {
        let along = sub(b, a);
        let d = norm(along);
        let aside = if d[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = norm(cross(d, aside));
        let v = cross(d, u);
        Place {
            origin: a,
            axes: [u.map(|c| c * r), along, v.map(|c| c * r)],
        }
    }

    /// A ball one thick, put at `c`, `r` thick.
    pub fn ball(c: V3, r: f32) -> Place {
        Place {
            origin: c,
            axes: [[r, 0.0, 0.0], [0.0, r, 0.0], [0.0, 0.0, r]],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Vert {
    pub p: V3,
    n: V3,
    /// Where on its [`Paint`] this is; on a track, cleats along the loop.
    pub uv: P2,
}

/// What a surface is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mat {
    /// Reads the painted side with this number.
    Painted(usize),
    /// The same, lit from behind: no shade, only a gleam.
    Glass(usize),
    Flat([f32; 3]),
    /// The glass of a lamp, and how brightly it's lit, 0 to 1.
    Lamp([f32; 3], f32),
    /// Cleats, and what is between them.
    Track([[f32; 3]; 2]),
}

pub struct Mesh {
    pub verts: Vec<Vert>,
    tris: Vec<[u32; 3]>,
    pub mat: Mat,
}

impl Mesh {
    fn new(mat: Mat) -> Mesh {
        Mesh {
            verts: vec![],
            tris: vec![],
            mat,
        }
    }

    /// Joins up rows of `n + 1` points, each row closed on itself.
    fn join_rows(&mut self, n: usize) {
        let w = n as u32 + 1;
        for row in 1..self.verts.len() as u32 / w {
            for i in 0..n as u32 {
                let a = (row - 1) * w + i;
                self.tris.push([a, a + 1, a + w]);
                self.tris.push([a + 1, a + w + 1, a + w]);
            }
        }
    }

    /// Closes the row of `n + 1` points that starts at `from` with a flat lid.
    fn lid(&mut self, from: usize, n: usize, middle: Vert) {
        let at = self.verts.len() as u32;
        self.verts.push(middle);
        for i in from as u32..(from + n) as u32 {
            self.tris.push([at, i, i + 1]);
        }
    }
}

/// Fewer, bigger meshes: those of one material become one.
pub fn merged(meshes: Vec<Mesh>) -> Vec<Mesh> {
    let mut out: Vec<Mesh> = vec![];
    for m in meshes {
        match out.iter_mut().find(|o| o.mat == m.mat) {
            Some(o) => {
                let from = o.verts.len() as u32;
                o.verts.extend(m.verts);
                o.tris.extend(m.tris.iter().map(|t| t.map(|i| i + from)));
            }
            None => out.push(m),
        }
    }
    out
}

/// A box with round corners, as points; `k` steps to each corner.
pub fn round_box(x: f32, y: f32, w: f32, h: f32, r: f32, k: usize) -> Vec<P2> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let corners = [
        (x + w - r, y + h - r),
        (x + r, y + h - r),
        (x + r, y + r),
        (x + w - r, y + r),
    ];
    let mut round = vec![];
    for (i, (cx, cy)) in corners.into_iter().enumerate() {
        for j in 0..=k {
            let a = (i as f32 + j as f32 / k as f32) * FRAC_PI_2;
            round.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    // Extra points along the straights keep the shading even.
    let mut out = vec![];
    for (i, a) in round.iter().enumerate() {
        let b = round[(i + 1) % round.len()];
        let long = (b.0 - a.0).hypot(b.1 - a.1);
        let n = (long / 14.0).ceil() as usize;
        for j in (0..n).filter(|_| long > 1e-4) {
            let t = j as f32 / n as f32;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    out
}

/// Points along a curve, without its last.
pub fn curve(a: P2, b: P2, c: P2, d: P2, n: usize) -> impl Iterator<Item = P2> {
    (0..n).map(move |i| {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let f = |a: f32, b: f32, c: f32, d: f32| {
            u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
        };
        (f(a.0, b.0, c.0, d.0), f(a.1, b.1, c.1, d.1))
    })
}

/// Which way is out, at each point of an outline round `c`.
fn outward(o: &[P2], c: P2) -> Vec<P2> {
    let edge = |a: P2, b: P2| {
        let (x, y) = (b.0 - a.0, b.1 - a.1);
        let l = x.hypot(y).max(1e-6);
        (y / l, -x / l)
    };
    let n = o.len();
    (0..n)
        .map(|i| {
            let (e1, e2) = (edge(o[(i + n - 1) % n], o[i]), edge(o[i], o[(i + 1) % n]));
            let (x, y) = (e1.0 + e2.0, e1.1 + e2.1);
            let l = x.hypot(y).max(1e-6);
            let out = x * (o[i].0 - c.0) + y * (o[i].1 - c.1) >= 0.0;
            let l = if out { l } else { -l };
            (x / l, y / l)
        })
        .collect()
}

/// Where a line from `c` toward `through` crosses the outline, furthest out.
fn reach(o: &[P2], c: P2, through: P2) -> P2 {
    let (dx, dy) = (through.0 - c.0, through.1 - c.1);
    let mut best = 0.0_f32;
    for (i, p) in o.iter().enumerate() {
        let q = o[(i + 1) % o.len()];
        let (ex, ey) = (q.0 - p.0, q.1 - p.1);
        let det = dx * ey - dy * ex;
        if det.abs() < 1e-9 {
            continue;
        }
        let (px, py) = (p.0 - c.0, p.1 - c.1);
        let along = (px * dy - py * dx) / det;
        if (-1e-4..=1.0001).contains(&along) {
            best = best.max((px * ey - py * ex) / det);
        }
    }
    (c.0 + dx * best, c.1 + dy * best)
}

/// A flat outline to be given depth.
pub struct Slab<'a> {
    pub outline: &'a [P2],
    /// The middle, which every point of the outline can be seen from.
    pub middle: P2,
    pub front: f32,
    pub back: f32,
    /// How round the edges are.
    pub bevel: f32,
    /// The size of the back, 1 being that of the front.
    pub taper: f32,
    /// A sunken window in the front, how deep, and what it's glazed with.
    pub window: Option<(&'a [P2], f32, Mat)>,
    /// The outline it has further back, if that differs.
    pub behind: Option<&'a [P2]>,
    /// Front, sides and back.
    pub mats: [Mat; 3],
}

impl<'a> Slab<'a> {
    pub fn new(outline: &'a [P2], middle: P2, (front, back): P2, bevel: f32, mat: Mat) -> Self {
        Slab {
            outline,
            middle,
            front,
            back,
            bevel,
            taper: 1.0,
            window: None,
            behind: None,
            mats: [mat; 3],
        }
    }

    /// Front, sides, back, then the window's wall and glass.
    pub fn build(&self) -> Vec<Mesh> {
        let c = self.middle;
        let about = |p: P2| (p.1 - c.1).atan2(p.0 - c.0);
        let o: Vec<P2> = match self.window {
            // Both outlines get a point wherever either has one, so they can be joined.
            Some((window, ..)) => {
                let mut all: Vec<P2> = self.outline.iter().chain(window).copied().collect();
                all.sort_by(|a, b| about(*a).total_cmp(&about(*b)));
                all.dedup_by(|a, b| (about(*a) - about(*b)).abs() < 2e-3);
                all.iter().map(|p| reach(self.outline, c, *p)).collect()
            }
            None => self.outline.to_vec(),
        };
        let n = o.len();
        let out = outward(&o, c);
        let (o2, out2) = match self.behind {
            Some(b) => {
                let o2: Vec<P2> = o.iter().map(|p| reach(b, c, *p)).collect();
                let out2 = outward(&o2, c);
                (o2, out2)
            }
            None => (o.clone(), out.clone()),
        };
        let mut along = vec![0.0_f32];
        for i in 0..n {
            let (a, b) = (o[i], o[(i + 1) % n]);
            along.push(along[i] + (b.0 - a.0).hypot(b.1 - a.1));
        }
        // One loop of the surface: `inset` in from the outline, facing `phi` up from sideways.
        let ring = |m: &mut Mesh, inset: f32, z: f32, phi: f32, side: bool| {
            let deep = (self.front - z) / (self.front - self.back);
            let k = 1.0 + (self.taper - 1.0) * deep.clamp(0.0, 1.0);
            let t = ((self.front - 3.0 - z) / 13.0).clamp(0.0, 1.0);
            let mix = |a: P2, b: P2| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            for (i, along) in along.iter().enumerate() {
                let j = i % n;
                let (at, up) = (mix(o[j], o2[j]), mix(out[j], out2[j]));
                let (x, y) = (at.0 - up.0 * inset - c.0, at.1 - up.1 * inset - c.1);
                let (x, y) = (c.0 + x * k, c.1 + y * k);
                m.verts.push(Vert {
                    p: [x, y, z],
                    n: norm([up.0 * phi.cos(), up.1 * phi.cos(), phi.sin()]),
                    uv: if side { (*along, z) } else { (x, y) },
                });
            }
        };
        let [mut front, mut sides, mut back] = self.mats.map(Mesh::new);
        let mut glazing = vec![];
        if let Some((window, deep, glass)) = self.window {
            let (wall, pane) = self.glaze(&o, window, deep, glass, &mut front);
            glazing.extend([wall, pane]);
        }
        let b = self.bevel;
        let steps = if b < 2.0 { 2 } else { 4 };
        for k in 0..=steps {
            let a = FRAC_PI_2 * (1.0 - k as f32 / steps as f32);
            let z = self.front - b * (1.0 - a.sin());
            ring(&mut front, b * (1.0 - a.cos()), z, a, false);
        }
        front.join_rows(n);
        if self.window.is_none() {
            let middle = Vert {
                p: [c.0, c.1, self.front],
                n: [0.0, 0.0, 1.0],
                uv: c,
            };
            front.lid(0, n, middle);
        }
        let steps_back = if self.behind.is_some() { 4 } else { 1 };
        for k in 0..=steps_back {
            let t = k as f32 / steps_back as f32;
            let z = self.front - b + (self.back - self.front + 2.0 * b) * t;
            ring(&mut sides, 0.0, z, 0.0, true);
        }
        sides.join_rows(n);
        for k in 0..=steps {
            let a = FRAC_PI_2 * k as f32 / steps as f32;
            let z = self.back + b * (1.0 - a.sin());
            ring(&mut back, b * (1.0 - a.cos()), z, -a, false);
        }
        back.join_rows(n);
        let middle = Vert {
            p: [c.0, c.1, self.back],
            n: [0.0, 0.0, -1.0],
            uv: c,
        };
        back.lid(steps * (n + 1), n, middle);
        let mut all = vec![front, sides, back];
        all.extend(glazing);
        all
    }

    /// The rim goes on `front`; the wall down to the glass and the glass come back.
    fn glaze(
        &self,
        o: &[P2],
        window: &[P2],
        deep: f32,
        glass: Mat,
        front: &mut Mesh,
    ) -> (Mesh, Mesh) {
        let (c, n) = (self.middle, o.len());
        let rim: Vec<P2> = (0..=n).map(|i| reach(window, c, o[i % n])).collect();
        front.verts.extend(rim.iter().map(|&p| Vert {
            p: [p.0, p.1, self.front],
            n: [0.0, 0.0, 1.0],
            uv: p,
        }));
        let mut wall = Mesh::new(Mat::Flat([43.0, 58.0, 72.0]));
        for (z, k) in [(self.front, 1.0), (self.front - deep, 0.965)] {
            wall.verts.extend(rim.iter().map(|p| {
                let (x, y) = (p.0 - c.0, p.1 - c.1);
                let l = x.hypot(y) * 2.0;
                Vert {
                    p: [c.0 + x * k, c.1 + y * k, z],
                    n: [-x / l, -y / l, 0.86],
                    uv: (0.0, 0.0),
                }
            }));
        }
        wall.join_rows(n);
        // The glass bulges like an old tube.
        let mut pane = Mesh::new(glass);
        for r in (0..=8).rev() {
            let k = r as f32 / 8.0;
            for i in 0..=n {
                let edge = wall.verts[n + 1 + i].p;
                let (x, y) = ((edge[0] - c.0) * k, (edge[1] - c.1) * k);
                let z = self.front - deep + 2.6 * (1.0 - k * k);
                pane.verts.push(Vert {
                    p: [c.0 + x, c.1 + y, z],
                    n: norm([x / 106.0, y / 62.0, 1.0]),
                    uv: (c.0 + x, c.1 + y),
                });
            }
        }
        pane.join_rows(n);
        (wall, pane)
    }
}

/// The same meshes with every point and direction put through `f`, a turn, then moved by `by`.
pub fn moved(mut meshes: Vec<Mesh>, f: impl Fn(V3) -> V3, by: V3) -> Vec<Mesh> {
    for v in meshes.iter_mut().flat_map(|m| &mut m.verts) {
        v.p = add(f(v.p), by);
        v.n = f(v.n);
    }
    meshes
}

/// A ball one thick, round the origin.
pub fn ball() -> Mesh {
    let (rows, round) = (8, 14);
    let mut m = Mesh::new(Mat::Flat([0.0; 3]));
    for i in 0..=rows {
        let t = i as f32 / rows as f32 * PI;
        for j in 0..=round {
            let p = j as f32 / round as f32 * TAU;
            let n = [t.sin() * p.cos(), -t.cos(), t.sin() * p.sin()];
            m.verts.push(Vert {
                p: n,
                n,
                uv: (0.0, 0.0),
            });
        }
    }
    m.join_rows(round);
    m
}

/// A tube one thick, from 0 to 1 along y, for [`Place::between`].
pub fn tube() -> Mesh {
    let round = 10;
    let mut m = Mesh::new(Mat::Flat([0.0; 3]));
    for y in [0.0, 1.0] {
        for j in 0..=round {
            let (s, c) = (j as f32 / round as f32 * TAU).sin_cos();
            m.verts.push(Vert {
                p: [c, y, s],
                n: [c, 0.0, s],
                uv: (0.0, 0.0),
            });
        }
    }
    m.join_rows(round);
    m
}

/// A painted side, ready to be read: a colour for each spot.
pub struct Paint {
    px: Vec<[u8; 4]>,
    size: (usize, usize),
    from: P2,
    scale: f32,
}

impl Paint {
    /// `pm` shows the logical area that starts at `from`, `scale` px to each logical one.
    pub fn new(pm: &Pixmap, from: P2, scale: f32) -> Paint {
        Paint {
            px: pm.data().as_chunks::<4>().0.to_vec(),
            size: (pm.width() as usize, pm.height() as usize),
            from,
            scale,
        }
    }

    #[inline(always)]
    fn at(&self, u: f32, v: f32) -> [f32; 3] {
        let x = (((u - self.from.0) * self.scale) as usize).min(self.size.0 - 1);
        let y = (((v - self.from.1) * self.scale) as usize).min(self.size.1 - 1);
        let [r, g, b, _] = self.px[y * self.size.0 + x];
        [r as f32, g as f32, b as f32]
    }
}

/// Rounded up, and not below 0. The library's `ceil` is a slow call without SSE4.
#[inline(always)]
fn up(v: f32) -> i32 {
    let whole = v.max(0.0) as i32;
    whole + i32::from((whole as f32) < v)
}

/// What has been drawn so far, and how near each bit of it is.
pub struct Canvas {
    size: (usize, usize),
    near: Vec<f32>,
    colour: Vec<[u8; 4]>,
    /// The part drawn on: left, top, right, bottom.
    used: [usize; 4],
    /// How much surfaces gleam, 1 being fresh paint.
    pub gloss: f32,
}

const UNUSED: [usize; 4] = [usize::MAX, usize::MAX, 0, 0];

impl Canvas {
    /// For a picture of `w` by `h` px.
    pub fn new(w: u32, h: u32) -> Canvas {
        let size = (w as usize * FINE, h as usize * FINE);
        Canvas {
            size,
            near: vec![f32::MIN; size.0 * size.1],
            colour: vec![[0; 4]; size.0 * size.1],
            used: UNUSED,
            gloss: 1.0,
        }
    }

    fn rows(&self) -> impl Iterator<Item = std::ops::Range<usize>> + use<> {
        let ([x0, y0, x1, y1], w) = (self.used, self.size.0);
        (y0..y1).map(move |y| y * w + x0..y * w + x1)
    }

    pub fn clear(&mut self) {
        for row in self.rows() {
            self.near[row.clone()].fill(f32::MIN);
            self.colour[row].fill([0; 4]);
        }
        self.used = UNUSED;
    }

    /// Becomes a copy of `other`, which has the same size.
    pub fn copy(&mut self, other: &Canvas) {
        self.clear();
        for row in other.rows() {
            self.near[row.clone()].copy_from_slice(&other.near[row.clone()]);
            self.colour[row.clone()].copy_from_slice(&other.colour[row]);
        }
        self.used = other.used;
    }

    /// Draws `mesh` where `place` puts it, `scale` px to a logical one, the logical origin
    /// `inset` in. `roll`: how many cleats a track has moved on, not below 0.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        mesh: &Mesh,
        mat: Mat,
        paints: &[Paint],
        place: &Place,
        roll: f32,
        scale: f32,
        inset: P2,
    ) {
        let px = scale * FINE as f32;
        let light = lamp();
        let half = norm([light[0], light[1], light[2] + 1.0]);
        let show = |p: V3| {
            let [x, y, z] = project(p);
            [(x + inset.0) * px, (y + inset.1) * px, z]
        };
        let ends: Vec<(V3, V3)> = mesh
            .verts
            .iter()
            .map(|v| (place.at(v.p), norm(place.dir(v.n))))
            .collect();
        let shown: Vec<V3> = ends.iter().map(|(p, _)| show(*p)).collect();
        // Where on the paint, then the shade and the gleam.
        let lit: Vec<[f32; 4]> = mesh
            .verts
            .iter()
            .zip(&ends)
            .map(|(v, (_, n))| {
                let d = dot(*n, light);
                // The lamp, the sky above, and a little off the floor.
                let sky = 0.5 - 0.5 * n[1];
                let tone = 0.40 + 0.30 * sky + 0.66 * d.max(0.0);
                let s = dot(*n, half).max(0.0);
                let edge = (1.0 - n[2].abs()).powi(3) * (0.25 + 0.75 * sky);
                let sheen = 34.0 * s.powi(9) + 74.0 * s.powi(48) + 26.0 * edge;
                let (tone, gleam) = match mat {
                    Mat::Painted(_) => (tone, sheen * self.gloss),
                    // Even old glass shines.
                    Mat::Glass(_) => (1.0, 60.0 * s.powi(40) * self.gloss.max(0.45)),
                    Mat::Flat(_) => (tone, sheen * 0.9 * self.gloss),
                    // Lit, it has no shade side, and is hottest in the middle.
                    Mat::Lamp(_, on) => (
                        tone + (1.0 - tone) * on,
                        sheen * self.gloss.max(0.8) + 110.0 * on * n[2].max(0.0).powi(3),
                    ),
                    Mat::Track(_) => (tone, 10.0 * edge * self.gloss),
                };
                [v.uv.0, v.uv.1, tone, gleam]
            })
            .collect();
        let mix = |c: [f32; 3], v: [f32; 4]| c.map(|c| (c * v[2] + v[3]) as u8);
        for t in &mesh.tris {
            let [a, b, c] = t.map(|i| i as usize);
            // Toward us? The way it's wound says nothing, so its own directions decide.
            let ps = [shown[a], shown[b], shown[c]];
            let face = |k: usize| {
                let e = sub(ps[k], ps[0]);
                [e[0], e[1], e[2] * px]
            };
            let g = cross(face(1), face(2));
            let ns = [ends[a].1, ends[b].1, ends[c].1];
            let toward = if dot(g, add(add(ns[0], ns[1]), ns[2])) < 0.0 {
                -g[2]
            } else {
                g[2]
            };
            if toward <= 0.0 {
                continue;
            }
            let l = [lit[a], lit[b], lit[c]];
            match mat {
                Mat::Painted(i) | Mat::Glass(i) => {
                    let paint = &paints[i];
                    self.tri(ps, l, |v| mix(paint.at(v[0], v[1]), v));
                }
                Mat::Flat(c) | Mat::Lamp(c, _) => self.tri(ps, l, |v| mix(c, v)),
                Mat::Track([cleat, gap]) => self.tri(ps, l, |v| {
                    let at = v[0] + roll;
                    let on = at as i32;
                    let there = on % CLEATS as i32 != MISSING_CLEAT as i32;
                    let raised = at - (on as f32) < RAISED && there;
                    let c = if raised { cleat } else { gap };
                    mix(c, v)
                }),
            }
        }
    }

    /// `a`: four values at each corner, blended across for `shade`.
    #[inline(always)]
    fn tri(&mut self, p: [V3; 3], a: [[f32; 4]; 3], shade: impl Fn([f32; 4]) -> [u8; 3]) {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let [e1, e2] = [sub(p[1], p[0]), sub(p[2], p[0])];
        let area = e1[0] * e2[1] - e1[1] * e2[0];
        if area.abs() < 1e-6 {
            return;
        }
        let ys = p.map(|p| p[1]);
        let top = ys[0].min(ys[1]).min(ys[2]);
        let bottom = ys[0].max(ys[1]).max(ys[2]);
        let (y0, y1) = (up(top - 0.5), up(bottom - 0.5).min(h));
        // How much of corners 1 and 2 there is at a spot, and how that grows along a row.
        let (d1, d2) = (e2[1] / area, -e1[1] / area);
        let (across1, across2) = (e2[0] / area, e1[0] / area);
        let step: [f32; 4] =
            std::array::from_fn(|q| d1 * (a[1][q] - a[0][q]) + d2 * (a[2][q] - a[0][q]));
        let step_z = d1 * e1[2] + d2 * e2[2];
        let xs = p.map(|p| p[0]);
        let left = up(xs[0].min(xs[1]).min(xs[2]) - 0.5);
        let right = up(xs[0].max(xs[1]).max(xs[2]) - 0.5).min(w);
        if left >= right || y0 >= y1 {
            return;
        }
        let [l, t, r, b] = self.used;
        self.used = [
            l.min(left as usize),
            t.min(y0 as usize),
            r.max(right as usize),
            b.max(y1 as usize),
        ];
        // Each edge: where it begins, where it ends, and how far across it goes per row.
        let edges = [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])]
            .map(|(u, v)| (u, v[1], (v[0] - u[0]) / (v[1] - u[1])));
        for y in y0..y1 {
            let fy = y as f32 + 0.5;
            let (mut l, mut r) = (f32::MAX, f32::MIN);
            for (u, end, slope) in edges {
                if (u[1] <= fy) != (end <= fy) {
                    let x = u[0] + (fy - u[1]) * slope;
                    l = l.min(x);
                    r = r.max(x);
                }
            }
            let (x0, x1) = (up(l - 0.5), up(r - 0.5).min(w));
            if x0 >= x1 {
                continue;
            }
            let (x0, x1, y) = (x0 as usize, x1 as usize, y as usize);
            let (dx, dy) = (x0 as f32 + 0.5 - p[0][0], fy - p[0][1]);
            let k1 = dx * d1 - dy * across1;
            let k2 = dx * d2 + dy * across2;
            let mut z = p[0][2] + k1 * e1[2] + k2 * e2[2];
            let mut at: [f32; 4] = std::array::from_fn(|q| {
                a[0][q] + k1 * (a[1][q] - a[0][q]) + k2 * (a[2][q] - a[0][q])
            });
            let row = y * self.size.0 + x0..y * self.size.0 + x1;
            for (near, colour) in self.near[row.clone()].iter_mut().zip(&mut self.colour[row]) {
                if z > *near {
                    *near = z;
                    let [r, g, b] = shade(at);
                    *colour = [r, g, b, 255];
                }
                z += step_z;
                for q in 0..4 {
                    at[q] += step[q];
                }
            }
        }
    }

    /// Darkens what the lamp can't reach, and nooks that little light gets into. What is drawn
    /// after this takes no shadow.
    pub fn shade(&mut self, scale: f32) {
        let [x0, y0, x1, y1] = self.used;
        if x0 >= x1 {
            return;
        }
        // How near each final px is, with room all round for looking past the edge. Whole rows
        // at a time, which the compiler does several px at once.
        let (left, top) = (x0 / FINE, y0 / FINE);
        let (w, h) = (x1.div_ceil(FINE) - left, y1.div_ceil(FINE) - top);
        let room = (REACH * scale).ceil() as usize + 1;
        let wide = w + 2 * room;
        let mut near = vec![f32::MIN; wide * (h + 2 * room)];
        for y in 0..h * FINE {
            let from = (top * FINE + y) * self.size.0 + left * FINE;
            let row = self.near[from..from + w * FINE].as_chunks::<FINE>().0;
            let out = &mut near[(y / FINE + room) * wide + room..][..w];
            for (out, fine) in out.iter_mut().zip(row) {
                for n in fine {
                    *out = if *n > *out { *n } else { *out };
                }
            }
        }
        let step = |x: f32, y: f32| {
            let px = |v: f32| (v * scale) as isize;
            px(y) * wide as isize + px(x)
        };
        // Two rings to look round in for something nearer.
        let nooks: Vec<(isize, f32, f32)> = (0..16)
            .map(|i| {
                let (r, turn, much) = if i < 8 {
                    (2.6, 0.0, 0.055)
                } else {
                    (6.5, 0.39, 0.045)
                };
                let (s, c) = (i as f32 * TAU / 8.0 + turn).sin_cos();
                (step(c * r, s * r), 1.0 / r, much)
            })
            .collect();
        // Steps toward the lamp: where, how much higher, and how dark a shadow from there is.
        let light = lamp();
        let toward: Vec<(isize, f32, f32)> = (0..11)
            .map(|i| {
                let t = 1.2 + 0.9 * i as f32 + 0.16 * (i * i) as f32;
                let at = step(light[0] * t, light[1] * t);
                (at, light[2] * t, 1.0 - t / 34.0)
            })
            .collect();
        let (mut nook, mut dark) = (vec![0.0_f32; w], vec![0.0_f32; w]);
        for y in 0..h {
            nook.fill(0.0);
            dark.fill(0.0);
            let at = (y + room) * wide + room;
            let here = &near[at..at + w];
            let there = |by: isize| &near[at.strict_add_signed(by)..][..w];
            for &(by, per, much) in &nooks {
                for ((sum, here), there) in nook.iter_mut().zip(here).zip(there(by)) {
                    let over = there - here;
                    let some = if over * per < 1.0 { over * per } else { 1.0 };
                    let near = (over > 0.35) & (over < 26.0);
                    *sum += if near { some * much } else { 0.0 };
                }
            }
            for &(by, up, much) in &toward {
                for ((most, here), there) in dark.iter_mut().zip(here).zip(there(by)) {
                    let over = there - (here + up);
                    let some = if over < 2.2 { over / 2.2 } else { 1.0 };
                    let near = (over > 0.3) & (over < 40.0);
                    let some = if near { some * much } else { 0.0 };
                    *most = if some > *most { some } else { *most };
                }
            }
            for (x, (nook, dark)) in nook.iter().zip(&dark).enumerate() {
                let left_over = (1.0 - nook) * (1.0 - 0.42 * dark);
                if left_over > 0.995 {
                    continue;
                }
                // Shadows are a little blue.
                let keep = [0.0, 0.03, 0.09]
                    .map(|tint| ((left_over + (1.0 - left_over) * tint) * 256.0) as u32);
                for j in 0..FINE {
                    let from = ((top + y) * FINE + j) * self.size.0 + (left + x) * FINE;
                    for c in &mut self.colour[from..from + FINE] {
                        for q in 0..3 {
                            c[q] = ((u32::from(c[q]) * keep[q]) >> 8) as u8;
                        }
                    }
                }
            }
        }
    }

    /// Lays the picture over `pm`, smoothing the edges.
    pub fn onto(&self, pm: &mut Pixmap) {
        let [x0, y0, x1, y1] = self.used;
        if x0 >= x1 {
            return;
        }
        let w = pm.width() as usize;
        let n = (FINE * FINE) as u32;
        let data = pm.data_mut().as_chunks_mut::<4>().0;
        for y in y0 / FINE..y1.div_ceil(FINE) {
            for x in x0 / FINE..x1.div_ceil(FINE) {
                let mut sum = [0_u32; 4];
                for j in 0..FINE {
                    let from = (y * FINE + j) * self.size.0 + x * FINE;
                    for c in &self.colour[from..from + FINE] {
                        for q in 0..4 {
                            sum[q] += u32::from(c[q]);
                        }
                    }
                }
                if sum[3] == 0 {
                    continue;
                }
                let under = 255 - sum[3] / n;
                let out = &mut data[y * w + x];
                for q in 0..4 {
                    out[q] = (sum[q] / n + u32::from(out[q]) * under / 255).min(255) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Mat = Mat::Flat([200.0, 0.0, 0.0]);
    const BLUE: Mat = Mat::Flat([0.0, 0.0, 200.0]);

    fn still() -> Place {
        Place::of(|p| p)
    }

    fn block(z: f32, mat: Mat) -> Vec<Mesh> {
        let o = round_box(40.0, 40.0, 40.0, 40.0, 6.0, 4);
        Slab::new(&o, (60.0, 60.0), (z, z - 10.0), 2.0, mat).build()
    }

    fn picture(meshes: &[Mesh], place: &Place, scale: f32) -> Pixmap {
        let side = ((120.0 * scale) as u32).max(1);
        let mut c = Canvas::new(side, side);
        for m in meshes {
            c.draw(m, m.mat, &[], place, 0.0, scale, (0.0, 0.0));
        }
        let mut pm = Pixmap::new(side, side).unwrap();
        c.onto(&mut pm);
        pm
    }

    #[test]
    fn the_nearer_thing_hides_the_other_in_either_order() {
        for swap in [false, true] {
            let mut both = [block(0.0, BLUE), block(20.0, RED)];
            if swap {
                both.reverse();
            }
            let all: Vec<Mesh> = both.into_iter().flatten().collect();
            let p = picture(&all, &still(), 1.0).pixel(60, 60).unwrap();
            assert!(p.red() > 100 && p.blue() < 60, "{p:?}");
        }
    }

    #[test]
    fn nothing_is_drawn_round_the_edge() {
        let pm = picture(&block(0.0, RED), &still(), 2.0);
        for (x, y) in [(82, 120), (157, 120), (120, 82), (120, 157)] {
            assert_eq!(pm.pixel(x, y).unwrap().alpha(), 255, "({x},{y})");
        }
        for (x, y) in [(78, 120), (161, 120), (120, 78), (120, 161)] {
            assert_eq!(pm.pixel(x, y).unwrap().alpha(), 0, "({x},{y})");
        }
    }

    /// A small block standing in front of a wide one, and what is drawn after the shading.
    fn shaded(after: &[Mesh]) -> Pixmap {
        let wide = round_box(20.0, 20.0, 80.0, 80.0, 4.0, 2);
        let wall = Slab::new(&wide, (60.0, 60.0), (0.0, -8.0), 1.0, RED).build();
        let small = round_box(50.0, 50.0, 20.0, 20.0, 2.0, 2);
        let small = Slab::new(&small, (60.0, 60.0), (8.0, 0.0), 1.0, BLUE).build();
        let mut c = Canvas::new(240, 240);
        let put = |c: &mut Canvas, all: &[Mesh]| {
            for m in all {
                c.draw(m, m.mat, &[], &still(), 0.0, 2.0, (0.0, 0.0));
            }
        };
        put(&mut c, &wall);
        put(&mut c, &small);
        c.shade(2.0);
        put(&mut c, after);
        let mut pm = Pixmap::new(240, 240).unwrap();
        c.onto(&mut pm);
        pm
    }

    #[test]
    fn what_stands_in_front_casts_a_shadow() {
        let pm = shaded(&[]);
        let red = |x: u32, y: u32| pm.pixel(x * 2, y * 2).unwrap().red();
        // Down and to the right of it, up and to the left, and far from it.
        let (shadow, lit, far) = (red(73, 74), red(44, 42), red(90, 30));
        assert!(shadow < far - far / 5, "{shadow} {far}");
        assert!(lit.abs_diff(far) < 12, "{lit} {far}");
        // The front of the small one is in the light.
        let front = pm.pixel(120, 120).unwrap().blue();
        assert!(front > 150, "{front}");
    }

    #[test]
    fn what_is_drawn_after_the_shading_takes_no_shadow() {
        let patch = round_box(71.0, 71.0, 8.0, 8.0, 1.0, 2);
        let patch = Slab::new(&patch, (75.0, 75.0), (1.0, 0.0), 0.2, RED).build();
        let (with, without) = (shaded(&patch), shaded(&[]));
        let red = |pm: &Pixmap| pm.pixel(148, 148).unwrap().red();
        assert!(red(&with) > red(&without) + 25);
    }

    #[test]
    fn odd_sizes_and_places_never_fail() {
        let far = Place::of(|p| [p[0] * 9.0 - 300.0, p[1] - 70.0, p[2] * 8.0]);
        let flat = Place::of(|p| [60.0, p[1], p[2]]);
        for scale in [0.01, 0.37, 1.0, 2.25] {
            for place in [still(), far, flat] {
                let mut c = Canvas::new(50, 40);
                for m in &block(5.0, RED) {
                    c.draw(m, m.mat, &[], &place, 0.0, scale, (0.0, 0.0));
                }
                c.shade(scale);
                c.onto(&mut Pixmap::new(50, 40).unwrap());
            }
        }
    }

    #[test]
    fn a_copy_replaces_what_was_there() {
        let draw = |c: &mut Canvas, by: f32| {
            let place = Place::of(|p| [p[0] + by, p[1], p[2]]);
            for m in &block(0.0, RED) {
                c.draw(m, m.mat, &[], &place, 0.0, 1.0, (0.0, 0.0));
            }
        };
        let (mut a, mut b) = (Canvas::new(120, 120), Canvas::new(120, 120));
        draw(&mut a, -20.0);
        draw(&mut b, 20.0);
        b.copy(&a);
        assert!(a.colour == b.colour && a.near == b.near);
        b.clear();
        assert!(b.colour.iter().all(|c| *c == [0; 4]));
    }
}
