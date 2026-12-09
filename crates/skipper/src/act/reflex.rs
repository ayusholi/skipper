//! Quick reactions to the pointer, clicks and the user coming back. Pure: the app
//! feeds in what it senses and does what comes out.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::render::arm::Side;
use crate::window::geometry::Rect;

/// Idle this long means the user has gone away.
const AWAY: Duration = Duration::from_secs(15 * 60);

/// Pointer reflex ranges, px.
const FLEE_RANGE: f32 = 90.0;
const FLEE_SPEED: f32 = 1200.0;
const FOLLOW_MIN: f32 = 150.0;
const FOLLOW_MAX: f32 = 400.0;
/// "Slow" for Follow, px/s.
const SLOW: f32 = 150.0;
const TRACK_RANGE: f32 = 400.0;
const POKE_RANGE: f32 = 50.0;
/// "Still" for Poke, px/s.
const STILL: f32 = 20.0;
const POKE_AFTER: Duration = Duration::from_millis(1500);
const FLINCH_RANGE: f32 = 60.0;

/// Cooldowns.
const FLEE_GAP: Duration = Duration::from_secs(10);
const FOLLOW_GAP: Duration = Duration::from_secs(60);
const POKE_GAP: Duration = Duration::from_secs(30);
const FLINCH_GAP: Duration = Duration::from_secs(3);
const WAVE_GAP: Duration = Duration::from_secs(5 * 60);
/// Follow is a one-in-four chance, thrown at most this often.
const FOLLOW_ROLL_GAP: Duration = Duration::from_secs(8);
const FOLLOW_ODDS: u32 = 4;
/// LookAtUser: a 2% chance, thrown once a minute.
const LOOK_USER_GAP: Duration = Duration::from_secs(60);
const LOOK_USER_PERCENT: u32 = 2;

