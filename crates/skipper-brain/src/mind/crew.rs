//! The crew: who gets which job, what that may cost, who stands beside his corner, and the
//! panel's page of them.

use jiff::Timestamp;
use serde::Serialize;
use skipper_protocol::{BrainCommand, Hand, Mood};
use tracing::warn;

use super::{LIST_SHOWN, Mind, Out, clip, ok, sentence};
use crate::crew::{self, Member, SKIPPER, same};
use crate::jobs::{self, Assignment, Job, Stage};

/// Less than this left of a day's money is nothing left: no job comes to anything on it.
const ENOUGH: f64 = 0.05;
/// How long one who is back stays beside his corner.
const STAYS: i64 = 30;
const TITLE_SHOWN: usize = 60;

/// The crew page.
#[derive(Debug, Serialize)]
pub struct CrewView {
    pub on: bool,
    pub members: Vec<MemberView>,
    /// Dollars, today: all jobs together, his own too.
    pub used: f64,
    pub limit: f64,
    pub repos: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct MemberView {
    #[serde(flatten)]
    pub member: Member,
    pub on: Option<Job>,
    pub used: f64,
    /// Jobs begun, ever.
    pub jobs: u32,
}

/// What becomes of a job that is in line.
pub(super) enum Turn {
    /// This one can begin it now, and it may cost so much.
    Now { worker: String, dollars: f64 },
    /// Why not yet.
    Later(String),
}

pub(super) fn money(dollars: f64) -> String {
    match dollars.fract() == 0.0 {
        true => format!("${dollars:.0}"),
        false => format!("${dollars:.2}"),
    }
}

/// "Scout, Ledger and Wrench"
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).into(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

impl Mind {
    /// The job he does himself.
    pub(super) fn own_job(&self) -> Option<&Job> {
        self.job_of(SKIPPER)
    }

    fn job_of(&self, worker: &str) -> Option<&Job> {
        self.at_work.iter().find(|j| j.worker == worker)
    }

    fn spent(&self, worker: Option<&str>) -> f64 {
        // Not known: nothing is left.
        jobs::spent(&self.db, self.start_of_day(), worker).unwrap_or_else(|e| {
            warn!("database: {e}");
            f64::INFINITY
        })
    }

    // ---- handing out ------------------------------------------------------------------

    /// Who can do it now, or why it waits. One given to nobody by name goes to someone free who
    /// takes it, and to Skipper if there's nobody like that or they are all busy. He doesn't step
    /// in for those who have used up their money: then it waits.
    pub(super) fn who_can(&self, job: &Job) -> Turn {
        let mut fits = ok(crew::all(&self.db));
        if !job.asked.is_empty() {
            fits.retain(|m| m.name == job.asked);
            if let Some(why) = fits.first().and_then(|m| m.refuses(job)) {
                return Turn::Later(why);
            }
        }
        fits.retain(|m| m.refuses(job).is_none());
        let running = self.at_work.len();
        if running >= self.settings.at_once as usize {
            return Turn::Later(match running {
                1 => "It starts when the one under way is over.".into(),
                n => format!("It starts when one of the {n} under way is over."),
            });
        }
        let limit = self.settings.dollars_per_day;
        let left = limit - self.spent(None);
        if left < ENOUGH {
            return Turn::Later(match running {
                0 => format!(
                    "Today's {} for jobs is used up. It starts tomorrow.",
                    money(limit)
                ),
                _ => "It starts if those under way leave some of today's money.".into(),
            });
        }
        let most = left.min(self.settings.dollars_per_job);
        let names: Vec<&str> = fits.iter().map(|m| m.name.as_str()).collect();
        // What a busy one is on counts in full until it is over, so they may have money yet.
        let busy = fits.iter().any(|m| self.job_of(&m.name).is_some());
        let free = fits.iter().filter(|m| self.job_of(&m.name).is_none());
        let mut with_money = free
            .map(|m| (m, m.dollars - self.spent(Some(&m.name))))
            .filter(|(_, left)| *left >= ENOUGH);
        if let Some((m, left)) = with_money.next() {
            return Turn::Now {
                worker: m.name.clone(),
                dollars: most.min(left),
            };
        }
        if !fits.is_empty() && !busy {
            let limits = match fits.as_slice() {
                [m] => format!("{} has used up today's {}.", m.name, money(m.dollars)),
                _ => format!("{} have used up their money for today.", listed(&names)),
            };
            return Turn::Later(format!("{limits} It starts tomorrow."));
        }
        let for_him = job.asked.is_empty() || job.asked == SKIPPER;
        if for_him && self.own_job().is_none() {
            return Turn::Now {
                worker: SKIPPER.into(),
                dollars: most,
            };
        }
        let who = if names.is_empty() {
            &[SKIPPER]
        } else {
            &names[..]
        };
        let is = if who.len() == 1 { "is" } else { "are" };
        Turn::Later(format!("{} {is} on another job first.", listed(who)))
    }

    /// The first in line that someone can do now, begun.
    pub fn next_job(&mut self) -> Option<Assignment> {
        if !self.settings.jobs {
            return None;
        }
        let waiting = ok(jobs::in_state(&self.db, Stage::Waiting));
        let (id, worker, dollars) = waiting.iter().find_map(|job| match self.who_can(job) {
            Turn::Now { worker, dollars } => Some((job.id, worker, dollars)),
            Turn::Later(_) => None,
        })?;
        let job = ok(jobs::start(&self.db, id, &worker, dollars, self.now()))?;
        self.at_work.push(job.clone());
        self.back.retain(|(name, ..)| *name != worker);
        let crew = ok(crew::all(&self.db));
        let orders = crew.into_iter().find(|m| m.name == worker);
        Some(Assignment {
            repo: self.repos.join(&job.repo),
            job,
            orders: orders.map_or(String::new(), |m| m.orders),
            dollars,
        })
    }

    /// Someone has just begun: it shows.
    pub fn job_begun(&mut self) -> Vec<Out> {
        let mut out = Vec::new();
        self.faces(&mut out);
        self.crews(&mut out);
        out
    }

    /// Nobody is on this one any more. `mood`: how the one who was looks, coming back.
    pub(super) fn off_job(&mut self, id: i64, mood: Option<Mood>) -> Option<Job> {
        let at = self.at_work.iter().position(|j| j.id == id)?;
        let job = self.at_work.remove(at);
        if let Some(mood) = mood {
            let until = self.now().as_second() + STAYS;
            let until = Timestamp::from_second(until).unwrap_or(Timestamp::MAX);
            self.back.push((job.worker.clone(), mood, until));
        }
        Some(job)
    }

    /// The one in the crew with this name.
    pub(super) fn member(&self, name: &str) -> Result<Member, String> {
        let crew = ok(crew::all(&self.db));
        let names: Vec<&str> = crew.iter().map(|m| m.name.as_str()).collect();
        let who = match names.is_empty() {
            true => "There is only me.".into(),
            false => format!("I have {}.", listed(&names)),
        };
        let nobody = format!("Nobody here is called {name}. {who}");
        crew.into_iter().find(|m| same(&m.name, name)).ok_or(nobody)
    }

    // ---- beside his corner ----------------------------------------------------------------

    /// Tell each body whose picture of the crew is out of date.
    pub(super) fn crews(&mut self, out: &mut Vec<Out>) {
        let now = self.now();
        self.back.retain(|(_, _, until)| now < *until);
        let crew = match self.at_work.is_empty() && self.back.is_empty() {
            true => Vec::new(),
            false => ok(crew::all(&self.db)),
        };
        let mood = |m: &Member| {
            let back = self.back.iter().find(|(name, ..)| *name == m.name);
            let working = self.job_of(&m.name).map(|_| Mood::Thinking);
            working.or(back.map(|(_, mood, _)| *mood))
        };
        let there = |m: &Member| {
            Some(Hand {
                paint: m.paint,
                mood: mood(m)?,
                duty: m.duty(),
            })
        };
        let members: Vec<Hand> = crew.iter().filter_map(there).collect();
        for body in self.connected_bodies() {
            let device = self.device(&body);
            if device.crew.as_ref() == Some(&members) {
                continue;
            }
            device.crew = Some(members.clone());
            let members = members.clone();
            out.push(Out {
                to: body,
                command: BrainCommand::Crew { members },
            });
        }
    }

    // ---- typed ------------------------------------------------------------------------------

    pub(super) fn show_crew(&mut self, body: &str, out: &mut Vec<Out>) {
        let crew = ok(crew::all(&self.db));
        let at = |name: &str| match self.job_of(name) {
            Some(j) => format!("{name}: job {}, {}", j.id, clip(&j.title(), TITLE_SHOWN)),
            None => format!("{name}: free"),
        };
        let mut lines: Vec<String> = self.own_job().map(|_| at(SKIPPER)).into_iter().collect();
        lines.extend(crew.iter().map(|m| at(&m.name)));
        lines.truncate(LIST_SHOWN);
        if lines.is_empty() {
            lines.push("There is only me. Take someone on in the panel, under Crew.".into());
        }
        let limit = money(self.settings.dollars_per_day);
        lines.push(match self.settings.jobs {
            true => format!("Used today: ${:.2} of {limit}.", self.spent(None)),
            false => super::jobs::OFF.into(),
        });
        self.reply(body, lines.join("\n"), out);
    }

    // ---- the panel ----------------------------------------------------------------------------

    pub fn crew_view(&self) -> CrewView {
        let view = |member: Member| MemberView {
            on: self.job_of(&member.name).cloned(),
            used: self.spent(Some(&member.name)),
            jobs: ok(jobs::count(&self.db, &member.name)),
            member,
        };
        CrewView {
            on: self.settings.jobs,
            members: ok(crew::all(&self.db)).into_iter().map(view).collect(),
            used: self.spent(None),
            limit: self.settings.dollars_per_day,
            repos: jobs::repos(&self.repos),
        }
    }

    pub fn panel_save_member(&mut self, member: Member) -> (String, Vec<Out>) {
        let mut out = Vec::new();
        let text = match self.save_member(member) {
            Ok(text) | Err(text) => text,
        };
        self.crews(&mut out);
        (text, out)
    }

    fn save_member(&mut self, member: Member) -> Result<String, String> {
        let member = member.checked()?;
        let crew = ok(crew::all(&self.db));
        let taken = |m: &&Member| m.id != member.id && same(&m.name, &member.name);
        if let Some(other) = crew.iter().find(taken) {
            return Err(format!("There is a {} already.", other.name));
        }
        let was = crew.iter().find(|m| m.id == member.id);
        if member.id != 0 && was.is_none() {
            return Err("That one has left the crew.".into());
        }
        crew::save(&self.db, &member).map_err(|e| {
            warn!("database: {e}");
            "That didn't go in. See the brain's log.".to_string()
        })?;
        let Some(was) = was else {
            self.deed(
                &format!("Took on {}", member.name),
                "You added them to the crew.",
            );
            return Ok(format!("{} is in the crew.", member.name));
        };
        // Under the new name in what is only in memory too.
        let at_work = self.at_work.iter_mut().map(|j| &mut j.worker);
        let back = self.back.iter_mut().map(|(name, ..)| name);
        for name in at_work.chain(back).filter(|n| **n == was.name) {
            name.clone_from(&member.name);
        }
        Ok(sentence(&format!("{} is up to date", member.name)))
    }

    pub fn panel_let_go(&mut self, id: i64) -> (String, Vec<Out>) {
        let crew = ok(crew::all(&self.db));
        let Some(member) = crew.into_iter().find(|m| m.id == id) else {
            return ("That one has left already.".into(), Vec::new());
        };
        if let Some(job) = self.job_of(&member.name) {
            let text = format!("{} is on job {}. Stop that first.", member.name, job.id);
            return (text, Vec::new());
        }
        let text = match crew::remove(&self.db, &member) {
            Ok(()) => {
                self.deed(&format!("Let {} go", member.name), "You told him to.");
                format!("{} has left the crew.", member.name)
            }
            Err(e) => {
                warn!("database: {e}");
                "That didn't work. See the brain's log.".into()
            }
        };
        let mut out = Vec::new();
        self.crews(&mut out);
        (text, out)
    }
}
