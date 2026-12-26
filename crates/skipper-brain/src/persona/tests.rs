use std::time::Duration;

use super::*;

fn engine() -> Persona {
    Persona::new(Config::builtin(), 3)
}

fn at(minutes: u64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 + minutes as i64 * 60).unwrap()
}

fn calm() -> Context {
    Context {
        quiet: false,
        muted: false,
        sass: 2,
        trust: 0.5,
    }
}

const EVERY: [Stimulus; 9] = [
    Stimulus::Poked,
    Stimulus::Wake,
    Stimulus::WorkedTooLong,
    Stimulus::AppIdle,
    Stimulus::ReminderDue {
        important: false,
        overdue: false,
    },
    Stimulus::ReminderDue {
        important: true,
        overdue: true,
    },
    Stimulus::SecurityMail,
    Stimulus::CloseDone,
    Stimulus::CloseFailed,
];

#[test]
fn traits_and_appraisals_load_and_are_in_range() {
    let c = Config::builtin();
    let t = c.traits;
    for v in [t.decisiveness, t.deadpan, t.protectiveness, t.talkativeness] {
        assert!((0.0..=1.0).contains(&v), "{v}");
    }
    assert_eq!(c.half_life_minutes, 180);
    let table = appraisal::Table::builtin();
    for &a in appraisal::Appraisal::ALL {
        assert!(table.get(a).is_some(), "{a:?}");
    }
    use appraisal::Appraisal::*;
    assert_eq!(table.get(BreakNudgeIgnored).unwrap().irritation, 0.15);
    assert_eq!(table.get(Thanks).unwrap().pride, 0.2);
    assert_eq!(table.get(OfferAccepted).unwrap().pride, 0.1);
    assert_eq!(table.get(LongStretchLate).unwrap().concern, 0.2);
}

#[test]
fn mood_drifts_halfway_home_in_three_hours_and_stays_in_range() {
    let mut e = engine();
    let home = e.mood(at(0));
    for _ in 0..20 {
        e.appraise(appraisal::Appraisal::Thanks, at(0));
    }
    let high = e.mood(at(0)).pride;
    assert_eq!(high, 1.0);
    let later = e.mood(at(180)).pride;
    assert!((later - (home.pride + (high - home.pride) / 2.0)).abs() < 0.001);
    assert!((e.mood(at(60 * 100)).pride - home.pride).abs() < 0.001);
}

#[test]
fn each_event_gets_the_expected_behaviour_when_all_is_calm() {
    use Behaviour::*;
    let want = [
        Quip,
        Quip,
        Nudge,
        OfferAction,
        Nudge,
        Nudge,
        Nudge,
        Quip,
        Quip,
    ];
    for (stimulus, want) in EVERY.into_iter().zip(want) {
        assert_eq!(
            engine().decide(stimulus, calm(), at(0)),
            want,
            "{stimulus:?}"
        );
    }
}

#[test]
fn quiet_means_faces_only_except_reminders() {
    let quiet = Context {
        quiet: true,
        ..calm()
    };
    for stimulus in EVERY {
        let did = engine().decide(stimulus, quiet, at(0));
        if matches!(stimulus, Stimulus::ReminderDue { .. }) {
            assert_eq!(did, Behaviour::Nudge);
        } else {
            assert!(
                matches!(did, Behaviour::FaceOnly | Behaviour::StayQuiet),
                "{stimulus:?} {did:?}"
            );
        }
    }
}

#[test]
fn a_serious_event_is_never_a_joke() {
    let keen = Context { sass: 3, ..calm() };
    for stimulus in [
        Stimulus::SecurityMail,
        Stimulus::ReminderDue {
            important: true,
            overdue: true,
        },
    ] {
        assert!(stimulus.is_serious());
        assert!(
            !engine()
                .scores(stimulus, keen, at(0))
                .iter()
                .any(|(b, _)| *b == Behaviour::Quip)
        );
    }
    assert!(
        !Stimulus::ReminderDue {
            important: true,
            overdue: false
        }
        .is_serious()
    );
    assert!(
        !Stimulus::ReminderDue {
            important: false,
            overdue: true
        }
        .is_serious()
    );
}

#[test]
fn muted_means_silent() {
    let muted = Context {
        muted: true,
        ..calm()
    };
    assert_eq!(
        engine().decide(Stimulus::WorkedTooLong, muted, at(0)),
        Behaviour::StayQuiet
    );
}

#[test]
fn llm_say_is_listed_scores_nothing_and_never_wins() {
    for stimulus in EVERY {
        for quiet in [false, true] {
            let ctx = Context { quiet, ..calm() };
            let mut e = engine();
            for (b, score) in e.scores(stimulus, ctx, at(0)) {
                if b == Behaviour::LlmSay {
                    assert_eq!(score, 0.0);
                }
            }
            assert_ne!(e.decide(stimulus, ctx, at(0)), Behaviour::LlmSay);
        }
    }
    assert!(
        engine()
            .scores(Stimulus::Poked, calm(), at(0))
            .iter()
            .any(|(b, _)| *b == Behaviour::LlmSay)
    );
}

