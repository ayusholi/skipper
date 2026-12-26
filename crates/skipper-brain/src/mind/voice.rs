//! What he says when a model finds the words: which moments it's used for, what it is told,
//! and what is done with the answer. Everything sent off the laptop is put together in
//! [`Mind::briefing`]. His own fixed line stands by for whenever no good answer comes.

use std::collections::VecDeque;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;
use skipper_protocol::{BrainCommand, Mood};
use tracing::{info, warn};

use super::work::{counted, hours, shown, when};
use super::{DAY, Delivery, Mind, Out, clip, late, ok, plain, sentence};
use crate::memory::{self, Kind};
use crate::persona::event::Event;
use crate::persona::relationship;
use crate::tasks::{self, Task};

/// Who he is. The same for every request.
const CHARACTER: &str = include_str!("../../assets/character.md");
/// A line is waited for this long, an answer this long, a diary entry this long.
const LINE_WAIT: i64 = 5;
const CHAT_WAIT: i64 = 20;
const DIARY_WAIT: i64 = 60;
/// Longest line and answer, in characters.
const LINE_MAX: usize = 220;
const CHAT_MAX: usize = 600;
/// Longest thing said to him that is passed on.
const HEARD_MAX: usize = 1000;
const RECALLED: usize = 8;
/// Most steps taken from an answer, fewest worth offering, and the longest one.
const STEPS_MAX: usize = 5;
const STEPS_MIN: usize = 2;
const STEP_MAX: usize = 80;
/// What was said lately, for him to follow the thread and not repeat himself.
const LATELY: usize = 10;
/// Things he may keep from one answer.
const KEEP_MAX: usize = 2;
/// After this many failures in a row he leaves the model alone for a while.
const FAILURES: u8 = 3;
const PAUSE: i64 = 10 * 60;
const CALLS: &str = "llm_calls";

/// What a model is to be asked.
#[derive(Debug)]
pub struct Request {
    pub id: u64,
    pub system: &'static str,
    pub prompt: String,
    pub patience: Duration,
}

enum What {
    /// `must` has to be in it; `more` is added after it, and is never sent.
    Line {
        must: Vec<String>,
        more: String,
    },
    Chat,
    /// Small steps for this task.
    Steps(Task),
    Diary(Date),
}

struct Pending {
    id: u64,
    what: What,
    /// What is said if nothing better comes. For the diary, its entry.
    fallback: Out,
    since: Timestamp,
    patience: i64,
    /// Taken when it is asked.
    prompt: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    pending: VecDeque<Pending>,
    asked: u64,
    lately: VecDeque<String>,
    /// The latest line that came late, for the control panel, and a number for it.
    pub(super) said: (u64, String),
    failures: u8,
    paused_until: Option<Timestamp>,
    diary_checked: Option<Timestamp>,
}

/// A moment worth words of its own.
pub(super) struct Moment {
    /// What has happened and what the line is for.
    pub(super) what: String,
    pub(super) must: Vec<String>,
    pub(super) more: String,
}

impl Moment {
    /// None: this one keeps to his fixed lines, which are instant and exact.
    pub(super) fn of(event: Event, vars: &[(&str, &str)], more: &str) -> Option<Moment> {
        let var = |name| {
            let found = vars.iter().find(|(n, _)| *n == name);
            found.map_or("", |(_, value)| *value)
        };
        let (task, minutes, app) = (var("task"), var("minutes"), var("app"));
        let what = match event {
            Event::GreetingMorning
            | Event::GreetingAfternoon
            | Event::GreetingEvening
            | Event::GreetingNight => {
                "You have just started up and this is your first word to them. Greet them.".into()
            }
            Event::WelcomeBack => format!(
                "They are back at the keys after a real break. They left off on: {task}. Point them back to it."
            ),
            Event::BreakNudge => format!(
                "They have gone {minutes} minutes without a break. Get them to take one now."
            ),
            Event::TaskDone => format!(
                "They have just finished: {task}. React to it. What comes next is listed after your line, so don't name it."
            ),
            Event::FocusOver => format!(
                "Their focus session on {task} is over. Ask whether it is done. Two buttons follow: Done and Not yet."
            ),
            Event::Drift => format!(
                "They are in a focus session but have been in {app} for {minutes} minutes. Ask whether it is part of the job. Two buttons follow: It is and Back to it."
            ),
            Event::Debrief => "It is the end of the working day. Open the debrief. The figures are listed after your line, so give none.".into(),
            _ => return None,
        };
        let must = [task, minutes, app].into_iter().filter(|m| !m.is_empty());
        Some(Moment {
            what,
            must: must.map(String::from).collect(),
            more: more.to_string(),
        })
    }

