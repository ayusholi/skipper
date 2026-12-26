//! What stands in his corner: a cube for each task finished today, a plant that grows with
//! the month's focus, the crate of things to keep and, on a Sunday evening, a painting of
//! the week. The brain says what is there; the body draws it. All but the crate is worked
//! out from the tasks and focus sessions already on record.

use jiff::civil::{Date, Weekday};
use jiff::{Timestamp, ToSpan};
use skipper_protocol::{BrainCommand, Place};

use super::work::{About, hours, shown};
use super::{Mind, Out, clip, late, ok, url_action};
use crate::kept::{self, Kept};
use crate::persona::relationship;
use crate::tasks::{self, Task};

/// Hours of focus in the month that bring the plant to its next size.
const GROWS_AT: [i64; 4] = [1, 3, 8, 20];
/// He starts a new day at this hour: until then the cubes are still last night's.
const DAWN: i8 = 5;
/// When he last cleared up, in seconds, and the Sunday whose painting is up. In `meta`.
const CLEARED: &str = "corner_cleared";
const PAINTED: &str = "corner_painted";
/// The Sunday he last asked about what was left in the crate. In `meta`.
const CRATE_ASKED: &str = "crate_asked";
/// He asks about the crate between these hours.
const ASKING_HOURS: std::ops::Range<i8> = 10..20;
/// Things from the crate named at once, and the most of each that is shown.
const SHOWN: usize = 3;
const LISTED: usize = 12;
const THING_SHOWN: usize = 80;
/// Months and weeks kept on the panel.
const MONTHS_BACK: i64 = 12;
const WEEKS_BACK: i64 = 12;

fn thing(k: &Kept) -> String {
    clip(&k.text, THING_SHOWN)
}

impl Mind {
    fn date_from_meta(&self, key: &str) -> Option<Date> {
        ok(relationship::meta(&self.db, key))?.parse().ok()
    }

    /// Seconds since 1970 at `hour` on `day`, where the user is.
    fn at_hour(&self, day: Date, hour: i8) -> i64 {
        let zone = self.clock.now().time_zone().clone();
        day.at(hour, 0, 0, 0)
            .to_zoned_datetime(zone)
            .map_or(0, |t| t.timestamp().as_second())
    }

    /// When this day of his began.
    fn dawn(&self) -> i64 {
        let now = self.clock.now();
        let today = now.date();
        let day = match now.hour() < DAWN {
            true => today.yesterday().unwrap_or(today),
            false => today,
        };
        self.at_hour(day, DAWN)
    }

    fn cleared(&self) -> i64 {
        let kept = ok(relationship::meta(&self.db, CLEARED)).and_then(|v| v.parse().ok());
        kept.unwrap_or_else(|| {
            let dawn = self.dawn();
            ok(relationship::set_meta(&self.db, CLEARED, &dawn.to_string()));
            dawn
        })
    }

    /// Minutes of focus in sessions begun from `first` up to but not on `end`.
    fn focused_between(&self, first: Date, end: Date) -> i64 {
        let at = |day| Timestamp::from_second(self.at_hour(day, 0)).unwrap_or(Timestamp::MIN);
        let last = (at(end) - 1.second()).min(self.now());
        ok(tasks::focused_since(&self.db, at(first), last)) / 60
    }

    /// How big the plant got, or has got so far, in the month that begins on `first`.
    pub(super) fn plant(&self, first: Date) -> u8 {
        let end = first.checked_add(1.month()).unwrap_or(first);
        let spent = self.focused_between(first, end);
        GROWS_AT.iter().filter(|h| spent >= **h * 60).count() as u8
    }

    /// Minutes of focus on each day of the week that ends on `sunday`.
    fn week_of_focus(&self, sunday: Date) -> Vec<u32> {
        let day = |ago: i64| {
            let day = sunday.checked_sub(ago.days()).unwrap_or(sunday);
            self.focused_between(day, day.tomorrow().unwrap_or(day)) as u32
        };
        (0..7).rev().map(day).collect()
    }

    /// Everything that stands there now.
    fn corner(&self, show: bool) -> BrainCommand {
        let painted = self.date_from_meta(PAINTED);
        BrainCommand::Corner {
            cubes: ok(tasks::finished_since(&self.db, self.cleared())),
            plant: self.plant(self.clock.now().date().first_of_month()),
            kept: ok(kept::all(&self.db)).len() as u32,
            painting: painted.map_or(Vec::new(), |sunday| self.week_of_focus(sunday)),
            show,
        }
    }

