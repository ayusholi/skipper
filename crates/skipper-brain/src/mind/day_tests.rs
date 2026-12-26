//! The morning brief, drifting, splitting a task, the question of the day and the score.

use super::*;
use crate::memory;
use crate::tasks;
use skipper_protocol::AppTime;

impl Rig {
    fn reply_to(&mut self, asked: &[BrainCommand], yes: bool) -> Vec<BrainCommand> {
        let request_id = confirm(asked).expect("a question");
        self.send(BodyEvent::ConfirmAnswer { request_id, yes })
    }

    /// `minutes` at the keys with `app` in front, reported once a minute.
    fn in_app(&mut self, app: &str, minutes: u64) -> Vec<BrainCommand> {
        let mut all = Vec::new();
        for _ in 0..minutes {
            all.extend(self.work(1));
            all.extend(self.send(BodyEvent::Usage {
                spans: vec![AppTime {
                    hour: 1_796_720_400,
                    app: app.into(),
                    millis: 60_000,
                    switches: 0,
                }],
                front: Some(app.into()),
            }));
        }
        all
    }

    fn facts(&self) -> Vec<String> {
        let all = memory::all(&self.mind.db).unwrap();
        all.into_iter().map(|m| m.text).collect()
    }
}

fn text(commands: &[BrainCommand]) -> String {
    lines(commands).join("\n")
}

/// Focusing on the report for an hour, from the editor.
fn focused() -> Rig {
    let mut r = rig(10, 0);
    r.typed("focus 60m on report");
    assert!(confirm(&r.in_app("Code", 5)).is_none());
    r
}

// ---- the morning brief -----------------------------------------------------------

#[test]
fn the_morning_starts_with_one_message_that_has_it_all() {
    let mut r = rig(9, 0);
    r.mind.settings.ask_for_plan = true;
    r.typed("add Invoice due today");
    r.typed("add gym");
    r.typed("done gym");
    r.typed("focus 20m on Q4 report");
    r.pass(20);
    r.typed("not yet");
    r.typed("remind me at 14:30 to call mum");
    r.typed("remind me at 10:15 to stretch");
    r.pass(23 * 60 + 40);
    r.send(BodyEvent::UserActive {
        seconds: 0,
        idle_seconds: 0,
    });
    let brief = r.send(awake());
    let said = lines(&brief);
    assert_eq!(said.len(), 1, "{said:?}");
    let bank = Bank::builtin();
    let (hello, rest) = said[0].split_once('\n').unwrap();
    assert!(
        from(bank.lines(Event::GreetingMorning, 2), hello),
        "{hello}"
    );
    for part in [
        "Due: Invoice.",
        "Still open: Q4 report.",
        "Yesterday: 1 task finished, 20m of focus.",
    ] {
        assert!(rest.contains(part), "no {part} in {rest}");
    }
    assert!(!rest.contains("stretch") || rest.contains("10:15 stretch"));
    let opened = r.reply_to(&brief, true);
    assert!(matches!(&opened[..], [BrainCommand::Prompt { .. }]));
    assert!(text(&r.typed("gym, bank")).contains("1. gym (main)"));
    // Said once: starting again the same morning gets a plain hello.
    let again = r.send(awake());
    assert!(confirm(&again).is_none() && lines(&again).len() == 1);
}

#[test]
fn reminders_later_today_are_in_the_brief_and_tomorrows_are_not() {
    let mut r = rig(9, 0);
    r.mind.settings.ask_for_plan = true;
    r.typed("remind me at 14:30 to call mum");
    r.typed("remind me at 8:30 to stretch");
    let brief = text(&r.send(awake()));
    assert!(brief.contains("Reminders: 14:30 call mum.\n"), "{brief}");
}

#[test]
fn after_noon_or_with_a_plan_already_set_he_just_says_hello() {
    let mut late = rig(13, 0);
    late.mind.settings.ask_for_plan = true;
    assert!(confirm(&late.send(awake())).is_none());
    let mut set = rig(9, 0);
    set.mind.settings.ask_for_plan = true;
    set.typed("plan report");
    assert!(confirm(&set.send(awake())).is_none());
}

// ---- drifting -----------------------------------------------------------------------

#[test]
fn four_minutes_off_the_job_and_he_asks_once() {
    let mut r = focused();
    assert!(confirm(&r.in_app("Stremio", 3)).is_none());
    let asked = r.in_app("Stremio", 1);
    let line = text(&asked);
    assert!(line.contains("Stremio"), "{line}");
    let reply = text(&r.reply_to(&asked, false));
    assert!(reply.starts_with("Good. ") && reply.contains("left on report"));
    assert!(confirm(&r.in_app("Stremio", 9)).is_none(), "hushed");
    assert!(confirm(&r.in_app("Stremio", 2)).is_some());
    assert!(r.facts().is_empty());
}