    /// The first word of the day. `facts` and the question about the plan come after it.
    pub(super) fn morning(facts: String) -> Moment {
        Moment {
            what: "They have just sat down and this is your first word to them today. Greet them. The day's figures and a question about the plan are listed after your line, so give no figures and ask nothing.".into(),
            must: Vec::new(),
            more: facts,
        }
    }
}

impl Mind {
    // ---- asking -----------------------------------------------------------------

    /// Say `fallback`, or words found for the moment if they come in time.
    pub(super) fn deliver(
        &mut self,
        moment: Option<Moment>,
        mut fallback: Out,
        out: &mut Vec<Out>,
    ) {
        let Some(moment) = moment.filter(|m| self.settings.llm && !self.private(&m.must)) else {
            return out.push(fallback);
        };
        let now = self.now();
        if self.voice.paused_until.is_some_and(|until| now < until) {
            return out.push(fallback);
        }
        if !self.allowed() {
            // Said once: the count then stands above the limit.
            if self.calls_today() == self.settings.llm_calls {
                self.count_call();
                let note = "That is my limit of fresh lines for today. Stock lines until midnight.";
                let text = text_of(&fallback.command);
                set_text(&mut fallback.command, format!("{text}\n{note}"));
            }
            return out.push(fallback);
        }
        let must = match moment.must.as_slice() {
            [] => String::new(),
            must => format!(
                " Make it plain that you mean \"{}\", in a natural sentence: for the task \"Call the bank\", say \"the bank is called\" or \"is the bank called?\", never the title as it stands.",
                must.join("\" and \"")
            ),
        };
        let prompt = format!(
            "{}\n\nThe moment: {}\n\nWrite the one line you say now, at most {} characters.{must} \
             Bring up something you remember only if it truly fits. Reply with the line and nothing else.",
            self.briefing(&moment.what, false),
            moment.what,
            LINE_MAX - 40,
        );
        let what = What::Line {
            must: moment.must,
            more: moment.more,
        };
        self.ask_model(what, fallback, LINE_WAIT, prompt);
    }

    /// Anything typed that isn't a command.
    pub(super) fn chat(&mut self, body: &str, text: &str, late_by: u64, out: &mut Vec<Out>) {
        if late_by > super::ORDER_STALE {
            return out.push(late(body));
        }
        if !self.allowed() {
            let text = format!(
                "I have talked my {} times today. Commands still work, and I'm all ears again at midnight.",
                self.settings.llm_calls
            );
            return self.reply(body, text, out);
        }
        let text = clip(text.trim(), HEARD_MAX);
        let prompt = format!(
            "{}\n\nThey have just said to you:\n<<<\n{text}\n>>>\n\n\
             Answer them in one to three short sentences. Don't begin with \"Noted\".\n\
             Then, only if they told you something about themselves or a project that will still \
             matter next week, add a line for it, at most {KEEP_MAX}, in exactly this form:\n\
             KEEP you: Writes best in the mornings\n\
             KEEP project: The report goes to Priya\n\
             If it corrects memory number 12, write: KEEP project instead of 12: The report goes to Sam\n\
             Most of the time there is nothing to keep. Never keep passwords or other secrets.",
            self.briefing(&text, true),
        );
        self.recently(format!("They said: {}", clip(&text, LINE_MAX)));
        let sorry = "I have no answer to that right now. Commands still work: try tasks or list.";
        self.ask_model(
            What::Chat,
            plain(body, sorry.into(), Mood::Idle),
            CHAT_WAIT,
            prompt,
        );
    }

