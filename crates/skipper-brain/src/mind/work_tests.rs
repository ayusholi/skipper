//! The plan, focus sessions, coming back and the debrief.

use super::*;

impl Rig {
    fn answer(&mut self, asked: &[BrainCommand], yes: bool) -> Vec<BrainCommand> {
        let request_id = confirm(asked).expect("a question");
        self.send(BodyEvent::ConfirmAnswer { request_id, yes })
    }

    fn back(&mut self, work: Work) -> Vec<BrainCommand> {
        self.send(BodyEvent::UserActive {
            seconds: 0,
            idle_seconds: 0,
        });
        self.send(BodyEvent::Back { work })
    }

    fn restart(self, path: &std::path::Path) -> Rig {
        drop(self.mind);
        open_at(path, self.clock)
    }
}

fn open_at(path: &std::path::Path, clock: Arc<FakeClock>) -> Rig {
    let db = crate::db::open(path).unwrap();
    let mind = Mind::new(db, clock.clone(), settings(), 7).unwrap();
    Rig { mind, clock }
}

fn planner(hour: u8) -> Rig {
    let mut r = rig(hour, 0);
    r.mind.settings.ask_for_plan = true;
    r
}

fn said(commands: &[BrainCommand]) -> String {
    lines(commands).join("\n")
}

fn countdowns(commands: &[BrainCommand]) -> Vec<u64> {
    let left = |c: &BrainCommand| match c {
        BrainCommand::Focus { seconds_left } => Some(*seconds_left),
        _ => None,
    };
    commands.iter().filter_map(left).collect()
}

fn performed(commands: &[BrainCommand]) -> Vec<&str> {
    let id = |c: &'_ BrainCommand| match c {
        BrainCommand::Perform { activity, .. } => Some(activity.clone()),
        _ => None,
    };
    let ids: Vec<String> = commands.iter().filter_map(id).collect();
    ["take_post", "stack_cube"]
        .into_iter()
        .filter(|known| ids.iter().any(|i| i == known))
        .collect()
}

#[test]
fn he_asks_for_the_plan_once_a_day_and_takes_the_answer() {
    let mut r = planner(9);
    assert!(confirm(&r.work(0)).is_none());
    let asked = r.work(2);
    let prompt = r.answer(&asked, true);
    assert!(
        matches!(&prompt[..], [BrainCommand::Prompt { request_id, .. }]
            if Some(request_id) == confirm(&asked).as_ref()),
        "{prompt:?}"
    );
    let reply = said(&r.typed("Q4 report, call the bank"));
    assert!(
        reply.contains("1. Q4 report (main)\n2. call the bank"),
        "{reply}"
    );
    // Said once: the next odd line is just not understood.
    r.typed("blah blah");
    assert_eq!(r.mind.open_tasks_for_test(), ["Q4 report", "call the bank"]);
    assert!(confirm(&r.work(30)).is_none(), "asked already");
    // The next morning it comes with what's still open.
    r.pass(23 * 60);
    let again = r.work(2);
    assert!(
        said(&again).contains("Still open: Q4 report, call the bank."),
        "{again:?}"
    );
}

#[test]
fn not_today_and_no_answer_leave_him_quiet_and_commands_still_work() {
    let mut r = planner(9);
    let asked = r.work(2);
    assert!(lines(&r.answer(&asked, false)).is_empty());
    assert!(confirm(&r.work(40)).is_none());

    let mut r = planner(9);
    let asked = r.work(2);
    r.answer(&asked, true);
    // A command is a command, even while he waits for the plan.
    assert!(said(&r.typed("timer 10m")).contains("10m timer"));
    r.pass(6);
    r.typed("much later, nonsense");
    assert!(r.mind.open_tasks_for_test().is_empty());
}

#[test]
fn no_plan_question_in_the_evening_in_quiet_or_away() {
    assert!(confirm(&planner(18).work(5)).is_none());
    let mut quiet = planner(9);
    quiet.send(BodyEvent::QuietChanged { quiet: true });
    assert!(confirm(&quiet.work(5)).is_none());
    let mut away = planner(9);
    away.send(BodyEvent::UserIdle { seconds: 120 });
    assert!(confirm(&away.pass(5)).is_none());
}

