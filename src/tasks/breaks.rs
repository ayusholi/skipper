//! When to suggest a break. Fed with the wall clock and how long input has been
//! quiet; the wall clock, because time asleep (suspend) counts as a break.

use std::time::{Duration, SystemTime};

/// This long without input is a real break.
const REAL_BREAK: Duration = Duration::from_secs(5 * 60);
/// After a nudge, leave it this long.
const AGAIN_AFTER: Duration = Duration::from_secs(30 * 60);
/// Only speak to someone who's actually there.
const PRESENT: Duration = Duration::from_secs(60);

pub struct Breaks {
    /// Zero = never nudge.
    after: Duration,
    active_since: Option<SystemTime>,
    last_seen: Option<SystemTime>,
    nudged: Option<SystemTime>,
}

impl Breaks {
    pub fn new(after_minutes: u32) -> Breaks {
        Breaks {
            after: Duration::from_secs(u64::from(after_minutes) * 60),
            active_since: None,
            last_seen: None,
            nudged: None,
        }
    }

    /// Take in a reading. Some(minutes worked) when a nudge is due; call
    /// `nudged` if it was actually shown, otherwise it stays due.
    pub fn update(&mut self, now: SystemTime, idle: Duration) -> Option<u64> {
        let slept = self
            .last_seen
            .replace(now)
            .is_some_and(|then| now.duration_since(then).is_ok_and(|gap| gap >= REAL_BREAK));
        if slept || idle >= REAL_BREAK {
            self.active_since = None;
            self.nudged = None;
        }
        if idle >= REAL_BREAK {
            return None;
        }
        let since = *self
            .active_since
            .get_or_insert_with(|| now.checked_sub(idle).unwrap_or(now));
        let worked = now.duration_since(since).unwrap_or_default();
        let rested = self
            .nudged
            .is_none_or(|at| now.duration_since(at).is_ok_and(|gap| gap >= AGAIN_AFTER));
        (!self.after.is_zero() && worked >= self.after && idle < PRESENT && rested)
            .then_some(worked.as_secs() / 60)
    }

    pub fn nudged(&mut self, now: SystemTime) {
        self.nudged = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: u64 = 15;

    struct Day {
        breaks: Breaks,
        secs: u64,
    }

    impl Day {
        fn new(after: u32) -> Day {
            let mut day = Day {
                breaks: Breaks::new(after),
                secs: 1_000_000,
            };
            let now = day.now();
            day.breaks.update(now, Duration::ZERO);
            day
        }

        fn now(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH + Duration::from_secs(self.secs)
        }

        /// Poll for `minutes`, with input idle as given. Returns the minute marks
        /// (from the start of this call) at which a nudge was shown.
        fn run(&mut self, minutes: u64, idle: impl Fn(u64) -> u64) -> Vec<u64> {
            let mut at = Vec::new();
            for t in (STEP..=minutes * 60).step_by(STEP as usize) {
                self.secs += STEP;
                let now = self.now();
                if self
                    .breaks
                    .update(now, Duration::from_secs(idle(t)))
                    .is_some()
                {
                    self.breaks.nudged(now);
                    at.push(t / 60);
                }
            }
            at
        }
    }

    #[test]
    fn one_nudge_then_thirty_minutes_of_peace() {
        let mut day = Day::new(50);
        assert_eq!(day.run(115, |_| 1), [50, 80, 110]);
    }

    #[test]
    fn short_pauses_do_not_count_as_a_break() {
        let mut day = Day::new(50);
        // Four idle minutes out of every ten.
        let idle = |t: u64| (t % 600).saturating_sub(360);
        let at = day.run(60, idle);
        assert_eq!(at.len(), 1, "{at:?}");
        assert!((50..=55).contains(&at[0]), "{at:?}");
    }

    #[test]
    fn a_real_break_starts_the_count_again() {
        let mut day = Day::new(50);
        assert_eq!(day.run(60, |_| 1), [50]);
        assert_eq!(day.run(6, |t| t), [] as [u64; 0]);
        // Fresh count, and the old cooldown is forgotten.
        assert_eq!(day.run(55, |_| 1), [50]);
    }

    #[test]
    fn time_suspended_is_a_break() {
        let mut day = Day::new(50);
        assert_eq!(day.run(40, |_| 1), [] as [u64; 0]);
        day.secs += 3600;
        assert_eq!(day.run(40, |_| 1), [] as [u64; 0]);
    }

    #[test]
    fn nobody_is_nudged_while_away_from_the_keys() {
        let mut day = Day::new(50);
        assert_eq!(day.run(49, |_| 1), [] as [u64; 0]);
        assert_eq!(day.run(3, |t| 60 + t), [] as [u64; 0]);
        assert_eq!(day.run(1, |_| 1), [0]);
    }

    #[test]
    fn a_nudge_that_could_not_be_shown_stays_due() {
        let mut day = Day::new(1);
        day.run(0, |_| 1);
        for _ in 0..3 {
            day.secs += 60;
            day.breaks.update(day.now(), Duration::ZERO);
        }
        day.secs += 15;
        assert!(day.breaks.update(day.now(), Duration::ZERO).is_some());
    }

    #[test]
    fn zero_minutes_switches_nudges_off() {
        assert_eq!(Day::new(0).run(120, |_| 1), [] as [u64; 0]);
    }
}
