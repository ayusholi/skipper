//! Choosing what to do about something. Scores weigh it up; the hard rules are
//! applied afterwards and no score can get round them.

use std::collections::HashMap;

use jiff::Timestamp;

use super::config::Config;
use super::drives;
use super::mood::Levels;

/// Something that might deserve a response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stimulus {
    /// The user clicked him.
    Poked,
    /// The robot has just started: always worth a line.
    Wake,
    WorkedTooLong,
    AppIdle,
    /// One of the user's own reminders.
    ReminderDue {
        important: bool,
        overdue: bool,
    },
    SecurityMail,
    /// A window the user said yes to closing has closed, or hasn't.
    CloseDone,
    CloseFailed,
}

impl Stimulus {
    /// No jokes about these.
    pub fn is_serious(self) -> bool {
        matches!(
            self,
            Stimulus::SecurityMail
                | Stimulus::ReminderDue {
                    important: true,
                    overdue: true
                }
        )
    }

    /// The user did something to bring this about.
    pub(super) fn invited(self) -> bool {
        use Stimulus::*;
        matches!(self, Poked | Wake | CloseDone | CloseFailed)
    }

    /// Reminders, serious things and waking up don't wait their turn.
    pub(super) fn always(self) -> bool {
        self.own_reminder() || self.is_serious() || self == Stimulus::Wake
    }

    pub(super) fn own_reminder(self) -> bool {
        matches!(self, Stimulus::ReminderDue { .. })
    }

