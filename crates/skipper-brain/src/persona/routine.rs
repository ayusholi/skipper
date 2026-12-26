//! The routine: what Skipper does next, and when. It only chooses; the body
//! does the doing. Nothing here knows about a desktop, pixels or windows.

use std::collections::{HashSet, VecDeque};
use std::time::Duration;

use jiff::Timestamp;
use serde::Deserialize;
use skipper_protocol::Place;

use super::mood::Levels;

const BUILTIN: &str = include_str!("../../assets/activities.toml");
const HISTORY: usize = 50;
const NO_REPEAT: usize = 3;
/// Ids an away user may still see, whatever their flags say.
const AWAY_OK: [&str; 5] = ["nap", "sit", "look_around", "breathe", "blink"];

/// Which mood levels make an activity likelier (or, if negative, less likely).
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoodFit {
    #[serde(default)]
    pub energy: f32,
    #[serde(default)]
    pub irritation: f32,
    #[serde(default)]
    pub pride: f32,
    #[serde(default)]
    pub concern: f32,
}

impl MoodFit {
    fn dot(&self, m: &Levels) -> f32 {
        let c = |v: f32| {
            if v.is_finite() {
                v.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        };
        c(self.energy) * m.energy
            + c(self.irritation) * m.irritation
            + c(self.pride) * m.pride
            + c(self.concern) * m.concern
    }
}

/// How an activity nudges the mood levels once it is done.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoodShift {
    #[serde(default)]
    pub energy: f32,
    #[serde(default)]
    pub irritation: f32,
    #[serde(default)]
    pub pride: f32,
    #[serde(default)]
    pub concern: f32,
}

impl MoodShift {
    /// The shift as mood levels.
    pub fn levels(&self) -> Levels {
        Levels {
            energy: self.energy,
            irritation: self.irritation,
            pride: self.pride,
            concern: self.concern,
        }
    }
}

fn full_sass() -> [u8; 2] {
    [0, 3]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    #[default]
    Any,
    UserIdle,
    UserAway,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowUp {
    pub id: String,
    pub odds: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub id: String,
    /// What the control panel calls it: "Looking around".
    #[serde(default)]
    pub doing: String,
    /// locomotion | idle | emotion | funny | cleaning | games | tricks | social | helpful | defect
    pub category: String,
    /// Cost, 0..=3.
    pub energy: u8,
    #[serde(default)]
    pub mood: MoodFit,
    #[serde(default)]
    pub when: When,
    #[serde(default)]
    pub quiet_ok: bool,
    pub place: Place,
    pub cooldown_min: u32,
    pub weight: f32,
    /// Sass levels (min, max) this activity suits.
    #[serde(default = "full_sass")]
    pub sass: [u8; 2],
    /// How doing it shifts the mood afterwards.
    #[serde(default)]
    pub after: MoodShift,
    #[serde(default)]
    pub then: Vec<FollowUp>,
    /// Persona event name to write a line with, if any.
    #[serde(default)]
    pub line: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    activity: Vec<Activity>,
}

/// How busy the user is, as far as the brain can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserState {
    Active,
    /// No input for 2 minutes or more.
    Idle,
    /// No input for 15 minutes or more.
    Away,
}

pub struct Situation {
    pub user: UserState,
    pub quiet: bool,
    /// Local hour, 0-23.
    pub hour: i8,
    pub mood: Levels,
    /// Sass level, 0..=3.
    pub sass: u8,
}

pub struct Routine {
    catalogue: Vec<Activity>,
    history: VecDeque<(String, Timestamp)>,
    rng: fastrand::Rng,
}

