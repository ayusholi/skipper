//! Animation state. Pure: time comes in from outside, so it can be unit-tested.

use std::time::{Duration, Instant};

use skipper_protocol::Mood;

use super::arm::{self, ArmPose, Move, Side};
use super::gear::{HELD_MOST, Placed};

/// Everything the renderer needs to know about how Skipper looks right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// 1.0 = eyes fully open, 0.0 = closed.
    pub eye_open: f32,
    /// Vertical offset in logical px (+ = down).
    pub bob: f32,
    /// Pupil/gaze offset, each axis in -1.0..=1.0.
    pub look: (f32, f32),
    /// Head (and antenna) offset from the body in logical px.
    pub head: (f32, f32),
    /// Horizontal distance travelled, logical px; scrolls the tread band.
    pub tread: f32,
    /// What the face screen shows.
    pub expression: Expression,
    /// The face being faded out, and how far the fade to `expression` has got
    /// (0..=1; at 1 `from` equals `expression`).
    pub from: Expression,
    pub blend: f32,
    /// Mouth openness 0..=1 (used by [`Expression::Talking`]).
    pub mouth: f32,
    /// Animation frame of the current reaction (advances every [`FRAME_STEP`]).
    pub frame: u8,
    /// The arms, left then right, while each is out.
    pub arms: [Option<ArmPose>; 2],
    /// The broken voice box: 0 is a quiet grille, 1..=3 are spark frames.
    pub crackle: u8,
    /// A bolt shaken loose and falling: 0..=1 progress, `None` when there is none.
    pub bolt: Option<f32>,
    /// The thruster under the treads: 0 off, 1..=2 flicker frames.
    pub thruster: u8,
    /// Whole-body posture: turn, crouch, lean, lie.
    pub body: Body,
    /// Which way he's turned and how his weight sits.
    pub turn: Turn,
    /// The cube in his hands: true for a main task's.
    pub carry: Option<bool>,
    /// What he holds.
    pub gear: [Option<Placed>; HELD_MOST],
    /// Sitting at his desk.
    pub desk: bool,
    /// The sun is down: his lamp is lit.
    pub dark: bool,
    /// Asleep, his lamp glows green like a charger's: 0 not yet, then 1 to [`CHARGE_STEPS`].
    pub charge: u8,
}

/// How he is turned and leaning, from [`crate::app::weight`]. All nought: square to us.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turn {
    /// Degrees, + toward the right of the screen.
    pub body: f32,
    pub head: f32,
    /// Degrees the head is bent, + down.
    pub nod: f32,
    /// Degrees clockwise, on top of what the activity asks for.
    pub lean: f32,
    /// How far he is pressed down: 0.1 is a tenth of his height.
    pub squash: f32,
    /// How far the tip of the antenna trails, logical px.
    pub sway: f32,
    /// Degrees clockwise about his middle, as he flies.
    pub tilt: f32,
}

/// Which way he faces. Scripts are written for `Right`; for `Left` leans and tilts go the
/// other way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Facing {
    Left,
    Right,
}

/// Whole-body posture, all applied about the tread centre (figure box (60, 114)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub facing: Facing,
    /// Head tilt in degrees, + = clockwise, clamped to +-30.
    pub head_tilt: f32,
    /// 0..=1: the neck shortens by up to 10 px and the torso squashes to 85% height.
    pub crouch: f32,
    /// Degrees, the whole figure about the tread centre, clamped to +-25.
    pub lean: f32,
    /// Logical px up, added to bob.
    pub hop: f32,
    /// Whole turns on the spot, + toward the right of the screen: 2.5 is two and a half.
    pub spin: f32,
    /// Whole somersaults backward about his middle.
    pub flip: f32,
    /// 0..=1: rotate up to 90 degrees onto his side about the tread's left end.
    pub lie: f32,
    /// Logical px sideways, the whole figure, clamped to +-6.
    pub jolt: f32,
    /// How far the loose cable at his back hangs out, 0..=1.
    pub cable: f32,
    /// Degrees the head is turned, + ahead of him.
    pub head_turn: f32,
    /// Degrees the head is bent, + down.
    pub nod: f32,
    /// 0..=1: off the ground, so he throws no shadow there.
    pub aloft: f32,
    /// Multiplier on tread scroll, may be negative.
    pub tread_speed: f32,
}

impl Body {
    pub const NEUTRAL: Body = Body {
        facing: Facing::Right,
        head_tilt: 0.0,
        crouch: 0.0,
        lean: 0.0,
        hop: 0.0,
        spin: 0.0,
        flip: 0.0,
        lie: 0.0,
        jolt: 0.0,
        cable: 0.0,
        head_turn: 0.0,
        nod: 0.0,
        aloft: 0.0,
        tread_speed: 1.0,
    };

    /// Clamped to range and snapped to what the renderer draws: whole degrees for
    /// tilt and lean, 5% steps for the rest. `hop` and `tread_speed`
    /// pass through (they are folded into bob and tread elsewhere).
    pub fn snapped(self) -> Body {
        let pct = |v: f32| (v.clamp(0.0, 1.0) * 20.0).round() / 20.0;
        let round = |v: f32| pct(v.rem_euclid(1.0)) % 1.0;
        Body {
            head_tilt: self.head_tilt.clamp(-30.0, 30.0).round(),
            crouch: pct(self.crouch),
            lean: self.lean.clamp(-25.0, 25.0).round(),
            spin: round(self.spin),
            flip: round(self.flip),
            lie: pct(self.lie),
            cable: pct(self.cable),
            head_turn: self.head_turn.clamp(-70.0, 70.0).round(),
            nod: self.nod.clamp(-20.0, 20.0).round(),
            aloft: pct(self.aloft),
            jolt: self.jolt.clamp(-6.0, 6.0).round(),
            ..self
        }
    }
}

