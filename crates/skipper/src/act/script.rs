//! Activity scripts as data: the step language and the catalogue loaded from TOML.

use std::collections::HashMap;

use serde::Deserialize;

use crate::render::animation::Expression;
use crate::render::arm::Move;
use crate::sound::Sound;

/// One step of a script. Internally tagged by `do` in the TOML.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// Walk to the resolved place.
    Go {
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
    },
    /// Change the face. `"keep"` leaves it alone.
    Face {
        expression: String,
        ms: u32,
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
        spin: Option<f32>,
        lie: Option<f32>,
        /// Sideways shake in logical px.
        jolt: Option<f32>,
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
    /// Instantly face the other way.
    Turn,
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
    pub lie: Option<f32>,
    pub jolt: Option<f32>,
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
                lie,
                jolt,
                ..
            } => Some(BodyTo {
                head_tilt,
                crouch,
                lean,
                hop,
                spin,
                lie,
                jolt,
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
    pub steps: Vec<Step>,
}

impl Script {
    /// Whether any step (inside `Repeat` or `Random` too) is a `Go` to the place.
    pub fn goes_to_place(&self) -> bool {
        fn any(steps: &[Step]) -> bool {
            steps.iter().any(|s| match s {
                Step::Go { .. } => true,
                Step::Repeat { steps, .. } => any(steps),
                Step::Random { of } => of.iter().any(|b| any(b)),
                _ => false,
            })
        }
        any(&self.steps)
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
                lie,
                jolt,
                ..
            } => {
                let all = [head_tilt, crouch, lean, hop, spin, lie, jolt];
                if all.iter().any(|v| v.is_some_and(|v| !v.is_finite())) {
                    return Err("body has a non-finite value".into());
                }
            }
            Step::Go { .. } | Step::Wait { .. } | Step::Turn => {}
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
                offscreen: false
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
        assert_eq!(cat.get("s").unwrap().steps, vec![Step::Turn]);
    }
}
