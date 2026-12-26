//! Where events meet the behaviour engine. Events come in from the bodies and
//! commands go out; nothing here touches a socket or a screen.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use jiff::{Timestamp, ZonedDateTime};
use rusqlite::Connection;
use skipper_protocol::command::{self, Command, EXAMPLES, short_duration};
use skipper_protocol::{
    Action, BodyEvent, BrainCommand, Hand, MORE_WINDOWS, Mood, Outcome, Place, ReflexKind,
    SoundName, TimeOfDay, Work,
};
use tracing::{debug, info, warn};

use crate::breaks::Breaks;
use crate::clock::Clock;
use crate::config::{Config, QuietHours};
use crate::found;
use crate::gmail::{Check, Mail};
use crate::jobs::{Job, Kind};
use crate::mail;
use crate::persona::appraisal::Appraisal;
use crate::persona::event::Event;
use crate::persona::mood::Levels;
use crate::persona::relationship::{self, NudgeKind, Topic};
use crate::persona::routine::{Routine, Situation, UserState};
use crate::persona::{self, Behaviour, Context, Decision, Persona, Risk, Stimulus};
use crate::reminders;
use crate::usage;
use voice::Moment;

mod corner;
mod crew;
mod day;
mod jobs;
mod panel;
mod voice;
mod work;

pub use crew::CrewView;
pub use jobs::JobsView;
use panel::url_action;
pub use panel::{MemoryView, View};
pub use voice::Request;

/// How long after a break nudge counts as having ignored it.
const IGNORED_AFTER: i64 = 15 * 60;
/// Idle this long and there's nobody to ask.
const AWAY: Duration = Duration::from_secs(60);
/// Once asked about, an app isn't brought up again for this long.
const ASK_AGAIN: i64 = 60 * 60;
/// The same non-event is logged once in this long.
const SAME_AGAIN: i64 = 10 * 60;
/// Log lines kept in memory.
const RECENT: usize = 200;
/// Idle this long is a real break.
const REAL_BREAK: Duration = Duration::from_secs(5 * 60);
/// Hands off the keys this long is a good moment for a break nudge...
const NATURAL_PAUSE: Duration = Duration::from_secs(10);
/// ...and it is waited for this many minutes.
const BREAK_PATIENCE: u64 = 10;
/// Each nudge ignored or taken moves the next by this many minutes, up to the longest.
const BREAK_STEP: u32 = 10;
const BREAK_LONGEST: u32 = 90;
const BREAK_EXTRA: &str = "break_extra";
/// An unanswered question is forgotten after this.
const ASK_LASTS: i64 = 10 * 60;
/// Wait this long after connecting, and after holding back, before an activity.
const ACTIVITY_WAIT: i64 = 30;
/// An activity whose end never gets reported is given up on after this.
const ACTIVITY_LASTS: i64 = 120;
/// The activity that shows what is waiting, and how far ahead it looks for a reminder.
const NOTICE_BOARD: &str = "notice_board";
const NOTICE_AHEAD: i64 = 24 * 60 * 60;
/// No input for this long is idle; for this long, away (from the routine's view).
const USER_IDLE: i64 = 120;
const USER_AWAY: i64 = 900;
/// Later than this and a reminder counts as missed.
const OVERDUE: i64 = 60;
const SAVE_EVERY: i64 = 3 * 60;
const DAY: i64 = 24 * 3600;
const MUTE_DAYS: u32 = 7;
const LIST_SHOWN: usize = 8;
const REMINDER_ID: &str = "reminder-";
/// A repo untouched for longer isn't what they're working on.
const FRESH_REPO_MINUTES: u64 = 12 * 60;
/// Commit subjects are cut to this many characters.
const COMMIT_SHOWN: usize = 60;
const SIGN_IN_EXPIRED: &str = "Gmail sign-in expired. Run skipper-brain gmail connect.";

/// What a body should do.
#[derive(Debug)]
pub struct Out {
    pub to: String,
    pub command: BrainCommand,
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub sass_level: u8,
    pub break_after_minutes: u32,
    pub app_idle_minutes: u32,
    pub app_min_memory_mb: u32,
    pub ask_for_plan: bool,
    pub track_apps: bool,
    pub debrief_at: TimeOfDay,
    pub quiet_hours: QuietHours,
    /// Where the brain listens, for the control panel's address.
    pub listen: SocketAddr,
    /// A model finds his words, at most this many times a day.
    pub llm: bool,
    pub llm_calls: u32,
    /// He takes on jobs.
    pub jobs: bool,
    pub at_once: u32,
    pub dollars_per_job: f64,
    pub dollars_per_day: f64,
}

impl Settings {
    // shortcut: a panel on this machine only, until the brain moves to a server.
    fn panel_address(&self) -> SocketAddr {
        let mut at = self.listen;
        if at.ip().is_unspecified() {
            at.set_ip(Ipv4Addr::LOCALHOST.into());
        }
        at
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings::from(&Config::default())
    }
}

impl From<&Config> for Settings {
    fn from(c: &Config) -> Settings {
        Settings {
            sass_level: c.sass_level.min(3),
            break_after_minutes: c.break_after_minutes,
            app_idle_minutes: c.app_idle_minutes,
            app_min_memory_mb: c.app_min_memory_mb,
            ask_for_plan: c.ask_for_plan,
            track_apps: c.track_apps,
            debrief_at: c.debrief_at,
            quiet_hours: c.quiet_hours,
            listen: c.listen,
            llm: c.llm.enabled,
            llm_calls: c.llm.calls_per_day,
            jobs: c.jobs.enabled,
            at_once: c.jobs.at_once.max(1),
            dollars_per_job: c.jobs.dollars_per_job,
            dollars_per_day: c.jobs.dollars_per_day,
        }
    }
}

/// What we know about one body.
struct Device {
    connected: bool,
    /// Stand down.
    quiet: bool,
    fullscreen: bool,
    /// Nobody at the keys.
    away: bool,
    breaks: Breaks,
    /// A break nudge waiting to be taken up or ignored.
    nudged_at: Option<Timestamp>,
    /// This stretch has already counted as a late one.
    late_noted: bool,
    last_active: Timestamp,
    /// The face it was last told to wear.
    face: Option<Mood>,
    /// What it was last told stands in his corner.
    corner: Option<BrainCommand>,
    /// Which of the crew it was last told stand beside that.
    crew: Option<Vec<Hand>>,
    /// When the next activity is due.
    next_activity: Option<Timestamp>,
    /// The activity it was sent, and when.
    performing: Option<(String, Timestamp)>,
    /// What that is called, and why he chose it. None: it was logged when it was sent.
    cause: Option<(String, String)>,
    /// What is to be performed next instead of a pick.
    follow_up: Option<String>,
    /// They took the break he suggested: something to celebrate once they are back.
    rested: bool,
    /// The latest idle reading, and when it arrived.
    idle_reading: Option<(i64, Timestamp)>,
}

/// A question about closing a window.
struct Ask {
    body: String,
    window_id: u32,
    app: String,
    approved: bool,
    asked: Timestamp,
}

/// An app window that has sat unused.
struct Idle {
    window_id: u32,
    wm_class: String,
    minutes: u64,
    memory_mb: u64,
    windows: u32,
}

/// An app the user asked for, waiting to hear how it went.
struct Order {
    body: String,
    close: bool,
    app: String,
    asked: Timestamp,
}

/// Text that waited longer than this for the brain no longer opens or closes things.
const ORDER_STALE: u64 = 60;

/// Unseen mail, and the nudges about it so far.
struct MailWatch {
    since: Timestamp,
    sent: u8,
    last: Timestamp,
}

impl MailWatch {
    fn new(since: Timestamp) -> MailWatch {
        MailWatch {
            since,
            sent: 0,
            last: since,
        }
    }
}

/// Mail unseen this long gets the first nudge; the second comes this long after it.
const FIRST_NUDGE: i64 = 2 * 60;
const SECOND_NUDGE: i64 = 10 * 60;
/// Last at the keys within this long counts as working.
const WORKING: i64 = 60;

