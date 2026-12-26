//! When to suggest a break. Fed with the wall clock and how long input has been
//! quiet; the wall clock, because time asleep (suspend) counts as a break.

use std::time::{Duration, SystemTime};

/// This long without input is a real break.
const REAL_BREAK: Duration = Duration::from_secs(5 * 60);
/// Only speak to someone who's actually there.
const PRESENT: Duration = Duration::from_secs(60);

/// A stretch gets one nudge, and one more once it is this long...
const SECOND: Duration = Duration::from_secs(2 * 3600);
/// ...but never this soon after the first.
const APART: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
pub struct Breaks {
    active_since: Option<SystemTime>,
    last_seen: Option<SystemTime>,
    /// How far into this stretch each nudge came.
    nudged: Vec<Duration>,
}

impl Breaks {
    /// Take in a reading. Some(minutes worked) while it's time to suggest a break, which
    /// it is after `after` without one. Zero = never.
    pub fn update(&mut self, after: Duration, now: SystemTime, idle: Duration) -> Option<u64> {
        let slept = self
            .last_seen
            .replace(now)
            .is_some_and(|then| now.duration_since(then).is_ok_and(|gap| gap >= REAL_BREAK));
        if slept || idle >= REAL_BREAK {
            self.active_since = None;
            self.nudged.clear();
        }
        if idle >= REAL_BREAK {
            return None;
        }
        let since = *self
            .active_since
            .get_or_insert_with(|| now.checked_sub(idle).unwrap_or(now));
        let worked = now.duration_since(since).unwrap_or_default();
        let due = match self.nudged.as_slice() {
            [] => after,
            [first] => SECOND.max(*first + APART),
            _ => return None,
        };
        (!after.is_zero() && worked >= due && idle < PRESENT).then_some(worked.as_secs() / 60)
    }

    /// It was suggested, `minutes` into the stretch.
    pub fn nudged(&mut self, minutes: u64) {
        self.nudged.push(Duration::from_secs(minutes * 60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: u64 = 15;

    struct Day {
        breaks: Breaks,
        after: Duration,
        secs: u64,
        due: bool,
    }

    impl Day {
        fn new(after: u32) -> Day {
            let mut day = Day {
                breaks: Breaks::default(),
                after: Duration::from_secs(u64::from(after) * 60),
                secs: 1_000_000,
                due: false,
            };
            let now = day.now();
            day.breaks.update(day.after, now, Duration::ZERO);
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
                    .update(self.after, now, Duration::from_secs(idle(t)))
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
        let now = day.now();
        assert!(day.breaks.update(day.after, now, Duration::ZERO).is_some());
    }

    #[test]
    fn a_stretch_gets_one_nudge_and_one_more_at_two_hours() {
        let mut day = Day::new(50);
        assert_eq!(day.run(50, |_| 1), [50]);
        day.breaks.nudged(50);
        assert_eq!(day.run(75, |_| 1), [70], "at two hours");
        day.breaks.nudged(120);
        assert_eq!(day.run(240, |_| 1), [] as [u64; 0]);
        // After a break it starts over.
        day.run(6, |t| t);
        assert_eq!(day.run(55, |_| 1), [50]);
        // One that came late isn't followed at once.
        let mut late = Day::new(110);
        assert_eq!(late.run(110, |_| 1), [110]);
        late.breaks.nudged(110);
        assert_eq!(late.run(40, |_| 1), [30]);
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
