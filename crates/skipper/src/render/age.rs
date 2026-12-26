//! Old paint: faded, streaked, and rusted through where the weather gets at it.

use tiny_skia::{ColorU8, Pixmap, Transform};

type Rgb = [f32; 3];

const CHALK: Rgb = [208.0, 176.0, 112.0];
const GRIME: Rgb = [104.0, 72.0, 40.0];
const PRIMER: Rgb = [222.0, 200.0, 150.0];
const STAIN: Rgb = [140.0, 82.0, 38.0];
const DEEP: Rgb = [72.0, 40.0, 25.0];
const MID: Rgb = [118.0, 64.0, 34.0];
const FRESH: Rgb = [166.0, 94.0, 46.0];
const STEEL: Rgb = [128.0, 122.0, 114.0];

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xffff) as f32 / 65535.0
}

/// Smooth, 0 to 1, about one bump to each unit.
pub fn noise(x: f32, y: f32, seed: u32) -> f32 {
    // The library's `floor` is a slow call without SSE4.
    let down = |v: f32| v as i32 - i32::from(v < 0.0);
    let (xi, yi) = (down(x), down(y));
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (ease(x - xi as f32), ease(y - yi as f32));
    let at = |i: i32, j: i32| hash(xi + i, yi + j, seed);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(mix(at(0, 0), at(1, 0), u), mix(at(0, 1), at(1, 1), u), v)
}

/// The same with finer and finer bumps on it.
pub fn cloud(x: f32, y: f32, seed: u32) -> f32 {
    let (mut sum, mut size, mut fine) = (0.0, 0.5, 1.0);
    for i in 0..4 {
        sum += noise(x * fine, y * fine, seed + i) * size;
        (size, fine) = (size * 0.5, fine * 2.1);
    }
    sum / 0.9375
}

