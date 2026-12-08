//! Pending reminders, kept in `~/.local/share/skipper/reminders.toml`.
//!
//! A reminder stays in the file until it's acknowledged, so one that fired but was
//! never seen comes back after a restart.

use std::path::{Path, PathBuf};

use jiff::{Timestamp, ZonedDateTime};
use serde::{Deserialize, Serialize};

use crate::config::TimeOfDay;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    /// The number shown by `list` and taken by `cancel`.
    pub id: u32,
    pub due: Timestamp,
    pub text: String,
}

/// The file's shape: a list of `[[reminder]]` tables.
#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default, rename = "reminder")]
    items: Vec<Reminder>,
}

pub struct Store {
    path: PathBuf,
    /// Soonest first.
    items: Vec<Reminder>,
    /// False when the file exists but couldn't be read: don't overwrite it.
    writable: bool,
}

impl Store {
    /// A file that won't parse is renamed to `.toml.broken` and kept.
    pub fn load(path: &Path) -> Store {
        let mut store = Store {
            path: path.to_path_buf(),
            items: Vec::new(),
            writable: true,
        };
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return store,
            Err(e) => {
                log!("can't read {}, leaving it alone: {e}", path.display());
                store.writable = false;
                return store;
            }
        };
        match toml::from_str::<File>(&text) {
            Ok(file) => store.items = file.items,
            Err(e) => {
                let aside = path.with_extension("toml.broken");
                log!(
                    "{} is broken, moving it to {}: {e}",
                    path.display(),
                    aside.display()
                );
                if let Err(e) = std::fs::rename(path, &aside) {
                    log!("couldn't move it, leaving it alone: {e}");
                    store.writable = false;
                }
            }
        }
        store.items.sort_by_key(|r| r.due);
        store
    }

    pub fn all(&self) -> &[Reminder] {
        &self.items
    }

    /// Returns the new reminder's number.
    pub fn add(&mut self, due: Timestamp, text: &str) -> u32 {
        // Above every number in use, so one isn't handed to something else meanwhile.
        let id = self
            .items
            .iter()
            .map(|r| r.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let at = self.items.partition_point(|r| r.due <= due);
        self.items.insert(
            at,
            Reminder {
                id,
                due,
                text: text.to_string(),
            },
        );
        id
    }

    pub fn remove(&mut self, id: u32) -> Option<Reminder> {
        let at = self.items.iter().position(|r| r.id == id)?;
        Some(self.items.remove(at))
    }

    /// Atomic: write a temp file next to it, then rename over.
    pub fn save(&self) -> std::io::Result<()> {
        if !self.writable {
            return Err(std::io::Error::other("the existing file couldn't be read"));
        }
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = File {
            items: self.items.clone(),
        };
        let text = toml::to_string(&file).map_err(std::io::Error::other)?;
        let tmp = self.path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.path)
    }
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

/// `~/.local/share/skipper/reminders.toml` (respects `$XDG_DATA_HOME`).
pub fn default_path() -> PathBuf {
    directories::ProjectDirs::from("", "", "skipper")
        .map(|d| d.data_dir().join("reminders.toml"))
        .unwrap_or_else(|| PathBuf::from("skipper-reminders.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("skipper-reminders-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("nested").join("reminders.toml")
    }

    fn stamp(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn utc(text: &str) -> ZonedDateTime {
        ZonedDateTime::new(stamp(text), jiff::tz::TimeZone::UTC)
    }

    #[test]
    fn survives_a_restart_soonest_first() {
        let path = temp_file("restart");
        let mut store = Store::load(&path);
        assert!(store.all().is_empty());
        store.add(stamp("2026-12-08T18:30:00Z"), "call \"mum\"");
        store.add(stamp("2026-12-08T10:00:00Z"), "stretch");
        store.save().unwrap();
        let again = Store::load(&path);
        assert_eq!(again.all(), store.all());
        let texts: Vec<&str> = again.all().iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["stretch", "call \"mum\""]);
    }

    #[test]
    fn numbers_stay_put_when_another_is_removed() {
        let mut store = Store::load(&temp_file("numbers"));
        let due = stamp("2026-12-08T10:00:00Z");
        assert_eq!(
            (
                store.add(due, "a"),
                store.add(due, "b"),
                store.add(due, "c")
            ),
            (1, 2, 3)
        );
        assert_eq!(store.remove(2).unwrap().text, "b");
        assert_eq!(store.remove(2), None);
        assert_eq!(store.add(due, "d"), 4);
        let ids: Vec<u32> = store.all().iter().map(|r| r.id).collect();
        assert_eq!(ids, [1, 3, 4]);
    }

    #[test]
    fn a_broken_file_is_set_aside_not_overwritten() {
        let path = temp_file("broken");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "[[reminder]\nnope").unwrap();
        let mut store = Store::load(&path);
        assert!(store.all().is_empty());
        store.add(stamp("2026-12-08T10:00:00Z"), "a");
        store.save().unwrap();
        let kept = std::fs::read_to_string(path.with_extension("toml.broken")).unwrap();
        assert_eq!(kept, "[[reminder]\nnope");
    }

    #[test]
    fn an_unreadable_file_is_never_written_over() {
        // A directory where the file should be: reading fails with something other than "not found".
        let path = temp_file("unreadable");
        std::fs::create_dir_all(&path).unwrap();
        let mut store = Store::load(&path);
        store.add(stamp("2026-12-08T10:00:00Z"), "a");
        assert!(store.save().is_err());
        assert!(path.is_dir());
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
    fn default_path_is_under_data_dir() {
        assert!(default_path().ends_with("skipper/reminders.toml"));
    }
}
