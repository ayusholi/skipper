//! Jobs from his side: taking them on, saying how they went, and the panel's page of them.

use std::path::PathBuf;

use serde::Serialize;
use skipper_protocol::{Mood, Place};
use tracing::warn;

use super::crew::Turn;
use super::work::About;
use super::{Mind, Out, clip, ok, sentence};
use crate::crew::{SKIPPER, same};
use crate::jobs::{self, End, Job, Kind, Stage, run::branch};

const TITLE_SHOWN: usize = 60;
const JOBS_SHOWN: usize = 50;
/// Repositories named when the one asked for isn't there.
const REPOS_NAMED: usize = 6;
pub(super) const OFF: &str =
    "Jobs are switched off. Set enabled = true under [jobs] in brain.toml, then restart the brain.";

/// The jobs page.
#[derive(Debug, Serialize)]
pub struct JobsView {
    pub on: bool,
    pub repos: Vec<String>,
    /// Newest first.
    pub jobs: Vec<Job>,
    /// Why those in line haven't begun, by number.
    pub waits: Vec<(i64, String)>,
    pub open: Option<Opened>,
}

#[derive(Debug, Serialize)]
pub struct Opened {
    #[serde(flatten)]
    pub job: Job,
    pub report: String,
    pub diff: String,
    /// When, and what he did.
    pub steps: Vec<(String, String)>,
}

fn title(job: &Job) -> String {
    clip(&job.title(), TITLE_SHOWN)
}

/// How the job of one of the crew went.
fn told_of(job: &Job, what: &str) -> String {
    let Job { worker, repo, .. } = job;
    match (job.state, job.kind) {
        (Stage::Failed, _) => {
            let why = clip(&sentence(&job.report), 2 * TITLE_SHOWN);
            let line = format!("{worker} failed at job {}: {}", job.id, title(job));
            format!("{} {why}", sentence(&line))
        }
        (Stage::Ready, _) => format!(
            "{} Not tested, and yours is as it was.",
            sentence(&format!("{worker} has the change in {repo} ready: {what}"))
        ),
        (_, Kind::Research) => sentence(&format!("{worker} is back with the report: {what}")),
        (_, Kind::CatchUp) => format!("{worker} has read up on {repo}."),
        (_, Kind::Fix) => format!("{worker} changed nothing in {repo}. The report says why."),
    }
}

impl Mind {
    /// Where he may take repositories from.
    pub fn set_repos(&mut self, folder: PathBuf) {
        self.repos = folder;
    }

    // ---- typed --------------------------------------------------------------------

    /// `to` and `repo` as typed; empty for whoever is free, and for research.
    pub(super) fn take_job(
        &mut self,
        body: &str,
        to: &str,
        kind: Kind,
        what: &str,
        repo: &str,
        out: &mut Vec<Out>,
    ) {
        if !self.settings.jobs {
            return self.reply(body, OFF, out);
        }
        let member = match to.is_empty() || same(to, SKIPPER) {
            true => None,
            false => match self.member(to) {
                Ok(member) => Some(member),
                Err(why) => return self.reply(body, why, out),
            },
        };
        let mut name = String::new();
        if kind != Kind::Research {
            let all = jobs::repos(&self.repos);
            let Some(found) = jobs::find_repo(&all, repo) else {
                let some: Vec<&str> = all.iter().take(REPOS_NAMED).map(String::as_str).collect();
                let text = match some.is_empty() {
                    true => format!("There are no repositories in {}.", self.repos.display()),
                    false => format!(
                        "I can't tell which repository {repo} is. I have {} there, such as {}.",
                        all.len(),
                        some.join(", ")
                    ),
                };
                return self.reply(body, text, out);
            };
            name = found;
        }
        let asked = match (&member, to) {
            (Some(member), _) => member.name.as_str(),
            (None, "") => "",
            (None, _) => SKIPPER,
        };
        let added = jobs::add(&self.db, kind, what, &name, asked, self.now())
            .and_then(|id| jobs::one(&self.db, id));
        let job = match added {
            Ok(Some(job)) => job,
            failed => {
                warn!("database: {failed:?}");
                return self.reply(body, "That didn't go in. See the brain's log.", out);
            }
        };
        let id = job.id;
        if let Some(why) = member.and_then(|m| m.refuses(&job)) {
            ok(jobs::remove(&self.db, id));
            return self.reply(
                body,
                format!("{why} You can change that on the panel."),
                out,
            );
        }
        self.note(format!("job {id} taken on"));
        let line = match self.who_can(&job) {
            Turn::Now { worker, .. } if worker == SKIPPER => format!("Job {id}, on it."),
            Turn::Now { worker, .. } => format!("Job {id}. {worker} is on it."),
            Turn::Later(why) => format!("Job {id}, in line. {why}"),
        };
        let promise = match kind {
            Kind::Research => "I'll bring you the report.".into(),
            Kind::CatchUp => format!("I'll tell you when {name} is read up on."),
            Kind::Fix => {
                format!("It's done on a copy of {name}. Yours changes only if you say so.")
            }
        };
        self.reply(body, format!("{line} {promise}"), out);
    }

