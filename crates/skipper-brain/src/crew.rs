//! The crew: who jobs can be given to besides Skipper, and what each of them may do.

use rusqlite::types::Type;
use rusqlite::{Connection, Error, Result, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use skipper_protocol::{Command, Duty, Paint, command};

use crate::jobs::{Job, Kind};

/// Who does what nobody in the crew takes. Not in the table.
pub const SKIPPER: &str = "Skipper";
const NAME: std::ops::RangeInclusive<usize> = 2..=16;
const MAX_ORDERS: usize = 500;
const MAX_DOLLARS: f64 = 100.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    /// 0: not in the crew yet.
    pub id: i64,
    pub name: String,
    pub paint: Paint,
    pub takes: Vec<Kind>,
    /// Sent with each of their jobs.
    pub orders: String,
    /// The repositories they may work on. None: all of them.
    pub repos: Option<Vec<String>>,
    /// The most a day of their jobs may cost.
    pub dollars: f64,
}

pub fn same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

impl Member {
    /// Fit to be kept, or what to tell the user.
    pub fn checked(mut self) -> std::result::Result<Member, String> {
        self.name = self.name.trim().to_string();
        let plain = self.name.chars().all(char::is_alphanumeric);
        if !plain || !NAME.contains(&self.name.chars().count()) {
            return Err("The name has to be one word of 2 to 16 letters or digits.".into());
        }
        let means = |text: String| command::parse(&text) != Command::Unknown;
        if same(&self.name, SKIPPER)
            || means(self.name.clone())
            || means(format!("{} x", self.name))
            || means(format!("{}: x", self.name))
        {
            return Err(format!("{} means something else to me.", self.name));
        }
        if self.takes.is_empty() {
            return Err("Tick at least one kind of job.".into());
        }
        if !(0.0..=MAX_DOLLARS).contains(&self.dollars) {
            return Err(format!("The limit is 0 to {MAX_DOLLARS} dollars a day."));
        }
        self.orders = self.orders.trim().chars().take(MAX_ORDERS).collect();
        Ok(self)
    }

    /// The badge they wear: the one kind of job they take, or that there are more.
    pub fn duty(&self) -> Duty {
        match self.takes[..] {
            [Kind::Research] => Duty::Research,
            [Kind::CatchUp] => Duty::CatchUp,
            [Kind::Fix] => Duty::Fix,
            _ => Duty::Several,
        }
    }

    /// Why this job is not for them.
    pub fn refuses(&self, job: &Job) -> Option<String> {
        if !self.takes.contains(&job.kind) {
            let kind = match job.kind {
                Kind::Research => "research",
                Kind::CatchUp => "catching up",
                Kind::Fix => "fixes",
            };
            return Some(format!("{} doesn't take {kind}.", self.name));
        }
        let kept_out = |repos: &Vec<String>| !job.repo.is_empty() && !repos.contains(&job.repo);
        let kept_out = self.repos.as_ref().is_some_and(kept_out);
        kept_out.then(|| format!("{} isn't allowed in {}.", self.name, job.repo))
    }
}

fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|e| Error::ToSqlConversionFailure(e.into()))
}

fn from_json<T: DeserializeOwned>(r: &rusqlite::Row<'_>, column: usize) -> Result<T> {
    let text: Option<String> = r.get(column)?;
    serde_json::from_str(text.as_deref().unwrap_or("null"))
        .map_err(|e| Error::FromSqlConversionFailure(column, Type::Text, e.into()))
}

/// Longest serving first.
pub fn all(db: &Connection) -> Result<Vec<Member>> {
    db.prepare("SELECT id, name, paint, takes, orders, repos, dollars FROM crew ORDER BY id")?
        .query_map([], |r| {
            Ok(Member {
                id: r.get(0)?,
                name: r.get(1)?,
                paint: from_json(r, 2)?,
                takes: from_json(r, 3)?,
                orders: r.get(4)?,
                repos: from_json(r, 5)?,
                dollars: r.get(6)?,
            })
        })?
        .collect()
}

