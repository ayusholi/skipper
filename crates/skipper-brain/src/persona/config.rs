//! Who he is: `assets/persona.toml`.

use serde::Deserialize;

use super::mood::Levels;

const BUILTIN: &str = include_str!("../../assets/persona.toml");

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Traits {
    pub decisiveness: f32,
    pub deadpan: f32,
    pub protectiveness: f32,
    pub talkativeness: f32,
}

/// Seconds before a behaviour may happen again.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cooldowns {
    pub face_only: i64,
    pub quip: i64,
    pub nudge: i64,
    pub offer_action: i64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub half_life_minutes: u32,
    pub traits: Traits,
    pub baseline: Levels,
    pub cooldown_seconds: Cooldowns,
}

impl Config {
    /// Compiled in, and checked by the tests, so it can't be wrong at run time.
    pub fn builtin() -> Config {
        toml::from_str(BUILTIN).expect("assets/persona.toml is part of the build")
    }
}
