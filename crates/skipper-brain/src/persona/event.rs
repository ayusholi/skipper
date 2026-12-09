//! Everything Skipper can have a line about, by its table name in `quips.toml`.

macro_rules! events {
    ($($name:ident => $key:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Event { $($name,)* }

        impl Event {
            pub const ALL: &'static [Event] = &[$(Event::$name,)*];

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
}
