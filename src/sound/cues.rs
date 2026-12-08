//! Which sound goes with what, and when Skipper has to keep it down.

use crate::render::animation::Expression;
use crate::voice::Event;
use crate::watch::system::SystemEvent;

use super::Sound;

/// Something worth a noise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// A speech bubble opened, with a line about this.
    Line(Event),
    /// The lasting mood changed to this.
    Mood(Expression),
    System(SystemEvent),
    /// Picked up and moved by the user.
    Dragged,
    /// Off the ground under its own power.
    Flying,
}

pub fn sound_for(cue: Cue) -> Option<Sound> {
    use Sound::*;
    Some(match cue {
        Cue::Line(event) => match event {
            Event::Click | Event::DoubleClick => Chirp,
            Event::ReminderDue | Event::ReminderOverdue => Trill,
            Event::ReminderSet | Event::WakeUp => Rise,
            Event::ReminderCancelled => Fall,
            Event::NoSuchReminder | Event::NotUnderstood => Hmm,
            Event::NothingPending => Chirp,
            // Success.
            Event::AppClosed => Trill,
            Event::AppStillOpen => Hmm,
            Event::BreakNudge | Event::AppIdle => Hmm,
            Event::Error => Fall,
            Event::QuietModeOn => Sleepy,
            // Any other bubble.
            Event::GreetingMorning
            | Event::GreetingAfternoon
            | Event::GreetingEvening
            | Event::GreetingNight => Rise,
        },
        Cue::Mood(mood) => match mood {
            Expression::Alert => Rise,
            Expression::Pleased => Trill,
            Expression::Annoyed => Fall,
            Expression::Sleeping => Sleepy,
            Expression::Thinking => Hmm,
            _ => return None,
        },
        Cue::System(event) => match event {
            SystemEvent::ChargerConnected => Trill,
            SystemEvent::ChargerDisconnected => Fall,
            SystemEvent::BatteryLow(_) => Hmm,
            SystemEvent::BatteryCritical(_) => Sleepy,
            SystemEvent::WifiOn | SystemEvent::BluetoothOn => Rise,
            SystemEvent::WifiOff | SystemEvent::BluetoothOff => Fall,
        },
        Cue::Dragged => Whirr,
        Cue::Flying => Whoosh,
    })
}

/// `silenced` is quiet hours or stand down; `hidden` is out of the way for a
/// fullscreen app. The user's own reminders get through both, as their text does.
pub fn audible(cue: Cue, enabled: bool, silenced: bool, hidden: bool) -> bool {
    let reminder = matches!(cue, Cue::Line(e) if e.is_reminder());
    enabled && (reminder || !(silenced || hidden))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REMINDER: Cue = Cue::Line(Event::ReminderDue);

    #[test]
    fn an_overdue_reminder_gets_through_too() {
        assert!(audible(Cue::Line(Event::ReminderOverdue), true, true, true));
    }

    #[test]
    fn every_line_and_every_new_mood_but_idle_has_a_sound() {
        for e in Event::ALL {
            assert!(sound_for(Cue::Line(e)).is_some(), "{e:?}");
        }
        for m in Expression::MOODS {
            assert_eq!(
                sound_for(Cue::Mood(m)).is_none(),
                m == Expression::Idle,
                "{m:?}"
            );
        }
    }

    #[test]
    fn flying_whooshes_and_dragging_whirrs() {
        assert_eq!(sound_for(Cue::Flying), Some(Sound::Whoosh));
        assert_eq!(sound_for(Cue::Dragged), Some(Sound::Whirr));
    }

    #[test]
    fn sound_switched_off_silences_everything() {
        for cue in [REMINDER, Cue::Flying, Cue::Line(Event::Click)] {
            assert!(!audible(cue, false, false, false), "{cue:?}");
        }
    }

    #[test]
    fn only_reminders_get_through_quiet_and_fullscreen() {
        for (silenced, hidden) in [(true, false), (false, true)] {
            assert!(audible(REMINDER, true, silenced, hidden));
            assert!(!audible(Cue::Flying, true, silenced, hidden));
            assert!(!audible(Cue::Line(Event::Click), true, silenced, hidden));
        }
        assert!(audible(Cue::Flying, true, false, false));
    }
}