#[test]
fn an_app_that_is_part_of_the_job_is_remembered_and_can_be_undone() {
    let mut r = focused();
    let asked = r.in_app("Figma", 4);
    let reply = text(&r.reply_to(&asked, true));
    assert!(reply.contains("type: forget Figma"), "{reply}");
    assert_eq!(r.facts(), ["Figma counts as work"]);
    assert!(confirm(&r.in_app("figma", 20)).is_none());
    let forget = r.typed("forget Figma");
    r.reply_to(&forget, true);
    assert!(confirm(&r.in_app("Figma", 5)).is_some());
}

#[test]
fn a_look_elsewhere_and_back_is_not_drifting() {
    let mut r = focused();
    for _ in 0..4 {
        assert!(confirm(&r.in_app("Stremio", 3)).is_none());
        assert!(confirm(&r.in_app("Code", 1)).is_none());
    }
}

#[test]
fn drifting_is_left_alone_when_quiet_muted_untracked_or_not_focusing() {
    let mut quiet = focused();
    quiet.send(BodyEvent::QuietChanged { quiet: true });
    assert!(confirm(&quiet.in_app("Stremio", 8)).is_none());
    quiet.send(BodyEvent::QuietChanged { quiet: false });
    assert!(confirm(&quiet.in_app("Stremio", 1)).is_some());
    let mut muted = focused();
    muted.typed("stop nagging about drifting");
    assert!(confirm(&muted.in_app("Stremio", 8)).is_none());
    let mut off = rig(10, 0);
    off.mind.settings.track_apps = false;
    off.typed("focus 60m on report");
    off.in_app("Code", 2);
    assert!(confirm(&off.in_app("Stremio", 8)).is_none());
    let mut idle = rig(10, 0);
    idle.in_app("Code", 2);
    assert!(confirm(&idle.in_app("Stremio", 8)).is_none());
}

#[test]
fn the_end_of_the_session_does_not_wait_for_the_drift_question() {
    let mut r = rig(10, 0);
    r.typed("focus 8m on report");
    r.in_app("Code", 2);
    assert!(confirm(&r.in_app("Stremio", 4)).is_some());
    let over = r.work(3);
    assert!(text(&over).contains("report"), "{over:?}");
}

// ---- splitting ---------------------------------------------------------------------------

#[test]
fn without_a_model_he_asks_for_the_steps_and_brings_them_up_in_turn() {
    let mut r = rig(10, 0);
    r.typed("plan Q4 report, gym");
    assert!(text(&r.typed("split the report")).starts_with("What are the steps for Q4 report?"));
    let split = text(&r.typed("outline, draft it, send"));
    assert!(split.starts_with("Split. First: outline."), "{split}");
    let list = text(&r.typed("tasks"));
    assert!(list.contains("1. Q4 report (main), next: outline\n2. gym"));
    assert_eq!(r.mind.view().tasks[0].note, "next: outline");

    // "done" with several tasks open still asks which; a step's words will do.
    assert!(text(&r.typed("done outline")).contains("Next: draft it."));
    assert!(text(&r.typed("focus 5m on draft")).contains("First: draft it."));
    assert_eq!(r.mind.open_tasks_for_test().len(), 2, "no new task");
    let over = r.work(5);
    assert!(text(&over).contains("draft it"), "{over:?}");
    assert!(text(&r.reply_to(&over, true)).contains("Next: send."));
    let last = r.typed("done send");
    assert!(text(&last).contains("last step of Q4 report"));
    r.reply_to(&last, true);
    assert_eq!(r.mind.open_tasks_for_test(), ["gym"]);
}

#[test]
fn done_with_its_name_finishes_a_task_whatever_steps_are_left() {
    let mut r = rig(10, 0);
    r.typed("add report");
    r.typed("split report");
    r.typed("outline the report, draft");
    r.typed("done report");
    assert!(r.mind.open_tasks_for_test().is_empty());
}

#[test]
fn one_thing_without_a_comma_is_not_taken_as_the_steps() {
    let mut r = rig(10, 0);
    r.typed("add report");
    r.typed("split report");
    r.typed("what a strange morning");
    assert!(
        r.mind
            .next_step(&tasks::open(&r.mind.db).unwrap()[0])
            .is_none()
    );
}

