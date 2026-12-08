//! Telling a single click from a double one: a single click only counts once
//! there's been no second one for a moment.

use std::time::{Duration, Instant};

const DOUBLE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Clicks {
    /// A click waiting to see whether it gets a partner: when it stops waiting.
    pending: Option<Instant>,
}

impl Clicks {
    /// Register a click; true if it completes a double click.
    pub fn click(&mut self, now: Instant) -> bool {
        let double = self.pending.take().is_some_and(|until| now < until);
        if !double {
            self.pending = Some(now + DOUBLE);
        }
        double
    }

    /// True once, when a lone click is confirmed.
    pub fn single(&mut self, now: Instant) -> bool {
        let due = self.pending.is_some_and(|until| now >= until);
        if due {
            self.pending = None;
        }
        due
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.pending
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_quick_clicks_are_one_double_and_no_singles() {
        let t = Instant::now();
        let mut c = Clicks::default();
        assert!(!c.click(t));
        assert!(!c.single(t + DOUBLE / 2));
        assert!(c.click(t + DOUBLE / 2));
        assert!(!c.single(t + DOUBLE * 3));
    }

    #[test]
    fn a_lone_click_counts_once_after_the_wait() {
        let t = Instant::now();
        let mut c = Clicks::default();
        c.click(t);
        assert!(c.single(t + DOUBLE));
        assert!(!c.single(t + DOUBLE * 2));
    }

    #[test]
    fn slow_clicks_are_not_a_double() {
        let t = Instant::now();
        let mut c = Clicks::default();
        c.click(t);
        assert!(!c.click(t + DOUBLE * 2));
    }
}
