//! Skipper's behaviour engine: who he is, how he feels, and what he does about
//! things. It decides whether and when to act; a `LineWriter` only finds words.
//!
//! Deterministic apart from a small random tie-break, and time is always passed
//! in, so it can be tested with a fake clock.

pub mod appraisal;
pub mod bank;
mod behaviour;
pub mod config;
mod drives;
pub mod event;
pub mod mood;
mod picker;
pub mod relationship;
pub mod routine;
pub mod writer;

use std::collections::HashMap;

use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

pub use behaviour::{Behaviour, Context, Decision, Stimulus};
pub use config::Config;

use appraisal::Appraisal;
use mood::{Levels, Mood};
use writer::{IRRITATED, LineRequest, LineWriter, QuipWriter};

/// Smaller than any real difference between scores.
const TIE_BREAK: f32 = 0.001;
const CONCERNED: f32 = 0.45;
const DRAINED: f32 = 0.15;

/// Picked up this often within `ROUGH_WINDOW` seconds is being tossed about.
const ROUGH_DRAGS: usize = 4;
const ROUGH_WINDOW: i64 = 60;
/// Seconds he wears a cross face, whatever caused it. Never saved: a restart
/// finds him friendly. The irritation itself fades slowly and only sharpens words.
const HUFF: i64 = 10;
/// Seconds he smiles after something is done. The rest of the time it's the smirk.
const CHEER: i64 = 10;

/// How freely an action may be taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Auto,
    /// Only with the user's yes, given for this very action.
    Confirm,
    Never,
}

pub fn may_act(risk: Risk, confirmed: bool) -> bool {
    match risk {
        Risk::Auto => true,
        Risk::Confirm => confirmed,
        Risk::Never => false,
    }
}

pub struct Persona {
    config: Config,
    mood: Mood,
    appraisals: appraisal::Table,
    writer: Box<dyn LineWriter>,
    /// When each kind of behaviour last happened, for its cooldown.
    last: HashMap<Behaviour, Timestamp>,
    /// When he was picked up lately.
    drags: Vec<Timestamp>,
    huff_until: Option<Timestamp>,
    cheer_until: Option<Timestamp>,
    rng: fastrand::Rng,
}

impl Persona {
    pub fn new(config: Config, seed: u64) -> Persona {
        Persona {
            config,
            mood: Mood::new(config.baseline, config.half_life_minutes),
            appraisals: appraisal::Table::builtin(),
            writer: Box::new(QuipWriter::new(bank::Bank::builtin(), seed)),
            last: HashMap::new(),
            drags: Vec::new(),
            huff_until: None,
            cheer_until: None,
            rng: fastrand::Rng::with_seed(seed),
        }
    }

    pub fn mood(&self, now: Timestamp) -> Levels {
        self.mood.at(now)
    }

    /// Moves the mood by `change`, as when an activity finishes.
    pub fn shift_mood(&mut self, change: Levels, now: Timestamp) {
        self.mood.shift(change, now);
    }

    pub fn appraise(&mut self, what: Appraisal, now: Timestamp) {
        if let Some(change) = self.appraisals.get(what) {
            self.mood.shift(change, now);
            if change.irritation > 0.0 && self.mood.at(now).irritation >= IRRITATED {
                self.huff(now);
            }
            // A hello is welcome, but nothing got done.
            if change.pride > 0.0 && what != Appraisal::Welcomed {
                self.cheer(now);
            }
        }
    }

    /// He's been picked up. Once is nothing; again and again earns a short huff.
    pub fn dragged(&mut self, now: Timestamp) {
        self.drags
            .retain(|t| now.as_second() - t.as_second() < ROUGH_WINDOW);
        self.drags.push(now);
        if self.drags.len() >= ROUGH_DRAGS {
            self.huff(now);
            self.drags.clear();
        }
    }

    fn huff(&mut self, now: Timestamp) {
        self.huff_until = Timestamp::from_second(now.as_second() + HUFF).ok();
    }

