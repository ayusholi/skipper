//! The control panel's side of the mind.

use super::panel::TRIED;
use super::*;

fn view(r: &mut Rig) -> View {
    r.mind.view()
}

fn deeds(r: &mut Rig) -> Vec<(String, String)> {
    let log = view(r).log;
    log.into_iter().map(|(_, what, why)| (what, why)).collect()
}

fn code(commands: &[BrainCommand]) -> String {
    let url = commands.iter().find_map(|c| match c {
        BrainCommand::RunAction {
            action: Action::OpenUrl { url },
            ..
        } => Some(url.clone()),
        _ => None,
    });
    let url = url.expect("the page is opened");
    let (page, code) = url.split_once("?code=").expect("a code");
    assert_eq!(page, "http://127.0.0.1:47800/panel");
    code.to_string()
}

#[test]
fn a_code_works_once_and_only_while_fresh() {
    let mut r = rig(10, 0);
    let first = code(&r.typed("panel"));
    assert!(!r.mind.redeem_panel_code("guess"));
    assert!(
        r.mind.redeem_panel_code(&first),
        "a wrong guess spoils nothing"
    );
    assert!(!r.mind.redeem_panel_code(&first));
    let old = code(&r.typed("panel"));
    let new = code(&r.typed("open the control panel"));
    assert!(!r.mind.redeem_panel_code(&old), "replaced");
    r.clock.advance(Duration::from_secs(61));
    assert!(!r.mind.redeem_panel_code(&new), "too late");
}

#[test]
fn it_shows_tasks_focus_and_the_reason() {
    let mut r = rig(10, 0);
    r.typed("plan report, call the bank by tomorrow");
    r.typed("focus 30m on report");
    r.clock.advance(Duration::from_secs(60));
    let v = view(&mut r);
    assert_eq!(v.doing, "Standing by while you focus");
    assert_eq!(v.why, "29 minutes left on report.");
    let shown: Vec<_> = v.tasks.iter().map(|t| (&*t.text, &*t.note)).collect();
    assert_eq!(
        shown,
        [("report", "in hand"), ("call the bank", "due tomorrow")]
    );
    let focus = v.focus.expect("a session");
    assert_eq!(
        (focus.seconds_left, focus.task.as_deref()),
        (29 * 60, Some("report"))
    );
    assert_eq!(v.log[0].0, "10:00");
    assert_eq!(v.log[0].1, "Took post by your work");
    assert_eq!(v.log[0].2, "You started 30m of focus on report.");
}

#[test]
fn ticking_goes_by_the_task_not_its_place() {
    let mut r = rig(10, 0);
    r.typed("plan a, b, c");
    let b = view(&mut r).tasks[1].id;
    r.typed("done a");
    let (said, out) = r.mind.panel_done(b);
    assert!(said.contains('b'), "{said}");
    assert!(!out.is_empty(), "he celebrates");
    let v = view(&mut r);
    assert_eq!(v.tasks.len(), 1);
    assert_eq!(v.done.len(), 2);
    assert_eq!(r.mind.panel_done(b).0, "That one is no longer open.");
    r.mind.panel_reopen(b);
    assert_eq!(view(&mut r).tasks.len(), 2);
}

#[test]
fn typed_on_the_panel_is_typed_to_him() {
    let mut r = rig(10, 0);
    let (said, out) = r.mind.panel_said("add water the plant");
    assert_eq!(said, "On the list: water the plant.");
    assert_eq!(lines(&commands(out)), [said]);
}

#[test]
fn with_no_robot_tasks_work_and_the_rest_says_why() {
    let mut r = rig(10, 0);
    r.mind.disconnected(BODY);
    assert_eq!(r.mind.panel_said("add x").0, "On the list: x.");
    for text in ["open firefox", "close firefox", "quiet", "panel"] {
        let (said, out) = r.mind.panel_said(text);
        assert_eq!(said, "The robot has to be running for that.", "{text}");
        assert!(out.is_empty());
    }
    let id = view(&mut r).tasks[0].id;
    r.mind.panel_done(id);
    let v = view(&mut r);
    assert_eq!((v.connected, v.done.len()), (false, 1));
    assert_eq!(v.doing, "Not on your screen");
    // The stand-in leaves nothing behind.
    assert_eq!(r.mind.devices.len(), 1);
}

