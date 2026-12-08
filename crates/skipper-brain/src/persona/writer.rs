//! The words. A `LineWriter` never decides whether to speak, only what is said.

use super::bank::Bank;
use super::event::Event;
use super::mood::Levels;
use super::picker::Picker;

/// Irritated or proud enough for it to show in what he says.
pub const IRRITATED: f32 = 0.45;
pub const PROUD: f32 = 0.55;

pub struct LineRequest<'a> {
    pub event: Event,
    pub sass: u8,
    pub mood: Levels,
    pub vars: &'a [(&'a str, &'a str)],
    /// Something serious: plain and kind, whatever the sass level.
    pub plain: bool,
}

/// The seam where a language model plugs in later.
pub trait LineWriter: Send {
    fn write(&mut self, request: &LineRequest<'_>) -> Option<String>;
}

/// Lines from the quip bank.
pub struct QuipWriter(Picker);

impl QuipWriter {
    pub fn new(bank: Bank, seed: u64) -> QuipWriter {
        QuipWriter(Picker::new(bank, seed))
    }
}

impl LineWriter for QuipWriter {
    fn write(&mut self, r: &LineRequest<'_>) -> Option<String> {
        let sass = if r.plain { 0 } else { r.sass };
        // Sass 0 is polite whatever the mood.
        if sass > 0 {
            let bank = self.0.bank();
            let moody = if r.mood.irritation >= IRRITATED {
                bank.sharp(r.event)
            } else if r.mood.pride >= PROUD {
                bank.smug(r.event)
            } else {
                &[]
            }
            .to_vec();
            if let Some(line) = self.0.choose(&moody, r.vars) {
                return Some(line);
            }
        }
        let usual = self.0.bank().lines(r.event, sass).to_vec();
        self.0.choose(&usual, r.vars)
    }
}
