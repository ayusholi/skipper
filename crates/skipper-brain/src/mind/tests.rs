use std::sync::Arc;
use std::time::Duration;

use skipper_protocol::{Action, BodyEvent, BrainCommand, Mood, Repo, Work};

use super::*;
use crate::clock::FakeClock;
use crate::gmail::{Check, Mail};
use crate::persona::bank::Bank;
use crate::persona::event::Event;

const BODY: &str = "laptop";

struct Rig {
    mind: Mind,
    clock: Arc<FakeClock>,
}

/// The defaults, minus the question about the day's plan (see `work_tests`).
fn settings() -> Settings {
    Settings {
        ask_for_plan: false,
        ..Settings::default()
    }
}

/// A brain at the given UTC hour, with a laptop connected.
fn rig(hour: u8, minute: u8) -> Rig {
    let clock = Arc::new(FakeClock::at(2026, 12, 8, hour, minute));
    let mut mind = Mind::new(
        crate::db::open_in_memory().unwrap(),
        clock.clone(),
        settings(),
        7,
    )
    .unwrap();
    // The question of the day has its own tests, in `day_tests`.
    let never = Timestamp::from_second(4_000_000_000).unwrap();
    relationship::mute(&mind.db, Topic::Questions, never).unwrap();
    mind.connected(BODY);
    Rig { mind, clock }
}

impl Rig {
    fn send(&mut self, event: BodyEvent) -> Vec<BrainCommand> {
        commands(self.mind.event(BODY, event))
    }

    fn typed(&mut self, text: &str) -> Vec<BrainCommand> {
        self.send(BodyEvent::UserText {
            text: text.into(),
            age_seconds: 0,
        })
    }

    fn pass(&mut self, minutes: u64) -> Vec<BrainCommand> {
        self.clock.advance(Duration::from_secs(minutes * 60));
        commands(self.mind.tick())
    }

    /// At the keyboard for `minutes`, one reading every 15 s, each in a short pause.
    fn work(&mut self, minutes: u64) -> Vec<BrainCommand> {
        let mut all = Vec::new();
        for _ in 0..minutes * 4 {
            self.clock.advance(Duration::from_secs(15));
            all.extend(self.send(BodyEvent::UserActive {
                seconds: 60,
                idle_seconds: 10,
            }));
            all.extend(commands(self.mind.tick()));
        }
        all
    }

    /// Six minutes away from the keys.
    fn rest(&mut self) {
        self.clock.advance(Duration::from_secs(6 * 60));
        self.send(BodyEvent::UserIdle { seconds: 360 });
    }

    fn click(&mut self) -> Vec<BrainCommand> {
        self.clock.advance(Duration::from_secs(10));
        self.send(BodyEvent::RobotClicked)
    }
}

fn commands(out: Vec<Out>) -> Vec<BrainCommand> {
    out.into_iter()
        .inspect(|o| assert_eq!(o.to, BODY))
        .map(|o| o.command)
        .collect()
}

fn lines(commands: &[BrainCommand]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|c| match c {
            BrainCommand::Say { text, .. } | BrainCommand::AskConfirm { text, .. } => {
                Some(text.clone())
            }
            _ => None,
        })
        .collect()
}

/// Is `line` one of these templates with its blanks filled in?
fn from(templates: &[String], line: &str) -> bool {
    templates.iter().any(|t| {
        let mut rest = line;
        let mut parts = t.split('{').enumerate();
        parts.all(|(i, part)| {
            let literal = if i == 0 {
                part
            } else {
                part.split_once('}').map_or("", |p| p.1)
            };
            match rest.find(literal) {
                Some(at) if i > 0 || at == 0 => {
                    rest = &rest[at + literal.len()..];
                    true
                }
                _ => false,
            }
        })
    })
}

fn app_idle() -> BodyEvent {
    BodyEvent::AppIdle {
        window_id: 7,
        wm_class: "org.gimp.Gimp".into(),
        title: "untitled".into(),
        pid: Some(1),
        idle_minutes: 25,
        memory_mb: 640,
        windows: 1,
    }
}

fn awake() -> BodyEvent {
    awake_in(Work::default())
}

fn awake_in(work: Work) -> BodyEvent {
    BodyEvent::Awake { work }
}

fn repo(minutes_ago: u64) -> Work {
    Work {
        repo: Some(Repo {
            name: "skipper".into(),
            branch: Some("main".into()),
            last_commit: Some("fix: nudge uses a fresh pointer".into()),
            minutes_ago,
        }),
        app: Some("Code".into()),
    }
}

fn idle_app(minutes: u64, mb: u64) -> BodyEvent {
    let mut event = app_idle();
    if let BodyEvent::AppIdle {
        idle_minutes,
        memory_mb,
        ..
    } = &mut event
    {
        *idle_minutes = minutes;
        *memory_mb = mb;
    }
    event
}

fn confirm(commands: &[BrainCommand]) -> Option<String> {
    commands.iter().find_map(|c| match c {
        BrainCommand::AskConfirm { request_id, .. } => Some(request_id.clone()),
        _ => None,
    })
}

// ---- the three asked for ----------------------------------------------------

#[test]
fn three_ignored_break_nudges_raise_irritation_and_change_the_lines() {
    let bank = Bank::builtin();
    let plain = bank.lines(Event::BreakNudge, 2);
    let sharp = bank.sharp(Event::BreakNudge);
    let mut r = rig(9, 0);
    let before = r.mind.mood().irritation;

    // One in each stretch, 10 minutes later each time, and ignored 15 minutes later.
    let mut said = Vec::new();
    for minutes in [51, 61, 71] {
        let nudge = lines(&r.work(minutes));
        assert_eq!(nudge.len(), 1, "after {minutes}: {nudge:?}");
        said.extend(nudge);
        assert!(lines(&r.work(16)).is_empty());
        r.rest();
    }
    assert!(from(plain, &said[0]), "calm: {said:?}");
    let after = r.mind.mood().irritation;
    assert!(after > before + 0.2, "{before} -> {after}");
    assert_eq!(r.mind.tally(NudgeKind::Break), (0, 3));
    // Three close together, as they used to be, still sharpen him.
    for _ in 0..3 {
        r.mind
            .persona
            .appraise(Appraisal::BreakNudgeIgnored, r.mind.now());
    }
    let fourth = lines(&r.work(82));
    assert!(from(sharp, &fourth[0]), "irritated: {fourth:?}");
}

#[test]
fn a_break_that_was_taken_brings_the_next_one_forward_again() {
    let mut r = rig(9, 0);
    r.work(51);
    r.work(16);
    assert_eq!(r.mind.break_after(), 60, "ignored");
    r.rest();
    assert!(lines(&r.work(58)).is_empty());
    assert_eq!(lines(&r.work(3)).len(), 1);
    r.rest();
    assert_eq!(r.mind.break_after(), 50, "taken");
    for _ in 0..9 {
        r.mind.suit_breaks(false);
    }
    assert_eq!(r.mind.break_after(), 90, "never later than this");
    r.mind.settings.break_after_minutes = 0;
    assert_eq!(r.mind.break_after(), 0, "off is off");
    let logged = "SELECT count(*), sum(accepted) FROM nudge_log WHERE kind = 'break' AND at > 0";
    let row = |r: &rusqlite::Row<'_>| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?));
    assert_eq!(r.mind.db.query_row(logged, [], row).unwrap(), (2, 1));
}

