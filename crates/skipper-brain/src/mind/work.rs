//! The working day: the plan, focus sessions, coming back from a break and the
//! evening debrief. Whatever he brings up unasked first passes [`Mind::unfit`].

use std::time::Duration;

use jiff::civil::{Date, Weekday};
use jiff::{Timestamp, ToSpan};
use skipper_protocol::command::{Due, short_duration, split_due};
use skipper_protocol::{BrainCommand, Mood, Place, Work};
use tracing::warn;

use super::day::Watch;
use super::voice::Moment;
use super::{ASK_LASTS, DAY, Delivery, Mind, Out, clip, envelope, ok, plain};
use crate::found;
use crate::mail;
use crate::memory;
use crate::persona::appraisal::Appraisal;
use crate::persona::event::Event;
use crate::persona::relationship::{self, Topic};
use crate::reminders;
use crate::tasks::{self, Session, Step, Task};
use crate::usage::{self, Total};

const FOCUS_USUAL: Duration = Duration::from_secs(45 * 60);
const FOCUS_MAX: Duration = Duration::from_secs(3 * 3600);
/// The main objective and three more.
const PLAN_MAX: usize = 4;
/// He asks for the plan between these hours.
const PLAN_HOURS: std::ops::Range<i8> = 5..17;
/// He leaves this long after the last exchange before starting one of his own.
const SETTLE_IN: i64 = 60;
/// The first question of the day is a full brief between these.
const MORNING: std::ops::Range<i8> = 5..12;
/// After he asks for something to be typed, this long for it to come.
const TYPED_WITHIN: i64 = 5 * 60;
/// A session that ended this long ago isn't worth asking about.
const OVER_LONG_AGO: i64 = 30 * 60;
const BACK_AGAIN: i64 = 30 * 60;
/// Task names are cut to this many characters when said.
const TASK_SHOWN: usize = 60;
/// Tasks named in each part of the debrief.
const DEBRIEF_SHOWN: usize = 3;
/// Found tasks are asked about this many at a time, this far apart.
const FOUND_SHOWN: usize = 3;
/// Memories listed when it isn't clear which one to forget.
const FORGET_SHOWN: usize = 4;
const FOUND_GAP: i64 = 2 * 3600;
/// Less screen time than this isn't worth a line.
const SCREEN_WORTH: i64 = 30 * 60;
pub(super) const APPS_SHOWN: usize = 3;
const PLAN_HINT: &str = "main thing, second, third";
/// The days he last asked for a plan and gave a debrief, kept in `meta`.
const PLANNED: &str = "plan_asked";
const DEBRIEFED: &str = "debriefed";

/// What a question with two buttons is about.
pub(super) enum About {
    Plan,
    /// Is this done?
    Done(Task),
    /// Are these yours? Not on the list yet.
    Found(Vec<Task>),
    /// Forget this memory?
    Forget(i64),
    /// Is this step of the task done?
    Step(Task, Step),
    /// Split the task like this?
    Steps(Task, Vec<String>),
    /// Is this app part of the job?
    Drift(String),
    /// The question of the day, by its number.
    Daily(usize),
    /// Do these stay in the crate?
    Crate(Vec<i64>),
    /// Look at this job on the panel?
    Job(i64),
}

/// What the next line that isn't a command will be.
pub(super) enum Expect {
    Plan,
    Steps(Task),
    /// To this question of the day.
    Answer(usize),
}

struct Question {
    id: String,
    body: String,
    about: About,
    asked: Timestamp,
}

#[derive(Default)]
pub(super) struct State {
    question: Option<Question>,
    /// He asked for something to be typed here.
    pub(super) expecting: Option<(String, Timestamp, Expect)>,
    pub(super) watch: Watch,
    /// Something just happened that his corner is worth seeing for.
    pub(super) show_corner: bool,
    /// A session is under way.
    pub(super) focusing: bool,
    welcomed_back: Option<Timestamp>,
    asked_found: Option<Timestamp>,
    /// The last exchange, or connecting.
    pub(super) talked: Option<Timestamp>,
}

impl State {
    pub(super) fn asking(&self, body: &str) -> bool {
        self.question.as_ref().is_some_and(|q| q.body == body)
    }

    pub(super) fn disconnected(&mut self, body: &str) {
        self.question.take_if(|q| q.body == body);
        self.expecting.take_if(|(b, _, _)| b == body);
    }
}

pub(super) fn shown(task: &Task) -> String {
    clip(&task.text, TASK_SHOWN)
}

/// "a, b, c and 2 more"
fn names(tasks: &[Task]) -> String {
    let listed: Vec<String> = tasks.iter().take(DEBRIEF_SHOWN).map(shown).collect();
    let more = tasks.len().saturating_sub(DEBRIEF_SHOWN);
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!("{}{more}", listed.join(", "))
}

