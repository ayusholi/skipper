//! What he remembers: facts about the user and their projects, views of his own, and
//! the diary. All in the database, all open to the user to see, change or delete.

use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::Serialize;

/// Longest a memory may be, in characters.
pub const MAX_FACT: usize = 300;
/// Views of his own; the oldest makes way.
const MAX_VIEWS: i64 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    You,
    Project,
    View,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::You => "you",
            Kind::Project => "project",
            Kind::View => "view",
        }
    }

    pub fn from_key(key: &str) -> Option<Kind> {
        [Kind::You, Kind::Project, Kind::View]
            .into_iter()
            .find(|k| k.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Memory {
    pub id: i64,
    pub kind: Kind,
    pub text: String,
}

fn read(row: &rusqlite::Row<'_>) -> Result<Memory> {
    let kind: String = row.get(1)?;
    Ok(Memory {
        id: row.get(0)?,
        kind: Kind::from_key(&kind).unwrap_or(Kind::You),
        text: row.get(2)?,
    })
}

/// On one line, and not too long.
fn tidy(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text.chars().take(MAX_FACT).collect()
}

/// None: there was nothing to keep, or it was known already.
pub fn add(db: &Connection, kind: Kind, text: &str, now: Timestamp) -> Result<Option<Memory>> {
    let text = tidy(text);
    let same = |m: &Memory| m.text.to_lowercase() == text.to_lowercase();
    if text.is_empty() || all(db)?.iter().any(same) {
        return Ok(None);
    }
    db.execute(
        "INSERT INTO memories (kind, text, at) VALUES (?1, ?2, ?3)",
        params![kind.key(), text, now.as_second()],
    )?;
    let id = db.last_insert_rowid();
    if kind == Kind::View {
        db.execute(
            "DELETE FROM memories WHERE kind = 'view' AND id NOT IN
             (SELECT id FROM memories WHERE kind = 'view' ORDER BY id DESC LIMIT ?1)",
            [MAX_VIEWS],
        )?;
    }
    Ok(Some(Memory { id, kind, text }))
}

/// Newest first.
pub fn all(db: &Connection) -> Result<Vec<Memory>> {
    db.prepare("SELECT id, kind, text FROM memories ORDER BY id DESC")?
        .query_map([], read)?
        .collect()
}

pub fn get(db: &Connection, id: i64) -> Result<Option<Memory>> {
    db.query_row(
        "SELECT id, kind, text FROM memories WHERE id = ?1",
        [id],
        read,
    )
    .optional()
}

/// False if there is no such memory, or nothing to change it to.
pub fn edit(db: &Connection, id: i64, text: &str) -> Result<bool> {
    let text = tidy(text);
    if text.is_empty() {
        return Ok(false);
    }
    let changed = db.execute(
        "UPDATE memories SET text = ?2 WHERE id = ?1",
        params![id, text],
    )?;
    Ok(changed > 0)
}

pub fn remove(db: &Connection, id: i64) -> Result<bool> {
    Ok(db.execute("DELETE FROM memories WHERE id = ?1", [id])? > 0)
}

/// Too common to say what something is about.
const COMMON: [&str; 40] = [
    "about", "and", "any", "are", "back", "but", "can", "did", "does", "for", "from", "get", "had",
    "has", "have", "her", "him", "his", "how", "its", "know", "not", "now", "our", "out", "she",
    "that", "the", "their", "them", "they", "this", "was", "what", "when", "where", "who", "with",
    "you", "your",
];

/// The words of `text` that say what it is about, in lower case.
pub fn telling_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !COMMON.contains(w))
        .map(String::from)
        .collect()
}

/// `text` as a search: its telling words, quoted so nothing in it is read as an operator.
fn search(text: &str, joined: &str) -> Option<String> {
    let words = telling_words(text);
    let words: Vec<String> = words.iter().map(|w| format!("\"{w}\"")).collect();
    (!words.is_empty()).then(|| words.join(joined))
}

/// The best matches first. All the words if possible, else any of them.
// shortcut: words only, so "car" won't find "van"; embeddings if that starts to matter.
pub fn find(db: &Connection, text: &str, limit: usize) -> Result<Vec<Memory>> {
    for joined in [" AND ", " OR "] {
        let Some(search) = search(text, joined) else {
            break;
        };
        let found: Vec<Memory> = db
            .prepare(
                "SELECT m.id, m.kind, m.text FROM memory_words w JOIN memories m ON m.id = w.rowid
                 WHERE memory_words MATCH ?1 ORDER BY bm25(memory_words), m.id DESC LIMIT ?2",
            )?
            .query_map(params![search, limit as i64], read)?
            .collect::<Result<_>>()?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Ok(Vec::new())
}

/// What to have in mind while speaking about `text`: what matches, then whatever has gone
/// longest without coming up. His own views aren't among them.
pub fn recall(db: &Connection, text: &str, limit: usize, now: Timestamp) -> Result<Vec<Memory>> {
    let mut chosen = find(db, text, limit)?;
    chosen.retain(|m| m.kind != Kind::View);
    let rest: Vec<Memory> = db
        .prepare("SELECT id, kind, text FROM memories WHERE kind != 'view' ORDER BY used, id DESC")?
        .query_map([], read)?
        .collect::<Result<_>>()?;
    for m in rest {
        if chosen.len() >= limit {
            break;
        }
        if chosen.iter().all(|c| c.id != m.id) {
            chosen.push(m);
        }
    }
    for m in &chosen {
        db.execute(
            "UPDATE memories SET used = ?2 WHERE id = ?1",
            [m.id, now.as_second()],
        )?;
    }
    Ok(chosen)
}

pub fn views(db: &Connection) -> Result<Vec<Memory>> {
    let mut views = all(db)?;
    views.retain(|m| m.kind == Kind::View);
    Ok(views)
}

// ---- the diary ------------------------------------------------------------------

pub fn write_diary(db: &Connection, day: Date, text: &str) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO diary (day, text) VALUES (?1, ?2)",
        params![day.to_string(), text],
    )?;
    Ok(())
}

