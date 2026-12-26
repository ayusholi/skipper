//! Activity scripts as data: the step language and the catalogue loaded from TOML.

use std::collections::HashMap;

use serde::Deserialize;
use skipper_protocol::Place;

use crate::render::animation::Expression;
use crate::render::arm::Move;
use crate::render::gear::{Spot, Thing};
use crate::sound::Sound;

/// One step of a script. Internally tagged by `do` in the TOML.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// Walk to the place the activity was given, or `to` another.
    Go {
        to: Option<Place>,
        #[serde(default)]
        speed: Speed,
        #[serde(default)]
        facing: Gait,
    },
    /// A relative move in logical pixels.
    Nudge {
        dx: f32,
        #[serde(default)]
        dy: f32,
        ms: u32,
        #[serde(default)]
        facing: Gait,
        /// May carry the window up to 70% of its width past a left or right screen edge.
        #[serde(default)]
        offscreen: bool,
        /// Go straight on to the next step meanwhile.
        #[serde(default)]
        along: bool,
    },
    /// Change the face for `ms`. `"keep"` leaves it alone.
    Face {
        expression: String,
        #[serde(default)]
        ms: u32,
        /// Keep it on while the next steps run, until the next `Face`.
        #[serde(default)]
        along: bool,
    },
    /// One arm move. `any` picks a side at random.
    Arm {
        side: SideName,
        #[serde(rename = "move")]
        r#move: String,
    },
    /// Both arms at once.
    Arms {
        left: String,
        right: String,
    },
    /// Tween the named pose fields to these values over `ms`.
    Body {
        ms: u32,
        head_tilt: Option<f32>,
        crouch: Option<f32>,
        lean: Option<f32>,
        hop: Option<f32>,
        /// Turns on the spot. Counted from nought again once done, so `1.0` twice is two turns.
        spin: Option<f32>,
        /// Somersaults backward, counted the same way.
        flip: Option<f32>,
        lie: Option<f32>,
        /// Sideways shake in logical px.
        jolt: Option<f32>,
        /// How far the cable at his back hangs out, 0..=1.
        cable: Option<f32>,
        /// Degrees the head is turned, + ahead of him.
        head_turn: Option<f32>,
        /// Degrees the head is bent, + down.
        nod: Option<f32>,
        /// Off the ground, 0..=1: his shadow goes.
        aloft: Option<f32>,
        /// Go straight on to the next step while this happens.
        #[serde(default)]
        along: bool,
    },
    /// A one-shot screen effect, on entering the step.
    Effect {
        name: String,
    },
    Sound {
        cue: String,
    },
    Wait {
        ms: u32,
    },
    Turn {
        #[serde(default)]
        to: Way,
    },
    /// Move an arm over `ms` and keep it there until `let_go`. Angles as in `render::arm`.
    Reach {
        side: SideName,
        shoulder: f32,
        elbow: f32,
        #[serde(default = "closed")]
        grip: f32,
        ms: u32,
        #[serde(default)]
        along: bool,
    },
    /// Fold both arms away.
    LetGo,
    /// Bring out a thing, or move it over `ms` from how it was. What isn't given stays as it
    /// was; to begin with that is nought, and a size of 1.
    Prop {
        thing: Thing,
        /// Which one, where there are several.
        #[serde(default)]
        n: u8,
        /// In a hand, before his chest, or in the yard: beside him, where it stays when he goes.
        at: Option<Spot>,
        /// Logical px from there, + ahead of him and + down. The yard is measured from the
        /// floor under him as he stood when the first thing was put there.
        x: Option<f32>,
        y: Option<f32>,
        /// Degrees, + clockwise as he faces right.
        turn: Option<f32>,
        size: Option<f32>,
        /// Which look of it: a stage of the painting, an open lid.
        mark: Option<u16>,
        /// How far up it flies on the way.
        #[serde(default)]
        arc: f32,
        #[serde(default)]
        ms: u32,
        #[serde(default)]
        along: bool,
    },
    PutAway {
        thing: Thing,
        #[serde(default)]
        n: u8,
    },
    /// Wait for a click on him, `ms` at most, and go on with `then` or `otherwise`.
    AwaitClick {
        ms: u32,
        then: Vec<Step>,
        otherwise: Vec<Step>,
    },
    /// Say the line that came with the activity now, rather than with the first face.
    Say,
    Repeat {
        times: u32,
        steps: Vec<Step>,
    },
    Random {
        of: Vec<Vec<Step>>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// Instantly the other way, side on.
    #[default]
    Round,
    /// Toward the middle of the screen, where there is room for his things.
    Ahead,
}