#[test]
fn quiet_hours_suppress_everything_except_reminders() {
    let mut r = rig(22, 0);
    r.typed("remind me in 90m to lock the door");
    r.pass(61); // 23:01
    assert!(lines(&r.click()).is_empty());
    assert!(lines(&r.send(awake())).is_empty());
    assert!(confirm(&r.send(app_idle())).is_none());
    // Two hours at the keys, late at night: a face at most.
    let worked = r.work(28);
    assert!(
        lines(&worked).iter().all(|l| l.contains("lock the door")),
        "{worked:?}"
    );
    let all = r.pass(30);
    assert!(
        worked.iter().chain(&all).any(|c| matches!(
            c,
            BrainCommand::Say { sticky: true, text, .. } if text.contains("lock the door")
        )),
        "the reminder must get through"
    );
    let more = r.work(60);
    assert!(lines(&more).is_empty(), "{more:?}");
}

#[test]
fn stand_down_is_as_quiet() {
    let mut r = rig(10, 0);
    r.send(BodyEvent::QuietChanged { quiet: true });
    assert!(lines(&r.click()).is_empty());
    assert!(lines(&r.work(60)).is_empty());
    assert!(confirm(&r.send(app_idle())).is_none());
    r.typed("timer 1m");
    assert!(!lines(&r.pass(2)).is_empty());
}

#[test]
fn a_muted_topic_stays_silent_until_it_expires() {
    let mut r = rig(9, 0);
    let reply = lines(&r.typed("stop nagging about breaks for 2 days"));
    assert_eq!(reply.len(), 1);
    assert!(lines(&r.work(60)).is_empty(), "muted today");
    // Other topics still work.
    assert!(confirm(&r.send(app_idle())).is_some());
    r.pass(24 * 60);
    assert!(lines(&r.work(60)).is_empty(), "muted tomorrow");
    r.pass(24 * 60);
    assert_eq!(lines(&r.work(60)).len(), 1, "expired");
}

// ---- the rest ---------------------------------------------------------------

#[test]
fn nothing_is_closed_without_a_yes() {
    let mut r = rig(10, 0);
    let asked = r.send(app_idle());
    let id = confirm(&asked).expect("a question");
    assert!(lines(&asked)[0].contains("Gimp") && lines(&asked)[0].contains("640"));
    assert!(
        !asked
            .iter()
            .any(|c| matches!(c, BrainCommand::RunAction { .. }))
    );
    // An answer to something never asked does nothing.
    assert!(
        r.send(BodyEvent::ConfirmAnswer {
            request_id: "made-up".into(),
            yes: true
        })
        .is_empty()
    );
    let yes = r.send(BodyEvent::ConfirmAnswer {
        request_id: id.clone(),
        yes: true,
    });
    assert!(yes.contains(&BrainCommand::RunAction {
        request_id: id.clone(),
        action: Action::CloseWindow { window_id: 7 },
    }));
    // The same yes can't be spent twice.
    assert!(
        r.send(BodyEvent::ConfirmAnswer {
            request_id: id.clone(),
            yes: true
        })
        .is_empty()
    );
    let done = r.send(BodyEvent::ActionResult {
        request_id: id,
        ok: true,
        detail: None,
    });
    assert!(lines(&done)[0].contains("Gimp"), "{done:?}");
}

#[test]
fn it_says_which_window_when_there_are_several() {
    let mut r = rig(10, 0);
    let mut event = app_idle();
    if let BodyEvent::AppIdle { windows, .. } = &mut event {
        *windows = 3;
    }
    let said = lines(&r.send(event));
    assert!(said[0].contains("3 windows"), "{said:?}");
}

#[test]
fn a_no_is_remembered_and_costs_trust() {
    let mut r = rig(10, 0);
    let before = (r.mind.trust(), r.mind.mood().pride);
    let id = confirm(&r.send(app_idle())).unwrap();
    let no = r.send(BodyEvent::ConfirmAnswer {
        request_id: id,
        yes: false,
    });
    assert!(
        !no.iter()
            .any(|c| matches!(c, BrainCommand::RunAction { .. }))
    );
    assert_eq!(r.mind.tally(NudgeKind::App), (0, 1));
    assert!(r.mind.trust() < before.0);
    r.pass(61);
    let id = confirm(&r.send(app_idle())).unwrap();
    r.send(BodyEvent::ConfirmAnswer {
        request_id: id,
        yes: true,
    });
    assert_eq!(r.mind.tally(NudgeKind::App), (1, 1));
    assert!(r.mind.mood().pride > before.1);
}

#[test]
fn a_break_taken_counts_as_accepted() {
    let mut r = rig(9, 0);
    r.work(51);
    r.clock.advance(Duration::from_secs(6 * 60));
    r.send(BodyEvent::UserIdle { seconds: 360 });
    assert_eq!(r.mind.tally(NudgeKind::Break), (1, 0));
}

#[test]
fn thanks_makes_him_pleased_with_himself() {
    let mut r = rig(10, 0);
    let before = r.mind.mood().pride;
    assert_eq!(lines(&r.typed("thanks")).len(), 1);
    assert!((r.mind.mood().pride - before - 0.2).abs() < 0.001);
}

#[test]
fn a_long_stretch_late_at_night_worries_him() {
    let mut r = rig(21, 30);
    let before = r.mind.mood().concern;
    r.work(55);
    assert!(r.mind.mood().concern > before + 0.15);
}

#[test]
fn sass_is_set_and_kept() {
    let mut r = rig(10, 0);
    r.typed("sass 0");
    let polite = Bank::builtin();
    let said = lines(&r.click());
    assert!(from(polite.lines(Event::Click, 0), &said[0]), "{said:?}");
    assert_eq!(r.mind.sass(), 0);
}

#[test]
fn status_is_reported_in_words() {
    let mut r = rig(10, 0);
    let said = lines(&r.typed("status"));
    assert_eq!(said.len(), 1);
    assert!(said[0].to_lowercase().contains("steady"), "{said:?}");
}

#[test]
fn reminders_are_kept_until_acknowledged() {
    let mut r = rig(10, 0);
    r.typed("remind me in 5m to stretch");
    assert!(lines(&r.typed("list"))[0].contains("stretch"));
    let due = r.pass(5);
    let id = due.iter().find_map(|c| match c {
        BrainCommand::Say {
            id, sticky: true, ..
        } => id.clone(),
        _ => None,
    });
    let id = id.expect("a sticky line with an id");
    assert!(lines(&r.pass(1)).is_empty(), "not repeated while showing");
    // The robot restarts before it's clicked: it comes back, as overdue.
    r.mind.disconnected(BODY);
    r.mind.connected(BODY);
    assert!(lines(&r.pass(5))[0].contains("stretch"));
    r.send(BodyEvent::BubbleClicked { id: Some(id) });
    assert!(!lines(&r.typed("list"))[0].contains("stretch"));
}

