//! When to suggest a break. Fed with the wall clock and how long input has been
//! quiet; the wall clock, because time asleep (suspend) counts as a break.

use std::time::{Duration, SystemTime};

/// This long without input is a real break.
const REAL_BREAK: Duration = Duration::from_secs(5 * 60);
/// Only speak to someone who's actually there.
const PRESENT: Duration = Duration::from_secs(60);

pub struct Breaks {
    /// Zero = never nudge.
    after: Duration,
    active_since: Option<SystemTime>,
    last_seen: Option<SystemTime>,
}

impl Breaks {
    pub fn new(after_minutes: u32) -> Breaks {
        Breaks {
            after: Duration::from_secs(u64::from(after_minutes) * 60),
            active_since: None,
            last_seen: None,
        }
    }

    /// Take in a reading. Some(minutes worked) while a break is overdue. How
    /// often to mention it is the behaviour engine's business.
    pub fn update(&mut self, now: SystemTime, idle: Duration) -> Option<u64> {
        let slept = self
            .last_seen
            .replace(now)
            .is_some_and(|then| now.duration_since(then).is_ok_and(|gap| gap >= REAL_BREAK));
        if slept || idle >= REAL_BREAK {
            self.active_since = None;
        }
        if idle >= REAL_BREAK {
            return None;
        }
        let since = *self
            .active_since
            .get_or_insert_with(|| now.checked_sub(idle).unwrap_or(now));
        let worked = now.duration_since(since).unwrap_or_default();
        (!self.after.is_zero() && worked >= self.after && idle < PRESENT)
            .then_some(worked.as_secs() / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: u64 = 15;

    struct Day {
        breaks: Breaks,
        secs: u64,
        due: bool,
    }

    impl Day {
        fn new(after: u32) -> Day {
            let mut day = Day {
                breaks: Breaks::new(after),
                secs: 1_000_000,
                due: false,
            };
            let now = day.now();
            day.breaks.update(now, Duration::ZERO);
            day
        }

        fn now(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH + Duration::from_secs(self.secs)
        }

        /// Poll for `minutes`, with input idle as given. Returns the minute marks
        /// (from the start of this call) at which a break became due.
        fn run(&mut self, minutes: u64, idle: impl Fn(u64) -> u64) -> Vec<u64> {
            let mut at = Vec::new();
            for t in (STEP..=minutes * 60).step_by(STEP as usize) {
                self.secs += STEP;
                let now = self.now();
                let due = self
                    .breaks
                    .update(now, Duration::from_secs(idle(t)))
                    .is_some();
                if due && !self.due {
                    at.push(t / 60);
                }
                self.due = due;
            }
            at
        }
    }

    #[test]
    fn due_after_fifty_minutes_and_stays_due() {
        let mut day = Day::new(50);
        assert_eq!(day.run(115, |_| 1), [50]);
        assert!(day.breaks.update(day.now(), Duration::ZERO).is_some());
    }

    #[test]
    fn short_pauses_do_not_count_as_a_break() {
        let mut day = Day::new(50);
        // Four idle minutes out of every ten.
        let idle = |t: u64| (t % 600).saturating_sub(360);
        // Due on time: none of those pauses started the count again. It goes
        // quiet during a pause and is still due after it.
        let at = day.run(65, idle);
        assert!((50..=55).contains(&at[0]), "{at:?}");
        assert!(at.windows(2).all(|w| w[1] - w[0] <= 10), "{at:?}");
    }

    #[test]
    fn a_real_break_starts_the_count_again() {
        let mut day = Day::new(50);
        assert_eq!(day.run(60, |_| 1), [50]);
        assert_eq!(day.run(6, |t| t), [] as [u64; 0]);
        // A fresh count.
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
    fn zero_minutes_switches_nudges_off() {
        assert_eq!(Day::new(0).run(120, |_| 1), [] as [u64; 0]);
    }
}
