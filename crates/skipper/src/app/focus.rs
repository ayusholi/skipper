//! A focus session, as seen from the robot: a countdown on his face and no
//! distractions. The brain starts and ends it; if it goes away, the clock runs out here.

use std::time::{Duration, Instant};

use super::App;

/// This long without input is a real break.
const REAL_BREAK: Duration = Duration::from_secs(5 * 60);
/// Input this recent means someone is there.
const PRESENT: Duration = Duration::from_secs(60);

/// Whether this idle reading is the first after a break. `gap` is the time since the
/// last reading: a long one means the machine was asleep.
pub(super) fn back_from_break(before: Duration, gap: Duration, idle: Duration) -> bool {
    idle < PRESENT && (before >= REAL_BREAK || gap >= REAL_BREAK)
}

impl App {
    pub(super) fn focusing(&self) -> bool {
        self.focus_until.is_some()
    }

    /// 0 ends it.
    pub(super) fn set_focus(&mut self, seconds_left: u64) {
        let now = Instant::now();
        let left = Duration::from_secs(seconds_left);
        // A time too far off to express is no session either.
        self.focus_until = (seconds_left > 0).then(|| now.checked_add(left)).flatten();
        // The brain counts the app in front as part of the job.
        self.usage.report_soon();
        self.show_focus(now);
    }

    /// Run out the clock. It is looked at whenever he wakes up to draw or, hidden, once
    /// a second, so it needs no wake of its own.
    pub(super) fn check_focus(&mut self, now: Instant) {
        if self.focus_until.is_some_and(|until| now >= until) {
            self.focus_until = None;
            self.show_focus(now);
        }
    }

    fn show_focus(&mut self, now: Instant) {
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.set_focus(self.focus_until);
            robot.next_frame = now;
        }
        self.apply_mood(now);
    }
}

#[cfg(test)]
mod tests {
    use super::back_from_break;
    use std::time::Duration;

    #[test]
    fn back_only_after_a_real_break_or_a_sleep() {
        let min = |n: u64| Duration::from_secs(60 * n);
        let (tick, now) = (Duration::from_secs(15), Duration::from_secs(2));
        assert!(back_from_break(min(6), tick, now));
        assert!(back_from_break(now, min(40), now), "the lid was shut");
        assert!(!back_from_break(min(4), tick, now));
        assert!(!back_from_break(min(6), tick, min(6)), "still away");
        assert!(!back_from_break(now, tick, now));
    }
}
