//! Four numbers from 0 to 1 that drift back to where they usually sit.

use jiff::Timestamp;
use serde::Deserialize;

/// A mood, a baseline, or a change to either.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Levels {
    pub energy: f32,
    pub irritation: f32,
    pub pride: f32,
    pub concern: f32,
}

impl Levels {
    fn combine(self, other: Levels, f: impl Fn(f32, f32) -> f32) -> Levels {
        let keep = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        Levels {
            energy: keep(f(self.energy, other.energy)),
            irritation: keep(f(self.irritation, other.irritation)),
            pride: keep(f(self.pride, other.pride)),
            concern: keep(f(self.concern, other.concern)),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Mood {
    levels: Levels,
    /// When `levels` was true.
    at: Option<Timestamp>,
    baseline: Levels,
    half_life_seconds: f32,
}

impl Mood {
    pub fn new(baseline: Levels, half_life_minutes: u32) -> Mood {
        Mood {
            levels: baseline,
            at: None,
            baseline,
            half_life_seconds: half_life_minutes.max(1) as f32 * 60.0,
        }
    }

    /// Pick up where a saved mood left off.
    pub fn restore(&mut self, levels: Levels, at: Timestamp) {
        self.levels = levels.combine(levels, |v, _| v);
        self.at = Some(at);
    }

    /// The mood as it stands at `now`.
    pub fn at(&self, now: Timestamp) -> Levels {
        let elapsed = self
            .at
            .map_or(0, |then| (now.as_second() - then.as_second()).max(0));
        let left = 0.5f32.powf(elapsed as f32 / self.half_life_seconds);
        self.levels
            .combine(self.baseline, |v, home| home + (v - home) * left)
    }

    pub fn shift(&mut self, change: Levels, now: Timestamp) {
        self.levels = self.at(now).combine(change, |v, d| v + d);
        self.at = Some(now);
    }
}