    /// Ask for steps for `task`. False: that isn't open to him, and the user has to name them.
    pub(super) fn ask_for_split(&mut self, body: &str, task: &Task) -> bool {
        let paused = self.voice.paused_until;
        if !self.settings.llm
            || self.private(std::slice::from_ref(&task.text))
            || !self.allowed()
            || paused.is_some_and(|until| self.now() < until)
        {
            return false;
        }
        let prompt = format!(
            "{}\n\nThey have asked you to split one of their tasks into steps: {}\n\n\
             Write three to five small steps, in order. The first must be small enough to start \
             this minute. Begin each with a verb, use at most 60 characters, and don't invent \
             names, dates or details. Write them in exactly this form and nothing else:\n\
             STEP: Open last month's report\n\
             STEP: List what has changed since",
            self.briefing(&task.text, false),
            clip(&task.text, HEARD_MAX),
        );
        let waiting = plain(body, String::new(), Mood::Idle);
        self.ask_model(What::Steps(task.clone()), waiting, CHAT_WAIT, prompt);
        true
    }

    fn ask_model(&mut self, what: What, fallback: Out, patience: i64, prompt: String) {
        self.count_call();
        self.voice.asked += 1;
        let pending = Pending {
            id: self.voice.asked,
            what,
            fallback,
            since: self.now(),
            patience,
            prompt: Some(prompt),
        };
        // Someone is waiting for an answer; the rest can stand behind it.
        match pending.what {
            What::Chat | What::Steps(_) => self.voice.pending.push_front(pending),
            _ => self.voice.pending.push_back(pending),
        }
    }

    /// The next thing to ask a model, if there is any.
    pub fn next_request(&mut self) -> Option<Request> {
        let next = self.voice.pending.iter_mut().find(|p| p.prompt.is_some())?;
        Some(Request {
            id: next.id,
            system: CHARACTER,
            prompt: next.prompt.take()?,
            patience: Duration::from_secs(next.patience as u64),
        })
    }

    #[cfg(test)]
    pub(super) fn voice_prompt_for_test(&self) -> String {
        let mut pending = self.voice.pending.iter();
        pending.find_map(|p| p.prompt.clone()).unwrap_or_default()
    }

    fn calls_today(&self) -> u32 {
        let today = self.clock.now().date().to_string();
        ok(relationship::meta(&self.db, CALLS))
            .and_then(|v| v.strip_prefix(&today)?.trim().parse().ok())
            .unwrap_or(0)
    }

    fn allowed(&self) -> bool {
        self.calls_today() < self.settings.llm_calls
    }

    fn count_call(&mut self) {
        let count = format!("{} {}", self.clock.now().date(), self.calls_today() + 1);
        ok(relationship::set_meta(&self.db, CALLS, &count));
    }

    /// Today's calls and the limit. None: switched off.
    pub(super) fn calls(&self) -> Option<(u32, u32)> {
        let limit = self.settings.llm_calls;
        self.settings
            .llm
            .then(|| (self.calls_today().min(limit), limit))
    }

    fn recently(&mut self, line: String) {
        if self.voice.lately.len() >= LATELY {
            self.voice.lately.pop_front();
        }
        self.voice.lately.push_back(line);
    }

    /// He is working out an answer for `body`.
    pub(super) fn pondering(&self, body: &str) -> bool {
        let mut pending = self.voice.pending.iter();
        pending.any(|p| matches!(p.what, What::Chat | What::Steps(_)) && p.fallback.to == body)
    }

    // ---- what is sent -------------------------------------------------------------

    /// Do any of these words come from mail?
    pub(super) fn private(&self, words: &[String]) -> bool {
        let mail = ok(tasks::from_mail(&self.db));
        let same = |word: &String, mail: &String| {
            let task = mail.to_lowercase();
            let word = word.trim_end_matches('.').to_lowercase();
            // As shown, a long one is cut short.
            !word.is_empty() && (task == word || task.starts_with(&word))
        };
        words.iter().any(|w| mail.iter().any(|m| same(w, m)))
    }

