//! Jobs: work he and the crew do by themselves. This is the line they wait in and what came
//! of each. Who gets which is decided in `mind/crew.rs`; doing them is in `jobs/run.rs`.

use std::path::{Path, PathBuf};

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
    /// Who did it, once it has begun.
    pub worker: String,
    /// Who it was given to by name. Empty: whoever is free.
    pub asked: String,
    pub kind: Kind,
    pub what: String,
    pub repo: String,
    pub state: Stage,
    pub at: i64,
    pub started: Option<i64>,
    pub ended: Option<i64>,
    pub dollars: Option<f64>,
    /// What it counts for against the limits.
    pub counted: Option<f64>,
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

/// A job begun, with all it takes to do it.
#[derive(Debug)]
pub struct Assignment {
    pub job: Job,
    pub repo: PathBuf,
    /// The user's standing orders for whoever is on it.
    pub orders: String,
    /// The most it may cost.
    pub dollars: f64,
}

const COLUMNS: &str =
    "id, kind, what, repo, state, at, started, ended, dollars, report, diff, worker, asked,
    (SELECT dollars FROM job_costs WHERE job = id)";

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
        worker: r.get(11)?,
        asked: r.get(12)?,
        counted: r.get(13)?,
    })
}

/// `asked`: who it is for, or empty.
pub fn add(
    db: &Connection,
    kind: Kind,
    what: &str,
    repo: &str,
    asked: &str,
    now: Timestamp,
) -> Result<i64> {
    let what: String = what.trim().chars().take(MAX_WHAT).collect();
    db.execute(
        "INSERT INTO jobs (kind, what, repo, asked, at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![kind, what, repo, asked, now.as_second()],
    )?;
    Ok(db.last_insert_rowid())
}

pub fn one(db: &Connection, id: i64) -> Result<Option<Job>> {
    let sql = format!("SELECT {COLUMNS} FROM jobs WHERE id = ?1");
    db.query_row(&sql, [id], read).optional()
}

/// Newest first. `of`: only those this worker has begun; empty for all.
pub fn latest(db: &Connection, of: &str, most: usize) -> Result<Vec<Job>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM jobs WHERE ?1 = '' OR (worker = ?1 AND started IS NOT NULL)
         ORDER BY id DESC LIMIT ?2"
    );
    db.prepare(&sql)?
        .query_map(params![of, most as i64], read)?
        .collect()
}

pub fn count(db: &Connection, of: &str) -> Result<u32> {
    let sql = "SELECT COUNT(*) FROM jobs WHERE worker = ?1 AND started IS NOT NULL";
    db.query_row(sql, [of], |r| r.get(0))
}

/// Oldest first.
pub fn in_state(db: &Connection, state: Stage) -> Result<Vec<Job>> {
    let sql = format!("SELECT {COLUMNS} FROM jobs WHERE state = ?1 ORDER BY id");
    db.prepare(&sql)?.query_map([state], read)?.collect()
}

/// `worker` begins this one, which may cost `dollars`.
pub fn start(
    db: &Connection,
    id: i64,
    worker: &str,
    dollars: f64,
    now: Timestamp,
) -> Result<Option<Job>> {
    let tx = db.unchecked_transaction()?;
    let begun = tx.execute(
        "UPDATE jobs SET state = 'working', worker = ?2, started = ?3 WHERE id = ?1 AND state = 'waiting'",
        params![id, worker, now.as_second()],
    )?;
    if begun == 0 {
        return Ok(None);
    }
    tx.execute(
        "INSERT INTO job_costs (job, worker, at, dollars) VALUES (?1, ?2, ?3, ?4)",
        params![id, worker, now.as_second(), dollars],
    )?;
    tx.commit()?;
    one(db, id)
}

/// What the jobs begun since then count for: of one worker, or of all.
pub fn spent(db: &Connection, since: Timestamp, worker: Option<&str>) -> Result<f64> {
    db.query_row(
        "SELECT TOTAL(dollars) FROM job_costs WHERE at >= ?1 AND (?2 IS NULL OR worker = ?2)",
        params![since.as_second(), worker],
        |r| r.get(0),
    )
}

/// False: nobody was on it any more, and nothing was changed.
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
    if changed > 0 && end.dollars.is_some() {
        let sql = "UPDATE job_costs SET dollars = ?2 WHERE job = ?1";
        db.execute(sql, params![id, end.dollars])?;
    }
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

/// After a restart nobody is on the jobs that were under way. They aren't begun again: that
/// would cost twice.
pub fn cut_off(db: &Connection, now: Timestamp) -> Result<()> {
    db.execute(
        "UPDATE jobs SET state = 'failed', ended = ?1, report = 'The brain was stopped while it was being done.'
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

/// Not while someone is on it. What it cost still counts.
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
        let first = add(&db, Kind::Research, " desks ", "", "", at(1)).unwrap();
        let second = add(&db, Kind::Fix, "the typo", "skipper", "Wrench", at(2)).unwrap();
        let job = start(&db, first, "Scout", 1.0, at(3)).unwrap().unwrap();
        assert!(
            start(&db, first, "Ada", 1.0, at(3)).unwrap().is_none(),
            "once"
        );
        assert_eq!(spent(&db, at(3), None).unwrap(), 1.0, "all it may cost");
        assert_eq!((job.id, job.what.as_str()), (first, "desks"));
        assert!(!remove(&db, first).unwrap(), "he's on it");
        let done = End::new(Stage::Done, "Get the oak one.", Some(0.02));
        assert!(end(&db, first, &done, at(9)).unwrap());
        assert!(!end(&db, first, &done, at(9)).unwrap(), "only once");
        assert_eq!(spent(&db, at(3), Some("scout")).unwrap(), 0.02);
        assert_eq!(spent(&db, at(4), None).unwrap(), 0.0, "another day's");
        assert_eq!(untold(&db).unwrap().unwrap().id, first);
        told(&db, first).unwrap();

        start(&db, second, "Wrench", 0.5, at(10)).unwrap().unwrap();
        let fix = End {
            bundle: Some(vec![1, 2]),
            ..End::new(Stage::Ready, "Fixed.", None)
        };
        end(&db, second, &fix, at(11)).unwrap();
        assert_eq!(bundle(&db, second).unwrap(), Some(vec![1, 2]));
        assert!(decide(&db, second, Stage::Dropped).unwrap());
        assert_eq!(bundle(&db, second).unwrap(), None);
        assert!(!decide(&db, second, Stage::Kept).unwrap(), "decided");
        assert_eq!(latest(&db, "Wrench", 9).unwrap().len(), 1);

        // A number is never used again: it may name a branch.
        assert!(remove(&db, second).unwrap());
        assert!(add(&db, Kind::Research, "x", "", "", at(13)).unwrap() > second);
        // Nor does deleting a job, or its cost never being known, bring the money back.
        assert_eq!(spent(&db, at(3), None).unwrap(), 0.52);
    }

    #[test]
    fn a_job_cut_off_or_called_off_is_not_begun_again() {
        let db = crate::db::open_in_memory().unwrap();
        let first = add(&db, Kind::Research, "a", "", "", at(1)).unwrap();
        let second = add(&db, Kind::Research, "b", "", "", at(1)).unwrap();
        start(&db, first, "Scout", 1.0, at(2)).unwrap();
        cut_off(&db, at(3)).unwrap();
        assert_eq!(one(&db, first).unwrap().unwrap().state, Stage::Failed);
        assert!(call_off(&db, second, at(4)).unwrap());
        assert!(start(&db, second, "Scout", 1.0, at(5)).unwrap().is_none());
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
