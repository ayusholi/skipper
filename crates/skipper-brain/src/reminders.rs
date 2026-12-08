//! The user's reminders, in the database. One stays until it's acknowledged, so a
//! reminder that fired but was never seen comes back.

use std::path::Path;

use jiff::{Timestamp, ZonedDateTime};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use skipper_protocol::TimeOfDay;

#[derive(Clone, Debug, PartialEq)]
pub struct Reminder {
    /// The number shown by `list` and taken by `cancel`.
    pub id: i64,
    pub due: Timestamp,
    pub text: String,
    pub important: bool,
}

fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Reminder> {
    let due: i64 = row.get(1)?;
    Ok(Reminder {
        id: row.get(0)?,
        due: Timestamp::from_second(due).unwrap_or(Timestamp::UNIX_EPOCH),
        text: row.get(2)?,
        important: row.get(3)?,
    })
}

/// Returns the new reminder's number.
pub fn add(db: &Connection, due: Timestamp, text: &str, important: bool) -> rusqlite::Result<i64> {
    db.execute(
        "INSERT INTO reminders (due, text, important) VALUES (?1, ?2, ?3)",
        params![due.as_second(), text, important],
    )?;
    Ok(db.last_insert_rowid())
}

/// Soonest first.
pub fn all(db: &Connection) -> rusqlite::Result<Vec<Reminder>> {
    let mut query =
        db.prepare("SELECT id, due, text, important FROM reminders ORDER BY due, id")?;
    let rows = query.query_map([], read)?;
    rows.collect()
}

pub fn remove(db: &Connection, id: i64) -> rusqlite::Result<Option<Reminder>> {
    db.query_row(
        "DELETE FROM reminders WHERE id = ?1 RETURNING id, due, text, important",
        [id],
        read,
    )
    .optional()
}

/// The file the robot used to keep.
#[derive(Deserialize)]
struct OldFile {
    #[serde(default, rename = "reminder")]
    items: Vec<OldReminder>,
}

#[derive(Deserialize)]
struct OldReminder {
    id: i64,
    due: Timestamp,
    text: String,
}

/// Take over `reminders.toml`, keeping the numbers, and set it aside. A file
/// that can't be read or understood is left where it is.
pub fn import(db: &mut Connection, path: &Path) -> Result<usize, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.to_string()),
    };
    let old: OldFile = toml::from_str(&text).map_err(|e| e.to_string())?;
    let step = db.transaction().map_err(|e| e.to_string())?;
    for r in &old.items {
        step.execute(
            "INSERT OR IGNORE INTO reminders (id, due, text) VALUES (?1, ?2, ?3)",
            params![r.id, r.due.as_second(), r.text],
        )
        .map_err(|e| e.to_string())?;
    }
    step.commit().map_err(|e| e.to_string())?;
    std::fs::rename(path, path.with_extension("toml.imported")).map_err(|e| e.to_string())?;
    Ok(old.items.len())
}

/// The next time the wall clock reads `time`: later today, otherwise tomorrow.
pub fn next_at(time: TimeOfDay, now: &ZonedDateTime) -> Option<Timestamp> {
    let on = |date: jiff::civil::Date| {
        let at = date.at(time.hour as i8, time.minute as i8, 0, 0);
        Some(
            at.to_zoned_datetime(now.time_zone().clone())
                .ok()?
                .timestamp(),
        )
    };
    let today = on(now.date())?;
    if today > now.timestamp() {
        Some(today)
    } else {
        on(now.date().tomorrow().ok()?)
    }
}

/// "18:30", "tomorrow 08:00", "yesterday 23:10" or "3 Dec 09:00".
pub fn describe(due: Timestamp, now: &ZonedDateTime) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let due = ZonedDateTime::new(due, now.time_zone().clone());
    let time = format!("{:02}:{:02}", due.hour(), due.minute());
    let (day, today) = (due.date(), now.date());
    if day == today {
        time
    } else if today.tomorrow().is_ok_and(|d| d == day) {
        format!("tomorrow {time}")
    } else if today.yesterday().is_ok_and(|d| d == day) {
        format!("yesterday {time}")
    } else {
        let month = MONTHS[(day.month() as usize - 1) % 12];
        format!("{} {month} {time}", day.day())
    }
}

#[cfg(test)]
mod time_tests {
    use super::*;

    fn stamp(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn utc(text: &str) -> ZonedDateTime {
        ZonedDateTime::new(stamp(text), jiff::tz::TimeZone::UTC)
    }

    #[test]
    fn at_a_time_means_the_next_one() {
        let now = utc("2026-12-08T12:00:00Z");
        let at = |hour, minute| next_at(TimeOfDay { hour, minute }, &now).unwrap();
        assert_eq!(at(18, 30), stamp("2026-12-08T18:30:00Z"));
        assert_eq!(at(9, 0), stamp("2026-12-09T09:00:00Z"));
        assert_eq!(at(12, 0), stamp("2026-12-09T12:00:00Z"), "now has passed");
    }

    #[test]
    fn describes_the_day_only_when_it_is_not_today() {
        let now = utc("2026-12-08T12:00:00Z");
        for (due, text) in [
            ("2026-12-08T18:30:00Z", "18:30"),
            ("2026-12-09T08:00:00Z", "tomorrow 08:00"),
            ("2026-12-07T23:10:00Z", "yesterday 23:10"),
            ("2026-12-03T09:00:00Z", "3 Dec 09:00"),
        ] {
            assert_eq!(describe(stamp(due), &now), text);
        }
    }

    #[test]
    fn soonest_first_and_numbers_are_never_reused() {
        let db = crate::db::open_in_memory().unwrap();
        let late = stamp("2026-12-08T18:30:00Z");
        let early = stamp("2026-12-08T10:00:00Z");
        assert_eq!(add(&db, late, "call \"mum\"", false).unwrap(), 1);
        assert_eq!(add(&db, early, "stretch", true).unwrap(), 2);
        let texts: Vec<String> = all(&db).unwrap().into_iter().map(|r| r.text).collect();
        assert_eq!(texts, ["stretch", "call \"mum\""]);
        let gone = remove(&db, 2).unwrap().unwrap();
        assert!(gone.important && gone.due == early);
        assert_eq!(remove(&db, 2).unwrap(), None);
        assert_eq!(add(&db, late, "d", false).unwrap(), 3);
    }

    #[test]
    fn a_broken_old_file_is_left_where_it_is() {
        let path = crate::test_dir("import-broken").join("reminders.toml");
        std::fs::write(&path, "[[reminder]\nnope").unwrap();
        let mut db = crate::db::open_in_memory().unwrap();
        assert!(import(&mut db, &path).is_err());
        assert!(path.exists() && all(&db).unwrap().is_empty());
    }
}