#[test]
fn time_spent_waiting_for_the_brain_counts() {
    let mut r = rig(10, 0);
    r.send(BodyEvent::UserText {
        text: "timer 10m".into(),
        age_seconds: 8 * 60,
    });
    assert!(lines(&r.pass(1)).is_empty());
    assert!(
        !lines(&r.pass(1)).is_empty(),
        "due ten minutes after typing"
    );
}

#[test]
fn an_important_reminder_left_overdue_is_said_plainly_and_without_jokes() {
    let mut r = rig(10, 0);
    r.typed("sass 3");
    r.typed("remind me in 5m to take the tablets!");
    r.mind.disconnected(BODY);
    r.pass(60);
    r.mind.connected(BODY);
    let said = r.pass(1);
    let bank = Bank::builtin();
    let line = &lines(&said)[0];
    assert!(from(bank.lines(Event::ReminderOverdue, 0), line), "{line}");
}

#[test]
fn mood_survives_a_restart() {
    let dir = crate::test_dir("mind-restart");
    let path = dir.join("brain.db");
    let clock = Arc::new(FakeClock::at(2026, 12, 8, 10, 0));
    let open = || {
        Mind::new(
            crate::db::open(&path).unwrap(),
            clock.clone(),
            Settings::default(),
            1,
        )
        .unwrap()
    };
    let mut first = open();
    first.connected(BODY);
    first.event(
        BODY,
        BodyEvent::UserText {
            text: "thanks".into(),
            age_seconds: 0,
        },
    );
    let pride = first.mood().pride;
    clock.advance(Duration::from_secs(4 * 60));
    first.tick(); // saves every few minutes
    drop(first);
    let again = open();
    assert!((again.mood().pride - pride).abs() < 0.01);
}

#[test]
fn reminders_are_taken_over_from_the_old_file() {
    let dir = crate::test_dir("mind-import");
    let old = dir.join("reminders.toml");
    std::fs::write(
        &old,
        "[[reminder]]\nid = 3\ndue = \"2026-12-08T10:30:00Z\"\ntext = \"call mum\"\n",
    )
    .unwrap();
    let mut r = rig(10, 0);
    assert_eq!(r.mind.import_reminders(&old).unwrap(), 1);
    assert!(!old.exists(), "moved aside");
    assert!(lines(&r.typed("list"))[0].contains("call mum"));
    assert_eq!(r.mind.import_reminders(&old).unwrap(), 0);
}

// ---- what the brain decides for itself --------------------------------------

#[test]
fn he_greets_every_time_he_wakes() {
    let mut r = rig(9, 0);
    assert_eq!(lines(&r.send(awake())).len(), 1);
    // A click a moment ago doesn't make him wait his turn.
    r.click();
    r.mind.disconnected(BODY);
    r.mind.connected(BODY);
    assert_eq!(lines(&r.send(awake())).len(), 1);
}

#[test]
fn the_greeting_mentions_the_repo() {
    let bank = Bank::builtin();
    let said = lines(&rig(9, 0).send(awake_in(repo(20))));
    assert!(said[0].contains("skipper"), "{said:?}");
    // The greeting, then a work line starting after one of its full stops.
    let tail = said[0]
        .match_indices(". ")
        .any(|(at, _)| from(bank.lines(Event::WorkRepo, 2), &said[0][at + 2..]));
    assert!(tail, "{said:?}");
}

#[test]
fn an_old_repo_gives_way_to_the_app() {
    let said = lines(&rig(14, 0).send(awake_in(repo(3 * 24 * 60))));
    assert!(!said[0].contains("skipper"), "{said:?}");
    assert!(said[0].contains("Code"), "{said:?}");
}

#[test]
fn nothing_known_is_just_the_greeting() {
    let bank = Bank::builtin();
    let said = lines(&rig(9, 0).send(awake()));
    assert!(
        bank.lines(Event::GreetingMorning, 2).contains(&said[0]),
        "{said:?}"
    );
}

#[test]
fn long_commit_subjects_are_cut() {
    let mut work = repo(5);
    if let Some(r) = work.repo.as_mut() {
        r.last_commit = Some("x".repeat(200));
    }
    let mut r = rig(9, 0);
    for _ in 0..20 {
        for line in lines(&r.send(awake_in(work.clone()))) {
            assert!(!line.contains(&"x".repeat(61)), "{line}");
        }
    }
}

#[test]
fn no_greeting_in_stand_down() {
    let mut r = rig(9, 0);
    r.send(BodyEvent::QuietChanged { quiet: true });
    assert!(lines(&r.send(awake())).is_empty());
}

#[test]
fn the_greeting_follows_the_time_of_day() {
    let bank = Bank::builtin();
    for (hour, event) in [
        (9, Event::GreetingMorning),
        (14, Event::GreetingAfternoon),
        (19, Event::GreetingEvening),
        (22, Event::GreetingNight),
    ] {
        let said = lines(&rig(hour, 0).send(awake()));
        assert!(from(bank.lines(event, 2), &said[0]), "{hour}: {said:?}");
    }
}

#[test]
fn a_long_stretch_gets_a_second_nudge_at_two_hours_and_no_more() {
    let mut r = rig(9, 0);
    assert_eq!(lines(&r.work(51)).len(), 1);
    assert!(lines(&r.work(67)).is_empty());
    assert_eq!(lines(&r.work(4)).len(), 1);
    assert!(lines(&r.work(90)).is_empty());
}

#[test]
fn only_an_app_idle_and_big_enough_is_offered() {
    let mut r = rig(10, 0);
    assert!(confirm(&r.send(idle_app(19, 640))).is_none(), "used lately");
    assert!(confirm(&r.send(idle_app(25, 300))).is_none(), "small");
    assert!(confirm(&r.send(idle_app(20, 301))).is_some());
}

#[test]
fn an_app_is_asked_about_once_an_hour() {
    let mut r = rig(10, 0);
    let id = confirm(&r.send(app_idle())).unwrap();
    r.send(BodyEvent::ConfirmAnswer {
        request_id: id,
        yes: false,
    });
    r.pass(59);
    assert!(confirm(&r.send(app_idle())).is_none());
    r.pass(2);
    assert!(confirm(&r.send(app_idle())).is_some());
}

#[test]
fn nobody_is_asked_while_away_or_over_a_fullscreen_window() {
    let mut r = rig(10, 0);
    r.send(BodyEvent::UserIdle { seconds: 120 });
    assert!(confirm(&r.send(app_idle())).is_none(), "away");
    r.send(BodyEvent::UserActive {
        seconds: 1,
        idle_seconds: 0,
    });
    r.send(BodyEvent::FullscreenChanged { fullscreen: true });
    assert!(confirm(&r.send(app_idle())).is_none(), "fullscreen");
    r.send(BodyEvent::FullscreenChanged { fullscreen: false });
    assert!(confirm(&r.send(app_idle())).is_some());
}