/// How a line is to be delivered.
#[derive(Default)]
struct Delivery {
    sticky: bool,
    plain: bool,
    id: Option<String>,
    mood: Option<Mood>,
    /// Appended after the line.
    more: String,
}

pub struct Mind {
    db: Connection,
    clock: Arc<dyn Clock>,
    settings: Settings,
    persona: Persona,
    routine: Routine,
    devices: HashMap<String, Device>,
    asks: HashMap<String, Ask>,
    orders: HashMap<String, Order>,
    /// Reminders on show, and where.
    shown: HashMap<i64, String>,
    questions: u64,
    /// The expired sign-in is still waiting for someone to hear it.
    sign_in_expired: bool,
    /// Unseen mail being watched for a nudge. Not kept across restarts.
    mail_watch: Option<MailWatch>,
    /// The plan and focus sessions.
    work: work::State,
    /// Words being waited for.
    voice: voice::State,
    /// Opens the control panel, once.
    panel_code: Option<(String, Timestamp)>,
    /// The jobs he and the crew are on.
    at_work: Vec<Job>,
    /// Those of the crew who are just back, how it went, and until when they stay.
    back: Vec<(String, Mood, Timestamp)>,
    /// The folder repositories come from.
    repos: PathBuf,
    saved: Timestamp,
    /// When each body's app was last asked about.
    offered: HashMap<(String, String), Timestamp>,
    /// What was last logged about each thing, to keep the log readable.
    logged: HashMap<String, (String, Timestamp)>,
    recent: VecDeque<String>,
}

/// A database error is logged and otherwise ignored: he carries on.
fn ok<T: Default>(result: rusqlite::Result<T>) -> T {
    result.unwrap_or_else(|e| {
        warn!("database: {e}");
        T::default()
    })
}

impl Mind {
    pub fn new(
        db: Connection,
        clock: Arc<dyn Clock>,
        settings: Settings,
        seed: u64,
    ) -> Result<Mind, String> {
        let mut persona = Persona::new(persona::Config::builtin(), seed);
        persona.load(&db).map_err(|e| format!("mood: {e}"))?;
        let saved = clock.now().timestamp();
        let mut routine = Routine::builtin(seed);
        Self::reload_history(&db, &mut routine);
        let mut mind = Mind {
            db,
            clock,
            settings,
            persona,
            routine,
            devices: HashMap::new(),
            asks: HashMap::new(),
            orders: HashMap::new(),
            shown: HashMap::new(),
            questions: 0,
            sign_in_expired: false,
            mail_watch: None,
            work: work::State::default(),
            voice: voice::State::default(),
            panel_code: None,
            at_work: Vec::new(),
            back: Vec::new(),
            repos: PathBuf::new(),
            saved,
            offered: HashMap::new(),
            logged: HashMap::new(),
            recent: VecDeque::new(),
        };
        mind.resume_focus();
        ok(crate::jobs::cut_off(&mind.db, saved));
        Ok(mind)
    }

    /// Tells the routine what he did lately, so cooldowns survive a restart.
    fn reload_history(db: &Connection, routine: &mut Routine) {
        let rows = db
            .prepare("SELECT at, activity FROM activity_log ORDER BY at DESC, rowid DESC LIMIT 50")
            .and_then(|mut q| {
                q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()
            });
        match rows {
            Ok(rows) => {
                let mut skipped = 0;
                for (at, id) in rows.into_iter().rev() {
                    match Timestamp::from_second(at) {
                        Ok(at) => routine.remember(&id, at),
                        Err(_) => skipped += 1,
                    }
                }
                if skipped > 0 {
                    warn!("activity history: skipped {skipped} rows with a bad time");
                }
            }
            Err(e) => warn!("activity history: {e}"),
        }
    }

    /// Swap the routine, then reload the activity history into it from the database.
    #[cfg(test)]
    fn with_routine(mut self, routine: Routine) -> Mind {
        self.routine = routine;
        Self::reload_history(&self.db, &mut self.routine);
        self
    }

    pub fn mood(&self) -> Levels {
        self.persona.mood(self.now())
    }

    pub fn trust(&self) -> f32 {
        relationship::trust(&self.db).unwrap_or(0.5)
    }

    /// (accepted, dismissed)
    pub fn tally(&self, kind: NudgeKind) -> (u32, u32) {
        ok(relationship::tally(&self.db, kind))
    }

    pub fn sass(&self) -> u8 {
        ok(relationship::meta(&self.db, "sass"))
            .and_then(|v| v.parse().ok())
            .unwrap_or(self.settings.sass_level)
            .min(3)
    }

    /// The latest decision and outcome lines, oldest first.
    pub fn recent_log(&self) -> impl Iterator<Item = &str> {
        self.recent.iter().map(String::as_str)
    }

    pub fn import_reminders(&mut self, path: &Path) -> Result<usize, String> {
        reminders::import(&mut self.db, path)
    }

    pub fn save(&mut self) {
        let now = self.now();
        if let Err(e) = self.persona.save(&self.db, now) {
            warn!("couldn't save the mood: {e}");
        }
        self.forget_old_deeds();
        self.saved = now;
    }

    fn now(&self) -> Timestamp {
        self.clock.now().timestamp()
    }

    fn device(&mut self, body: &str) -> &mut Device {
        let now = self.now();
        self.devices
            .entry(body.to_string())
            .or_insert_with(|| Device {
                connected: false,
                quiet: false,
                fullscreen: false,
                away: false,
                breaks: Breaks::default(),
                nudged_at: None,
                late_noted: false,
                last_active: now,
                face: None,
                corner: None,
                crew: None,
                next_activity: None,
                performing: None,
                cause: None,
                follow_up: None,
                rested: false,
                idle_reading: None,
            })
    }

    pub fn connected(&mut self, body: &str) -> Vec<Out> {
        let now = self.now();
        let device = self.device(body);
        device.connected = true;
        device.last_active = now;
        device.face = None;
        device.corner = None;
        device.crew = None;
        device.performing = None;
        device.follow_up = None;
        self.work.talked = Some(now);
        let device = self.device(body);
        device.next_activity = Some(now + Duration::from_secs(ACTIVITY_WAIT as u64));
        let mut out = Vec::new();
        self.faces(&mut out);
        out.extend(self.focus_state(body));
        if !self.work.focusing && !ok(mail::all(&self.db)).is_empty() {
            out.push(envelope(body, true, false));
            if self.mail_watch.is_none() {
                self.mail_watch = Some(MailWatch::new(now));
            }
        }
        if std::mem::take(&mut self.sign_in_expired) {
            out.push(self.sign_in_notice(body));
        }
        self.corners(&mut out);
        self.crews(&mut out);
        out
    }

    pub fn disconnected(&mut self, body: &str) {
        let device = self.device(body);
        device.connected = false;
        device.performing = None;
        device.next_activity = None;
        device.follow_up = None;
        self.asks.retain(|_, a| a.body != body);
        self.orders.retain(|_, o| o.body != body);
        self.work.disconnected(body);
        // Whatever was on its screen wasn't acknowledged.
        self.shown.retain(|_, on| on != body);
    }

