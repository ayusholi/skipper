//! What the control panel shows and changes: his state, the log of deeds, the dials
//! and the one-time code that opens the page. Nothing here touches a socket.

use jiff::{Timestamp, ZonedDateTime};
use rusqlite::params;
use serde::Serialize;
use skipper_protocol::BrainCommand;
use tracing::warn;

use super::voice::Moment;
use super::{DAY, Mind, Out, ok, plain, sentence};
use crate::kept::{self, Kept};
use crate::memory::{self, Kind, Memory};
use crate::persona::relationship::{self, Topic};
use crate::tasks;
use crate::token;
use crate::usage;

/// A code opens the page once, within this many seconds.
const CODE_LASTS: i64 = 60;
const DEEDS_KEPT: i64 = 30 * DAY;
const DEEDS_SHOWN: usize = 60;
/// The same deed for the same reason is logged once in this long.
const SAME_DEED: i64 = 3600;
const APPS_SHOWN: usize = 4;
const MEMORIES_SHOWN: usize = 50;
const DIARY_SHOWN: usize = 60;
/// Why he did what was tried out on the guide page.
pub(super) const TRIED: &str = "You tried it on the panel.";
/// Stands in for a robot when none is connected.
const NOBODY: &str = "panel";

/// How each setting of the talk and activity dials changes him. 1 is how he always was.
const REMARK_ODDS: [f32; 4] = [0.0, 0.0, 0.25, 0.5];
const GAP_SCALE: [f32; 4] = [1.0, 1.0, 0.6, 0.35];

#[derive(Debug, Serialize)]
pub struct View {
    pub connected: bool,
    pub doing: String,
    pub why: String,
    /// An activity is under way.
    pub busy: bool,
    pub quiet: bool,
    pub focus: Option<Focus>,
    pub tasks: Vec<TaskView>,
    pub done: Vec<TaskView>,
    /// False: screen time is switched off.
    pub tracking: bool,
    /// Hours from the first used to the last, as "9:00" and minutes.
    pub hours: Vec<(String, i64)>,
    pub minutes: i64,
    pub apps: Vec<(String, i64)>,
    pub sass: u8,
    pub talk: u8,
    pub activity: u8,
    pub mood: [f32; 4],
    /// Time, what and why, newest first.
    pub log: Vec<(String, String, String)>,
    /// The latest thing he took a moment to say, and a number that changes with it.
    pub said: (u64, String),
    /// A model's calls today and the limit. None: switched off.
    pub calls: Option<(u32, u32)>,
}

#[derive(Debug, Serialize)]
pub struct Focus {
    pub seconds_left: i64,
    pub task: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TaskView {
    pub id: i64,
    pub text: String,
    pub note: String,
}

/// Something to say in passing.
#[derive(Debug, PartialEq)]
pub(super) struct Remark {
    pub(super) fixed: String,
    must: Vec<String>,
}

impl Remark {
    pub(super) fn moment(self) -> Moment {
        let fact = self.fixed;
        Moment {
            what: format!(
                "You are on your rounds, passing by. Mention this, or tie it to something you remember: {fact}"
            ),
            must: self.must,
            more: String::new(),
        }
    }
}

/// The memory page.
#[derive(Debug, Serialize)]
pub struct MemoryView {
    /// Newest first, or the best matches.
    pub facts: Vec<Memory>,
    pub views: Vec<Memory>,
    /// Day, entry, and the score the user gave it.
    pub diary: Vec<(String, String, Option<u8>)>,
    pub kept: Vec<Kept>,
    /// Month and size, latest first.
    pub plants: Vec<(String, u8)>,
    /// The Sunday a week ended on, and its minutes of focus by day.
    pub paintings: Vec<(String, Vec<u32>)>,
}

impl Mind {
    // ---- opening the page -------------------------------------------------------

    /// A new code, replacing any before it.
    pub(super) fn panel_code(&mut self) -> Result<String, String> {
        let code = token::random()?;
        self.panel_code = Some((code.clone(), self.now()));
        Ok(code)
    }

    /// True once, for the latest code, while it's fresh.
    pub fn redeem_panel_code(&mut self, offered: &str) -> bool {
        let now = self.now().as_second();
        self.panel_code
            .take_if(|(code, _)| token::same(code.as_bytes(), offered.as_bytes()))
            .is_some_and(|(_, made)| now - made.as_second() < CODE_LASTS)
    }

    // ---- the dials ----------------------------------------------------------------

    fn dial(&self, name: &str) -> u8 {
        ok(relationship::meta(&self.db, name))
            .and_then(|v| v.parse().ok())
            .unwrap_or(1)
            .min(3)
    }

    /// 0: only what was asked for, reminders and breaks. 2 and 3: remarks as he goes about.
    pub(super) fn talk(&self) -> u8 {
        self.dial("talk")
    }

