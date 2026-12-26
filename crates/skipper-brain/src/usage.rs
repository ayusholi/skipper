//! Time at the screen: storing it, adding it up, and what it says about the user's hours.

use std::collections::{BTreeMap, HashSet};

use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use rusqlite::{Connection, Result, params};
use skipper_protocol::AppTime;

const HOUR: i64 = 3600;
/// More than this in one report isn't believable.
const MAX_SPANS: usize = 1000;
const MAX_NAME: usize = 60;
/// Habits are read from this many days...
const LOOK_BACK: i64 = 28 * 24 * HOUR;
/// ...once this many of them were spent at the screen,
const MIN_DAYS: usize = 7;
/// and only from hours seen on this many days.
const MIN_HOUR_DAYS: usize = 3;

pub fn record(db: &Connection, spans: &[AppTime]) -> Result<()> {
    let change = db.unchecked_transaction()?;
    for s in spans.iter().take(MAX_SPANS) {
        let app: String = s.app.trim().chars().take(MAX_NAME).collect();
        change.execute(
            "INSERT INTO usage (hour, app, millis, switches) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (hour, app) DO UPDATE SET
                millis = min(millis + excluded.millis, 3600000),
                switches = switches + excluded.switches",
            params![s.hour, app, s.millis.min(3_600_000) as i64, s.switches],
        )?;
    }
    change.commit()
}

#[derive(Debug, Default, PartialEq)]
pub struct Total {
    pub seconds: i64,
    pub switches: i64,
    /// Known apps and their seconds, most used first.
    pub apps: Vec<(String, i64)>,
}

pub fn total(db: &Connection, from: Timestamp, to: Timestamp) -> Result<Total> {
    let mut total = Total::default();
    let mut query = db.prepare(
        "SELECT app, sum(millis) / 1000, sum(switches) FROM usage
         WHERE hour >= ?1 AND hour < ?2 GROUP BY app ORDER BY sum(millis) DESC, app",
    )?;
    let mut rows = query.query([from.as_second(), to.as_second()])?;
    while let Some(row) = rows.next()? {
        let (app, seconds): (String, i64) = (row.get(0)?, row.get(1)?);
        total.seconds += seconds;
        total.switches += row.get::<_, i64>(2)?;
        if !app.is_empty() {
            total.apps.push((app, seconds));
        }
    }
    Ok(total)
}

