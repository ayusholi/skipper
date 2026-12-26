//! Looking after the day: drifting off during focus, splitting a task, the question he
//! asks once a day and the score the evening gets.

use std::collections::HashMap;

use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};
use skipper_protocol::command::{Command, split_tasks};
use skipper_protocol::{AppTime, BrainCommand};

use super::work::{About, Expect, shown};
use super::{Delivery, Mind, NATURAL_PAUSE, Out, clip, ok};
use crate::memory::{self, Kind};
use crate::persona::event::Event;
use crate::persona::relationship::{self, Topic};
use crate::tasks::{self, Step, Task};

/// This long in an app that isn't part of the job before he says so, in seconds...
const DRIFT_AFTER: u64 = 4 * 60;
/// ...and this long before he says it again.
const DRIFT_HUSH: i64 = 10 * 60;
/// How an app that is part of the job is written down, after its name.
const COUNTS: &str = " counts as work";

/// The question of the day is asked between these hours,
const ASKING_HOURS: std::ops::Range<i8> = 10..20;
/// this long after the last exchange,
const UNDISTURBED: i64 = 3600;
/// and only once a week after this many went unanswered in a row.
const UNANSWERED: i64 = 3;
/// When it was last asked, which comes next, and how many went unanswered. In `meta`.
const ASKED_ON: &str = "question_day";
const NEXT_QUESTION: &str = "question_next";
const IGNORED: &str = "question_ignored";
/// Before this hour, "today" is still last night.
const NEW_DAY: i64 = 5 * 3600;

/// What he asks, and how the answer is written down.
const QUESTIONS: [(&str, &str); 14] = [
    (
        "What does a good day look like for you?",
        "What a good day looks like",
    ),
    (
        "When do you do your best thinking?",
        "Does their best thinking",
    ),
    (
        "What usually pulls you off course?",
        "What pulls them off course",
    ),
    ("What are you working towards this year?", "Working towards"),
    (
        "Which kind of task do you always put off?",
        "Always puts off",
    ),
    ("What should I never interrupt?", "Never to be interrupted"),
    (
        "Who is counting on your work just now?",
        "Who is counting on their work",
    ),
    (
        "How do you like to start the morning?",
        "How they like to start the morning",
    ),
    (
        "What does a proper break look like?",
        "What a proper break looks like",
    ),
    (
        "What have you done lately that you are proud of?",
        "Proud of",
    ),
    (
        "What would you do with a free afternoon?",
        "What they would do with a free afternoon",
    ),
    ("What are you trying to learn?", "Trying to learn"),
    (
        "When should your working day end?",
        "When their working day should end",
    ),
    (
        "What should I be stricter about?",
        "What I should be stricter about",
    ),
];

/// Which apps have had the time during this focus session.
#[derive(Default)]
pub(super) struct Watch {
    /// In front when it began, so part of the job. None: not told yet.
    // shortcut: after a restart mid-session it is whatever is in front by then; keep it
    // with the session if that ever matters.
    job: Option<String>,
    /// Milliseconds in every other app since they were last at the job.
    strayed: HashMap<String, u64>,
    hushed_until: i64,
}

impl Watch {
    pub(super) fn hush(&mut self, now: Timestamp) {
        self.strayed.clear();
        self.hushed_until = now.as_second() + DRIFT_HUSH;
    }
}

impl Mind {
    // ---- drifting ------------------------------------------------------------------