#[test]
fn a_models_steps_need_a_yes() {
    let offer = |answer: &str| {
        let mut r = rig(10, 0);
        r.mind.settings.llm = true;
        r.typed("add report");
        assert!(lines(&r.typed("split report")).is_empty());
        assert_eq!(r.mind.view().doing, "Thinking");
        let asked = r.mind.next_request().expect("asked");
        assert!(asked.prompt.contains("into steps: report"));
        let said = commands(r.mind.answered_by_model(asked.id, Ok(answer.into())));
        (r, said)
    };
    let good = "Here you go:\nSTEP: Open last month's file.\nSTEP: \u{1f389}\nSTEP: Write the summary\nKEEP you: x";
    let (mut r, said) = offer(good);
    assert_eq!(
        text(&said),
        "report, in steps:\n1. Open last month's file\n2. Write the summary"
    );
    let step = |r: &Rig| {
        let task = tasks::open(&r.mind.db).unwrap().remove(0);
        r.mind.next_step(&task).map(|s| s.text)
    };
    assert_eq!(step(&r), None, "nothing before the yes");
    r.reply_to(&said, true);
    assert_eq!(step(&r).as_deref(), Some("Open last month's file"));
    assert!(r.facts().is_empty());

    let (mut r, said) = offer(good);
    r.reply_to(&said, false);
    assert_eq!(step(&r), None);

    let (mut r, said) = offer("I would start with the summary.");
    assert!(text(&said).starts_with("What are the steps"));
    r.typed("one thing, another thing");
    assert_eq!(step(&r).as_deref(), Some("one thing"));
}

// ---- the question of the day ------------------------------------------------------------------

fn curious() -> Rig {
    let mut r = rig(10, 0);
    r.mind.db.execute("DELETE FROM muted", []).unwrap();
    // Breaks have their own tests.
    r.mind.settings.break_after_minutes = 0;
    r
}

#[test]
fn one_question_a_day_at_a_quiet_moment_and_the_answer_is_kept() {
    let mut r = curious();
    assert!(confirm(&r.work(58)).is_none(), "only just sat down");
    let asked = r.work(3);
    assert!(text(&asked).contains("What does a good day look like"));
    let box_opened = r.reply_to(&asked, true);
    assert!(matches!(&box_opened[..], [BrainCommand::Prompt { .. }]));
    let noted = text(&r.typed("Done by six with the report sent"));
    assert!(noted.starts_with("Noted: "), "{noted}");
    let kept = "What a good day looks like: Done by six with the report sent";
    assert_eq!(r.facts(), [kept]);
    assert!(confirm(&r.work(180)).is_none(), "one a day");
    r.pass(21 * 60);
    assert!(text(&r.work(5)).contains("best thinking"));
}

#[test]
fn while_he_waits_for_the_answer_a_command_is_still_a_command() {
    let mut r = curious();
    let asked = r.work(61);
    r.reply_to(&asked, true);
    assert!(text(&r.typed("timer 10m")).contains("10m timer"));
    r.typed("add report");
    assert!(
        r.mind.open_tasks_for_test().is_empty(),
        "that was the answer"
    );
    assert_eq!(r.facts().len(), 1);
}

#[test]
fn he_does_not_ask_while_focusing_and_eases_off_when_ignored() {
    let mut r = curious();
    r.typed("focus 3h on report");
    assert!(confirm(&r.work(120)).is_none());
    let mut r = curious();
    let mut asked = Vec::new();
    for day in 0..12 {
        if confirm(&r.work(62)).is_some() {
            asked.push(day);
        }
        r.pass(23 * 60 - 2);
    }
    assert_eq!(asked, [0, 1, 2, 9]);
    let mut hushed = curious();
    hushed.typed("talk 0");
    assert!(confirm(&hushed.work(90)).is_none());
}

// ---- the score -----------------------------------------------------------------------------------

#[test]
fn the_evening_asks_for_a_score_and_the_week_shows_them() {
    let mut r = rig(9, 0);
    r.typed("plan report, gym");
    r.typed("done gym");
    assert!(text(&r.typed("7")).contains("type done 7"), "too early");
    assert!(!text(&r.typed("debrief")).contains("1 to 10"));
    r.pass(12 * 60);
    let debrief = text(&r.work(3));
    assert!(debrief.ends_with("Type the number."), "{debrief}");
    assert!(text(&r.typed("8")).starts_with("8 of 10."));
    r.mind.settings.llm = true;
    r.typed("was today any good?");
    let asked = r.mind.next_request().expect("asked").prompt;
    assert!(asked.contains("given today 8 of 10"), "{asked}");
    r.mind.settings.llm = false;
    assert!(!text(&r.typed("debrief")).contains("1 to 10"), "has one");
    // After midnight it is still last night's; a new one replaces the old.
    r.pass(4 * 60);
    r.typed("rate 3");
    let week = text(&r.typed("week"));
    assert!(week.ends_with("How the days went: Tue 3."), "{week}");
    r.pass(20 * 60);
    r.typed("6/10");
    let week = text(&r.typed("week"));
    assert!(week.ends_with("Tue 3, Wed 6."), "{week}");
    r.pass(60);
    let diary = r.mind.memory_view("").diary;
    assert!(
        diary.iter().any(|(_, _, score)| *score == Some(3)),
        "{diary:?}"
    );
}
