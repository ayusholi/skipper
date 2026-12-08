//! When something from the brain may be shown, and where typed text goes.

use std::time::Duration;

use skipper_protocol::Command;
use skipper_protocol::command::parse;

/// A passing remark that can't be shown within this is no longer worth saying.
pub const STALE: Duration = Duration::from_secs(30);

/// The brain forgets a question after ten minutes, so don't ask one that old.
const FORGOTTEN: Duration = Duration::from_secs(9 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A line that fades on its own.
    Remark,
    /// A line that stays until clicked.
    Sticky,
    /// A question with two buttons.
    Question,
}

#[derive(Clone, Copy, Debug)]
pub struct Moment {
    /// Quiet hours or stand down.
    pub silenced: bool,
    /// The user typed to the brain a moment ago, so this is probably the answer.
    pub replying: bool,
    /// On screen, with nothing else in the bubble's place.
    pub free: bool,
    /// How long it has been waiting.
    pub age: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Show,
    Hold,
    Drop,
}

pub fn verdict(kind: Kind, now: Moment) -> Verdict {
    let quiet = now.silenced && !now.replying;
    match kind {
        Kind::Remark if quiet => Verdict::Drop,
        Kind::Remark if now.free => Verdict::Show,
        Kind::Remark if now.age > STALE => Verdict::Drop,
        Kind::Sticky if now.free => Verdict::Show,
        Kind::Question if now.age > FORGOTTEN => Verdict::Drop,
        Kind::Question if now.free && !quiet => Verdict::Show,
        _ => Verdict::Hold,
    }
}

/// What the robot does by itself with a typed line while the brain is away:
/// switch stand down on or off. Anything else waits for the brain.
pub fn while_away(typed: &str) -> Option<bool> {
    match parse(typed) {
        Command::Quiet => Some(true),
        Command::WakeUp => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(silenced: bool, replying: bool, free: bool, age: u64) -> Moment {
        Moment {
            silenced,
            replying,
            free,
            age: Duration::from_secs(age),
        }
    }

    #[test]
    fn remarks_are_kept_quiet_when_silenced_and_go_stale() {
        use Verdict::*;
        let say = |m| verdict(Kind::Remark, m);
        assert_eq!(say(moment(false, false, true, 0)), Show);
        assert_eq!(say(moment(true, false, true, 0)), Drop);
        assert_eq!(say(moment(true, true, true, 0)), Show, "an answer");
        assert_eq!(say(moment(false, false, false, 5)), Hold);
        assert_eq!(say(moment(false, false, false, 31)), Drop);
    }

    #[test]
    fn sticky_lines_get_through_quiet_and_wait_as_long_as_it_takes() {
        let say = |m| verdict(Kind::Sticky, m);
        assert_eq!(say(moment(true, false, true, 0)), Verdict::Show);
        assert_eq!(say(moment(false, false, false, 9999)), Verdict::Hold);
    }

    #[test]
    fn questions_wait_out_quiet_hours() {
        let ask = |m| verdict(Kind::Question, m);
        assert_eq!(ask(moment(false, false, true, 0)), Verdict::Show);
        assert_eq!(ask(moment(true, false, true, 300)), Verdict::Hold);
        assert_eq!(ask(moment(true, true, true, 0)), Verdict::Show);
        assert_eq!(ask(moment(false, false, false, 300)), Verdict::Hold);
    }

    #[test]
    fn a_question_held_too_long_is_dropped() {
        // The brain has forgotten it by then, so a yes would do nothing.
        assert_eq!(
            verdict(Kind::Question, moment(false, false, true, 9 * 60 + 1)),
            Verdict::Drop
        );
    }

    #[test]
    fn only_quiet_and_wake_up_work_without_the_brain() {
        assert_eq!(while_away("quiet"), Some(true));
        assert_eq!(while_away("  Wake Up "), Some(false));
        for waits in ["timer 5m", "list", "remind me in 5m to x", "status"] {
            assert_eq!(while_away(waits), None, "{waits}");
        }
    }
}