#[test]
fn five_tasks_are_cut_to_four_and_he_says_so() {
    let mut r = rig(10, 0);
    let reply = said(&r.typed("plan a1, b2, c3, d4, e5, f6"));
    assert_eq!(r.mind.open_tasks_for_test().len(), 4);
    assert!(reply.contains("Left off: e5, f6."), "{reply}");
}

#[test]
fn a_focus_session_holds_everything_but_reminders_then_asks() {
    let mut r = rig(10, 0);
    r.typed("plan report, gym");
    r.work(20);
    r.typed("remind me in 10m to breathe");
    let start = r.typed("focus 45m");
    assert_eq!(countdowns(&start), [2700]);
    assert_eq!(performed(&start), ["take_post"]);
    assert!(said(&start).contains("report"), "{start:?}");
    assert!(
        commands(r.mind.mail_checked(found(vec![invoice()], &[]))).is_empty(),
        "mail is held"
    );
    assert!(confirm(&r.send(app_idle())).is_none());

    let during = r.work(44);
    assert!(
        lines(&during).iter().all(|l| l.contains("breathe")),
        "{during:?}"
    );
    assert_eq!(lines(&during).len(), 1, "the reminder rings");
    assert!(
        !during.iter().any(|c| matches!(
            c,
            BrainCommand::Perform { .. } | BrainCommand::Nudge { .. } | BrainCommand::Mail { .. }
        )),
        "{during:?}"
    );
    assert_eq!(said(&r.click()), "1 minute left on report.");

    r.send(BodyEvent::BubbleClicked {
        id: Some("reminder-1".into()),
    });
    let over = r.work(1);
    assert_eq!(countdowns(&over), [0]);
    assert!(
        over.contains(&BrainCommand::Mail {
            waiting: true,
            chime: true
        }),
        "{over:?}"
    );
    assert!(said(&over).contains("report"), "{over:?}");
    let done = r.answer(&over, true);
    assert!(said(&done).contains("Next: gym."), "{done:?}");
    assert_eq!(performed(&done), ["stack_cube"]);
    assert_eq!(r.mind.open_tasks_for_test(), ["gym"]);
}

#[test]
fn not_done_stays_open_and_stop_asks_at_once() {
    let mut r = rig(10, 0);
    r.typed("focus 45m on tax return");
    r.work(5);
    let stopped = r.typed("stop");
    assert_eq!(countdowns(&stopped), [0]);
    let no = r.answer(&stopped, false);
    assert!(said(&no).contains("tax return stays open"), "{no:?}");
    assert_eq!(r.mind.open_tasks_for_test(), ["tax return"]);
    assert!(said(&r.typed("stop")).contains("No focus session"));
    assert!(said(&r.typed("debrief")).contains("Focused: 5m."));
}

#[test]
fn done_during_a_session_ends_it() {
    let mut r = rig(10, 0);
    r.typed("plan report, gym");
    r.typed("focus 30m on gym");
    let done = r.typed("done");
    assert_eq!(countdowns(&done), [0]);
    assert_eq!(performed(&done), ["stack_cube"]);
    assert!(confirm(&r.work(35)).is_none(), "nothing left to ask");
    assert_eq!(r.mind.open_tasks_for_test(), ["report"]);
}

#[test]
fn an_unclear_done_or_focus_changes_nothing() {
    let mut r = rig(10, 0);
    r.typed("plan tax report, Q4 report");
    assert!(said(&r.typed("done report")).contains("That could be tax report, Q4 report."));
    assert!(said(&r.typed("done")).contains("Which one?"));
    assert!(said(&r.typed("done 9")).contains("No open task matches 9."));
    assert!(countdowns(&r.typed("focus on report")).is_empty());
    assert_eq!(r.mind.open_tasks_for_test().len(), 2);
    r.typed("drop 1");
    assert_eq!(r.mind.open_tasks_for_test(), ["Q4 report"]);
}

#[test]
fn dropping_the_task_in_hand_ends_the_session() {
    let mut r = rig(10, 0);
    r.typed("focus 30m on report");
    assert_eq!(countdowns(&r.typed("drop report")), [0]);
    assert!(confirm(&r.work(35)).is_none());
}

