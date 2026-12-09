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
use writer::{IRRITATED, LineRequest, LineWriter, PROUD, QuipWriter};

/// Smaller than any real difference between scores.
const TIE_BREAK: f32 = 0.001;
const CONCERNED: f32 = 0.45;
const DRAINED: f32 = 0.15;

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
        }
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
        } else if m.irritation >= IRRITATED {
            Face::Annoyed
        } else if m.pride >= PROUD {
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