    pub(super) fn show_jobs(&mut self, body: &str, out: &mut Vec<Out>) {
        if !self.settings.jobs {
            return self.reply(body, OFF, out);
        }
        let list = |mind: &Mind, state, word: &str| -> Vec<String> {
            let jobs = ok(jobs::in_state(&mind.db, state));
            let line = |j: &Job| format!("{}. {} ({word})", j.id, title(j));
            jobs.iter().map(line).collect()
        };
        let on_it = |j: &Job| format!("{}. {} ({} is on it)", j.id, title(j), j.worker);
        let mut lines: Vec<String> = self.at_work.iter().map(on_it).collect();
        lines.extend(list(self, Stage::Waiting, "in line"));
        lines.extend(list(self, Stage::Ready, "waits for your yes"));
        lines.truncate(super::LIST_SHOWN);
        if lines.is_empty() {
            lines.push("No jobs. Try: research, then a question.".into());
        }
        lines.push("The reports are on the panel, under Jobs.".into());
        self.reply(body, lines.join("\n"), out);
    }

    /// None: the one under way, if there's only one.
    pub(super) fn stop_job(&mut self, body: &str, number: Option<u32>, out: &mut Vec<Out>) {
        let id = match (number, self.at_work.as_slice()) {
            (Some(number), _) => i64::from(number),
            (None, [job]) => job.id,
            (None, []) => return self.reply(body, "Nobody is on a job.", out),
            (None, several) => {
                let line = |j: &Job| format!("stop job {}: {}", j.id, title(j));
                let which: Vec<String> = several.iter().map(line).collect();
                let text = format!("Which one?\n{}\nOr: stop all jobs", which.join("\n"));
                return self.reply(body, text, out);
            }
        };
        if !ok(jobs::call_off(&self.db, id, self.now())) {
            return self.reply(body, format!("Job {id} isn't running."), out);
        }
        self.off_job(id, None);
        self.note(format!("job {id} called off"));
        self.reply(body, format!("Job {id} stopped."), out);
    }

    /// Those in line too.
    pub(super) fn stop_jobs(&mut self, body: &str, out: &mut Vec<Out>) {
        let mut all = ok(jobs::in_state(&self.db, Stage::Waiting));
        all.extend(ok(jobs::in_state(&self.db, Stage::Working)));
        all.retain(|j| ok(jobs::call_off(&self.db, j.id, self.now())));
        for job in &all {
            self.off_job(job.id, None);
            self.note(format!("job {} called off", job.id));
        }
        let text = match all.len() {
            0 => "There are no jobs to stop.".into(),
            1 => "One job stopped.".into(),
            n => format!("{n} jobs stopped."),
        };
        self.reply(body, text, out);
    }

    // ---- doing them -----------------------------------------------------------------

    pub fn on_job(&self, id: i64) -> bool {
        self.at_work.iter().any(|j| j.id == id)
    }

    pub fn job_step(&mut self, id: i64, text: &str) {
        ok(jobs::step(&self.db, id, text, self.now()));
    }

    pub fn job_ended(&mut self, id: i64, end: &End) -> Vec<Out> {
        let mut out = Vec::new();
        if ok(jobs::end(&self.db, id, end, self.now())) {
            let (did, mood) = match end.state {
                Stage::Failed => ("failed at a job", Mood::Alert),
                _ => ("finished a job", Mood::Pleased),
            };
            if let Some(job) = self.off_job(id, Some(mood)) {
                let what = match job.worker.as_str() {
                    SKIPPER => sentence(did).trim_end_matches('.').to_string(),
                    worker => format!("{worker} {did}"),
                };
                self.deed(&what, &sentence(&format!("You asked: {}", title(&job))));
            }
            self.note(format!("job {id}: {:?}", end.state));
        }
        self.faces(&mut out);
        self.crews(&mut out);
        out
    }

