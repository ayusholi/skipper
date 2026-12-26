//! The working day: the plan, focus sessions, coming back from a break and the
//! evening debrief. Whatever he brings up unasked first passes [`Mind::unfit`].

use std::time::Duration;

use jiff::civil::{Date, Weekday};
use jiff::{Timestamp, ToSpan};
use skipper_protocol::command::{Due, short_duration, split_due};
use skipper_protocol::{BrainCommand, Mood, Place, Work};
use tracing::warn;

use super::voice::Moment;
use super::{ASK_LASTS, DAY, Delivery, Mind, Out, clip, envelope, ok, plain};
use crate::found;
use crate::mail;
use crate::memory;
use crate::persona::appraisal::Appraisal;
use crate::persona::event::Event;
use crate::persona::relationship::{self, Topic};
use crate::tasks::{self, Session, Task};
use crate::usage::{self, Total};

const FOCUS_USUAL: Duration = Duration::from_secs(45 * 60);
const FOCUS_MAX: Duration = Duration::from_secs(3 * 3600);
/// The main objective and three more.
const PLAN_MAX: usize = 4;
/// He asks for the plan between these hours.
const PLAN_HOURS: std::ops::Range<i8> = 5..17;
/// He leaves this long after the last exchange before starting one of his own.
const SETTLE_IN: i64 = 60;
/// After "Plan it", this long for the answer to be typed.
const PLAN_ANSWER: i64 = 5 * 60;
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