    fn candidates(self) -> &'static [Behaviour] {
        use Behaviour::*;
        use Stimulus::*;
        match self {
            Poked | CloseDone | CloseFailed => &[StayQuiet, FaceOnly, Quip, LlmSay],
            // Asked for on every start; quiet and mute still hold it back.
            Wake => &[Quip, LlmSay],
            WorkedTooLong => &[StayQuiet, FaceOnly, Nudge, LlmSay],
            AppIdle => &[StayQuiet, FaceOnly, OfferAction, LlmSay],
            // Never anything but telling them.
            ReminderDue { .. } => &[Nudge, LlmSay],
            SecurityMail => &[StayQuiet, FaceOnly, Nudge, LlmSay],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Behaviour {
    StayQuiet,
    FaceOnly,
    Quip,
    Nudge,
    /// Ask whether to do something. Never does it.
    OfferAction,
    /// Where the language model will go (Step B12). Scores nothing until then.
    LlmSay,
}

impl Behaviour {
    pub fn name(self) -> &'static str {
        match self {
            Behaviour::StayQuiet => "stay_quiet",
            Behaviour::FaceOnly => "face_only",
            Behaviour::Quip => "quip",
            Behaviour::Nudge => "nudge",
            Behaviour::OfferAction => "offer_action",
            Behaviour::LlmSay => "llm_say",
        }
    }
}

/// A choice, with what it was chosen from and why.
#[derive(Debug)]
pub struct Decision {
    pub winner: Behaviour,
    /// Everything that was open to him, best first.
    pub ranked: Vec<(Behaviour, f32)>,
    pub why: String,
}

/// What surrounds the event.
#[derive(Clone, Copy, Debug)]
pub struct Context {
    /// Quiet hours or stand down.
    pub quiet: bool,
    /// The user asked not to be told about this.
    pub muted: bool,
    pub sass: u8,
    pub trust: f32,
}

fn appeal(b: Behaviour, s: Stimulus, config: &Config, mood: Levels, ctx: Context) -> f32 {
    if b == Behaviour::LlmSay {
        return 0.0;
    }
    let t = config.traits;
    let trusted = 0.5 + ctx.trust.clamp(0.0, 1.0);
    let lively = 0.5 + 0.5 * mood.energy;
    let base = match b {
        Behaviour::StayQuiet => 0.1 + 0.1 * mood.irritation,
        Behaviour::FaceOnly => 0.3,
        Behaviour::Quip => {
            let invited = if s.invited() { 0.6 } else { 0.0 };
            // A deadpan robot gains little from being at a higher sass.
            let sass = (f32::from(ctx.sass) - 1.0) * 0.05 * (1.0 - 0.5 * t.deadpan);
            (0.6 + 0.4 * t.talkativeness + invited + sass + 0.2 * mood.pride) * lively
        }
        Behaviour::Nudge => (0.4 + drives::score(b, s, t, mood)) * trusted * lively,
        Behaviour::OfferAction => (0.4 + drives::score(b, s, t, mood)) * trusted * lively,
        Behaviour::LlmSay => 0.0,
    };
    match b {
        Behaviour::Nudge | Behaviour::OfferAction => base,
        _ => base + drives::score(b, s, t, mood),
    }
}

fn cooldown(b: Behaviour, config: &Config) -> i64 {
    let c = config.cooldown_seconds;
    match b {
        Behaviour::StayQuiet | Behaviour::LlmSay => 0,
        Behaviour::FaceOnly => c.face_only,
        Behaviour::Quip => c.quip,
        Behaviour::Nudge => c.nudge,
        Behaviour::OfferAction => c.offer_action,
    }
}

/// The rules that no score can break.
fn allowed(b: Behaviour, s: Stimulus, ctx: Context) -> bool {
    use Behaviour::*;
    // The user's own reminders: nothing mutes or silences them.
    if s.own_reminder() {
        return matches!(b, Nudge | LlmSay);
    }
    if ctx.muted {
        return b == StayQuiet;
    }
    if ctx.quiet {
        return matches!(b, StayQuiet | FaceOnly);
    }
    !(s.is_serious() && b == Quip)
}

/// Seconds before `b` may happen again, if it's still cooling down.
fn cooling(
    b: Behaviour,
    s: Stimulus,
    config: &Config,
    last: &HashMap<Behaviour, Timestamp>,
    now: Timestamp,
) -> Option<i64> {
    if s.always() {
        return None;
    }
    let left = cooldown(b, config) - (now.as_second() - last.get(&b)?.as_second());
    (left > 0).then_some(left)
}

/// Every behaviour open to this event, with its score.
pub fn scores(
    s: Stimulus,
    ctx: Context,
    config: &Config,
    mood: Levels,
    last: &HashMap<Behaviour, Timestamp>,
    now: Timestamp,
) -> Vec<(Behaviour, f32)> {
    s.candidates()
        .iter()
        .copied()
        .filter(|&b| allowed(b, s, ctx))
        .filter(|&b| cooling(b, s, config, last, now).is_none())
        .map(|b| (b, appeal(b, s, config, mood, ctx)))
        .collect()
}

/// Why `winner` was the choice, in words for the log.
#[allow(clippy::too_many_arguments)]
pub fn reason(
    winner: Behaviour,
    ranked: &[(Behaviour, f32)],
    s: Stimulus,
    ctx: Context,
    config: &Config,
    mood: Levels,
    last: &HashMap<Behaviour, Timestamp>,
    now: Timestamp,
) -> String {
    if s.own_reminder() {
        return "your own reminder, always told".into();
    }
    if ctx.muted {
        return "topic muted".into();
    }
    if ctx.quiet {
        return "quiet hours or stand down: faces only".into();
    }
    let score = |b| ranked.iter().find(|r| r.0 == b).map_or(0.0, |r| r.1);
    // Something that would have won, had it been allowed to happen again yet.
    for &b in s.candidates() {
        if allowed(b, s, ctx)
            && appeal(b, s, config, mood, ctx) > score(winner)
            && let Some(left) = cooling(b, s, config, last, now)
        {
            let left = if left < 60 {
                format!("{left}s")
            } else {
                format!("{}m", (left + 59) / 60)
            };
            return format!("{} cooling down, {left} left", b.name());
        }
    }
    match ranked.iter().find(|r| r.0 != winner) {
        Some(&(next, next_score)) => {
            format!("beat {} by {:.2}", next.name(), score(winner) - next_score)
        }
        None => "only choice".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the candidate lists say, the rule itself refuses the joke.
    #[test]
    fn the_rule_refuses_a_joke_about_anything_serious() {
        let calm = Context {
            quiet: false,
            muted: false,
            sass: 3,
            trust: 0.5,
        };
        assert!(allowed(Behaviour::Quip, Stimulus::Poked, calm));
        assert!(!allowed(Behaviour::Quip, Stimulus::SecurityMail, calm));
    }
}
