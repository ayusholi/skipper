//! The four things he wants. Each says how much it likes a candidate behaviour.

use super::behaviour::{Behaviour, Stimulus};
use super::config::Traits;
use super::mood::Levels;

/// Get the user back to what they set out to do.
fn keep_on_mission(b: Behaviour, s: Stimulus, t: Traits) -> f32 {
    use Stimulus::*;
    let matters = matches!(s, WorkedTooLong | ReminderDue { .. } | SecurityMail);
    if b == Behaviour::Nudge && matters {
        t.decisiveness
    } else {
        0.0
    }
}

/// Look after the user's hours and health.
fn protect_time(b: Behaviour, s: Stimulus, t: Traits, mood: Levels) -> f32 {
    use Stimulus::*;
    if b != Behaviour::Nudge {
        return 0.0;
    }
    match s {
        WorkedTooLong => t.protectiveness * (0.6 + 0.5 * mood.concern),
        SecurityMail => t.protectiveness,
        _ => 0.0,
    }
}

/// Clear away what isn't being used.
fn tidy_desk(b: Behaviour, s: Stimulus, t: Traits) -> f32 {
    if b == Behaviour::OfferAction && s == Stimulus::AppIdle {
        0.5 + 0.5 * t.decisiveness
    } else {
        0.0
    }
}

/// Speak when it helps, not to be heard.
fn be_useful_not_chatty(b: Behaviour, s: Stimulus, t: Traits) -> f32 {
    let reserve = 1.0 - t.talkativeness;
    match b {
        Behaviour::StayQuiet => 0.5 * reserve,
        Behaviour::FaceOnly => 0.4 * reserve,
        // Answering someone isn't chatter.
        Behaviour::Quip if !s.invited() => -0.5 * reserve,
        _ => 0.0,
    }
}

pub fn score(b: Behaviour, s: Stimulus, t: Traits, mood: Levels) -> f32 {
    keep_on_mission(b, s, t)
        + protect_time(b, s, t, mood)
        + tidy_desk(b, s, t)
        + be_useful_not_chatty(b, s, t)
}