/// What the dot-matrix face screen shows: a mood, talking, or a system event.
/// Every face uses at most three items (two eyes + mouth, or icon(s) + mouth).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Expression {
    /// Default mood: cocked brow over a wide eye, half-lidded eye, lopsided smirk.
    #[default]
    Idle,
    /// Mood: wide eyes, small round mouth, antenna bolt upright.
    Alert,
    /// Mood: happy arc eyes, grin, mint antenna.
    Pleased,
    /// Mood: slanted brows, frown, red bent antenna.
    Annoyed,
    /// Mood: eyes shut, antenna drooping and dark.
    Sleeping,
    /// Mood: eyes up, dots ticking over, antenna tipped aside.
    Thinking,
    /// Unread mail waiting: an envelope over a smile. Stays until he's told you.
    Mail,
    /// Saying something: idle eyes, mouth flapping.
    Talking,
    /// Charger plugged in: bolt eyes charge up, grin.
    Charging,
    /// Charger pulled: plug slides out of the socket, shocked "o".
    Unplugged,
    /// Battery at 20%: battery icon with a blinking last bar, wobbly mouth.
    BatteryLow,
    /// Battery at 10%: empty red battery blinking, zigzag mouth, shaking.
    BatteryCritical,
    /// Wi-Fi switched on: arcs light up one by one, smile.
    WifiOn,
    /// Wi-Fi switched off: slashed Wi-Fi, flat mouth.
    WifiOff,
    /// Bluetooth switched on: rune, smile.
    BluetoothOn,
    /// Bluetooth switched off: slashed rune, flat mouth.
    BluetoothOff,
    /// Mood-less feeling: eyes drooping at the outer corners, shallow frown.
    Sad,
    /// Sad, eyes shut-ish, a tear falling under each eye in a loop.
    Crying,
    /// Arc eyes, wide open grin.
    Laughing,
    /// Eyes down, small wavy mouth, blush dots under the eyes.
    Embarrassed,
    /// Wide round eyes under raised brows, round "o" mouth.
    Surprised,
    /// Eyes going round, wobbly mouth.
    Dizzy,
    /// His power goes: the screen shrinks to a dot and is black, the antenna drooping and dark.
    Out,
    /// Something is playing: bars bouncing in a set loop.
    Music,
    /// A focus session: level eyes over the minutes left.
    Focus,
    /// Two hearts for eyes, with the heart gesture.
    Heart,
}

impl Expression {
    /// The lasting moods, as opposed to talking and one-off events.
    pub const MOODS: [Expression; 6] = [
        Expression::Idle,
        Expression::Alert,
        Expression::Pleased,
        Expression::Annoyed,
        Expression::Sleeping,
        Expression::Thinking,
    ];

    /// The expression called `name` in snake_case (as written in activity scripts).
    #[allow(dead_code)]
    pub fn from_name(name: &str) -> Option<Expression> {
        Some(match name {
            "idle" => Expression::Idle,
            "alert" => Expression::Alert,
            "pleased" => Expression::Pleased,
            "annoyed" => Expression::Annoyed,
            "sleeping" => Expression::Sleeping,
            "thinking" => Expression::Thinking,
            "mail" => Expression::Mail,
            "talking" => Expression::Talking,
            "charging" => Expression::Charging,
            "unplugged" => Expression::Unplugged,
            "battery_low" => Expression::BatteryLow,
            "battery_critical" => Expression::BatteryCritical,
            "wifi_on" => Expression::WifiOn,
            "wifi_off" => Expression::WifiOff,
            "bluetooth_on" => Expression::BluetoothOn,
            "bluetooth_off" => Expression::BluetoothOff,
            "sad" => Expression::Sad,
            "crying" => Expression::Crying,
            "laughing" => Expression::Laughing,
            "embarrassed" => Expression::Embarrassed,
            "surprised" => Expression::Surprised,
            "dizzy" => Expression::Dizzy,
            "out" => Expression::Out,
            "music" => Expression::Music,
            "focus" => Expression::Focus,
            "heart" => Expression::Heart,
            _ => return None,
        })
    }

    /// Every expression (used by tests and the contact sheet).
    #[cfg(test)]
    pub const ALL: [Expression; 26] = [
        Expression::Idle,
        Expression::Alert,
        Expression::Pleased,
        Expression::Annoyed,
        Expression::Sleeping,
        Expression::Thinking,
        Expression::Mail,
        Expression::Talking,
        Expression::Charging,
        Expression::Unplugged,
        Expression::BatteryLow,
        Expression::BatteryCritical,
        Expression::WifiOn,
        Expression::WifiOff,
        Expression::BluetoothOn,
        Expression::BluetoothOff,
        Expression::Sad,
        Expression::Crying,
        Expression::Laughing,
        Expression::Embarrassed,
        Expression::Surprised,
        Expression::Dizzy,
        Expression::Out,
        Expression::Music,
        Expression::Focus,
        Expression::Heart,
    ];
}

impl Pose {
    pub fn rest() -> Pose {
        Pose {
            eye_open: 1.0,
            bob: 0.0,
            look: (0.0, 0.0),
            head: (0.0, 0.0),
            tread: 0.0,
            expression: Expression::Idle,
            from: Expression::Idle,
            blend: 1.0,
            mouth: 0.0,
            frame: 0,
            arms: [None, None],
            crackle: 0,
            bolt: None,
            thruster: 0,
            body: Body::NEUTRAL,
            turn: Turn::default(),
            carry: None,
            gear: [None; HELD_MOST],
            desk: false,
            dark: false,
            charge: 0,
        }
    }
}

impl From<Mood> for Expression {
    fn from(mood: Mood) -> Expression {
        match mood {
            Mood::Idle => Expression::Idle,
            Mood::Alert => Expression::Alert,
            Mood::Pleased => Expression::Pleased,
            Mood::Annoyed => Expression::Annoyed,
            Mood::Sleeping => Expression::Sleeping,
            Mood::Thinking => Expression::Thinking,
        }
    }
}

/// How bright the green light gets, in steps, and how long it takes to swell and fade.
pub const CHARGE_STEPS: u8 = 10;
const CHARGE_PERIOD_S: f32 = 4.0;
/// A blink or a yawn shuts his eyes too. He's asleep once they have been shut this long.
const DOZED_OFF: Duration = Duration::from_millis(1300);
/// Bob amplitude (logical px) and period.
const BOB_PX: f32 = 2.0;
const BOB_PERIOD_S: f32 = 3.0;
/// Eyelid closes fast, opens a bit slower.
const CLOSE: Duration = Duration::from_millis(80);
const OPEN: Duration = Duration::from_millis(120);
/// Random gap between blinks, start to start.
const GAP_MIN_MS: u64 = 2500;
const GAP_MAX_MS: u64 = 6000;
/// A double blink's second blink starts this long after the first.
const DOUBLE_GAP: Duration = Duration::from_millis(300);
/// One blink in this many is a double blink.
const DOUBLE_ODDS: u32 = 6;
const FRAME: Duration = Duration::from_millis(33);
/// The tick when only the idle bob moves.
const REST_FRAME: Duration = Duration::from_millis(100);
/// Reaction animation frame length.
pub const FRAME_STEP: Duration = Duration::from_millis(120);
const MAX_FRAME: u8 = 63;
/// The screen is black from this frame of [`Expression::Out`].
const OUT_FRAMES: u8 = 7;
/// Cross-fade between two faces.
const BLEND: Duration = Duration::from_millis(200);
/// Thinking: the tape reels turn an eighth this often.
pub const REEL_STEP: Duration = Duration::from_millis(240);
/// Unplugged: a little startled hop.
const HOP_PX: f32 = 4.0;
const HOP_S: f32 = 0.4;
/// Critical battery: nervous shake at the start of the reaction.
const SHAKE_PX: f32 = 1.5;
const SHAKE_HZ: f32 = 9.0;
const SHAKE_FOR_S: f32 = 0.8;
/// The voice box sparks for this long when a talk starts, a new frame every `SPARK_STEP_MS`.
const SPARK_FOR_MS: u128 = 600;
const SPARK_STEP_MS: u128 = 90;
/// The spark frame (1 to 3) `ms` into a spark.
fn spark_frame(ms: u128) -> u8 {
    1 + (ms / SPARK_STEP_MS % 3) as u8
}
/// After that it flickers once in a while, for `FLICKER_MS` at a time.
const FLICKER_GAP_MS: std::ops::RangeInclusive<u64> = 1100..=1700;
const FLICKER_MS: u64 = 60;
/// A dropped bolt takes this long to fall, bounce and fade.
const BOLT_MS: u64 = 1200;
/// Dancing: the bars step this often, and the head goes there and back in `SWAY_S`.
const BAR_STEP: Duration = Duration::from_millis(150);
pub const BAR_FRAMES: u8 = 8;
const SWAY_S: f32 = 1.2;
const SWAY_DEG: f32 = 8.0;
/// The thruster flame swaps frames this often.
const THRUSTER_STEP_MS: u128 = 80;