#[test]
fn a_session_survives_a_restart() {
    let path = crate::test_dir("mind-focus").join("brain.db");
    let mut r = open_at(&path, Arc::new(FakeClock::at(2026, 12, 8, 10, 0)));
    r.mind.connected(BODY);
    r.typed("focus 45m on report");
    r.work(15);
    let mut r = r.restart(&path);
    assert_eq!(countdowns(&commands(r.mind.connected(BODY))), [1800]);
    // Off until it was over, but not for long: he still asks.
    r.clock.advance(Duration::from_secs(40 * 60));
    let mut r = r.restart(&path);
    assert!(countdowns(&commands(r.mind.connected(BODY))).is_empty());
    assert!(said(&r.work(1)).contains("report"));

    r.typed("focus 10m on report");
    r.clock.advance(Duration::from_secs(5 * 3600));
    let mut r = r.restart(&path);
    r.mind.connected(BODY);
    assert!(lines(&r.work(2)).is_empty(), "too long ago to ask");
    assert!(said(&r.typed("debrief")).contains("Focused: 55m."));
}

#[test]
fn he_waits_for_someone_to_be_there_before_asking() {
    let mut r = rig(10, 0);
    r.typed("focus 10m on report");
    r.pass(8);
    r.send(BodyEvent::UserIdle { seconds: 400 });
    let over = r.pass(3);
    assert_eq!(countdowns(&over), [0]);
    assert!(confirm(&over).is_none());
    assert!(confirm(&r.work(1)).is_some());
}

#[test]
fn a_session_started_in_quiet_hours_works_as_usual() {
    let mut r = rig(23, 30);
    let begun = r.typed("focus 45m on report");
    let asked = |c: &BrainCommand| matches!(c, BrainCommand::Perform { asked: true, .. });
    assert!(begun.iter().any(asked), "{begun:?}");
    let over = r.work(46);
    assert!(confirm(&over).is_some(), "{over:?}");
    assert!(r.answer(&over, true).iter().any(asked));
}

#[test]
fn the_length_is_capped_and_an_old_line_does_not_start_one() {
    let mut r = rig(10, 0);
    let long = r.typed("focus 9h");
    assert_eq!(countdowns(&long), [3 * 3600]);
    assert!(said(&long).contains("Three hours is the limit."));
    let mut r = rig(10, 0);
    let late = r.send(BodyEvent::UserText {
        text: "focus 45m".into(),
        age_seconds: 600,
    });
    assert!(countdowns(&late).is_empty() && said(&late).contains("late"));
}

#[test]
fn back_from_a_break_he_says_where_you_were() {
    let mut r = rig(10, 0);
    assert!(lines(&r.back(Work::default())).is_empty(), "nothing to say");
    r.typed("plan report, gym");
    let line = said(&r.back(repo(20)));
    assert!(
        line.contains("report") && line.contains("skipper"),
        "{line}"
    );
    r.pass(10);
    assert!(lines(&r.back(repo(20))).is_empty(), "said it lately");
    r.pass(30);
    // The task last worked on, rather than the main one.
    r.typed("focus 5m on gym");
    assert_eq!(said(&r.back(repo(20))), "5 minutes left on gym.");
    r.typed("stop nagging about greetings");
    r.pass(60);
    assert!(lines(&r.back(repo(20))).is_empty(), "muted");
}

#[test]
fn the_debrief_comes_once_in_the_evening_with_the_facts() {
    let mut r = rig(20, 0);
    r.typed("plan report, gym");
    r.typed("done gym");
    let before = r.work(55);
    assert!(!said(&before).contains("Carried over"), "{before:?}");
    let evening = r.work(10);
    let line = said(&evening);
    assert!(line.contains("Done: gym.\nCarried over: report."), "{line}");
    assert!(!said(&r.work(30)).contains("Carried over"), "once");
    let mut idle_day = rig(21, 0);
    assert!(lines(&idle_day.work(5)).is_empty(), "nothing to report");
    assert!(said(&idle_day.typed("debrief")).contains("Nothing to report"));
}

#[test]
fn the_debrief_does_not_talk_over_a_finished_task() {
    let mut r = rig(20, 30);
    r.typed("focus 45m on report");
    let over = r.work(46);
    let done = r.answer(&over, true);
    assert!(said(&done).contains("report"));
    let mut next = Vec::new();
    for _ in 0..50 {
        r.clock.advance(Duration::from_secs(1));
        next.extend(commands(r.mind.tick()));
    }
    assert!(lines(&next).is_empty(), "{next:?}");
    assert!(said(&r.work(2)).contains("Done: report."));
    // A plan made this late isn't summed up a minute later.
    let mut late = rig(21, 30);
    late.typed("plan report");
    assert!(lines(&late.work(10)).is_empty());
}

