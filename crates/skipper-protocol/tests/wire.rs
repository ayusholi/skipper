//! Every message survives a trip through JSON.

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use skipper_protocol::{
    Action, AppTime, BodyEvent, BrainCommand, DeviceKind, Duty, Envelope, Hand, IconKind, Mood,
    Outcome, PROTOCOL_VERSION, Paint, Place, ReflexKind, Repo, SoundName, Work,
};

fn body_events() -> Vec<(&'static str, BodyEvent)> {
    use BodyEvent::*;
    vec![
        (
            "hello",
            Hello {
                body_id: "laptop-1".into(),
                device: DeviceKind::Laptop,
            },
        ),
        (
            "hello",
            Hello {
                body_id: "phone-1".into(),
                device: DeviceKind::Phone,
            },
        ),
        (
            "user_text",
            UserText {
                text: "remind me in 5m to \"stretch\" — now".into(),
                age_seconds: 90,
            },
        ),
        (
            "confirm_answer",
            ConfirmAnswer {
                request_id: "r1".into(),
                yes: false,
            },
        ),
        ("bubble_clicked", BubbleClicked { id: None }),
        (
            "bubble_clicked",
            BubbleClicked {
                id: Some("reminder-4".into()),
            },
        ),
        ("quiet_changed", QuietChanged { quiet: true }),
        (
            "activity_ended",
            ActivityEnded {
                activity: "sweep_dust".into(),
                outcome: Outcome::Interrupted,
            },
        ),
        (
            "reflex",
            Reflex {
                kind: ReflexKind::WavedHello,
            },
        ),
        ("robot_clicked", RobotClicked),
        (
            "user_active",
            UserActive {
                seconds: 3000,
                idle_seconds: 12,
            },
        ),
        (
            "back",
            Back {
                work: Work::default(),
            },
        ),
        ("user_idle", UserIdle { seconds: 301 }),
        (
            "app_idle",
            AppIdle {
                window_id: 0x0120_0003,
                wm_class: "Gimp".into(),
                title: "untitled".into(),
                pid: Some(4242),
                idle_minutes: 25,
                memory_mb: 640,
                windows: 3,
            },
        ),
        (
            "app_idle",
            AppIdle {
                window_id: 7,
                wm_class: "Xterm".into(),
                title: String::new(),
                pid: None,
                idle_minutes: 0,
                memory_mb: 0,
                windows: 1,
            },
        ),
        (
            "usage",
            Usage {
                spans: vec![AppTime {
                    hour: 1_797_980_400,
                    app: "Brave".into(),
                    millis: 41_500,
                    switches: 2,
                }],
                front: Some("Brave".into()),
            },
        ),
        (
            "app_closed",
            AppClosed {
                window_id: 7,
                wm_class: "Xterm".into(),
            },
        ),
        (
            "awake",
            Awake {
                work: Work {
                    repo: Some(Repo {
                        name: "skipper".into(),
                        branch: Some("main".into()),
                        last_commit: Some("feat: he wakes up".into()),
                        minutes_ago: 3,
                    }),
                    app: Some("Code".into()),
                },
            },
        ),
        ("fullscreen_changed", FullscreenChanged { fullscreen: true }),
        (
            "action_result",
            ActionResult {
                request_id: "r2".into(),
                ok: false,
                detail: Some("still open".into()),
            },
        ),
        (
            "action_result",
            ActionResult {
                request_id: "r3".into(),
                ok: true,
                detail: None,
            },
        ),
    ]
}