/// Idle animation clock: breathing bob plus randomised blinking.
pub struct Animator {
    start: Instant,
    rng: fastrand::Rng,
    blink_start: Option<Instant>,
    next_blink: Instant,
    /// True when `next_blink` is the second half of a double blink.
    double_pending: bool,
    /// Talking from .0 until .1.
    talking: Option<(Instant, Instant)>,
    /// The next one-frame spark while talking, and the spark frame to show then.
    flicker: (Instant, u8),
    /// A burst of sparks that doesn't need talking, and when it began.
    spark: Option<Instant>,
    /// A bolt falling, and when it came loose.
    bolt: Option<Instant>,
    /// In the air: the thruster burns.
    flying: bool,
    /// Something is playing and he's free to enjoy it.
    dancing: bool,
    /// When the focus session ends.
    focus_until: Option<Instant>,
    /// A timed reaction: expression, start, end.
    reaction: Option<(Expression, Instant, Instant)>,
    /// The lasting mood underneath talking and reactions, and when it was set.
    mood: (Expression, Instant),
    /// The face an activity holds: over the mood, under talking and reactions.
    activity: Option<Expression>,
    /// Face on screen, the one it replaced, and when that happened.
    shown: Expression,
    from: Expression,
    changed: Instant,
    /// Each arm's move and when it started, left then right.
    gestures: [Option<(Move, Instant)>; 2],
    /// Eyes held somewhere, until the instant.
    gaze: Option<((f32, f32), Instant)>,
    /// A short bodily reflex and when it started.
    shake: Option<(Shake, Instant)>,
}

/// A reflex of the whole body.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shake {
    /// A startled hop.
    Flinch,
    /// Swaying after being put down.
    Wobble,
}

const FLINCH_S: f32 = 0.3;
const FLINCH_HOP: f32 = 5.0;
const WOBBLE_S: f32 = 0.6;
const WOBBLE_LEAN: f32 = 8.0;

impl Shake {
    fn length(self) -> f32 {
        match self {
            Shake::Flinch => FLINCH_S,
            Shake::Wobble => WOBBLE_S,
        }
    }

    /// The body `t` seconds in.
    fn body(self, t: f32) -> Body {
        match self {
            Shake::Flinch => Body {
                hop: FLINCH_HOP * (std::f32::consts::PI * t / FLINCH_S).sin(),
                ..Body::NEUTRAL
            },
            // Two swings to each side over the whole time.
            Shake::Wobble => Body {
                lean: WOBBLE_LEAN * (std::f32::consts::TAU * 2.0 * t / WOBBLE_S).sin(),
                ..Body::NEUTRAL
            },
        }
    }
}

impl Animator {
    pub fn new(start: Instant, seed: u64) -> Animator {
        let mut rng = fastrand::Rng::with_seed(seed);
        let next_blink = start + Duration::from_millis(rng.u64(GAP_MIN_MS..=GAP_MAX_MS));
        Animator {
            start,
            rng,
            blink_start: None,
            next_blink,
            double_pending: false,
            talking: None,
            flicker: (start, 1),
            spark: None,
            bolt: None,
            flying: false,
            dancing: false,
            focus_until: None,
            reaction: None,
            mood: (Expression::Idle, start),
            activity: None,
            shown: Expression::Idle,
            from: Expression::Idle,
            changed: start,
            gestures: [None, None],
            gaze: None,
            shake: None,
        }
    }