    /// Something just got done.
    pub fn cheer(&mut self, now: Timestamp) {
        self.cheer_until = Timestamp::from_second(now.as_second() + CHEER).ok();
    }

    pub fn huffing(&self, now: Timestamp) -> bool {
        self.huff_until.is_some_and(|until| now < until)
    }

    /// Every behaviour open to this event and what it scores.
    pub fn scores(&self, s: Stimulus, ctx: Context, now: Timestamp) -> Vec<(Behaviour, f32)> {
        let mood = self.mood.at(now);
        behaviour::scores(s, ctx, &self.config, mood, &self.last, now)
    }

    /// The highest score wins, and its cooldown starts.
    pub fn decide(&mut self, s: Stimulus, ctx: Context, now: Timestamp) -> Behaviour {
        self.deliberate(s, ctx, now).winner
    }

    /// `decide`, with the working shown.
    pub fn deliberate(&mut self, s: Stimulus, ctx: Context, now: Timestamp) -> Decision {
        let mut ranked = self.scores(s, ctx, now);
        let mut best = (Behaviour::StayQuiet, f32::MIN);
        for &(behaviour, score) in &ranked {
            // Nothing to say it with yet.
            if behaviour == Behaviour::LlmSay {
                continue;
            }
            let score = score + self.rng.f32() * TIE_BREAK;
            if score > best.1 {
                best = (behaviour, score);
            }
        }
        let winner = best.0;
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mood = self.mood.at(now);
        let why = behaviour::reason(winner, &ranked, s, ctx, &self.config, mood, &self.last, now);
        // What can't be held back doesn't hold anything else back either.
        if !s.always() {
            self.last.insert(winner, now);
        }
        Decision {
            winner,
            ranked,
            why,
        }
    }

    pub fn line(
        &mut self,
        event: event::Event,
        sass: u8,
        vars: &[(&str, &str)],
        plain: bool,
        now: Timestamp,
    ) -> Option<String> {
        self.writer.write(&LineRequest {
            event,
            sass,
            mood: self.mood.at(now),
            vars,
            plain,
        })
    }

    /// The face that goes with how he feels.
    pub fn face(&self, now: Timestamp) -> skipper_protocol::Mood {
        use skipper_protocol::Mood as Face;
        let m = self.mood.at(now);
        if m.concern >= CONCERNED {
            Face::Alert
        } else if self.huffing(now) {
            Face::Annoyed
        } else if self.cheer_until.is_some_and(|until| now < until) {
            Face::Pleased
        } else if m.energy < DRAINED {
            Face::Sleeping
        } else {
            Face::Idle
        }
    }

    /// The same, in a word or two.
    pub fn feeling(&self, now: Timestamp) -> &'static str {
        use skipper_protocol::Mood as Face;
        match self.face(now) {
            Face::Alert => "concerned",
            Face::Annoyed => "irritated",
            Face::Pleased => "pleased with myself",
            Face::Sleeping => "low on power",
            Face::Idle | Face::Thinking => "steady",
        }
    }

    pub fn save(&self, db: &Connection, now: Timestamp) -> rusqlite::Result<()> {
        let m = self.mood.at(now);
        db.execute(
            "INSERT OR REPLACE INTO mood (id, energy, irritation, pride, concern, saved_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)",
            params![m.energy, m.irritation, m.pride, m.concern, now.as_second()],
        )?;
        Ok(())
    }

    pub fn load(&mut self, db: &Connection) -> rusqlite::Result<()> {
        let saved = db
            .query_row(
                "SELECT energy, irritation, pride, concern, saved_at FROM mood WHERE id = 1",
                [],
                |r| {
                    let levels = Levels {
                        energy: r.get(0)?,
                        irritation: r.get(1)?,
                        pride: r.get(2)?,
                        concern: r.get(3)?,
                    };
                    Ok((levels, r.get::<_, i64>(4)?))
                },
            )
            .optional()?;
        if let Some((levels, at)) = saved
            && let Ok(at) = Timestamp::from_second(at)
        {
            self.mood.restore(levels, at);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