fn brain_commands() -> Vec<(&'static str, BrainCommand)> {
    use BrainCommand::*;
    let run = |action| RunAction {
        request_id: "r4".into(),
        action,
    };
    vec![
        (
            "say",
            Say {
                text: "Stand up.".into(),
                mood: Mood::Alert,
                sticky: true,
                sound: Some(SoundName::Trill),
                id: Some("reminder-4".into()),
            },
        ),
        (
            "say",
            Say {
                text: "Noted.".into(),
                mood: Mood::Idle,
                sticky: false,
                sound: None,
                id: None,
            },
        ),
        (
            "set_mood",
            SetMood {
                mood: Mood::Sleeping,
            },
        ),
        (
            "ask_confirm",
            AskConfirm {
                request_id: "r1".into(),
                text: "Close Gimp?".into(),
                yes_label: "Close".into(),
                no_label: "Leave it".into(),
            },
        ),
        (
            "show_icon",
            ShowIcon {
                icon: IconKind::Mail,
                tooltip: "2 new".into(),
                url: Some("https://example.com/inbox".into()),
            },
        ),
        (
            "show_icon",
            ShowIcon {
                icon: IconKind::Idea,
                tooltip: "check".into(),
                url: None,
            },
        ),
        (
            "clear_icon",
            ClearIcon {
                icon: IconKind::Mail,
            },
        ),
        ("run_action", run(Action::CloseWindow { window_id: 7 })),
        (
            "run_action",
            run(Action::OpenUrl {
                url: "https://example.com".into(),
            }),
        ),
        (
            "run_action",
            run(Action::OpenApp {
                app: "org.gnome.Calculator".into(),
            }),
        ),
        (
            "run_action",
            run(Action::CloseApp {
                app: "brave".into(),
            }),
        ),
        ("set_quiet", SetQuiet { quiet: true }),
        ("focus", Focus { seconds_left: 2700 }),
        (
            "prompt",
            Prompt {
                request_id: "work-1".into(),
                hint: "main thing, second".into(),
            },
        ),
        (
            "mail",
            Mail {
                waiting: true,
                chime: false,
            },
        ),
        (
            "perform",
            Perform {
                activity: "sweep_dust".into(),
                place: Place::NearWork,
                line: Some("Dust. Hostile.".into()),
                asked: false,
            },
        ),
        (
            "perform",
            Perform {
                activity: "stretch".into(),
                place: Place::Here,
                line: None,
                asked: false,
            },
        ),
        (
            "corner",
            Corner {
                cubes: vec![false, true],
                plant: 3,
                kept: 2,
                painting: vec![0, 45, 90, 0, 30, 0, 0],
                show: true,
            },
        ),
        (
            "crew",
            Crew {
                members: vec![Hand {
                    paint: Paint::Blue,
                    mood: Mood::Thinking,
                    duty: Duty::CatchUp,
                }],
            },
        ),
        (
            "nudge",
            Nudge {
                text: "Mail from A: b.".into(),
            },
        ),
        (
            "clear_icon",
            ClearIcon {
                icon: IconKind::Note,
            },
        ),
    ]
}

fn round_trip<T>(kind: &str, message: T)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug + Clone,
{
    let sent = Envelope::new(message);
    let text = serde_json::to_string(&sent).unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["type"], kind, "{text}");
    assert_eq!(value["protocol_version"], PROTOCOL_VERSION, "{text}");
    let got: Envelope<T> = serde_json::from_str(&text).unwrap();
    assert_eq!(got, sent, "{text}");
}

#[test]
fn every_body_event_round_trips() {
    for (kind, event) in body_events() {
        round_trip(kind, event);
    }
}

#[test]
fn every_brain_command_round_trips() {
    for (kind, command) in brain_commands() {
        round_trip(kind, command);
    }
}

/// A new variant fails to compile here until it has a sample above.
#[test]
fn no_message_type_is_left_untested() {
    let body: std::collections::HashSet<usize> = body_events()
        .iter()
        .map(|(_, e)| match e {
            BodyEvent::Hello { .. } => 0,
            BodyEvent::UserText { .. } => 1,
            BodyEvent::ConfirmAnswer { .. } => 2,
            BodyEvent::BubbleClicked { .. } => 3,
            BodyEvent::RobotClicked => 4,
            BodyEvent::UserActive { .. } => 5,
            BodyEvent::UserIdle { .. } => 6,
            BodyEvent::AppIdle { .. } => 7,
            BodyEvent::AppClosed { .. } => 8,
            BodyEvent::Awake { .. } => 9,
            BodyEvent::FullscreenChanged { .. } => 10,
            BodyEvent::ActionResult { .. } => 11,
            BodyEvent::QuietChanged { .. } => 12,
            BodyEvent::ActivityEnded { .. } => 13,
            BodyEvent::Reflex { .. } => 14,
            BodyEvent::Back { .. } => 15,
            BodyEvent::Usage { .. } => 16,
        })
        .collect();
    assert_eq!(body.len(), 17);
    let brain: std::collections::HashSet<usize> = brain_commands()
        .iter()
        .map(|(_, c)| match c {
            BrainCommand::Say { .. } => 0,
            BrainCommand::SetMood { .. } => 1,
            BrainCommand::AskConfirm { .. } => 2,
            BrainCommand::ShowIcon { .. } => 3,
            BrainCommand::ClearIcon { .. } => 4,
            BrainCommand::RunAction { .. } => 5,
            BrainCommand::SetQuiet { .. } => 6,
            BrainCommand::Mail { .. } => 7,
            BrainCommand::Nudge { .. } => 8,
            BrainCommand::Perform { .. } => 9,
            BrainCommand::Focus { .. } => 10,
            BrainCommand::Prompt { .. } => 11,
            BrainCommand::Corner { .. } => 12,
            BrainCommand::Crew { .. } => 13,
        })
        .collect();
    assert_eq!(brain.len(), 14);
}