    pub fn pose(&mut self, now: Instant) -> Pose {
        // Catch up on any blinks that came due (also handles long sleeps gracefully).
        while now >= self.next_blink {
            let started = self.next_blink;
            self.blink_start = Some(started);
            if !self.double_pending && self.rng.u32(0..DOUBLE_ODDS) == 0 {
                self.double_pending = true;
                self.next_blink = started + DOUBLE_GAP;
            } else {
                self.double_pending = false;
                self.next_blink =
                    started + Duration::from_millis(self.rng.u64(GAP_MIN_MS..=GAP_MAX_MS));
            }
        }

        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let bob = BOB_PX * (std::f32::consts::TAU * t / BOB_PERIOD_S).sin();
        // Priority: talking > timed reaction > activity face > mood.
        let reaction = self.reaction.filter(|(_, _, until)| now < *until);
        let (expression, mouth) = match (self.talking, reaction) {
            (Some((from, until)), _) if now < until => {
                // ~4 syllables a second, starting shut.
                let t = now.saturating_duration_since(from).as_secs_f32();
                let flap = 0.5 - 0.5 * (std::f32::consts::TAU * 4.0 * t).cos();
                (Expression::Talking, flap)
            }
            (_, Some((e, _, _))) => (e, 0.0),
            _ => {
                // Music only takes the place of the everyday smirk.
                let free = self.dancing && self.mood.0 == Expression::Idle;
                let rest = if free { Expression::Music } else { self.mood.0 };
                (self.activity.unwrap_or(rest), 0.0)
            }
        };
        let crackle = self.crackle(now);
        let bolt = self.bolt_progress(now);
        let thruster = self.thruster(now);
        if expression != self.shown {
            self.from = self.shown;
            self.shown = expression;
            self.changed = now;
        }
        let faded = now.saturating_duration_since(self.changed).as_secs_f32();
        let blend = if self.from == self.shown {
            1.0
        } else {
            (faded / BLEND.as_secs_f32()).min(1.0)
        };

        let mut bob = bob;
        let mut head = (0.0, 0.0);
        let mut frame = 0;
        if expression == Expression::Thinking {
            let since = now.saturating_duration_since(self.mood.1);
            frame = (since.as_millis() / REEL_STEP.as_millis() % 4) as u8;
        }
        if let Some((e, from, _)) = reaction
            && e == expression
        {
            let t = now.saturating_duration_since(from);
            frame = (t.as_millis() / FRAME_STEP.as_millis()).min(MAX_FRAME as u128) as u8;
            let t = t.as_secs_f32();
            if e == Expression::Unplugged && t < HOP_S {
                bob -= HOP_PX * (std::f32::consts::PI * t / HOP_S).sin();
            }
            if e == Expression::BatteryCritical && t < SHAKE_FOR_S {
                head.0 = SHAKE_PX * (std::f32::consts::TAU * SHAKE_HZ * t).sin();
            }
        }
        if expression == Expression::Crying {
            // Tears loop for as long as the face is shown, however it got here.
            let since = now.saturating_duration_since(self.changed);
            frame = (since.as_millis() / FRAME_STEP.as_millis() % (MAX_FRAME as u128 + 1)) as u8;
        }
        if expression == Expression::Out {
            let since = now.saturating_duration_since(self.changed);
            frame = (since.as_millis() / FRAME_STEP.as_millis()).min(OUT_FRAMES.into()) as u8;
        }
        // With his power off he doesn't so much as bob.
        let on = |e| if e == Expression::Out { 0.0 } else { 1.0 };
        bob *= on(self.from) + (on(expression) - on(self.from)) * blend;
        if expression == Expression::Dizzy {
            let since = now.saturating_duration_since(self.changed);
            frame = (since.as_millis() / FRAME_STEP.as_millis() % 4) as u8;
        }
        let mut charge = 0;
        if expression == Expression::Sleeping
            && let Some(asleep) = now
                .saturating_duration_since(self.changed)
                .checked_sub(DOZED_OFF)
        {
            let turn = std::f32::consts::TAU * asleep.as_secs_f32() / CHARGE_PERIOD_S;
            let swell = 0.5 - 0.5 * turn.cos();
            charge = 1 + (swell * f32::from(CHARGE_STEPS - 1)).round() as u8;
        }
        if expression == Expression::Music {
            let since = now.saturating_duration_since(self.start);
            frame = (since.as_millis() / BAR_STEP.as_millis() % BAR_FRAMES as u128) as u8;
        }
        if expression == Expression::Focus {
            // The minutes left, rounded up.
            let left = self.focus_until.map_or(0, |t| {
                t.saturating_duration_since(now).as_secs().div_ceil(60)
            });
            frame = left.min(u8::MAX.into()) as u8;
        }
        let look = self
            .gaze
            .filter(|&(_, until)| now < until)
            .map_or((0.0, 0.0), |(l, _)| l);
        let body = match self.shake {
            Some((shake, from)) => {
                let t = now.saturating_duration_since(from).as_secs_f32();
                if t < shake.length() {
                    shake.body(t)
                } else {
                    self.shake = None;
                    Body::NEUTRAL
                }
            }
            None if expression == Expression::Music => Body {
                head_tilt: SWAY_DEG * (std::f32::consts::TAU * t / SWAY_S).sin(),
                ..Body::NEUTRAL
            },
            None => Body::NEUTRAL,
        };
        Pose {
            // His eyes are shut: blinks would only be more pictures to draw.
            eye_open: if charge > 0 { 1.0 } else { self.eye_open(now) },
            bob,
            look,
            body,
            head,
            expression,
            from: if blend < 1.0 { self.from } else { expression },
            blend,
            mouth,
            frame,
            arms: self.arms(now),
            crackle,
            bolt,
            thruster,
            charge,
            ..Pose::rest()
        }
    }

    /// The voice box: sparks for the first moments of a talk, then a one-frame
    /// flicker every second or so. Quiet when not talking.
    fn crackle(&mut self, now: Instant) -> u8 {
        if let Some(from) = self.spark {
            let ms = now.saturating_duration_since(from).as_millis();
            if ms < SPARK_FOR_MS {
                return spark_frame(ms);
            }
            self.spark = None;
        }
        let Some((from, until)) = self.talking.filter(|(_, until)| now < *until) else {
            return 0;
        };
        let _ = until;
        let ms = now.saturating_duration_since(from).as_millis();
        if ms < SPARK_FOR_MS {
            return spark_frame(ms);
        }
        let (at, frame) = self.flicker;
        if now < at {
            return 0;
        }
        if now < at + Duration::from_millis(FLICKER_MS) {
            return frame;
        }
        // Missed or finished: line up the next one.
        let gap = self.rng.u64(FLICKER_GAP_MS);
        self.flicker = (now + Duration::from_millis(gap), 1 + self.rng.u8(0..3));
        0
    }

    /// How far the bolt has fallen (0..=1), forgotten once it is gone.
    fn bolt_progress(&mut self, now: Instant) -> Option<f32> {
        let t = now.saturating_duration_since(self.bolt?);
        if t >= Duration::from_millis(BOLT_MS) {
            self.bolt = None;
            return None;
        }
        Some(t.as_secs_f32() / (BOLT_MS as f32 / 1000.0))
    }

    /// The thruster's flame frame: 0 on the ground, else 1 and 2 by turns.
    fn thruster(&self, now: Instant) -> u8 {
        if !self.flying {
            return 0;
        }
        let ms = now.saturating_duration_since(self.start).as_millis();
        1 + (ms / THRUSTER_STEP_MS % 2) as u8
    }

    /// The running moves' arms; forgets a move once it's over.
    fn arms(&mut self, now: Instant) -> [Option<ArmPose>; 2] {
        Side::BOTH.map(|side| {
            let (m, started) = self.gestures[side.index()]?;
            let arm = arm::pose_at(m, side, now.saturating_duration_since(started));
            if arm.is_none() {
                self.gestures[side.index()] = None;
            }
            arm
        })
    }

    /// Start a move on one arm, replacing that arm's move in progress. A press
    /// (closing something) is never cut short: a move asked for on its side
    /// during one is dropped. The other arm is untouched.
    pub fn gesture(&mut self, now: Instant, m: Move, side: Side) {
        if let Some((Move::Press, started)) = self.gestures[side.index()]
            && now.saturating_duration_since(started) < Move::Press.length()
        {
            return;
        }
        self.gestures[side.index()] = Some((m, now));
    }

    /// Hold the eyes at `look` (each axis -1..=1) for `duration`, over the usual look.
    pub fn look_at(&mut self, now: Instant, look: (f32, f32), duration: Duration) {
        self.gaze = Some((look, now + duration));
    }

    /// A startled hop.
    pub fn flinch(&mut self, now: Instant) {
        self.shake = Some((Shake::Flinch, now));
    }

    /// Sway for a moment, as after being put down.
    pub fn wobble(&mut self, now: Instant) {
        self.shake = Some((Shake::Wobble, now));
    }

    /// Keep both arms stretched up, as if hanging from a hand: start it, and carry on
    /// from its held part when it runs out. `release` ends it.
    pub fn dangle(&mut self, now: Instant) {
        const HELD: Duration = Duration::from_millis(250);
        const REISSUE: Duration = Duration::from_millis(600);
        for side in Side::BOTH {
            let slot = &mut self.gestures[side.index()];
            match *slot {
                Some((Move::Stretch, at)) if now.saturating_duration_since(at) < REISSUE => {}
                Some((Move::Stretch, _)) => *slot = Some((Move::Stretch, now - HELD)),
                _ => *slot = Some((Move::Stretch, now)),
            }
        }
    }