    /// About a minute's worth of apps, and the one in front now. Judged here, by name:
    /// nothing about it leaves the laptop unless a model words the question.
    pub(super) fn watch_apps(
        &mut self,
        body: &str,
        spans: &[AppTime],
        front: Option<String>,
        out: &mut Vec<Out>,
    ) {
        let Some(front) = front.filter(|f| self.work.focusing && !f.is_empty()) else {
            return;
        };
        let now = self.now();
        if self.work.watch.job.is_none() {
            // What this report covers was mostly before the session.
            self.work.watch.job = Some(front);
            return;
        }
        let known: Vec<String> = ok(memory::all(&self.db))
            .iter()
            .filter_map(|m| m.text.trim_end_matches('.').strip_suffix(COUNTS))
            .map(str::to_lowercase)
            .collect();
        let watch = &mut self.work.watch;
        let job = watch.job.clone();
        let ours = |app: &str| job.as_deref() == Some(app) || known.contains(&app.to_lowercase());
        let (mut on, mut off) = (0, 0);
        for s in spans.iter().filter(|s| !s.app.is_empty()) {
            if ours(&s.app) {
                on += s.millis;
            } else {
                off += s.millis;
                *watch.strayed.entry(s.app.clone()).or_default() += s.millis;
            }
        }
        if on > off {
            return watch.strayed.clear();
        }
        let spent = watch.strayed.get(&front).copied().unwrap_or(0) / 1000;
        if ours(&front) || spent < DRIFT_AFTER || now.as_second() < watch.hushed_until {
            return;
        }
        // Watching something needs no keys, so being away from them is no excuse here.
        let why = if self.muted(Topic::Drifting) {
            Some("topic muted")
        } else if self.is_quiet(body) {
            Some("quiet")
        } else {
            self.engaged(body)
        };
        if let Some(why) = why {
            return self.held("drift", "drift", why);
        }
        self.work.watch.hush(now);
        let minutes = (spent / 60).to_string();
        self.note("asked about drifting".into());
        self.deed(
            &format!("Asked about {front}"),
            "You were focusing, and it wasn't part of the job.",
        );
        let vars = [("app", front.as_str()), ("minutes", minutes.as_str())];
        let about = About::Drift(front.clone());
        self.ask_line(body, about, Event::Drift, &vars, "It is", "Back to it", out);
    }

    pub(super) fn drift_answered(
        &mut self,
        body: &str,
        app: &str,
        part_of_it: bool,
        out: &mut Vec<Out>,
    ) {
        let now = self.now();
        self.work.watch.hush(now);
        let text = if part_of_it {
            ok(memory::add(
                &self.db,
                Kind::You,
                &format!("{app}{COUNTS}"),
                now,
            ));
            format!("Noted: {app}{COUNTS}. To undo that, type: forget {app}")
        } else {
            format!("Good. {}", self.time_left().unwrap_or_default())
        };
        self.reply(body, text.trim_end(), out);
    }

    // ---- splitting a task ------------------------------------------------------------

    pub(super) fn next_step(&self, task: &Task) -> Option<Step> {
        ok(tasks::steps(&self.db, task.id)).into_iter().next()
    }