/// Take them on, or change the one with this number. Their jobs follow them to a new name.
pub fn save(db: &Connection, m: &Member) -> Result<()> {
    let (paint, takes) = (json(&m.paint)?, json(&m.takes)?);
    let repos = m.repos.as_ref().map(json).transpose()?;
    let tx = db.unchecked_transaction()?;
    if m.id == 0 {
        tx.execute(
            "INSERT INTO crew (name, paint, takes, orders, repos, dollars) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![m.name, paint, takes, m.orders, repos, m.dollars],
        )?;
        return tx.commit();
    }
    let was = "(SELECT name FROM crew WHERE id = ?1)";
    for (table, column) in [
        ("jobs", "worker"),
        ("jobs", "asked"),
        ("job_costs", "worker"),
    ] {
        let sql = format!("UPDATE {table} SET {column} = ?2 WHERE {column} = {was}");
        tx.execute(&sql, params![m.id, m.name])?;
    }
    tx.execute(
        "UPDATE crew SET name = ?2, paint = ?3, takes = ?4, orders = ?5, repos = ?6, dollars = ?7 WHERE id = ?1",
        params![m.id, m.name, paint, takes, m.orders, repos, m.dollars],
    )?;
    tx.commit()
}

/// Let them go. What was waiting for them is for anyone now.
pub fn remove(db: &Connection, m: &Member) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    let sql = "UPDATE jobs SET asked = '' WHERE asked = ?1 AND state = 'waiting'";
    tx.execute(sql, [&m.name])?;
    tx.execute("DELETE FROM crew WHERE id = ?1", [m.id])?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str) -> Member {
        Member {
            id: 0,
            name: name.into(),
            paint: Paint::Violet,
            takes: vec![Kind::Fix, Kind::Research],
            orders: " Be brief. ".into(),
            repos: Some(vec!["skipper".into()]),
            dollars: 1.5,
        }
    }

    #[test]
    fn a_member_is_kept_changed_and_let_go() {
        let db = crate::db::open_in_memory().unwrap();
        let first: Vec<String> = all(&db).unwrap().into_iter().map(|m| m.name).collect();
        assert_eq!(first, ["Scout", "Ledger", "Wrench"]);
        save(&db, &member("Ada").checked().unwrap()).unwrap();
        let mut ada = all(&db).unwrap().pop().unwrap();
        assert_eq!((ada.orders.as_str(), ada.dollars), ("Be brief.", 1.5));
        assert_eq!(ada.repos, Some(vec!["skipper".into()]));
        ada.name = "Bolt".into();
        ada.repos = None;
        save(&db, &ada).unwrap();
        assert_eq!(all(&db).unwrap().pop(), Some(ada.clone()));
        remove(&db, &ada).unwrap();
        assert_eq!(all(&db).unwrap().len(), 3);
    }

    #[test]
    fn the_badge_follows_the_jobs() {
        use Kind::*;
        for (takes, duty) in [
            (vec![Research], Duty::Research),
            (vec![CatchUp], Duty::CatchUp),
            (vec![Fix], Duty::Fix),
            (vec![Research, Fix], Duty::Several),
            (vec![Research, CatchUp, Fix], Duty::Several),
        ] {
            let ada = Member {
                takes,
                ..member("Ada")
            };
            assert_eq!(ada.duty(), duty);
        }
    }

    #[test]
    fn a_name_can_be_said_to_him_and_means_nothing_else() {
        for bad in [
            "",
            "A",
            "two words",
            "a:b",
            "skipper",
            "Todo",
            "research",
            "list",
            "10",
            "abcdefghijklmnopq",
        ] {
            assert!(member(bad).checked().is_err(), "{bad}");
        }
        for good in ["Scout", " Zoé ", "R2"] {
            assert!(member(good).checked().is_ok(), "{good}");
        }
        let mut broke = member("Ada");
        broke.dollars = f64::NAN;
        assert!(broke.checked().is_err());
    }
}