    /// Arms down at once.
    pub fn release(&mut self) {
        self.gestures = [None, None];
    }

    /// Start a move on each arm.
    #[allow(dead_code)] // the activity engine plays two-armed moves
    pub fn both(&mut self, now: Instant, left: Move, right: Move) {
        self.gesture(now, left, Side::Left);
        self.gesture(now, right, Side::Right);
    }

    /// Whether any arm is out.
    #[cfg(test)]
    pub fn gesturing(&self, now: Instant) -> bool {
        self.gestures
            .iter()
            .flatten()
            .any(|(m, started)| now.saturating_duration_since(*started) < m.length())
    }

    /// Change the lasting mood.
    pub fn set_mood(&mut self, now: Instant, mood: Expression) {
        if mood != self.mood.0 {
            self.mood = (mood, now);
        }
    }

    /// The face an activity wants held (`None`: back to the mood).
    pub fn set_activity_face(&mut self, face: Option<Expression>) {
        self.activity = face;
    }

    /// Flap the mouth for `duration` from `now`.
    pub fn talk(&mut self, now: Instant, duration: Duration) {
        self.talking = Some((now, now + duration));
        let gap = self.rng.u64(FLICKER_GAP_MS);
        self.flicker = (
            now + Duration::from_millis(SPARK_FOR_MS as u64 + gap),
            1 + self.rng.u8(0..3),
        );
    }

    /// Spark the voice box for a moment, talking or not.
    pub fn spark(&mut self, now: Instant) {
        self.spark = Some(now);
    }

    /// Shake a bolt loose: it falls, bounces once and fades.
    pub fn drop_bolt(&mut self, now: Instant) {
        self.bolt = Some(now);
    }

    /// Light or douse the thruster: on while he is in the air.
    pub fn set_flying(&mut self, on: bool) {
        self.flying = on;
    }

    /// Start or stop dancing.
    pub fn set_dancing(&mut self, on: bool) {
        self.dancing = on;
    }

    /// The end of the focus session, for the minutes on his `Focus` face.
    pub fn set_focus(&mut self, until: Option<Instant>) {
        self.focus_until = until;
    }

    /// Stop talking immediately.
    pub fn hush(&mut self) {
        self.talking = None;
    }

    /// Show `expression` for `duration` (replaces any running reaction).
    pub fn react(&mut self, now: Instant, expression: Expression, duration: Duration) {
        self.reaction = Some((expression, now, now + duration));
    }

    /// When to draw next: at full rate while anything is moving, otherwise a slow tick
    /// (enough for the idle bob), or sooner if a blink is due.
    pub fn next_frame(&self, now: Instant) -> Instant {
        if self.moving(now) {
            return now + FRAME;
        }
        (now + REST_FRAME).min(self.next_blink)
    }

    /// Whether anything but the idle bob is changing on screen.
    fn moving(&self, now: Instant) -> bool {
        let within = |from: Instant, len: Duration| now.saturating_duration_since(from) < len;
        self.blink_start.is_some_and(|s| within(s, CLOSE + OPEN))
            || self.talking.is_some_and(|(_, until)| now < until)
            || self.reaction.is_some_and(|(_, _, until)| now < until)
            || self
                .gestures
                .iter()
                .flatten()
                .any(|(m, started)| within(*started, m.length()))
            || self.gaze.is_some_and(|(_, until)| now < until)
            || self.shake.is_some()
            || self
                .spark
                .is_some_and(|s| within(s, Duration::from_millis(SPARK_FOR_MS as u64)))
            || self
                .bolt
                .is_some_and(|s| within(s, Duration::from_millis(BOLT_MS)))
            || self.flying
            || within(self.changed, BLEND)
            || self.shown == Expression::Out && within(self.changed, FRAME_STEP * OUT_FRAMES.into())
            || self.shown == Expression::Thinking
            || self.shown == Expression::Crying
    }

    fn eye_open(&self, now: Instant) -> f32 {
        let Some(start) = self.blink_start else {
            return 1.0;
        };
        let t = now.saturating_duration_since(start);
        if t < CLOSE {
            1.0 - t.as_secs_f32() / CLOSE.as_secs_f32()
        } else if t < CLOSE + OPEN {
            (t - CLOSE).as_secs_f32() / OPEN.as_secs_f32()
        } else {
            1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::snake_case;

    #[test]
    fn expression_round_trips_through_its_snake_case_name() {
        for v in Expression::ALL {
            assert_eq!(
                Expression::from_name(&snake_case(&format!("{v:?}"))),
                Some(v)
            );
        }
        assert_eq!(Expression::from_name("nonsense"), None);
    }
    use crate::render::arm::{Move, PRESS_HIT, Side};

    #[test]
    fn asleep_the_green_light_swells_and_fades_but_a_blink_does_not_light_it() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut a = Animator::new(t0, 1);
        a.react(t0, Expression::Sleeping, ms(900));
        assert!((0..20).all(|i| a.pose(t0 + ms(i * 100)).charge == 0));

        let bed = t0 + ms(2000);
        a.set_mood(bed, Expression::Sleeping);
        let mut at = |i: u64| a.pose(bed + ms(i * 100)).charge;
        assert!((0..13).all(|i| at(i) == 0), "not asleep yet");
        let lit: Vec<u8> = (14..100).map(&mut at).collect();
        assert_eq!(lit.iter().min(), Some(&1));
        assert_eq!(lit.iter().max(), Some(&CHARGE_STEPS));
        assert!(lit.windows(2).all(|w| w[0].abs_diff(w[1]) <= 1), "{lit:?}");

        a.set_mood(bed + ms(10_000), Expression::Idle);
        assert_eq!(a.pose(bed + ms(10_050)).charge, 0);
    }

    #[test]
    fn music_puts_bars_on_the_screen_and_sways_the_head_both_ways() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.set_dancing(true);
        let poses: Vec<Pose> = (0..40)
            .map(|i| a.pose(t0 + Duration::from_millis(i * 100)))
            .collect();
        assert!(poses.iter().all(|p| p.expression == Expression::Music));
        let tilts: Vec<f32> = poses.iter().map(|p| p.body.head_tilt).collect();
        assert!(tilts.iter().any(|t| *t > 4.0) && tilts.iter().any(|t| *t < -4.0));
        assert!(poses.iter().any(|p| p.frame != poses[0].frame));
        let later = t0 + Duration::from_secs(5);
        a.set_dancing(false);
        let p = a.pose(later);
        assert_eq!((p.expression, p.body), (Expression::Idle, Body::NEUTRAL));
    }