/// "1. report (main)", one line each.
fn numbered(tasks: &[Task], today: Date, step: impl Fn(&Task) -> Option<Step>) -> String {
    let lines = tasks.iter().enumerate().take(super::LIST_SHOWN);
    let mut lines: Vec<String> = lines
        .map(|(i, t)| {
            let main = if i == 0 { " (main)" } else { "" };
            let step = step(t).map(|s| format!(", next: {}", s.text));
            let step = step.unwrap_or_default();
            format!("{}. {}{main}{}{step}", i + 1, shown(t), when(t, today))
        })
        .collect();
    if tasks.len() > super::LIST_SHOWN {
        lines.push(format!("and {} more", tasks.len() - super::LIST_SHOWN));
    }
    lines.join("\n")
}

/// ", due tomorrow", if it has a day.
pub(super) fn when(task: &Task, today: Date) -> String {
    let Some(due) = task.due else {
        return String::new();
    };
    match (due - today).get_days() {
        ..0 => ", overdue".into(),
        0 => ", due today".into(),
        1 => ", due tomorrow".into(),
        2..7 => format!(", due {}", due.strftime("%A")),
        _ => format!(", due {}", due.strftime("%-d %b")),
    }
}

/// "5h10m", to the minute.
pub(super) fn hours(seconds: i64) -> String {
    match seconds.max(0) as u64 / 60 {
        0 => "under a minute".into(),
        m => short_duration(Duration::from_secs(m * 60)),
    }
}