/// The wire format itself, so a rename can't slip through unnoticed.
#[test]
fn the_json_looks_like_this() {
    let hello = Envelope::new(BodyEvent::Hello {
        body_id: "laptop-1".into(),
        device: DeviceKind::Laptop,
    });
    assert_eq!(
        serde_json::to_value(&hello).unwrap(),
        json!({"protocol_version": 8, "type": "hello", "body_id": "laptop-1", "device": "laptop"})
    );
    let close = Envelope::new(BrainCommand::RunAction {
        request_id: "r9".into(),
        action: Action::CloseWindow { window_id: 7 },
    });
    assert_eq!(
        serde_json::to_value(&close).unwrap(),
        json!({"protocol_version": 8, "type": "run_action", "request_id": "r9",
               "action": {"type": "close_window", "window_id": 7}})
    );
}

#[test]
fn junk_is_rejected() {
    for text in [
        "{}",
        r#"{"protocol_version":1}"#,
        r#"{"type":"awake"}"#,
        r#"{"protocol_version":2,"type":"dance"}"#,
        r#"{"protocol_version":1,"type":"user_text"}"#,
        r#"{"protocol_version":1,"type":"user_idle","seconds":-1}"#,
    ] {
        assert!(
            serde_json::from_str::<Envelope<BodyEvent>>(text).is_err(),
            "{text}"
        );
    }
}

#[test]
fn icon_kinds_are_spelled_like_this() {
    use IconKind::*;
    let all = [
        Mail,
        MailBill,
        MailParcel,
        MailSecurity,
        MailCalendar,
        Note,
        Idea,
    ];
    assert_eq!(
        serde_json::to_value(all).unwrap(),
        json!([
            "mail",
            "mail_bill",
            "mail_parcel",
            "mail_security",
            "mail_calendar",
            "note",
            "idea"
        ])
    );
}

/// Everything the body can't see may be left out.
#[test]
fn awake_with_nothing_known() {
    let awake: Envelope<BodyEvent> =
        serde_json::from_str(r#"{"protocol_version":8,"type":"awake"}"#).unwrap();
    assert_eq!(
        awake.message,
        BodyEvent::Awake {
            work: Work::default()
        }
    );
    let awake = Envelope::new(BodyEvent::Awake {
        work: Work {
            repo: None,
            app: Some("Code".into()),
        },
    });
    assert_eq!(
        serde_json::to_value(&awake).unwrap(),
        json!({"protocol_version": 8, "type": "awake",
               "work": {"repo": null, "app": "Code"}})
    );
}

#[test]
fn the_new_fields_may_be_left_out() {
    let typed: Envelope<BodyEvent> =
        serde_json::from_str(r#"{"protocol_version":2,"type":"user_text","text":"x"}"#).unwrap();
    assert_eq!(
        typed.message,
        BodyEvent::UserText {
            text: "x".into(),
            age_seconds: 0
        }
    );
}

#[test]
fn perform_wire_shape() {
    let perform = Envelope::new(BrainCommand::Perform {
        activity: "sweep_dust".into(),
        place: Place::NearWork,
        line: None,
        asked: false,
    });
    let text = serde_json::to_string(&perform).unwrap();
    assert_eq!(
        text,
        r#"{"protocol_version":8,"type":"perform","activity":"sweep_dust","place":"near_work","line":null,"asked":false}"#
    );
    let back: Envelope<BrainCommand> = serde_json::from_str(&text).unwrap();
    assert_eq!(back, perform);
}

#[test]
fn perform_without_line_parses() {
    let got: Envelope<BrainCommand> = serde_json::from_str(
        r#"{"protocol_version":8,"type":"perform","activity":"stretch","place":"here"}"#,
    )
    .unwrap();
    assert_eq!(
        got.message,
        BrainCommand::Perform {
            activity: "stretch".into(),
            place: Place::Here,
            line: None,
            asked: false,
        }
    );
}

#[test]
fn activity_ended_wire_shape() {
    let ended = Envelope::new(BodyEvent::ActivityEnded {
        activity: "sweep_dust".into(),
        outcome: Outcome::Skipped,
    });
    assert_eq!(
        serde_json::to_value(&ended).unwrap(),
        json!({"protocol_version": 8, "type": "activity_ended",
               "activity": "sweep_dust", "outcome": "skipped"})
    );
}

#[test]
fn reflex_wire_shape() {
    let reflex = Envelope::new(BodyEvent::Reflex {
        kind: ReflexKind::WavedGoodbye,
    });
    assert_eq!(
        serde_json::to_value(&reflex).unwrap(),
        json!({"protocol_version": 8, "type": "reflex", "kind": "waved_goodbye"})
    );
}

#[test]
fn an_older_hand_gets_the_gear() {
    let hand: Hand = serde_json::from_str(r#"{"paint":"blue","mood":"idle"}"#).unwrap();
    assert_eq!(hand.duty, Duty::Several);
}
