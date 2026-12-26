//! Waiting mail, and where in Gmail's history we have read up to.

use rusqlite::{Connection, OptionalExtension, Result};

use crate::gmail::Mail;
use crate::persona::relationship;

const CURSOR: &str = "gmail_history_id";

/// False if it was there already.
pub fn add(db: &Connection, mail: &Mail) -> Result<bool> {
    let added = db.execute(
        "INSERT OR IGNORE INTO mail (id, sender, subject, arrived) VALUES (?1, ?2, ?3, ?4)",
        (&mail.id, &mail.sender, &mail.subject, mail.arrived),
    )?;
    Ok(added > 0)
}

/// False if there was no such mail.
pub fn remove(db: &Connection, id: &str) -> Result<bool> {
    Ok(db.execute("DELETE FROM mail WHERE id = ?1", [id])? > 0)
}

/// Newest first.
pub fn all(db: &Connection) -> Result<Vec<Mail>> {
    let mut query = db.prepare(
        "SELECT id, sender, subject, arrived FROM mail ORDER BY arrived DESC, rowid DESC",
    )?;
    let rows = query.query_map([], |row| {
        Ok(Mail {
            id: row.get(0)?,
            sender: row.get(1)?,
            subject: row.get(2)?,
            arrived: row.get(3)?,
        })
    })?;
    rows.collect()
}

pub fn empty(db: &Connection) -> Result<()> {
    db.execute("DELETE FROM mail", [])?;
    Ok(())
}

pub fn cursor(db: &Connection) -> Result<Option<String>> {
    db.query_row("SELECT value FROM meta WHERE key = ?1", [CURSOR], |r| {
        r.get(0)
    })
    .optional()
}

pub fn set_cursor(db: &Connection, cursor: &str) -> Result<()> {
    relationship::set_meta(db, CURSOR, cursor)
}

/// Forget everything about the mailbox, for connecting and disconnecting.
pub fn clear(db: &Connection) -> Result<()> {
    empty(db)?;
    crate::found::forget(db, crate::found::MAIL)?;
    db.execute("DELETE FROM meta WHERE key = ?1", [CURSOR])?;
    Ok(())
}