/// Minutes at the screen in each hour since `from`, first used to last, gaps included.
pub fn hours(db: &Connection, from: Timestamp, tz: &TimeZone) -> Result<Vec<(String, i64)>> {
    let used: BTreeMap<i64, i64> = db
        .prepare(
            "SELECT hour, sum(millis) / 60000 FROM usage
             WHERE hour >= ?1 AND hour < ?1 + 86400 GROUP BY hour",
        )?
        .query_map([from.as_second()], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    let (Some((&first, _)), Some((&last, _))) = (used.first_key_value(), used.last_key_value())
    else {
        return Ok(Vec::new());
    };
    let hours = (first..=last).step_by(HOUR as usize).map(|hour| {
        let at = local(hour, tz).map(|t| t.strftime("%-H:%M").to_string());
        let minutes = used.get(&hour).copied().unwrap_or(0).min(60);
        (at.unwrap_or_default(), minutes)
    });
    Ok(hours.collect())
}

/// Local days with any use, from `from` on.
pub fn days(db: &Connection, from: Timestamp, tz: &TimeZone) -> Result<usize> {
    let hours: Vec<i64> = db
        .prepare("SELECT DISTINCT hour FROM usage WHERE hour >= ?1")?
        .query_map([from.as_second()], |r| r.get(0))?
        .collect::<Result<_>>()?;
    let days: HashSet<_> = hours.iter().filter_map(|&h| local(h, tz)).collect();
    Ok(days
        .into_iter()
        .map(|t| t.date())
        .collect::<HashSet<_>>()
        .len())
}

fn local(second: i64, tz: &TimeZone) -> Option<ZonedDateTime> {
    Some(ZonedDateTime::new(
        Timestamp::from_second(second).ok()?,
        tz.clone(),
    ))
}

#[derive(Default)]
struct Hour {
    days: HashSet<jiff::civil::Date>,
    millis: i64,
    switches: i64,
    focused: i64,
    done: i64,
}

impl Hour {
    /// Per hour at the screen: time in focus sessions, tasks finished, and staying put
    /// rather than hopping between apps.
    fn score(&self) -> f64 {
        let hours = self.millis as f64 / 3_600_000.0;
        let minutes_per_switch = hours * 60.0 / self.switches.max(1) as f64;
        let focused = (self.focused as f64 / HOUR as f64 / hours).min(1.0);
        focused + 0.5 * (self.done as f64 / hours).min(2.0) + 0.05 * minutes_per_switch.min(10.0)
    }
}

/// The two-hour stretches (by the hour they begin) that go best and worst.
/// None until there's enough to tell.
pub fn habits(db: &Connection, now: &ZonedDateTime) -> Result<Option<(i8, i8)>> {
    let tz = now.time_zone();
    let from = now.timestamp().as_second() - LOOK_BACK;
    let mut hours: BTreeMap<i8, Hour> = BTreeMap::new();
    let mut all_days = HashSet::new();
    let mut query = db.prepare(
        "SELECT hour, sum(millis), sum(switches) FROM usage WHERE hour >= ?1 GROUP BY hour",
    )?;
    let mut rows = query.query([from])?;
    while let Some(row) = rows.next()? {
        let Some(at) = local(row.get(0)?, tz) else {
            continue;
        };
        let hour = hours.entry(at.hour()).or_default();
        hour.days.insert(at.date());
        all_days.insert(at.date());
        hour.millis += row.get::<_, i64>(1)?;
        hour.switches += row.get::<_, i64>(2)?;
    }
    if all_days.len() < MIN_DAYS {
        return Ok(None);
    }
    let mut query = db.prepare(
        "SELECT started, finished FROM focus WHERE started >= ?1 AND finished > started",
    )?;
    let mut rows = query.query([from])?;
    while let Some(row) = rows.next()? {
        let (mut at, end): (i64, i64) = (row.get(0)?, row.get(1)?);
        while at < end {
            let next = (at - at.rem_euclid(HOUR) + HOUR).min(end);
            if let Some(hour) = local(at, tz).and_then(|t| hours.get_mut(&t.hour())) {
                hour.focused += next - at;
            }
            at = next;
        }
    }
    let mut query = db.prepare("SELECT done FROM tasks WHERE done >= ?1")?;
    let mut rows = query.query([from])?;
    while let Some(row) = rows.next()? {
        if let Some(hour) = local(row.get(0)?, tz).and_then(|t| hours.get_mut(&t.hour())) {
            hour.done += 1;
        }
    }
    let score = |h: i8| {
        hours
            .get(&h)
            .filter(|x| x.days.len() >= MIN_HOUR_DAYS && x.millis >= HOUR * 1000)
            .map(Hour::score)
    };
    let mut stretches: Vec<(f64, i8)> = (0..23)
        .filter_map(|h| Some((score(h)? + score(h + 1)?, h)))
        .collect();
    stretches.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(match (stretches.first(), stretches.last()) {
        // Too alike to call one better.
        (Some(best), Some(worst)) if best.0 - worst.0 > 0.1 && best.1.abs_diff(worst.1) >= 2 => {
            Some((best.1, worst.1))
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(hour: i64, app: &str, minutes: u64, switches: u32) -> AppTime {
        AppTime {
            hour: hour * HOUR,
            app: app.into(),
            millis: minutes * 60_000,
            switches,
        }
    }

    fn at(hour: i64) -> Timestamp {
        Timestamp::from_second(hour * HOUR).unwrap()
    }

    #[test]
    fn hours_run_from_first_to_last_with_the_gaps() {
        let db = crate::db::open_in_memory().unwrap();
        let utc = TimeZone::UTC;
        assert!(hours(&db, at(0), &utc).unwrap().is_empty());
        record(
            &db,
            &[
                span(9, "Brave", 40, 0),
                span(9, "Code", 30, 0),
                span(11, "Code", 5, 0),
            ],
        )
        .unwrap();
        let got = hours(&db, at(0), &utc).unwrap();
        let want = [("9:00", 60), ("10:00", 0), ("11:00", 5)].map(|(h, m)| (h.to_string(), m));
        assert_eq!(got, want);
        assert!(hours(&db, at(12), &utc).unwrap().is_empty());
    }

    #[test]
    fn time_adds_up_by_app() {
        let db = crate::db::open_in_memory().unwrap();
        record(&db, &[span(10, "Code", 5, 1), span(10, "", 2, 0)]).unwrap();
        record(&db, &[span(10, "Code", 5, 2), span(11, "Brave", 20, 1)]).unwrap();
        let t = total(&db, at(10), at(12)).unwrap();
        assert_eq!((t.seconds, t.switches), (32 * 60, 4));
        assert_eq!(t.apps, [("Brave".into(), 1200), ("Code".into(), 600)]);
        assert_eq!(total(&db, at(12), at(13)).unwrap(), Total::default());
        // No hour holds more than an hour.
        record(&db, &[span(10, "Code", 5000, 0)]).unwrap();
        assert_eq!(total(&db, at(10), at(11)).unwrap().apps[0].1, 3600);
    }

    #[test]
    fn the_best_hours_need_a_week_and_come_from_focus_and_calm() {
        let db = crate::db::open_in_memory().unwrap();
        let start = 20_000 * 24;
        let mut seen = None;
        for day in 0..8 {
            let d = start + day * 24;
            for h in [9, 10, 15, 16] {
                let switches = if h < 12 { 4 } else { 60 };
                record(&db, &[span(d + h, "Code", 50, switches)]).unwrap();
            }
            crate::tasks::start_focus(&db, None, (d + 9) * HOUR, (d + 10) * HOUR).unwrap();
            crate::tasks::close_focus(&db, at(d + 11)).unwrap();
            seen = habits(&db, &ZonedDateTime::new(at(d + 20), TimeZone::UTC)).unwrap();
            assert_eq!(seen.is_some(), day >= 6, "day {day}");
        }
        assert_eq!(seen, Some((9, 15)));
        assert_eq!(days(&db, at(start), &TimeZone::UTC).unwrap(), 8);
    }
}