    /// Everything he may tell a model about the user and himself. Never mail or tasks found
    /// in it, reminders, window titles, or the names of repositories.
    fn briefing(&mut self, about: &str, dated: bool) -> String {
        let now = self.clock.now();
        let today = now.date();
        let moment = now.timestamp();
        // Told the date, he works it into every line.
        let clock = if dated {
            "%A %-d %B %Y, %H:%M"
        } else {
            "%H:%M"
        };
        let mut facts = vec![format!("It is {}.", now.strftime(clock))];

        let m = self.persona.mood(moment);
        facts.push(format!(
            "You feel {}. Of 100: energy {:.0}, irritation {:.0}, pride {:.0}, concern {:.0}.",
            self.persona.feeling(moment),
            m.energy * 100.0,
            m.irritation * 100.0,
            m.pride * 100.0,
            m.concern * 100.0,
        ));
        facts.push(
            match self.sass() {
                0 => "Sass is at 0 of 3: be plain and polite, no jokes.",
                1 => "Sass is at 1 of 3: dry, but gentle.",
                2 => "Sass is at 2 of 3: dry and sharp.",
                _ => "Sass is at 3 of 3: full commander.",
            }
            .into(),
        );

        let private = ok(tasks::from_mail(&self.db));
        let (hidden, open): (Vec<_>, Vec<_>) = self
            .open_tasks()
            .into_iter()
            .partition(|t| private.contains(&t.text));
        let listed: Vec<String> = open
            .iter()
            .take(super::LIST_SHOWN)
            .map(|t| format!("{}{}", shown(t), when(t, today)))
            .collect();
        facts.push(match (listed.is_empty(), hidden.len()) {
            (true, 0) => "They have no open tasks.".into(),
            (true, n) => format!("Open tasks: {n}, whose names you were not given."),
            (false, 0) => format!("Open tasks, main one first: {}.", listed.join("; ")),
            (false, n) => format!(
                "Open tasks, main one first: {}. And {n} more whose names you were not given.",
                listed.join("; ")
            ),
        });
        facts.extend(self.crate_facts());
        if let Some(score) = ok(memory::score(&self.db, &today.to_string())) {
            facts.push(format!("They have given today {score} of 10."));
        }
        if self.work.focusing
            && let Some(session) = self.session()
        {
            let left = (session.ends - moment.as_second()).max(0) / 60;
            facts.push(format!(
                "They are in a focus session with {left} minutes left."
            ));
        }
        let from = self.start_of_day().as_second();
        facts.extend(self.screen_time(from, from + DAY));

        let known = ok(memory::recall(&self.db, about, RECALLED, moment));
        if !known.is_empty() {
            facts.push("\nWhat you remember, by number:".into());
            facts.extend(
                known
                    .iter()
                    .map(|m| format!("{}. ({}) {}", m.id, m.kind.key(), m.text)),
            );
        }
        let views = ok(memory::views(&self.db));
        if !views.is_empty() {
            facts.push("\nViews you have come to hold, by number:".into());
            facts.extend(views.iter().map(|v| format!("{}. {}", v.id, v.text)));
        }
        if let Some((day, entry)) = ok(memory::diary(&self.db, 1)).first() {
            facts.push(format!("\nYour last diary entry, {day}: {entry}"));
            if let Some(score) = ok(memory::score(&self.db, day)) {
                facts.push(format!("They gave that day {score} of 10."));
            }
        }
        if !self.voice.lately.is_empty() {
            facts.push("\nSaid lately, oldest first:".into());
            facts.extend(self.voice.lately.iter().cloned());
        }
        facts.join("\n")
    }

    fn screen_time(&self, from: i64, to: i64) -> Option<String> {
        let used = self.used(from, to);
        (used.seconds >= 60).then(|| {
            let top = used.apps.iter().take(super::work::APPS_SHOWN);
            let apps: Vec<String> = top.map(|(app, s)| format!("{app} {}", hours(*s))).collect();
            format!(
                "At the screen: {} ({}).",
                hours(used.seconds),
                apps.join(", ")
            )
        })
    }

    // ---- what comes back --------------------------------------------------------------

    /// A model's answer, or why there is none.
    pub fn answered_by_model(&mut self, id: u64, answer: Result<String, String>) -> Vec<Out> {
        let mut out = Vec::new();
        // Too late, and his own line has been said.
        let Some(at) = self.voice.pending.iter().position(|p| p.id == id) else {
            return out;
        };
        let Some(pending) = self.voice.pending.remove(at) else {
            return out;
        };
        let text = match answer {
            Ok(text) => {
                self.voice.failures = 0;
                Some(text)
            }
            Err(e) => {
                warn!("model: {e}");
                self.voice.failures += 1;
                if self.voice.failures >= FAILURES {
                    info!("model: leaving it for {} minutes", PAUSE / 60);
                    self.voice.failures = 0;
                    self.voice.paused_until =
                        Timestamp::from_second(self.now().as_second() + PAUSE).ok();
                }
                None
            }
        };
        self.settle_words(pending, text, &mut out);
        self.faces(&mut out);
        out
    }