/// How many activities he's sent on in two hours with the user away for a while.
fn rounds(r: &mut Rig) -> usize {
    let mut n = 0;
    for _ in 0..2 * 60 * 12 {
        r.clock.advance(Duration::from_secs(5));
        for c in commands(r.mind.tick()) {
            if let BrainCommand::Perform { activity, .. } = c {
                n += 1;
                r.send(BodyEvent::ActivityEnded {
                    activity,
                    outcome: Outcome::Done,
                });
            }
        }
    }
    n
}

#[test]
fn the_activity_dial_runs_from_still_to_restless() {
    let at = |level: u8| {
        let mut r = rig(10, 0);
        r.typed(&format!("activity {level}"));
        rounds(&mut r)
    };
    let (still, calm, restless) = (at(0), at(1), at(3));
    assert_eq!(still, 0);
    assert!(calm > 0 && restless > calm, "{calm}, {restless}");
}

#[test]
fn activities_are_logged_with_a_reason_once_done() {
    let mut r = rig(10, 0);
    assert!(rounds(&mut r) > 0);
    let all = deeds(&mut r);
    assert!(!all.is_empty());
    for (what, why) in all {
        assert!(!what.is_empty() && !what.contains('_'), "{what}");
        assert!(why.ends_with('.'), "{why}");
    }
}

#[test]
fn every_activity_has_a_name_for_the_log() {
    let routine = Routine::builtin(1);
    for id in routine.ids() {
        assert!(!routine.get(id).unwrap().doing.is_empty(), "{id}");
    }
}

#[test]
fn the_talk_dial_hushes_him_and_adds_remarks() {
    let mut r = rig(10, 0);
    r.typed("add report");
    assert_eq!(r.mind.remark(), None, "as he always was");
    r.typed("talk 0");
    assert_eq!(r.mind.remark(), None);
    assert!(r.mind.muted(Topic::Greetings) && r.mind.muted(Topic::Apps));
    assert!(!r.mind.muted(Topic::Breaks), "breaks are for his health");
    r.typed("talk 3");
    assert!(!r.mind.muted(Topic::Greetings));
    let said: Vec<_> = (0..200)
        .filter_map(|_| r.mind.remark())
        .map(|r| r.fixed)
        .collect();
    assert!(
        (50..150).contains(&said.len()),
        "about half: {}",
        said.len()
    );
    assert_eq!(said[0], "Still open: report.");
}

#[test]
fn the_same_deed_again_and_again_is_logged_once_an_hour() {
    let mut r = rig(10, 0);
    for _ in 0..5 {
        r.mind.deed("Held back a break nudge", "You were typing.");
        r.clock.advance(Duration::from_secs(600));
    }
    assert_eq!(deeds(&mut r).len(), 1);
    r.mind
        .deed("Held back a break nudge", "A focus session is on.");
    r.clock.advance(Duration::from_secs(3600));
    r.mind
        .deed("Held back a break nudge", "A focus session is on.");
    r.mind.deed("Said hello", "He had just started.");
    assert_eq!(deeds(&mut r).len(), 4);
}

#[test]
fn old_deeds_go_and_the_log_is_todays() {
    let mut r = rig(10, 0);
    r.mind.deed("Said hello", "He had just started.");
    r.clock.advance(Duration::from_secs(24 * 3600));
    assert!(deeds(&mut r).is_empty());
    let kept = |r: &Rig| -> i64 {
        let count = "SELECT count(*) FROM deeds";
        r.mind.db.query_row(count, [], |row| row.get(0)).unwrap()
    };
    r.mind.save();
    assert_eq!(kept(&r), 1);
    r.clock.advance(Duration::from_secs(30 * 24 * 3600));
    r.mind.save();
    assert_eq!(kept(&r), 0);
}