/// What the app can tell about the world right now. Positions in physical px.
pub struct Senses {
    /// His figure.
    pub me: Rect,
    /// Where the pointer really is, if that can be believed.
    pub pointer: Option<(i32, i32)>,
    pub velocity: (f32, f32),
    /// Where a button went down since the last look.
    pub clicked: Option<(i32, i32)>,
    pub came_back: bool,
    pub went_away: bool,
    /// The focused window changed to this frame.
    pub active_changed_to: Option<Rect>,
    pub quiet: bool,
    /// The user hasn't touched anything for a few seconds.
    pub user_idle: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reflex {
    /// Pointer within 90 px and fast.
    Flee {
        from: (i32, i32),
    },
    /// Pointer 150 to 400 px away and slow; one in four.
    Follow {
        to: (i32, i32),
    },
    /// Pointer within 400 px: eyes only.
    Track {
        look: (f32, f32),
    },
    /// Pointer within 50 px and still for 1.5 s.
    Poke {
        side: Side,
    },
    /// A click within 60 px of him, not on him.
    Flinch,
    WaveHello,
    WaveGoodbye,
    /// A new active window: eyes towards it.
    LookAt {
        look: (f32, f32),
    },
    /// Eyes centred for a moment.
    LookAtUser,
}

/// Whether the reflex stops what he was doing. Eyes-only ones don't.
pub fn interrupts(r: Reflex) -> bool {
    !matches!(
        r,
        Reflex::Track { .. } | Reflex::LookAt { .. } | Reflex::LookAtUser
    )
}

/// The user's coming or going between two idle readings: `Some(true)` came back,
/// `Some(false)` went away.
pub fn presence_edge(prev_idle: Duration, idle: Duration) -> Option<bool> {
    match (prev_idle >= AWAY, idle >= AWAY) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

/// Distance from a point to a rectangle (0 inside), px.
fn distance(r: &Rect, p: (i32, i32)) -> f32 {
    let dx = (r.x - p.0).max(p.0 - (r.x + r.w)).max(0) as f32;
    let dy = (r.y - p.1).max(p.1 - (r.y + r.h)).max(0) as f32;
    dx.hypot(dy)
}

/// Unit vector (each axis -1..=1) from `from` towards `to`; zero if they coincide.
fn gaze(from: (i32, i32), to: (i32, i32)) -> (f32, f32) {
    let (dx, dy) = ((to.0 - from.0) as f32, (to.1 - from.1) as f32);
    let len = dx.hypot(dy);
    if len < 1.0 {
        (0.0, 0.0)
    } else {
        (dx / len, dy / len)
    }
}

pub struct Reflexes {
    cooldowns: HashMap<&'static str, Instant>,
    rng: fastrand::Rng,
    /// Since when the pointer has been still and close.
    still_since: Option<Instant>,
}

/// Whether a click landed on anything of his (figure, held-out arm, badges, open bubble):
/// such a click is meant for him and never makes him flinch.
pub fn click_is_on_me(click: (i32, i32), me_rects: &[Rect]) -> bool {
    me_rects.iter().any(|r| r.contains_point(click))
}

impl Reflexes {
    pub fn new(seed: u64) -> Reflexes {
        Reflexes {
            cooldowns: HashMap::new(),
            rng: fastrand::Rng::with_seed(seed),
            still_since: None,
        }
    }

    fn ready(&self, key: &'static str, now: Instant) -> bool {
        self.cooldowns.get(key).is_none_or(|&until| now >= until)
    }

    fn hold(&mut self, key: &'static str, now: Instant, gap: Duration) {
        self.cooldowns.insert(key, now + gap);
    }

    /// At most one reflex per call. Eyes-only reflexes don't interrupt activities.
    pub fn sense(&mut self, now: Instant, s: &Senses) -> Option<Reflex> {
        let dist = s.pointer.map(|p| distance(&s.me, p));
        let speed = s.velocity.0.hypot(s.velocity.1);
        // How long the pointer has been still beside him.
        match dist {
            Some(d) if d <= POKE_RANGE && speed < STILL => {
                self.still_since.get_or_insert(now);
            }
            _ => self.still_since = None,
        }

        // Flinch: a click close by, not on him.
        if let Some(p) = s.clicked
            && !s.me.contains_point(p)
            && distance(&s.me, p) <= FLINCH_RANGE
            && self.ready("flinch", now)
        {
            self.hold("flinch", now, FLINCH_GAP);
            return Some(Reflex::Flinch);
        }
        if s.quiet {
            return self.soft(now, s, dist);
        }
        if let (Some(p), Some(d)) = (s.pointer, dist) {
            // Coming at him to click or drag is not a threat: only a sweep past or away.
            let (cx, cy) = s.me.centre();
            let towards = s.velocity.0 * (cx - p.0) as f32 + s.velocity.1 * (cy - p.1) as f32 > 0.0;
            if d > 0.0
                && d <= FLEE_RANGE
                && speed > FLEE_SPEED
                && !towards
                && self.ready("flee", now)
            {
                self.hold("flee", now, FLEE_GAP);
                return Some(Reflex::Flee { from: p });
            }
            let still = self
                .still_since
                .is_some_and(|t| now.saturating_duration_since(t) >= POKE_AFTER);
            if still && self.ready("poke", now) {
                self.hold("poke", now, POKE_GAP);
                let side = if p.0 < s.me.centre().0 {
                    Side::Left
                } else {
                    Side::Right
                };
                return Some(Reflex::Poke { side });
            }
        }
        if s.came_back && self.ready("hello", now) {
            self.hold("hello", now, WAVE_GAP);
            return Some(Reflex::WaveHello);
        }
        if s.went_away && self.ready("goodbye", now) {
            self.hold("goodbye", now, WAVE_GAP);
            return Some(Reflex::WaveGoodbye);
        }
        if let (Some(p), Some(d)) = (s.pointer, dist)
            && (FOLLOW_MIN..=FOLLOW_MAX).contains(&d)
            && speed < SLOW
            && s.user_idle
            && self.ready("follow", now)
            && self.ready("follow_roll", now)
        {
            self.hold("follow_roll", now, FOLLOW_ROLL_GAP);
            if self.rng.u32(0..FOLLOW_ODDS) == 0 {
                self.hold("follow", now, FOLLOW_GAP);
                return Some(Reflex::Follow { to: p });
            }
        }
        if let Some(r) = self.soft(now, s, dist) {
            return Some(r);
        }
        if s.user_idle && self.ready("look_user", now) {
            self.hold("look_user", now, LOOK_USER_GAP);
            if self.rng.u32(0..100) < LOOK_USER_PERCENT {
                return Some(Reflex::LookAtUser);
            }
        }
        None
    }

    /// The reflexes that are only about the eyes, which quiet hours allow.
    fn soft(&mut self, _now: Instant, s: &Senses, dist: Option<f32>) -> Option<Reflex> {
        if let Some(window) = s.active_changed_to {
            return Some(Reflex::LookAt {
                look: gaze(s.me.centre(), window.centre()),
            });
        }
        let (Some(p), Some(d)) = (s.pointer, dist) else {
            return None;
        };
        (d <= TRACK_RANGE).then(|| Reflex::Track {
            look: gaze(s.me.centre(), p),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: Rect = Rect::new(1000, 800, 120, 100);

    fn quiet_senses() -> Senses {
        Senses {
            me: ME,
            pointer: None,
            velocity: (0.0, 0.0),
            clicked: None,
            came_back: false,
            went_away: false,
            active_changed_to: None,
            quiet: false,
            user_idle: false,
        }
    }

    fn at(p: (i32, i32)) -> Senses {
        Senses {
            pointer: Some(p),
            ..quiet_senses()
        }
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn flees_a_fast_pointer_close_by() {
        let mut r = Reflexes::new(1);
        let s = Senses {
            velocity: (-1500.0, 0.0),
            ..at((930, 850))
        };
        assert_eq!(
            r.sense(Instant::now(), &s),
            Some(Reflex::Flee { from: (930, 850) })
        );
    }

    #[test]
    fn follow_waits_for_the_user_to_be_idle() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(7);
        for i in 0..100 {
            let got = r.sense(t0 + secs(10 * i), &at((750, 850)));
            assert!(!matches!(got, Some(Reflex::Follow { .. })));
        }
    }

    #[test]
    fn a_pointer_heading_at_him_is_not_fled() {
        let now = Instant::now();
        // Fast, 70 px to his left, going right: at him.
        let at_him = Senses {
            velocity: (1500.0, 0.0),
            ..at((930, 850))
        };
        assert!(!matches!(
            Reflexes::new(1).sense(now, &at_him),
            Some(Reflex::Flee { .. })
        ));
        // The same sweep going away, or past.
        for v in [(-1500.0, 0.0), (0.0, 1500.0)] {
            let s = Senses {
                velocity: v,
                ..at((930, 850))
            };
            assert!(matches!(
                Reflexes::new(1).sense(now, &s),
                Some(Reflex::Flee { .. })
            ));
        }
        // On him: nothing to flee from.
        let on = Senses {
            velocity: (-1500.0, 0.0),
            ..at((1050, 850))
        };
        assert!(!matches!(
            Reflexes::new(1).sense(now, &on),
            Some(Reflex::Flee { .. })
        ));
    }

    #[test]
    fn a_slow_or_far_pointer_is_not_fled() {
        let now = Instant::now();
        let slow = Senses {
            velocity: (800.0, 0.0),
            ..at((930, 850))
        };
        assert!(!matches!(
            Reflexes::new(1).sense(now, &slow),
            Some(Reflex::Flee { .. })
        ));
        let far = Senses {
            velocity: (-1500.0, 0.0),
            ..at((700, 850))
        };
        assert!(!matches!(
            Reflexes::new(1).sense(now, &far),
            Some(Reflex::Flee { .. })
        ));
    }

    #[test]
    fn follows_a_slow_pointer_one_time_in_four() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(7);
        // 250 px to the left of him.
        let s = Senses {
            user_idle: true,
            ..at((750, 850))
        };
        let mut fired = 0;
        let mut rolls = 0;
        for i in 0..200 {
            // Past the roll gap each time but not past the 60 s cooldown after a hit.
            let now = t0 + secs(10 * i);
            match r.sense(now, &s) {
                Some(Reflex::Follow { to }) => {
                    assert_eq!(to, (750, 850));
                    fired += 1;
                }
                other => assert!(matches!(other, Some(Reflex::Track { .. })), "{other:?}"),
            }
            rolls += 1;
        }
        assert!(fired > 0 && fired < rolls / 2, "{fired} of {rolls}");
    }

    #[test]
    fn follow_is_thrown_only_now_and_then() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(3);
        let s = Senses {
            user_idle: true,
            ..at((750, 850))
        };
        // Polled ten times a second for a second: at most one throw.
        let mut hits = 0;
        for i in 0..10 {
            if matches!(
                r.sense(t0 + Duration::from_millis(100 * i), &s),
                Some(Reflex::Follow { .. })
            ) {
                hits += 1;
            }
        }
        assert!(hits <= 1);
    }

    #[test]
    fn follow_needs_the_right_range() {
        let t0 = Instant::now();
        for p in [(930, 850), (400, 850)] {
            let mut r = Reflexes::new(1);
            for i in 0..100 {
                let s = Senses {
                    user_idle: true,
                    ..at(p)
                };
                let got = r.sense(t0 + secs(10 * i), &s);
                assert!(!matches!(got, Some(Reflex::Follow { .. })), "{p:?}");
            }
        }
    }

    #[test]
    fn tracks_a_pointer_within_400_px() {
        let mut r = Reflexes::new(1);
        let got = r.sense(Instant::now(), &at((1060, 600)));
        let Some(Reflex::Track { look }) = got else {
            panic!("{got:?}");
        };
        // Straight up.
        assert!(look.0.abs() < 0.01 && look.1 < -0.99, "{look:?}");
        assert_eq!(r.sense(Instant::now(), &at((1060, 100))), None);
    }

    #[test]
    fn pokes_after_hovering_still_for_a_second_and_a_half() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(1);
        // Just right of him.
        let s = at((1140, 850));
        assert!(matches!(r.sense(t0, &s), Some(Reflex::Track { .. })));
        assert!(matches!(
            r.sense(t0 + secs(1), &s),
            Some(Reflex::Track { .. })
        ));
        assert_eq!(
            r.sense(t0 + Duration::from_millis(1600), &s),
            Some(Reflex::Poke { side: Side::Right })
        );
    }

    #[test]
    fn moving_resets_the_poke_clock() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(1);
        let still = at((1140, 850));
        r.sense(t0, &still);
        let moving = Senses {
            velocity: (300.0, 0.0),
            ..at((1140, 850))
        };
        r.sense(t0 + secs(1), &moving);
        assert!(!matches!(
            r.sense(t0 + Duration::from_millis(1600), &still),
            Some(Reflex::Poke { .. })
        ));
    }

    #[test]
    fn poke_side_follows_the_pointer() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(1);
        let s = at((970, 850));
        r.sense(t0, &s);
        assert_eq!(
            r.sense(t0 + secs(2), &s),
            Some(Reflex::Poke { side: Side::Left })
        );
    }