    pub fn event(&mut self, body: &str, event: BodyEvent) -> Vec<Out> {
        let now = self.now();
        let mut out = Vec::new();
        if matches!(
            event,
            BodyEvent::UserText { .. } | BodyEvent::RobotClicked | BodyEvent::BubbleClicked { .. }
        ) {
            self.device(body).last_active = now;
        }
        if matches!(
            event,
            BodyEvent::UserText { .. }
                | BodyEvent::RobotClicked
                | BodyEvent::BubbleClicked { .. }
                | BodyEvent::ConfirmAnswer { .. }
                | BodyEvent::Awake { .. }
                | BodyEvent::Back { .. }
        ) {
            self.work.talked = Some(now);
        }
        match event {
            BodyEvent::UserText { text, age_seconds } => {
                self.typed(body, &text, age_seconds, &mut out)
            }
            BodyEvent::RobotClicked if self.work.focusing => {
                if let Some(left) = self.time_left() {
                    out.push(plain(body, left, Mood::Idle));
                }
            }
            BodyEvent::RobotClicked => {
                // Waiting mail is what the click is for.
                if !self.tell_mail(body, &mut out)
                    && self.react(body, Stimulus::Poked, "poked", "poked") == Behaviour::Quip
                {
                    self.say(body, Event::Click, &[], Delivery::default(), &mut out);
                }
            }
            BodyEvent::Awake { work } => self.wake(body, &work, &mut out),
            // How long they've been at it is the robot's view; breaks are
            // judged here, from the readings themselves.
            BodyEvent::UserActive { idle_seconds, .. } => {
                self.idle(body, Duration::from_secs(idle_seconds), &mut out)
            }
            BodyEvent::Back { work } => {
                if std::mem::take(&mut self.device(body).rested) {
                    self.soon(body, "celebrate_work");
                }
                self.came_back(body, &work, &mut out)
            }
            BodyEvent::UserIdle { seconds } => {
                self.idle(body, Duration::from_secs(seconds), &mut out)
            }
            BodyEvent::AppIdle {
                window_id,
                wm_class,
                idle_minutes,
                memory_mb,
                windows,
                ..
            } => {
                let idle = Idle {
                    window_id,
                    wm_class,
                    minutes: idle_minutes,
                    memory_mb,
                    windows,
                };
                self.app_idle(body, idle, &mut out)
            }
            BodyEvent::ConfirmAnswer { request_id, yes } => {
                if !self.work_answered(body, &request_id, yes, &mut out) {
                    self.answered(body, &request_id, yes, &mut out)
                }
            }
            BodyEvent::ActionResult {
                request_id,
                ok,
                detail,
            } => match self.orders.remove(&request_id) {
                Some(order) if order.body == body => {
                    self.reported(order, ok, detail.as_deref(), &mut out)
                }
                _ => self.acted(body, &request_id, ok, detail.as_deref(), &mut out),
            },
            BodyEvent::BubbleClicked { id } => self.acknowledged(body, id.as_deref()),
            BodyEvent::QuietChanged { quiet } => self.device(body).quiet = quiet,
            BodyEvent::FullscreenChanged { fullscreen } => {
                self.device(body).fullscreen = fullscreen
            }
            BodyEvent::ActivityEnded { activity, outcome } => {
                self.activity_ended(body, &activity, outcome)
            }
            BodyEvent::Reflex { kind } => self.reflex(body, kind),
            BodyEvent::Usage { spans, front } => {
                if self.settings.track_apps {
                    ok(usage::record(&self.db, &spans));
                    self.watch_apps(body, &spans, front, &mut out);
                }
            }
            BodyEvent::Hello { .. } | BodyEvent::AppClosed { .. } => {}
        }
        self.faces(&mut out);
        self.corners(&mut out);
        self.crews(&mut out);
        out
    }

    /// Whatever the passing of time brings. Called about once a second.
    pub fn tick(&mut self) -> Vec<Out> {
        let now = self.now();
        let mut out = Vec::new();
        self.ring(&mut out);
        self.work_tick(&mut out);
        self.nudge_mail(&mut out);
        self.voice_tick(&mut out);
        self.activities(&mut out);
        self.asks
            .retain(|_, a| now.as_second() - a.asked.as_second() < ASK_LASTS);
        self.orders
            .retain(|_, o| now.as_second() - o.asked.as_second() < ASK_LASTS);
        if now.as_second() - self.saved.as_second() >= SAVE_EVERY {
            self.save();
        }
        self.faces(&mut out);
        self.crews(&mut out);
        // The rest shows with the next reading from the body, seconds from now.
        if self.work.show_corner {
            self.corners(&mut out);
        }
        out
    }

    // ---- reflexes -------------------------------------------------------------

    /// Something the body did by itself, on the spot.
    fn reflex(&mut self, body: &str, kind: ReflexKind) {
        let now = self.now();
        match kind {
            ReflexKind::Dragged => self.persona.dragged(now),
            ReflexKind::WavedHello => self.persona.appraise(Appraisal::Welcomed, now),
            ReflexKind::Dropped => {
                // A rough drop makes him huff, through the usual filters.
                if self.persona.huffing(now) {
                    self.soon(body, "confused");
                }
            }
            other => debug!("{body}: reflex {other:?}"),
        }
    }

    // ---- the routine ----------------------------------------------------------

    /// How the routine sees things for this body right now.
    fn situation(&mut self, body: &str) -> Situation {
        let now = self.now();
        let quiet = self.is_quiet(body);
        let hour = self.clock.now().hour();
        let device = self.device(body);
        let since_active = now.as_second() - device.last_active.as_second();
        let idle = match device.idle_reading {
            Some((seconds, at)) => (seconds + (now.as_second() - at.as_second())).min(since_active),
            None => since_active,
        }
        .max(0);
        let user = if idle >= USER_AWAY {
            UserState::Away
        } else if idle >= USER_IDLE {
            UserState::Idle
        } else {
            UserState::Active
        };
        Situation {
            user,
            quiet,
            hour,
            mood: self.persona.mood(now),
            sass: self.sass(),
        }
    }

    /// Something that matters more than an activity is going on.
    fn too_busy_for_activity(&mut self, body: &str, now: Timestamp) -> bool {
        // No unanswered security mail is tracked here; reminders, open
        // questions and fullscreen stand in for "something serious".
        let reminder_due = ok(reminders::all(&self.db)).iter().any(|r| r.due <= now)
            || self.shown.values().any(|on| on == body);
        reminder_due
            || self.work.focusing
            || self.work.asking(body)
            || self.asks.values().any(|a| a.body == body)
            || self.device(body).fullscreen
    }

    /// `activity` answers what just happened, unless he is in the middle of another.
    fn soon(&mut self, body: &str, activity: &str) {
        if self.device(body).performing.is_none() {
            self.device(body).follow_up = Some(activity.into());
            let wait = self.routine.brief();
            self.schedule(body, wait);
        }
    }

    /// What he has to say while at `activity`, if it has words of its own.
    fn words_for(&mut self, activity: &str) -> Option<String> {
        if activity == NOTICE_BOARD {
            return self.next_reminder();
        }
        let name = self.routine.get(activity)?.line.clone()?;
        let Some(event) = Event::from_key(&name) else {
            warn!("activity `{activity}` names unknown line `{name}`");
            return None;
        };
        let (sass, now) = (self.sass(), self.now());
        self.persona.line(event, sass, &[], false, now)
    }

    /// The first reminder of the next day or so, for his notice board.
    fn next_reminder(&self) -> Option<String> {
        let local = self.clock.now();
        let now = local.timestamp();
        let next = ok(reminders::all(&self.db))
            .into_iter()
            .filter(|r| (0..NOTICE_AHEAD).contains(&(r.due.as_second() - now.as_second())))
            .min_by_key(|r| r.due)?;
        let when = reminders::describe(next.due, &local);
        Some(format!("Next reminder, {when}: {}", next.text))
    }

    fn schedule(&mut self, body: &str, after: Duration) {
        let at = self.now() + after;
        self.device(body).next_activity = Some(at);
    }

    fn schedule_gap(&mut self, body: &str) {
        let situation = self.situation(body);
        let gap = self.routine.gap(&situation);
        self.schedule(body, gap.mul_f32(self.gap_scale()));
    }

