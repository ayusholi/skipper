//! Which sound goes with what, and when Skipper has to keep it down.

use crate::render::animation::Expression;
use crate::watch::system::SystemEvent;

use super::Sound;

/// Something worth a noise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// One of the robot's own bubbles, or a gesture of its own.
    Own(Sound),
    /// The lasting mood changed to this.
    Mood(Expression),
    System(SystemEvent),
    /// Picked up and moved by the user.
    Dragged,
    /// Off the ground under its own power.
    Flying,
    /// New mail has arrived.
    Mail,
}

pub fn sound_for(cue: Cue) -> Option<Sound> {
    use Sound::*;
    Some(match cue {
        Cue::Own(sound) => sound,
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
        Cue::Mail => Trill,
    })
}

/// `silenced` is quiet hours or stand down; `hidden` is out of the way for a
/// fullscreen app. (The user's reminders come from the brain, and get through.)
pub fn audible(enabled: bool, silenced: bool, hidden: bool) -> bool {
    enabled && !(silenced || hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_new_mood_but_idle_has_a_sound() {
        for m in Expression::MOODS {
            assert_eq!(
                sound_for(Cue::Mood(m)).is_none(),
                m == Expression::Idle,
                "{m:?}"
            );
        }
    }

    #[test]
    fn mail_has_one_sound_and_its_face_none() {
        assert_eq!(sound_for(Cue::Mail), Some(Sound::Trill));
        assert_eq!(sound_for(Cue::Mood(Expression::Mail)), None);
    }

    #[test]
    fn flying_whooshes_and_dragging_whirrs() {
        assert_eq!(sound_for(Cue::Flying), Some(Sound::Whoosh));
        assert_eq!(sound_for(Cue::Dragged), Some(Sound::Whirr));
    }

    #[test]
    fn sound_off_quiet_or_hidden_all_mean_silence() {
        assert!(audible(true, false, false));
        assert!(!audible(false, false, false));
        assert!(!audible(true, true, false));
        assert!(!audible(true, false, true));
    }
}
