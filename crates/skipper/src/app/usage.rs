//! Time at the screen by app, added up here and handed to the brain once a minute.
//! App names only.

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use skipper_protocol::{AppTime, BodyEvent};

use super::App;
use crate::watch::shell;

/// Without input this long, nobody is counted as being there.
const THERE: Duration = Duration::from_secs(5 * 60);
/// Readings come every few seconds. A longer gap means the machine slept.
const GAP: Duration = Duration::from_secs(60);
const SEND_EVERY: Duration = Duration::from_secs(60);
const HOUR: u64 = 3600;

#[derive(Default)]
pub(super) struct Usage {
    /// By hour (seconds since 1970) and app: seconds, and times switched to.
    spans: BTreeMap<(u64, String), (Duration, u32)>,
    now: Option<(Instant, String)>,
    last_app: Option<String>,
    sent: Option<Instant>,
}

impl Usage {
    /// `app` is in front from now on. None: nobody is there.
    fn note(&mut self, at: Instant, wall: SystemTime, app: Option<&str>) {
        let secs = wall
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let hour = secs - secs % HOUR;
        if let Some((since, app)) = self.now.take() {
            let spent = at.saturating_duration_since(since);
            if spent <= GAP {
                self.spans.entry((hour, app)).or_default().0 += spent;
            }
        }
        let Some(app) = app else { return };
        if self.last_app.as_deref().is_some_and(|last| last != app) {
            self.spans.entry((hour, app.into())).or_default().1 += 1;
        }
        self.last_app = Some(app.into());
        self.now = Some((at, app.into()));
    }

    /// Let the next report go out without waiting for its minute.
    pub(super) fn report_soon(&mut self) {
        self.sent = None;
    }

    fn take(&mut self, at: Instant) -> Vec<AppTime> {
        let due = self
            .sent
            .is_none_or(|t| at.saturating_duration_since(t) >= SEND_EVERY);
        if !due {
            return Vec::new();
        }
        self.sent = Some(at);
        std::mem::take(&mut self.spans)
            .into_iter()
            .map(|((hour, app), (spent, switches))| AppTime {
                hour: hour as i64,
                app,
                millis: spent.as_millis() as u64,
                switches,
            })
            .collect()
    }
}

impl App {
    pub(super) fn note_usage(&mut self) {
        // A fullscreen video needs no input.
        let watching = self.music && self.fullscreen;
        let there = (self.last_idle < THERE || watching) && !shell::locked();
        let app = there.then(|| self.front_app.clone().unwrap_or_default());
        let now = Instant::now();
        self.usage.note(now, SystemTime::now(), app.as_deref());
        // Kept until there's a brain to take it.
        if self.brain.online() {
            let spans = self.usage.take(now);
            if !spans.is_empty() {
                self.brain.send(BodyEvent::Usage { spans, front: app });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_goes_to_the_app_that_was_in_front() {
        let (t, wall) = (Instant::now(), UNIX_EPOCH + Duration::from_secs(7200));
        let s = Duration::from_secs;
        let mut u = Usage::default();
        for (at, app) in [
            (0, Some("Code")),
            (20, Some("Brave")),
            (30, Some("Code")),
            (45, None),
            (50, Some("Code")),
            // Asleep: not counted.
            (4000, Some("Code")),
        ] {
            u.note(t + s(at), wall, app);
        }
        let row = |app: &str, secs: u64, switches| AppTime {
            hour: 7200,
            app: app.into(),
            millis: secs * 1000,
            switches,
        };
        assert_eq!(u.take(t), [row("Brave", 10, 1), row("Code", 35, 1)]);
        assert!(u.take(t + s(30)).is_empty());
        u.note(t + s(4001), wall, Some("Code"));
        u.note(t + s(4005), wall, Some("Code"));
        u.report_soon();
        assert_eq!(u.take(t + s(30)).len(), 1, "focus has just begun");
    }
}