    /// Tell each body whose picture of the corner is out of date, or all of them at a moment
    /// that matters.
    pub(super) fn corners(&mut self, out: &mut Vec<Out>) {
        let show = std::mem::take(&mut self.work.show_corner);
        let stands = self.corner(false);
        for body in self.connected_bodies() {
            let device = self.device(&body);
            if !show && device.corner.as_ref() == Some(&stands) {
                continue;
            }
            device.corner = Some(stands.clone());
            let command = self.corner(show);
            out.push(Out { to: body, command });
        }
    }

    /// Yesterday's cubes and Sunday's painting go once the user is there to see it.
    pub(super) fn clear_corner(&mut self, body: &str, out: &mut Vec<Out>) {
        let dawn = self.dawn();
        if self.cleared() >= dawn {
            return;
        }
        let cubes = ok(tasks::finished_since(&self.db, self.cleared())).len();
        let painting = self.date_from_meta(PAINTED).is_some();
        if cubes == 0 && !painting {
            return;
        }
        if self.unfit(body).is_some() {
            return;
        }
        ok(relationship::set_meta(&self.db, CLEARED, &dawn.to_string()));
        ok(relationship::set_meta(&self.db, PAINTED, ""));
        self.work.show_corner = true;
        self.note("cleared his corner".into());
        self.deed("Cleared his corner", "A new day had begun.");
        self.act_out(body, "clear_corner", Place::Home, false, out);
    }

    // ---- Sunday --------------------------------------------------------------------

    /// The week as a picture, on Sunday evening. The panel has every week, seen or not.
    pub(super) fn paint_week(&mut self, body: &str, out: &mut Vec<Out>) {
        let today = self.clock.now().date();
        if today.weekday() != Weekday::Sunday
            || !self.is_evening()
            || self.date_from_meta(PAINTED) == Some(today)
        {
            return;
        }
        let week = self.week_of_focus(today);
        let all: u32 = week.iter().sum();
        if all == 0 || self.unfit(body).is_some() {
            return;
        }
        ok(relationship::set_meta(
            &self.db,
            PAINTED,
            &today.to_string(),
        ));
        self.work.show_corner = true;
        self.note("painted the week".into());
        self.deed("Painted your week", "It was Sunday evening.");
        self.act_out(body, "paint", Place::Home, false, out);
        let best = (0..7).max_by_key(|i| (week[*i], std::cmp::Reverse(*i)));
        let best = best.and_then(|i| today.checked_sub((6 - i as i64).days()).ok());
        let best = best.map_or(String::new(), |d| d.strftime("%A").to_string());
        let spent = hours(i64::from(all) * 60);
        let share = match week.iter().filter(|m| **m > 0).count() {
            1 => "all of it",
            _ => "the most",
        };
        let text = format!("Your week, painted. {spent} of focus, {share} on {best}.");
        self.reply(body, text, out);
    }

    /// On Sunday, what no task has needed: keep it or clear it out?
    pub(super) fn ask_crate(&mut self, body: &str, out: &mut Vec<Out>) {
        let now = self.clock.now();
        let today = now.date();
        if today.weekday() != Weekday::Sunday
            || !ASKING_HOURS.contains(&now.hour())
            || self.date_from_meta(CRATE_ASKED) == Some(today)
        {
            return;
        }
        let midnight = self.start_of_day().as_second();
        let mut left = ok(kept::never_fitted(&self.db, midnight));
        if left.is_empty() || self.unfit(body).is_some() {
            return;
        }
        ok(relationship::set_meta(
            &self.db,
            CRATE_ASKED,
            &today.to_string(),
        ));
        left.truncate(SHOWN);
        self.note(format!("asked about {} things in the crate", left.len()));
        self.deed(
            "Asked about the crate",
            "No task had needed what was in it.",
        );
        let list: Vec<String> = left.iter().map(|k| format!("- {}", thing(k))).collect();
        let text = format!(
            "In the crate, and never needed so far:\n{}\nKeep it all?",
            list.join("\n")
        );
        let about = About::Crate(left.iter().map(|k| k.id).collect());
        let ask = self.ask(body, about, text, "Keep it", "Clear it out");
        out.push(ask);
    }

    pub(super) fn crate_answered(
        &mut self,
        body: &str,
        things: &[i64],
        keep: bool,
        out: &mut Vec<Out>,
    ) {
        if keep {
            return self.reply(body, "It stays.", out);
        }
        for id in things {
            ok(kept::remove(&self.db, *id));
        }
        self.reply(body, "Cleared out.", out);
    }

    // ---- the crate -------------------------------------------------------------------

