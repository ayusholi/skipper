//! Taking on jobs, and saying how they went.

use super::*;
use crate::crew::Member;
use crate::jobs::{End, Kind, Stage};
use skipper_protocol::{Duty, Paint};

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
    assert!(!r.mind.jobs_view(None, "").on);
}

#[test]
fn a_job_is_done_and_the_report_brought() {
    let mut r = worker(10, "jobs-told");
    assert!(said(&r.typed("skipper: research desks")).starts_with("Job 1, on it."));
    let line = said(&r.typed("catch me up on Skipper"));
    assert!(line.starts_with("Job 2. Ledger is on it."), "{line}");

    let job = r.mind.next_job().unwrap().job;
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

    let view = r.mind.jobs_view(Some(1), "");
    let open = view.open.unwrap();
    assert_eq!(open.report, "The oak one.");
    assert_eq!(open.steps[0].1, "Searched the web for desks");
    let next = r.mind.next_job().unwrap();
    assert_eq!(next.job.repo, "skipper");
    assert!(next.repo.ends_with("skipper"));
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
    assert_eq!(said(&r.typed("stop job")), "Nobody is on a job.");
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

// ---- the crew ---------------------------------------------------------------------------

/// The next one begun: who is on it, and what it may cost.
fn begun(r: &mut Rig) -> Option<(String, f64)> {
    let given = r.mind.next_job()?;
    Some((given.job.worker, given.dollars))
}

fn beside(commands: &[BrainCommand]) -> Option<Vec<(Paint, Mood)>> {
    commands.iter().rev().find_map(|c| match c {
        BrainCommand::Crew { members } => Some(members.iter().map(|h| (h.paint, h.mood)).collect()),
        _ => None,
    })
}

fn change(r: &mut Rig, name: &str, with: impl FnOnce(&mut Member)) -> String {
    let mut member = r.mind.member(name).unwrap();
    with(&mut member);
    r.mind.panel_save_member(member).0
}

#[test]
fn jobs_go_to_whoever_takes_them_and_is_free() {
    let mut r = worker(10, "crew-free");
    for text in [
        "research a",
        "research b",
        "research c",
        "fix the tap in skipper",
        "fix the sink in skipper",
    ] {
        r.typed(text);
    }
    // Scout has one, he helps out with the next, and the third doesn't hold up the fix.
    assert_eq!(begun(&mut r), Some(("Scout".into(), 1.0)));
    assert_eq!(begun(&mut r), Some(("Skipper".into(), 1.0)));
    assert_eq!(begun(&mut r), Some(("Wrench".into(), 1.0)));
    assert_eq!(begun(&mut r), None, "three at once");
    let waits = r.mind.jobs_view(None, "").waits;
    assert_eq!(waits.len(), 2);
    assert_eq!(waits[0].1, "It starts when one of the 3 under way is over.");
    r.mind.job_ended(4, &done("Fixed."));
    // Scout and Skipper are both busy, so the research goes on waiting.
    assert_eq!(begun(&mut r).unwrap().0, "Wrench");
    let which = said(&r.typed("stop job"));
    assert!(which.starts_with("Which one?\nstop job 1:"), "{which}");
    assert_eq!(said(&r.typed("stop all jobs")), "4 jobs stopped.");
    assert_eq!(begun(&mut r), None);
}

#[test]
fn one_named_gets_the_job_or_says_no() {
    let mut r = worker(10, "crew-named");
    let line = said(&r.typed("ledger: research desks"));
    assert!(line.starts_with("Ledger doesn't take research."), "{line}");
    let line = said(&r.typed("bolt: research desks"));
    assert_eq!(
        line,
        "Nobody here is called bolt. I have Scout, Ledger and Wrench."
    );
    change(&mut r, "Wrench", |m| m.repos = Some(vec!["other".into()]));
    let line = said(&r.typed("wrench: fix the tap in skipper"));
    assert!(
        line.starts_with("Wrench isn't allowed in skipper."),
        "{line}"
    );
    assert!(r.mind.jobs_view(None, "").jobs.is_empty());
    // Nobody in the crew may, so he does it himself.
    r.typed("fix the tap in skipper");
    assert_eq!(begun(&mut r).unwrap().0, "Skipper");

    r.typed("SCOUT: research a");
    let line = said(&r.typed("scout: research b"));
    assert!(line.starts_with("Job"), "{line}");
    assert_eq!(begun(&mut r).unwrap().0, "Scout");
    assert_eq!(begun(&mut r), None, "it waits for Scout");
    let waits = r.mind.jobs_view(None, "").waits;
    assert_eq!(waits[0].1, "Scout is on another job first.");
}

#[test]
fn a_day_has_only_so_much_money() {
    let mut r = worker(10, "crew-money");
    change(&mut r, "Scout", |m| m.dollars = 1.5);
    let cost = |d| End::new(Stage::Done, "x", Some(d));
    r.typed("research a");
    assert_eq!(begun(&mut r), Some(("Scout".into(), 1.0)));
    // Stopped, so nobody knows what it cost: it counts in full.
    r.typed("stop job");
    r.typed("research b");
    assert_eq!(begun(&mut r), Some(("Scout".into(), 0.5)));
    r.mind.job_ended(2, &cost(0.48));
    // Skipper doesn't step in for one who is out of money.
    let line = said(&r.typed("research c"));
    assert!(
        line.starts_with("Job 3, in line. Scout has used up today's $1.50. It starts tomorrow."),
        "{line}"
    );
    assert_eq!(begun(&mut r), None);
    // Nor does deleting the jobs, or a new name, bring any of it back.
    r.mind.panel_delete_job(1);
    assert_eq!(
        change(&mut r, "Scout", |m| m.name = "Ada".into()),
        "Ada is up to date."
    );
    assert_eq!(begun(&mut r), None);

    // All of them together have a limit too.
    r.typed("skipper: research d");
    assert_eq!(begun(&mut r), Some(("Skipper".into(), 1.0)));
    r.mind.job_ended(4, &cost(3.42));
    r.typed("fix the tap in skipper");
    let (who, dollars) = begun(&mut r).unwrap();
    assert!(who == "Wrench" && (dollars - 0.1).abs() < 1e-9, "{dollars}");
    r.mind.job_ended(5, &cost(0.1));
    let line = said(&r.typed("catch me up on skipper"));
    assert!(line.contains("Today's $5 for jobs is used up."), "{line}");

    r.clock.advance(Duration::from_secs(14 * 3600));
    assert_eq!(begun(&mut r), Some(("Ada".into(), 1.0)));
    assert_eq!(begun(&mut r).unwrap().0, "Ledger");
}

#[test]
fn standing_orders_go_with_that_members_jobs_only() {
    let mut r = worker(10, "crew-orders");
    change(&mut r, "Scout", |m| m.orders = "Prices in dollars.".into());
    r.typed("research a");
    r.typed("research b");
    assert_eq!(r.mind.next_job().unwrap().orders, "Prices in dollars.");
    assert_eq!(r.mind.next_job().unwrap().orders, "");
}

#[test]
fn those_at_work_stand_beside_his_corner() {
    let mut r = worker(10, "crew-beside");
    r.work(1);
    r.typed("research desks");
    r.mind.next_job().unwrap();
    let begun = commands(r.mind.job_begun());
    assert_eq!(beside(&begun), Some(vec![(Paint::Blue, Mood::Thinking)]));
    let his = |c: &BrainCommand| matches!(c, BrainCommand::SetMood { .. });
    assert!(!begun.iter().any(his), "his own face stays as it was");
    let ended = commands(r.mind.job_ended(1, &done("The oak one.")));
    assert_eq!(beside(&ended), Some(vec![(Paint::Blue, Mood::Pleased)]));
    let told = r.work(1);
    assert_eq!(
        question(&told).unwrap().1,
        "Scout is back with the report: desks."
    );
    assert_eq!(beside(&told), Some(vec![]), "gone after half a minute");
}

#[test]
fn other_jobs_are_another_badge_at_once() {
    let mut r = worker(10, "crew-badge");
    r.work(1);
    r.typed("research desks");
    r.mind.next_job().unwrap();
    let badges = |commands: &[BrainCommand]| {
        commands.iter().find_map(|c| match c {
            BrainCommand::Crew { members } => Some(members.iter().map(|h| h.duty).collect()),
            _ => None,
        })
    };
    let begun = commands(r.mind.job_begun());
    assert_eq!(badges(&begun), Some(vec![Duty::Research]));
    let mut scout = r.mind.member("scout").unwrap();
    scout.takes.push(Kind::Fix);
    let told = commands(r.mind.panel_save_member(scout).1);
    assert_eq!(badges(&told), Some(vec![Duty::Several]));
}

#[test]
fn the_crew_is_changed_on_the_panel() {
    let mut r = worker(10, "crew-panel");
    let mut ada = r.mind.member("scout").unwrap();
    ada.id = 0;
    assert_eq!(
        r.mind.panel_save_member(ada.clone()).0,
        "There is a Scout already."
    );
    ada.name = "Ada".into();
    assert_eq!(r.mind.panel_save_member(ada).0, "Ada is in the crew.");
    r.typed("ada: research a");
    r.typed("ada: research b");
    assert_eq!(begun(&mut r).unwrap().0, "Ada");
    let line = said(&r.typed("crew"));
    assert!(line.contains("Ada: job 1, research a\n"), "{line}");
    assert!(line.contains("Used today: $1.00 of $5."), "{line}");

    let id = r.mind.member("Ada").unwrap().id;
    assert_eq!(
        r.mind.panel_let_go(id).0,
        "Ada is on job 1. Stop that first."
    );
    // Renamed at work, and the job knows it.
    change(&mut r, "Ada", |m| m.name = "Bolt".into());
    let view = r.mind.crew_view();
    let bolt = view
        .members
        .iter()
        .find(|m| m.member.name == "Bolt")
        .unwrap();
    assert_eq!((bolt.on.as_ref().unwrap().id, bolt.jobs), (1, 1));
    r.mind.job_ended(1, &done("x"));
    assert_eq!(r.mind.panel_let_go(id).0, "Bolt has left the crew.");
    // What waited for them is for anyone now, and what they did keeps their name.
    assert_eq!(begun(&mut r).unwrap().0, "Scout");
    assert_eq!(r.mind.jobs_view(None, "Bolt").jobs.len(), 1);
}
