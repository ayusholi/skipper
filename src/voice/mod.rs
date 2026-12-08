//! Personality: what Skipper says, and when he may say it. Text only.

mod bank;
mod picker;

use crate::config::{QuietHours, TimeOfDay};
use bank::Bank;
use picker::Picker;

/// Something Skipper can have a line about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    Click,
    DoubleClick,
    GreetingMorning,
    GreetingAfternoon,
    GreetingEvening,
    GreetingNight,
    ReminderDue,
    BreakNudge,
    AppIdle,
    AppClosed,
    AppStillOpen,
    QuietModeOn,
    Error,
    ReminderOverdue,
    ReminderSet,
    ReminderCancelled,
    NoSuchReminder,
    NothingPending,
    NotUnderstood,
    WakeUp,
}

impl Event {
    /// One of the user's own reminders going off.
    pub fn is_reminder(self) -> bool {
        matches!(self, Event::ReminderDue | Event::ReminderOverdue)
    }

    pub const ALL: [Event; 20] = [
        Event::Click,
        Event::DoubleClick,
        Event::GreetingMorning,
        Event::GreetingAfternoon,
        Event::GreetingEvening,
        Event::GreetingNight,
        Event::ReminderDue,
        Event::BreakNudge,
        Event::AppIdle,
        Event::AppClosed,
        Event::AppStillOpen,
        Event::QuietModeOn,
        Event::Error,
        Event::ReminderOverdue,
        Event::ReminderSet,
        Event::ReminderCancelled,
        Event::NoSuchReminder,
        Event::NothingPending,
        Event::NotUnderstood,
        Event::WakeUp,
    ];

    /// Table name in `assets/quips.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Event::Click => "click",
            Event::DoubleClick => "double_click",
            Event::GreetingMorning => "greeting_morning",
            Event::GreetingAfternoon => "greeting_afternoon",
            Event::GreetingEvening => "greeting_evening",
            Event::GreetingNight => "greeting_night",
            Event::ReminderDue => "reminder_due",
            Event::BreakNudge => "break_nudge",
            Event::AppIdle => "app_idle",
            Event::AppClosed => "app_closed",
            Event::AppStillOpen => "app_still_open",
            Event::QuietModeOn => "quiet_mode_on",
            Event::Error => "error",
            Event::ReminderOverdue => "reminder_overdue",
            Event::ReminderSet => "reminder_set",
            Event::ReminderCancelled => "reminder_cancelled",
            Event::NoSuchReminder => "no_such_reminder",
            Event::NothingPending => "nothing_pending",
            Event::NotUnderstood => "not_understood",
            Event::WakeUp => "wake_up",
        }
    }
}

/// The line bank plus the rules for speaking up.
pub struct Voice {
    picker: Picker,
    sass: u8,
    quiet_hours: QuietHours,
    stand_down: bool,
}

impl Voice {
    pub fn new(sass: u8, quiet_hours: QuietHours, stand_down: bool, seed: u64) -> Voice {
        Voice {
            picker: Picker::new(Bank::builtin(), seed),
            sass,
            quiet_hours,
            stand_down,
        }
    }

    /// Inside quiet hours? Start is included, end isn't, and they may wrap midnight.
    pub fn is_quiet(&self, now: TimeOfDay) -> bool {
        let minutes = |t: TimeOfDay| u16::from(t.hour) * 60 + u16::from(t.minute);
        let (start, end, now) = (
            minutes(self.quiet_hours.start),
            minutes(self.quiet_hours.end),
            minutes(now),
        );
        if start <= end {
            (start..end).contains(&now)
        } else {
            now >= start || now < end
        }
    }

    pub fn set_stand_down(&mut self, on: bool) {
        self.stand_down = on;
    }

    /// Quiet hours or stand down: nothing but the user's own reminders.
    pub fn is_silenced(&self, now: TimeOfDay) -> bool {
        self.stand_down || self.is_quiet(now)
    }

    /// A line for `event`, or None if Skipper should keep silent.
    pub fn line(&mut self, event: Event, now: TimeOfDay, vars: &[(&str, &str)]) -> Option<String> {
        // The user's own reminders are the one thing that always gets through.
        if !event.is_reminder() && self.is_silenced(now) {
            return None;
        }
        self.reply(event, vars)
    }

    /// An answer to something the user just typed: given even when silenced.
    pub fn reply(&mut self, event: Event, vars: &[(&str, &str)]) -> Option<String> {
        self.picker.pick(event, self.sass, vars)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: u8, minute: u8) -> TimeOfDay {
        TimeOfDay { hour, minute }
    }

    fn voice(stand_down: bool) -> Voice {
        Voice::new(2, QuietHours::default(), stand_down, 1)
    }

    const VARS: [(&str, &str); 7] = [
        ("app", "Files"),
        ("minutes", "20"),
        ("task", "call home"),
        ("when", "18:30"),
        ("number", "4"),
        ("example", "timer 10m"),
        ("mb", "640"),
    ];

    #[test]
    fn quiet_hours_wrap_past_midnight() {
        let v = voice(false);
        for (time, quiet) in [
            (at(22, 59), false),
            (at(23, 0), true),
            (at(2, 0), true),
            (at(7, 59), true),
            (at(8, 0), false),
            (at(14, 0), false),
        ] {
            assert_eq!(v.is_quiet(time), quiet, "{time}");
        }
    }

    #[test]
    fn quiet_hours_within_one_day() {
        let hours = QuietHours {
            start: at(13, 0),
            end: at(14, 30),
        };
        let v = Voice::new(2, hours, false, 1);
        assert!(v.is_quiet(at(13, 0)) && v.is_quiet(at(14, 29)));
        assert!(!v.is_quiet(at(12, 59)) && !v.is_quiet(at(14, 30)));
    }

    #[test]
    fn equal_start_and_end_means_no_quiet_hours() {
        let hours = QuietHours {
            start: at(9, 0),
            end: at(9, 0),
        };
        let v = Voice::new(2, hours, false, 1);
        assert!(!v.is_quiet(at(9, 0)) && !v.is_quiet(at(21, 0)));
    }

    #[test]
    fn speaks_for_every_event_by_day() {
        let mut v = voice(false);
        for e in Event::ALL {
            assert!(v.line(e, at(12, 0), &VARS).is_some(), "{e:?}");
        }
    }

    #[test]
    fn only_reminders_get_through_quiet_hours_and_stand_down() {
        for (mut v, time) in [(voice(false), at(2, 0)), (voice(true), at(12, 0))] {
            for e in Event::ALL {
                let said = v.line(e, time, &VARS);
                let reminder = matches!(e, Event::ReminderDue | Event::ReminderOverdue);
                assert_eq!(said.is_some(), reminder, "{e:?} at {time}");
            }
        }
    }

    #[test]
    fn a_typed_command_is_answered_even_when_silenced() {
        assert!(voice(true).reply(Event::NotUnderstood, &VARS).is_some());
    }

    #[test]
    fn stand_down_lasts_until_turned_off() {
        let mut v = voice(false);
        v.set_stand_down(true);
        assert!(v.line(Event::Click, at(12, 0), &[]).is_none());
        v.set_stand_down(false);
        assert!(v.line(Event::Click, at(12, 0), &[]).is_some());
    }
}
