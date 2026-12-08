//! Typed commands, reminders going off, the greeting and break nudges.

use std::time::{Duration, Instant, SystemTime};

use jiff::{Timestamp, ZonedDateTime};
use winit::event_loop::ActiveEventLoop;

use crate::config::{self, TimeOfDay};
use crate::sound::Cue;
use crate::tasks::command::{self, Command, EXAMPLES, short_duration};
use crate::tasks::{greeting, reminders};
use crate::voice::Event;

use super::App;

/// Later than this and a reminder counts as missed.
const OVERDUE: i64 = 60;
/// Reminders shown in one alarm bubble; the rest follow once it's dismissed.
const ALARMS_SHOWN: usize = 5;
/// Reminders shown by `list`.
const LIST_SHOWN: usize = 8;
/// How soon an alarm bubble may be put up again.
const RETRY: Duration = Duration::from_secs(2);
const NOT_SAVED: &str = "\nCouldn't save that. It won't survive a restart.";

/// A reminder that has fired and not been dismissed.
pub(super) struct Alarm {
    pub(super) id: u32,
    line: String,
}

impl App {
    // ---- typed commands ----------------------------------------------------------

    pub(super) fn run_command(&mut self, event_loop: &ActiveEventLoop, typed: &str) {
        if typed.trim().is_empty() {
            return;
        }
        let Some(command) = command::parse(typed) else {
            let example = EXAMPLES[fastrand::usize(..EXAMPLES.len())];
            self.answer(
                event_loop,
                Event::NotUnderstood,
                &[("example", example)],
                "",
            );
            return;
        };
        let now = ZonedDateTime::now();
        let after = |wait: Duration| {
            let second = now.timestamp().as_second() + wait.as_secs() as i64;
            Timestamp::from_second(second).ok()
        };
        match command {
            Command::RemindIn(wait, task) => self.remind(event_loop, after(wait), &task),
            Command::RemindAt(time, task) => {
                self.remind(event_loop, reminders::next_at(time, &now), &task)
            }
            Command::Timer(wait) => {
                let task = format!("{} timer", short_duration(wait));
                self.remind(event_loop, after(wait), &task);
            }
            Command::List => self.list(event_loop),
            Command::Cancel(id) => self.cancel(event_loop, id),
            Command::Quiet => self.set_stand_down(event_loop, true),
            Command::WakeUp => self.set_stand_down(event_loop, false),
        }
    }

    /// Reply to something typed. Shown even when silenced; the beep is not.
    fn answer(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: Event,
        vars: &[(&str, &str)],
        more: &str,
    ) {
        if let Some(line) = self.voice.reply(event, vars) {
            self.say(event_loop, &format!("{line}{more}"), true);
            self.beep(Cue::Line(event));
        }
    }

    fn remind(&mut self, event_loop: &ActiveEventLoop, due: Option<Timestamp>, task: &str) {
        let Some(due) = due else {
            return self.answer(event_loop, Event::Error, &[], "");
        };
        let id = self.reminders.add(due, task);
        let note = if self.save_reminders() { "" } else { NOT_SAVED };
        let when = reminders::describe(due, &ZonedDateTime::now());
        let task = format!("{task} (#{id})");
        let vars = [("task", task.as_str()), ("when", when.as_str())];
        self.answer(event_loop, Event::ReminderSet, &vars, note);
    }

    fn list(&mut self, event_loop: &ActiveEventLoop) {
        let all = self.reminders.all();
        if all.is_empty() {
            return self.answer(event_loop, Event::NothingPending, &[], "");
        }
        let now = ZonedDateTime::now();
        let mut lines: Vec<String> = all
            .iter()
            .take(LIST_SHOWN)
            .map(|r| {
                let when = reminders::describe(r.due, &now);
                format!("{}. {when} {}", r.id, r.text)
            })
            .collect();
        if all.len() > LIST_SHOWN {
            lines.push(format!("and {} more", all.len() - LIST_SHOWN));
        }
        self.say(event_loop, &lines.join("\n"), false);
        self.beep(Cue::Line(Event::Click));
    }

    fn cancel(&mut self, event_loop: &ActiveEventLoop, id: u32) {
        let Some(gone) = self.reminders.remove(id) else {
            let number = id.to_string();
            return self.answer(
                event_loop,
                Event::NoSuchReminder,
                &[("number", &number)],
                "",
            );
        };
        self.alarms.retain(|a| a.id != id);
        let note = if self.save_reminders() { "" } else { NOT_SAVED };
        self.apply_mood(Instant::now());
        self.answer(
            event_loop,
            Event::ReminderCancelled,
            &[("task", &gone.text)],
            note,
        );
    }

    /// Silence everything but the user's own reminders until switched off again.
    pub(super) fn set_stand_down(&mut self, event_loop: &ActiveEventLoop, on: bool) {
        if on {
            // Acknowledge first, so its sound isn't silenced by what it announces.
            self.answer(event_loop, Event::QuietModeOn, &[], "");
        }
        self.voice.set_stand_down(on);
        self.config.stand_down = on;
        if let Err(e) = config::save_stand_down(&self.config_path, on) {
            log!("couldn't save {}: {e}", self.config_path.display());
        }
        if !on {
            let still = if self.voice.is_quiet(TimeOfDay::local_now()) {
                format!("\nQuiet hours run until {}.", self.config.quiet_hours.end)
            } else {
                String::new()
            };
            self.answer(event_loop, Event::WakeUp, &[], &still);
        }
    }