    /// Give up on what has taken too long.
    pub(super) fn voice_tick(&mut self, out: &mut Vec<Out>) {
        let now = self.now().as_second();
        while let Some(at) = self
            .voice
            .pending
            .iter()
            .position(|p| now - p.since.as_second() > p.patience)
        {
            if let Some(pending) = self.voice.pending.remove(at) {
                self.settle_words(pending, None, out);
            }
        }
        self.diary_tick();
    }

    fn settle_words(&mut self, pending: Pending, answer: Option<String>, out: &mut Vec<Out>) {
        let Pending {
            what, mut fallback, ..
        } = pending;
        let (said, kept) = answer.as_deref().map(read_answer).unwrap_or_default();
        match what {
            What::Line { must, more } => match fit(&said, LINE_MAX, &must) {
                Some(line) => {
                    self.recently(format!("You said: {line}"));
                    set_text(&mut fallback.command, format!("{line}{more}"));
                }
                None if answer.is_some() => info!("model: that line wouldn't do"),
                None => {}
            },
            What::Chat => {
                if let Some(text) = fit(&said, CHAT_MAX, &[]) {
                    self.recently(format!("You said: {}", clip(&text, LINE_MAX)));
                    let mut text = text;
                    for note in self.keep_facts(kept, &[Kind::You, Kind::Project]) {
                        text.push_str(&format!("\n{note}"));
                    }
                    set_text(&mut fallback.command, text);
                    if let BrainCommand::Say { mood, .. } = &mut fallback.command {
                        *mood = self.persona.face(self.clock.now().timestamp());
                    }
                }
            }
            What::Steps(task) => {
                let steps = answer.as_deref().map(read_steps).unwrap_or_default();
                let body = fallback.to.clone();
                if steps.len() >= STEPS_MIN {
                    fallback = self.offer_steps(&body, task, steps);
                } else {
                    let text = self.steps_wanted(&body, task);
                    set_text(&mut fallback.command, text);
                }
            }
            What::Diary(day) => {
                let entry = fit(&said, CHAT_MAX, &[]);
                if entry.is_some() {
                    self.keep_facts(kept, &[Kind::View]);
                }
                let entry = entry.unwrap_or_else(|| text_of(&fallback.command));
                return ok(memory::write_diary(&self.db, day, &entry));
            }
        }
        self.voice.said = (self.voice.said.0 + 1, text_of(&fallback.command));
        out.push(fallback);
    }

    /// Keep what an answer asked to have kept, and say so: nothing is kept in silence.
    fn keep_facts(&mut self, kept: Vec<Keep>, allowed: &[Kind]) -> Vec<String> {
        let now = self.now();
        let mut notes = Vec::new();
        for k in kept
            .into_iter()
            .filter(|k| allowed.contains(&k.kind))
            .take(KEEP_MAX)
        {
            let old = k
                .instead_of
                .and_then(|id| ok(memory::get(&self.db, id)))
                .filter(|old| allowed.contains(&old.kind));
            let Some(new) = ok(memory::add(&self.db, k.kind, &k.text, now)) else {
                continue;
            };
            let mut note = format!("Noted: {}", full_stop(&new.text));
            if let Some(old) = old {
                ok(memory::remove(&self.db, old.id));
                note.push_str(&format!(" It was: {}", full_stop(&old.text)));
            }
            notes.push(note);
        }
        notes
    }

    // ---- the diary ----------------------------------------------------------------------

    /// Yesterday's entry if it was missed, and today's once it's evening.
    fn diary_tick(&mut self) {
        let now = self.clock.now();
        let lately = |at: Timestamp| now.timestamp().as_second() - at.as_second() < 60;
        let writing = |p: &Pending| matches!(p.what, What::Diary(_));
        if self.voice.diary_checked.is_some_and(lately) || self.voice.pending.iter().any(writing) {
            return;
        }
        self.voice.diary_checked = Some(now.timestamp());
        let today = now.date();
        let from = self.start_of_day().as_second();
        let evening = self.is_evening().then_some((today, from));
        let days = [today.yesterday().ok().map(|d| (d, from - DAY)), evening];
        for (day, from) in days.into_iter().flatten() {
            if !ok(memory::has_diary(&self.db, day).map(Some)).unwrap_or(true) {
                self.write_diary(day, from);
            }
        }
    }

