//! Everything Skipper can have a line about, by its table name in `quips.toml`.

macro_rules! events {
    ($($name:ident => $key:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Event { $($name,)* }

        impl Event {
            pub const ALL: &'static [Event] = &[$(Event::$name,)*];

            /// The event whose table name is `key`.
            pub fn from_key(key: &str) -> Option<Event> {
                Event::ALL.iter().copied().find(|e| e.key() == key)
            }

            pub fn key(self) -> &'static str {
                match self { $(Event::$name => $key,)* }
            }
        }
    };
}

events! {
    Click => "click",
    DoubleClick => "double_click",
    GreetingMorning => "greeting_morning",
    GreetingAfternoon => "greeting_afternoon",
    GreetingEvening => "greeting_evening",
    GreetingNight => "greeting_night",
    ReminderDue => "reminder_due",
    BreakNudge => "break_nudge",
    AppIdle => "app_idle",
    AppClosed => "app_closed",
    AppStillOpen => "app_still_open",
    QuietModeOn => "quiet_mode_on",
    Error => "error",
    ReminderOverdue => "reminder_overdue",
    ReminderSet => "reminder_set",
    ReminderCancelled => "reminder_cancelled",
    NoSuchReminder => "no_such_reminder",
    NothingPending => "nothing_pending",
    NotUnderstood => "not_understood",
    WakeUp => "wake_up",
    Status => "status",
    SassSet => "sass_set",
    Muted => "muted",
    MuteUnknown => "mute_unknown",
    Thanks => "thanks",
    SecurityMail => "security_mail",
    MailNudge => "mail_nudge",
    WorkRepo => "work_repo",
    WorkApp => "work_app",
    PlanAsk => "plan_ask",
    FocusStart => "focus_start",
    FocusOver => "focus_over",
    TaskDone => "task_done",
    WelcomeBack => "welcome_back",
    Debrief => "debrief",
    Drift => "drift",
    Gift => "gift",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_finds_its_event() {
        for e in Event::ALL {
            assert_eq!(Event::from_key(e.key()), Some(*e));
        }
        assert_eq!(Event::from_key("no_such_event"), None);
    }
}
