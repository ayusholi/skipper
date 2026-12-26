//! Turns idle-time readings into what the brain is told: at the keys, or away.
//! It reports; what counts as a break is the brain's business.

use std::time::{Duration, SystemTime};

use skipper_protocol::BodyEvent;

/// A pause this long ends a stretch at the keys.
const PAUSE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Presence {
    since: Option<SystemTime>,
    seen: Option<SystemTime>,
}

impl Presence {
    /// `idle` is how long input has been quiet.
    pub fn reading(&mut self, now: SystemTime, idle: Duration) -> BodyEvent {
        // No readings for a while means the machine was asleep.
        let gap = self
            .seen
            .replace(now)
            .is_some_and(|then| now.duration_since(then).is_ok_and(|g| g >= PAUSE));
        if gap || idle >= PAUSE {
            self.since = None;
        }
        if idle >= PAUSE {
            return BodyEvent::UserIdle {
                seconds: idle.as_secs(),
            };
        }
        let since = *self.since.get_or_insert(now);
        BodyEvent::UserActive {
            seconds: now.duration_since(since).unwrap_or_default().as_secs(),
            idle_seconds: idle.as_secs(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + seconds)
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn active_says_how_long_and_idle_says_how_long_since() {
        let mut p = Presence::default();
        let active = |seconds, idle_seconds| BodyEvent::UserActive {
            seconds,
            idle_seconds,
        };
        assert_eq!(p.reading(at(0), secs(2)), active(0, 2));
        assert_eq!(p.reading(at(15), secs(0)), active(15, 0));
        assert_eq!(p.reading(at(30), secs(59)), active(30, 59));
        assert_eq!(
            p.reading(at(45), secs(74)),
            BodyEvent::UserIdle { seconds: 74 }
        );
        // Back after a pause: counting starts again.
        assert_eq!(p.reading(at(60), secs(1)), active(0, 1));
    }

    #[test]
    fn a_suspend_is_not_time_at_the_keys() {
        let mut p = Presence::default();
        p.reading(at(0), secs(0));
        assert_eq!(
            p.reading(at(3600), secs(0)),
            BodyEvent::UserActive {
                seconds: 0,
                idle_seconds: 0
            }
        );
    }
}
