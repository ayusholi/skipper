//! What he has learned about the user: muted topics, which nudges get taken up,
//! and how much trust that adds up to. All in SQLite.

use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Result, params};

/// Trust starts here, creeps up on a yes and drops faster on a no.
const TRUST_START: f32 = 0.5;
const TRUST_UP: f32 = 0.03;
const TRUST_DOWN: f32 = 0.05;

/// Things the user can ask him to stop raising. Their own reminders aren't one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    Breaks,
    Apps,
    Greetings,
    Chatter,
    /// The question he asks once a day.
    Questions,
    /// Being in the wrong app during focus.
    Drifting,
}

impl Topic {
    pub fn parse(words: &str) -> Option<Topic> {
        Some(match words.trim() {
            "breaks" | "break" | "taking breaks" | "taking a break" => Topic::Breaks,
            "apps" | "app" | "closing apps" | "open apps" | "idle apps" => Topic::Apps,
            "greetings" | "greeting" | "greeting me" => Topic::Greetings,
            "chatter" | "talking" | "jokes" | "quips" => Topic::Chatter,
            "questions" | "question" | "asking questions" | "the daily question" => {
                Topic::Questions
            }
            "drifting" | "drift" | "distractions" | "focus" => Topic::Drifting,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Topic::Breaks => "breaks",
            Topic::Apps => "apps",
            Topic::Greetings => "greetings",
            Topic::Chatter => "chatter",
            Topic::Questions => "questions",
            Topic::Drifting => "drifting",
        }
    }
}

pub fn mute(db: &Connection, topic: Topic, until: Timestamp) -> Result<()> {
    db.execute(
        "INSERT INTO muted (topic, until) VALUES (?1, ?2)
         ON CONFLICT (topic) DO UPDATE SET until = ?2",
        params![topic.name(), until.as_second()],
    )?;
    Ok(())
}

pub fn is_muted(db: &Connection, topic: Topic, now: Timestamp) -> Result<bool> {
    let until: Option<i64> = db
        .query_row(
            "SELECT until FROM muted WHERE topic = ?1",
            [topic.name()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(until.is_some_and(|until| now.as_second() < until))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NudgeKind {
    Break,
    App,
}

impl NudgeKind {
    fn name(self) -> &'static str {
        match self {
            NudgeKind::Break => "break",
            NudgeKind::App => "app",
        }
    }
}

/// Count a nudge as taken up or brushed off, and adjust trust.
pub fn record(db: &Connection, kind: NudgeKind, accepted: bool, now: Timestamp) -> Result<()> {
    db.execute(
        "INSERT INTO nudge_log (at, kind, accepted) VALUES (?1, ?2, ?3)",
        params![now.as_second(), kind.name(), accepted],
    )?;
    db.execute(
        "INSERT INTO nudges (kind, accepted, dismissed) VALUES (?1, ?2, ?3)
         ON CONFLICT (kind) DO UPDATE SET
             accepted = accepted + ?2, dismissed = dismissed + ?3",
        params![kind.name(), i64::from(accepted), i64::from(!accepted)],
    )?;
    let change = if accepted { TRUST_UP } else { -TRUST_DOWN };
    let trust = (trust(db)? + change).clamp(0.0, 1.0);
    set_meta(db, "trust", &trust.to_string())
}

/// (accepted, dismissed)
pub fn tally(db: &Connection, kind: NudgeKind) -> Result<(u32, u32)> {
    let found = db
        .query_row(
            "SELECT accepted, dismissed FROM nudges WHERE kind = ?1",
            [kind.name()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(found.unwrap_or((0, 0)))
}

pub fn trust(db: &Connection) -> Result<f32> {
    Ok(meta(db, "trust")?
        .and_then(|v| v.parse().ok())
        .unwrap_or(TRUST_START))
}

pub fn meta(db: &Connection, key: &str) -> Result<Option<String>> {
    db.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .optional()
}

pub fn set_meta(db: &Connection, key: &str, value: &str) -> Result<()> {
    db.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = ?2",
        [key, value],
    )?;
    Ok(())
}