// ---- the decision log -------------------------------------------------------

fn decisions(r: &Rig) -> Vec<String> {
    r.mind.recent_log().map(String::from).collect()
}

#[test]
fn a_decision_is_one_line_with_scores_winner_and_reason() {
    let mut r = rig(10, 0);
    r.send(app_idle());
    let log = decisions(&r);
    assert_eq!(log.len(), 1, "{log:?}");
    let line = &log[0];
    assert!(
        line.starts_with("decision event=app_idle(Gimp,25m,640MB) "),
        "{line}"
    );
    assert!(line.contains(" top=\"offer_action "), "{line}");
    let top = line
        .split("top=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert_eq!(top.split(", ").count(), 3, "{top}");
    assert!(line.contains(" winner=offer_action why=\"beat "), "{line}");
    assert!(line.contains(" sass=2 trust=0.50"), "{line}");
    assert!(!line.contains('\n'));
}

#[test]
fn the_log_says_why_he_held_back_and_does_not_repeat_itself() {
    let mut r = rig(9, 0);
    r.send(BodyEvent::FullscreenChanged { fullscreen: true });
    r.work(55); // due from minute 50, read every 15 s
    let log = decisions(&r);
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(
        log[0].contains("winner=held why=\"something is fullscreen\""),
        "{log:?}"
    );

    let mut quiet = rig(23, 30);
    quiet.send(app_idle());
    assert!(
        decisions(&quiet)[0].contains("why=\"quiet hours"),
        "{:?}",
        decisions(&quiet)
    );
}

#[test]
fn apps_below_the_thresholds_are_not_decisions() {
    let mut r = rig(10, 0);
    r.send(idle_app(3, 640));
    r.send(idle_app(25, 40));
    assert!(decisions(&r).is_empty());
}

#[test]
fn what_came_of_a_nudge_is_logged_too() {
    let mut r = rig(10, 0);
    let id = confirm(&r.send(app_idle())).unwrap();
    r.send(BodyEvent::ConfirmAnswer {
        request_id: id,
        yes: false,
    });
    let log = decisions(&r);
    assert!(
        log.iter()
            .any(|l| l.starts_with("outcome event=app_offer(Gimp) result=dismissed ")),
        "{log:?}"
    );
}

#[test]
fn reminder_text_never_reaches_the_log() {
    let mut r = rig(10, 0);
    r.typed("remind me in 1m to see the doctor");
    r.pass(2);
    let log = decisions(&r);
    assert!(
        log.iter().any(|l| l.contains("event=reminder_due(#1)")),
        "{log:?}"
    );
    assert!(!log.join(" ").contains("doctor"));
}

// ---- mail ---------------------------------------------------------------------

fn mail(id: &str, sender: &str, subject: &str, arrived: i64) -> Mail {
    Mail {
        id: id.into(),
        sender: sender.into(),
        subject: subject.into(),
        arrived,
    }
}

fn invoice() -> Mail {
    mail("inv", "Priya Rao", "Invoice for November", 300)
}

fn found(arrived: Vec<Mail>, gone: &[&str]) -> Check {
    Check {
        arrived,
        gone: gone.iter().map(|g| g.to_string()).collect(),
        cursor: "42".into(),
    }
}

impl Rig {
    fn checked(&mut self, check: Check) -> Vec<BrainCommand> {
        commands(self.mind.mail_checked(check))
    }
}

/// The `(waiting, chime)` of every mail command.
fn envelopes(commands: &[BrainCommand]) -> Vec<(bool, bool)> {
    commands
        .iter()
        .filter_map(|c| match c {
            BrainCommand::Mail { waiting, chime } => Some((*waiting, *chime)),
            _ => None,
        })
        .collect()
}

#[test]
fn new_mail_shows_and_chimes_once() {
    let mut r = rig(10, 0);
    let three = || {
        vec![
            mail("a", "A", "one", 1),
            mail("b", "B", "two", 2),
            mail("c", "C", "three", 3),
        ]
    };
    assert_eq!(envelopes(&r.checked(found(three(), &[]))), [(true, true)]);
    assert!(r.checked(found(three(), &[])).is_empty(), "same mail again");
    assert!(r.checked(found(vec![], &[])).is_empty(), "nothing new");
    let more = r.checked(found(vec![invoice()], &[]));
    assert_eq!(envelopes(&more), [(true, true)]);
    let (cursor, waiting) = r.mind.mail_state();
    assert_eq!(cursor.as_deref(), Some("42"));
    assert_eq!(waiting.len(), 4);
}

#[test]
fn quiet_stand_down_and_fullscreen_show_without_a_chime() {
    let mut night = rig(23, 30);
    let mut down = rig(10, 0);
    down.send(BodyEvent::QuietChanged { quiet: true });
    let mut film = rig(10, 0);
    film.send(BodyEvent::FullscreenChanged { fullscreen: true });
    for r in [&mut night, &mut down, &mut film] {
        let shown = r.checked(found(vec![invoice()], &[]));
        assert_eq!(envelopes(&shown), [(true, false)]);
        assert!(envelopes(&r.pass(600)).is_empty(), "no chime later");
    }
}

#[test]
fn a_click_says_who_and_what_then_clears() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    let told = r.click();
    let at = told
        .iter()
        .position(|c| {
            matches!(c, BrainCommand::Say { text, sticky: true, sound: None, id: None, .. }
                if text == "Mail from Priya Rao: Invoice for November.")
        })
        .unwrap_or_else(|| panic!("{told:?}"));
    assert!(matches!(
        told[at + 1],
        BrainCommand::Mail {
            waiting: false,
            chime: false
        }
    ));
    assert!(r.mind.mail_state().1.is_empty());
    let again = r.click();
    assert!(envelopes(&again).is_empty());
    assert!(lines(&again).iter().all(|l| !l.contains("Priya")));
}

#[test]
fn several_name_the_newest() {
    let mut r = rig(10, 0);
    let older = mail("a", "A", "one", 100);
    let oldest = mail("b", "B", "two", 50);
    r.checked(found(vec![older, invoice(), oldest], &[]));
    assert_eq!(
        lines(&r.click()),
        ["Mail from Priya Rao: Invoice for November. And 2 more."]
    );
}

#[test]
fn a_subject_ending_in_punctuation_gets_no_extra_stop() {
    let mut r = rig(10, 0);
    r.checked(found(vec![mail("a", "Sam", "Lunch?", 1)], &[]));
    assert_eq!(lines(&r.click()), ["Mail from Sam: Lunch?"]);
}

#[test]
fn mail_gone_elsewhere_clears_the_envelope() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice(), mail("a", "A", "one", 1)], &[]));
    assert!(
        r.checked(found(vec![], &["a"])).is_empty(),
        "one is still waiting"
    );
    let last = r.checked(found(vec![], &["inv"]));
    assert_eq!(envelopes(&last), [(false, false)]);
}