    fn write_diary(&mut self, day: Date, from: i64) {
        let (done, focused) = self.day_in_numbers(from);
        let screen = self.screen_time(from, from + DAY);
        // A day with nothing in it gets no entry.
        if done.is_empty() && focused == 0 && screen.is_none() {
            return;
        }
        let numbers = sentence(&counted(done.len(), focused));
        let screen = screen.map(|s| format!(" {s}")).unwrap_or_default();
        let fallback = plain("", format!("{numbers}{screen}"), Mood::Idle);
        if !self.settings.llm || !self.allowed() {
            return ok(memory::write_diary(
                &self.db,
                day,
                &text_of(&fallback.command),
            ));
        }
        let private = ok(tasks::from_mail(&self.db));
        let named: Vec<String> = done
            .iter()
            .filter(|t| !private.contains(&t.text))
            .map(shown)
            .collect();
        let named = match named.as_slice() {
            [] => String::new(),
            named => format!(" Among them: {}.", named.join("; ")),
        };
        let prompt = format!(
            "{}\n\nYou are writing your own diary, for {}. That day: {numbers}{named}{screen}\n\n\
             Write the entry: two to four short sentences, as yourself, true to those facts.\n\
             Then, only if the day gave you reason, add one view you have come to hold about work, \
             days or habits, never a judgement of the person, in exactly this form:\n\
             KEEP view: Mondays are not to be trusted\n\
             To change view number 7 instead: KEEP view instead of 7: Mondays can be reasoned with",
            self.briefing("", true),
            day.strftime("%A %-d %B"),
        );
        self.ask_model(What::Diary(day), fallback, DIARY_WAIT, prompt);
    }

    // ---- remember, forget, recall ----------------------------------------------------------

    pub(super) fn remember_this(&mut self, body: &str, fact: &str, out: &mut Vec<Out>) {
        let now = self.now();
        let text = match memory::add(&self.db, Kind::You, fact, now) {
            Ok(Some(kept)) => format!("Noted: {}", full_stop(&kept.text)),
            Ok(None) => "I have that already.".into(),
            Err(e) => {
                warn!("database: {e}");
                return self.say(body, Event::Error, &[], Delivery::default(), out);
            }
        };
        self.reply(body, text, out);
    }

    pub(super) fn recall_this(&mut self, body: &str, about: Option<String>, out: &mut Vec<Out>) {
        let mut known = match &about {
            Some(about) => ok(memory::find(&self.db, about, RECALLED)),
            None => ok(memory::all(&self.db)),
        };
        let more = known.len().saturating_sub(RECALLED);
        known.truncate(RECALLED);
        let list: Vec<String> = known.iter().map(|m| format!("- {}", m.text)).collect();
        let mut text = match (list.is_empty(), about) {
            (true, Some(about)) => format!("I have nothing on {}.", clip(about.trim(), 60)),
            (true, None) => "Nothing yet. Type remember, then a fact.".into(),
            (false, _) => format!("On file:\n{}", list.join("\n")),
        };
        if more > 0 {
            text.push_str(&format!("\nAnd {more} more, on the panel."));
        }
        self.reply(body, text, out);
    }
}

/// A line that asks for something to be remembered.
#[derive(Debug, PartialEq)]
struct Keep {
    kind: Kind,
    instead_of: Option<i64>,
    text: String,
}

/// "KEEP project instead of 12: the report goes to Sam"
fn read_keep(line: &str) -> Option<Keep> {
    let (head, text) = line.trim().strip_prefix("KEEP ")?.split_once(':')?;
    let words: Vec<&str> = head.split_whitespace().collect();
    let (kind, instead_of) = match words.as_slice() {
        [kind] => (kind, None),
        [kind, "instead", "of", n] => (kind, Some(n.trim_start_matches('#').parse().ok()?)),
        _ => return None,
    };
    Some(Keep {
        kind: Kind::from_key(&kind.to_lowercase())?,
        instead_of,
        text: text.trim().to_string(),
    })
}

/// What was said, and what is to be kept. A garbled KEEP line is dropped, never said.
fn read_answer(answer: &str) -> (String, Vec<Keep>) {
    let (kept, said): (Vec<&str>, Vec<&str>) = answer
        .lines()
        .partition(|l| l.trim_start().starts_with("KEEP"));
    let kept = kept.into_iter().filter_map(read_keep).collect();
    (said.join(" "), kept)
}