    /// Send a connected body its next activity, when one is due.
    fn activities(&mut self, out: &mut Vec<Out>) {
        let now = self.now();
        let mut bodies: Vec<String> = self
            .devices
            .iter()
            .filter(|(_, d)| d.connected)
            .map(|(name, _)| name.clone())
            .collect();
        bodies.sort();
        for body in bodies {
            let device = self.device(&body);
            if let Some((id, at)) = &device.performing {
                if now.as_second() - at.as_second() < ACTIVITY_LASTS {
                    continue;
                }
                warn!("no word on `{id}` after {ACTIVITY_LASTS} s; moving on");
                device.performing = None;
                device.follow_up = None;
                self.schedule_gap(&body);
                continue;
            }
            if device.next_activity.is_none_or(|due| due > now) {
                continue;
            }
            if self.too_busy_for_activity(&body, now) {
                self.schedule(&body, Duration::from_secs(ACTIVITY_WAIT as u64));
                continue;
            }
            let situation = self.situation(&body);
            let follow = self.device(&body).follow_up.take();
            let followed = follow.is_some();
            let still = self.activity() == 0;
            let chosen = match follow {
                None if still => None,
                Some(id) => self
                    .routine
                    .get(&id)
                    .filter(|a| self.routine.fits(a, &situation)),
                None => self.routine.pick(&situation, now),
            };
            let Some(chosen) = chosen else {
                self.schedule_gap(&body);
                continue;
            };
            let (activity, place) = (chosen.id.clone(), chosen.place);
            let why = if followed {
                "It followed from what had just happened."
            } else {
                Routine::reason(chosen, &situation.mood)
            };
            let cause = (chosen.doing.clone(), why.to_string());
            let line = self.words_for(&activity);
            // The board says there is a reminder when it comes with words.
            let free = line.is_none() && !situation.quiet && activity != NOTICE_BOARD;
            let remark = self.remark().filter(|_| free);
            let line = line.or_else(|| remark.as_ref().map(|r| r.fixed.clone()));
            let fixed = Out {
                to: body.clone(),
                command: BrainCommand::Perform {
                    activity: activity.clone(),
                    place,
                    line,
                    asked: false,
                },
            };
            self.deliver(remark.map(panel::Remark::moment), fixed, out);
            self.note(format!("perform {activity}"));
            let device = self.device(&body);
            device.performing = Some((activity, now));
            device.cause = Some(cause);
            device.next_activity = None;
        }
    }

    fn activity_ended(&mut self, body: &str, activity: &str, outcome: Outcome) {
        let now = self.now();
        let word = match outcome {
            Outcome::Done => "done",
            Outcome::Interrupted => "interrupted",
            Outcome::Skipped => "skipped",
            Outcome::Failed => "failed",
        };
        ok(self.db.execute(
            "INSERT INTO activity_log (at, activity, outcome) VALUES (?1, ?2, ?3)",
            rusqlite::params![now.as_second(), activity, word],
        ));
        self.routine.remember(activity, now);
        self.note(format!("activity {activity}: {word}"));
        let device = self.device(body);
        if device
            .performing
            .as_ref()
            .is_none_or(|(id, _)| id != activity)
        {
            return;
        }
        device.performing = None;
        let cause = device.cause.take();
        // They are watching for it, so say when it doesn't come.
        if outcome == Outcome::Skipped && cause.as_ref().is_some_and(|c| c.1 == panel::TRIED) {
            let sorry = "I couldn't just then. Something else was going on.";
            self.voice.said = (self.voice.said.0 + 1, sorry.into());
        }
        if outcome == Outcome::Done {
            if let Some((what, why)) = cause {
                self.deed(&what, &why);
            }
            let change = self.routine.get(activity).map(|a| a.after.levels());
            if let Some(change) = change {
                self.persona.shift_mood(change, now);
            }
        }
        let follow = if outcome == Outcome::Done {
            self.routine.follow_up(activity)
        } else {
            None
        };
        match follow {
            Some(id) => {
                self.device(body).follow_up = Some(id);
                let wait = self.routine.quick();
                self.schedule(body, wait);
            }
            None => self.schedule_gap(body),
        }
    }

    // ---- mail -----------------------------------------------------------------

    /// Where Gmail has been read up to, and which mail is still waiting.
    pub fn mail_state(&self) -> (Option<String>, HashSet<String>) {
        let waiting = ok(mail::all(&self.db)).into_iter().map(|m| m.id);
        (ok(mail::cursor(&self.db)), waiting.collect())
    }

    /// Take in what a look at Gmail found: one chime however much is new.
    pub fn mail_checked(&mut self, check: Check) -> Vec<Out> {
        let (added, removed) = match self.keep(&check) {
            Ok(changed) => changed,
            // Nothing was saved, so the same stretch will be read again.
            Err(e) => {
                warn!("database: {e}");
                return Vec::new();
            }
        };
        let waiting = !ok(mail::all(&self.db)).is_empty();
        if added > 0 {
            self.mail_watch = Some(MailWatch::new(self.now()));
        }
        if !waiting {
            self.mail_watch = None;
        }
        let mut out = Vec::new();
        if added == 0 && (removed == 0 || waiting) {
            return out;
        }
        if added > 0 {
            info!("mail: {added} new");
        }
        if self.work.focusing && waiting {
            // Kept for the end of the session.
            return out;
        }
        for body in self.connected_bodies() {
            let chime = added > 0 && !self.is_quiet(&body) && !self.device(&body).fullscreen;
            out.push(envelope(&body, waiting, chime));
        }
        out
    }

    /// The rows and the cursor, together or not at all. How many were new and gone.
    fn keep(&self, check: &Check) -> rusqlite::Result<(usize, usize)> {
        let change = self.db.unchecked_transaction()?;
        let (mut added, mut removed) = (0, 0);
        for id in &check.gone {
            removed += usize::from(mail::remove(&change, id)?);
        }
        for new in &check.arrived {
            if mail::add(&change, new)? {
                added += 1;
                if let Some(task) = found::in_mail(&new.sender, &new.subject) {
                    found::add(&change, found::MAIL, &new.id, &task, self.now())?;
                }
            }
        }
        mail::set_cursor(&change, &check.cursor)?;
        change.commit()?;
        Ok((added, removed))
    }

    /// Mail unseen while someone is working: go and tap them, twice at most.
    fn nudge_mail(&mut self, out: &mut Vec<Out>) {
        let now = self.now().as_second();
        let Some(watch) = &self.mail_watch else {
            return;
        };
        let due = match watch.sent {
            0 => now - watch.since.as_second() >= FIRST_NUDGE,
            1 => now - watch.last.as_second() >= SECOND_NUDGE,
            _ => false,
        };
        if !due {
            return;
        }
        let label = format!("mail_nudge({})", watch.sent + 1);
        let Some(body) = self.last_used_body() else {
            return self.held(&label, "mail_nudge", "no body connected");
        };
        let why = if self.work.focusing {
            Some("a focus session is on")
        } else {
            self.unfit(&body)
        };
        if let Some(why) = why {
            return self.held(&label, "mail_nudge", why);
        }
        let waiting = ok(mail::all(&self.db));
        let Some(newest) = waiting.first() else {
            self.mail_watch = None;
            return;
        };
        let mail = announcement(newest, waiting.len() - 1);
        let sass = self.sass();
        let at = self.now();
        let Some(text) = self
            .persona
            .line(Event::MailNudge, sass, &[("mail", &mail)], false, at)
        else {
            return warn!("no line for mail_nudge");
        };
        if let Some(watch) = self.mail_watch.as_mut() {
            watch.sent += 1;
            watch.last = at;
        }
        self.decided(&label, "mail_nudge", "-", "nudge", "mail unseen", true);
        self.deed(
            "Came to tell you about mail",
            "It had gone unseen while you worked.",
        );
        out.push(Out {
            to: body,
            command: BrainCommand::Nudge { text },
        });
    }

    pub fn mail_signin_expired(&mut self) -> Vec<Out> {
        let Some(body) = self.last_used_body() else {
            self.sign_in_expired = true;
            return Vec::new();
        };
        vec![self.sign_in_notice(&body)]
    }

    /// Silent: it can come up in the night, or before a body has said it is
    /// standing down or fullscreen.
    fn sign_in_notice(&mut self, body: &str) -> Out {
        self.plain_sticky(body, SIGN_IN_EXPIRED.into())
    }

    /// Say who the waiting mail is from, and forget it. False if there is none.
    fn tell_mail(&mut self, body: &str, out: &mut Vec<Out>) -> bool {
        let waiting = ok(mail::all(&self.db));
        let Some(newest) = waiting.first() else {
            return false;
        };
        let text = announcement(newest, waiting.len() - 1);
        out.push(self.plain_sticky(body, text));
        ok(mail::empty(&self.db));
        self.mail_watch = None;
        self.deed("Read out your waiting mail", "You clicked him.");
        for body in self.connected_bodies() {
            out.push(envelope(&body, false, false));
        }
        true
    }

    /// A line that stays until clicked, in his own words rather than the bank's.
    fn plain_sticky(&mut self, body: &str, text: String) -> Out {
        let mood = self.persona.face(self.now());
        Out {
            to: body.to_string(),
            command: BrainCommand::Say {
                text,
                mood,
                sticky: true,
                sound: None,
                id: None,
            },
        }
    }