#[test]
fn a_body_that_connects_later_sees_waiting_mail_silently() {
    let path = crate::test_dir("mind-mail").join("brain.db");
    let clock = Arc::new(FakeClock::at(2026, 12, 8, 10, 0));
    let start = || {
        let db = crate::db::open(&path).unwrap();
        Mind::new(db, clock.clone(), Settings::default(), 7).unwrap()
    };
    let mut first = start();
    assert!(first.mail_checked(found(vec![invoice()], &[])).is_empty());
    drop(first);
    let mut restarted = start();
    let greeted = commands(restarted.connected(BODY));
    assert_eq!(envelopes(&greeted), [(true, false)]);
}

#[test]
fn expired_signin_is_said_once_even_if_nobody_was_there() {
    let mut r = rig(10, 0);
    r.mind.disconnected(BODY);
    assert!(r.mind.mail_signin_expired().is_empty());
    let told = commands(r.mind.connected(BODY));
    assert_eq!(
        lines(&told),
        ["Gmail sign-in expired. Run skipper-brain gmail connect."]
    );
    assert!(
        told.iter()
            .any(|c| matches!(c, BrainCommand::Say { sticky: true, .. }))
    );
    r.mind.disconnected(BODY);
    assert!(lines(&commands(r.mind.connected(BODY))).is_empty());
}

#[test]
fn expired_signin_is_said_at_once_when_someone_is_there() {
    let mut r = rig(10, 0);
    assert_eq!(lines(&commands(r.mind.mail_signin_expired())).len(), 1);
}

#[test]
fn the_expired_signin_notice_never_makes_a_sound() {
    let mut r = rig(23, 30);
    let at_once = commands(r.mind.mail_signin_expired());
    r.mind.disconnected(BODY);
    r.mind.mail_signin_expired();
    let on_connect = commands(r.mind.connected(BODY));
    for told in [at_once, on_connect] {
        let said: Vec<_> = told
            .iter()
            .filter_map(|c| match c {
                BrainCommand::Say { sound, .. } => Some(*sound),
                _ => None,
            })
            .collect();
        assert_eq!(said, [None], "{told:?}");
    }
}

#[test]
fn sender_and_subject_are_never_logged() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    r.click();
    assert!(
        r.mind
            .recent_log()
            .all(|l| !l.contains("Priya") && !l.contains("Invoice"))
    );
}

// ---- mail nudge ---------------------------------------------------------------

fn nudges(commands: &[BrainCommand]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|c| match c {
            BrainCommand::Nudge { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn unseen_mail_nudges_at_two_minutes_while_working() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    assert!(nudges(&r.work(1)).is_empty());
    let n = nudges(&r.work(2));
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(
        n[0].contains("Priya Rao") && n[0].contains("Invoice for November"),
        "{n:?}"
    );
}

#[test]
fn second_nudge_after_ten_more_minutes_and_never_a_third() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    assert_eq!(nudges(&r.work(3)).len(), 1);
    // The first came at minute 2, so the second is due at minute 12.
    assert!(nudges(&r.work(8)).is_empty());
    assert_eq!(nudges(&r.work(2)).len(), 1);
    assert!(nudges(&r.work(30)).is_empty());
}

#[test]
fn new_mail_starts_the_count_again() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    assert_eq!(nudges(&r.work(15)).len(), 2);
    r.checked(found(vec![mail("a", "Sam", "Lunch?", 900)], &[]));
    assert_eq!(nudges(&r.work(3)).len(), 1);
}

#[test]
fn no_nudge_when_away_quiet_or_fullscreen_but_it_stays_due() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    r.send(BodyEvent::UserIdle { seconds: 600 });
    assert!(nudges(&r.pass(5)).is_empty(), "away");
    r.send(BodyEvent::QuietChanged { quiet: true });
    assert!(nudges(&r.work(2)).is_empty(), "stand down");
    r.send(BodyEvent::QuietChanged { quiet: false });
    r.send(BodyEvent::FullscreenChanged { fullscreen: true });
    assert!(nudges(&r.work(2)).is_empty(), "fullscreen");
    r.send(BodyEvent::FullscreenChanged { fullscreen: false });
    assert_eq!(nudges(&r.work(1)).len(), 1, "due as soon as allowed");
}

#[test]
fn no_nudge_in_quiet_hours() {
    let mut r = rig(23, 30);
    r.checked(found(vec![invoice()], &[]));
    assert!(nudges(&r.work(5)).is_empty());
}

#[test]
fn a_click_stops_the_nudges() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    r.work(1);
    r.click();
    assert!(nudges(&r.work(20)).is_empty());
}

#[test]
fn gone_mail_is_not_nudged() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    r.checked(found(vec![], &["inv"]));
    assert!(nudges(&r.work(5)).is_empty());
}

#[test]
fn waiting_mail_at_connect_starts_the_count() {
    let path = crate::test_dir("mind-nudge").join("brain.db");
    let clock = Arc::new(FakeClock::at(2026, 12, 8, 10, 0));
    let start = || {
        let db = crate::db::open(&path).unwrap();
        Mind::new(db, clock.clone(), settings(), 7).unwrap()
    };
    let mut first = start();
    first.mail_checked(found(vec![invoice()], &[]));
    drop(first);
    clock.advance(Duration::from_secs(3600));
    let mut mind = start();
    mind.connected(BODY);
    let mut r = Rig {
        mind,
        clock: clock.clone(),
    };
    assert!(nudges(&r.work(1)).is_empty(), "a fresh two minutes");
    assert_eq!(nudges(&r.work(2)).len(), 1);
}

// ---- the routine ------------------------------------------------------------

const CATALOGUE: &str = r#"
[[activity]]
id = "look_around"
category = "idle"
energy = 0
quiet_ok = true
place = "here"
cooldown_min = 0
weight = 1.0

[[activity]]
id = "sweep"
category = "cleaning"
energy = 1
place = "anywhere"
cooldown_min = 0
weight = 1.0
"#;

const CHAIN: &str = r#"
[[activity]]
id = "start"
category = "idle"
energy = 0
place = "here"
cooldown_min = 0
weight = 1.0
then = [{ id = "finish", odds = 1.0 }]

[[activity]]
id = "finish"
category = "idle"
energy = 0
place = "corner"
cooldown_min = 0
weight = 0.0
"#;

fn routine_rig(hour: u8, catalogue: &str) -> Rig {
    let mut r = rig(hour, 0);
    r.mind = r
        .mind
        .with_routine(crate::persona::routine::Routine::from_str(catalogue, 3).unwrap());
    // The rig connected before the routine was swapped; connect again.
    r.mind.disconnected(BODY);
    r.mind.connected(BODY);
    r
}

impl Rig {
    fn secs(&mut self, n: u64) -> Vec<BrainCommand> {
        self.clock.advance(Duration::from_secs(n));
        commands(self.mind.tick())
    }
}

fn performed(commands: &[BrainCommand]) -> Vec<(String, skipper_protocol::Place)> {
    commands
        .iter()
        .filter_map(|c| match c {
            BrainCommand::Perform {
                activity, place, ..
            } => Some((activity.clone(), *place)),
            _ => None,
        })
        .collect()
}