    /// The one open step those words mean, and its task.
    pub(super) fn step_named(&self, words: &str) -> Option<(Task, Step)> {
        let words = words.trim().to_lowercase();
        let mut found = self.open_tasks().into_iter().flat_map(|t| {
            let steps = ok(tasks::steps(&self.db, t.id)).into_iter();
            steps.map(move |s| (t.clone(), s))
        });
        let mut hits = found
            .by_ref()
            .filter(|(_, s)| s.text.to_lowercase().contains(&words));
        match (hits.next(), hits.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }

    pub(super) fn split(&mut self, body: &str, words: &str, late_by: u64, out: &mut Vec<Out>) {
        if late_by > super::ORDER_STALE {
            return out.push(super::late(body));
        }
        if !self.devices.get(body).is_some_and(|d| d.connected) {
            return self.reply(body, "The robot has to be running for that.", out);
        }
        let Some(task) = self.meant(body, words, out) else {
            return;
        };
        if !self.ask_for_split(body, &task) {
            let text = self.steps_wanted(body, task);
            self.reply(body, text, out);
        }
    }

    /// He has none to offer: the next line typed is taken as the steps.
    pub(super) fn steps_wanted(&mut self, body: &str, task: Task) -> String {
        let text = format!(
            "What are the steps for {}? Type them in order, with commas.",
            shown(&task)
        );
        self.expect(body, Expect::Steps(task));
        text
    }

    /// Nothing is added until the user says yes to it.
    pub(super) fn offer_steps(&mut self, body: &str, task: Task, steps: Vec<String>) -> Out {
        let text = format!("{}, in steps:\n{}", shown(&task), in_order(&steps));
        self.ask(body, About::Steps(task, steps), text, "Use them", "No")
    }

    pub(super) fn split_into(
        &mut self,
        body: &str,
        task: &Task,
        steps: &[String],
        out: &mut Vec<Out>,
    ) {
        if tasks::set_steps(&self.db, task.id, steps).is_err() {
            return self.say(body, Event::Error, &[], Delivery::default(), out);
        }
        self.note(format!("task #{} split into {}", task.id, steps.len()));
        let first = steps.first().map_or("", String::as_str);
        let text = format!("Split. First: {first}. Type done as you finish each one.");
        self.reply(body, text, out);
    }

    /// Tick off a step and name the next. After the last, ask about the task itself.
    pub(super) fn step_done(&mut self, body: &str, task: &Task, step: &Step, out: &mut Vec<Out>) {
        ok(tasks::finish_step(&self.db, step.id, self.now()));
        self.note(format!("step #{} done", step.id));
        self.deed("Ticked off a step", &format!("You finished {}.", step.text));
        if let Some(next) = self.next_step(task) {
            let text = format!("{}: done. Next: {}.", step.text, next.text);
            return self.reply(body, text, out);
        }
        let text = format!("That was the last step of {}. Is it finished?", shown(task));
        let ask = self.ask(body, About::Done(task.clone()), text, "Done", "Not yet");
        out.push(ask);
    }

    // ---- one question a day ------------------------------------------------------------

    pub(super) fn ask_daily(&mut self, body: &str, out: &mut Vec<Out>) {
        let (now, today) = (self.now(), self.clock.now().date());
        let device = self.device(body);
        let resting = device
            .idle_reading
            .is_some_and(|(idle, _)| idle >= NATURAL_PAUSE.as_secs() as i64);
        let settled = |at: Timestamp| now.as_second() - at.as_second() >= UNDISTURBED;
        if !resting
            || !self.work.talked.is_some_and(settled)
            || !ASKING_HOURS.contains(&self.clock.now().hour())
            || self.muted(Topic::Questions)
        {
            return;
        }
        let ignored = self.counter(IGNORED);
        let gap = if ignored >= UNANSWERED { 7 } else { 1 };
        let last = ok(relationship::meta(&self.db, ASKED_ON)).and_then(|d| d.parse::<Date>().ok());
        if last.is_some_and(|d| (today - d).get_days() < gap) || self.unfit(body).is_some() {
            return;
        }
        let at = self.counter(NEXT_QUESTION);
        let Some((question, _)) = usize::try_from(at).ok().and_then(|i| QUESTIONS.get(i)) else {
            return;
        };
        let keep = |key, value: String| ok(relationship::set_meta(&self.db, key, &value));
        keep(ASKED_ON, today.to_string());
        keep(NEXT_QUESTION, (at + 1).to_string());
        // Until it's answered.
        keep(IGNORED, (ignored + 1).to_string());
        self.note("asked the question of the day".into());
        self.deed("Asked you a question", "He wants to know you better.");
        let text = format!("One question, then I'm gone. {question}");
        let ask = self.ask(body, About::Daily(at as usize), text, "Answer", "Skip");
        out.push(ask);
    }

    fn counter(&self, key: &str) -> i64 {
        let value = ok(relationship::meta(&self.db, key));
        value.and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    fn daily_answered(&mut self, body: &str, question: usize, answer: &str, out: &mut Vec<Out>) {
        ok(relationship::set_meta(&self.db, IGNORED, "0"));
        let about = QUESTIONS.get(question).map_or("Said", |(_, about)| about);
        self.remember_this(body, &format!("{about}: {}", answer.trim()), out);
    }

    // ---- what he is waiting to be told ---------------------------------------------------

    pub(super) fn expect(&mut self, body: &str, what: Expect) {
        self.work.expecting = Some((body.to_string(), self.now(), what));
    }

    /// Is this line what he asked to have typed? Commands stay commands.
    pub(super) fn takes_as_answer(
        &mut self,
        body: &str,
        command: &Command,
        text: &str,
        out: &mut Vec<Out>,
    ) -> bool {
        let answering = matches!(self.work.expecting, Some((_, _, Expect::Answer(_))));
        let loose = match command {
            Command::Unknown | Command::AddTask(_) => true,
            Command::Remember(_) => answering,
            // "Done by six" is an answer; "done report" is not.
            Command::Done(Some(words)) => {
                let open = self.open_tasks();
                answering && tasks::find(&open, words).is_err_and(|several| several.is_empty())
            }
            _ => false,
        };
        if !loose {
            return false;
        }
        let Some(what) = self.expected(body) else {
            return false;
        };
        // "I need to a, b" is a and b.
        let listed = split_tasks(match command {
            Command::AddTask(tasks) => tasks,
            _ => text,
        });
        match what {
            Expect::Plan if listed.is_empty() => {}
            Expect::Plan => self.plan(body, listed, out),
            // One thing without a comma is more likely something else he was told.
            Expect::Steps(_) if listed.len() < 2 => return false,
            Expect::Steps(task) => self.split_into(body, &task, &listed, out),
            Expect::Answer(question) => self.daily_answered(body, question, text, out),
        }
        true
    }

    // ---- how the day was -------------------------------------------------------------------

    /// The day a score is for: until five in the morning, still last night's.
    fn scored_day(&self) -> Option<Date> {
        let now = self.clock.now();
        let late = i64::from(now.hour()) * 3600 < NEW_DAY;
        match late {
            true => now.date().yesterday().ok(),
            false => self.is_evening().then(|| now.date()),
        }
    }

    /// Asked with the debrief, once the day can be judged.
    pub(super) fn score_wanted(&self) -> bool {
        let day = self.scored_day().map(|d| d.to_string());
        day.is_some_and(|d| ok(memory::score(&self.db, &d)).is_none())
    }

    pub(super) fn rate(&mut self, body: &str, score: u8, out: &mut Vec<Out>) {
        let Some(day) = self.scored_day() else {
            let text =
                format!("The day gets its score in the evening. For a task, type done {score}.");
            return self.reply(body, text, out);
        };
        ok(memory::set_score(&self.db, day, score));
        let text = match score {
            ..=3 => format!("{score} of 10. On file. Some days go like that. Get some rest."),
            4..=7 => format!("{score} of 10. On file."),
            _ => format!("{score} of 10. On file. I'll take some of the credit."),
        };
        self.reply(body, text, out);
    }

    /// "How the days went: Mon 7, Tue 5." for the last seven that have a score.
    pub(super) fn scores(&self) -> Option<String> {
        let today = self.clock.now().date();
        let days = (0..7).rev().filter_map(|ago: i64| {
            let day = today.checked_sub(ago.days()).ok()?;
            let score = ok(memory::score(&self.db, &day.to_string()))?;
            Some(format!("{} {score}", day.strftime("%a")))
        });
        let days: Vec<String> = days.collect();
        (!days.is_empty()).then(|| format!("How the days went: {}.", days.join(", ")))
    }

    /// Ask something in his own words, or a model's if they come in time.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ask_line(
        &mut self,
        body: &str,
        about: About,
        event: Event,
        vars: &[(&str, &str)],
        yes: &str,
        no: &str,
        out: &mut Vec<Out>,
    ) {
        let (sass, now) = (self.sass(), self.now());
        let line = self.persona.line(event, sass, vars, false, now);
        let text = line.unwrap_or_else(|| format!("{}?", vars.first().map_or("", |v| v.1)));
        let ask = self.ask(body, about, text, yes, no);
        self.deliver(super::voice::Moment::of(event, vars, ""), ask, out);
    }

    /// Yes to the question of the day: open the box for the answer.
    pub(super) fn open_box(&mut self, body: &str, request_id: &str, hint: &str) -> Out {
        Out {
            to: body.to_string(),
            command: BrainCommand::Prompt {
                request_id: request_id.to_string(),
                hint: hint.into(),
            },
        }
    }
}

/// "1. open the file", one line each.
fn in_order(steps: &[String]) -> String {
    let lines = steps.iter().enumerate();
    let lines: Vec<String> = lines
        .map(|(i, s)| format!("{}. {}", i + 1, clip(s, 80)))
        .collect();
    lines.join("\n")
}