    #[test]
    fn anything_that_matters_more_than_music_wins() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.set_dancing(true);
        for mood in Expression::MOODS {
            if mood != Expression::Idle {
                a.set_mood(t0, mood);
                assert_eq!(a.pose(t0).expression, mood);
                assert_eq!(a.pose(t0).body.head_tilt, 0.0);
            }
        }
        a.set_mood(t0, Expression::Idle);
        a.talk(t0, Duration::from_secs(1));
        assert_eq!(a.pose(t0).expression, Expression::Talking);
        let after = t0 + Duration::from_secs(2);
        a.react(after, Expression::BatteryLow, Duration::from_secs(1));
        assert_eq!(a.pose(after).expression, Expression::BatteryLow);
        a.set_activity_face(Some(Expression::Sad));
        assert_eq!(
            a.pose(after + Duration::from_secs(2)).expression,
            Expression::Sad
        );
    }

    #[test]
    fn jolt_is_clamped() {
        let b = |jolt| Body {
            jolt,
            ..Body::NEUTRAL
        };
        assert_eq!(b(10.0).snapped().jolt, 6.0);
        assert_eq!(b(-10.0).snapped().jolt, -6.0);
    }

    #[test]
    fn gesture_puts_an_arm_in_the_pose_then_takes_it_away() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        assert!(a.pose(t0).arms.iter().all(Option::is_none));
        a.gesture(t0, Move::Wave, Side::Left);
        let p = a.pose(t0 + Duration::from_millis(300));
        assert!(p.arms[0].is_some() && p.arms[1].is_none());
        assert!(a.gesturing(t0 + Duration::from_millis(300)));
        assert!(
            a.pose(t0 + Move::Wave.length())
                .arms
                .iter()
                .all(Option::is_none)
        );
    }

    #[test]
    fn look_at_overrides_the_look_for_its_duration() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        assert_eq!(a.pose(t0).look, (0.0, 0.0));
        a.look_at(t0, (0.6, -0.4), Duration::from_millis(1500));
        assert_eq!(a.pose(t0 + Duration::from_millis(1000)).look, (0.6, -0.4));
        assert_eq!(a.pose(t0 + Duration::from_millis(1500)).look, (0.0, 0.0));
        // A new one replaces it.
        a.look_at(t0, (1.0, 0.0), Duration::from_secs(2));
        a.look_at(t0, (0.0, 1.0), Duration::from_secs(2));
        assert_eq!(a.pose(t0 + Duration::from_secs(1)).look, (0.0, 1.0));
    }

    #[test]
    fn flinch_hops_and_lands() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.flinch(t0);
        let top = a.pose(t0 + Duration::from_millis(150)).body;
        assert!((top.hop - 5.0).abs() < 0.01, "{}", top.hop);
        assert_eq!(a.pose(t0 + Duration::from_millis(300)).body, Body::NEUTRAL);
    }

    #[test]
    fn wobble_sways_both_ways_twice_then_stops() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.wobble(t0);
        let lean_at = |a: &mut Animator, ms| a.pose(t0 + Duration::from_millis(ms)).body.lean;
        // Quarter periods of a 300 ms swing: right, left, right, left.
        let swings = [75, 225, 375, 525].map(|ms| lean_at(&mut a, ms));
        assert!(
            swings
                .iter()
                .zip([1.0, -1.0, 1.0, -1.0])
                .all(|(l, sign)| (l - 8.0 * sign).abs() < 0.01),
            "{swings:?}"
        );
        assert_eq!(lean_at(&mut a, 600), 0.0);
    }

    #[test]
    fn dangle_holds_the_arms_up_until_released() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.dangle(t0);
        for ms in (0..10_000).step_by(33) {
            let now = t0 + Duration::from_millis(ms);
            a.dangle(now);
            let p = a.pose(now);
            assert!(p.arms.iter().all(Option::is_some), "{ms}");
            if ms > 300 {
                assert_eq!(p.arms[0].unwrap().out, 1.0, "{ms}");
            }
        }
        a.release();
        assert!(
            a.pose(t0 + Duration::from_secs(11))
                .arms
                .iter()
                .all(Option::is_none)
        );
    }

    #[test]
    fn both_arms_can_be_out() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.gesture(t0, Move::Wave, Side::Left);
        a.gesture(t0, Move::Point, Side::Right);
        let p = a.pose(t0 + Duration::from_millis(300));
        assert_eq!(p.arms[0].unwrap().side, Side::Left);
        assert_eq!(p.arms[1].unwrap().side, Side::Right);
        let mut b = Animator::new(t0, 1);
        b.both(t0, Move::Hold, Move::Hold);
        let p = b.pose(t0 + Duration::from_millis(500));
        assert!(p.arms[0].is_some() && p.arms[1].is_some());
    }

    #[test]
    fn same_side_replaces() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.gesture(t0, Move::Wave, Side::Left);
        let t1 = t0 + Duration::from_millis(100);
        a.gesture(t1, Move::Wave, Side::Left);
        // Still waving 50 ms past where the first wave would have ended.
        let late = t0 + Move::Wave.length() + Duration::from_millis(50);
        assert!(a.pose(late).arms[0].is_some());
        // A different move on the same side takes over from the old one.
        a.gesture(late, Move::Point, Side::Left);
        let p = a.pose(late + Duration::from_millis(300)).arms[0].unwrap();
        assert!(p.grip > 0.95, "pointing, not waving: {p:?}");
    }

    #[test]
    fn press_still_guards_its_side_only() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.gesture(t0, Move::Press, Side::Left);
        let t1 = t0 + Duration::from_millis(50);
        a.gesture(t1, Move::Wave, Side::Left);
        a.gesture(t1, Move::Wave, Side::Right);
        let p = a.pose(t0 + PRESS_HIT);
        let left = p.arms[0].unwrap();
        assert!(left.grip > 0.95, "left is still pressing: {left:?}");
        let right = p.arms[1].unwrap();
        assert!(
            right.grip < 0.01 && right.out > 0.5,
            "right waves: {right:?}"
        );
    }

    /// Sample the animator every 10 ms for `secs` seconds.
    fn sample(secs: u64) -> Vec<(f64, Pose)> {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 42);
        (0..secs * 100)
            .map(|i| {
                let now = t0 + Duration::from_millis(i * 10);
                ((i as f64) / 100.0, a.pose(now))
            })
            .collect()
    }

    #[test]
    fn bob_stays_within_two_px() {
        assert!(sample(10).iter().all(|(_, p)| p.bob.abs() <= 2.0));
        assert!(
            sample(10).iter().any(|(_, p)| p.bob.abs() > 1.5),
            "it should actually move"
        );
    }

    #[test]
    fn eyes_open_most_of_the_time() {
        let s = sample(60);
        let open = s.iter().filter(|(_, p)| p.eye_open == 1.0).count();
        let shut = s.iter().filter(|(_, p)| p.eye_open < 0.2).count();
        assert!(
            open as f64 >= 0.9 * s.len() as f64,
            "open {open}/{}",
            s.len()
        );
        assert!(shut >= 8, "only {shut} nearly-closed samples");
    }

    #[test]
    fn blink_gap_in_range() {
        let s = sample(120);
        let starts: Vec<f64> = s
            .windows(2)
            .filter(|w| w[0].1.eye_open == 1.0 && w[1].1.eye_open < 1.0)
            .map(|w| w[1].0)
            .collect();
        assert!(starts.len() >= 15, "too few blinks: {}", starts.len());
        let mut doubles = 0;
        for g in starts.windows(2).map(|w| w[1] - w[0]) {
            if g <= 0.4 {
                doubles += 1;
            } else {
                assert!((2.5..=6.02).contains(&g), "gap {g:.2}s out of range");
            }
        }
        assert!(
            doubles >= 1,
            "expected at least one double blink in 2 minutes"
        );
    }

    #[test]
    fn next_frame_is_about_30fps_while_something_moves() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.talk(t0, Duration::from_secs(1));
        assert_eq!(a.next_frame(t0), t0 + Duration::from_millis(33));
        let mut a = Animator::new(t0, 1);
        a.react(t0, Expression::Annoyed, Duration::from_secs(1));
        assert_eq!(a.next_frame(t0), t0 + Duration::from_millis(33));
        let mut a = Animator::new(t0, 1);
        a.gesture(t0, Move::Wave, Side::Left);
        assert_eq!(a.next_frame(t0), t0 + Duration::from_millis(33));
        let mut a = Animator::new(t0, 1);
        a.flinch(t0);
        assert_eq!(a.next_frame(t0), t0 + Duration::from_millis(33));
        let mut a = Animator::new(t0, 1);
        a.look_at(t0, (1.0, 0.0), Duration::from_secs(1));
        assert_eq!(a.next_frame(t0), t0 + Duration::from_millis(33));
    }

    #[test]
    fn next_frame_rests_when_nothing_moves() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        let now = t0 + Duration::from_millis(500);
        a.pose(now);
        let next = a.next_frame(now);
        assert!(next > now + Duration::from_millis(33));
        assert!(next <= now + Duration::from_millis(100));
        // A reaction wakes the loop to full rate, and it rests again once it is over.
        a.react(now, Expression::Annoyed, Duration::from_millis(300));
        a.pose(now);
        assert_eq!(a.next_frame(now), now + Duration::from_millis(33));
        // The face fades back, then everything is still.
        a.pose(now + Duration::from_secs(2));
        let later = now + Duration::from_secs(3);
        a.pose(later);
        assert!(a.next_frame(later) > later + Duration::from_millis(33));
    }

    #[test]
    fn next_frame_is_fast_during_a_blink() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        let at = a.next_blink + Duration::from_millis(40);
        a.pose(at);
        assert_eq!(a.next_frame(at), at + Duration::from_millis(33));
    }
}

