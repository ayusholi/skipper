//! The crate: links and notes the user told him to keep until they are needed.

use jiff::Timestamp;
use rusqlite::{Connection, Result, params};
use serde::Serialize;

use crate::memory::{MAX_FACT, telling_words};

/// Parts of an address that say nothing about what it is for.
const ADDRESS: [&str; 5] = ["http", "https", "www", "com", "html"];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Kept {
    pub id: i64,
    pub text: String,
}

impl Kept {
    /// The address, if that is all it is.
    pub fn link(&self) -> Option<&str> {
        let web = self.text.starts_with("https://") || self.text.starts_with("http://");
        (web && !self.text.contains(char::is_whitespace)).then_some(&self.text)
    }

    /// Without what follows the `?` or `#` of an address: that can hold a key to the page.
    pub fn without_keys(&self) -> String {
        let bare = |word: &str| match word.contains("://") {
            true => word.split(['?', '#']).next().unwrap_or(word).to_string(),
            false => word.to_string(),
        };
        let words: Vec<String> = self.text.split_whitespace().map(bare).collect();
        words.join(" ")
    }

    /// Does it share a telling word with `about`? "report" and "reports" are one.
    fn fits(&self, about: &[String]) -> bool {
        let words = telling_words(&self.without_keys());
        let same = |a: &str, b: &str| {
            let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
            short == long || (short.len() >= 4 && long.starts_with(short))
        };
        words
            .iter()
            .filter(|w| !ADDRESS.contains(&w.as_str()))
            .any(|w| about.iter().any(|a| same(w, a)))
    }
}

fn read(row: &rusqlite::Row<'_>) -> Result<Kept> {
    Ok(Kept {
        id: row.get(0)?,
        text: row.get(1)?,
    })
}

/// Oldest first. A thing's place here is the number the user types.
pub fn all(db: &Connection) -> Result<Vec<Kept>> {
    db.prepare("SELECT id, text FROM kept ORDER BY id")?
        .query_map([], read)?
        .collect()
}

/// False: it was in there already.
pub fn add(db: &Connection, text: &str, now: Timestamp) -> Result<bool> {
    let text: String = text.trim().chars().take(MAX_FACT).collect();
    if all(db)?.iter().any(|k| k.text == text) {
        return Ok(false);
    }
    db.execute(
        "INSERT INTO kept (text, at) VALUES (?1, ?2)",
        params![text, now.as_second()],
    )?;
    Ok(true)
}

pub fn remove(db: &Connection, id: i64) -> Result<()> {
    db.execute("DELETE FROM kept WHERE id = ?1", [id])?;
    Ok(())
}

/// What shares a word with `task`, each with its number. They have come up now.
pub fn fitting(db: &Connection, task: &str, now: Timestamp) -> Result<Vec<(usize, Kept)>> {
    let about = telling_words(task);
    let numbered = (1..).zip(all(db)?);
    let fit: Vec<(usize, Kept)> = numbered.filter(|(_, k)| k.fits(&about)).collect();
    for (_, k) in &fit {
        db.execute(
            "UPDATE kept SET fitted = ?2 WHERE id = ?1",
            [k.id, now.as_second()],
        )?;
    }
    Ok(fit)
}

/// Put in before `before`, and no task has needed it since.
pub fn never_fitted(db: &Connection, before: i64) -> Result<Vec<Kept>> {
    db.prepare("SELECT id, text FROM kept WHERE fitted IS NULL AND at < ?1 ORDER BY id")?
        .query_map([before], read)?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_brings_up_what_shares_its_words() {
        let db = crate::db::open_in_memory().unwrap();
        let at = |s| Timestamp::from_second(s).unwrap();
        for text in [
            "https://www.example.com/quarterly-reports?key=invoice",
            "ask Sam about the budget",
            "https://www.example.com/cats.html",
        ] {
            assert!(add(&db, text, at(1)).unwrap());
        }
        assert!(!add(&db, " ask Sam about the budget ", at(2)).unwrap());
        let numbers = |task| -> Vec<usize> {
            let fit = fitting(&db, task, at(5)).unwrap();
            fit.into_iter().map(|(n, _)| n).collect()
        };
        assert_eq!(numbers("Finish the report about cats"), [1, 3]);
        for nothing in ["www https com html", "pay the invoice", "about the", ""] {
            assert!(numbers(nothing).is_empty(), "{nothing}");
        }
        let left = never_fitted(&db, 5).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].link(), None);
        assert!(never_fitted(&db, 1).unwrap().is_empty());
        let first = &all(&db).unwrap()[0];
        assert!(first.link().is_some());
        assert_eq!(
            first.without_keys(),
            "https://www.example.com/quarterly-reports"
        );
    }
}