    /// Say how a job went, when it suits. It is on the panel either way.
    pub(super) fn tell_job(&mut self, body: &str, out: &mut Vec<Out>) {
        let Some(job) = ok(jobs::untold(&self.db)) else {
            return;
        };
        if let Some(why) = self.unfit(body) {
            return self.held("job", "job", why);
        }
        ok(jobs::told(&self.db, job.id));
        let what = clip(&job.what, TITLE_SHOWN);
        let text = match (job.state, job.kind) {
            _ if job.worker != SKIPPER => told_of(&job, &what),
            (Stage::Failed, _) => {
                let why = clip(&sentence(&job.report), 2 * TITLE_SHOWN);
                format!(
                    "{} {why}",
                    sentence(&format!("Job {} failed: {}", job.id, title(&job)))
                )
            }
            (Stage::Ready, _) => format!(
                "{} Not tested, and yours is as it was.",
                sentence(&format!("The change in {} is ready: {what}", job.repo))
            ),
            (_, Kind::Research) => sentence(&format!("The report is in: {what}")),
            (_, Kind::CatchUp) => format!("I've read up on {}.", job.repo),
            (_, Kind::Fix) => format!("I changed nothing in {}. The report says why.", job.repo),
        };
        if job.state != Stage::Failed {
            self.persona.cheer(self.now());
            self.act_out(body, "proud", Place::Here, false, out);
        }
        let ask = self.ask(body, About::Job(job.id), text, "Open it", "Later");
        out.push(ask);
    }

    // ---- the panel --------------------------------------------------------------------

    /// `of`: only the jobs of this worker, or empty for all.
    pub fn jobs_view(&self, open: Option<i64>, of: &str) -> JobsView {
        let waits = ok(jobs::in_state(&self.db, Stage::Waiting)).into_iter();
        let waits = waits.filter_map(|job| match self.who_can(&job) {
            Turn::Later(why) => Some((job.id, why)),
            Turn::Now { .. } => None,
        });
        let open = open.and_then(|id| ok(jobs::one(&self.db, id)));
        JobsView {
            on: self.settings.jobs,
            repos: match self.settings.jobs {
                true => jobs::repos(&self.repos),
                false => Vec::new(),
            },
            jobs: ok(jobs::latest(&self.db, of, JOBS_SHOWN)),
            waits: waits.collect(),
            open: open.map(|job| Opened {
                report: job.report.clone(),
                diff: job.diff.clone(),
                steps: ok(jobs::steps(&self.db, job.id))
                    .into_iter()
                    .map(|(at, text)| (self.clock_time(at), text))
                    .collect(),
                job,
            }),
        }
    }

    /// The change a job has ready, and the repository it is for.
    pub fn ready_job(&self, id: i64) -> Option<(PathBuf, Vec<u8>)> {
        let job = ok(jobs::one(&self.db, id))?;
        let bundle = ok(jobs::bundle(&self.db, id))?;
        Some((self.repos.join(job.repo), bundle))
    }

    /// After trying to put its change into the repository.
    pub fn panel_keep_job(&mut self, id: i64, tried: Result<(), String>) -> (String, Vec<Out>) {
        if let Err(why) = tried {
            warn!("job {id}: {why}");
            return (
                format!("That didn't work, so nothing changed. {why}"),
                Vec::new(),
            );
        }
        let text = match ok(jobs::decide(&self.db, id, Stage::Kept)) {
            true => format!(
                "In your repository, as the branch {}. The rest is as it was.",
                branch(id)
            ),
            false => "That one is settled already.".into(),
        };
        (text, Vec::new())
    }

    pub fn panel_drop_job(&mut self, id: i64) -> (String, Vec<Out>) {
        let text = match ok(jobs::decide(&self.db, id, Stage::Dropped)) {
            true => "Thrown away.",
            false => "That one is settled already.",
        };
        (text.into(), Vec::new())
    }

    pub fn panel_delete_job(&mut self, id: i64) -> (String, Vec<Out>) {
        let text = match ok(jobs::remove(&self.db, id)) {
            true => "Off the books.",
            false => "Stop it first.",
        };
        (text.into(), Vec::new())
    }
}
