//! Waking up and going to sleep. He switches on and off like an old tube
//! screen: a dot that stretches into a line and opens into the robot, and back.
//! Pure timing, plus the glow drawn over him; time comes in from outside.

use std::f32::consts::PI;
use std::time::{Duration, Instant};

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap};

use super::paint::{GLOW, rgb, with_alpha};
use super::robot::figure_ts;

/// How long switching on takes, dot to hop.
pub const WAKE: Duration = Duration::from_millis(1500);
/// How long dozing off and switching off takes, until the window can go.
pub const SLEEP: Duration = Duration::from_millis(2100);
/// Waking: his eyes stay shut until about here.
pub const EYES_SHUT: Duration = Duration::from_millis(950);

/// Height of the line, as a share of full height.
const LINE: f32 = 0.03;
/// Glow dot radius, logical px.
const DOT: f32 = 3.5;
/// The glow is a thin line at most this tall (half height, logical px).
const LINE_HALF: f32 = 2.5;
/// Where he grows from and shrinks to, logical px in the 120×120 figure box (add
/// the inset for the window).
pub const CENTRE: (f32, f32) = (60.0, 62.0);
/// How far he nods off, logical px.
const SINK: f32 = 3.0;
/// The little hop once he's awake, logical px.
const HOP: f32 = 3.0;
const CORE: Color = rgb(0xe8, 0xff, 0xf8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Waking,
    Sleeping,
}

#[derive(Clone, Copy, Debug)]
pub struct Power {
    pub phase: Phase,
    start: Instant,
}

/// One frame of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// How big he's drawn about [`CENTRE`]: (1, 1) is normal size.
    pub scale: (f32, f32),
    /// Brightness of the glowing dot or line over him, 0..=1.
    pub glow: f32,
    /// Extra vertical offset, logical px (+ = down).
    pub bob: f32,
}

impl Look {
    pub const NORMAL: Look = Look {
        scale: (1.0, 1.0),
        glow: 0.0,
        bob: 0.0,
    };
}

impl Power {
    pub fn waking(now: Instant) -> Power {
        Power {
            phase: Phase::Waking,
            start: now,
        }
    }

    pub fn sleeping(now: Instant) -> Power {
        Power {
            phase: Phase::Sleeping,
            start: now,
        }
    }

    pub fn done(&self, now: Instant) -> bool {
        let length = match self.phase {
            Phase::Waking => WAKE,
            Phase::Sleeping => SLEEP,
        };
        now.saturating_duration_since(self.start) >= length
    }

    pub fn look(&self, now: Instant) -> Look {
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        match self.phase {
            Phase::Waking => waking(t),
            Phase::Sleeping => sleeping(t),
        }
    }
}

