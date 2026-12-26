//! Today's tasks and the focus sessions spent on them, in the database.

use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Result, params};

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: i64,
    pub text: String,
    /// A local date such as 2026-12-25.
    pub due: Option<Date>,
}

/// A focus session that hasn't been closed. Times are seconds since 1970.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub id: i64,
    pub task: Option<Task>,
    pub started: i64,
    pub ends: i64,
}

fn date(text: Option<String>) -> Option<Date> {
    text?.parse().ok()
}

fn read(row: &rusqlite::Row<'_>) -> Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        text: row.get(1)?,
        due: date(row.get(2)?),
    })
}

/// The main one first, then by due date, then oldest first. Its place here is the number the user types.
pub fn open(db: &Connection) -> Result<Vec<Task>> {
    db.prepare(
        "SELECT id, text, due FROM tasks WHERE done IS NULL
         ORDER BY main DESC, due IS NULL, due, id",
    )?
    .query_map([], read)?
    .collect()
}

/// Add a task, or find the open one already called that.
/// A new due date replaces the old one.
pub fn add(db: &Connection, text: &str, due: Option<Date>, now: Timestamp) -> Result<Task> {
    let same = |t: &Task| t.text.to_lowercase() == text.to_lowercase();
    let due_text = due.map(|d| d.to_string());
    if let Some(mut task) = open(db)?.into_iter().find(same) {
        if due.is_some() {
            db.execute(
                "UPDATE tasks SET due = ?2 WHERE id = ?1",
                params![task.id, due_text],
            )?;
            task.due = due;
        }
        return Ok(task);
    }
    db.execute(
        "INSERT INTO tasks (text, added, due) VALUES (?1, ?2, ?3)",
        params![text, now.as_second(), due_text],
    )?;
    Ok(Task {
        id: db.last_insert_rowid(),
        text: text.to_string(),
        due,
    })
}

/// Add a task whose words came from mail. One the user had typed already stays theirs.
pub fn add_from_mail(db: &Connection, text: &str, now: Timestamp) -> Result<()> {
    let known = open(db)?
        .iter()
        .any(|t| t.text.to_lowercase() == text.to_lowercase());
    let task = add(db, text, None, now)?;
    if !known {
        db.execute("UPDATE tasks SET from_mail = 1 WHERE id = ?1", [task.id])?;
    }
    Ok(())
}

/// The words of every task that came from mail, and of its steps. They never leave the laptop.
pub fn from_mail(db: &Connection) -> Result<Vec<String>> {
    db.prepare(
        "SELECT text FROM tasks WHERE from_mail = 1 UNION
         SELECT s.text FROM steps s JOIN tasks t ON t.id = s.task WHERE t.from_mail = 1",
    )?
    .query_map([], |r| r.get(0))?
    .collect()
}

/// Add these, all or none; the first becomes the main objective.
pub fn plan(db: &Connection, wanted: &[(String, Option<Date>)], now: Timestamp) -> Result<()> {
    let change = db.unchecked_transaction()?;
    for (i, (text, due)) in wanted.iter().enumerate() {
        let task = add(&change, text, *due, now)?;
        if i == 0 {
            change.execute(
                "UPDATE tasks SET main = (id = ?1) WHERE done IS NULL",
                [task.id],
            )?;
        }
    }
    change.commit()
}

pub fn finish(db: &Connection, id: i64, now: Timestamp) -> Result<()> {
    db.execute(
        "UPDATE tasks SET done = ?2 WHERE id = ?1",
        [id, now.as_second()],
    )?;
    Ok(())
}

/// Not done after all.
pub fn reopen(db: &Connection, id: i64) -> Result<()> {
    db.execute("UPDATE tasks SET done = NULL WHERE id = ?1", [id])?;
    Ok(())
}

pub fn remove(db: &Connection, id: i64) -> Result<()> {
    db.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
    db.execute("DELETE FROM steps WHERE task = ?1", [id])?;
    Ok(())
}

/// One small step of a task.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub id: i64,
    pub text: String,
}