#[test]
fn a_behaviour_cools_down_before_it_comes_again() {
    let mut e = engine();
    assert_eq!(
        e.decide(Stimulus::WorkedTooLong, calm(), at(0)),
        Behaviour::Nudge
    );
    assert_ne!(
        e.decide(Stimulus::WorkedTooLong, calm(), at(5)),
        Behaviour::Nudge
    );
    assert_eq!(
        e.decide(Stimulus::WorkedTooLong, calm(), at(31)),
        Behaviour::Nudge
    );
    // The user's own reminders have no cooldown.
    let due = Stimulus::ReminderDue {
        important: false,
        overdue: false,
    };
    e.decide(due, calm(), at(40));
    assert_eq!(e.decide(due, calm(), at(40)), Behaviour::Nudge);
}

#[test]
fn risk_levels() {
    assert!(may_act(Risk::Auto, false));
    assert!(!may_act(Risk::Confirm, false));
    assert!(may_act(Risk::Confirm, true));
    assert!(!may_act(Risk::Never, true));
}

#[test]
fn irritation_picks_sharp_lines_pride_smug_ones_and_polite_stays_polite() {
    let bank = bank::Bank::builtin();
    let mut writer = writer::QuipWriter::new(bank::Bank::builtin(), 5);
    let mut say = |sass, irritation, pride, plain| {
        let mood = mood::Levels {
            energy: 0.5,
            irritation,
            pride,
            concern: 0.0,
        };
        writer
            .write(&writer::LineRequest {
                event: event::Event::Click,
                sass,
                mood,
                vars: &[],
                plain,
            })
            .unwrap()
    };
    assert!(
        bank.lines(event::Event::Click, 2)
            .contains(&say(2, 0.1, 0.3, false))
    );
    assert!(
        bank.sharp(event::Event::Click)
            .contains(&say(2, 0.8, 0.3, false))
    );
    assert!(
        bank.smug(event::Event::Click)
            .contains(&say(2, 0.1, 0.8, false))
    );
    assert!(
        bank.lines(event::Event::Click, 0)
            .contains(&say(0, 0.9, 0.9, false))
    );
    assert!(
        bank.lines(event::Event::Click, 0)
            .contains(&say(3, 0.9, 0.9, true))
    );
}

#[test]
fn topics_are_recognised_by_the_usual_words() {
    use relationship::Topic;
    for (words, topic) in [
        ("breaks", Topic::Breaks),
        ("taking breaks", Topic::Breaks),
        ("apps", Topic::Apps),
        ("closing apps", Topic::Apps),
        ("greetings", Topic::Greetings),
        ("chatter", Topic::Chatter),
        ("questions", Topic::Questions),
        ("drifting", Topic::Drifting),
    ] {
        assert_eq!(Topic::parse(words), Some(topic), "{words}");
    }
    assert_eq!(
        Topic::parse("reminders"),
        None,
        "your own reminders can't be muted"
    );
    assert_eq!(Topic::parse("the weather"), None);
}

#[test]
fn trust_rises_slowly_and_falls_faster() {
    let db = crate::db::open_in_memory().unwrap();
    let start = relationship::trust(&db).unwrap();
    relationship::record(&db, relationship::NudgeKind::App, true, at(0)).unwrap();
    let up = relationship::trust(&db).unwrap() - start;
    relationship::record(&db, relationship::NudgeKind::App, false, at(1)).unwrap();
    let down = start + up - relationship::trust(&db).unwrap();
    assert!(up > 0.0 && up <= 0.05 && down > up, "{up} {down}");
    assert_eq!(
        relationship::tally(&db, relationship::NudgeKind::App).unwrap(),
        (1, 1)
    );
    let _ = Duration::ZERO;
}

#[test]
fn the_decision_says_why() {
    let mut e = engine();
    let first = e.deliberate(Stimulus::WorkedTooLong, calm(), at(0));
    assert_eq!(first.winner, Behaviour::Nudge);
    assert!(first.ranked.windows(2).all(|w| w[0].1 >= w[1].1));
    assert!(first.why.starts_with("beat "), "{}", first.why);
    let again = e.deliberate(Stimulus::WorkedTooLong, calm(), at(5));
    assert_eq!(again.why, "nudge cooling down, 25m left");
    let muted = Context {
        muted: true,
        ..calm()
    };
    assert_eq!(
        e.deliberate(Stimulus::AppIdle, muted, at(0)).why,
        "topic muted"
    );
    let quiet = Context {
        quiet: true,
        ..calm()
    };
    assert!(
        e.deliberate(Stimulus::AppIdle, quiet, at(0))
            .why
            .starts_with("quiet hours")
    );
    let due = Stimulus::ReminderDue {
        important: false,
        overdue: false,
    };
    assert_eq!(
        e.deliberate(due, quiet, at(0)).why,
        "your own reminder, always told"
    );
}

#[test]
fn mood_changes_the_greeting() {
    let bank = bank::Bank::builtin();
    use event::Event::*;
    for greeting in [
        GreetingMorning,
        GreetingAfternoon,
        GreetingEvening,
        GreetingNight,
    ] {
        assert!(!bank.sharp(greeting).is_empty(), "{greeting:?}");
        assert!(!bank.smug(greeting).is_empty(), "{greeting:?}");
    }
}