    fn connected_bodies(&self) -> Vec<String> {
        let connected = self.devices.iter().filter(|(_, d)| d.connected);
        connected.map(|(name, _)| name.clone()).collect()
    }

    fn last_used_body(&self) -> Option<String> {
        self.devices
            .iter()
            .filter(|(_, d)| d.connected)
            .max_by_key(|(_, d)| d.last_active)
            .map(|(name, _)| name.clone())
    }

    // ---- deciding and saying --------------------------------------------------

    fn is_quiet(&mut self, body: &str) -> bool {
        let local = self.clock.now();
        let time = TimeOfDay {
            hour: local.hour() as u8,
            minute: local.minute() as u8,
        };
        self.settings.quiet_hours.contains(time) || self.device(body).quiet
    }

    /// Ask the behaviour engine, and log what it said. `label` describes the
    /// event; `key` says which thing it is about.
    fn react(&mut self, body: &str, stimulus: Stimulus, label: &str, key: &str) -> Behaviour {
        let now = self.now();
        let topic = match stimulus {
            Stimulus::WorkedTooLong => Some(Topic::Breaks),
            Stimulus::AppIdle => Some(Topic::Apps),
            Stimulus::Wake => Some(Topic::Greetings),
            Stimulus::Poked => Some(Topic::Chatter),
            _ => None,
        };
        let context = Context {
            quiet: self.is_quiet(body),
            muted: topic.is_some_and(|t| self.muted(t)),
            sass: self.sass(),
            trust: self.trust(),
        };
        let Decision {
            winner,
            ranked,
            why,
        } = self.persona.deliberate(stimulus, context, now);
        let top: Vec<String> = ranked
            .iter()
            .take(3)
            .map(|(b, score)| format!("{} {score:.2}", b.name()))
            .collect();
        let acts = matches!(
            winner,
            Behaviour::Quip | Behaviour::Nudge | Behaviour::OfferAction
        );
        self.decided(label, key, &top.join(", "), winner.name(), &why, acts);
        winner
    }

    /// Something stopped it before there was anything to weigh up.
    fn held(&mut self, label: &str, key: &str, why: &str) {
        self.decided(label, key, "-", "held", why, false);
        let what = match key {
            "break" => "Held back a break nudge",
            "mail_nudge" => "Held back news of mail",
            _ => return,
        };
        let why = match why {
            "no body connected" => return,
            "quiet" => "It was quiet time.".into(),
            why => sentence(why),
        };
        self.deed(what, &why);
    }

    /// One line per decision. Doing nothing for the same reason, over and over,
    /// is only worth saying now and then.
    fn decided(&mut self, label: &str, key: &str, top: &str, winner: &str, why: &str, acts: bool) {
        let now = self.now();
        // Without the numbers, so a countdown doesn't count as news.
        let gist: String = format!("{winner} {why}")
            .chars()
            .filter(|c| !c.is_ascii_digit())
            .collect();
        let repeat = self.logged.get(key).is_some_and(|(last, at)| {
            *last == gist && now.as_second() - at.as_second() < SAME_AGAIN
        });
        if repeat && !acts {
            return;
        }
        self.logged.insert(key.to_string(), (gist, now));
        let m = self.persona.mood(now);
        let line = format!(
            "decision event={label} top=\"{top}\" winner={winner} why=\"{why}\" \
             mood=\"energy {:.2}, irritation {:.2}, pride {:.2}, concern {:.2}\" sass={} trust={:.2}",
            m.energy,
            m.irritation,
            m.pride,
            m.concern,
            self.sass(),
            self.trust()
        );
        self.note(line);
    }

    /// What came of something he did.
    fn outcome(&mut self, label: &str, result: &str) {
        let m = self.persona.mood(self.now());
        let line = format!(
            "outcome event={label} result={result} irritation={:.2} pride={:.2} concern={:.2} trust={:.2}",
            m.irritation,
            m.pride,
            m.concern,
            self.trust()
        );
        self.note(line);
    }

    fn note(&mut self, line: String) {
        info!("{line}");
        if self.recent.len() >= RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back(line);
    }

    fn say(
        &mut self,
        body: &str,
        event: Event,
        vars: &[(&str, &str)],
        how: Delivery,
        out: &mut Vec<Out>,
    ) {
        let now = self.now();
        let sass = self.sass();
        let Some(line) = self.persona.line(event, sass, vars, how.plain, now) else {
            return warn!("no line for {}", event.key());
        };
        let mood = how.mood.unwrap_or_else(|| self.persona.face(now));
        let fixed = Out {
            to: body.to_string(),
            command: BrainCommand::Say {
                text: format!("{line}{}", how.more),
                mood,
                sticky: how.sticky,
                sound: Some(sound_for(event)),
                id: how.id,
            },
        };
        let moment = Moment::of(event, vars, &how.more).filter(|_| !how.plain);
        self.deliver(moment, fixed, out);
    }

    /// Tell any body whose face is out of date.
    fn faces(&mut self, out: &mut Vec<Out>) {
        let usual = self.persona.face(self.now());
        let bodies: Vec<String> = self.devices.keys().cloned().collect();
        for body in bodies {
            let face = if self.pondering(&body) || self.own_job().is_some() {
                Mood::Thinking
            } else {
                usual
            };
            let device = self.device(&body);
            if device.connected && device.face != Some(face) {
                device.face = Some(face);
                out.push(Out {
                    to: body,
                    command: BrainCommand::SetMood { mood: face },
                });
            }
        }
    }

    // ---- things that happen ---------------------------------------------------

    /// The robot has just started: a greeting for the time of day, and a word
    /// about what they're working on when that's known.
    fn wake(&mut self, body: &str, work: &Work, out: &mut Vec<Out>) {
        if self.brief_due(body) {
            return self.ask_plan(body, out);
        }
        let (greeting, time) = match self.clock.now().hour() {
            5..12 => (Event::GreetingMorning, "morning"),
            12..17 => (Event::GreetingAfternoon, "afternoon"),
            17..22 => (Event::GreetingEvening, "evening"),
            _ => (Event::GreetingNight, "night"),
        };
        let label = format!("wake({time})");
        if self.react(body, Stimulus::Wake, &label, "wake") != Behaviour::Quip {
            return;
        }
        let more = self
            .work_line(work)
            .map(|l| format!(" {l}"))
            .unwrap_or_default();
        let how = Delivery {
            more,
            ..Delivery::default()
        };
        self.deed("Said hello", "He had just started.");
        self.say(body, greeting, &[], how, out);
    }

