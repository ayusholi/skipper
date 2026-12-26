//! Throwaway: shapes with depth, and a small triangle painter with ink outlines.
use tiny_skia::Pixmap;
pub static mut T: [f64; 8] = [0.0; 8];
pub fn lap(i: usize, t: &mut std::time::Instant) { let n = std::time::Instant::now(); unsafe { T[i] += (n - *t).as_secs_f64(); } *t = n; }
pub type V3 = [f32; 3];
pub type P2 = (f32, f32);

#[derive(Clone, Copy)]
pub struct Vert { pub p: V3, pub n: V3, pub uv: P2 }
#[derive(Clone, Copy, PartialEq)]
pub enum Mat { Tex(usize), Glass(usize), Flat([f32; 3]), Belt(f32), Wheel }
pub struct Mesh { pub v: Vec<Vert>, pub t: Vec<[u32; 3]>, pub mat: Mat, pub ink: bool, pub group: usize }

pub fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32, k: usize) -> Vec<P2> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut out = vec![];
    for (i, (cx, cy)) in [(x + w - r, y + h - r), (x + r, y + h - r), (x + r, y + r), (x + w - r, y + r)].into_iter().enumerate() {
        for j in 0..=k {
            let a = (i as f32 + j as f32 / k as f32) * std::f32::consts::FRAC_PI_2;
            out.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    // Extra points along the straights keep the shading even.
    let mut fine = vec![];
    for i in 0..out.len() {
        let (a, b) = (out[i], out[(i + 1) % out.len()]);
        let n = ((b.0 - a.0).hypot(b.1 - a.1) / 14.0).ceil().max(1.0) as usize;
        if (b.0 - a.0).hypot(b.1 - a.1) < 1e-4 { continue; }
        for j in 0..n { let t = j as f32 / n as f32; fine.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)); }
    }
    fine
}
pub fn bez(a: P2, b: P2, c: P2, d: P2, n: usize) -> Vec<P2> {
    (0..n).map(|i| { let t = i as f32 / n as f32; let u = 1.0 - t; let f = |a: f32, b: f32, c: f32, d: f32| u*u*u*a + 3.0*u*u*t*b + 3.0*u*t*t*c + t*t*t*d; (f(a.0,b.0,c.0,d.0), f(a.1,b.1,c.1,d.1)) }).collect()
}
fn normals(o: &[P2], c: P2) -> Vec<P2> {
    let n = o.len();
    (0..n).map(|i| {
        let (a, b, d) = (o[(i + n - 1) % n], o[i], o[(i + 1) % n]);
        let e = |a: P2, b: P2| { let (x, y) = (b.0 - a.0, b.1 - a.1); let l = x.hypot(y).max(1e-6); (y / l, -x / l) };
        let (e1, e2) = (e(a, b), e(b, d));
        let (mut x, mut y) = (e1.0 + e2.0, e1.1 + e2.1); let l = x.hypot(y).max(1e-6); x /= l; y /= l;
        if x * (b.0 - c.0) + y * (b.1 - c.1) < 0.0 { (-x, -y) } else { (x, y) }
    }).collect()
}
/// A ray from `c` meets the outline here.
fn reach(o: &[P2], c: P2, a: f32) -> P2 {
    let (dx, dy) = (a.cos(), a.sin()); let mut best = 0.0_f32;
    for i in 0..o.len() { let (p, q) = (o[i], o[(i + 1) % o.len()]); let (ex, ey) = (q.0 - p.0, q.1 - p.1); let det = dx * ey - dy * ex; if det.abs() < 1e-9 { continue; }
        let (px, py) = (p.0 - c.0, p.1 - c.1); let t = (px * ey - py * ex) / det; let s = (px * dy - py * dx) / det; if t > 0.0 && (-1e-4..=1.0001).contains(&s) { best = best.max(t); } }
    (c.0 + dx * best, c.1 + dy * best)
}
pub struct Shape<'a> { pub o: &'a [P2], pub c: P2, pub front: f32, pub back: f32, pub bevel: f32, pub taper: f32, pub hole: Option<(&'a [P2], f32)>, pub behind: Option<&'a [P2]>, pub mats: [Mat; 3], pub group: usize }
/// Pulls an outline out along the third axis with rounded edges: front, sides, back, and what's in the hole.
pub fn pull(s: Shape, glass: Mat) -> Vec<Mesh> {
    let c = s.c;
    let o: Vec<P2> = if let Some((h, _)) = s.hole {
        let mut a: Vec<f32> = s.o.iter().chain(h).map(|p| (p.1 - c.1).atan2(p.0 - c.0)).collect(); a.sort_by(f32::total_cmp); a.dedup_by(|a, b| (*a - *b).abs() < 2e-3);
        a.into_iter().map(|a| reach(s.o, c, a)).collect()
    } else { s.o.to_vec() };
    let nn = normals(&o, c); let n = o.len(); let K = if s.bevel < 2.0 { 2 } else { 4 };
    // The outline further back, when it differs from the front (his dent is only at the front).
    let o2: Vec<P2> = match s.behind { Some(b) => o.iter().map(|p| reach(b, c, (p.1 - c.1).atan2(p.0 - c.0))).collect(), None => o.clone() };
    let mut arc = vec![0.0_f32]; for i in 0..n { let (a, b) = (o[i], o[(i + 1) % n]); arc.push(arc[i] + (b.0 - a.0).hypot(b.1 - a.1)); }
    let mut m: Vec<Mesh> = (0..3).map(|i| Mesh { v: vec![], t: vec![], mat: s.mats[i], ink: true, group: s.group }).collect();
    let taper = |z: f32| 1.0 + (s.taper - 1.0) * ((s.front - z) / (s.front - s.back)).clamp(0.0, 1.0);
    let ring = |m: &mut Mesh, inset: f32, z: f32, phi: f32, side: bool| { for i in 0..=n { let j = i % n; let k = taper(z); let d = if s.behind.is_some() { ((s.front - 3.0 - z) / 13.0).clamp(0.0, 1.0) } else { 0.0 }; let at = (o[j].0 + (o2[j].0 - o[j].0) * d, o[j].1 + (o2[j].1 - o[j].1) * d);
        let (x, y) = (at.0 - nn[j].0 * inset, at.1 - nn[j].1 * inset); let (x, y) = (c.0 + (x - c.0) * k, c.1 + (y - c.1) * k);
        m.v.push(Vert { p: [x, y, z], n: [nn[j].0 * phi.cos(), nn[j].1 * phi.cos(), phi.sin()], uv: if side { (arc[i], z) } else { (x, y) } }); } };
    let quads = |m: &mut Mesh| { let w = n as u32 + 1; let r = m.v.len() as u32 / w; for r in 0..r - 1 { for i in 0..n as u32 { let a = r * w + i; m.t.push([a, a + 1, a + w]); m.t.push([a + 1, a + w + 1, a + w]); } } };
    let q = std::f32::consts::FRAC_PI_2; let b = s.bevel;
    if let Some((h, deep)) = s.hole { // Rim, wall and glass.
        for i in 0..=n { let j = i % n; let a = (o[j].1 - c.1).atan2(o[j].0 - c.0); let p = reach(h, c, a); m[0].v.push(Vert { p: [p.0, p.1, s.front], n: [0.0, 0.0, 1.0], uv: p }); }
        let mut wall = Mesh { v: vec![], t: vec![], mat: Mat::Flat([43.0, 58.0, 72.0]), ink: false, group: s.group }; let mut g = Mesh { v: vec![], t: vec![], mat: glass, ink: false, group: s.group };
        for z in [s.front, s.front - deep] { for i in 0..=n { let p = m[0].v[i].p; let (x, y) = (p[0] - c.0, p[1] - c.1); let k = if z < s.front { 0.965 } else { 1.0 }; let l = x.hypot(y); wall.v.push(Vert { p: [c.0 + x * k, c.1 + y * k, z], n: [-x / l * 0.5, -y / l * 0.5, 0.86], uv: (0.0, 0.0) }); } } quads(&mut wall);
        // The glass bulges like an old tube.
        for r in (0..=8).rev() { let k = r as f32 / 8.0; for i in 0..=n { let w = wall.v[n + 1 + i].p; let (x, y) = ((w[0] - c.0) * k, (w[1] - c.1) * k); let z = s.front - deep + 2.6 * (1.0 - k * k); g.v.push(Vert { p: [c.0 + x, c.1 + y, z], n: norm([x / 34.0 * 0.32, y / 20.0 * 0.32, 1.0]), uv: (c.0 + x, c.1 + y) }); } } quads(&mut g);
        m.push(wall); m.push(g);
    }
    for k in 0..=K { let a = q * (1.0 - k as f32 / K as f32); ring(&mut m[0], b * (1.0 - a.cos()), s.front - b * (1.0 - a.sin()), a, false); }
    quads(&mut m[0]);
    if s.hole.is_none() { let at = m[0].v.len() as u32; m[0].v.push(Vert { p: [c.0, c.1, s.front], n: [0.0, 0.0, 1.0], uv: c }); for i in 0..n as u32 { m[0].t.push([at, i, i + 1]); } }
    let st = if s.behind.is_some() { 4 } else { 1 }; for k in 0..=st { let z = s.front - b + (s.back - s.front + 2.0 * b) * k as f32 / st as f32; ring(&mut m[1], 0.0, z, 0.0, true); } quads(&mut m[1]);
    for k in 0..=K { let a = q * k as f32 / K as f32; ring(&mut m[2], b * (1.0 - a.cos()), s.back + b * (1.0 - a.sin()), -a, false); } quads(&mut m[2]);
    let last = (K * (n + 1)) as u32; let at = m[2].v.len() as u32; let z = s.back; m[2].v.push(Vert { p: [c.0, c.1, z], n: [0.0, 0.0, -1.0], uv: c }); for i in 0..n as u32 { m[2].t.push([at, last + i, last + i + 1]); }
    m
}
pub fn norm(v: V3) -> V3 { let l = (v[0]*v[0]+v[1]*v[1]+v[2]*v[2]).sqrt().max(1e-6); [v[0]/l, v[1]/l, v[2]/l] }
/// Turn a pulled shape: what was along z now points along x or y.
pub fn swap(mut ms: Vec<Mesh>, f: impl Fn(V3) -> V3, at: V3) -> Vec<Mesh> { for m in &mut ms { for v in &mut m.v { let p = f(v.p); v.p = [p[0] + at[0], p[1] + at[1], p[2] + at[2]]; v.n = f(v.n); } } ms }
pub fn ball(c: V3, r: f32, col: [f32; 3], group: usize) -> Mesh { let (a, b) = (8, 14); let mut m = Mesh { v: vec![], t: vec![], mat: Mat::Flat(col), ink: true, group };
    for i in 0..=a { let t = i as f32 / a as f32 * std::f32::consts::PI; for j in 0..=b { let p = j as f32 / b as f32 * std::f32::consts::TAU; let n = [t.sin() * p.cos(), -t.cos(), t.sin() * p.sin()]; m.v.push(Vert { p: [c[0] + n[0]*r, c[1] + n[1]*r, c[2] + n[2]*r], n, uv: (0.0, 0.0) }); } }
    let w = b + 1; for i in 0..a { for j in 0..b { let k = i * w + j; m.t.push([k, k + 1, k + w]); m.t.push([k + 1, k + w + 1, k + w]); } } m }