// ---- the guide --------------------------------------------------------------

/// Every value under `key` in the guide, such as each command it shows.
fn in_guide(key: &str) -> Vec<String> {
    let guide = include_str!("../../assets/panel/guide.json");
    let topics: Vec<serde_json::Value> = serde_json::from_str(guide).unwrap();
    let things = topics.iter().flat_map(|t| t["things"].as_array().unwrap());
    let values = things.filter_map(|t| t[key].as_str());
    values.map(String::from).collect()
}

#[test]
fn the_guide_shows_every_command_and_nothing_he_does_not_know() {
    use skipper_protocol::command::{Command, parse};
    let kind = |text: &str| std::mem::discriminant(&parse(text));
    let said = in_guide("say");
    let unknown: Vec<_> = said
        .iter()
        .filter(|s| parse(s) == Command::Unknown)
        .collect();
    assert_eq!(unknown, ["what should I do first today?"], "only the chat");

    let shown: Vec<_> = said.iter().map(|s| kind(s)).collect();
    let readme = include_str!("../../../../README.md");
    let (_, commands) = readme.split_once("\n## Commands\n").unwrap();
    let (commands, _) = commands.split_once("\n## ").unwrap();
    let rows = commands.lines().filter(|l| l.starts_with("| `"));
    let typed = rows.flat_map(|l| l.split('|').nth(1).unwrap().split('`').skip(1).step_by(2));
    let mut checked = 0;
    for text in typed {
        assert!(shown.contains(&kind(text)), "`{text}` isn't in the guide");
        checked += 1;
    }
    assert!(checked > 40, "the README's table was read: {checked}");
}

#[test]
fn the_guide_has_a_button_for_every_activity_that_needs_no_cause() {
    let r = rig(10, 0);
    let mut shown = in_guide("do");
    // These follow from what the user did, and would show something untrue.
    shown.extend(["take_post", "stack_cube", "clear_corner", "paint"].map(String::from));
    shown.sort();
    let mut known: Vec<_> = r.mind.routine.ids().map(String::from).collect();
    known.sort();
    assert_eq!(shown, known);
}

#[test]
fn trying_an_activity_has_him_do_it_once_and_says_so_if_he_cannot() {
    let mut r = rig(10, 0);
    let (said, out) = r.mind.panel_perform("tiny_jump");
    assert_eq!(said, "Hopping. Look at your screen.");
    let sent = commands(out);
    let hop = |c: &BrainCommand| matches!(c, BrainCommand::Perform { activity, asked: true, .. } if activity == "tiny_jump");
    assert!(sent.len() == 1 && hop(&sent[0]), "{sent:?}");
    let v = view(&mut r);
    assert_eq!((&*v.doing, &*v.why), ("Hopping", TRIED));

    let (said, out) = r.mind.panel_perform("yawn");
    assert!(said.starts_with("One thing at a time") && out.is_empty());
    let ended = |outcome| BodyEvent::ActivityEnded {
        activity: "tiny_jump".into(),
        outcome,
    };
    r.send(ended(Outcome::Done));
    assert_eq!(deeds(&mut r)[0], ("Hopping".into(), TRIED.into()));

    let before = view(&mut r).said.0;
    r.mind.panel_perform("tiny_jump");
    r.send(ended(Outcome::Skipped));
    let (count, sorry) = view(&mut r).said;
    assert!(
        count == before + 1 && sorry.starts_with("I couldn't"),
        "{sorry}"
    );

    assert_eq!(r.mind.panel_perform("rm -rf").0, "I don't know that one.");
    r.typed("focus 30m");
    let (said, out) = r.mind.panel_perform("yawn");
    assert!(
        !said.is_empty() && out.is_empty(),
        "not during focus: {said}"
    );
    r.mind.disconnected(BODY);
    let (said, out) = r.mind.panel_perform("yawn");
    assert_eq!(said, "The robot has to be running for that.");
    assert!(out.is_empty());
}