/// From 0 at `a` to 1 at `b`, eased.
fn step(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// 1 at `d` = 0, fading out over about `over`.
pub fn near(d: f32, over: f32) -> f32 {
    (-(d.max(0.0)) / over).exp()
}

/// A value for each px of a picture, worked out once and then looked up.
struct Field {
    size: (usize, usize),
    of: Vec<f32>,
}

impl Field {
    /// `f` gets the px and the logical place it shows.
    fn new(pm: &Pixmap, ts: Transform, mut f: impl FnMut(usize, f32, f32) -> f32) -> Field {
        let size = (pm.width() as usize, pm.height() as usize);
        let of = (0..size.0 * size.1).map(|i| {
            let (x, y) = place(i, size.0, ts);
            f(i, x, y)
        });
        Field {
            size,
            of: of.collect(),
        }
    }

    /// The value `(x, y)` px from px `i`, or at the edge nearest to that.
    fn from(&self, i: usize, x: f32, y: f32) -> f32 {
        let ((w, h), at) = (self.size, (i % self.size.0, i / self.size.0));
        let to = |v: usize, by: f32, n: usize| ((v as f32 + by + 0.5).max(0.0) as usize).min(n - 1);
        self.of[to(at.1, y, h) * w + to(at.0, x, w)]
    }
}

fn place(i: usize, wide: usize, ts: Transform) -> (f32, f32) {
    let x = ((i % wide) as f32 + 0.5 - ts.tx) / ts.sx;
    (x, ((i / wide) as f32 + 0.5 - ts.ty) / ts.sy)
}

/// The paint in `pm`, weathered. `wear`: how hard the weather is on a spot, about 0
/// (sheltered) to 1 (rusted through). `age`: from 0, looked after, to 1, left outside for years.
pub fn aged(pm: &mut Pixmap, ts: Transform, seed: u32, age: f32, wear: impl Fn(f32, f32) -> f32) {
    let (wide, fine) = (pm.width() as usize, ts.sx);
    // How far the rust has got, 0 being the lip of the paint.
    let eaten = Field::new(pm, ts, |_, x, y| {
        let rough = 0.62 * cloud(x * 0.085, y * 0.07, seed);
        let rough = rough + 0.38 * cloud(x * 0.3, y * 0.26, seed + 9);
        rough + 0.62 * wear(x, y) - 0.98 + 0.12 * age
    });
    // How high the surface is: paint, pitted rust below it, and shallow dents in both.
    let high = Field::new(pm, ts, |i, x, y| {
        let dents = (0.9 + 1.4 * age) * cloud(x * 0.045, y * 0.05, seed + 95);
        match step(-0.02, 0.012, eaten.of[i]) {
            0.0 => 1.0 + dents,
            into => {
                let pits = cloud(x * 0.55, y * 0.55, seed + 90) * 1.5;
                1.0 - into * (0.75 + 0.55 * (pits - 0.75)) + dents
            }
        }
    });
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let (x, y) = place(i, wide, ts);
        let c = px.demultiply();
        let mut now = [c.red(), c.green(), c.blue()].map(f32::from);
        // Bleached by the sun, more in some places.
        let sun = step(0.4, 0.8, cloud(x * 0.05, y * 0.05, seed + 20));
        now = mix(now, CHALK, (0.26 + 0.4 * sun) * age);
        // Dirt the rain has drawn down.
        let run = noise(x * 0.55, y * 0.045, seed + 30) * 0.65;
        let run = run + noise(x * 1.3, y * 0.08, seed + 31) * 0.35;
        now = mix(now, GRIME, 0.34 * age * step(0.52, 0.85, run));
        let grain = noise(x * 2.3, y * 2.3, seed + 40) - 0.5;
        now = now.map(|v| v + grain * (5.0 + 7.0 * age));

        // Rust the rain has washed down from what's above.
        let wander = (noise(x * 0.9, y * 0.12, seed + 80) - 0.5) * 1.6;
        let mut stain = 0.0_f32;
        for down in [1.5, 3.5, 6.0, 9.0] {
            let from = eaten.from(i, wander * fine, -down * fine);
            stain = stain.max(step(-0.01, 0.08, from) * (1.0 - down / 11.0));
        }
        if stain > 0.0 {
            let thin = 0.35 + 0.65 * step(0.35, 0.7, noise(x * 1.1, y * 0.05, seed + 81));
            now = mix(now, STAIN, 0.62 * stain * thin);
        }
        let r = eaten.of[i];
        now = mix(now, PRIMER, 0.5 * step(-0.03, -0.014, r));
        if r > -0.012 {
            let deep = cloud(x * 0.19, y * 0.17, seed + 50) + 0.6 * r;
            let rust = mix(FRESH, MID, step(0.34, 0.5, deep));
            let rust = mix(rust, DEEP, step(0.52, 0.78, deep));
            let speck = noise(x * 1.7, y * 1.7, seed + 60);
            let rust = mix(rust, FRESH, 0.35 * step(0.72, 0.9, speck));
            let bare = step(0.60, 0.68, cloud(x * 0.17, y * 0.17, seed + 70));
            let rust = mix(rust, STEEL, 0.75 * bare * step(0.06, 0.13, r));
            now = mix(now, rust, step(-0.012, 0.006, r));
        }
        // What slopes toward the lamp is lighter.
        let slope = high.of[i] - high.from(i, -0.42 * fine, -0.62 * fine);
        let light = (1.0 + 0.62 * slope).clamp(0.45, 1.5);
        let [r, g, b] = now.map(|v| (v * light).clamp(0.0, 255.0) as u8);
        *px = ColorU8::from_rgba(r, g, b, c.alpha()).premultiply();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Color;

    #[test]
    fn rust_gathers_where_the_weather_gets_at_it() {
        let rusty = |wear: f32| {
            let mut pm = Pixmap::new(160, 160).unwrap();
            pm.fill(Color::from_rgba8(217, 165, 49, 255));
            aged(&mut pm, Transform::from_scale(2.0, 2.0), 7, 1.0, |_, _| {
                wear
            });
            // Paint is far lighter than rust.
            let dark = pm.pixels().iter().filter(|p| p.red() < 170).count();
            assert!(pm.pixels().iter().all(|p| p.alpha() == 255));
            dark as f32 / 25600.0
        };
        let (sheltered, half, open) = (rusty(0.0), rusty(0.6), rusty(1.15));
        assert!(sheltered < 0.15 && open > 0.7, "{sheltered} {open}");
        assert!(sheltered < half && half < open, "{half}");
    }

    #[test]
    fn the_same_side_always_ages_the_same() {
        let side = || {
            let mut pm = Pixmap::new(40, 30).unwrap();
            pm.fill(Color::from_rgba8(217, 165, 49, 255));
            let ts = Transform::from_scale(2.0, 2.0).pre_translate(-18.0, -28.0);
            aged(&mut pm, ts, 7, 0.5, |x, _| near(x - 18.0, 5.0));
            pm
        };
        assert!(side() == side());
    }
}