fn top_apps(total: &Total) -> String {
    let top = total.apps.iter().take(APPS_SHOWN);
    top.map(|(app, s)| format!("{app} {}", hours(*s)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// "2 tasks finished, 1h20m of focus"
pub(super) fn counted(done: usize, focused: i64) -> String {
    let done = match done {
        0 => "no tasks finished".to_string(),
        1 => "1 task finished".into(),
        n => format!("{n} tasks finished"),
    };
    let time = match focused {
        0 => "no focus time".to_string(),
        m => format!("{} of focus", hours(m * 60)),
    };
    format!("{done}, {time}")
}

/// Whole minutes, rounded up, in words.
fn minutes(seconds: i64) -> String {
    match (seconds.max(0) + 59) / 60 {
        1 => "1 minute".into(),
        n => format!("{n} minutes"),
    }
}

impl Mind {
    /// Picks up a session that was running when the brain stopped.
    pub(super) fn resume_focus(&mut self) {
        self.work.focusing = self
            .session()
            .is_some_and(|s| s.ends > self.now().as_second());
    }

    pub(super) fn session(&self) -> Option<Session> {
        ok(tasks::session(&self.db))
    }

    pub(super) fn open_tasks(&self) -> Vec<Task> {
        ok(tasks::open(&self.db))
    }

    #[cfg(test)]
    pub(super) fn open_tasks_for_test(&self) -> Vec<String> {
        self.open_tasks().into_iter().map(|t| t.text).collect()
    }

    #[cfg(test)]
    pub(super) fn used_for_test(&self) -> i64 {
        self.used(0, i64::MAX / 2).seconds
    }

    /// Why this isn't the moment to bring something up unasked.
    pub(super) fn unfit(&mut self, body: &str) -> Option<&'static str> {
        if self.is_quiet(body) {
            return Some("quiet");
        }
        self.busy(body)
    }

    /// The same, quiet hours aside.
    fn busy(&mut self, body: &str) -> Option<&'static str> {
        let now = self.now().as_second();
        let engaged = self.engaged(body);
        let device = self.device(body);
        let away = device.away || now - device.last_active.as_second() > super::WORKING;
        engaged.or(away.then_some("nobody at the keys"))
    }

    /// The screen is taken, or he is waiting for an answer already.
    pub(super) fn engaged(&mut self, body: &str) -> Option<&'static str> {
        let asking = self.work.asking(body) || self.asks.values().any(|a| a.body == body);
        if self.device(body).fullscreen {
            Some("something is fullscreen")
        } else {
            asking.then_some("a question is already open")
        }
    }

    fn today(&self) -> String {
        self.clock.now().date().to_string()
    }

    fn done_today(&self, what: &str) -> bool {
        ok(relationship::meta(&self.db, what)) == Some(self.today())
    }

    fn mark_today(&self, what: &str) {
        ok(relationship::set_meta(&self.db, what, &self.today()));
    }

    pub(super) fn start_of_day(&self) -> Timestamp {
        let now = self.clock.now();
        now.start_of_day().unwrap_or(now).timestamp()
    }

    pub(super) fn reply(&mut self, body: &str, text: impl Into<String>, out: &mut Vec<Out>) {
        let mood = self.persona.face(self.now());
        out.push(plain(body, text.into(), mood));
    }

    pub(super) fn ask(
        &mut self,
        body: &str,
        about: About,
        text: String,
        yes: &str,
        no: &str,
    ) -> Out {
        let asked = self.now();
        self.questions += 1;
        let id = format!("work-{}-{}", asked.as_second(), self.questions);
        self.work.question = Some(Question {
            id: id.clone(),
            body: body.to_string(),
            about,
            asked,
        });
        Out {
            to: body.to_string(),
            command: BrainCommand::AskConfirm {
                request_id: id,
                text,
                yes_label: yes.into(),
                no_label: no.into(),
            },
        }
    }

    /// Send him off to do `activity` now, whatever the routine had in mind.
    /// `asked`: it answers something the user just did.
    pub(super) fn act_out(
        &mut self,
        body: &str,
        activity: &str,
        place: Place,
        asked: bool,
        out: &mut Vec<Out>,
    ) {
        let now = self.now();
        let line = self.words_for(activity);
        out.push(Out {
            to: body.to_string(),
            command: BrainCommand::Perform {
                activity: activity.into(),
                place,
                line,
                asked,
            },
        });
        let device = self.device(body);
        device.performing = Some((activity.into(), now));
        device.cause = None;
        device.next_activity = None;
        device.follow_up = None;
    }

    // ---- as time passes ---------------------------------------------------------

    pub(super) fn work_tick(&mut self, out: &mut Vec<Out>) {
        let now = self.now().as_second();
        self.work
            .question
            .take_if(|q| now - q.asked.as_second() >= ASK_LASTS);
        self.focus_over(out);
        let Some(body) = self.last_used_body() else {
            return;
        };
        if !self.work.focusing {
            self.tell_job(&body, out);
        }
        let talking = |at: Timestamp| now - at.as_second() < SETTLE_IN;
        if self.work.focusing || self.work.talked.is_some_and(talking) {
            return;
        }
        self.clear_corner(&body, out);
        self.ask_plan(&body, out);
        self.ask_found(&body, out);
        self.ask_crate(&body, out);
        // Before the debrief: a line that stays would hold him where he is.
        self.paint_week(&body, out);
        self.evening(&body, out);
        self.ask_daily(&body, out);
    }

    /// Tell a body that has just connected about a session under way.
    pub(super) fn focus_state(&self, body: &str) -> Option<Out> {
        let left = self.session()?.ends - self.now().as_second();
        self.work.focusing.then(|| focus(body, left))
    }

    /// When the time is up: let go of what was held, then ask how it went.
    fn focus_over(&mut self, out: &mut Vec<Out>) {
        let now = self.now().as_second();
        let Some(session) = self.session().filter(|s| s.ends <= now) else {
            return;
        };
        self.release(out);
        // Too late to ask whether that app was part of it.
        let drift = |q: &mut Question| matches!(q.about, About::Drift(_));
        self.work.question.take_if(drift);
        if now - session.ends > OVER_LONG_AGO {
            self.note("focus over long ago, not asked about".into());
            return self.close_session();
        }
        let Some(body) = self.last_used_body() else {
            return;
        };
        // The user started it, so quiet hours don't keep him from asking.
        if let Some(why) = self.busy(&body) {
            return self.held("focus_over", "focus_over", why);
        }
        self.deed("Left his post", "The focus time was up.");
        self.wind_up(&body, session, out);
    }

    /// Close the session and ask whether its task is done.
    fn wind_up(&mut self, body: &str, session: Session, out: &mut Vec<Out>) {
        self.close_session();
        self.work.show_corner = true;
        let spent = self.now().as_second().min(session.ends) - session.started;
        let Some(task) = session.task else {
            let text = format!("Time. {} logged.", minutes(spent));
            return self.reply(body, text, out);
        };
        // One step at a time, if it has been split.
        let (name, about) = match self.next_step(&task) {
            Some(step) => (step.text.clone(), About::Step(task, step)),
            None => (shown(&task), About::Done(task)),
        };
        let vars = [("task", name.as_str())];
        self.ask_line(body, about, Event::FocusOver, &vars, "Done", "Not yet", out);
    }

    fn close_session(&mut self) {
        ok(tasks::close_focus(&self.db, self.now()));
    }

    /// Focus is off: the robot's countdown goes and held mail comes through.
    fn release(&mut self, out: &mut Vec<Out>) {
        if !std::mem::take(&mut self.work.focusing) {
            return;
        }
        let waiting = !ok(mail::all(&self.db)).is_empty();
        if waiting {
            self.mail_watch = Some(super::MailWatch::new(self.now()));
        }
        for body in self.connected_bodies() {
            out.push(focus(&body, 0));
            if waiting {
                let chime = !self.is_quiet(&body) && !self.device(&body).fullscreen;
                out.push(envelope(&body, true, chime));
            }
        }
    }

    pub(super) fn ask_plan(&mut self, body: &str, out: &mut Vec<Out>) {
        if !self.settings.ask_for_plan
            || !PLAN_HOURS.contains(&self.clock.now().hour())
            || self.done_today(PLANNED)
        {
            return;
        }
        if let Some(why) = self.unfit(body) {
            return self.held("plan", "plan", why);
        }
        let (sass, now) = (self.sass(), self.now());
        let Some(wanted) = self.persona.line(Event::PlanAsk, sass, &[], false, now) else {
            return warn!("no line for plan_ask");
        };
        self.mark_today(PLANNED);
        let mut facts = String::new();
        let today = self.clock.now().date();
        let (due, carried): (Vec<Task>, Vec<Task>) = self
            .open_tasks()
            .into_iter()
            .partition(|t| t.due.is_some_and(|d| d <= today));
        if !due.is_empty() {
            facts.push_str(&format!("\nDue: {}.", names(&due)));
        }
        if !carried.is_empty() {
            facts.push_str(&format!("\nStill open: {}.", names(&carried)));
        }
        let hello = if MORNING.contains(&self.clock.now().hour()) {
            self.persona
                .line(Event::GreetingMorning, sass, &[], false, now)
        } else {
            None
        };
        if hello.is_some() {
            facts.push_str(&self.reminders_today());
            let from = self.start_of_day().as_second() - DAY;
            let (done, focused) = self.day_in_numbers(from);
            if !done.is_empty() || focused > 0 {
                facts.push_str(&format!("\nYesterday: {}.", counted(done.len(), focused)));
            }
        }
        if let Some((best, _)) = self.habits() {
            facts.push_str(&format!("\nYou work best {}.", stretch(best)));
        }
        let (text, moment) = match hello {
            Some(hello) => {
                self.note("morning brief".into());
                self.deed(
                    "Briefed you on the day",
                    "It was your first time here today.",
                );
                let facts = format!("{facts}\n{wanted}");
                let text = format!("{hello}{facts}");
                (text, Some(Moment::morning(facts)))
            }
            None => {
                self.note("asked for the plan".into());
                self.deed("Asked for the day's plan", "There wasn't one yet.");
                (format!("{wanted}{facts}"), None)
            }
        };
        let ask = self.ask(body, About::Plan, text, "Plan it", "Not today");
        self.deliver(moment, ask, out);
    }

    /// The morning's one message is still to come, so nothing else should say hello.
    pub(super) fn brief_due(&mut self, body: &str) -> bool {
        self.settings.ask_for_plan
            && !self.work.focusing
            && MORNING.contains(&self.clock.now().hour())
            && !self.done_today(PLANNED)
            && self.unfit(body).is_none()
    }

    /// "\nReminders: 14:30 call the bank." or nothing.
    fn reminders_today(&self) -> String {
        let now = self.clock.now();
        let end = self.start_of_day().as_second() + DAY;
        let today: Vec<String> = ok(reminders::all(&self.db))
            .iter()
            .filter(|r| r.due > now.timestamp() && r.due.as_second() < end)
            .take(DEBRIEF_SHOWN)
            .map(|r| format!("{} {}", reminders::describe(r.due, &now), clip(&r.text, 40)))
            .collect();
        match today.as_slice() {
            [] => String::new(),
            today => format!("\nReminders: {}.", today.join(", ")),
        }
    }

    /// What was finished in the day that began at `from`, and the minutes focused.
    pub(super) fn day_in_numbers(&self, from: i64) -> (Vec<Task>, i64) {
        let at = |s| Timestamp::from_second(s).unwrap_or(Timestamp::MIN);
        let until = (from + DAY).min(self.now().as_second());
        let done = ok(tasks::done_between(&self.db, from, from + DAY));
        let focused = ok(tasks::focused_since(&self.db, at(from), at(until)));
        (done, focused / 60)
    }

    pub(super) fn is_evening(&self) -> bool {
        let (now, at) = (self.clock.now(), self.settings.debrief_at);
        (now.hour(), now.minute()) >= (at.hour as i8, at.minute as i8)
    }

    fn evening(&mut self, body: &str, out: &mut Vec<Out>) {
        if !self.is_evening() || self.done_today(DEBRIEFED) {
            return;
        }
        // Nothing planned or done today: nothing to report.
        let Some(facts) = self.facts() else {
            return;
        };
        if let Some(why) = self.unfit(body) {
            return self.held("debrief", "debrief", why);
        }
        self.mark_today(DEBRIEFED);
        self.note("debrief".into());
        let why = format!("It was past {}.", self.settings.debrief_at);
        self.deed("Summed up the day", &why);
        self.debrief(body, facts, out);
    }

    // ---- what the body reports ----------------------------------------------------

    /// At the keys again after a real break.
    pub(super) fn came_back(&mut self, body: &str, work: &Work, out: &mut Vec<Out>) {
        let now = self.now();
        let muted = self.muted(Topic::Greetings);
        let lately = self
            .work
            .welcomed_back
            .is_some_and(|at| now.as_second() - at.as_second() < BACK_AGAIN);
        let why = if muted {
            Some("topic muted")
        } else if lately {
            Some("said it within the half hour")
        } else {
            self.unfit(body)
        };
        if let Some(why) = why {
            return self.held("back", "back", why);
        }
        if let Some(text) = self.time_left() {
            self.work.welcomed_back = Some(now);
            self.deed("Told you the time left", "You were back from a break.");
            return self.reply(body, text, out);
        }
        let in_hand =
            ok(tasks::last_in_hand(&self.db)).or_else(|| self.open_tasks().into_iter().next());
        let repo = self.work_line(&Work {
            app: None,
            ..work.clone()
        });
        match (in_hand, repo) {
            (Some(task), repo) => {
                let name = shown(&task);
                let step = self.next_step(&task);
                let step = step.map(|s| format!("\nNext step: {}.", s.text));
                let how = Delivery {
                    more: [step, repo.map(|r| format!("\n{r}"))]
                        .into_iter()
                        .flatten()
                        .collect(),
                    ..Delivery::default()
                };
                self.say(body, Event::WelcomeBack, &[("task", &name)], how, out);
            }
            (None, Some(repo)) => self.reply(body, repo, out),
            (None, None) => return,
        }
        self.work.welcomed_back = Some(now);
        self.note("welcomed back".into());
        self.deed("Told you where you left off", "You were back from a break.");
    }

    /// "12 minutes left on report.", during a session.
    pub(super) fn time_left(&self) -> Option<String> {
        if !self.work.focusing {
            return None;
        }
        let session = self.session()?;
        let left = minutes(session.ends - self.now().as_second());
        Some(match session.task {
            Some(t) => format!("{left} left on {}.", shown(&t)),
            None => format!("{left} left."),
        })
    }

    /// The answer to one of these questions? False if it's about something else.
    pub(super) fn work_answered(
        &mut self,
        body: &str,
        request_id: &str,
        yes: bool,
        out: &mut Vec<Out>,
    ) -> bool {
        let ours = |q: &mut Question| q.id == request_id && q.body == body;
        let Some(question) = self.work.question.take_if(ours) else {
            return false;
        };
        match (question.about, yes) {
            (About::Plan, true) => {
                self.expect(body, Expect::Plan);
                let open = self.open_box(body, request_id, PLAN_HINT);
                out.push(open);
            }
            (About::Daily(question), true) => {
                self.expect(body, Expect::Answer(question));
                let open = self.open_box(body, request_id, "a few words will do");
                out.push(open);
            }
            (About::Plan | About::Daily(_), false) => {}
            (About::Drift(app), yes) => self.drift_answered(body, &app, yes, out),
            (About::Steps(task, steps), true) => self.split_into(body, &task, &steps, out),
            (About::Steps(..), false) => self.reply(body, "Left whole.", out),
            (About::Step(task, step), true) => self.step_done(body, &task, &step, out),
            (About::Step(_, step), false) => {
                let text = format!("{} stays open. Type focus 15m to go on.", step.text);
                self.reply(body, text, out);
            }
            (About::Found(tasks), yes) => {
                for task in &tasks {
                    if yes {
                        ok(tasks::add_from_mail(&self.db, &task.text, self.now()));
                    }
                    ok(found::settle(&self.db, task.id));
                }
                if yes {
                    let text = format!("Added.\n{}", self.listed());
                    self.reply(body, text, out);
                }
            }
            (About::Job(id), true) => self.open_panel(body, &format!("#job-{id}"), out),
            (About::Job(_), false) => {}
            (About::Crate(things), keep) => self.crate_answered(body, &things, keep, out),
            (About::Forget(id), true) => {
                ok(memory::remove(&self.db, id));
                self.reply(body, "Forgotten.", out);
            }
            (About::Forget(_), false) => self.reply(body, "It stays on file.", out),
            (About::Done(task), true) => self.completed(body, &task, out),
            (About::Done(task), false) => {
                let text = format!("{} stays open. Type focus 15m to go on.", shown(&task));
                self.reply(body, text, out);
            }
        }
        true
    }

    // ---- typed --------------------------------------------------------------------

    /// What he asked to have typed here, unless that was too long ago.
    pub(super) fn expected(&mut self, body: &str) -> Option<Expect> {
        let now = self.now().as_second();
        let (_, _, what) = self
            .work
            .expecting
            .take()
            .filter(|(b, at, _)| b == body && now - at.as_second() < TYPED_WITHIN)?;
        Some(what)
    }

    pub(super) fn plan(&mut self, body: &str, mut wanted: Vec<String>, out: &mut Vec<Out>) {
        let left_off = wanted.split_off(wanted.len().min(PLAN_MAX));
        let wanted: Vec<_> = wanted.iter().map(|t| self.dated(t)).collect();
        if tasks::plan(&self.db, &wanted, self.now())
            .inspect_err(|e| warn!("database: {e}"))
            .is_err()
        {
            return self.say(body, Event::Error, &[], Delivery::default(), out);
        }
        self.work.expecting = None;
        self.mark_today(PLANNED);
        if self.is_evening() {
            // Too fresh to sum up.
            self.mark_today(DEBRIEFED);
        }
        let mut text = format!("Plan set.\n{}", self.listed());
        if !left_off.is_empty() {
            let left_off = clip(&left_off.join(", "), TASK_SHOWN);
            text.push_str(&format!("\nFour is the limit. Left off: {left_off}."));
        }
        self.reply(body, text, out);
    }

    pub(super) fn show_tasks(&mut self, body: &str, out: &mut Vec<Out>) {
        let open = self.open_tasks();
        let mut text = if open.is_empty() {
            "No tasks yet. Type plan, then the main one and any others, with commas.".into()
        } else {
            self.listed()
        };
        if let Some(left) = self.time_left() {
            text = format!("{left}\n{text}");
        }
        self.reply(body, text, out);
    }

    pub(super) fn add_task(&mut self, body: &str, text: &str, out: &mut Vec<Out>) {
        let (text, due) = self.dated(text);
        match tasks::add(&self.db, &text, due, self.now()) {
            Ok(task) => {
                let when = when(&task, self.clock.now().date());
                self.reply(body, format!("On the list: {}{when}.", shown(&task)), out)
            }
            Err(e) => {
                warn!("database: {e}");
                self.say(body, Event::Error, &[], Delivery::default(), out)
            }
        }
    }

    /// The task those words mean, or a reply that says why not.
    pub(super) fn meant(&mut self, body: &str, words: &str, out: &mut Vec<Out>) -> Option<Task> {
        match tasks::find(&self.open_tasks(), words) {
            Ok(task) => Some(task),
            Err(several) => {
                let text = if several.is_empty() {
                    format!("No open task matches {}.", clip(words, TASK_SHOWN))
                } else {
                    format!(
                        "That could be {}. Use its number from tasks.",
                        names(&several)
                    )
                };
                self.reply(body, text, out);
                None
            }
        }
    }

    pub(super) fn done(&mut self, body: &str, words: Option<String>, out: &mut Vec<Out>) {
        let task = match words {
            Some(words) => match self.step_named(&words) {
                // A task's own name comes first.
                Some((task, step))
                    if tasks::find(&self.open_tasks(), &words).is_err_and(|e| e.is_empty()) =>
                {
                    return self.step_done(body, &task, &step, out);
                }
                _ => self.meant(body, &words, out),
            },
            None => {
                let mut open = self.open_tasks();
                let in_hand = self.session().and_then(|s| s.task);
                // He was just asking about this one.
                let asked = match self.work.question.as_ref().map(|q| &q.about) {
                    Some(About::Done(task) | About::Step(task, _)) => Some(task.clone()),
                    _ => None,
                };
                let task = in_hand
                    .or(asked)
                    .or_else(|| (open.len() == 1).then(|| open.remove(0)));
                if task.is_none() {
                    let text = if open.is_empty() {
                        "Nothing is open.".into()
                    } else {
                        format!("Which one? Type done and its number.\n{}", self.listed())
                    };
                    self.reply(body, text, out);
                }
                // Just "done" means the step in hand.
                if let Some(task) = &task
                    && let Some(step) = self.next_step(task)
                {
                    self.work
                        .question
                        .take_if(|q| matches!(q.about, About::Step(..)));
                    return self.step_done(body, task, &step, out);
                }
                task
            }
        };
        if let Some(task) = task {
            self.completed(body, &task, out);
        }
    }

    pub(super) fn completed(&mut self, body: &str, task: &Task, out: &mut Vec<Out>) {
        let now = self.now();
        ok(tasks::finish(&self.db, task.id, now));
        self.settle(task.id, out);
        self.persona.appraise(Appraisal::ReminderDone, now);
        self.note(format!("task #{} done", task.id));
        self.deed("Celebrated", &format!("You finished {}.", shown(task)));
        let next = self.open_tasks();
        let more = match next.first() {
            Some(next) => format!("\nNext: {}.", shown(next)),
            None => "\nThe list is clear.".into(),
        };
        let how = Delivery {
            more,
            mood: Some(Mood::Pleased),
            ..Delivery::default()
        };
        self.say(body, Event::TaskDone, &[("task", &shown(task))], how, out);
        self.work.show_corner = true;
        self.act_out(body, "stack_cube", Place::Home, true, out);
    }

    /// Task `id` is no longer open: end the session or question about it.
    fn settle(&mut self, id: i64, out: &mut Vec<Out>) {
        self.work.question.take_if(|q| {
            matches!(&q.about,
                About::Done(t) | About::Step(t, _) | About::Steps(t, _) if t.id == id)
        });
        if self
            .session()
            .and_then(|s| s.task)
            .is_some_and(|t| t.id == id)
        {
            self.close_session();
            self.release(out);
        }
    }

    pub(super) fn drop_task(&mut self, body: &str, words: &str, out: &mut Vec<Out>) {
        let Some(task) = self.meant(body, words, out) else {
            return;
        };
        self.settle(task.id, out);
        ok(tasks::remove(&self.db, task.id));
        self.reply(body, format!("Dropped: {}.", shown(&task)), out);
    }

    pub(super) fn focus(
        &mut self,
        body: &str,
        length: Option<Duration>,
        on: Option<String>,
        out: &mut Vec<Out>,
    ) {
        let now = self.now();
        let open = self.open_tasks();
        let task = match on {
            // Not on the list: it is now.
            Some(words) => match tasks::find(&open, &words) {
                Ok(task) => Some(task),
                Err(several) if several.is_empty() => match self.step_named(&words) {
                    Some((task, _)) => Some(task),
                    None => ok(tasks::add(&self.db, &words, None, now).map(Some)),
                },
                Err(_) => {
                    self.meant(body, &words, out);
                    return;
                }
            },
            None => open.into_iter().next(),
        };
        let wanted = length.unwrap_or(FOCUS_USUAL);
        let length = wanted.min(FOCUS_MAX);
        let ends = now.as_second() + length.as_secs() as i64;
        // A new one replaces whatever was under way.
        self.close_session();
        if let Err(e) =
            tasks::start_focus(&self.db, task.as_ref().map(|t| t.id), now.as_second(), ends)
        {
            warn!("database: {e}");
            self.release(out);
            return self.say(body, Event::Error, &[], Delivery::default(), out);
        }
        self.work.question = None;
        self.work.focusing = true;
        self.work.watch = Watch::default();
        self.note(format!("focus for {}", short_duration(length)));
        for body in self.connected_bodies() {
            out.push(focus(&body, length.as_secs() as i64));
        }
        let name = task.as_ref().map_or("the work".into(), shown);
        let length = short_duration(length);
        let why = format!("You started {length} of focus on {name}.");
        self.deed("Took post by your work", &why);
        let vars = [("task", name.as_str()), ("length", length.as_str())];
        let step = task.as_ref().and_then(|t| self.next_step(t));
        let mut more = step.map_or(String::new(), |s| format!("\nFirst: {}.", s.text));
        if let Some(task) = &task {
            more.push_str(&self.bring_up_kept(task));
        }
        if wanted > FOCUS_MAX {
            more.push_str("\nThree hours is the limit.");
        }
        let how = Delivery {
            more,
            ..Delivery::default()
        };
        self.say(body, Event::FocusStart, &vars, how, out);
        self.act_out(body, "take_post", Place::NearWork, true, out);
    }

    pub(super) fn stop_focus(&mut self, body: &str, out: &mut Vec<Out>) {
        let Some(session) = self.session() else {
            return self.reply(body, "No focus session is running.", out);
        };
        self.release(out);
        self.deed("Left his post", "You ended the focus session.");
        self.wind_up(body, session, out);
    }

    pub(super) fn debrief_now(&mut self, body: &str, out: &mut Vec<Out>) {
        match self.facts() {
            Some(facts) => self.debrief(body, facts, out),
            None => self.reply(
                body,
                "Nothing to report. No tasks and no focus time today.",
                out,
            ),
        }
    }

    /// Forgetting can't be undone, so it is asked first.
    pub(super) fn forget_this(&mut self, body: &str, words: &str, out: &mut Vec<Out>) {
        let mut found = ok(memory::find(&self.db, words, FORGET_SHOWN));
        if let Some(at) = found
            .iter()
            .position(|m| m.text.eq_ignore_ascii_case(words.trim()))
        {
            found = vec![found.swap_remove(at)];
        }
        match found.as_slice() {
            [] => {
                let text = format!("I have nothing on {}.", clip(words.trim(), TASK_SHOWN));
                self.reply(body, text, out);
            }
            [one] => {
                let text = format!("Forget this?\n{}", one.text);
                let ask = self.ask(body, About::Forget(one.id), text, "Forget it", "Keep it");
                out.push(ask);
            }
            several => {
                let list: Vec<String> = several.iter().map(|m| format!("- {}", m.text)).collect();
                let text = format!("Which one? Use more of its words.\n{}", list.join("\n"));
                self.reply(body, text, out);
            }
        }
    }

    // ---- the list, and what might belong on it --------------------------------------

    fn listed(&self) -> String {
        numbered(&self.open_tasks(), self.clock.now().date(), |t| {
            self.next_step(t)
        })
    }

    /// "pay rent by friday" as the task and the date.
    fn dated(&self, text: &str) -> (String, Option<Date>) {
        let today = self.clock.now().date();
        let (task, due) = split_due(text);
        let date = match due {
            None => return (task, None),
            Some(Due::Today) => Some(today),
            Some(Due::Tomorrow) => today.tomorrow().ok(),
            Some(Due::Weekday(day)) => {
                let ahead =
                    (day as i64 - today.weekday().to_monday_zero_offset() as i64).rem_euclid(7);
                today.checked_add(ahead.days()).ok()
            }
            Some(Due::Date(y, m, d)) => Date::new(y, m, d).ok(),
        };
        match date {
            Some(date) => (task, Some(date)),
            // No such day: keep what was typed.
            None => (text.trim().to_string(), None),
        }
    }

    fn ask_found(&mut self, body: &str, out: &mut Vec<Out>) {
        let now = self.now();
        let lately = |at: Timestamp| now.as_second() - at.as_second() < FOUND_GAP;
        // The mail itself is told about first.
        if self.mail_watch.is_some() || self.work.asked_found.is_some_and(lately) {
            return;
        }
        let waiting = ok(found::waiting(&self.db, false));
        if waiting.is_empty() || self.unfit(body).is_some() {
            return;
        }
        self.work.asked_found = Some(now);
        self.note(format!("asked about {} found tasks", waiting.len()));
        self.deed("Asked about possible tasks", "He found them in your mail.");
        self.offer_found(body, waiting, out);
    }

    fn offer_found(&mut self, body: &str, mut waiting: Vec<Task>, out: &mut Vec<Out>) {
        waiting.truncate(FOUND_SHOWN);
        for task in &waiting {
            ok(found::asked(&self.db, task.id));
        }
        let list: Vec<String> = waiting.iter().map(|t| format!("- {}", shown(t))).collect();
        let text = format!(
            "From your mail. Do these go on the list?\n{}",
            list.join("\n")
        );
        let ask = self.ask(body, About::Found(waiting), text, "Add them", "No");
        out.push(ask);
    }

    pub(super) fn show_found(&mut self, body: &str, out: &mut Vec<Out>) {
        let waiting = ok(found::waiting(&self.db, true));
        if waiting.is_empty() {
            return self.reply(
                body,
                "I have found nothing new that looks like a task.",
                out,
            );
        }
        self.offer_found(body, waiting, out);
    }

    // ---- screen time -----------------------------------------------------------------

    pub(super) fn used(&self, from: i64, to: i64) -> Total {
        let at = |s| Timestamp::from_second(s).unwrap_or(Timestamp::MIN);
        ok(usage::total(&self.db, at(from), at(to)))
    }

    fn habits(&self) -> Option<(i8, i8)> {
        ok(usage::habits(&self.db, &self.clock.now()))
    }

    pub(super) fn show_today(&mut self, body: &str, out: &mut Vec<Out>) {
        if !self.settings.track_apps {
            return self.reply(body, TRACKING_OFF, out);
        }
        let from = self.start_of_day().as_second();
        let total = self.used(from, from + DAY);
        if total.seconds < 60 {
            return self.reply(body, "Nothing counted yet today.", out);
        }
        let mut text = format!("{} at the screen today.", hours(total.seconds));
        let apps = top_apps(&total);
        if !apps.is_empty() {
            text.push_str(&format!(
                "\n{apps}.\nYou switched apps {} times.",
                total.switches
            ));
        }
        self.reply(body, text, out);
    }

    pub(super) fn show_week(&mut self, body: &str, out: &mut Vec<Out>) {
        let mut text = if self.settings.track_apps {
            self.week()
                .unwrap_or("Nothing counted yet this week.".into())
        } else {
            TRACKING_OFF.into()
        };
        if let Some(scores) = self.scores() {
            text.push_str(&format!("\n{scores}"));
        }
        self.reply(body, text, out);
    }

    /// The last seven days, today included.
    fn week(&self) -> Option<String> {
        let from = self.start_of_day().as_second() - 6 * DAY;
        let total = self.used(from, from + 8 * DAY);
        if total.seconds < SCREEN_WORTH {
            return None;
        }
        let start = Timestamp::from_second(from).ok()?;
        let days = ok(usage::days(&self.db, start, self.clock.now().time_zone())).max(1);
        let average = hours(total.seconds / days as i64);
        let mut text = format!("Last 7 days: {}, {average} a day.", hours(total.seconds));
        let apps = top_apps(&total);
        if !apps.is_empty() {
            text.push_str(&format!("\nMost used: {apps}."));
        }
        text.push_str(&match self.habits() {
            Some((best, worst)) => format!(
                "\nYou work best {} and drift most {}.",
                stretch(best),
                stretch(worst)
            ),
            None => "\nToo early to name your best hours.".into(),
        });
        Some(text)
    }

    /// What was done today, the time focused and what is still open. None if there's
    /// nothing of any of them.
    fn facts(&self) -> Option<String> {
        let from = self.start_of_day();
        let done = ok(tasks::done_since(&self.db, from));
        let focused = ok(tasks::focused_since(&self.db, from, self.now())) / 60;
        let open = self.open_tasks();
        let mut facts = Vec::new();
        if !done.is_empty() {
            facts.push(format!("Done: {}.", names(&done)));
        }
        if focused > 0 {
            let time = short_duration(Duration::from_secs(focused as u64 * 60));
            facts.push(format!("Focused: {time}."));
        }
        if !open.is_empty() {
            facts.push(format!("Carried over: {}.", names(&open)));
        }
        let screen = self.used(from.as_second(), from.as_second() + DAY);
        if screen.seconds >= SCREEN_WORTH {
            let apps = top_apps(&screen);
            let apps = if apps.is_empty() {
                apps
            } else {
                format!(": {apps}")
            };
            facts.push(format!("Screen: {}{apps}.", hours(screen.seconds)));
        }
        if self.clock.now().weekday() == Weekday::Sunday
            && let Some(week) = self.week()
        {
            facts.push(week);
            facts.extend(self.scores());
        }
        (!facts.is_empty()).then(|| facts.join("\n"))
    }

    fn debrief(&mut self, body: &str, facts: String, out: &mut Vec<Out>) {
        let score = if self.score_wanted() {
            "\nHow was today, 1 to 10? Type the number."
        } else {
            ""
        };
        let how = Delivery {
            sticky: true,
            more: format!("\n{facts}{score}"),
            ..Delivery::default()
        };
        self.work.show_corner = true;
        self.say(body, Event::Debrief, &[], how, out);
    }
}

const TRACKING_OFF: &str = "Screen time is off. Set track_apps = true in brain.toml.";

/// "from 10:00 to 12:00"
fn stretch(hour: i8) -> String {
    format!("from {hour:02}:00 to {:02}:00", hour + 2)
}

fn focus(body: &str, seconds_left: i64) -> Out {
    Out {
        to: body.to_string(),
        command: BrainCommand::Focus {
            seconds_left: seconds_left.max(0) as u64,
        },
    }
}
