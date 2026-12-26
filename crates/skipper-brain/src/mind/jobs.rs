//! Jobs from his side: taking them on, saying how they went, and the panel's page of them.

use std::path::PathBuf;

use serde::Serialize;
use skipper_protocol::Place;
use tracing::warn;

use super::work::About;
use super::{Mind, Out, clip, ok, sentence};
use crate::jobs::{self, End, Job, Kind, Stage, run::branch};

const TITLE_SHOWN: usize = 60;
const JOBS_SHOWN: usize = 50;
/// Repositories named when the one asked for isn't there.
const REPOS_NAMED: usize = 6;
const OFF: &str =
    "Jobs are switched off. Set enabled = true under [jobs] in brain.toml, then restart the brain.";

/// The jobs page.
#[derive(Debug, Serialize)]
pub struct JobsView {
    pub on: bool,
    pub repos: Vec<String>,
    /// Newest first.
    pub jobs: Vec<Job>,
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

impl Mind {
    /// Where he may take repositories from.
    pub fn set_repos(&mut self, folder: PathBuf) {
        self.repos = folder;
    }

    // ---- typed --------------------------------------------------------------------

    /// `repo` as typed; empty for research.
    pub(super) fn take_job(
        &mut self,
        body: &str,
        kind: Kind,
        what: &str,
        repo: &str,
        out: &mut Vec<Out>,
    ) {
        if !self.settings.jobs {
            return self.reply(body, OFF, out);
        }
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
        let ahead = ok(jobs::in_state(&self.db, Stage::Waiting)).len()
            + ok(jobs::in_state(&self.db, Stage::Working)).len();
        let id = match jobs::add(&self.db, kind, what, &name, self.now()) {
            Ok(id) => id,
            Err(e) => {
                warn!("database: {e}");
                return self.reply(body, "That didn't go in. See the brain's log.", out);
            }
        };
        self.note(format!("job {id} taken on"));
        let line = match ahead {
            0 => format!("Job {id}, on it."),
            n => format!("Job {id}, in line behind {n}."),
        };
        let promise = match kind {
            Kind::Research => "I'll bring you the report.".into(),
            Kind::CatchUp => format!("I'll read up on {name}."),
            Kind::Fix => format!("I work on a copy of {name}. Yours changes only if you say so."),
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
        let mut lines = list(self, Stage::Working, "on it");
        lines.extend(list(self, Stage::Waiting, "in line"));
        lines.extend(list(self, Stage::Ready, "waits for your yes"));
        lines.truncate(super::LIST_SHOWN);
        if lines.is_empty() {
            lines.push("No jobs. Try: research, then a question.".into());
        }
        lines.push("The reports are on the panel, under Jobs.".into());
        self.reply(body, lines.join("\n"), out);
    }

    /// None: the one he is on.
    pub(super) fn stop_job(&mut self, body: &str, number: Option<u32>, out: &mut Vec<Out>) {
        let id = number.map(i64::from).or(self.job.as_ref().map(|j| j.id));
        let Some(id) = id else {
            return self.reply(body, "I'm not on a job.", out);
        };
        if !ok(jobs::call_off(&self.db, id, self.now())) {
            return self.reply(body, format!("Job {id} isn't running."), out);
        }
        self.job.take_if(|j| j.id == id);
        self.note(format!("job {id} called off"));
        self.reply(body, format!("Job {id} stopped."), out);
    }

    // ---- doing them -----------------------------------------------------------------

    /// The first in line, now under way, and where its repository is.
    pub fn next_job(&mut self) -> Option<(Job, PathBuf)> {
        if !self.settings.jobs {
            return None;
        }
        let job = ok(jobs::start_next(&self.db, self.now()))?;
        self.job = Some(job.clone());
        let repo = self.repos.join(&job.repo);
        Some((job, repo))
    }

    pub fn on_job(&self, id: i64) -> bool {
        self.job.as_ref().is_some_and(|j| j.id == id)
    }

    pub fn job_step(&mut self, id: i64, text: &str) {
        ok(jobs::step(&self.db, id, text, self.now()));
    }

    pub fn job_ended(&mut self, id: i64, end: &End) -> Vec<Out> {
        let mut out = Vec::new();
        if ok(jobs::end(&self.db, id, end, self.now())) {
            let job = self.job.take_if(|j| j.id == id);
            let what = match end.state {
                Stage::Failed => "Failed at a job",
                _ => "Finished a job",
            };
            if let Some(job) = job {
                self.deed(
                    what,
                    &sentence(&format!("You asked him to {}", title(&job))),
                );
            }
            self.note(format!("job {id}: {:?}", end.state));
        }
        self.faces(&mut out);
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

    pub fn jobs_view(&self, open: Option<i64>) -> JobsView {
        let open = open.and_then(|id| ok(jobs::one(&self.db, id)));
        JobsView {
            on: self.settings.jobs,
            repos: match self.settings.jobs {
                true => jobs::repos(&self.repos),
                false => Vec::new(),
            },
            jobs: ok(jobs::latest(&self.db, JOBS_SHOWN)),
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