fn ended(r: &mut Rig, id: &str, outcome: skipper_protocol::Outcome) -> Vec<BrainCommand> {
    r.send(BodyEvent::ActivityEnded {
        activity: id.into(),
        outcome,
    })
}

#[test]
fn first_activity_comes_30s_after_connect() {
    let mut r = routine_rig(10, CATALOGUE);
    assert!(performed(&r.secs(29)).is_empty());
    let got = performed(&r.secs(2));
    assert_eq!(got.len(), 1, "{got:?}");
}

#[test]
fn next_waits_for_activity_ended() {
    let mut r = routine_rig(10, CATALOGUE);
    let first = performed(&r.secs(31));
    assert_eq!(first.len(), 1);
    // Nothing more while it is still going.
    for _ in 0..10 {
        assert!(performed(&r.secs(10)).is_empty());
    }
    ended(&mut r, &first[0].0, skipper_protocol::Outcome::Done);
    // The gap is at least a hundred seconds for someone at the keys.
    assert!(performed(&r.secs(60)).is_empty());
    let mut next = Vec::new();
    for _ in 0..20 {
        next.extend(performed(&r.secs(30)));
        r.send(BodyEvent::UserActive {
            seconds: 0,
            idle_seconds: 0,
        });
        if !next.is_empty() {
            break;
        }
    }
    assert_eq!(next.len(), 1, "{next:?}");
}

#[test]
fn follow_up_comes_within_5s() {
    let mut r = routine_rig(10, CHAIN);
    let first = performed(&r.secs(31));
    assert_eq!(first[0].0, "start");
    ended(&mut r, "start", skipper_protocol::Outcome::Done);
    let got = performed(&r.secs(6));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, "finish");
    assert_eq!(got[0].1, skipper_protocol::Place::Corner);
}

#[test]
fn quiet_hours_only_quiet_ok() {
    let mut r = routine_rig(23, CATALOGUE);
    let mut all = Vec::new();
    for _ in 0..8 {
        all.extend(performed(&r.secs(31)));
        let id = all.last().map(|(id, _)| id.clone());
        if let Some(id) = id {
            ended(&mut r, &id, skipper_protocol::Outcome::Done);
        }
        // Rare gaps are long; keep going for a good while.
        all.extend(performed(&r.secs(15 * 60)));
        if let Some((id, _)) = all.last() {
            let id = id.clone();
            ended(&mut r, &id, skipper_protocol::Outcome::Done);
        }
    }
    assert!(!all.is_empty());
    assert!(all.iter().all(|(id, _)| id == "look_around"), "{all:?}");
}

#[test]
fn held_back_while_question_open() {
    let mut r = routine_rig(10, CATALOGUE);
    r.mind.asks.insert(
        "q1".into(),
        Ask {
            body: BODY.into(),
            window_id: 7,
            app: "Gimp".into(),
            approved: false,
            asked: r.clock.now().timestamp(),
        },
    );
    assert!(performed(&r.secs(31)).is_empty());
    // Still held while the question lasts (it is forgotten after ten minutes).
    assert!(performed(&r.secs(60)).is_empty());
    r.mind.asks.clear();
    assert!(!performed(&r.secs(31)).is_empty());
}

#[test]
fn held_back_while_fullscreen() {
    let mut r = routine_rig(10, CATALOGUE);
    r.send(BodyEvent::FullscreenChanged { fullscreen: true });
    assert!(performed(&r.secs(31)).is_empty());
    assert!(performed(&r.secs(100)).is_empty());
    r.send(BodyEvent::FullscreenChanged { fullscreen: false });
    assert!(!performed(&r.secs(31)).is_empty());
}

#[test]
fn lost_ended_clears_after_120s() {
    let mut r = routine_rig(10, CATALOGUE);
    assert_eq!(performed(&r.secs(31)).len(), 1);
    // No ActivityEnded ever arrives.
    let mut more = Vec::new();
    for _ in 0..80 {
        more.extend(performed(&r.secs(30)));
        r.send(BodyEvent::UserActive {
            seconds: 0,
            idle_seconds: 0,
        });
    }
    assert!(!more.is_empty(), "never moved on");
}