    /// 0: nothing without a cause.
    pub(super) fn activity(&self) -> u8 {
        self.dial("activity")
    }

    pub(super) fn turn(&mut self, body: &str, name: &str, level: u8, out: &mut Vec<Out>) {
        ok(relationship::set_meta(&self.db, name, &level.to_string()));
        if name == "activity" {
            // Felt now, not after a wait worked out for the old setting.
            for body in self.connected_bodies() {
                if self.device(&body).performing.is_none() {
                    self.schedule_gap(&body);
                }
            }
        }
        let text = match (name, level) {
            ("talk", 0) => "Talk 0. I'll speak when spoken to, and for reminders and breaks.",
            ("talk", 1) => "Talk 1. The usual amount.",
            ("talk", 2) => "Talk 2. I'll pass on the odd fact.",
            ("talk", _) => "Talk 3. You asked for it.",
            (_, 0) => "Activity 0. I'll hold still unless there's a reason.",
            (_, 1) => "Activity 1. A calm patrol.",
            (_, 2) => "Activity 2. More rounds.",
            (_, _) => "Activity 3. Constant patrol.",
        };
        self.reply(body, text, out);
    }

    /// Asked not to raise this, or not to talk unasked at all. Breaks are for his health,
    /// so only muting stops those.
    pub(super) fn muted(&self, topic: Topic) -> bool {
        let hushed =
            self.talk() == 0 && matches!(topic, Topic::Apps | Topic::Greetings | Topic::Questions);
        hushed || ok(relationship::is_muted(&self.db, topic, self.now()))
    }

    pub(super) fn gap_scale(&self) -> f32 {
        GAP_SCALE[usize::from(self.activity())]
    }

    /// Something true to say while he's about, when the talk dial is up.
    pub(super) fn remark(&self) -> Option<Remark> {
        if fastrand::f32() >= REMARK_ODDS[usize::from(self.talk())] {
            return None;
        }
        let task = self.open_tasks().into_iter().next().map(|t| {
            let when = super::work::when(&t, self.clock.now().date());
            let task = super::work::shown(&t);
            Remark {
                fixed: format!("Still open: {task}{when}."),
                must: vec![task],
            }
        });
        let from = self.start_of_day().as_second();
        let minutes = self.used(from, from + DAY).seconds / 60;
        let screen = (self.settings.track_apps && minutes >= 30).then(|| {
            let spent = super::work::hours(minutes * 60);
            Remark {
                fixed: format!("{spent} at the screen so far."),
                must: vec![spent],
            }
        });
        match (task, screen) {
            (Some(task), Some(screen)) => Some(if fastrand::bool() { task } else { screen }),
            (task, screen) => task.or(screen),
        }
    }

    // ---- deeds ----------------------------------------------------------------------

    /// Log what he did and why, unless it's what he last did, again.
    pub(super) fn deed(&mut self, what: &str, why: &str) {
        let now = self.now().as_second();
        let wrote = self.db.execute(
            "INSERT INTO deeds (at, what, why) SELECT ?1, ?2, ?3 WHERE NOT EXISTS (
                SELECT 1 FROM (SELECT at, why FROM deeds WHERE what = ?2
                               ORDER BY at DESC, rowid DESC LIMIT 1)
                WHERE why = ?3 AND at > ?1 - ?4)",
            params![now, what, why, SAME_DEED],
        );
        if let Err(e) = wrote {
            warn!("database: {e}");
        }
    }

    pub(super) fn forget_old_deeds(&self) {
        let before = self.now().as_second() - DEEDS_KEPT;
        ok(self.db.execute("DELETE FROM deeds WHERE at < ?1", [before]));
    }

    /// "14:05", where the user is.
    pub(super) fn clock_time(&self, at: i64) -> String {
        let zone = self.clock.now().time_zone().clone();
        Timestamp::from_second(at)
            .map(|t| ZonedDateTime::new(t, zone).strftime("%H:%M").to_string())
            .unwrap_or_default()
    }

    /// Today's, newest first.
    fn deeds(&self) -> rusqlite::Result<Vec<(String, String, String)>> {
        self.db
            .prepare(
                "SELECT at, what, why FROM deeds WHERE at >= ?1 ORDER BY at DESC, rowid DESC LIMIT ?2",
            )?
            .query_map(
                params![self.start_of_day().as_second(), DEEDS_SHOWN as i64],
                |r| Ok((self.clock_time(r.get(0)?), r.get(1)?, r.get(2)?)),
            )?
            .collect()
    }

    // ---- the page -------------------------------------------------------------------------