    fn save_reminders(&self) -> bool {
        self.reminders
            .save()
            .inspect_err(|e| log!("couldn't save reminders: {e}"))
            .is_ok()
    }

    // ---- things that happen on their own -------------------------------------------

    /// Fire anything due, and put up whatever is waiting to be shown.
    pub(super) fn tick_tasks(&mut self, event_loop: &ActiveEventLoop) {
        if self.robot.is_none() {
            return;
        }
        self.fire_due();
        if self.hidden || self.input.is_some() || self.bubble.is_some() || self.trip.is_some() {
            return;
        }
        if !self.alarms.is_empty() {
            let now = Instant::now();
            if now >= self.next_alarm_try {
                // If the bubble can't be opened, don't hammer away at it.
                self.next_alarm_try = now + RETRY;
                self.show_alarms(event_loop);
            }
        } else if let Some(event) = self.greeting.take()
            && let Some(line) = self.voice.line(event, TimeOfDay::local_now(), &[])
        {
            self.say(event_loop, &line, true);
            self.beep(Cue::Line(event));
            mark_greeted();
        }
    }

    fn fire_due(&mut self) {
        let now = ZonedDateTime::now();
        let due: Vec<reminders::Reminder> = self
            .reminders
            .all()
            .iter()
            .filter(|r| r.due <= now.timestamp())
            .filter(|r| self.alarms.iter().all(|a| a.id != r.id))
            .cloned()
            .collect();
        let mut sound = None;
        for r in due {
            let late = now.timestamp().as_second() - r.due.as_second() > OVERDUE;
            let event = if late {
                Event::ReminderOverdue
            } else {
                Event::ReminderDue
            };
            let when = reminders::describe(r.due, &now);
            let vars = [("task", r.text.as_str()), ("when", when.as_str())];
            let line = self
                .voice
                .reply(event, &vars)
                .unwrap_or_else(|| r.text.clone());
            log!("reminder {} is due", r.id);
            self.alarms.push(Alarm { id: r.id, line });
            sound = Some(event);
        }
        let Some(event) = sound else {
            return;
        };
        // A reminder brings back a robot hidden from the tray.
        if self.user_hidden {
            self.user_hidden = false;
            self.apply_visibility();
        }
        // The reminder matters more than whatever is up, and an alarm already
        // showing gets redrawn with the newcomer in it.
        self.close_bubble();
        self.next_alarm_try = Instant::now();
        self.apply_mood(Instant::now());
        self.beep(Cue::Line(event));
    }

    /// A bubble that stays until it's clicked.
    fn show_alarms(&mut self, event_loop: &ActiveEventLoop) {
        let shown = self.alarms.len().min(ALARMS_SHOWN);
        let mut lines: Vec<String> = Vec::new();
        if let Some(event) = self.greeting.take()
            && let Some(hello) = self.voice.line(event, TimeOfDay::local_now(), &[])
        {
            lines.push(hello);
            mark_greeted();
        }
        lines.extend(self.alarms[..shown].iter().map(|a| a.line.clone()));
        if self.alarms.len() > shown {
            lines.push(format!("{} more after this.", self.alarms.len() - shown));
        }
        let ids: Vec<u32> = self.alarms[..shown].iter().map(|a| a.id).collect();
        self.say(event_loop, &lines.join("\n"), true);
        if let Some(bubble) = self.bubble.as_mut() {
            bubble.alarm = ids;
            bubble.life.pin();
        }
    }

    /// The alarm bubble was clicked: those reminders are done with.
    pub(super) fn dismiss_alarms(&mut self) {
        let Some(bubble) = &self.bubble else {
            return;
        };
        let ids = bubble.alarm.clone();
        for &id in &ids {
            self.reminders.remove(id);
        }
        self.alarms.retain(|a| !ids.contains(&a.id));
        self.save_reminders();
        self.close_bubble();
        self.next_alarm_try = Instant::now();
        self.apply_mood(Instant::now());
    }

    /// A fresh idle-time reading.
    pub(super) fn on_idle(&mut self, event_loop: &ActiveEventLoop, idle: Duration) {
        let now = SystemTime::now();
        let Some(minutes) = self.breaks.update(now, idle) else {
            return;
        };
        let silenced = self.voice.is_silenced(TimeOfDay::local_now());
        // Not now: it stays due, and is tried again at the next reading.
        if silenced || self.hidden || self.input.is_some() || !self.alarms.is_empty() {
            return;
        }
        self.speak(
            event_loop,
            Event::BreakNudge,
            &[("minutes", &minutes.to_string())],
        );
        self.breaks.nudged(now);
    }
}

/// The greeting still owed for this login, if any.
pub(super) fn pending_greeting() -> Option<Event> {
    let done = greeting::marker_path().is_some_and(|m| greeting::greeted(&m));
    (!done).then(|| greeting::for_time(TimeOfDay::local_now()))
}

fn mark_greeted() {
    if let Some(marker) = greeting::marker_path()
        && let Err(e) = greeting::mark_greeted(&marker)
    {
        log!("couldn't note that you've been greeted: {e}");
    }
}