fn closed() -> f32 {
    1.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    Creep,
    #[default]
    Walk,
    Run,
}

impl Speed {
    /// Logical pixels per second.
    pub fn px_per_sec(self) -> f32 {
        match self {
            Speed::Creep => 25.0,
            Speed::Walk => 60.0,
            Speed::Run => 220.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gait {
    #[default]
    Forward,
    Backward,
    Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideName {
    Left,
    Right,
    Any,
    Both,
}

/// The pose fields a `Body` step tweens to. `None` leaves a field alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyTo {
    pub head_tilt: Option<f32>,
    pub crouch: Option<f32>,
    pub lean: Option<f32>,
    pub hop: Option<f32>,
    pub spin: Option<f32>,
    pub flip: Option<f32>,
    pub lie: Option<f32>,
    pub jolt: Option<f32>,
    pub cable: Option<f32>,
    pub head_turn: Option<f32>,
    pub nod: Option<f32>,
    pub aloft: Option<f32>,
}

/// A one-shot effect drawn over the figure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Spark,
    Bolt,
    /// Take a new cube in both hands. His corner stays as it was until `PutDown`.
    PickUp,
    /// His corner stays as it was until `PutDown`.
    HoldCorner,
    /// Let go: his corner shows what the brain says stands there.
    PutDown,
}

impl Effect {
    /// The effect called `name` in snake_case (as written in activity scripts).
    pub fn from_name(name: &str) -> Option<Effect> {
        match name {
            "spark" => Some(Effect::Spark),
            "bolt" => Some(Effect::Bolt),
            "pick_up" => Some(Effect::PickUp),
            "hold_corner" => Some(Effect::HoldCorner),
            "put_down" => Some(Effect::PutDown),
            _ => None,
        }
    }
}

impl Step {
    /// The pose targets of a `Body` step (`None` for any other step).
    pub fn body_to(&self) -> Option<BodyTo> {
        match *self {
            Step::Body {
                head_tilt,
                crouch,
                lean,
                hop,
                spin,
                flip,
                lie,
                jolt,
                cable,
                head_turn,
                nod,
                aloft,
                ..
            } => Some(BodyTo {
                head_tilt,
                crouch,
                lean,
                hop,
                spin,
                flip,
                lie,
                jolt,
                cable,
                head_turn,
                nod,
                aloft,
            }),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Script {
    #[serde(skip)]
    pub id: String,
    /// May run in quiet hours and under stand down.
    #[serde(default)]
    pub quiet_ok: bool,
    /// He needs the floor ahead of him clear, as he does when his things go there.
    #[serde(default)]
    pub room: bool,
    pub steps: Vec<Step>,
}

impl Script {
    /// Whether any step (inside others too) is a `Go` to the place it was given.
    pub fn goes_to_place(&self) -> bool {
        self.any(|s| matches!(s, Step::Go { to: None, .. }))
    }

    /// Whether he says his line himself, when he gets to it.
    pub fn says(&self) -> bool {
        self.any(|s| matches!(s, Step::Say))
    }

    /// Whether `wanted` comes out at some point.
    pub fn uses(&self, wanted: Thing) -> bool {
        self.any(|s| matches!(s, Step::Prop { thing, .. } if *thing == wanted))
    }

    /// Whether he holds something out to be clicked.
    pub fn invites(&self) -> bool {
        self.any(|s| matches!(s, Step::AwaitClick { .. }))
    }

    /// Whether it needs room beside him.
    pub fn has_yard(&self) -> bool {
        self.room
            || self.any(|s| {
                matches!(
                    s,
                    Step::Prop {
                        at: Some(Spot::Yard),
                        ..
                    }
                )
            })
    }

    /// Whether it's written for the hand that is ahead, not for left and right as we see them.
    pub fn handed(&self) -> bool {
        self.room || self.any(|s| matches!(s, Step::Prop { .. } | Step::Reach { .. }))
    }

    fn any(&self, is: impl Fn(&Step) -> bool) -> bool {
        fn within(steps: &[Step], is: &dyn Fn(&Step) -> bool) -> bool {
            steps.iter().any(|s| {
                is(s)
                    || match s {
                        Step::Repeat { steps, .. } => within(steps, is),
                        Step::Random { of } => of.iter().any(|b| within(b, is)),
                        Step::AwaitClick {
                            then, otherwise, ..
                        } => within(then, is) || within(otherwise, is),
                        _ => false,
                    }
            })
        }
        within(&self.steps, &is)
    }
}

pub struct Catalogue {
    scripts: HashMap<String, Script>,
}

impl Catalogue {
    pub fn builtin() -> Catalogue {
        Catalogue::parse(include_str!("../../assets/choreography.toml"))
    }

    /// Parse a catalogue. Bad entries are logged and skipped.
    pub fn parse(text: &str) -> Catalogue {
        let mut scripts = HashMap::new();
        let table: toml::Table = match text.parse() {
            Ok(t) => t,
            Err(e) => {
                log!("activity scripts: unreadable, none loaded: {e}");
                return Catalogue { scripts };
            }
        };
        for (id, value) in table {
            let mut script = match value.try_into::<Script>() {
                Ok(s) => s,
                Err(e) => {
                    log!("activity script {id}: skipped: {e}");
                    continue;
                }
            };
            script.id = id.clone();
            match validate(&script.steps) {
                Ok(()) if script.steps.is_empty() => {
                    log!("activity script {id}: skipped: no steps")
                }
                Ok(()) => {
                    scripts.insert(id, script);
                }
                Err(why) => log!("activity script {id}: skipped: {why}"),
            }
        }
        Catalogue { scripts }
    }

    pub fn get(&self, id: &str) -> Option<&Script> {
        self.scripts.get(id)
    }

    #[cfg(test)]
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.scripts.keys().map(String::as_str)
    }
}

fn validate(steps: &[Step]) -> Result<(), String> {
    for step in steps {
        match step {
            Step::Face { expression, .. } => {
                if expression != "keep" && Expression::from_name(expression).is_none() {
                    return Err(format!("unknown expression {expression:?}"));
                }
            }
            Step::Arm { r#move, .. } => check_move(r#move)?,
            Step::Arms { left, right } => {
                check_move(left)?;
                check_move(right)?;
            }
            Step::Sound { cue } => {
                if Sound::from_name(cue).is_none() {
                    return Err(format!("unknown sound {cue:?}"));
                }
            }
            Step::Effect { name } => {
                if Effect::from_name(name).is_none() {
                    return Err(format!("unknown effect {name:?}"));
                }
            }
            Step::Repeat { steps, .. } => {
                if steps.is_empty() {
                    return Err("repeat has no steps".into());
                }
                validate(steps)?;
            }
            Step::Random { of } => {
                if of.is_empty() {
                    return Err("random has no branches".into());
                }
                for branch in of {
                    if branch.is_empty() {
                        return Err("random has an empty branch".into());
                    }
                    validate(branch)?;
                }
            }
            Step::Nudge { dx, dy, .. } => {
                if !dx.is_finite() || !dy.is_finite() {
                    return Err("nudge has a non-finite distance".into());
                }
            }
            Step::Body {
                head_tilt,
                crouch,
                lean,
                hop,
                spin,
                flip,
                lie,
                jolt,
                cable,
                head_turn,
                nod,
                aloft,
                ..
            } => {
                let all = [
                    head_tilt, crouch, lean, hop, spin, flip, lie, jolt, cable, head_turn, nod,
                    aloft,
                ];
                if all.iter().any(|v| v.is_some_and(|v| !v.is_finite())) {
                    return Err("body has a non-finite value".into());
                }
            }
            Step::Reach {
                shoulder,
                elbow,
                grip,
                ..
            } => {
                if ![shoulder, elbow, grip].iter().all(|v| v.is_finite()) {
                    return Err("reach has a non-finite value".into());
                }
            }
            Step::Prop {
                x,
                y,
                turn,
                size,
                arc,
                ..
            } => {
                let all = [x, y, turn, size, &Some(*arc)];
                if all.iter().any(|v| v.is_some_and(|v| !v.is_finite())) {
                    return Err("prop has a non-finite value".into());
                }
            }
            Step::AwaitClick {
                then, otherwise, ..
            } => {
                validate(then)?;
                validate(otherwise)?;
            }
            Step::Go { .. }
            | Step::Wait { .. }
            | Step::Turn { .. }
            | Step::LetGo
            | Step::PutAway { .. }
            | Step::Say => {}
        }
    }
    Ok(())
}

fn check_move(name: &str) -> Result<(), String> {
    match Move::from_name(name) {
        Some(_) => Ok(()),
        None => Err(format!("unknown move {name:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_ok_defaults_to_false_and_can_be_set() {
        let c = Catalogue::parse(
            "[a]\nsteps = [{ do = \"wait\", ms = 1 }]\n[b]\nquiet_ok = true\nsteps = [{ do = \"wait\", ms = 1 }]\n",
        );
        assert!(!c.get("a").unwrap().quiet_ok);
        assert!(c.get("b").unwrap().quiet_ok);
    }

    #[test]
    fn goes_to_place_looks_inside_repeat_and_random() {
        let c = Catalogue::parse(
            r#"
[plain]
steps = [{ do = "wait", ms = 1 }, { do = "nudge", dx = 5.0, ms = 10 }]
[direct]
steps = [{ do = "go" }]
[looped]
steps = [{ do = "repeat", times = 2, steps = [{ do = "go" }] }]
[picked]
steps = [{ do = "random", of = [[{ do = "wait", ms = 1 }], [{ do = "go" }]] }]
"#,
        );
        assert!(!c.get("plain").unwrap().goes_to_place());
        assert!(c.get("direct").unwrap().goes_to_place());
        assert!(c.get("looped").unwrap().goes_to_place());
        assert!(c.get("picked").unwrap().goes_to_place());
    }

    #[test]
    fn builtin_parses() {
        let c = Catalogue::builtin();
        let s = c.get("look_around").expect("look_around");
        assert_eq!(s.id, "look_around");
        assert!(!s.steps.is_empty());
        assert!(c.ids().any(|i| i == "look_around"));
    }

    #[test]
    fn a_bad_entry_is_skipped_and_the_rest_load() {
        let c = Catalogue::parse(
            r#"
            [good]
            steps = [ { do = "face", expression = "alert", ms = 100 } ]
            [bad]
            steps = [ { do = "face", expression = "nonsense", ms = 100 } ]
            "#,
        );
        assert!(c.get("good").is_some());
        assert!(c.get("bad").is_none());
    }

    #[test]
    fn unknown_step_kind_is_skipped() {
        let c = Catalogue::parse(
            r#"
            [good]
            steps = [ { do = "wait", ms = 10 } ]
            [odd]
            steps = [ { do = "moonwalk" } ]
            "#,
        );
        assert!(c.get("good").is_some());
        assert!(c.get("odd").is_none());
    }

    #[test]
    fn unknown_fields_and_empty_scripts_are_skipped() {
        let c = Catalogue::parse(
            r#"
            [typo]
            steps = [ { do = "wait", ms = 10, mz = 3 } ]
            [empty]
            steps = []
            [good]
            steps = [ { do = "wait", ms = 10 } ]
            "#,
        );
        assert_eq!(c.ids().collect::<Vec<_>>(), ["good"]);
    }

    #[test]
    fn unknown_move_or_sound_is_skipped() {
        let c = Catalogue::parse(
            r#"
            [m]
            steps = [ { do = "arm", side = "left", move = "flap" } ]
            [m2]
            steps = [ { do = "arms", left = "wave", right = "flap" } ]
            [s]
            steps = [ { do = "sound", cue = "kazoo" } ]
            [ok]
            steps = [ { do = "arm", side = "any", move = "hands_on_hips" },
                      { do = "sound", cue = "static" },
                      { do = "face", expression = "keep", ms = 0 } ]
            "#,
        );
        assert_eq!(c.ids().collect::<Vec<_>>(), ["ok"]);
    }

    #[test]
    fn repeat_and_random_nest() {
        let c = Catalogue::parse(
            r#"
            [nest]
            steps = [
                { do = "repeat", times = 2, steps = [
                    { do = "random", of = [
                        [ { do = "arm", side = "left", move = "wave" } ],
                        [ { do = "body", ms = 200, lean = 0.3 }, { do = "wait", ms = 50 } ],
                    ] },
                ] },
            ]
            [nest_bad]
            steps = [
                { do = "repeat", times = 2, steps = [
                    { do = "random", of = [ [ { do = "sound", cue = "kazoo" } ] ] },
                ] },
            ]
            "#,
        );
        assert!(c.get("nest_bad").is_none());
        let Step::Repeat { times, steps } = &c.get("nest").unwrap().steps[0] else {
            panic!("not a repeat");
        };
        assert_eq!(*times, 2);
        let Step::Random { of } = &steps[0] else {
            panic!("not a random");
        };
        assert_eq!(of.len(), 2);
        assert_eq!(of[1][0].body_to().unwrap().lean, Some(0.3));
    }

    #[test]
    fn empty_loops_and_non_finite_numbers_are_skipped() {
        let c = Catalogue::parse(
            r#"
            [no_branches]
            steps = [ { do = "random", of = [] } ]
            [empty_branch]
            steps = [ { do = "random", of = [ [ { do = "wait", ms = 1 } ], [] ] } ]
            [empty_repeat]
            steps = [ { do = "repeat", times = 3, steps = [] } ]
            [nan_nudge]
            steps = [ { do = "nudge", dx = nan, ms = 100 } ]
            [inf_nudge]
            steps = [ { do = "nudge", dx = 1.0, dy = inf, ms = 100 } ]
            [nan_body]
            steps = [ { do = "body", ms = 100, lean = nan } ]
            [inf_body]
            steps = [ { do = "body", ms = 100, hop = -inf } ]
            [good]
            steps = [ { do = "body", ms = 100, lean = 0.2 } ]
            "#,
        );
        assert_eq!(c.ids().collect::<Vec<_>>(), ["good"]);
    }

    #[test]
    fn defaults_apply() {
        let c = Catalogue::parse(
            r#"
            [g]
            steps = [ { do = "go" }, { do = "nudge", dx = 5.0, ms = 100 } ]
            "#,
        );
        let steps = &c.get("g").unwrap().steps;
        assert_eq!(
            steps[0],
            Step::Go {
                to: None,
                speed: Speed::Walk,
                facing: Gait::Forward
            }
        );
        assert_eq!(
            steps[1],
            Step::Nudge {
                dx: 5.0,
                dy: 0.0,
                ms: 100,
                facing: Gait::Forward,
                offscreen: false,
                along: false,
            }
        );
        assert_eq!(Speed::Run.px_per_sec(), 220.0);
    }

    #[test]
    fn builtin_has_every_e1_activity() {
        let cat = Catalogue::builtin();
        for id in [
            "random_walk",
            "fast_run",
            "tiny_jump",
            "walk_backwards",
            "walk_sideways",
            "tiptoe",
            "confused",
            "sit",
            "nap",
            "yawn",
            "look_around",
            "blink",
            "breathe",
            "scratch_head",
            "clean_self",
            "lean_edge",
            "wake_up",
            "fix_voice_box",
            "edge_peek",
        ] {
            assert!(cat.get(id).is_some(), "{id} is missing or was skipped");
        }
    }

    #[test]
    fn effect_names_parse_and_unknown_ones_are_skipped() {
        assert_eq!(Effect::from_name("spark"), Some(Effect::Spark));
        assert_eq!(Effect::from_name("bolt"), Some(Effect::Bolt));
        assert_eq!(Effect::from_name("confetti"), None);
        let c = Catalogue::parse(
            r#"
            [ok]
            steps = [ { do = "effect", name = "bolt" } ]
            [bad]
            steps = [ { do = "effect", name = "confetti" } ]
            "#,
        );
        assert_eq!(c.ids().collect::<Vec<_>>(), ["ok"]);
    }

    #[test]
    fn emotion_scripts_load_without_skips() {
        let text = include_str!("../../assets/choreography.toml");
        let written: toml::Table = text.parse().unwrap();
        let cat = Catalogue::builtin();
        for id in [
            "curious",
            "laugh",
            "surprised",
            "proud",
            "embarrassed",
            "sad",
            "cry",
            "angry",
            "grumble",
            "excited",
            "big_jump",
        ] {
            let loaded = cat
                .get(id)
                .unwrap_or_else(|| panic!("{id} missing or skipped"));
            let steps = written[id]["steps"].as_array().unwrap().len();
            assert_eq!(loaded.steps.len(), steps, "{id} lost steps");
        }
    }

    #[test]
    fn turn_parses() {
        let t: toml::Table = "[s]\nsteps = [{ do = \"turn\" }]".parse().unwrap();
        let cat = Catalogue::parse(&t.to_string());
        assert_eq!(
            cat.get("s").unwrap().steps,
            vec![Step::Turn { to: Way::Round }]
        );
    }

    #[test]
    fn things_and_clicks_parse_and_are_found_inside_other_steps() {
        let c = Catalogue::parse(
            r#"
[gift]
steps = [
    { do = "reach", side = "both", shoulder = -20.0, elbow = -95.0, ms = 200 },
    { do = "prop", thing = "gift", at = "chest" },
    { do = "await_click", ms = 5000, then = [{ do = "say" }, { do = "go", to = "home" }],
      otherwise = [{ do = "put_away", thing = "gift" }] },
    { do = "let_go" },
]
[odd_thing]
steps = [{ do = "prop", thing = "kazoo", at = "left" }]
[odd_branch]
steps = [{ do = "await_click", ms = 1, then = [{ do = "sound", cue = "kazoo" }], otherwise = [] }]
"#,
        );
        assert_eq!(c.ids().collect::<Vec<_>>(), ["gift"]);
        let gift = c.get("gift").unwrap();
        assert!(gift.says() && gift.uses(Thing::Gift) && !gift.uses(Thing::Ball));
        assert!(!gift.goes_to_place(), "home isn't the place he was given");
    }
}