    pub fn view(&mut self) -> View {
        let now = self.now();
        let today = self.clock.now().date();
        let body = self.last_used_body();
        let session = self.work.focusing.then(|| self.session()).flatten();
        let in_hand = session.as_ref().and_then(|s| s.task.as_ref()).map(|t| t.id);
        let note = |t: &tasks::Task| {
            let when = super::work::when(t, today);
            let step = self.next_step(t).map(|s| format!(", next: {}", s.text));
            let step = step.unwrap_or_default();
            let hand = if in_hand == Some(t.id) {
                ", in hand"
            } else {
                ""
            };
            let note = format!("{hand}{when}{step}");
            note.trim_start_matches(", ").to_string()
        };
        let show = |t: &tasks::Task, note: String| TaskView {
            id: t.id,
            text: t.text.clone(),
            note,
        };
        let open = self.open_tasks().iter().map(|t| show(t, note(t))).collect();
        let done = ok(tasks::done_since(&self.db, self.start_of_day()));
        let from = self.start_of_day();
        let used = self.used(from.as_second(), from.as_second() + DAY);
        let (doing, why) = self.doing(body.as_deref());
        let mood = self.persona.mood(now);
        View {
            connected: body.is_some(),
            doing,
            why,
            busy: !self.at_work.is_empty()
                || self.pondering(body.as_deref().unwrap_or(NOBODY))
                || body
                    .as_deref()
                    .is_some_and(|b| self.device(b).performing.is_some()),
            quiet: body.as_deref().is_some_and(|b| self.device(b).quiet),
            focus: session.map(|s| Focus {
                seconds_left: (s.ends - now.as_second()).max(0),
                task: s.task.map(|t| t.text),
            }),
            tasks: open,
            done: done.iter().map(|t| show(t, String::new())).collect(),
            tracking: self.settings.track_apps,
            hours: ok(usage::hours(&self.db, from, self.clock.now().time_zone())),
            minutes: used.seconds / 60,
            apps: used
                .apps
                .into_iter()
                .map(|(app, seconds)| (app, seconds / 60))
                .filter(|(_, minutes)| *minutes > 0)
                .take(APPS_SHOWN)
                .collect(),
            sass: self.sass(),
            talk: self.talk(),
            activity: self.activity(),
            mood: [mood.energy, mood.irritation, mood.pride, mood.concern],
            log: ok(self.deeds()),
            said: self.voice.said.clone(),
            calls: self.calls(),
        }
    }

    /// What he's at, and the reason.
    fn doing(&mut self, body: Option<&str>) -> (String, String) {
        let say = |doing: &str, why: &str| (doing.to_string(), why.to_string());
        if self.pondering(body.unwrap_or(NOBODY)) {
            return say("Thinking", "You asked him something.");
        }
        if let Some(job) = self.own_job() {
            let why = sentence(&format!("You asked him to {}", job.title()));
            return say(&format!("Working on job {}", job.id), &why);
        }
        let Some(body) = body else {
            return say("Not on your screen", "The robot isn't running.");
        };
        if let Some(left) = self.time_left() {
            return say("Standing by while you focus", &left);
        }
        if self.device(body).quiet {
            return say("Standing down", "You told him to.");
        }
        if self.device(body).performing.is_some()
            && let Some((what, why)) = self.device(body).cause.clone()
        {
            return (what, why);
        }
        if self.is_quiet(body) {
            let until = format!("Quiet hours run until {}.", self.settings.quiet_hours.end);
            return say("Keeping quiet", &until);
        }
        if self.device(body).away {
            return say("Keeping watch", "You're away from the keys.");
        }
        let feeling = self.persona.feeling(self.now());
        say("On duty", &sentence(&format!("feeling {feeling}")))
    }

    /// Typed on the panel: the same as typed to the robot in use. Returns what he says to it.
    pub fn panel_said(&mut self, text: &str) -> (String, Vec<Out>) {
        let Some(body) = self.last_used_body() else {
            return self.said_to_nobody(text);
        };
        let event = skipper_protocol::BodyEvent::UserText {
            text: text.to_string(),
            age_seconds: 0,
        };
        let out = self.event(&body, event);
        (spoken(&out), out)
    }

    /// With no robot about, tasks and settings still work. What needs one says so.
    fn said_to_nobody(&mut self, text: &str) -> (String, Vec<Out>) {
        let mut out = Vec::new();
        self.typed(NOBODY, text, 0, &mut out);
        let needs_him = out.iter().any(|o| {
            matches!(
                o.command,
                BrainCommand::RunAction { .. }
                    | BrainCommand::AskConfirm { .. }
                    | BrainCommand::SetQuiet { .. }
            )
        });
        // Nothing may be left waiting for a body that will never answer.
        self.disconnected(NOBODY);
        self.devices.remove(NOBODY);
        let reply = if needs_him {
            "The robot has to be running for that.".into()
        } else {
            spoken(&out)
        };
        (reply, Vec::new())
    }