    /// A line about the repo touched lately, else the app in front.
    fn work_line(&mut self, work: &Work) -> Option<String> {
        let now = self.now();
        let sass = self.sass();
        if let Some(repo) = work
            .repo
            .as_ref()
            .filter(|r| r.minutes_ago <= FRESH_REPO_MINUTES && !r.name.trim().is_empty())
        {
            let last = repo
                .last_commit
                .as_deref()
                .map(|c| clip(c.trim(), COMMIT_SHOWN));
            let mut vars = vec![("repo", repo.name.trim())];
            if let Some(branch) = repo.branch.as_deref().filter(|b| !b.trim().is_empty()) {
                vars.push(("branch", branch.trim()));
            }
            if let Some(last) = last.as_deref().filter(|c| !c.is_empty()) {
                vars.push(("last", last));
            }
            return self.persona.line(Event::WorkRepo, sass, &vars, false, now);
        }
        let app = work
            .app
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())?;
        self.persona
            .line(Event::WorkApp, sass, &[("app", app)], false, now)
    }

    fn idle(&mut self, body: &str, idle: Duration, out: &mut Vec<Out>) {
        let now = self.now();
        let hour = self.clock.now().hour();
        let seconds = u64::try_from(now.as_second()).unwrap_or(0);
        let wall = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        let device = self.device(body);
        device.idle_reading = Some((i64::try_from(idle.as_secs()).unwrap_or(i64::MAX), now));
        device.away = idle >= AWAY;
        if !device.away {
            device.last_active = now;
        }
        let rested = idle >= REAL_BREAK;
        if rested {
            device.late_noted = false;
        }
        // What came of the last nudge?
        let outcome = device.nudged_at.and_then(|at| {
            let waited = now.as_second() - at.as_second();
            (rested || waited >= IGNORED_AFTER).then_some(rested)
        });
        if outcome.is_some() {
            device.nudged_at = None;
        }
        if let Some(taken) = outcome {
            self.persona.appraise(
                if taken {
                    Appraisal::BreakTaken
                } else {
                    Appraisal::BreakNudgeIgnored
                },
                now,
            );
            ok(relationship::record(&self.db, NudgeKind::Break, taken, now));
            self.suit_breaks(taken);
            self.device(body).rested = taken;
            self.outcome("break_nudge", if taken { "taken" } else { "ignored" });
        }
        let after = self.break_after();
        let wait = Duration::from_secs(u64::from(after) * 60);
        let Some(minutes) = self.device(body).breaks.update(wait, wall, idle) else {
            return;
        };
        let late = !(5..22).contains(&hour);
        let device = self.device(body);
        if late && !device.late_noted {
            device.late_noted = true;
            self.persona.appraise(Appraisal::LongStretchLate, now);
        }
        let label = format!("worked_too_long({minutes}m)");
        // Not over a film: it stays due.
        if self.device(body).fullscreen {
            return self.held(&label, "break", "something is fullscreen");
        }
        if self.work.focusing {
            return self.held(&label, "break", "a focus session is on");
        }
        // Not mid-sentence, unless they never stop.
        let patience = u64::from(after) + BREAK_PATIENCE;
        if idle < NATURAL_PAUSE && minutes < patience {
            return self.held(&label, "break", "waiting for a pause");
        }
        if self.react(body, Stimulus::WorkedTooLong, &label, "break") == Behaviour::Nudge {
            let device = self.device(body);
            device.nudged_at = Some(now);
            device.breaks.nudged(minutes);
            let why = format!("You had gone {minutes} minutes without one.");
            self.deed("Suggested a break", &why);
            let minutes = minutes.to_string();
            let vars = [("minutes", minutes.as_str())];
            self.say(body, Event::BreakNudge, &vars, Delivery::default(), out);
            // With the sign held up beside the work, if there is room for him.
            if self.device(body).performing.is_none() {
                self.act_out(body, "break_reminder", Place::NearWork, false, out);
            }
        }
    }

    /// Minutes without a break before he suggests one: the setting, and more the more
    /// often he has been ignored.
    fn break_after(&self) -> u32 {
        let set = self.settings.break_after_minutes;
        match set {
            0 => 0,
            _ => set + self.break_extra().min(BREAK_LONGEST.saturating_sub(set)),
        }
    }

    fn break_extra(&self) -> u32 {
        let extra = ok(relationship::meta(&self.db, BREAK_EXTRA));
        extra.and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    /// Come later after a nudge that was ignored, and sooner after one that was taken.
    fn suit_breaks(&self, taken: bool) {
        let most = BREAK_LONGEST.saturating_sub(self.settings.break_after_minutes);
        let extra = self.break_extra().min(most);
        let extra = match taken {
            true => extra.saturating_sub(BREAK_STEP),
            false => (extra + BREAK_STEP).min(most),
        };
        ok(relationship::set_meta(
            &self.db,
            BREAK_EXTRA,
            &extra.to_string(),
        ));
    }

    fn app_idle(&mut self, body: &str, idle: Idle, out: &mut Vec<Out>) {
        // The robot mentions every unused app; these are the ones that count.
        if idle.minutes < u64::from(self.settings.app_idle_minutes)
            || idle.memory_mb <= u64::from(self.settings.app_min_memory_mb)
        {
            return;
        }
        let app = pretty_name(&idle.wm_class);
        let label = format!("app_idle({app},{}m,{}MB)", idle.minutes, idle.memory_mb);
        let key = format!("app:{app}");
        let now = self.now();
        let asked = (body.to_string(), idle.wm_class.to_lowercase());
        let device = self.device(body);
        let (away, fullscreen) = (device.away, device.fullscreen);
        let why = if self.work.focusing {
            Some("a focus session is on")
        } else if away {
            Some("you're away from the keys")
        } else if fullscreen {
            Some("something is fullscreen")
        } else if self.work.asking(body) || self.asks.values().any(|a| a.body == body) {
            Some("a question is already open")
        } else if self
            .offered
            .get(&asked)
            .is_some_and(|at| now.as_second() - at.as_second() < ASK_AGAIN)
        {
            Some("asked about this app within the hour")
        } else {
            None
        };
        if let Some(why) = why {
            return self.held(&label, &key, why);
        }
        if self.react(body, Stimulus::AppIdle, &label, &key) != Behaviour::OfferAction {
            return;
        }
        self.offered.insert(asked, now);
        let (minutes, mb) = (idle.minutes.to_string(), idle.memory_mb.to_string());
        let vars = [
            ("app", app.as_str()),
            ("minutes", minutes.as_str()),
            ("mb", mb.as_str()),
        ];
        let sass = self.sass();
        let Some(mut text) = self.persona.line(Event::AppIdle, sass, &vars, false, now) else {
            return;
        };
        if idle.windows > 1 {
            text.push_str(&format!(
                "\nIt has {} windows. I'd close the last one you used.",
                idle.windows
            ));
        }
        let why = format!("Unused for {minutes} minutes, holding {mb} MB.");
        self.deed(&format!("Asked about closing {app}"), &why);
        self.questions += 1;
        // Never reused, even after a restart.
        let request_id = format!("close-{}-{}", now.as_second(), self.questions);
        self.asks.insert(
            request_id.clone(),
            Ask {
                body: body.to_string(),
                window_id: idle.window_id,
                app,
                approved: false,
                asked: now,
            },
        );
        out.push(Out {
            to: body.to_string(),
            command: BrainCommand::AskConfirm {
                request_id,
                text,
                yes_label: "Close".into(),
                no_label: "Leave it".into(),
            },
        });
    }

    fn answered(&mut self, body: &str, request_id: &str, yes: bool, out: &mut Vec<Out>) {
        let now = self.now();
        let Some(ask) = self
            .asks
            .get_mut(request_id)
            .filter(|a| a.body == body && !a.approved)
        else {
            return;
        };
        ask.approved = yes;
        let window_id = ask.window_id;
        let label = format!("app_offer({})", ask.app);
        let left = format!("Left {} open", ask.app);
        if !yes {
            self.asks.remove(request_id);
            self.deed(&left, "You said no to closing it.");
        }
        self.persona.appraise(
            if yes {
                Appraisal::OfferAccepted
            } else {
                Appraisal::OfferDismissed
            },
            now,
        );
        ok(relationship::record(&self.db, NudgeKind::App, yes, now));
        self.outcome(&label, if yes { "accepted" } else { "dismissed" });
        // Closing is always "confirm", and this is the confirmation.
        if persona::may_act(Risk::Confirm, yes) {
            out.push(Out {
                to: body.to_string(),
                command: BrainCommand::RunAction {
                    request_id: request_id.to_string(),
                    action: Action::CloseWindow { window_id },
                },
            });
        }
    }

    fn acted(
        &mut self,
        body: &str,
        request_id: &str,
        worked: bool,
        detail: Option<&str>,
        out: &mut Vec<Out>,
    ) {
        let Some(ask) = self.asks.remove(request_id).filter(|a| a.approved) else {
            return;
        };
        let (stimulus, event) = if worked {
            let now = self.now();
            self.persona.cheer(now);
            self.deed(&format!("Closed {}", ask.app), "You said yes.");
            self.soon(body, "thumbs_up");
            (Stimulus::CloseDone, Event::AppClosed)
        } else {
            let now = self.now();
            self.persona.appraise(Appraisal::CloseFailed, now);
            (Stimulus::CloseFailed, Event::AppStillOpen)
        };
        let what = if worked { "close_done" } else { "close_failed" };
        let label = format!("{what}({})", ask.app);
        let spoke = self.react(body, stimulus, &label, what) == Behaviour::Quip;
        // Said even when he'd keep quiet otherwise: silence reads as "all closed".
        if worked && detail == Some(MORE_WINDOWS) {
            let mood = self.persona.face(self.now());
            out.push(plain(body, one_window(&ask.app), mood));
        } else if spoke {
            self.say(body, event, &[("app", &ask.app)], Delivery::default(), out);
        }
    }

    /// A reminder's bubble was clicked: it's done with.
    fn acknowledged(&mut self, body: &str, id: Option<&str>) {
        let Some(id) = id
            .and_then(|i| i.strip_prefix(REMINDER_ID))
            .and_then(|n| n.parse().ok())
        else {
            return;
        };
        if self.shown.remove(&id).is_some() && ok(reminders::remove(&self.db, id)).is_some() {
            let now = self.now();
            self.persona.appraise(Appraisal::ReminderDone, now);
            self.outcome(&format!("reminder(#{id})"), "acknowledged");
            self.soon(body, "clap");
        }
    }

    /// Put up whatever is due, on the body used most recently.
    fn ring(&mut self, out: &mut Vec<Out>) {
        let Some(body) = self.last_used_body() else {
            return;
        };
        let local = self.clock.now();
        let now = local.timestamp();
        let due: Vec<_> = ok(reminders::all(&self.db))
            .into_iter()
            .filter(|r| r.due <= now && !self.shown.contains_key(&r.id))
            .collect();
        for r in due {
            let overdue = now.as_second() - r.due.as_second() > OVERDUE;
            let stimulus = Stimulus::ReminderDue {
                important: r.important,
                overdue,
            };
            if stimulus.is_serious() {
                self.persona.appraise(Appraisal::ImportantOverdue, now);
            }
            let mut label = format!("reminder_due(#{}", r.id);
            if r.important {
                label.push_str(",important");
            }
            if overdue {
                label.push_str(",overdue");
            }
            label.push(')');
            let key = format!("reminder:{}", r.id);
            if self.react(&body, stimulus, &label, &key) != Behaviour::Nudge {
                continue;
            }
            let event = if overdue {
                Event::ReminderOverdue
            } else {
                Event::ReminderDue
            };
            let when = reminders::describe(r.due, &local);
            let vars = [("task", r.text.as_str()), ("when", when.as_str())];
            let how = Delivery {
                sticky: true,
                plain: stimulus.is_serious(),
                id: Some(format!("{REMINDER_ID}{}", r.id)),
                mood: Some(Mood::Alert),
                ..Delivery::default()
            };
            self.deed(
                &format!("Reminded you: {}", clip(&r.text, 60)),
                "You asked him to.",
            );
            self.say(&body, event, &vars, how, out);
            self.shown.insert(r.id, body.clone());
        }
    }

    // ---- typed commands -------------------------------------------------------

    /// Answered whether or not he's meant to be quiet: the user asked.
    fn typed(&mut self, body: &str, text: &str, age_seconds: u64, out: &mut Vec<Out>) {
        if text.trim().is_empty() {
            return;
        }
        let now = self.clock.now();
        // "In five minutes" counts from when it was typed.
        let typed_at = Timestamp::from_second(
            now.timestamp()
                .as_second()
                .saturating_sub(i64::try_from(age_seconds).unwrap_or(0)),
        )
        .map(|t| ZonedDateTime::new(t, now.time_zone().clone()))
        .unwrap_or_else(|_| now.clone());
        let after = |wait: Duration| {
            Timestamp::from_second(typed_at.timestamp().as_second() + wait.as_secs() as i64).ok()
        };
        let reply = Delivery::default();
        let command = command::parse(text);
        if self.takes_as_answer(body, &command, text, out) {
            return;
        }
        match command {
            Command::RemindIn(wait, task, important) => {
                self.remind(body, after(wait), &task, important, out)
            }
            Command::RemindAt(time, task, important) => {
                let due = reminders::next_at(time, &typed_at);
                self.remind(body, due, &task, important, out)
            }
            Command::Timer(wait) => {
                let task = format!("{} timer", short_duration(wait));
                self.remind(body, after(wait), &task, false, out)
            }
            Command::List => self.list(body, out),
            Command::Cancel(id) => {
                let number = id.to_string();
                match ok(reminders::remove(&self.db, i64::from(id))) {
                    Some(gone) => {
                        self.shown.remove(&gone.id);
                        let vars = [("task", gone.text.as_str())];
                        self.say(body, Event::ReminderCancelled, &vars, reply, out);
                    }
                    None => {
                        let vars = [("number", number.as_str())];
                        self.say(body, Event::NoSuchReminder, &vars, reply, out);
                    }
                }
            }
            Command::Quiet => {
                self.device(body).quiet = true;
                // Said first, so its sound isn't silenced by what it announces.
                self.say(body, Event::QuietModeOn, &[], reply, out);
                out.push(set_quiet(body, true));
            }
            Command::WakeUp => {
                self.device(body).quiet = false;
                out.push(set_quiet(body, false));
                let more = if self.is_quiet(body) {
                    format!("\nQuiet hours run until {}.", self.settings.quiet_hours.end)
                } else {
                    String::new()
                };
                let how = Delivery { more, ..reply };
                self.say(body, Event::WakeUp, &[], how, out);
            }
            Command::StopNagging { topic, days } => self.mute(body, &topic, days, out),
            Command::Status => {
                let moment = now.timestamp();
                let m = self.persona.mood(moment);
                info!(
                    "mood: energy {:.2}, irritation {:.2}, pride {:.2}, concern {:.2}; trust {:.2}",
                    m.energy,
                    m.irritation,
                    m.pride,
                    m.concern,
                    self.trust()
                );
                let feeling = self.persona.feeling(moment);
                self.say(body, Event::Status, &[("mood", feeling)], reply, out);
            }
            Command::Sass(level) => {
                ok(relationship::set_meta(&self.db, "sass", &level.to_string()));
                let level = level.to_string();
                self.say(body, Event::SassSet, &[("level", &level)], reply, out);
            }
            Command::Talk(level) => self.turn(body, "talk", level, out),
            Command::Activity(level) => self.turn(body, "activity", level, out),
            Command::Panel if age_seconds > ORDER_STALE => out.push(late(body)),
            Command::Panel => self.open_panel(body, "", out),
            Command::Remember(fact) => self.remember_this(body, &fact, out),
            Command::Forget(words) => self.forget_this(body, &words, out),
            Command::Keep(text) => self.keep_this(body, &text, out),
            Command::Crate(number) => self.open_crate(body, number, age_seconds, out),
            Command::Recall(about) => self.recall_this(body, about, out),
            Command::Thanks => {
                self.persona.appraise(Appraisal::Thanks, now.timestamp());
                self.say(body, Event::Thanks, &[], reply, out);
            }
            Command::Open(app) => self.order(body, false, app, age_seconds, out),
            Command::Close(app) => self.order(body, true, app, age_seconds, out),
            Command::Plan(tasks) => self.plan(body, tasks, out),
            Command::Tasks => self.show_tasks(body, out),
            Command::AddTask(task) => self.add_task(body, &task, out),
            Command::Done(task) => self.done(body, task, out),
            Command::Drop(task) => self.drop_task(body, &task, out),
            Command::Split(task) => self.split(body, &task, age_seconds, out),
            Command::Rate(score) => self.rate(body, score, out),
            Command::Focus(..) if age_seconds > ORDER_STALE => out.push(late(body)),
            Command::Focus(length, task) => self.focus(body, length, task, out),
            Command::StopFocus => self.stop_focus(body, out),
            Command::Debrief => self.debrief_now(body, out),
            Command::Today => self.show_today(body, out),
            Command::Week => self.show_week(body, out),
            Command::Found => self.show_found(body, out),
            Command::Research(what) => self.take_job(body, "", Kind::Research, &what, "", out),
            Command::CatchUp(repo) => self.take_job(body, "", Kind::CatchUp, "", &repo, out),
            Command::Fix { what, repo } => self.take_job(body, "", Kind::Fix, &what, &repo, out),
            Command::Give { to, job } => match *job {
                Command::CatchUp(repo) => self.take_job(body, &to, Kind::CatchUp, "", &repo, out),
                Command::Fix { what, repo } => {
                    self.take_job(body, &to, Kind::Fix, &what, &repo, out)
                }
                Command::Research(what) => self.take_job(body, &to, Kind::Research, &what, "", out),
                _ => {}
            },
            Command::Crew => self.show_crew(body, out),
            Command::StopJobs => self.stop_jobs(body, out),
            Command::Jobs => self.show_jobs(body, out),
            Command::StopJob(number) => self.stop_job(body, number, out),
            Command::Unknown if self.settings.llm => self.chat(body, text, age_seconds, out),
            Command::Unknown => {
                let example = EXAMPLES[fastrand::usize(..EXAMPLES.len())];
                self.say(
                    body,
                    Event::NotUnderstood,
                    &[("example", example)],
                    reply,
                    out,
                );
            }
        }
    }

    /// Have the body open or close an app. A close is "confirm": the body puts
    /// the question to the user before touching anything.
    fn order(&mut self, body: &str, close: bool, app: String, age: u64, out: &mut Vec<Out>) {
        if age > ORDER_STALE {
            return out.push(late(body));
        }
        let action = if close {
            Action::CloseApp { app: app.clone() }
        } else {
            Action::OpenApp { app: app.clone() }
        };
        self.run(body, close, app, action, out);
    }

    /// Send `action`, and remember what it was for until the body reports back.
    fn run(&mut self, body: &str, close: bool, app: String, action: Action, out: &mut Vec<Out>) {
        let now = self.now();
        self.questions += 1;
        let request_id = format!("order-{}-{}", now.as_second(), self.questions);
        let order = Order {
            body: body.to_string(),
            close,
            app,
            asked: now,
        };
        self.orders.insert(request_id.clone(), order);
        out.push(Out {
            to: body.to_string(),
            command: BrainCommand::RunAction { request_id, action },
        });
    }

    fn reported(&mut self, order: Order, worked: bool, detail: Option<&str>, out: &mut Vec<Out>) {
        let Order {
            body, close, app, ..
        } = order;
        let vars = [("app", app.as_str())];
        let now = self.now();
        if worked {
            self.persona.cheer(now);
        }
        match (worked, detail) {
            (true, Some(MORE_WINDOWS)) => {
                let mood = self.persona.face(now);
                out.push(plain(&body, one_window(&app), mood))
            }
            (true, _) if close => {
                self.say(&body, Event::AppClosed, &vars, Delivery::default(), out)
            }
            (true, _) => {
                let mood = self.persona.face(now);
                out.push(plain(&body, format!("Opening {app}."), mood))
            }
            // Their own answer: nothing to tell them.
            (false, Some("you said no")) => {}
            (false, Some("it is still open") | None) => {
                self.say(&body, Event::AppStillOpen, &vars, Delivery::default(), out)
            }
            (false, Some(why)) => out.push(plain(&body, sentence(why), Mood::Idle)),
        }
    }

    fn remind(
        &mut self,
        body: &str,
        due: Option<Timestamp>,
        task: &str,
        important: bool,
        out: &mut Vec<Out>,
    ) {
        let saved = due.map(|due| (due, reminders::add(&self.db, due, task, important)));
        let Some((due, Ok(id))) = saved else {
            return self.say(body, Event::Error, &[], Delivery::default(), out);
        };
        let when = reminders::describe(due, &self.clock.now());
        let task = format!("{task} (#{id})");
        let vars = [("task", task.as_str()), ("when", when.as_str())];
        let more = if important {
            "\nMarked important.".into()
        } else {
            String::new()
        };
        let how = Delivery {
            more,
            ..Delivery::default()
        };
        self.say(body, Event::ReminderSet, &vars, how, out);
    }

    fn list(&mut self, body: &str, out: &mut Vec<Out>) {
        let all = ok(reminders::all(&self.db));
        if all.is_empty() {
            return self.say(body, Event::NothingPending, &[], Delivery::default(), out);
        }
        let now = self.clock.now();
        let mut lines: Vec<String> = all
            .iter()
            .take(LIST_SHOWN)
            .map(|r| {
                let when = reminders::describe(r.due, &now);
                let flag = if r.important { " (important)" } else { "" };
                format!("{}. {when} {}{flag}", r.id, r.text)
            })
            .collect();
        if all.len() > LIST_SHOWN {
            lines.push(format!("and {} more", all.len() - LIST_SHOWN));
        }
        out.push(Out {
            to: body.to_string(),
            command: BrainCommand::Say {
                text: lines.join("\n"),
                mood: self.persona.face(now.timestamp()),
                sticky: false,
                sound: Some(SoundName::Chirp),
                id: None,
            },
        });
    }

    fn mute(&mut self, body: &str, words: &str, days: Option<u32>, out: &mut Vec<Out>) {
        let Some(topic) = Topic::parse(words) else {
            let vars = [("topic", words)];
            return self.say(body, Event::MuteUnknown, &vars, Delivery::default(), out);
        };
        let days = days.unwrap_or(MUTE_DAYS);
        let until = Timestamp::from_second(self.now().as_second() + i64::from(days) * 86_400);
        if !until.is_ok_and(|until| relationship::mute(&self.db, topic, until).is_ok()) {
            return self.say(body, Event::Error, &[], Delivery::default(), out);
        }
        info!("muted {} for {days} days", topic.name());
        let span = if days == 1 {
            "1 day".to_string()
        } else {
            format!("{days} days")
        };
        let vars = [("topic", topic.name()), ("days", span.as_str())];
        self.say(body, Event::Muted, &vars, Delivery::default(), out);
    }
}