#[test]
fn activity_is_logged() {
    let mut r = routine_rig(10, CATALOGUE);
    let first = performed(&r.secs(31));
    ended(&mut r, &first[0].0, skipper_protocol::Outcome::Done);
    let (activity, outcome): (String, String) = r
        .mind
        .db
        .query_row("SELECT activity, outcome FROM activity_log", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert_eq!(activity, first[0].0);
    assert_eq!(outcome, "done");
}

#[test]
fn nothing_is_sent_to_a_disconnected_body() {
    let mut r = routine_rig(10, CATALOGUE);
    r.mind.disconnected(BODY);
    assert!(performed(&r.secs(120)).is_empty());
    r.mind.connected(BODY);
    assert!(performed(&r.secs(29)).is_empty());
    assert_eq!(performed(&r.secs(2)).len(), 1);
}

const HUFFY: &str = r#"
[[activity]]
id = "confused"
category = "emotion"
energy = 0
place = "here"
cooldown_min = 0
weight = 0.0

[[activity]]
id = "look_around"
category = "idle"
energy = 0
quiet_ok = true
place = "here"
cooldown_min = 0
weight = 0.0
"#;

fn reflex(r: &mut Rig, kind: skipper_protocol::ReflexKind) -> Vec<BrainCommand> {
    r.send(BodyEvent::Reflex { kind })
}

fn levels(r: &Rig) -> crate::persona::mood::Levels {
    r.mind.persona.mood(r.clock.now().timestamp())
}

fn drag(r: &mut Rig, times: u32) -> Vec<BrainCommand> {
    (0..times)
        .flat_map(|_| reflex(r, skipper_protocol::ReflexKind::Dragged))
        .collect()
}

fn wears(commands: &[BrainCommand], mood: Mood) -> bool {
    commands.contains(&BrainCommand::SetMood { mood })
}

#[test]
fn a_few_moves_are_nothing_to_him() {
    let mut r = rig(10, 0);
    let before = levels(&r);
    let got = drag(&mut r, 3);
    assert!(!wears(&got, Mood::Annoyed), "{got:?}");
    assert_eq!(levels(&r), before);
}

#[test]
fn being_tossed_about_annoys_him_for_a_few_seconds() {
    let mut r = rig(10, 0);
    let got = drag(&mut r, 4);
    assert!(wears(&got, Mood::Annoyed), "{got:?}");
    assert!(!wears(&r.secs(9), Mood::Idle));
    assert!(wears(&r.secs(2), Mood::Idle));
}

fn order(commands: &[BrainCommand]) -> (String, Action) {
    commands
        .iter()
        .find_map(|c| match c {
            BrainCommand::RunAction { request_id, action } => {
                Some((request_id.clone(), action.clone()))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("nothing was ordered: {commands:?}"))
}

fn result(r: &mut Rig, request_id: String, ok: bool, detail: Option<&str>) -> Vec<String> {
    lines(&r.send(BodyEvent::ActionResult {
        request_id,
        ok,
        detail: detail.map(Into::into),
    }))
}

#[test]
fn open_is_sent_to_the_body_and_reported() {
    let mut r = rig(10, 0);
    let (id, action) = order(&r.typed("open brave"));
    assert_eq!(
        action,
        Action::OpenApp {
            app: "brave".into()
        }
    );
    assert_eq!(result(&mut r, id, true, None), ["Opening brave."]);
}

#[test]
fn what_went_wrong_is_passed_on_once() {
    let mut r = rig(10, 0);
    let (id, action) = order(&r.typed("close brave"));
    assert_eq!(
        action,
        Action::CloseApp {
            app: "brave".into()
        }
    );
    let why = "I can't reach Brave's windows.";
    assert_eq!(result(&mut r, id.clone(), false, Some(why)), [why]);
    assert!(result(&mut r, id, false, Some(why)).is_empty());
}

#[test]
fn saying_no_to_a_close_ends_it_quietly() {
    let mut r = rig(10, 0);
    let (id, _) = order(&r.typed("close brave"));
    assert!(result(&mut r, id, false, Some("you said no")).is_empty());
}

#[test]
fn one_window_of_several_is_not_called_the_whole_app() {
    let line = "One window closed. brave is still open.";
    let mut r = rig(10, 0);
    let (id, _) = order(&r.typed("close brave"));
    assert_eq!(result(&mut r, id, true, Some(MORE_WINDOWS)), [line]);
    // The same after a close he offered himself.
    let id = confirm(&r.send(app_idle())).expect("a question");
    r.send(BodyEvent::ConfirmAnswer {
        request_id: id.clone(),
        yes: true,
    });
    let said = result(&mut r, id, true, Some(MORE_WINDOWS));
    assert_eq!(said, ["One window closed. Gimp is still open."]);
}

/// However irritated he is underneath, the face doesn't stay cross.
#[test]
fn an_annoyed_face_never_lasts() {
    let mut r = rig(10, 0);
    let now = r.clock.now().timestamp();
    for _ in 0..6 {
        r.mind.persona.appraise(Appraisal::BreakNudgeIgnored, now);
    }
    assert!(wears(&r.secs(1), Mood::Annoyed));
    assert!(wears(&r.secs(10), Mood::Idle));
}

/// The smirk is home. A smile marks something just done, however proud he is.
#[test]
fn he_smiles_only_just_after_something_is_done() {
    let mut r = rig(10, 0);
    let now = r.clock.now().timestamp();
    let proud = crate::persona::mood::Levels {
        pride: 1.0,
        ..Default::default()
    };
    r.mind.persona.shift_mood(proud, now);
    assert!(!wears(&r.secs(1), Mood::Pleased));
    let (id, _) = order(&r.typed("open brave"));
    let said = r.send(BodyEvent::ActionResult {
        request_id: id,
        ok: true,
        detail: None,
    });
    assert!(said.iter().any(|c| matches!(
        c,
        BrainCommand::Say {
            mood: Mood::Pleased,
            ..
        }
    )));
    assert!(wears(&r.secs(11), Mood::Idle));
}

#[test]
fn moves_spread_out_never_add_up() {
    let mut r = rig(10, 0);
    for _ in 0..10 {
        let got = drag(&mut r, 1);
        assert!(!wears(&got, Mood::Annoyed), "{got:?}");
        r.secs(21);
    }
}

#[test]
fn hello_cheers_him_up() {
    let mut r = rig(10, 0);
    let before = levels(&r);
    reflex(&mut r, skipper_protocol::ReflexKind::WavedHello);
    let after = levels(&r);
    assert!((after.energy - before.energy - 0.15).abs() < 1e-4);
    assert!((after.pride - before.pride - 0.05).abs() < 1e-4);
    assert_eq!(after.irritation, before.irritation);
}

#[test]
fn rough_drop_schedules_confused() {
    let mut r = routine_rig(10, HUFFY);
    // A calm drop does nothing.
    reflex(&mut r, skipper_protocol::ReflexKind::Dropped);
    assert!(performed(&r.secs(4)).is_empty());
    for _ in 0..4 {
        reflex(&mut r, skipper_protocol::ReflexKind::Dragged);
    }
    reflex(&mut r, skipper_protocol::ReflexKind::Dropped);
    let got = performed(&r.secs(4));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, "confused");
}

#[test]
fn rough_drop_waits_while_performing() {
    let mut r = routine_rig(10, HUFFY);
    r.mind.device(BODY).performing = Some(("look_around".into(), r.clock.now().timestamp()));
    for _ in 0..4 {
        reflex(&mut r, skipper_protocol::ReflexKind::Dragged);
    }
    reflex(&mut r, skipper_protocol::ReflexKind::Dropped);
    assert!(r.mind.device(BODY).follow_up.is_none());
}

#[test]
fn rough_drop_stays_quiet_in_quiet_hours() {
    let mut r = routine_rig(23, HUFFY);
    for _ in 0..4 {
        reflex(&mut r, skipper_protocol::ReflexKind::Dragged);
    }
    reflex(&mut r, skipper_protocol::ReflexKind::Dropped);
    assert!(performed(&r.secs(4)).is_empty());
}

#[test]
fn other_reflexes_change_nothing() {
    use skipper_protocol::ReflexKind::*;
    let mut r = routine_rig(10, HUFFY);
    for _ in 0..4 {
        reflex(&mut r, Dragged);
    }
    let mood = levels(&r);
    let (next, follow) = {
        let d = r.mind.device(BODY);
        (d.next_activity, d.follow_up.clone())
    };
    for kind in [Poked, Fled, Followed, WavedGoodbye, Flinched] {
        assert!(reflex(&mut r, kind).is_empty());
    }
    assert_eq!(levels(&r), mood);
    let d = r.mind.device(BODY);
    assert_eq!((d.next_activity, d.follow_up.clone()), (next, follow));
}

// ---- mood feedback and history ----------------------------------------------

const RESTFUL: &str = r#"
[[activity]]
id = "rest"
category = "idle"
energy = 0
quiet_ok = true
place = "here"
cooldown_min = 0
weight = 1.0
after = { energy = 0.3 }
"#;

/// A rig that has started `rest`, and the mood just before it ends.
fn resting() -> (Rig, skipper_protocol::Place, Levels) {
    let mut r = routine_rig(10, RESTFUL);
    let got = performed(&r.secs(31));
    assert_eq!(got[0].0, "rest");
    let before = r.mind.mood();
    (r, got[0].1, before)
}

#[test]
fn done_activity_shifts_mood() {
    let (mut r, _, before) = resting();
    ended(&mut r, "rest", skipper_protocol::Outcome::Done);
    let after = r.mind.mood();
    assert!(
        (after.energy - (before.energy + 0.3)).abs() < 1e-4,
        "{before:?} {after:?}"
    );
    assert_eq!(after.pride, before.pride);
}

#[test]
fn interrupted_activity_leaves_mood() {
    let (mut r, _, before) = resting();
    ended(&mut r, "rest", skipper_protocol::Outcome::Interrupted);
    assert_eq!(r.mind.mood(), before);
}

#[test]
fn skipped_activity_leaves_mood() {
    let (mut r, _, before) = resting();
    ended(&mut r, "rest", skipper_protocol::Outcome::Skipped);
    assert_eq!(r.mind.mood(), before);
}

#[test]
fn stray_ended_leaves_mood() {
    let mut r = routine_rig(10, RESTFUL);
    let before = r.mind.mood();
    ended(&mut r, "rest", skipper_protocol::Outcome::Done);
    assert_eq!(r.mind.mood(), before);
}

const NAPPER: &str = r#"
[[activity]]
id = "nap"
category = "idle"
energy = 0
quiet_ok = true
place = "here"
cooldown_min = 45
weight = 1.0

[[activity]]
id = "look_around"
category = "idle"
energy = 0
quiet_ok = true
place = "here"
cooldown_min = 0
weight = 1.0
"#;

/// Every activity picked over twenty minutes, with
/// `nap` logged a minute ago if `napped`.
fn picks_after_restart(name: &str, napped: bool) -> Vec<String> {
    let path = crate::test_dir(name).join("brain.db");
    let clock = Arc::new(FakeClock::at(2026, 12, 8, 10, 0));
    let db = crate::db::open(&path).unwrap();
    if napped {
        db.execute(
            "INSERT INTO activity_log (at, activity, outcome) VALUES (?1, 'nap', 'done')",
            [clock.now().timestamp().as_second() - 60],
        )
        .unwrap();
    }
    let mind = Mind::new(db, clock.clone(), Settings::default(), 7)
        .unwrap()
        .with_routine(crate::persona::routine::Routine::from_str(NAPPER, 3).unwrap());
    let mut mind = mind;
    mind.connected(BODY);
    let mut r = Rig { mind, clock };
    let mut all = Vec::new();
    for _ in 0..40 {
        for (id, _) in performed(&r.secs(30)) {
            ended(&mut r, &id, skipper_protocol::Outcome::Interrupted);
            all.push(id);
        }
    }
    all
}

#[test]
fn history_reloaded_on_start() {
    let fresh = picks_after_restart("mind-history-fresh", false);
    assert!(
        fresh.iter().any(|id| id == "nap"),
        "the check needs naps: {fresh:?}"
    );
    let kept = picks_after_restart("mind-history-kept", true);
    assert!(!kept.is_empty());
    assert!(kept.iter().all(|id| id != "nap"), "{kept:?}");
}

#[test]
fn history_reload_empty_db() {
    let clock = Arc::new(FakeClock::at(2026, 12, 8, 10, 0));
    let db = crate::db::open_in_memory().unwrap();
    assert!(Mind::new(db, clock, Settings::default(), 7).is_ok());
}

const SASSY_CHAIN: &str = r#"
[[activity]]
id = "start"
category = "idle"
energy = 0
place = "here"
cooldown_min = 0
weight = 1.0
then = [{ id = "snark", odds = 1.0 }]

[[activity]]
id = "snark"
category = "idle"
energy = 0
place = "corner"
cooldown_min = 0
weight = 0.0
sass = [2, 3]
"#;

#[test]
fn follow_up_obeys_sass() {
    let mut r = routine_rig(10, SASSY_CHAIN);
    r.typed("sass 0");
    assert_eq!(r.mind.sass(), 0);
    let first = performed(&r.secs(31));
    assert_eq!(first[0].0, "start");
    ended(&mut r, "start", skipper_protocol::Outcome::Done);
    let got = performed(&r.secs(6));
    assert!(got.is_empty(), "{got:?}");
    // At sass 3 the same follow-up does come.
    let mut r2 = routine_rig(10, SASSY_CHAIN);
    r2.typed("sass 3");
    performed(&r2.secs(31));
    ended(&mut r2, "start", skipper_protocol::Outcome::Done);
    assert_eq!(performed(&r2.secs(6))[0].0, "snark");
}

#[path = "work_tests.rs"]
mod work_tests;

#[path = "panel_tests.rs"]
mod panel_tests;

#[path = "voice_tests.rs"]
mod voice_tests;

#[path = "day_tests.rs"]
mod day_tests;

#[path = "corner_tests.rs"]
mod corner_tests;

#[path = "jobs_tests.rs"]
mod jobs_tests;

#[test]
fn what_goes_right_for_you_is_answered_with_a_move() {
    let answers = |r: &mut Rig, wanted: &str| {
        let done = performed(&r.secs(4));
        assert_eq!(done, [(wanted.into(), Place::Here)]);
        ended(r, wanted, Outcome::Done);
    };
    let mut r = rig(9, 0);
    // An app he was allowed to close.
    let asked = r.send(app_idle());
    let id = asked.iter().find_map(|c| match c {
        BrainCommand::AskConfirm { request_id, .. } => Some(request_id.clone()),
        _ => None,
    });
    let request_id = id.expect("a question");
    r.send(BodyEvent::ConfirmAnswer {
        request_id: request_id.clone(),
        yes: true,
    });
    r.send(BodyEvent::ActionResult {
        request_id,
        ok: true,
        detail: None,
    });
    answers(&mut r, "thumbs_up");

    // A reminder that is done with. Until it is due, his notice board has it.
    r.typed("remind me in 5m to stretch");
    let notice = r.mind.words_for(NOTICE_BOARD).unwrap();
    assert!(
        notice.contains("stretch") && notice.contains("09:05"),
        "{notice}"
    );
    let due = r.pass(5);
    let id = due.iter().find_map(|c| match c {
        BrainCommand::Say { id: Some(id), .. } => Some(id.clone()),
        _ => None,
    });
    assert!(id.is_some(), "{due:?}");
    r.send(BodyEvent::BubbleClicked { id });
    answers(&mut r, "clap");
    assert_eq!(r.mind.words_for(NOTICE_BOARD), None);
}

#[test]
fn a_break_is_suggested_with_a_sign_and_celebrated_once_they_are_back() {
    // A routine without picks, so that nothing else is going on.
    let mut r = routine_rig(9, ONLY_CAUSED);
    let nudge = r.work(51);
    let sign = ("break_reminder".to_string(), Place::NearWork);
    assert_eq!(performed(&nudge), [sign]);
    assert!(!lines(&nudge).is_empty(), "the words come whatever he does");
    ended(&mut r, "break_reminder", Outcome::Skipped);
    r.rest();
    assert!(performed(&r.secs(5)).is_empty(), "to an empty chair");
    r.send(BodyEvent::Back {
        work: Work::default(),
    });
    let back = performed(&r.secs(4));
    assert_eq!(back, [("celebrate_work".into(), Place::Here)]);
}

const ONLY_CAUSED: &str = r#"
[[activity]]
id = "break_reminder"
category = "helpful"
energy = 1
place = "near_work"
cooldown_min = 0
weight = 0.0

[[activity]]
id = "celebrate_work"
category = "social"
energy = 1
place = "here"
cooldown_min = 0
weight = 0.0
"#;