    /// Tried out on the guide page: he does it now, if he's free.
    pub fn panel_perform(&mut self, activity: &str) -> (String, Vec<Out>) {
        let mut out = Vec::new();
        let Some(known) = self.routine.get(activity) else {
            return ("I don't know that one.".into(), out);
        };
        let (doing, place) = (known.doing.clone(), known.place);
        let Some(body) = self.last_used_body() else {
            return ("The robot has to be running for that.".into(), out);
        };
        if self.device(&body).performing.is_some() {
            return ("One thing at a time. Ask again in a moment.".into(), out);
        }
        if self.too_busy_for_activity(&body, self.now()) {
            let first = "a focus session, a question, a reminder or a fullscreen window";
            return (format!("Not now: {first} comes first."), out);
        }
        self.act_out(&body, activity, place, true, &mut out);
        let reply = format!("{doing}. Look at your screen.");
        self.device(&body).cause = Some((doing, TRIED.into()));
        (reply, out)
    }

    /// Ticked on the panel, by its own number, so a list that has moved on can't mislead.
    pub fn panel_done(&mut self, id: i64) -> (String, Vec<Out>) {
        let Some(task) = self.open_tasks().into_iter().find(|t| t.id == id) else {
            return ("That one is no longer open.".into(), Vec::new());
        };
        let body = self.last_used_body();
        let mut out = Vec::new();
        self.completed(body.as_deref().unwrap_or(NOBODY), &task, &mut out);
        if body.is_none() {
            self.devices.remove(NOBODY);
        }
        self.corners(&mut out);
        (spoken(&out), out)
    }

    /// Unticked: the task is open again.
    pub fn panel_reopen(&mut self, id: i64) -> (String, Vec<Out>) {
        ok(tasks::reopen(&self.db, id));
        let mut out = Vec::new();
        self.corners(&mut out);
        ("Back on the list.".into(), out)
    }

    // ---- his memory ------------------------------------------------------------------

    pub fn memory_view(&self, find: &str) -> MemoryView {
        let found = if find.trim().is_empty() {
            memory::all(&self.db)
        } else {
            memory::find(&self.db, find, MEMORIES_SHOWN)
        };
        let (views, facts) = ok(found).into_iter().partition(|m| m.kind == Kind::View);
        MemoryView {
            facts,
            views,
            diary: ok(memory::diary(&self.db, DIARY_SHOWN))
                .into_iter()
                .map(|(day, text)| {
                    let score = ok(memory::score(&self.db, &day));
                    (day, text, score)
                })
                .collect(),
            kept: ok(kept::all(&self.db)),
            plants: self.plants(),
            paintings: self.paintings(),
        }
    }

    pub fn panel_remember(&mut self, text: &str) -> (String, Vec<Out>) {
        let kept = ok(memory::add(&self.db, Kind::You, text, self.now()));
        let reply = if kept.is_some() {
            "On file."
        } else {
            "I have that already."
        };
        (reply.into(), Vec::new())
    }

    pub fn panel_edit(&mut self, id: i64, text: &str) -> (String, Vec<Out>) {
        let reply = if ok(memory::edit(&self.db, id, text)) {
            "Corrected."
        } else {
            "That one couldn't be changed."
        };
        (reply.into(), Vec::new())
    }

    pub fn panel_forget(&mut self, id: i64) -> (String, Vec<Out>) {
        ok(memory::remove(&self.db, id));
        ("Forgotten.".into(), Vec::new())
    }

    pub fn panel_forget_day(&mut self, day: &str) -> (String, Vec<Out>) {
        ok(memory::remove_diary(&self.db, day));
        ("That page is gone.".into(), Vec::new())
    }

    /// "panel": have the body open the page, with a code in the address. `at` is the part of
    /// it to show, as "#job-3".
    pub(super) fn open_panel(&mut self, body: &str, at: &str, out: &mut Vec<Out>) {
        let code = match self.panel_code() {
            Ok(code) => code,
            Err(e) => {
                warn!("no code for the panel: {e}");
                return out.push(plain(
                    body,
                    "The panel won't open. See the brain's log.".into(),
                    skipper_protocol::Mood::Idle,
                ));
            }
        };
        let url = format!(
            "http://{}/panel?code={code}{at}",
            self.settings.panel_address()
        );
        self.run(
            body,
            false,
            "the control panel".into(),
            url_action(url),
            out,
        );
    }
}

pub(super) fn url_action(url: String) -> skipper_protocol::Action {
    skipper_protocol::Action::OpenUrl { url }
}

/// Every line he'd say, for the page to show too.
fn spoken(out: &[Out]) -> String {
    let lines = out.iter().filter_map(|o| match &o.command {
        BrainCommand::Say { text, .. } => Some(text.clone()),
        BrainCommand::AskConfirm { text, .. } => Some(format!("{text}\nAnswer him on the screen.")),
        _ => None,
    });
    lines.collect::<Vec<_>>().join("\n")
}
