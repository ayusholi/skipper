//! What he does to keep busy while the brain is offline: a small shuffle every few minutes.

use std::time::{Duration, Instant};

use skipper_protocol::Place;

/// The shuffle: an activity and where it happens.
const MENU: [(&str, Place); 6] = [
    ("look_around", Place::Here),
    ("random_walk", Place::Bottom),
    ("sit", Place::Here),
    ("yawn", Place::Here),
    ("blink", Place::Here),
    ("scratch_head", Place::Here),
];

/// Seconds between one activity and the next.
const GAP_SECS: std::ops::RangeInclusive<u64> = 45..=240;

pub struct Fallback {
    next: Instant,
    rng: fastrand::Rng,
    last: Option<&'static str>,
}

impl Fallback {
    pub fn new(now: Instant, seed: u64) -> Fallback {
        let mut f = Fallback {
            next: now,
            rng: fastrand::Rng::with_seed(seed),
            last: None,
        };
        f.reset(now);
        f
    }

    /// When the next activity is due.
    pub fn next(&self) -> Instant {
        self.next
    }

    /// Start a fresh gap (at startup, or when the brain's back).
    pub fn reset(&mut self, now: Instant) {
        self.next = now + Duration::from_secs(self.rng.u64(GAP_SECS));
    }

    /// The activity to run now, if it's time. `quiet`: only those `quiet_ok` says yes to.
    pub fn due(
        &mut self,
        now: Instant,
        quiet: bool,
        quiet_ok: &dyn Fn(&str) -> bool,
    ) -> Option<(&'static str, Place)> {
        if now < self.next {
            return None;
        }
        self.reset(now);
        let choices: Vec<_> = MENU
            .iter()
            .filter(|(id, _)| Some(*id) != self.last && (!quiet || quiet_ok(id)))
            .collect();
        if choices.is_empty() {
            return None;
        }
        let &(id, place) = choices[self.rng.usize(..choices.len())];
        self.last = Some(id);
        Some((id, place))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet_ok(id: &str) -> bool {
        matches!(id, "look_around" | "blink" | "sit" | "yawn")
    }

    #[test]
    fn nothing_before_the_first_gap() {
        let t0 = Instant::now();
        let mut f = Fallback::new(t0, 1);
        assert_eq!(f.due(t0, false, &quiet_ok), None);
        assert_eq!(f.due(t0 + Duration::from_secs(44), false, &quiet_ok), None);
        assert!(
            f.due(t0 + Duration::from_secs(240), false, &quiet_ok)
                .is_some()
        );
    }

    #[test]
    fn never_twice_in_a_row() {
        let t0 = Instant::now();
        let mut f = Fallback::new(t0, 2);
        let mut last = None;
        for _ in 0..200 {
            let (id, _) = f.due(f.next(), false, &quiet_ok).expect("due at next");
            assert_ne!(Some(id), last);
            last = Some(id);
        }
    }

    #[test]
    fn quiet_picks_only_quiet_ok() {
        let t0 = Instant::now();
        let mut f = Fallback::new(t0, 3);
        for _ in 0..200 {
            let (id, _) = f.due(f.next(), true, &quiet_ok).unwrap();
            assert!(quiet_ok(id), "{id}");
        }
    }

    #[test]
    fn gap_in_range() {
        let t0 = Instant::now();
        let mut f = Fallback::new(t0, 4);
        assert!(f.next() >= t0 + Duration::from_secs(45));
        assert!(f.next() <= t0 + Duration::from_secs(240));
        for _ in 0..200 {
            let now = f.next();
            f.due(now, false, &quiet_ok);
            let gap = f.next() - now;
            assert!((45..=240).contains(&gap.as_secs()), "{gap:?}");
        }
        let now = f.next();
        f.reset(now);
        assert!(f.next() >= now + Duration::from_secs(45));
    }

    #[test]
    fn menu_matches_the_catalogue() {
        let c = crate::act::script::Catalogue::builtin();
        let from_catalogue = |id: &str| c.get(id).is_some_and(|s| s.quiet_ok);
        for (id, _) in MENU {
            assert!(c.get(id).is_some(), "{id} missing from the catalogue");
        }
        for id in ["look_around", "sit", "yawn", "blink"] {
            assert!(from_catalogue(id), "{id} should be quiet_ok");
        }
        for id in ["random_walk", "scratch_head"] {
            assert!(!from_catalogue(id), "{id} should not be quiet_ok");
        }
    }
}
