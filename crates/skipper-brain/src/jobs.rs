//! Jobs: work he does by himself, one at a time. This is the line they wait in and what came
//! of each. Doing them is in `jobs/run.rs`.

use std::path::Path;

use jiff::Timestamp;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};

pub mod run;

/// Longest request that is kept.
const MAX_WHAT: usize = 1000;
/// Steps kept of one job.
const MAX_STEPS: i64 = 400;

macro_rules! words {
    ($name:ident { $($(#[$note:meta])* $variant:ident = $word:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($(#[$note])* $variant),+ }

        impl ToSql for $name {
            fn to_sql(&self) -> Result<ToSqlOutput<'_>> {
                Ok(match self { $($name::$variant => $word),+ }.into())
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<$name> {
                match value.as_str()? {
                    $($word => Ok($name::$variant),)+
                    _ => Err(FromSqlError::InvalidType),
                }
            }
        }
    };
}

words!(Kind {
    Research = "research",
    CatchUp = "catch_up",
    Fix = "fix",
});

words!(Stage {
    Waiting = "waiting",
    Working = "working",
    Done = "done",
    /// A change waits for the user's yes.
    Ready = "ready",
    /// The user has it as a branch.
    Kept = "kept",
    Dropped = "dropped",
    Failed = "failed",
    Stopped = "stopped",
});

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Job {
    pub id: i64,
    pub kind: Kind,
    pub what: String,
    pub repo: String,
    pub state: Stage,
    pub at: i64,
    pub started: Option<i64>,
    pub ended: Option<i64>,
    pub dollars: Option<f64>,
    #[serde(skip)]
    pub report: String,
    #[serde(skip)]
    pub diff: String,
}

impl Job {
    /// "research the best standing desk"
    pub fn title(&self) -> String {
        match self.kind {
            Kind::Research => format!("research {}", self.what),
            Kind::CatchUp => format!("catch up on {}", self.repo),
            Kind::Fix => format!("fix {} in {}", self.what, self.repo),
        }
    }
}

/// How a job went.
#[derive(Debug, PartialEq)]
pub struct End {
    pub state: Stage,
    pub report: String,
    pub diff: String,
    pub bundle: Option<Vec<u8>>,
    pub dollars: Option<f64>,
}

impl End {
    pub fn new(state: Stage, report: impl Into<String>, dollars: Option<f64>) -> End {
        End {
            state,
            report: report.into(),
            diff: String::new(),
            bundle: None,
            dollars,
        }
    }
}

const COLUMNS: &str = "id, kind, what, repo, state, at, started, ended, dollars, report, diff";

fn read(r: &rusqlite::Row<'_>) -> Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        kind: r.get(1)?,
        what: r.get(2)?,
        repo: r.get(3)?,
        state: r.get(4)?,
        at: r.get(5)?,
        started: r.get(6)?,
        ended: r.get(7)?,
        dollars: r.get(8)?,
        report: r.get(9)?,
        diff: r.get(10)?,
    })
}

pub fn add(db: &Connection, kind: Kind, what: &str, repo: &str, now: Timestamp) -> Result<i64> {
    let what: String = what.trim().chars().take(MAX_WHAT).collect();
    db.execute(
        "INSERT INTO jobs (kind, what, repo, at) VALUES (?1, ?2, ?3, ?4)",
        params![kind, what, repo, now.as_second()],
    )?;
    Ok(db.last_insert_rowid())
}

pub fn one(db: &Connection, id: i64) -> Result<Option<Job>> {
    let sql = format!("SELECT {COLUMNS} FROM jobs WHERE id = ?1");
    db.query_row(&sql, [id], read).optional()
}

/// Newest first.
pub fn latest(db: &Connection, most: usize) -> Result<Vec<Job>> {
    let sql = format!("SELECT {COLUMNS} FROM jobs ORDER BY id DESC LIMIT ?1");
    db.prepare(&sql)?.query_map([most as i64], read)?.collect()
}

/// Oldest first.
pub fn in_state(db: &Connection, state: Stage) -> Result<Vec<Job>> {
    let sql = format!("SELECT {COLUMNS} FROM jobs WHERE state = ?1 ORDER BY id");
    db.prepare(&sql)?.query_map([state], read)?.collect()
}

/// The first in line, which he is now working on.
pub fn start_next(db: &Connection, now: Timestamp) -> Result<Option<Job>> {
    let Some(first) = in_state(db, Stage::Waiting)?.into_iter().next() else {
        return Ok(None);
    };
    db.execute(
        "UPDATE jobs SET state = 'working', started = ?2 WHERE id = ?1",
        [first.id, now.as_second()],
    )?;
    one(db, first.id)
}

/// False: he wasn't on it any more, and nothing was changed.
pub fn end(db: &Connection, id: i64, end: &End, now: Timestamp) -> Result<bool> {
    let changed = db.execute(
        "UPDATE jobs SET state = ?2, report = ?3, diff = ?4, bundle = ?5, dollars = ?6, ended = ?7
         WHERE id = ?1 AND state = 'working'",
        params![
            id,
            end.state,
            end.report,
            end.diff,
            end.bundle,
            end.dollars,
            now.as_second()
        ],
    )?;
    Ok(changed > 0)
}

/// Stopped by the user, who needn't be told. False: it was over already.
pub fn call_off(db: &Connection, id: i64, now: Timestamp) -> Result<bool> {
    let changed = db.execute(
        "UPDATE jobs SET state = 'stopped', ended = ?2, told = 1
         WHERE id = ?1 AND state IN ('waiting', 'working')",
        [id, now.as_second()],
    )?;
    Ok(changed > 0)
}

/// After a restart nobody is on the job that was under way. It isn't begun again: that would
/// cost twice.
pub fn cut_off(db: &Connection, now: Timestamp) -> Result<()> {
    db.execute(
        "UPDATE jobs SET state = 'failed', ended = ?1, report = 'The brain was stopped while he was on it.'
         WHERE state = 'working'",
        [now.as_second()],
    )?;
    Ok(())
}

/// The first that is over without the user having heard.
pub fn untold(db: &Connection) -> Result<Option<Job>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM jobs WHERE told = 0 AND state IN ('done', 'ready', 'failed')
         ORDER BY ended, id LIMIT 1"
    );
    db.query_row(&sql, [], read).optional()
}