enum About {
    Plan,
    /// Is this done?
    Done(Task),
    /// Are these yours? Not on the list yet.
    Found(Vec<Task>),
    /// Forget this memory?
    Forget(i64),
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
    /// Said yes to planning here; the next line that isn't a command is the plan.
    planning: Option<(String, Timestamp)>,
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
        self.planning.take_if(|(b, _)| b == body);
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
fn numbered(tasks: &[Task], today: Date) -> String {
    let lines = tasks.iter().enumerate().take(super::LIST_SHOWN);
    let mut lines: Vec<String> = lines
        .map(|(i, t)| {
            let main = if i == 0 { " (main)" } else { "" };
            format!("{}. {}{main}{}", i + 1, shown(t), when(t, today))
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
        let asking = self.work.asking(body) || self.asks.values().any(|a| a.body == body);
        let device = self.device(body);
        if device.fullscreen {
            Some("something is fullscreen")
        } else if device.away || now - device.last_active.as_second() > super::WORKING {
            Some("nobody at the keys")
        } else if asking {
            Some("a question is already open")
        } else {
            None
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

    fn ask(&mut self, body: &str, about: About, text: String, yes: &str, no: &str) -> Out {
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
    fn act_out(&mut self, body: &str, activity: &str, place: Place, out: &mut Vec<Out>) {
        let now = self.now();
        out.push(Out {
            to: body.to_string(),
            command: BrainCommand::Perform {
                activity: activity.into(),
                place,
                line: None,
                asked: true,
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
        let talking = |at: Timestamp| now - at.as_second() < SETTLE_IN;
        if self.work.focusing || self.work.talked.is_some_and(talking) {
            return;
        }
        self.ask_plan(&body, out);
        self.ask_found(&body, out);
        self.evening(&body, out);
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
        let spent = self.now().as_second().min(session.ends) - session.started;
        let Some(task) = session.task else {
            let text = format!("Time. {} logged.", minutes(spent));
            return self.reply(body, text, out);
        };
        let name = shown(&task);
        let (sass, now) = (self.sass(), self.now());
        let vars = [("task", name.as_str())];
        let line = self.persona.line(Event::FocusOver, sass, &vars, false, now);
        let text = line.unwrap_or_else(|| format!("Is {name} done?"));
        let ask = self.ask(body, About::Done(task), text, "Done", "Not yet");
        self.deliver(Moment::of(Event::FocusOver, &vars, ""), ask, out);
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

    fn ask_plan(&mut self, body: &str, out: &mut Vec<Out>) {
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
        let Some(mut text) = self.persona.line(Event::PlanAsk, sass, &[], false, now) else {
            return warn!("no line for plan_ask");
        };
        let carried = self.open_tasks();
        let today = self.clock.now().date();
        let (due, carried): (Vec<Task>, Vec<Task>) = carried
            .into_iter()
            .partition(|t| t.due.is_some_and(|d| d <= today));
        if !due.is_empty() {
            text.push_str(&format!("\nDue: {}.", names(&due)));
        }
        if !carried.is_empty() {
            text.push_str(&format!("\nStill open: {}.", names(&carried)));
        }
        if let Some((best, _)) = self.habits() {
            text.push_str(&format!("\nYou work best {}.", stretch(best)));
        }
        self.mark_today(PLANNED);
        self.note("asked for the plan".into());
        self.deed("Asked for the day's plan", "There wasn't one yet.");
        let ask = self.ask(body, About::Plan, text, "Plan it", "Not today");
        out.push(ask);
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
                let how = Delivery {
                    more: repo.map(|r| format!("\n{r}")).unwrap_or_default(),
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
                self.work.planning = Some((body.to_string(), self.now()));
                out.push(Out {
                    to: body.to_string(),
                    command: BrainCommand::Prompt {
                        request_id: request_id.to_string(),
                        hint: PLAN_HINT.into(),
                    },
                });
            }
            (About::Plan, false) => {}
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

    /// Is this line, which isn't a command, the plan he asked for?
    pub(super) fn is_the_plan(&mut self, body: &str) -> bool {
        let now = self.now().as_second();
        self.work
            .planning
            .take()
            .is_some_and(|(b, at)| b == body && now - at.as_second() < PLAN_ANSWER)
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
        self.work.planning = None;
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
    fn meant(&mut self, body: &str, words: &str, out: &mut Vec<Out>) -> Option<Task> {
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
            Some(words) => self.meant(body, &words, out),
            None => {
                let mut open = self.open_tasks();
                let in_hand = self.session().and_then(|s| s.task);
                // He was just asking about this one.
                let asked = match self.work.question.as_ref().map(|q| &q.about) {
                    Some(About::Done(task)) => Some(task.clone()),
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
                task
            }
        };
        if let Some(task) = task {
            self.completed(body, &task, out);
        }
    }

    pub(super) fn completed(&mut self, body: &str, task: &Task, out: &mut Vec<Out>) {
        let now = self.now();
        let main = self.open_tasks().first().is_some_and(|t| t.id == task.id);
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
        let show = if main { "excited" } else { "proud" };
        self.act_out(body, show, Place::Here, out);
    }

    /// Task `id` is no longer open: end the session or question about it.
    fn settle(&mut self, id: i64, out: &mut Vec<Out>) {
        self.work
            .question
            .take_if(|q| matches!(&q.about, About::Done(t) if t.id == id));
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
                Err(several) if several.is_empty() => {
                    ok(tasks::add(&self.db, &words, None, now).map(Some))
                }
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
        self.note(format!("focus for {}", short_duration(length)));
        for body in self.connected_bodies() {
            out.push(focus(&body, length.as_secs() as i64));
        }
        let name = task.as_ref().map_or("the work".into(), shown);
        let length = short_duration(length);
        let why = format!("You started {length} of focus on {name}.");
        self.deed("Took post by your work", &why);
        let vars = [("task", name.as_str()), ("length", length.as_str())];
        let how = Delivery {
            more: if wanted > FOCUS_MAX {
                "\nThree hours is the limit.".into()
            } else {
                String::new()
            },
            ..Delivery::default()
        };
        self.say(body, Event::FocusStart, &vars, how, out);
        self.act_out(body, "take_post", Place::NearWork, out);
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
        numbered(&self.open_tasks(), self.clock.now().date())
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
        if !self.settings.track_apps {
            return self.reply(body, TRACKING_OFF, out);
        }
        let text = self
            .week()
            .unwrap_or("Nothing counted yet this week.".into());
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
        }
        (!facts.is_empty()).then(|| facts.join("\n"))
    }

    fn debrief(&mut self, body: &str, facts: String, out: &mut Vec<Out>) {
        let how = Delivery {
            sticky: true,
            more: format!("\n{facts}"),
            ..Delivery::default()
        };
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