    #[test]
    fn flinches_at_a_click_beside_him_but_not_on_him() {
        let now = Instant::now();
        let beside = Senses {
            clicked: Some((1150, 850)),
            ..quiet_senses()
        };
        assert_eq!(Reflexes::new(1).sense(now, &beside), Some(Reflex::Flinch));
        let on_him = Senses {
            clicked: Some((1050, 850)),
            ..quiet_senses()
        };
        assert_eq!(Reflexes::new(1).sense(now, &on_him), None);
        let far = Senses {
            clicked: Some((1300, 850)),
            ..quiet_senses()
        };
        assert_eq!(Reflexes::new(1).sense(now, &far), None);
    }

    #[test]
    fn waves_on_coming_back_and_going_away() {
        let now = Instant::now();
        let back = Senses {
            came_back: true,
            ..quiet_senses()
        };
        assert_eq!(Reflexes::new(1).sense(now, &back), Some(Reflex::WaveHello));
        let gone = Senses {
            went_away: true,
            ..quiet_senses()
        };
        assert_eq!(
            Reflexes::new(1).sense(now, &gone),
            Some(Reflex::WaveGoodbye)
        );
    }

    #[test]
    fn looks_at_a_new_active_window() {
        let s = Senses {
            // Straight to his right.
            active_changed_to: Some(Rect::new(1500, 800, 200, 100)),
            ..quiet_senses()
        };
        let got = Reflexes::new(1).sense(Instant::now(), &s);
        let Some(Reflex::LookAt { look }) = got else {
            panic!("{got:?}");
        };
        assert!(look.0 > 0.99 && look.1.abs() < 0.2, "{look:?}");
    }