pub fn told(db: &Connection, id: i64) -> Result<()> {
    db.execute("UPDATE jobs SET told = 1 WHERE id = ?1", [id])?;
    Ok(())
}

/// The change that waits for a yes.
pub fn bundle(db: &Connection, id: i64) -> Result<Option<Vec<u8>>> {
    let sql = "SELECT bundle FROM jobs WHERE id = ?1 AND state = 'ready'";
    let found = db.query_row(sql, [id], |r| r.get(0)).optional()?;
    Ok(found.flatten())
}

/// The user has decided about the change.
pub fn decide(db: &Connection, id: i64, state: Stage) -> Result<bool> {
    let changed = db.execute(
        "UPDATE jobs SET state = ?2, bundle = NULL, told = 1 WHERE id = ?1 AND state = 'ready'",
        params![id, state],
    )?;
    Ok(changed > 0)
}

/// Not while he is on it.
pub fn remove(db: &Connection, id: i64) -> Result<bool> {
    let gone = db.execute(
        "DELETE FROM jobs WHERE id = ?1 AND state != 'working'",
        [id],
    )? > 0;
    if gone {
        db.execute("DELETE FROM job_steps WHERE job = ?1", [id])?;
    }
    Ok(gone)
}

pub fn step(db: &Connection, id: i64, text: &str, now: Timestamp) -> Result<()> {
    db.execute(
        "INSERT INTO job_steps (job, at, text) SELECT ?1, ?2, ?3
         WHERE (SELECT COUNT(*) FROM job_steps WHERE job = ?1) < ?4",
        params![id, now.as_second(), text, MAX_STEPS],
    )?;
    Ok(())
}