#[test]
fn a_break_waits_for_a_pause_but_not_for_ever() {
    let busy = |r: &mut Rig, minutes: u64| {
        let mut all = Vec::new();
        for _ in 0..minutes * 4 {
            r.clock.advance(Duration::from_secs(15));
            all.extend(r.send(BodyEvent::UserActive {
                seconds: 60,
                idle_seconds: 1,
            }));
        }
        lines(&all).len()
    };
    let mut r = rig(9, 0);
    assert_eq!(busy(&mut r, 58), 0);
    assert_eq!(busy(&mut r, 4), 1, "ten minutes is enough waiting");
    let mut r = rig(9, 0);
    assert_eq!(busy(&mut r, 52), 0);
    assert_eq!(lines(&r.work(1)).len(), 1, "a pause");
}

fn mail_of(id: &str, subject: &str) -> Mail {
    Mail {
        id: id.into(),
        sender: "Priya".into(),
        subject: subject.into(),
        arrived: 1,
    }
}

#[test]
fn tasks_found_in_mail_are_only_added_on_a_yes() {
    let mut r = rig(10, 0);
    let news = vec![
        mail_of("a", "Invoice 204 is due"),
        mail_of("b", "Weekly digest"),
    ];
    r.mind.mail_checked(found(news, &[]));
    assert!(r.mind.open_tasks_for_test().is_empty());
    // He tells of the mail first, and asks once that's done.
    assert!(confirm(&r.work(1)).is_none());
    r.send(BodyEvent::RobotClicked);
    let asked = r.work(3);
    let added = r.answer(&asked, true);
    assert!(
        said(&added).contains("1. Invoice 204 is due (Priya)"),
        "{added:?}"
    );
    assert_eq!(r.mind.open_tasks_for_test().len(), 1);
    assert!(said(&r.typed("pending")).contains("nothing new"));

    // A no is remembered.
    let news = vec![mail_of("c", "Reply needed: lunch")];
    r.mind.mail_checked(found(news, &[]));
    let asked = r.typed("pending");
    r.answer(&asked, false);
    assert_eq!(r.mind.open_tasks_for_test().len(), 1);
    assert!(said(&r.typed("pending")).contains("nothing new"));
}

/// 8 December 2026 is a Tuesday.
#[test]
fn due_days_are_understood_and_shown() {
    let mut r = rig(10, 0);
    assert!(said(&r.typed("add pay rent by friday")).contains("pay rent, due Friday."));
    assert!(said(&r.typed("i need to call mum tomorrow")).contains("call mum, due tomorrow."));
    r.typed("add ship it by tuesday");
    r.typed("add taxes by 2026-12-25");
    r.typed("add odd by 2026-13-45");
    let list = said(&r.typed("tasks"));
    assert!(
        list.starts_with(
            "1. ship it (main), due today\n2. call mum, due tomorrow\n3. pay rent, due Friday\n\
             4. taxes, due 25 Dec\n5. odd by 2026-13-45"
        ),
        "{list}"
    );
    r.pass(24 * 60);
    assert!(said(&r.typed("tasks")).contains("ship it (main), overdue"));
}

#[test]
fn screen_time_is_counted_unless_switched_off() {
    let spans = || {
        let span = |app: &str, minutes: u64| skipper_protocol::AppTime {
            // 09:00 on 8 December 2026.
            hour: 1_796_720_400,
            app: app.into(),
            millis: minutes * 60_000,
            switches: 3,
        };
        BodyEvent::Usage {
            spans: vec![span("Code", 40), span("Brave", 15)],
            front: None,
        }
    };
    let mut r = rig(10, 0);
    r.send(spans());
    let today = said(&r.typed("today"));
    assert!(
        today.starts_with("55m at the screen today.\nCode 40m, Brave 15m."),
        "{today}"
    );
    assert!(today.contains("6 times"));
    let week = said(&r.typed("week"));
    assert!(
        week.contains("55m a day") && week.contains("Too early"),
        "{week}"
    );
    assert!(said(&r.typed("debrief")).contains("Screen: 55m: Code 40m, Brave 15m."));

    let mut off = rig(10, 0);
    off.mind.settings.track_apps = false;
    off.send(spans());
    assert!(said(&off.typed("today")).contains("Screen time is off"));
    assert!(off.mind.used_for_test() == 0);
}