#[cfg(test)]
mod talk_tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn spark_without_talking() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 5);
        assert_eq!(a.pose(t0).crackle, 0);
        a.spark(t0);
        assert!((1..=3).contains(&a.pose(t0 + ms(100)).crackle));
        assert_eq!(a.pose(t0 + ms(700)).crackle, 0);
    }

    #[test]
    fn bolt_falls_and_ends() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 5);
        assert_eq!(a.pose(t0).bolt, None);
        a.drop_bolt(t0);
        let seen: Vec<f32> = (0..12)
            .map(|i| a.pose(t0 + ms(i * 100)).bolt.expect("falling"))
            .collect();
        assert!(seen.windows(2).all(|w| w[1] > w[0]), "{seen:?}");
        assert!(seen.iter().all(|p| (0.0..=1.0).contains(p)));
        assert_eq!(a.pose(t0 + ms(1300)).bolt, None);
    }

    #[test]
    fn with_his_power_off_he_is_still() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 5);
        a.set_activity_face(Some(Expression::Out));
        a.pose(t0);
        assert!(a.moving(t0 + ms(600)), "his screen is going off");
        let off = t0 + FRAME_STEP * OUT_FRAMES.into();
        let still = (0..40).all(|i| {
            let pose = a.pose(off + ms(i * 100));
            pose.bob == 0.0 && pose.frame == OUT_FRAMES
        });
        assert!(still);
        a.set_activity_face(None);
        a.pose(off + ms(4000));
        let bobs = (0..40).any(|i| a.pose(off + ms(4300 + i * 100)).bob != 0.0);
        assert!(bobs, "and back on");
    }

    #[test]
    fn thruster_only_while_flying() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 5);
        assert_eq!(a.pose(t0).thruster, 0);
        a.set_flying(true);
        let frames: Vec<u8> = (0..3)
            .map(|i| a.pose(t0 + ms(i * 80 + 1)).thruster)
            .collect();
        assert!(frames.iter().all(|f| (1..=2).contains(f)), "{frames:?}");
        assert_ne!(frames[0], frames[1]);
        assert_eq!(frames[0], frames[2]);
        a.set_flying(false);
        assert_eq!(a.pose(t0 + ms(300)).thruster, 0);
    }

    #[test]
    fn idle_pose_needs_no_redraw() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 5);
        let now = t0 + ms(1000);
        assert!(!a.moving(now));
        assert!(a.next_frame(now) > now + FRAME);
        a.spark(now);
        a.drop_bolt(now);
        a.set_flying(true);
        assert!(a.moving(now + ms(10)));
        assert_eq!(a.next_frame(now + ms(10)), now + ms(10) + FRAME);
        // Spark and bolt over, no flight: back to rest.
        a.set_flying(false);
        assert!(!a.moving(now + ms(1500)));
    }

    #[test]
    fn grille_crackles_when_talk_starts() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 5);
        for i in 0..150 {
            assert_eq!(a.pose(t0 + Duration::from_millis(i * 33)).crackle, 0);
        }
        let now = t0 + Duration::from_secs(5);
        a.talk(now, Duration::from_secs(2));
        let c = a.pose(now + Duration::from_millis(100)).crackle;
        assert!((1..=3).contains(&c), "{c}");
        let frames: std::collections::HashSet<u8> = (0..6)
            .map(|i| a.pose(now + Duration::from_millis(i * 90)).crackle)
            .collect();
        assert_eq!(frames.len(), 3, "all three spark frames show");
        // Later: mostly quiet, with at most a brief flicker now and then.
        let later: Vec<u8> = (0..60)
            .map(|i| a.pose(now + Duration::from_millis(700 + i * 20)).crackle)
            .collect();
        assert!(later.iter().all(|c| *c <= 3));
        assert!(later.iter().filter(|c| **c == 0).count() >= 50, "{later:?}");
        assert_eq!(a.pose(now + Duration::from_secs(3)).crackle, 0, "talk over");
    }

    #[test]
    fn talking_flaps_mouth_then_returns_to_smug() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 5);
        assert_eq!(a.pose(t0).expression, Expression::Idle);
        a.talk(t0, Duration::from_millis(1000));
        let mouths: Vec<f32> = (0..30)
            .map(|i| {
                let p = a.pose(t0 + Duration::from_millis(i * 33));
                assert_eq!(p.expression, Expression::Talking);
                p.mouth
            })
            .collect();
        let (lo, hi) = mouths
            .iter()
            .fold((1f32, 0f32), |(l, h), m| (l.min(*m), h.max(*m)));
        assert!(lo < 0.3 && hi > 0.7, "mouth should flap: {lo}..{hi}");
        assert_eq!(
            a.pose(t0 + Duration::from_millis(1100)).expression,
            Expression::Idle
        );
    }

    #[test]
    fn activity_face_sits_between_the_mood_and_reactions() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 1);
        a.set_mood(t0, Expression::Pleased);
        a.set_activity_face(Some(Expression::Alert));
        assert_eq!(a.pose(t0).expression, Expression::Alert);
        a.react(t0, Expression::Unplugged, Duration::from_secs(1));
        assert_eq!(a.pose(t0).expression, Expression::Unplugged);
        a.talk(t0, Duration::from_secs(1));
        assert_eq!(a.pose(t0).expression, Expression::Talking);
        let later = t0 + Duration::from_secs(2);
        assert_eq!(a.pose(later).expression, Expression::Alert);
        a.set_activity_face(None);
        assert_eq!(a.pose(later).expression, Expression::Pleased);
    }

    #[test]
    fn hush_stops_talking_now() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 5);
        a.talk(t0, Duration::from_secs(5));
        a.hush();
        assert_eq!(
            a.pose(t0 + Duration::from_millis(10)).expression,
            Expression::Idle
        );
    }
}