/// The steps in an answer. Anything else in it is dropped.
fn read_steps(answer: &str) -> Vec<String> {
    let steps = answer
        .lines()
        .filter_map(|l| fit(l.trim().strip_prefix("STEP:")?, STEP_MAX, &[]));
    let steps = steps.map(|s| s.trim_end_matches('.').to_string());
    steps.filter(|s| !s.is_empty()).take(STEPS_MAX).collect()
}

/// The text as he'd say it, or None if it won't do.
fn fit(text: &str, max: usize, must: &[String]) -> Option<String> {
    let mut plain = String::new();
    for c in text.chars() {
        match c {
            '\u{2018}' | '\u{2019}' => plain.push('\''),
            '\u{201c}' | '\u{201d}' => plain.push('"'),
            '\u{2026}' => plain.push_str("..."),
            '\u{2013}' | '\u{2014}' => plain.push_str(", "),
            '*' | '`' => {}
            // Emoji and other pictures.
            '\u{2190}'..='\u{2bff}' | '\u{fe0f}' | '\u{1f000}'.. => return None,
            c => plain.push(c),
        }
    }
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut plain = plain.replace(" ,", ",");
    if plain.len() > 2 && plain.starts_with('"') && plain.ends_with('"') {
        plain = plain[1..plain.len() - 1].trim().to_string();
    }
    let lower = plain.to_lowercase();
    let whole = must.iter().all(|m| names(&lower, &m.to_lowercase()));
    let short = plain.chars().count() <= max;
    (!plain.is_empty() && short && whole).then_some(plain)
}

/// Does `line` make clear it's about `what`? Numbers have to be exact; of a task, one
/// telling word will do. Both are lowercase.
fn names(line: &str, what: &str) -> bool {
    let mut words = what
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4)
        .peekable();
    if what.starts_with(|c: char| c.is_ascii_digit()) || words.peek().is_none() {
        return line.contains(what);
    }
    words.any(|w| line.contains(w))
}

fn full_stop(text: &str) -> String {
    let end = if text.ends_with(['.', '!', '?']) {
        ""
    } else {
        "."
    };
    format!("{text}{end}")
}

pub(super) fn text_of(command: &BrainCommand) -> String {
    match command {
        BrainCommand::Say { text, .. } | BrainCommand::AskConfirm { text, .. } => text.clone(),
        BrainCommand::Perform { line, .. } => line.clone().unwrap_or_default(),
        _ => String::new(),
    }
}

fn set_text(command: &mut BrainCommand, new: String) {
    match command {
        BrainCommand::Say { text, .. } | BrainCommand::AskConfirm { text, .. } => *text = new,
        BrainCommand::Perform { line, .. } => *line = Some(new),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_split_into_what_is_said_and_what_is_kept() {
        let (said, kept) = read_answer(
            "Understood.\nPriya it is.\nKEEP project: the report goes to Priya\n\
             KEEP you instead of 12: they write at night\nKEEP nonsense\nKEEP secret: x",
        );
        assert_eq!(said, "Understood. Priya it is.");
        let keep = |kind, instead_of, text: &str| Keep {
            kind,
            instead_of,
            text: text.into(),
        };
        let want = [
            keep(Kind::Project, None, "the report goes to Priya"),
            keep(Kind::You, Some(12), "they write at night"),
        ];
        assert_eq!(kept, want);
    }

    #[test]
    fn a_line_names_its_task_loosely_and_its_numbers_exactly() {
        assert!(names("the dentist is booked.", "book the dentist"));
        assert!(!names("that one is off the board.", "book the dentist"));
        assert!(names("72 minutes. up.", "72") && !names("70 minutes. up.", "72"));
        assert!(names("gym done.", "gym") && !names("done.", "gym"));
    }

    #[test]
    fn only_a_line_that_will_do_is_said() {
        let must = ["Report".to_string()];
        let fit = |text: &str| fit(text, 40, &must);
        assert_eq!(
            fit("“The report\u{2019}s done.”").unwrap(),
            "The report's done."
        );
        assert_eq!(
            fit("The report \u{2014} done…").unwrap(),
            "The report, done..."
        );
        assert_eq!(fit("The *report*\nis in.").unwrap(), "The report is in.");
        for bad in [
            "",
            "Well done.",
            "The report is in \u{1f389}",
            &"report ".repeat(9),
        ] {
            assert_eq!(fit(bad), None, "{bad}");
        }
    }
}