/// The steps of a task still to do, in order.
pub fn steps(db: &Connection, task: i64) -> Result<Vec<Step>> {
    db.prepare("SELECT id, text FROM steps WHERE task = ?1 AND done IS NULL ORDER BY id")?
        .query_map([task], |r| {
            Ok(Step {
                id: r.get(0)?,
                text: r.get(1)?,
            })
        })?
        .collect()
}

/// These are the steps from now on. Those already done stay done.
pub fn set_steps(db: &Connection, task: i64, steps: &[String]) -> Result<()> {
    let change = db.unchecked_transaction()?;
    change.execute("DELETE FROM steps WHERE task = ?1 AND done IS NULL", [task])?;
    for text in steps {
        change.execute(
            "INSERT INTO steps (task, text) VALUES (?1, ?2)",
            params![task, text],
        )?;
    }
    change.commit()
}

pub fn finish_step(db: &Connection, id: i64, now: Timestamp) -> Result<()> {
    db.execute(
        "UPDATE steps SET done = ?2 WHERE id = ?1",
        [id, now.as_second()],
    )?;
    Ok(())
}

pub fn done_since(db: &Connection, from: Timestamp) -> Result<Vec<Task>> {
    done_between(db, from.as_second(), i64::MAX)
}

pub fn done_between(db: &Connection, from: i64, to: i64) -> Result<Vec<Task>> {
    db.prepare("SELECT id, text, due FROM tasks WHERE done >= ?1 AND done < ?2 ORDER BY done, id")?
        .query_map([from, to], read)?
        .collect()
}

/// For each task finished since `from`, oldest first: was it the main one of a plan?
pub fn finished_since(db: &Connection, from: i64) -> Result<Vec<bool>> {
    db.prepare("SELECT main FROM tasks WHERE done >= ?1 ORDER BY done, id")?
        .query_map([from], |r| r.get(0))?
        .collect()
}

pub fn start_focus(db: &Connection, task: Option<i64>, now: i64, ends: i64) -> Result<()> {
    db.execute(
        "INSERT INTO focus (task, started, ends) VALUES (?1, ?2, ?3)",
        params![task, now, ends],
    )?;
    Ok(())
}

pub fn session(db: &Connection) -> Result<Option<Session>> {
    db.query_row(
        "SELECT f.id, f.started, f.ends, t.id, t.text, t.due
         FROM focus f LEFT JOIN tasks t ON t.id = f.task
         WHERE f.finished IS NULL ORDER BY f.id DESC LIMIT 1",
        [],
        |r| {
            let task: Option<i64> = r.get(3)?;
            Ok(Session {
                id: r.get(0)?,
                started: r.get(1)?,
                ends: r.get(2)?,
                task: match task {
                    Some(id) => Some(Task {
                        id,
                        text: r.get(4)?,
                        due: date(r.get(5)?),
                    }),
                    None => None,
                },
            })
        },
    )
    .optional()
}

/// Close whatever is under way. Time past its end doesn't count.
pub fn close_focus(db: &Connection, now: Timestamp) -> Result<()> {
    db.execute(
        "UPDATE focus SET finished = max(started, min(ends, ?1)) WHERE finished IS NULL",
        [now.as_second()],
    )?;
    Ok(())
}

/// Seconds focused in sessions begun since `from`.
pub fn focused_since(db: &Connection, from: Timestamp, now: Timestamp) -> Result<i64> {
    db.query_row(
        "SELECT coalesce(sum(coalesce(finished, max(started, min(ends, ?2))) - started), 0)
         FROM focus WHERE started >= ?1 AND started <= ?2",
        [from.as_second(), now.as_second()],
        |r| r.get(0),
    )
}

/// The task last focused on, if it's still open.
pub fn last_in_hand(db: &Connection) -> Result<Option<Task>> {
    db.query_row(
        "SELECT t.id, t.text, t.due FROM focus f JOIN tasks t ON t.id = f.task
         WHERE t.done IS NULL ORDER BY f.id DESC LIMIT 1",
        [],
        read,
    )
    .optional()
}