pub fn has_diary(db: &Connection, day: Date) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM diary WHERE day = ?1)",
        [day.to_string()],
        |r| r.get(0),
    )
}

/// Day and entry, newest first. A deleted entry leaves an empty one, so it isn't written again.
pub fn diary(db: &Connection, limit: usize) -> Result<Vec<(String, String)>> {
    db.prepare("SELECT day, text FROM diary WHERE text != '' ORDER BY day DESC LIMIT ?1")?
        .query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// What the user gave a day, 1 to 10. A new score replaces the old one.
pub fn set_score(db: &Connection, day: Date, score: u8) -> Result<()> {
    db.execute(
        "INSERT INTO scores (day, score) VALUES (?1, ?2)
         ON CONFLICT (day) DO UPDATE SET score = ?2",
        params![day.to_string(), score],
    )?;
    Ok(())
}

pub fn score(db: &Connection, day: &str) -> Result<Option<u8>> {
    db.query_row("SELECT score FROM scores WHERE day = ?1", [day], |r| {
        r.get(0)
    })
    .optional()
}

/// The page, and the score given to that day.
pub fn remove_diary(db: &Connection, day: &str) -> Result<bool> {
    db.execute("DELETE FROM scores WHERE day = ?1", [day])?;
    Ok(db.execute("UPDATE diary SET text = '' WHERE day = ?1", [day])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    fn texts(memories: &[Memory]) -> Vec<&str> {
        memories.iter().map(|m| m.text.as_str()).collect()
    }

    #[test]
    fn kept_once_found_by_its_words_changed_and_forgotten() {
        let db = crate::db::open_in_memory().unwrap();
        let keep = |kind, text| add(&db, kind, text, at(1)).unwrap();
        let first = keep(Kind::You, "I write best  in the mornings").unwrap();
        assert_eq!(first.text, "I write best in the mornings");
        assert_eq!(keep(Kind::You, "i write best in the mornings"), None);
        assert_eq!(keep(Kind::You, "  "), None);
        keep(Kind::Project, "The report goes to Priya");
        keep(Kind::Project, "The invoice goes to Sam");

        let found = find(&db, "what about my morning?", 8).unwrap();
        assert_eq!(texts(&found), ["I write best in the mornings"]);
        // Every word beats any word.
        let found = find(&db, "report goes", 8).unwrap();
        assert_eq!(texts(&found), ["The report goes to Priya"]);
        assert_eq!(find(&db, "goes nowhere", 8).unwrap().len(), 2);
        for odd in ["", "\"", "NOT (", "report OR *", "a b"] {
            find(&db, odd, 8).unwrap();
        }

        assert!(edit(&db, first.id, "I write best at night").unwrap());
        assert!(!edit(&db, first.id, " ").unwrap());
        assert!(find(&db, "mornings", 8).unwrap().is_empty());
        assert_eq!(find(&db, "night", 8).unwrap().len(), 1);
        assert!(remove(&db, first.id).unwrap() && !remove(&db, first.id).unwrap());
        assert!(find(&db, "night", 8).unwrap().is_empty());
    }

    #[test]
    fn what_fits_comes_first_then_what_has_not_come_up() {
        let db = crate::db::open_in_memory().unwrap();
        for i in 0..5 {
            add(&db, Kind::You, &format!("fact number{i}"), at(i)).unwrap();
        }
        add(&db, Kind::View, "Mondays are not to be trusted", at(9)).unwrap();
        let first = recall(&db, "number0", 3, at(10)).unwrap();
        assert_eq!(
            texts(&first),
            ["fact number0", "fact number4", "fact number3"]
        );
        let next = recall(&db, "mondays", 3, at(20)).unwrap();
        assert_eq!(texts(&next)[..2], ["fact number2", "fact number1"]);
        assert!(next.iter().all(|m| m.kind != Kind::View));
    }

    #[test]
    fn only_the_latest_twelve_views_are_held() {
        let db = crate::db::open_in_memory().unwrap();
        add(&db, Kind::You, "a fact", at(0)).unwrap();
        for i in 0..15 {
            add(&db, Kind::View, &format!("view {i}"), at(i)).unwrap();
        }
        let views = views(&db).unwrap();
        assert_eq!((views.len(), views[0].text.as_str()), (12, "view 14"));
        assert_eq!(all(&db).unwrap().len(), 13);
    }

    #[test]
    fn a_deleted_diary_entry_is_not_written_again() {
        let db = crate::db::open_in_memory().unwrap();
        let day = Date::constant(2026, 12, 25);
        assert!(!has_diary(&db, day).unwrap());
        write_diary(&db, day, "Two objectives down.").unwrap();
        assert_eq!(diary(&db, 9).unwrap()[0].0, "2026-12-25");
        assert!(remove_diary(&db, "2026-12-25").unwrap());
        assert!(diary(&db, 9).unwrap().is_empty() && has_diary(&db, day).unwrap());
    }
}