    #[test]
    fn looks_at_the_user_two_percent_of_the_time_once_a_minute() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(5);
        let s = Senses {
            user_idle: true,
            ..quiet_senses()
        };
        let mut hits = 0;
        for i in 0..2000 {
            if r.sense(t0 + secs(61 * i), &s) == Some(Reflex::LookAtUser) {
                hits += 1;
            }
        }
        assert!((10..=80).contains(&hits), "{hits} of 2000");
        // Checked at most once a minute.
        let mut r = Reflexes::new(5);
        let mut at_once = 0;
        for i in 0..600 {
            if r.sense(t0 + Duration::from_millis(50 * i), &s) == Some(Reflex::LookAtUser) {
                at_once += 1;
            }
        }
        assert!(at_once <= 1);
        // Not while the user is about.
        let busy = quiet_senses();
        for i in 0..2000 {
            assert_eq!(Reflexes::new(i).sense(t0, &busy), None);
        }
    }

    #[test]
    fn priority_flinch_beats_flee() {
        let s = Senses {
            velocity: (-1500.0, 0.0),
            clicked: Some((1150, 850)),
            ..at((1140, 850))
        };
        assert_eq!(
            Reflexes::new(1).sense(Instant::now(), &s),
            Some(Reflex::Flinch)
        );
    }

    #[test]
    fn priority_flee_beats_waves_and_waves_beat_tracking() {
        let now = Instant::now();
        let s = Senses {
            velocity: (-1500.0, 0.0),
            came_back: true,
            ..at((930, 850))
        };
        assert!(matches!(
            Reflexes::new(1).sense(now, &s),
            Some(Reflex::Flee { .. })
        ));
        let s = Senses {
            came_back: true,
            ..at((930, 850))
        };
        assert_eq!(Reflexes::new(1).sense(now, &s), Some(Reflex::WaveHello));
    }

    #[test]
    fn cooldowns_hold() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(1);
        let flee = Senses {
            velocity: (-1500.0, 0.0),
            ..at((930, 850))
        };
        assert!(matches!(r.sense(t0, &flee), Some(Reflex::Flee { .. })));
        assert!(!matches!(
            r.sense(t0 + secs(9), &flee),
            Some(Reflex::Flee { .. })
        ));
        assert!(matches!(
            r.sense(t0 + secs(10), &flee),
            Some(Reflex::Flee { .. })
        ));
        let click = Senses {
            clicked: Some((1150, 850)),
            ..quiet_senses()
        };
        assert_eq!(r.sense(t0 + secs(20), &click), Some(Reflex::Flinch));
        assert_eq!(r.sense(t0 + secs(22), &click), None);
        assert_eq!(r.sense(t0 + secs(23), &click), Some(Reflex::Flinch));
        let wave = Senses {
            came_back: true,
            ..quiet_senses()
        };
        assert_eq!(r.sense(t0 + secs(30), &wave), Some(Reflex::WaveHello));
        assert_eq!(r.sense(t0 + secs(329), &wave), None);
        assert_eq!(r.sense(t0 + secs(330), &wave), Some(Reflex::WaveHello));
        let bye = Senses {
            went_away: true,
            ..quiet_senses()
        };
        assert_eq!(r.sense(t0 + secs(331), &bye), Some(Reflex::WaveGoodbye));
        assert_eq!(r.sense(t0 + secs(400), &bye), None);
    }

    #[test]
    fn poke_cooldown_holds() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(1);
        let s = at((1140, 850));
        r.sense(t0, &s);
        assert!(matches!(
            r.sense(t0 + secs(2), &s),
            Some(Reflex::Poke { .. })
        ));
        assert!(!matches!(
            r.sense(t0 + secs(20), &s),
            Some(Reflex::Poke { .. })
        ));
        assert!(matches!(
            r.sense(t0 + secs(33), &s),
            Some(Reflex::Poke { .. })
        ));
    }

    #[test]
    fn quiet_allows_only_soft_and_flinch() {
        let now = Instant::now();
        let quiet = |s: Senses| Senses { quiet: true, ..s };
        let flee = quiet(Senses {
            velocity: (-1500.0, 0.0),
            ..at((930, 850))
        });
        assert!(matches!(
            Reflexes::new(1).sense(now, &flee),
            Some(Reflex::Track { .. })
        ));
        let waves = quiet(Senses {
            came_back: true,
            went_away: true,
            ..quiet_senses()
        });
        assert_eq!(Reflexes::new(1).sense(now, &waves), None);
        let flinch = quiet(Senses {
            clicked: Some((1150, 850)),
            ..quiet_senses()
        });
        assert_eq!(Reflexes::new(1).sense(now, &flinch), Some(Reflex::Flinch));
        let look = quiet(Senses {
            active_changed_to: Some(Rect::new(0, 0, 100, 100)),
            ..quiet_senses()
        });
        assert!(matches!(
            Reflexes::new(1).sense(now, &look),
            Some(Reflex::LookAt { .. })
        ));
        // Poking and the look at the user stay quiet too.
        let mut r = Reflexes::new(1);
        let hover = quiet(at((1140, 850)));
        r.sense(now, &hover);
        assert!(matches!(
            r.sense(now + secs(2), &hover),
            Some(Reflex::Track { .. })
        ));
    }

    #[test]
    fn interrupts_classification() {
        assert!(interrupts(Reflex::Flee { from: (0, 0) }));
        assert!(interrupts(Reflex::Follow { to: (0, 0) }));
        assert!(interrupts(Reflex::Poke { side: Side::Left }));
        assert!(interrupts(Reflex::Flinch));
        assert!(interrupts(Reflex::WaveHello));
        assert!(interrupts(Reflex::WaveGoodbye));
        assert!(!interrupts(Reflex::Track { look: (0.0, 0.0) }));
        assert!(!interrupts(Reflex::LookAt { look: (0.0, 0.0) }));
        assert!(!interrupts(Reflex::LookAtUser));
    }

    #[test]
    fn presence_edges() {
        let min = |n: u64| secs(60 * n);
        assert_eq!(presence_edge(min(20), min(0)), Some(true));
        assert_eq!(presence_edge(min(2), min(16)), Some(false));
        assert_eq!(presence_edge(min(2), min(3)), None);
        assert_eq!(presence_edge(min(20), min(30)), None);
        assert_eq!(presence_edge(min(14), min(15)), Some(false));
        assert_eq!(presence_edge(min(15), min(14)), Some(true));
    }

    #[test]
    fn no_pointer_no_pointer_reflexes() {
        let t0 = Instant::now();
        let mut r = Reflexes::new(1);
        let s = Senses {
            velocity: (-1500.0, 0.0),
            ..quiet_senses()
        };
        for i in 0..100 {
            assert_eq!(r.sense(t0 + secs(10 * i), &s), None);
        }
    }

    #[test]
    fn a_click_on_any_part_of_him_is_on_him() {
        let arm = Rect::new(1120, 830, 30, 20);
        let badges = Rect::new(940, 800, 200, 100);
        let bubble = Rect::new(900, 600, 300, 150);
        let mine = [ME, arm, badges, bubble];
        assert!(click_is_on_me((1050, 850), &mine), "the figure");
        assert!(click_is_on_me((1140, 840), &mine), "the held-out arm");
        assert!(click_is_on_me((950, 850), &mine), "a badge");
        assert!(click_is_on_me((1000, 700), &mine), "the open bubble");
        assert!(!click_is_on_me((1170, 850), &mine), "beside him");
        assert!(!click_is_on_me((1050, 850), &[]), "nothing of his");
    }
}