fn envelope(body: &str, waiting: bool, chime: bool) -> Out {
    Out {
        to: body.to_string(),
        command: BrainCommand::Mail { waiting, chime },
    }
}

/// "Mail from Priya Rao: Invoice for November. And 2 more."
/// At most `max` characters, with an ellipsis if anything was cut.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(3)).collect();
    format!("{}...", cut.trim_end())
}

fn announcement(newest: &Mail, others: usize) -> String {
    let Mail {
        sender, subject, ..
    } = newest;
    let stop = if subject.ends_with(['.', '!', '?']) {
        ""
    } else {
        "."
    };
    let mut text = format!("Mail from {sender}: {subject}{stop}");
    if others > 0 {
        text.push_str(&format!(" And {others} more."));
    }
    text
}

fn set_quiet(body: &str, quiet: bool) -> Out {
    Out {
        to: body.to_string(),
        command: BrainCommand::SetQuiet { quiet },
    }
}

/// "org.gnome.Calculator" → "Calculator".
fn pretty_name(class: &str) -> String {
    let last = class.rsplit('.').next().unwrap_or(class);
    let mut chars = last.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Something".into(),
    }
}

fn sound_for(event: Event) -> SoundName {
    use Event::*;
    use SoundName::*;
    match event {
        Click | DoubleClick | NothingPending | Status => Chirp,
        ReminderDue | ReminderOverdue | AppClosed | Thanks => Trill,
        MailNudge => Chirp,
        FocusOver | TaskDone => Trill,
        PlanAsk | FocusStart | WelcomeBack | Debrief | Gift => Rise,
        WorkRepo | WorkApp => Rise,
        ReminderSet | WakeUp | Muted | SassSet | SecurityMail | GreetingMorning
        | GreetingAfternoon | GreetingEvening | GreetingNight => Rise,
        ReminderCancelled | Error => Fall,
        NoSuchReminder | NotUnderstood | AppStillOpen | BreakNudge | AppIdle | MuteUnknown
        | Drift => Hmm,
        QuietModeOn => Sleepy,
    }
}

fn late(body: &str) -> Out {
    let text = "That reached me late. Say it again if you still want it.";
    plain(body, text.into(), Mood::Idle)
}

fn one_window(app: &str) -> String {
    format!("One window closed. {app} is still open.")
}

/// A short matter-of-fact line, not from the quip bank.
fn plain(body: &str, text: String, mood: Mood) -> Out {
    Out {
        to: body.to_string(),
        command: BrainCommand::Say {
            text,
            mood,
            sticky: false,
            sound: None,
            id: None,
        },
    }
}

/// "busy with another window" → "Busy with another window."
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let mut out: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => return String::new(),
    };
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

#[cfg(test)]
mod tests;