/// When, and what he did.
pub fn steps(db: &Connection, id: i64) -> Result<Vec<(i64, String)>> {
    db.prepare("SELECT at, text FROM job_steps WHERE job = ?1 ORDER BY rowid")?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

// ---- repositories ---------------------------------------------------------------

/// The git repositories directly inside `folder`, by name.
pub fn repos(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().join(".git").exists())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// The one the user means: "hair atelier" is `the-hair-atelier`. None: no such, or several.
pub fn find_repo(repos: &[String], said: &str) -> Option<String> {
    let bare = |s: &str| -> String {
        let letters = s.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    if let Some(same) = repos.iter().find(|r| *r == said) {
        return Some(same.clone());
    }
    let said = bare(said);
    if said.is_empty() {
        return None;
    }
    let only = |fits: &dyn Fn(&str) -> bool| {
        let mut found = repos.iter().filter(|r| fits(&bare(r)));
        found.next().filter(|_| found.next().is_none()).cloned()
    };
    only(&|r| r == said).or_else(|| only(&|r| r.contains(&said)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    #[test]
    fn a_job_goes_through_the_line() {
        let db = crate::db::open_in_memory().unwrap();
        let first = add(&db, Kind::Research, " desks ", "", at(1)).unwrap();
        let second = add(&db, Kind::Fix, "the typo", "skipper", at(2)).unwrap();
        let job = start_next(&db, at(3)).unwrap().unwrap();
        assert_eq!((job.id, job.what.as_str()), (first, "desks"));
        assert!(!remove(&db, first).unwrap(), "he's on it");
        let done = End::new(Stage::Done, "Get the oak one.", Some(0.02));
        assert!(end(&db, first, &done, at(9)).unwrap());
        assert!(!end(&db, first, &done, at(9)).unwrap(), "only once");
        assert_eq!(untold(&db).unwrap().unwrap().id, first);
        told(&db, first).unwrap();

        start_next(&db, at(10)).unwrap().unwrap();
        let fix = End {
            bundle: Some(vec![1, 2]),
            ..End::new(Stage::Ready, "Fixed.", None)
        };
        end(&db, second, &fix, at(11)).unwrap();
        assert_eq!(bundle(&db, second).unwrap(), Some(vec![1, 2]));
        assert!(decide(&db, second, Stage::Dropped).unwrap());
        assert_eq!(bundle(&db, second).unwrap(), None);
        assert!(!decide(&db, second, Stage::Kept).unwrap(), "decided");
        assert!(start_next(&db, at(12)).unwrap().is_none());

        // A number is never used again: it may name a branch.
        assert!(remove(&db, second).unwrap());
        assert!(add(&db, Kind::Research, "x", "", at(13)).unwrap() > second);
    }

    #[test]
    fn a_job_cut_off_or_called_off_is_not_begun_again() {
        let db = crate::db::open_in_memory().unwrap();
        let first = add(&db, Kind::Research, "a", "", at(1)).unwrap();
        let second = add(&db, Kind::Research, "b", "", at(1)).unwrap();
        start_next(&db, at(2)).unwrap();
        cut_off(&db, at(3)).unwrap();
        assert_eq!(one(&db, first).unwrap().unwrap().state, Stage::Failed);
        assert!(call_off(&db, second, at(4)).unwrap());
        assert!(start_next(&db, at(5)).unwrap().is_none());
        assert_eq!(untold(&db).unwrap().unwrap().id, first);
    }

    #[test]
    fn a_repository_is_found_the_way_people_say_it() {
        let repos = [
            "BKRProperty",
            "bkrproperties",
            "skipper",
            "the-hair-atelier",
        ];
        let repos = repos.map(String::from);
        let find = |said| find_repo(&repos, said);
        assert_eq!(find("Skipper").as_deref(), Some("skipper"));
        assert_eq!(find("hair atelier").as_deref(), Some("the-hair-atelier"));
        assert_eq!(find("bkrproperty").as_deref(), Some("BKRProperty"));
        assert_eq!(find("bkr"), None, "two of them");
        assert_eq!(find("kitchen"), None);
        assert_eq!(find("../skipper/.."), Some("skipper".into()));
        assert_eq!(find(".."), None);
    }
}