fn snake_case(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

impl Routine {
    pub fn builtin(seed: u64) -> Routine {
        Routine::from_str(BUILTIN, seed).expect("assets/activities.toml is part of the build")
    }

    pub fn from_str(text: &str, seed: u64) -> Result<Routine, String> {
        let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let catalogue = file.activity;
        let mut seen = HashSet::new();
        for a in &catalogue {
            if !snake_case(&a.id) {
                return Err(format!("id `{}` is not snake_case", a.id));
            }
            if !seen.insert(a.id.as_str()) {
                return Err(format!("id `{}` appears twice", a.id));
            }
            if a.energy > 3 {
                return Err(format!("`{}`: energy {} is not 0..=3", a.id, a.energy));
            }
            if a.sass[0] > a.sass[1] || a.sass[1] > 3 {
                return Err(format!(
                    "`{}`: sass {:?} is not a range in 0..=3",
                    a.id, a.sass
                ));
            }
            if !(a.weight >= 0.0 && a.weight.is_finite()) {
                return Err(format!("`{}`: weight must be 0 or more", a.id));
            }
            for f in &a.then {
                if !(0.0..=1.0).contains(&f.odds) {
                    return Err(format!("`{}`: odds {} are not 0..=1", a.id, f.odds));
                }
            }
        }
        for a in &catalogue {
            for f in &a.then {
                if !seen.contains(f.id.as_str()) {
                    return Err(format!("`{}` follows up with unknown `{}`", a.id, f.id));
                }
            }
        }
        Ok(Routine {
            catalogue,
            history: VecDeque::new(),
            rng: fastrand::Rng::with_seed(seed),
        })
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.catalogue.iter().map(|a| a.id.as_str())
    }

    pub fn get(&self, id: &str) -> Option<&Activity> {
        self.catalogue.iter().find(|a| a.id == id)
    }

    /// Note that `id` was done at `at`. Keeps the last 50.
    pub fn remember(&mut self, id: &str, at: Timestamp) {
        self.history.push_back((id.to_string(), at));
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
    }

    /// Whether quiet hours and the sass level let `a` happen at all.
    pub fn fits(&self, a: &Activity, s: &Situation) -> bool {
        (!s.quiet || a.quiet_ok) && (a.sass[0]..=a.sass[1]).contains(&s.sass)
    }

    fn allowed(&self, a: &Activity, s: &Situation, now: Timestamp) -> bool {
        let when_ok = match a.when {
            When::Any => true,
            When::UserIdle => s.user != UserState::Active,
            When::UserAway => s.user == UserState::Away,
        };
        if !when_ok || !self.fits(a, s) {
            return false;
        }
        match s.user {
            UserState::Active if a.energy > 1 => return false,
            UserState::Away if !(a.quiet_ok || AWAY_OK.contains(&a.id.as_str())) => return false,
            _ => {}
        }
        let recent = self.history.iter().rev().take(NO_REPEAT);
        if recent.into_iter().any(|(id, _)| *id == a.id) {
            return false;
        }
        let cooldown = i64::from(a.cooldown_min) * 60;
        !self
            .history
            .iter()
            .any(|(id, at)| *id == a.id && now.as_second() - at.as_second() < cooldown)
    }

    fn weight(a: &Activity, s: &Situation) -> f32 {
        let time = if a.energy >= 2 && (8..12).contains(&s.hour) {
            1.2
        } else if a.energy >= 2 && s.hour >= 22 {
            0.5
        } else {
            1.0
        };
        let w = a.weight * (1.0 + a.mood.dot(&s.mood)) * time;
        if w.is_finite() { w.max(0.0) } else { 0.0 }
    }

    /// Why he'd pick `a` in this mood, in plain words: the feeling that counted most for it.
    pub fn reason(a: &Activity, m: &Levels) -> &'static str {
        let pulls = [
            (a.mood.energy * m.energy, "He had energy to spare."),
            (-a.mood.energy * (1.0 - m.energy), "He was low on energy."),
            (a.mood.irritation * m.irritation, "He was irritated."),
            (a.mood.pride * m.pride, "He was pleased with himself."),
            (a.mood.concern * m.concern, "He was worried."),
        ];
        let strongest = pulls.into_iter().max_by(|a, b| a.0.total_cmp(&b.0));
        match strongest {
            Some((pull, why)) if pull >= 0.1 => why,
            _ => "Nothing needed him.",
        }
    }

    /// A weighted random choice among what's allowed right now.
    pub fn pick(&mut self, s: &Situation, now: Timestamp) -> Option<&Activity> {
        let weighted: Vec<(usize, f32)> = self
            .catalogue
            .iter()
            .enumerate()
            .filter(|(_, a)| self.allowed(a, s, now))
            .map(|(i, a)| (i, Self::weight(a, s)))
            .filter(|(_, w)| *w > 0.0)
            .collect();
        let total: f32 = weighted.iter().map(|(_, w)| w).sum();
        if weighted.is_empty() {
            return None;
        }
        let mut roll = self.rng.f32() * total;
        let mut chosen = weighted[weighted.len() - 1].0;
        for (i, w) in &weighted {
            if roll < *w {
                chosen = *i;
                break;
            }
            roll -= w;
        }
        self.catalogue.get(chosen)
    }

    /// The first follow-up of `id` that wins its odds, if any.
    pub fn follow_up(&mut self, id: &str) -> Option<String> {
        let a = self.catalogue.iter().find(|a| a.id == id)?;
        let rng = &mut self.rng;
        a.then
            .iter()
            .find(|f| rng.f32() < f.odds)
            .map(|f| f.id.clone())
    }

    /// A short pause, up to 5 s, before a follow-up.
    pub fn quick(&mut self) -> Duration {
        Duration::from_secs_f32(self.rng.f32() * 5.0)
    }

    /// A very short pause, up to 3 s, for a reaction.
    pub fn brief(&mut self) -> Duration {
        Duration::from_secs_f32(self.rng.f32() * 3.0)
    }

    /// How long to wait before the next activity.
    pub fn gap(&mut self, s: &Situation) -> Duration {
        let (lo, hi) = match s.user {
            UserState::Active => (120.0, 480.0),
            UserState::Idle => (20.0, 180.0),
            UserState::Away => (300.0, 900.0),
        };
        let base = lo + self.rng.f32() * (hi - lo);
        let jitter = 0.85 + self.rng.f32() * 0.3;
        Duration::from_secs_f32(base * jitter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAT: &str = r#"
[[activity]]
id = "calm"
category = "idle"
energy = 0
quiet_ok = true
place = "here"
cooldown_min = 5
weight = 1.0

[[activity]]
id = "zoom"
category = "locomotion"
energy = 3
place = "anywhere"
cooldown_min = 1
weight = 1.0
then = [{ id = "calm", odds = 1.0 }]

[[activity]]
id = "nap"
category = "idle"
energy = 2
place = "home"
cooldown_min = 1
weight = 1.0

[[activity]]
id = "wild"
category = "funny"
energy = 2
place = "anywhere"
cooldown_min = 1
weight = 1.0
"#;

    fn at(s: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + s).unwrap()
    }

    fn sit(user: UserState, quiet: bool) -> Situation {
        Situation {
            user,
            quiet,
            hour: 14,
            mood: Levels::default(),
            sass: 3,
        }
    }

    fn entry(id: &str, extra: &str) -> String {
        format!(
            "[[activity]]\nid = \"{id}\"\ncategory = \"idle\"\nenergy = 0\nplace = \"here\"\ncooldown_min = 0\nweight = 1.0\n{extra}\n"
        )
    }

    #[test]
    fn sass_range_filters_picks() {
        let text = format!(
            "{}{}",
            entry("a", "sass = [2, 3]"),
            entry("b", "sass = [0, 1]")
        );
        let mut r = Routine::from_str(&text, 1).unwrap();
        let mut s = sit(UserState::Idle, false);
        s.sass = 0;
        assert_eq!(picks(&mut r, &s), HashSet::from(["b".to_string()]));
        s.sass = 3;
        assert_eq!(picks(&mut r, &s), HashSet::from(["a".to_string()]));
    }

    #[test]
    fn sass_defaults_to_all_levels() {
        let mut r = Routine::from_str(&entry("a", ""), 1).unwrap();
        for sass in [0, 3] {
            let mut s = sit(UserState::Idle, false);
            s.sass = sass;
            assert_eq!(picks(&mut r, &s), HashSet::from(["a".to_string()]));
        }
    }

    #[test]
    fn bad_sass_range_is_rejected() {
        for bad in ["sass = [3, 1]", "sass = [0, 4]"] {
            let err = Routine::from_str(&entry("oops", bad), 1).err().unwrap();
            assert!(err.contains("oops"), "{err}");
        }
    }

    #[test]
    fn after_parses_and_defaults_to_zero() {
        let r = Routine::from_str(&entry("a", "after = { pride = 0.2 }"), 1).unwrap();
        let l = r.get("a").unwrap().after.levels();
        assert_eq!(
            (l.energy, l.irritation, l.pride, l.concern),
            (0.0, 0.0, 0.2, 0.0)
        );
        let r = Routine::from_str(&entry("a", ""), 1).unwrap();
        let l = r.get("a").unwrap().after.levels();
        assert_eq!(
            (l.energy, l.irritation, l.pride, l.concern),
            (0.0, 0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn follow_up_respects_sass() {
        let text = format!("{}{}", entry("a", "sass = [1, 3]"), entry("b", ""));
        let r = Routine::from_str(&text, 1).unwrap();
        let (a, b) = (r.get("a").unwrap(), r.get("b").unwrap());
        let mut s = sit(UserState::Idle, false);
        s.sass = 0;
        assert!(!r.fits(a, &s));
        s.sass = 2;
        assert!(r.fits(a, &s));
        s.quiet = true;
        assert!(!r.fits(b, &s));
    }

    fn routine() -> Routine {
        Routine::from_str(CAT, 7).unwrap()
    }

    fn picks(r: &mut Routine, s: &Situation) -> HashSet<String> {
        (0..200)
            .filter_map(|_| r.pick(s, at(0)).map(|a| a.id.clone()))
            .collect()
    }

    #[test]
    fn builtin_parses_and_ids_are_unique() {
        let r = Routine::builtin(1);
        let ids: Vec<&str> = r.ids().collect();
        assert!(ids.contains(&"look_around"));
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
        assert!(r.get("look_around").is_some());
    }

    #[test]
    fn bad_catalogues_are_rejected() {
        let one = |extra: &str| {
            format!(
                "[[activity]]\nid = \"a\"\ncategory = \"idle\"\nenergy = 0\nplace = \"here\"\ncooldown_min = 1\nweight = 1.0\n{extra}"
            )
        };
        assert!(Routine::from_str(&one(""), 1).is_ok());
        assert!(Routine::from_str(&format!("{}{}", one(""), one("")), 1).is_err());
        assert!(Routine::from_str(&one("").replace("\"a\"", "\"Bad-Id\""), 1).is_err());
        assert!(Routine::from_str(&one("").replace("energy = 0", "energy = 4"), 1).is_err());
        assert!(Routine::from_str(&one("").replace("1.0", "-1.0"), 1).is_err());
        assert!(Routine::from_str(&one("then = [{ id = \"a\", odds = 1.5 }]"), 1).is_err());
        assert!(Routine::from_str(&one("then = [{ id = \"ghost\", odds = 0.5 }]"), 1).is_err());
    }

    #[test]
    fn quiet_only_picks_quiet_ok() {
        let mut r = routine();
        let got = picks(&mut r, &sit(UserState::Idle, true));
        assert_eq!(got, HashSet::from(["calm".to_string()]));
    }

    #[test]
    fn active_user_gets_low_energy_only() {
        let mut r = routine();
        let got = picks(&mut r, &sit(UserState::Active, false));
        assert_eq!(got, HashSet::from(["calm".to_string()]));
        let idle = picks(&mut r, &sit(UserState::Idle, false));
        assert!(idle.contains("zoom") && idle.contains("wild"));
    }

    #[test]
    fn away_user_gets_calm_ones() {
        let mut r = routine();
        let got = picks(&mut r, &sit(UserState::Away, false));
        assert_eq!(got, HashSet::from(["calm".to_string(), "nap".to_string()]));
    }

    #[test]
    fn cooldown_blocks_repeat() {
        let mut r =
            Routine::from_str(&CAT.replace("cooldown_min = 5", "cooldown_min = 10"), 3).unwrap();
        let s = sit(UserState::Active, false);
        r.remember("calm", at(0));
        // Push it out of the last three so only the cooldown is in play.
        for id in ["zoom", "nap", "wild"] {
            r.remember(id, at(1));
        }
        assert!(r.pick(&s, at(599)).is_none());
        assert_eq!(r.pick(&s, at(600)).unwrap().id, "calm");
    }

    #[test]
    fn last_three_are_not_repeated() {
        let mut r = routine();
        let s = sit(UserState::Idle, false);
        for (i, id) in ["calm", "zoom", "nap"].iter().enumerate() {
            r.remember(id, at(i as i64));
        }
        // Long after every cooldown, only "wild" is not among the last three.
        for _ in 0..50 {
            assert_eq!(r.pick(&s, at(100_000)).unwrap().id, "wild");
        }
        r.remember("wild", at(100_001));
        assert_ne!(r.pick(&s, at(200_000)).unwrap().id, "wild");
        assert_ne!(r.pick(&s, at(200_000)).unwrap().id, "zoom");
    }

    #[test]
    fn gap_ranges_by_user_state() {
        let mut r = routine();
        for (user, lo, hi) in [
            (UserState::Active, 120.0, 480.0),
            (UserState::Idle, 20.0, 180.0),
            (UserState::Away, 300.0, 900.0),
        ] {
            let s = sit(user, false);
            for _ in 0..1000 {
                let g = r.gap(&s).as_secs_f32();
                assert!(
                    g >= lo * 0.85 - 0.01 && g <= hi * 1.15 + 0.01,
                    "{user:?} {g}"
                );
            }
        }
    }

    #[test]
    fn follow_up_respects_odds() {
        let mut r = routine();
        for _ in 0..100 {
            assert_eq!(r.follow_up("zoom").as_deref(), Some("calm"));
            assert_eq!(r.follow_up("calm"), None);
            assert_eq!(r.follow_up("nope"), None);
        }
        let mut never = Routine::from_str(&CAT.replace("odds = 1.0", "odds = 0.0"), 2).unwrap();
        for _ in 0..100 {
            assert_eq!(never.follow_up("zoom"), None);
        }
    }

    #[test]
    fn mood_and_time_shape_weights() {
        let mut a = routine().get("zoom").unwrap().clone();
        let mut s = sit(UserState::Idle, false);
        assert_eq!(Routine::weight(&a, &s), 1.0);
        s.hour = 9;
        assert!((Routine::weight(&a, &s) - 1.2).abs() < 1e-6);
        s.hour = 23;
        assert!((Routine::weight(&a, &s) - 0.5).abs() < 1e-6);
        a.mood.energy = -1.0;
        s.mood.energy = 2.0;
        assert_eq!(Routine::weight(&a, &s), 0.0);
    }

    #[test]
    fn history_keeps_fifty() {
        let mut r = routine();
        for i in 0..80 {
            r.remember("calm", at(i));
        }
        assert_eq!(r.history.len(), 50);
    }

    #[test]
    fn pick_none_when_nothing_allowed() {
        let mut r = Routine::from_str("activity = []", 1).unwrap();
        assert!(r.pick(&sit(UserState::Idle, false), at(0)).is_none());
        let mut r = routine();
        r.remember("calm", at(0));
        assert!(r.pick(&sit(UserState::Active, true), at(1)).is_none());
    }
}