/// One of his painted sides, ready to read: a colour per spot, no smoothing.
pub struct Tex { px: Vec<[f32; 3]>, side: usize, scale: f32 }
impl Tex {
    pub fn new(pm: &Pixmap, scale: f32) -> Tex { Tex { px: pm.pixels().iter().map(|p| [p.red(), p.green(), p.blue()].map(|v| v as f32)).collect(), side: pm.width() as usize, scale } }
    #[inline(always)] fn at(&self, u: f32, v: f32) -> [f32; 3] { let x = ((u * self.scale) as usize).min(self.side - 1); let y = ((v * self.scale) as usize).min(self.side - 1); self.px[y * self.side + x] }
}

pub struct Canvas { pub w: usize, pub h: usize, pub ss: usize, z: Vec<f32>, pub c: Vec<[u8; 4]>, dirty: [i32; 4] }
pub const INK: [f32; 3] = [27.0, 36.0, 48.0];
impl Canvas {
    pub fn new(w: usize, h: usize, ss: usize) -> Canvas { Canvas { w, h, ss, z: vec![-1e9; w * h * ss * ss], c: vec![[0; 4]; w * h * ss * ss], dirty: [0; 4] } }
    pub fn clear(&mut self) { let w = self.w * self.ss; let [x0, y0, x1, y1] = self.dirty.map(|v| v as usize); for y in y0..y1 { self.z[y * w + x0..y * w + x1].fill(-1e9); self.c[y * w + x0..y * w + x1].fill([0; 4]); } self.dirty = [i32::MAX, i32::MAX, 0, 0]; }
    /// `a`: per corner, the texture spot, the tone and the shine; each row's span is worked out, not searched for.
    #[inline(always)] fn tri(&mut self, p: [V3; 3], a: [[f32; 4]; 3], shade: &impl Fn([f32; 4]) -> [f32; 3]) {
        let (w, h) = ((self.w * self.ss) as i32, (self.h * self.ss) as i32);
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]); if area.abs() < 1e-6 { return; } let inv = 1.0 / area;
        let y0 = ((p[0][1].min(p[1][1]).min(p[2][1]) - 0.5).ceil() as i32).max(0); let y1 = ((p[0][1].max(p[1][1]).max(p[2][1]) - 0.5).floor() as i32).min(h - 1);
        let dk1 = (p[2][1] - p[0][1]) * inv; let dk2 = -(p[1][1] - p[0][1]) * inv; let dz = dk1 * (p[1][2] - p[0][2]) + dk2 * (p[2][2] - p[0][2]);
        if y0 > y1 { return; } self.dirty[1] = self.dirty[1].min(y0); self.dirty[3] = self.dirty[3].max(y1 + 1);
        for y in y0..=y1 { let fy = y as f32 + 0.5; let (mut l, mut r) = (f32::MAX, f32::MIN);
            for (u, v) in [(0, 1), (1, 2), (2, 0)] { let (u, v) = (p[u], p[v]); if (u[1] <= fy) != (v[1] <= fy) { let x = u[0] + (fy - u[1]) / (v[1] - u[1]) * (v[0] - u[0]); l = l.min(x); r = r.max(x); } }
            if l > r { continue; } let x0 = ((l - 0.5).ceil() as i32).max(0); let x1 = ((r - 0.5).ceil() as i32 - 1).min(w - 1); if x0 > x1 { continue; } self.dirty[0] = self.dirty[0].min(x0); self.dirty[2] = self.dirty[2].max(x1 + 1);
            let fx = x0 as f32 + 0.5; let k1 = ((fx - p[0][0]) * (p[2][1] - p[0][1]) - (fy - p[0][1]) * (p[2][0] - p[0][0])) * inv; let k2 = ((p[1][0] - p[0][0]) * (fy - p[0][1]) - (p[1][1] - p[0][1]) * (fx - p[0][0])) * inv;
            let mut z = p[0][2] + k1 * (p[1][2] - p[0][2]) + k2 * (p[2][2] - p[0][2]);
            let span = (y * w + x0) as usize..(y * w + x1) as usize + 1; let g: [f32; 4] = std::array::from_fn(|q| dk1 * (a[1][q] - a[0][q]) + dk2 * (a[2][q] - a[0][q])); let mut at: [f32; 4] = std::array::from_fn(|q| a[0][q] + k1 * (a[1][q] - a[0][q]) + k2 * (a[2][q] - a[0][q]));
            for (zb, cb) in self.z[span.clone()].iter_mut().zip(&mut self.c[span]) { if z > *zb { *zb = z; let s = shade(at); *cb = [s[0] as u8, s[1] as u8, s[2] as u8, 255]; } z += dz; for q in 0..4 { at[q] += g[q]; } }
        }
    }
    /// `place`: a point or direction (w 1 or 0) of a group to the scene; `see`: scene to screen, logical px, nearer is more.
    pub fn draw(&mut self, meshes: &[Mesh], tex: &[Tex], place: &impl Fn(usize, V3, f32) -> V3, see: &impl Fn(V3) -> V3, scale: f32, off: P2) {
        let px = scale * self.ss as f32; let dist = 420.0;
        let light = norm([-0.45, -0.75, 0.65]); let half = norm([light[0], light[1], light[2] + 1.0]);
        let mut clock = std::time::Instant::now();
        for m in meshes {
            // Every part moves as a stiff piece, so four points say where all of them go.
            let full = |p: V3| see(place(m.group, p, 1.0)); let o = full([0.0; 3]); let ax = [full([1.0, 0.0, 0.0]), full([0.0, 1.0, 0.0]), full([0.0, 0.0, 1.0])].map(|a| [a[0] - o[0], a[1] - o[1], a[2] - o[2]]);
            let dir = |v: V3| [0, 1, 2].map(|q: usize| ax[0][q] * v[0] + ax[1][q] * v[1] + ax[2][q] * v[2]);
            let v: Vec<(V3, V3)> = m.v.iter().map(|v| { let d = dir(v.p); ([d[0] + o[0], d[1] + o[1], d[2] + o[2]], [0.0; 3]) }).collect();
            let ns: Vec<V3> = m.v.iter().map(|v| norm(dir(v.n))).collect();
            let to = |p: V3| -> V3 { let k = dist / (dist - p[2]); [((p[0] - 60.0) * k + 60.0 + off.0) * px, ((p[1] - 60.0) * k + 60.0 + off.1) * px, p[2]] };
            lap(0, &mut clock);
            for hull in [false, true] {
                if hull && !m.ink { continue; }
                let sc: Vec<V3> = v.iter().zip(&ns).map(|((p, _), n)| if hull { to([p[0] + n[0] * 1.25, p[1] + n[1] * 1.25, p[2] + n[2] * 1.25 - 0.4]) } else { to(*p) }).collect();
                let lit: Vec<[f32; 4]> = if hull { vec![] } else { m.v.iter().zip(&ns).map(|(v, n)| { let d = n[0]*light[0]+n[1]*light[1]+n[2]*light[2]; let s = (n[0]*half[0]+n[1]*half[1]+n[2]*half[2]).max(0.0); let tone = 0.70 + if d > 0.0 { 0.5 * d } else { 0.28 * d };
                    let (t, k) = match m.mat { Mat::Tex(_) => (tone, 56.0 * s.powi(24)), Mat::Glass(_) => (1.0, 76.0 * s.powi(60)), Mat::Flat(_) => (tone, 46.0 * s.powi(20)), _ => (tone, 0.0) }; [v.uv.0, v.uv.1, t, k] }).collect() };
                let zero = [[0.0; 4]; 3]; lap(1, &mut clock);
                for t in &m.t { let [a, b, c] = t.map(|i| i as usize);
                    let ps = [sc[a], sc[b], sc[c]]; let [p, q, r] = ps; let e1 = [q[0]-p[0], q[1]-p[1], (q[2]-p[2])*px]; let e2 = [r[0]-p[0], r[1]-p[1], (r[2]-p[2])*px];
                    let g = [e1[1]*e2[2]-e1[2]*e2[1], e1[2]*e2[0]-e1[0]*e2[2], e1[0]*e2[1]-e1[1]*e2[0]]; let av = [ns[a][0]+ns[b][0]+ns[c][0], ns[a][1]+ns[b][1]+ns[c][1], ns[a][2]+ns[b][2]+ns[c][2]];
                    let toward = if g[0]*av[0]+g[1]*av[1]+g[2]*av[2] < 0.0 { -g[2] } else { g[2] }; if (toward > 0.0) == hull { continue; }
                    if hull { self.tri(ps, zero, &|_| INK); continue; } let l = [lit[a], lit[b], lit[c]]; let mix = |b: [f32; 3], v: [f32; 4]| [0, 1, 2].map(|i| b[i] * v[2] + v[3]);
                    match m.mat { Mat::Tex(i) | Mat::Glass(i) => { let t = &tex[i]; self.tri(ps, l, &|v| mix(t.at(v[0], v[1]), v)) } Mat::Flat(c) => self.tri(ps, l, &|v| mix(c, v)), Mat::Wheel => self.tri(ps, l, &|v| mix([41.0, 48.0, 59.0], v)),
                        Mat::Belt(scroll) => self.tri(ps, l, &|v| { let f = ((v[0] + scroll) / 6.0).rem_euclid(1.0); mix(if f < 0.36 { [90.0, 104.0, 120.0] } else { [41.0, 48.0, 59.0] }, v) }) } }
                lap(if hull { 3 } else { 2 }, &mut clock);
            }
        }
    }
    pub fn onto(&self, pm: &mut Pixmap) { let (ss, w) = (self.ss, self.w * self.ss); let n = (ss * ss) as u32; let [x0, y0, x1, y1] = self.dirty.map(|v| v as usize); if x0 >= x1 { return; } let pw = self.w * 4; let data = pm.data_mut();
        for y in y0 / ss..y1.div_ceil(ss) { for x in x0 / ss..x1.div_ceil(ss) { let mut s = [0_u32; 4]; for j in 0..ss { for c in &self.c[(y * ss + j) * w + x * ss..][..ss] { for q in 0..4 { s[q] += c[q] as u32; } } } if s[3] == 0 { continue; }
            let d = &mut data[y * pw + x * 4..][..4]; let rest = 255 - s[3] / n; for q in 0..4 { d[q] = (s[q] / n + d[q] as u32 * rest / 255).min(255) as u8; } } } }
}
