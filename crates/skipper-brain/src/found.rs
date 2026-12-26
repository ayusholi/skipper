//! Things that look like tasks, noticed in mail and (later) elsewhere. They only become
//! tasks when the user says so.

use jiff::Timestamp;
use rusqlite::{Connection, Result, params};

use crate::tasks::Task;

pub const MAIL: &str = "mail";
/// Unanswered this often, it isn't brought up again.
const ASK_LIMIT: i64 = 3;

/// Words in a subject that ask something of the reader...
const ASKS: [&str; 26] = [
    "action required",
    "action needed",
    "invoice",
    "bill",
    "overdue",
    "deadline",
    "due",
    "expires",
    "expiring",
    "renew",
    "renewal",
    "interview",
    "appointment",
    "assessment",
    "application",
    "contract",
    "sign",
    "signature",
    "rsvp",
    "respond",
    "reply",
    "urgent",
    "submit",
    "confirm",
    "reminder",
    "re",
];
/// ...and those that give away an advert, a receipt or a login code.
const NOISE: [&str; 14] = [
    "sale",
    "off",
    "newsletter",
    "digest",
    "webinar",
    "receipt",
    "discount",
    "deal",
    "deals",
    "code",
    "received",
    "paid",
    "unsubscribe",
    "successful",
];

/// The task in a mail, going by its subject line. A plain word match, so it misses some;
/// `shortcut:` rules only, swap in a language model when there is one.
pub fn in_mail(sender: &str, subject: &str) -> Option<String> {
    let words: Vec<String> = subject
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let line = format!(" {} ", words.join(" "));
    let has = |list: &[&str]| list.iter().any(|w| line.contains(&format!(" {w} ")));
    (has(&ASKS) && !has(&NOISE)).then(|| format!("{} ({})", subject.trim(), sender.trim()))
}

pub fn add(db: &Connection, source: &str, key: &str, text: &str, now: Timestamp) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO found (source, key, text, at) VALUES (?1, ?2, ?3, ?4)",
        params![source, key, text, now.as_second()],
    )?;
    Ok(())
}

/// Oldest first. `all` includes those he has given up asking about.
pub fn waiting(db: &Connection, all: bool) -> Result<Vec<Task>> {
    let limit = if all { i64::MAX } else { ASK_LIMIT };
    db.prepare("SELECT id, text FROM found WHERE settled = 0 AND asked < ?1 ORDER BY at, id")?
        .query_map([limit], |r| {
            Ok(Task {
                id: r.get(0)?,
                text: r.get(1)?,
                due: None,
            })
        })?
        .collect()
}

pub fn asked(db: &Connection, id: i64) -> Result<()> {
    db.execute("UPDATE found SET asked = asked + 1 WHERE id = ?1", [id])?;
    Ok(())
}

/// Answered, one way or the other. The row stays so it isn't found again.
pub fn settle(db: &Connection, id: i64) -> Result<()> {
    db.execute(
        "UPDATE found SET settled = 1, text = '' WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

pub fn forget(db: &Connection, source: &str) -> Result<()> {
    db.execute("DELETE FROM found WHERE source = ?1", [source])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::in_mail;

    #[test]
    fn mail_that_asks_for_something_is_told_from_noise() {
        for yes in [
            "Invoice 204 is due Friday",
            "Re: numbers for the Q4 report",
            "Action required: confirm your address",
            "Interview on Tuesday",
        ] {
            assert_eq!(in_mail("Priya", yes), Some(format!("{yes} (Priya)")));
        }
        for no in [
            "50% off, reply today",
            "Your weekly digest",
            "Payment received for invoice 204",
            "Your sign in code",
            "Resigned to rain",
            "",
        ] {
            assert_eq!(in_mail("Shop", no), None, "{no}");
        }
    }
}