#[cfg(test)]
mod reaction_tests {
    use super::*;

    #[test]
    fn talking_beats_reaction_then_back_to_smug() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 9);
        a.react(t0, Expression::Charging, Duration::from_secs(3));
        assert_eq!(a.pose(t0).expression, Expression::Charging);
        a.talk(t0, Duration::from_secs(1));
        assert_eq!(a.pose(t0).expression, Expression::Talking);
        let later = t0 + Duration::from_millis(1500);
        assert_eq!(
            a.pose(later).expression,
            Expression::Charging,
            "talking ended"
        );
        let much_later = t0 + Duration::from_secs(4);
        assert_eq!(
            a.pose(much_later).expression,
            Expression::Idle,
            "reaction ended"
        );
    }

    #[test]
    fn reaction_frames_advance() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 9);
        a.react(t0, Expression::WifiOn, Duration::from_secs(3));
        assert_eq!(a.pose(t0).frame, 0);
        assert_eq!(a.pose(t0 + FRAME_STEP * 3).frame, 3);
        assert_eq!(
            a.pose(t0 + Duration::from_secs(60)).frame,
            0,
            "expired reaction: rest"
        );
    }

    #[test]
    fn unplugged_hops_then_lands() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 9);
        let calm = a.pose(t0).bob;
        a.react(t0, Expression::Unplugged, Duration::from_secs(3));
        let jump = a.pose(t0 + Duration::from_millis(150)).bob;
        assert!(jump < calm - 2.0, "should hop up: {calm} -> {jump}");
        let landed = a.pose(t0 + Duration::from_secs(1)).bob;
        assert!(landed.abs() <= 2.0, "back to normal bob: {landed}");
    }

    #[test]
    fn critical_battery_shakes_briefly() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 9);
        a.react(t0, Expression::BatteryCritical, Duration::from_secs(4));
        let xs: Vec<f32> = (0..20)
            .map(|i| a.pose(t0 + Duration::from_millis(i * 20)).head.0)
            .collect();
        assert!(
            xs.iter().any(|x| *x > 0.5) && xs.iter().any(|x| *x < -0.5),
            "{xs:?}"
        );
        assert_eq!(
            a.pose(t0 + Duration::from_secs(2)).head,
            (0.0, 0.0),
            "shake is brief"
        );
    }
}

#[cfg(test)]
mod mood_tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn mood_change_blends_over_200ms() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 3);
        assert_eq!(a.pose(t0).blend, 1.0, "nothing to blend at the start");
        a.set_mood(t0, Expression::Annoyed);
        let start = a.pose(t0);
        assert_eq!(
            (start.from, start.expression, start.blend),
            (Expression::Idle, Expression::Annoyed, 0.0)
        );
        let half = a.pose(t0 + ms(100));
        assert!((half.blend - 0.5).abs() < 0.01, "{}", half.blend);
        let done = a.pose(t0 + ms(200));
        assert_eq!((done.from, done.blend), (Expression::Annoyed, 1.0));
    }

    #[test]
    fn talking_and_reactions_sit_on_top_of_the_mood() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 3);
        a.set_mood(t0, Expression::Sleeping);
        a.react(t0, Expression::Charging, Duration::from_secs(1));
        assert_eq!(a.pose(t0).expression, Expression::Charging);
        let after = a.pose(t0 + ms(1500));
        assert_eq!(after.expression, Expression::Sleeping);
        assert_eq!(after.from, Expression::Charging, "blends back too");
    }

    #[test]
    fn the_reels_keep_turning_while_he_thinks() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 3);
        a.set_mood(t0, Expression::Thinking);
        let mut seen: Vec<u8> = (0..60).map(|i| a.pose(t0 + ms(i * 100)).frame).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen, vec![0, 1, 2, 3]);
    }

    #[test]
    fn tears_keep_falling_while_crying_is_the_activity_face() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 3);
        a.set_activity_face(Some(Expression::Crying));
        let first = a.pose(t0);
        assert_eq!(first.expression, Expression::Crying);
        let mut seen: Vec<u8> = (0..100).map(|i| a.pose(t0 + ms(i * 120)).frame).collect();
        seen.sort();
        seen.dedup();
        assert!(
            seen.len() > 8,
            "frames keep changing past the settled frame"
        );
        assert_eq!(a.next_frame(t0 + ms(12_000)), t0 + ms(12_000) + FRAME);
    }

    #[test]
    fn crying_restarts_on_reshow() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 3);
        a.set_activity_face(Some(Expression::Crying));
        assert_eq!(a.pose(t0).frame, 0);
        assert!(a.pose(t0 + ms(3000)).frame > 0, "the tears have moved on");
        a.set_activity_face(Some(Expression::Idle));
        a.pose(t0 + ms(4000));
        a.set_activity_face(Some(Expression::Crying));
        assert_eq!(a.pose(t0 + ms(5000)).frame, 0, "tears start again");
    }

    #[test]
    fn crying_idles_when_not_shown() {
        let t0 = Instant::now();
        let mut a = Animator::new(t0, 3);
        a.pose(t0);
        a.set_activity_face(Some(Expression::Crying));
        a.pose(t0 + ms(1000));
        a.set_activity_face(None);
        a.pose(t0 + ms(2000));
        let now = t0 + ms(5000);
        a.pose(now);
        assert!(
            a.next_frame(now) > now + FRAME,
            "no fast redraws after crying"
        );
    }
}