/// Share of the way from `a` to `b` that `t` is, 0..=1.
fn part(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

fn ease_out(u: f32) -> f32 {
    1.0 - (1.0 - u).powi(3)
}

fn ease_in(u: f32) -> f32 {
    u * u * u
}

fn ease_in_out(u: f32) -> f32 {
    0.5 - 0.5 * (PI * u).cos()
}

/// Overshoots a little before settling at 1.
fn ease_out_back(u: f32) -> f32 {
    let c = 1.7;
    1.0 + (c + 1.0) * (u - 1.0).powi(3) + c * (u - 1.0).powi(2)
}

fn waking(t: f32) -> Look {
    let lerp = |a: f32, b: f32, u: f32| a + (b - a) * u;
    if t < 0.18 {
        // A dot lights up.
        Look {
            scale: (0.0, 0.0),
            glow: ease_out(part(t, 0.0, 0.18)),
            bob: 0.0,
        }
    } else if t < 0.38 {
        // It stretches into a line.
        Look {
            scale: (ease_out(part(t, 0.18, 0.38)), LINE),
            glow: 1.0,
            bob: 0.0,
        }
    } else if t < 0.68 {
        // The line opens up into him.
        let u = part(t, 0.38, 0.68);
        Look {
            scale: (1.0, lerp(LINE, 1.0, ease_out_back(u))),
            glow: 1.0 - ease_out(u),
            bob: 0.0,
        }
    } else {
        // Eyes open (the face does that), then a small hop.
        let hop = part(t, 1.0, 1.3);
        let bob = if hop < 1.0 {
            -HOP * (PI * hop).sin()
        } else {
            0.0
        };
        Look {
            bob,
            ..Look::NORMAL
        }
    }
}

fn sleeping(t: f32) -> Look {
    if t < 1.1 {
        // Eyes shut, nodding off.
        Look {
            bob: SINK * ease_in_out(part(t, 0.0, 1.1)),
            ..Look::NORMAL
        }
    } else if t < 1.35 {
        // The picture collapses into a bright line.
        let u = ease_in(part(t, 1.1, 1.35));
        Look {
            scale: (1.0, 1.0 - (1.0 - LINE) * u),
            glow: u,
            bob: SINK,
        }
    } else if t < 1.6 {
        // The line shrinks to a dot.
        Look {
            scale: (1.0 - ease_in(part(t, 1.35, 1.6)), LINE),
            glow: 1.0,
            bob: SINK,
        }
    } else {
        // The dot blips once and fades out.
        let u = part(t, 1.6, 2.0);
        let blip = (PI * part(t, 1.6, 1.72)).sin() * 0.6;
        Look {
            scale: (0.0, 0.0),
            glow: ((1.0 - u) + blip).min(1.6),
            bob: SINK,
        }
    }
}

/// The glowing dot or line, over whatever is drawn of him. `size` is the
/// figure box in logical px (120), `scale` physical px per logical px.
pub fn draw_glow(pm: &mut Pixmap, look: &Look, size: f32, scale: f32) {
    if look.glow <= 0.0 {
        return;
    }
    let (sx, sy) = look.scale;
    let half_w = (sx * size * 0.42).max(DOT);
    let half_h = (sy * size * 0.42).clamp(DOT * 0.5, LINE_HALF);
    // A dot is round; a line is flat.
    let half_h = if sx <= 0.0 { DOT } else { half_h };
    let (cx, cy) = CENTRE;
    let ts = figure_ts(scale);
    // A soft halo, then a hot core. A blip brighter than 1 grows the halo.
    let layers = [
        (2.6 * look.glow.max(1.0), GLOW, 0.25),
        (1.0, GLOW, 0.8),
        (0.45, CORE, 1.0),
    ];
    for (grow, colour, alpha) in layers {
        let w = half_w
            * if grow > 1.0 {
                1.0 + (grow - 1.0) * 0.2
            } else {
                grow
            };
        let h = half_h * grow;
        let Some(oval) = tiny_skia::Rect::from_ltrb(cx - w, cy - h, cx + w, cy + h)
            .and_then(PathBuilder::from_oval)
        else {
            continue;
        };
        let mut paint = Paint::default();
        paint.set_color(with_alpha(colour, (alpha * look.glow).clamp(0.0, 1.0)));
        paint.anti_alias = true;
        pm.fill_path(&oval, &paint, FillRule::Winding, ts, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: &Power, start: Instant, ms: u64) -> Look {
        p.look(start + Duration::from_millis(ms))
    }

    #[test]
    fn waking_starts_as_a_dot_and_ends_full_size() {
        let t0 = Instant::now();
        let p = Power::waking(t0);
        let first = at(&p, t0, 0);
        assert_eq!(first.scale, (0.0, 0.0));
        assert!(at(&p, t0, 150).glow > 0.8, "the dot is lit");
        let line = at(&p, t0, 300);
        assert!(line.scale.0 > 0.5 && line.scale.1 < 0.1, "{line:?}");
        assert!(at(&p, t0, 600).scale.1 > 0.9, "opening up");
        let end = at(&p, t0, 1500);
        assert_eq!(end, Look::NORMAL);
        assert!(!p.done(t0 + Duration::from_millis(1400)));
        assert!(p.done(t0 + WAKE));
    }

    #[test]
    fn he_hops_once_awake() {
        let t0 = Instant::now();
        let p = Power::waking(t0);
        assert!(at(&p, t0, 1150).bob < -2.0);
        assert_eq!(at(&p, t0, 1400).bob, 0.0);
    }

    #[test]
    fn sleeping_nods_off_then_switches_off_to_a_dot() {
        let t0 = Instant::now();
        let p = Power::sleeping(t0);
        assert_eq!(at(&p, t0, 0), Look::NORMAL);
        let dozing = at(&p, t0, 1000);
        assert!(dozing.bob > 2.0 && dozing.scale == (1.0, 1.0), "{dozing:?}");
        let line = at(&p, t0, 1349);
        assert!(line.scale.1 < 0.1 && line.glow > 0.9, "{line:?}");
        let dot = at(&p, t0, 1650);
        assert_eq!(dot.scale, (0.0, 0.0));
        assert!(dot.glow > 1.0, "the blip: {dot:?}");
        assert!(at(&p, t0, 2000).glow < 0.05, "faded out");
        assert!(!p.done(t0 + Duration::from_millis(2000)));
        assert!(p.done(t0 + SLEEP));
    }

    #[test]
    fn glow_draws_something_only_when_lit() {
        let mut pm = Pixmap::new(160, 140).unwrap();
        draw_glow(&mut pm, &Look::NORMAL, 120.0, 1.0);
        assert!(pm.pixels().iter().all(|p| p.alpha() == 0));
        let dot = Look {
            scale: (0.0, 0.0),
            glow: 1.0,
            bob: 0.0,
        };
        draw_glow(&mut pm, &dot, 120.0, 1.0);
        let centre = pm.pixel(80, 82).unwrap();
        assert!(centre.alpha() > 200, "{centre:?}");
        assert_eq!(pm.pixel(5, 5).unwrap().alpha(), 0);
    }
}