    pub(super) fn keep_this(&mut self, body: &str, text: &str, out: &mut Vec<Out>) {
        let text = match kept::add(&self.db, text, self.now()) {
            Ok(true) => "In the crate. I'll bring it up when a task needs it.",
            Ok(false) => "That's in the crate already.",
            Err(e) => {
                tracing::warn!("database: {e}");
                "That didn't go in. See the brain's log."
            }
        };
        self.reply(body, text, out);
    }

    /// "crate" lists it. "crate 2" takes the second thing out, and opens it if it's a link.
    pub(super) fn open_crate(
        &mut self,
        body: &str,
        number: Option<u32>,
        late_by: u64,
        out: &mut Vec<Out>,
    ) {
        let all = ok(kept::all(&self.db));
        if all.is_empty() {
            let text = "The crate is empty. Type keep, then a link or a note.";
            return self.reply(body, text, out);
        }
        let Some(number) = number else {
            // The latest matter most, and keep their numbers.
            let skipped = all.len().saturating_sub(LISTED);
            let mut lines: Vec<String> = (1..)
                .zip(&all)
                .skip(skipped)
                .map(|(n, k)| format!("{n}. {}", clip(&k.text, THING_SHOWN / 2)))
                .collect();
            if skipped > 0 {
                lines.insert(0, format!("{skipped} older ones are on the panel."));
            }
            lines.push("To take one out, type crate and its number.".into());
            return self.reply(body, lines.join("\n"), out);
        };
        // The numbers may have moved on since it was typed.
        if late_by > super::ORDER_STALE {
            return out.push(late(body));
        }
        let Some(taken) = all.get(number as usize - 1) else {
            return self.reply(body, format!("There is no number {number} in it."), out);
        };
        ok(kept::remove(&self.db, taken.id));
        self.note(format!("took #{} out of the crate", taken.id));
        self.reply(body, format!("From the crate: {}", taken.text), out);
        if let Some(link) = taken.link() {
            self.run(body, false, "it".into(), url_action(link.into()), out);
        }
    }

    /// What in the crate could be of use for `task`, as lines to add. It stays in there.
    pub(super) fn bring_up_kept(&mut self, task: &Task) -> String {
        let fit = ok(kept::fitting(&self.db, &task.text, self.now()));
        if fit.is_empty() {
            return String::new();
        }
        let why = format!("It shares words with {}.", shown(task));
        self.deed("Brought up something from the crate", &why);
        let lines = fit.iter().take(SHOWN);
        let lines =
            lines.map(|(n, k)| format!("\nIn the crate: {} (crate {n} takes it out)", thing(k)));
        lines.collect()
    }

    /// For a model: the crate, minus whatever came from mail. Never the page behind a link.
    pub(super) fn crate_facts(&self) -> Option<String> {
        let all = ok(kept::all(&self.db));
        let mut kept = all.iter().rev().map(Kept::without_keys);
        let kept: Vec<String> = kept
            .by_ref()
            .filter(|text| !self.private(std::slice::from_ref(text)))
            .take(super::LIST_SHOWN)
            .map(|text| clip(&text, THING_SHOWN))
            .collect();
        (!kept.is_empty()).then(|| {
            format!(
                "In the crate, things they told you to keep: {}.",
                kept.join("; ")
            )
        })
    }

    // ---- for the panel -----------------------------------------------------------------

    /// Past months with something grown, latest first, as "November 2026" and its size.
    pub(super) fn plants(&self) -> Vec<(String, u8)> {
        let this = self.clock.now().date().first_of_month();
        let months = (0..MONTHS_BACK).filter_map(|ago| this.checked_sub(ago.months()).ok());
        months
            .map(|first| (first.strftime("%B %Y").to_string(), self.plant(first)))
            .filter(|(_, size)| *size > 0)
            .collect()
    }

    /// Finished weeks with any focus in them, latest first: the Sunday, and minutes by day.
    pub(super) fn paintings(&self) -> Vec<(String, Vec<u32>)> {
        let today = self.clock.now().date();
        let since = today.weekday().to_sunday_zero_offset() as i64;
        let last = match since == 0 && !self.is_evening() {
            true => 7,
            false => since,
        };
        let sundays = (0..WEEKS_BACK).filter_map(|w| today.checked_sub((last + 7 * w).days()).ok());
        sundays
            .map(|sunday| (sunday.to_string(), self.week_of_focus(sunday)))
            .filter(|(_, week)| week.iter().any(|m| *m > 0))
            .collect()
    }

    pub fn panel_uncrate(&mut self, id: i64) -> (String, Vec<Out>) {
        ok(kept::remove(&self.db, id));
        let mut out = Vec::new();
        self.corners(&mut out);
        ("Out of the crate.".into(), out)
    }
}
