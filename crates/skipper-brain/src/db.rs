//! All brain state lives in one SQLite file. Schema changes are numbered
//! migrations; the number reached is kept in SQLite's `user_version`.

use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use rusqlite::Connection;

/// Migration 1 is the first entry. Never edit one that has shipped: add another.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_meta.sql"),
    include_str!("../migrations/0002_persona.sql"),
    include_str!("../migrations/0003_mail.sql"),
    include_str!("../migrations/0004_activity.sql"),
    include_str!("../migrations/0005_work.sql"),
    include_str!("../migrations/0006_usage.sql"),
    include_str!("../migrations/0007_deeds.sql"),
    include_str!("../migrations/0008_memory.sql"),
    include_str!("../migrations/0009_day.sql"),
    include_str!("../migrations/0010_kept.sql"),
    include_str!("../migrations/0011_jobs.sql"),
    include_str!("../migrations/0012_crew.sql"),
];

/// Open (or create) the database and bring it up to date.
pub fn open(path: &Path) -> Result<Connection, String> {
    let fail = |e: &dyn std::fmt::Display| format!("database {}: {e}", path.display());
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .map_err(|e| fail(&e))?;
    // Made by us first so it is never readable by others, not even briefly.
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map_err(|e| fail(&e))?;
    let mut db = Connection::open(path).map_err(|e| fail(&e))?;
    migrate(&mut db, MIGRATIONS).map_err(|e| fail(&e))?;
    Ok(db)
}

/// A throwaway database, fully migrated. For tests.
pub fn open_in_memory() -> Result<Connection, String> {
    let mut db = Connection::open_in_memory().map_err(|e| e.to_string())?;
    migrate(&mut db, MIGRATIONS)?;
    Ok(db)
}

pub fn schema_version(db: &Connection) -> Result<usize, String> {
    db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
        .map_err(|e| e.to_string())
        .and_then(|n| usize::try_from(n).map_err(|e| e.to_string()))
}

/// Apply whatever hasn't been applied yet, each in its own transaction.
fn migrate(db: &mut Connection, migrations: &[&str]) -> Result<(), String> {
    let done = schema_version(db)?;
    if done > migrations.len() {
        return Err(format!(
            "schema {done} is newer than this build knows ({}); install a newer brain",
            migrations.len()
        ));
    }
    for (index, sql) in migrations.iter().enumerate().skip(done) {
        let number = index + 1;
        let failed = |e: rusqlite::Error| format!("migration {number}: {e}");
        let step = db.transaction().map_err(failed)?;
        step.execute_batch(sql).map_err(failed)?;
        step.pragma_update(None, "user_version", number as i64)
            .map_err(failed)?;
        step.commit().map_err(failed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::test_dir;

    fn created_at(db: &Connection) -> String {
        db.query_row("SELECT value FROM meta WHERE key = 'created_at'", [], |r| {
            r.get(0)
        })
        .unwrap()
    }

    #[test]
    fn a_new_database_gets_the_meta_table_and_is_private() {
        let path = test_dir("db-new").join("nested/brain.db");
        let db = open(&path).unwrap();
        assert_eq!(schema_version(&db).unwrap(), MIGRATIONS.len());
        assert!(!created_at(&db).is_empty());
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn every_migration_applies() {
        let db = open_in_memory().unwrap();
        assert_eq!(schema_version(&db).unwrap(), 12);
        db.execute(
            "INSERT INTO activity_log (at, activity, outcome) VALUES (1, 'nap', 'done')",
            [],
        )
        .unwrap();
    }

    #[test]
    fn opening_again_changes_nothing() {
        let path = test_dir("db-again").join("brain.db");
        let first = created_at(&open(&path).unwrap());
        assert_eq!(created_at(&open(&path).unwrap()), first);
    }

    #[test]
    fn only_new_migrations_run() {
        let mut db = Connection::open_in_memory().unwrap();
        let one = "CREATE TABLE a (x);";
        migrate(&mut db, &[one]).unwrap();
        // Running `one` again would fail with "table a already exists".
        migrate(&mut db, &[one, "INSERT INTO a VALUES (1);"]).unwrap();
        assert_eq!(schema_version(&db).unwrap(), 2);
    }

    #[test]
    fn a_failing_migration_leaves_no_half_state() {
        let mut db = Connection::open_in_memory().unwrap();
        let bad = "CREATE TABLE b (x); this is not sql;";
        assert!(migrate(&mut db, &["CREATE TABLE a (x);", bad]).is_err());
        assert_eq!(schema_version(&db).unwrap(), 1);
        assert!(db.execute("SELECT * FROM b", []).is_err());
    }

    #[test]
    fn a_database_from_a_newer_build_is_refused() {
        let mut db = Connection::open_in_memory().unwrap();
        db.pragma_update(None, "user_version", 11).unwrap();
        assert!(migrate(&mut db, &["CREATE TABLE a (x);"]).is_err());
    }
}