/// What the user means by `words`: a number from the list, the exact name, or
/// words found in just one task. Err: the ones it could be (none = no such task).
pub fn find(open: &[Task], words: &str) -> std::result::Result<Task, Vec<Task>> {
    let words = words.trim().trim_start_matches('#').to_lowercase();
    if let Ok(n) = words.parse::<usize>() {
        let at = n.checked_sub(1).and_then(|i| open.get(i));
        return at.cloned().ok_or_else(Vec::new);
    }
    if let Some(task) = open.iter().find(|t| t.text.to_lowercase() == words) {
        return Ok(task.clone());
    }
    let mut hits = open
        .iter()
        .filter(|t| t.text.to_lowercase().contains(&words));
    match (hits.next(), hits.next()) {
        (Some(only), None) => Ok(only.clone()),
        (Some(a), Some(b)) => Err([a, b].into_iter().chain(hits).cloned().collect()),
        _ => Err(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: i64) -> Timestamp {
        Timestamp::from_second(s).unwrap()
    }

    fn texts(tasks: &[Task]) -> Vec<&str> {
        tasks.iter().map(|t| t.text.as_str()).collect()
    }

    #[test]
    fn planning_again_moves_the_main_one_and_adds_no_twins() {
        let db = crate::db::open_in_memory().unwrap();
        plan(&db, &[("report".into(), None), ("gym".into(), None)], at(1)).unwrap();
        plan(&db, &[("GYM".into(), None), ("bank".into(), None)], at(2)).unwrap();
        assert_eq!(texts(&open(&db).unwrap()), ["gym", "report", "bank"]);
    }

    #[test]
    fn what_is_due_comes_first_after_the_main_one() {
        let db = crate::db::open_in_memory().unwrap();
        let day = |d| Some(jiff::civil::date(2026, 12, d));
        plan(
            &db,
            &[("main".into(), None), ("whenever".into(), None)],
            at(1),
        )
        .unwrap();
        add(&db, "later", day(25), at(2)).unwrap();
        add(&db, "sooner", day(23), at(3)).unwrap();
        assert_eq!(
            texts(&open(&db).unwrap()),
            ["main", "sooner", "later", "whenever"]
        );
        assert_eq!(add(&db, "Later", day(22), at(4)).unwrap().due, day(22));
        assert_eq!(texts(&open(&db).unwrap())[1], "later");
    }

    #[test]
    fn finding_a_task() {
        let db = crate::db::open_in_memory().unwrap();
        plan(
            &db,
            &[
                ("Q4 report".into(), None),
                ("tax report".into(), None),
                ("gym".into(), None),
            ],
            at(1),
        )
        .unwrap();
        let all = open(&db).unwrap();
        assert_eq!(find(&all, "2").unwrap().text, "tax report");
        assert_eq!(find(&all, "#3").unwrap().text, "gym");
        assert_eq!(find(&all, "q4").unwrap().text, "Q4 report");
        assert_eq!(find(&all, "report").unwrap_err().len(), 2);
        for missing in ["0", "4", "nap"] {
            assert_eq!(find(&all, missing), Err(vec![]), "{missing}");
        }
    }

    #[test]
    fn focus_time_stops_at_the_end_of_the_session() {
        let db = crate::db::open_in_memory().unwrap();
        let task = add(&db, "report", None, at(0)).unwrap();
        start_focus(&db, Some(task.id), 100, 700).unwrap();
        assert_eq!(focused_since(&db, at(0), at(400)).unwrap(), 300);
        assert_eq!(session(&db).unwrap().unwrap().task, Some(task.clone()));
        close_focus(&db, at(9000)).unwrap();
        assert_eq!(focused_since(&db, at(0), at(9999)).unwrap(), 600);
        assert_eq!(focused_since(&db, at(101), at(9999)).unwrap(), 0);
        assert_eq!(session(&db).unwrap(), None);
        assert_eq!(last_in_hand(&db).unwrap(), Some(task.clone()));
        finish(&db, task.id, at(9999)).unwrap();
        assert_eq!(last_in_hand(&db).unwrap(), None);
        assert_eq!(texts(&done_since(&db, at(9999)).unwrap()), ["report"]);
        assert!(done_since(&db, at(10000)).unwrap().is_empty());
    }
}
