//! Taking on jobs, and saying how they went.

use super::*;
use crate::jobs::{End, Stage};

/// A rig that takes jobs, with one repository.
fn worker(hour: u8, name: &str) -> Rig {
    let mut r = rig(hour, 0);
    r.mind.settings.jobs = true;
    let folder = crate::test_dir(name);
    std::fs::create_dir_all(folder.join("skipper/.git")).unwrap();
    r.mind.set_repos(folder);
    r
}

fn said(commands: &[BrainCommand]) -> String {
    lines(commands).join("\n")
}

fn question(commands: &[BrainCommand]) -> Option<(String, String)> {
    commands.iter().find_map(|c| match c {
        BrainCommand::AskConfirm {
            request_id, text, ..
        } => Some((request_id.clone(), text.clone())),
        _ => None,
    })
}

fn done(report: &str) -> End {
    End::new(Stage::Done, report, Some(0.03))
}

#[test]
fn off_until_switched_on() {
    let mut r = rig(10, 0);
    assert!(said(&r.typed("research desks")).contains("[jobs]"));
    assert!(r.mind.next_job().is_none());
    assert!(!r.mind.jobs_view(None).on);
}

#[test]
fn a_job_is_done_and_the_report_brought() {
    let mut r = worker(10, "jobs-told");
    assert!(said(&r.typed("research desks")).starts_with("Job 1, on it."));
    let line = said(&r.typed("catch me up on Skipper"));
    assert!(line.starts_with("Job 2, in line behind 1."), "{line}");

    let (job, _) = r.mind.next_job().unwrap();
    assert_eq!(job.what, "desks");
    let faces = commands(r.mind.tick());
    let thinking = |c: &BrainCommand| {
        matches!(
            c,
            BrainCommand::SetMood {
                mood: Mood::Thinking
            }
        )
    };
    assert!(faces.iter().any(thinking), "his reels turn");
    assert_eq!(r.mind.view().doing, "Working on job 1");
    r.mind.job_step(1, "Searched the web for desks");
    r.mind.job_ended(1, &done("The oak one."));

    let told = r.work(2);
    let (id, text) = question(&told).expect("he says so");
    assert_eq!(text, "The report is in: desks.");
    let opened = r.send(BodyEvent::ConfirmAnswer {
        request_id: id,
        yes: true,
    });
    let page = opened.iter().any(|c| {
        matches!(c, BrainCommand::RunAction { action: Action::OpenUrl { url }, .. } if url.ends_with("#job-1"))
    });
    assert!(page, "{opened:?}");
    assert!(question(&r.work(20)).is_none(), "said once");

    let view = r.mind.jobs_view(Some(1));
    let open = view.open.unwrap();
    assert_eq!(open.report, "The oak one.");
    assert_eq!(open.steps[0].1, "Searched the web for desks");
    let (next, repo) = r.mind.next_job().unwrap();
    assert_eq!(next.repo, "skipper");
    assert!(repo.ends_with("skipper"));
}

#[test]
fn he_waits_with_the_news_while_you_focus() {
    let mut r = worker(10, "jobs-focus");
    r.typed("research desks");
    r.mind.next_job().unwrap();
    r.typed("focus 10m");
    r.mind.job_ended(1, &done("The oak one."));
    assert!(question(&r.work(8)).is_none());
    assert!(question(&r.work(6)).is_some());
}

#[test]
fn and_through_quiet_hours() {
    let mut r = worker(23, "jobs-quiet");
    r.typed("research desks");
    r.mind.next_job().unwrap();
    r.mind.job_ended(1, &done("The oak one."));
    assert!(question(&r.work(10)).is_none());
}

#[test]
fn an_unknown_repository_is_asked_about_and_costs_nothing() {
    let mut r = worker(10, "jobs-unknown");
    let line = said(&r.typed("fix the tap in the kitchen"));
    assert!(line.contains("which repository kitchen is"), "{line}");
    assert!(r.mind.next_job().is_none());
}

#[test]
fn stopped_is_stopped() {
    let mut r = worker(10, "jobs-stopped");
    r.typed("research desks");
    r.typed("research chairs");
    r.mind.next_job().unwrap();
    assert_eq!(said(&r.typed("stop job 2")), "Job 2 stopped.");
    assert_eq!(said(&r.typed("stop job")), "Job 1 stopped.");
    assert!(!r.mind.on_job(1));
    // The runner may finish just as it is stopped.
    r.mind.job_ended(1, &done("Too late."));
    assert!(r.mind.next_job().is_none());
    assert!(question(&r.work(5)).is_none());
    assert_eq!(said(&r.typed("stop job")), "I'm not on a job.");
}

#[test]
fn a_failure_says_why() {
    let mut r = worker(10, "jobs-failed");
    r.typed("research desks");
    r.mind.next_job().unwrap();
    let end = End::new(Stage::Failed, "it reached its spending limit.", Some(1.0));
    r.mind.job_ended(1, &end);
    let (_, text) = question(&r.work(2)).unwrap();
    assert!(
        text.contains("failed") && text.contains("It reached its spending limit."),
        "{text}"
    );
}
