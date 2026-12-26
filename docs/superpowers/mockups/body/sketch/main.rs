#![allow(dead_code, unused_imports)]
mod render; mod solid;
use render::{animation::{Expression, Pose}, paint, robot}; use solid::*; use tiny_skia::*;
const TS: f32 = 4.0;
pub struct Bot { m: Vec<Mesh>, tex: Vec<Tex>, tracks: bool }
#[derive(Clone, Copy, Default)]
pub struct At { body: f32, head: f32, nod: f32, tilt: f32, lean: f32, sway: f32, squash: f32, drive: f32 }
fn tex(f: impl Fn(&mut Pixmap, Transform)) -> Tex { let mut pm = Pixmap::new((120.0 * TS) as u32, (120.0 * TS) as u32).unwrap(); f(&mut pm, Transform::from_scale(TS, TS)); Tex::new(&pm, TS) }
fn col(c: Color) -> [f32; 3] { [c.red(), c.green(), c.blue()].map(|v| v * 255.0) }
fn pose(e: Expression) -> Pose { Pose { expression: e, from: e, ..Pose::rest() } }
const HEAD: usize = 0; const BODY: usize = 1; const WHIP: usize = 2;
impl Bot {
    pub fn new(tracks: bool) -> Bot {
        let steel = Mat::Flat(col(paint::STEEL_SHADOW)); let g = Mat::Glass(5); let q = std::f32::consts::PI;
        let tex = vec![tex(robot::tex_head), tex(robot::tex_head_side), tex(robot::tex_head_back), tex(robot::tex_torso), tex(robot::tex_torso_side), tex(|p, t| robot::tex_glass(p, &pose(Expression::Idle), t))];
        let mut o = vec![(31.0, 28.0)]; for i in 1..8 { o.push((31.0 + 58.0 * i as f32 / 8.0, 28.0)); } o.extend(bez((89.0, 28.0), (96.2, 28.0), (102.0, 33.8), (102.0, 41.0), 7)); o.extend([(102.0, 41.0), (102.0, 50.0), (102.0, 60.0), (102.0, 68.0)]); o.extend(bez((102.0, 75.0), (102.0, 82.2), (96.2, 88.0), (89.0, 88.0), 7));
        for i in 0..8 { o.push((89.0 - 58.0 * i as f32 / 8.0, 88.0)); } o.extend(bez((31.0, 88.0), (23.8, 88.0), (18.0, 82.2), (18.0, 75.0), 7)); o.extend([(18.0, 75.0), (18.0, 64.0), (18.0, 52.0)]); o.extend(bez((18.0, 41.0), (18.0, 38.0), (19.0, 36.0), (21.0, 34.5), 4)); o.extend([(21.0, 34.5), (26.5, 37.0), (25.0, 31.0)]); o.extend(bez((25.0, 31.0), (27.0, 29.0), (28.5, 28.0), (31.0, 28.0), 3).into_iter().skip(1));
        let whole = solid::rrect(18.0, 28.0, 84.0, 60.0, 13.0, 7); let hole = solid::rrect(26.0, 40.0, 68.0, 40.0, 9.0, 6); let mut m = vec![]; let c = (60.0, 58.0);
        let mut head = pull(Shape { o: &o, c, front: 25.0, back: -21.0, bevel: 5.0, taper: 0.93, hole: Some((&hole, 2.4)), behind: Some(&whole), mats: [Mat::Tex(0), Mat::Tex(1), Mat::Tex(2)], group: HEAD }, g);
        side_uv(&mut head[1]); m.extend(head);
        let hump = solid::rrect(36.0, 37.0, 48.0, 42.0, 11.0, 5); let mut hump = pull(Shape { o: &hump, c, front: -14.0, back: -34.0, bevel: 5.0, taper: 0.84, hole: None, behind: None, mats: [Mat::Tex(2), Mat::Tex(1), Mat::Tex(2)], group: HEAD }, g); side_uv(&mut hump[1]); m.extend(hump);
        let disc = |r: f32, h: f32, b: f32, mats, group| pull(Shape { o: &solid::rrect(-r, -r, 2.0 * r, 2.0 * r, r, if r > 5.0 { 5 } else if r > 2.0 { 3 } else { 2 }), c: (0.0, 0.0), front: h / 2.0, back: -h / 2.0, bevel: b, taper: 1.0, hole: None, behind: None, mats, group }, g);
        let ax = |v: V3| [v[2], v[1], -v[0]]; let ay = |v: V3| [v[0], v[2], -v[1]];
        for x in [18.6, 101.4] { let mut k = swap(disc(11.3, 7.0, 0.3, [Mat::Flat(INK); 3], HEAD), ax, [x, 57.0, 0.0]); k.iter_mut().for_each(|m| m.ink = false); m.extend(k); }
        for x in [30.2, 89.8] { let mut k = swap(disc(4.9, 5.0, 0.3, [Mat::Flat(INK); 3], BODY), ax, [x, 95.5, 2.0]); k.iter_mut().for_each(|m| m.ink = false); m.extend(k); }
        for x in [15.0, 105.0] { m.extend(swap(disc(10.0, 8.0, 2.4, [steel; 3], HEAD), ax, [x, 57.0, 0.0])); m.extend(swap(disc(4.0, 11.0, 1.2, [Mat::Flat(col(paint::STEEL_DARK)); 3], HEAD), ax, [x, 57.0, 0.0])); }
        m.extend(swap(disc(6.5, 6.0, 1.6, [steel; 3], HEAD), ay, [60.0, 27.0, 0.0])); m.extend(swap(disc(11.0, 9.0, 1.5, [steel; 3], BODY), ay, [60.0, 87.0, 0.0]));
        // Stalk in two halves with his kink, then the bulb.
        let stalk = |a: V3, b: V3| { let d = norm([b[0]-a[0], b[1]-a[1], 0.0]); let l = (b[0]-a[0]).hypot(b[1]-a[1]); let mut s = swap(disc(0.9, l, 0.3, [Mat::Flat([77.0, 87.0, 97.0]); 3], WHIP), move |v: V3| [v[2]*d[0] - v[0]*d[1], v[2]*d[1] + v[0]*d[0], v[1]], [(a[0]+b[0])/2.0, (a[1]+b[1])/2.0, 0.0]); s.iter_mut().for_each(|_| ()); s };
        m.extend(stalk([60.0, 25.0, 0.0], [61.6, 18.6, 0.0])); m.extend(stalk([61.6, 18.6, 0.0], [64.5, 13.0, 0.0])); m.push(ball([64.5, 10.5, 0.0], 4.4, col(paint::AMBER), WHIP));
        let torso = solid::rrect(29.0, 88.0, 62.0, 24.0, 9.0, 5); let mut torso = pull(Shape { o: &torso, c: (60.0, 100.0), front: 19.0, back: -19.0, bevel: 4.0, taper: 1.0, hole: None, behind: None, mats: [Mat::Tex(3), Mat::Tex(4), Mat::Tex(4)], group: BODY }, g); side_uv(&mut torso[1]); m.extend(torso);
        for x in [28.0, 92.0] { m.extend(swap(disc(3.8, 6.5, 1.2, [steel; 3], BODY), ax, [x, 95.5, 2.0])); }
        let (rust, dark) = (Mat::Flat(col(paint::RUST)), Mat::Flat(col(paint::RUST_DARK)));
        if tracks {
            let t = solid::rrect(-24.0, -7.0, 48.0, 14.0, 7.0, 6);
            for x in [31.0, 89.0] { m.extend(swap(pull(Shape { o: &t, c: (0.0, 0.0), front: 8.0, back: -8.0, bevel: 1.6, taper: 1.0, hole: None, behind: None, mats: [Mat::Wheel, Mat::Belt(0.0), Mat::Wheel], group: BODY }, g), ax, [x, 107.0, 0.0]));
                for z in [-16.5, 0.0, 16.5] { for (r, w, k) in [(4.6, 17.6, dark), (1.8, 19.4, rust)] { m.extend(swap(disc(r, w, 0.8, [k; 3], BODY), ax, [x, 107.0, z])); } } }
        } else {
            let belt = solid::rrect(26.0, -23.0, 68.0, 46.0, 15.0, 7); m.extend(swap(pull(Shape { o: &belt, c: (60.0, 0.0), front: -104.0, back: -114.0, bevel: 3.0, taper: 1.0, hole: None, behind: None, mats: [Mat::Wheel, Mat::Belt(0.0), Mat::Wheel], group: BODY }, g), |v: V3| [v[0], -v[2], v[1]], [0.0; 3]));
        }
        let _ = q; Bot { m, tex, tracks }
    }
    pub fn face(&mut self, p: &Pose) { self.tex[5] = tex(|pm, t| robot::tex_glass(pm, p, t)); }
    pub fn draw(&mut self, cv: &mut Canvas, a: At, scale: f32, off: P2, pm: &mut Pixmap) {
        for m in &mut self.m { if let Mat::Belt(s) = &mut m.mat { *s = a.drive; } }
        let rot = |x: f32, y: f32, d: f32| { let (s, c) = d.to_radians().sin_cos(); (x * c - y * s, x * s + y * c) };
        let (sy, sx) = (1.0 - a.squash, 1.0 + a.squash * 0.5);
        let place = |g: usize, p: V3, w: f32| -> V3 { let [mut x, mut y, mut z] = p; let c = 60.0 * w;
            if g == WHIP { let (u, v) = rot(x - c, y - 27.0 * w, a.sway); x = u + c; y = v + 27.0 * w; }
            if g != BODY { let (u, v) = rot(y - 86.0 * w, z, a.nod); y = u + 86.0 * w; z = v; let (u, v) = rot(x - c, y - 86.0 * w, a.tilt); x = u + c; y = v + 86.0 * w; let (u, v) = rot(z, x - c, a.head); z = u; x = v + c; y += 24.0 * a.squash * w; }
            else { y = 114.0 * w + (y - 114.0 * w) * sy; x = c + (x - c) * sx; z *= sx; let (u, v) = rot(z, x - c, a.body); z = u; x = v + c; }
            let (u, v) = rot(x - c, y - 114.0 * w, a.lean); [u + c, v + 114.0 * w, z] };
        let see = |p: V3| { let (y, z) = rot(p[1] - 114.0, p[2], 7.0); [p[0], y + 114.0, z] };
        // Shadow on the floor.
        let (s, c) = a.body.to_radians().sin_cos(); let (hw, hd) = if self.tracks { (38.0, 25.0) } else { (35.0, 24.0) }; let rx = (hw * c).hypot(hd * s) + 3.0; let mut pb = PathBuilder::new(); if let Some(r) = tiny_skia::Rect::from_xywh(60.0 - rx, 110.0, rx * 2.0, 9.5) { pb.push_oval(r); }
        if let Some(p) = pb.finish() { let mut k = Paint { anti_alias: true, ..Paint::default() }; k.set_color_rgba8(0, 0, 0, 62); pm.fill_path(&p, &k, FillRule::Winding, Transform::from_scale(scale, scale).pre_translate(off.0, off.1), None); }
        let mut c = std::time::Instant::now(); lap(7, &mut c); cv.clear(); lap(4, &mut c); cv.draw(&self.m, &self.tex, &place, &see, scale, off);
        // The lamp's glow, behind him.
        let b = see(place(WHIP, [64.5, 10.5, 0.0], 1.0)); let pt = Point::from_xy(b[0], b[1]); if let (Some(h), Some(sh)) = (PathBuilder::from_circle(b[0], b[1], 10.0), RadialGradient::new(pt, 0.0, pt, 10.0, vec![GradientStop::new(0.0, paint::with_alpha(paint::AMBER, 0.75)), GradientStop::new(1.0, paint::with_alpha(paint::AMBER, 0.0))], SpreadMode::Pad, Transform::identity())) { let k = Paint { shader: sh, anti_alias: true, ..Paint::default() }; pm.fill_path(&h, &k, FillRule::Winding, Transform::from_scale(scale, scale).pre_translate(off.0, off.1), None); }
        let mut c = std::time::Instant::now(); cv.onto(pm); lap(5, &mut c);
    }
}
/// Sides are painted by depth and height, not round the outline.
fn side_uv(m: &mut Mesh) { for v in &mut m.v { v.uv = (60.0 - v.p[2], v.p[1]); } }
fn one(bot: &mut Bot, a: At, scale: f32, ss: usize) -> Pixmap { let (w, h) = ((160.0 * scale) as u32, (140.0 * scale) as u32); let mut pm = Pixmap::new(w, h).unwrap(); let mut cv = Canvas::new(w as usize, h as usize, ss); bot.draw(&mut cv, a, scale, (20.0, 18.0), &mut pm); pm }
fn turned(d: f32) -> At { At { body: d, head: d, ..At::default() } }
/// Two seconds and a bit of him noticing something, driving over and stopping, with springs doing the weight.
fn film(bot: &mut Bot, out: &str) {
    let (w, h) = (300.0_f32, 140.0_f32); let s = 3.0; let (mut b, mut bv, mut hd, mut hv, mut x, mut v) = (18.0_f32, 0.0_f32, 18.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
    let (mut lean, mut lv, mut sq, mut sv, mut sw, mut swv, mut nod, mut tilt) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32); let dt = 1.0 / 240.0;
    let mut cv = Canvas::new((w * s) as usize, (h * s) as usize, 2);
    for f in 0..150 { let t = f as f32 / 25.0;
        for i in 0..((240 / 25) as usize) { let t = t + i as f32 * dt;
            let (hg, bg, go, nd, tl) = if t < 0.5 { (18.0, 18.0, 0.0, 0.0, 0.0) } else if t < 0.8 { (62.0, 18.0, 0.0, 0.0, 0.0) } else if t < 1.15 { (62.0, 62.0, 0.0, 0.0, 0.0) } else if t < 2.0 { (62.0, 62.0, 1.0, 0.0, 0.0) } else if t < 2.5 { (62.0, 62.0, 0.0, 0.0, 0.0) } else if t < 2.75 { (10.0, 62.0, 0.0, 0.0, 0.0) } else if t < 3.5 { (0.0, 5.0, 0.0, 4.0, -9.0) } else if t < 3.75 { (-62.0, 5.0, 0.0, 0.0, 0.0) } else if t < 4.1 { (-62.0, -62.0, 0.0, 0.0, 0.0) } else if t < 4.95 { (-62.0, -62.0, -1.0, 0.0, 0.0) } else if t < 5.35 { (-62.0, -62.0, 0.0, 0.0, 0.0) } else { (18.0, if t < 5.55 { -62.0 } else { 18.0 }, 0.0, 0.0, 0.0) };
            let a = ((go * 145.0 - v) * 9.0).clamp(-620.0, 620.0); v += a * dt; x += v * dt;
            hv += ((hg - hd) * 190.0 - hv * 21.0) * dt; hd += hv * dt; bv += ((bg - b) * 120.0 - bv * 17.0) * dt; b += bv * dt;
            lv += (-a * 0.9 - lean * 130.0 - lv * 11.0) * dt; lean += lv * dt; sv += (a.abs() * 0.0085 - sq * 150.0 - sv * 13.0) * dt; sq += sv * dt;
            swv += (-a * 2.4 - (hv + 0.0) * 2.0 - sw * 260.0 - swv * 7.0) * dt; sw += swv * dt; nod += (nd - nod) * dt * 9.0; tilt += (tl - tilt) * dt * 9.0; }
        let mut pm = Pixmap::new((w * s) as u32, (h * s) as u32).unwrap(); pm.fill(Color::from_rgba8(91, 127, 166, 255));
        bot.draw(&mut cv, At { body: b, head: hd, nod, tilt, lean: lean.clamp(-9.0, 9.0), sway: sw.clamp(-32.0, 32.0), squash: sq.clamp(-0.05, 0.10), drive: x * if b < 0.0 { -1.0 } else { 1.0 } }, s, (10.0 + x, 18.0), &mut pm);
        pm.save_png(format!("{out}/film-{f:03}.png")).unwrap(); }
    println!("ends at {x:.1}, facing {b:.0}");
}
fn main() {
    let out = std::env::args().nth(1).unwrap();
    if out == "bench" { let mut b = Bot::new(true); let mut c: std::collections::BTreeMap<usize, (usize, usize)> = Default::default(); for m in &b.m { let e = c.entry(m.group).or_default(); e.0 += m.t.len(); e.1 += m.v.len(); } println!("triangles, points by part {c:?}, meshes {}", b.m.len());
        for ss in [1, 2] { let mut cv = Canvas::new(320, 280, ss); let mut pm = Pixmap::new(320, 280).unwrap(); let t = std::time::Instant::now(); for i in 0..480 { pm.fill(Color::TRANSPARENT); b.draw(&mut cv, turned(i as f32 * 0.75), 2.0, (20.0, 18.0), &mut pm); } println!("scale 2, {ss}x{ss} samples: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 480.0); unsafe { let t = T; println!("  points {:.2}, lighting {:.2}, faces {:.2}, outline {:.2}, clear {:.2}, smooth {:.2}", t[0]/0.48, t[1]/0.48, t[2]/0.48, t[3]/0.48, t[4]/0.48, t[5]/0.48); T = [0.0; 8]; } } return; }
    let mut old = Pixmap::new(640, 560).unwrap(); robot::draw_robot(&mut old, &pose(Expression::Idle), 4.0); old.save_png(format!("{out}/old.png")).unwrap();
    for s in [1.0, 2.0] { let mut p = Pixmap::new((160.0 * s) as u32, (140.0 * s) as u32).unwrap(); let t = std::time::Instant::now(); for _ in 0..240 { p.fill(Color::TRANSPARENT); robot::draw_robot(&mut p, &pose(Expression::Idle), s); } println!("today, flat, at scale {s}: {:.2} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 240.0); }
    film(&mut Bot::new(true), &out);
    for (n, tracks) in [("belt", false), ("tracks", true)] { let mut b = Bot::new(tracks); println!("{n}: {} triangles", b.m.iter().map(|m| m.t.len()).sum::<usize>());
        for d in [0, 30, 60, 90, 135, 180, 225, 315] { one(&mut b, turned(d as f32), 4.0, 3).save_png(format!("{out}/{n}-{d}.png")).unwrap(); }
        for s in [1.0, 2.0] { let (w, h) = ((160.0 * s) as u32, (140.0 * s) as u32); let mut cv = Canvas::new(w as usize, h as usize, 2); let mut pm = Pixmap::new(w, h).unwrap(); let t = std::time::Instant::now(); for i in 0..240 { pm.fill(Color::TRANSPARENT); b.draw(&mut cv, turned(i as f32 * 1.5), s, (20.0, 18.0), &mut pm); } println!("{n} at scale {s}: {:.2} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 240.0); } }
}
