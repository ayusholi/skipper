//! What Skipper does when something happens on the system: which face, for how long,
//! and (for notable events) what sarcastic thing he says.

use std::time::Duration;

use crate::animation::{Expression, Icon};
use crate::system::{BatteryMood, SystemEvent};

pub struct Reaction {
    pub expression: Expression,
    pub duration: Duration,
    /// Only notable events talk.
    pub quip: Option<String>,
}

pub fn mood_expression(mood: BatteryMood) -> Expression {
    match mood {
        BatteryMood::Low => Expression::Tired,
        BatteryMood::Critical => Expression::Panic,
    }
}

const CHARGER_IN: &[&str] = &[
    "Ahh. Sweet, sweet electrons.",
    "Finally. I was running on pure spite.",
    "Plugged in. Now we're talking.",
    "Mmm, fresh voltage. My favourite flavour.",
];
const CHARGER_OUT: &[&str] = &[
    "Hey! I was using that.",
    "Cutting the cord? Bold move.",
    "Unplugged. Living dangerously, I see.",
    "Cold turkey on the electrons? Brave.",
];
const FULL: &[&str] = &[
    "100%. Peak robot. You may unplug me now.",
    "Fully charged and still unimpressed.",
    "Battery full. Unlike my patience.",
];
const LOW: &[&str] = &[
    "Battery at {n}%. Just saying.",
    "{n}% left. I'm getting sleepy...",
    "{n}%. Feed me or lose me.",
    "Running on {n}% and good vibes. Mostly {n}%.",
];
const CRITICAL: &[&str] = &[
    "{n}%! This is not a drill!",
    "{n}%. Tell my antenna I loved it.",
    "{n}% left. Plug me in or write my eulogy.",
    "I see a light... no wait, that's {n}% battery.",
];
const WIFI_LOST: &[&str] = &[
    "Wi-Fi's gone. Guess we're reading books now.",
    "No internet. Don't panic. Okay, panic a little.",
    "The internet left. Was it something you said?",
];
const AIRPLANE: &[&str] = &[
    "Airplane mode. Where are we flying?",
    "Offline. Finally, some peace and quiet.",
    "Airplane mode on. Please fasten your seatbelt.",
];

pub fn reaction_for(event: SystemEvent, rng: &mut fastrand::Rng) -> Reaction {
    use SystemEvent::*;
    let secs = Duration::from_secs;
    let (expression, duration, lines, pct): (Expression, Duration, &[&str], Option<u8>) =
        match event {
            ChargerConnected => (Expression::Charged, secs(4), CHARGER_IN, None),
            ChargerDisconnected => (Expression::Startled, secs(3), CHARGER_OUT, None),
            BatteryFull => (Expression::Notice(Icon::BatteryFull), secs(4), FULL, None),
            BatteryLow(n) => (Expression::Tired, secs(4), LOW, Some(n)),
            BatteryCritical(n) => (Expression::Panic, secs(4), CRITICAL, Some(n)),
            WifiConnected => (Expression::Happy, secs(3), &[], None),
            WifiDisconnected => (Expression::Dizzy, secs(4), WIFI_LOST, None),
            WifiRadioOn => (Expression::Notice(Icon::Wifi), secs(3), &[], None),
            WifiRadioOff => (Expression::Notice(Icon::WifiOff), secs(3), &[], None),
            BluetoothOn | BluetoothDeviceConnected => {
                (Expression::Notice(Icon::Bluetooth), secs(3), &[], None)
            }
            BluetoothOff | BluetoothDeviceDisconnected => {
                (Expression::Notice(Icon::BluetoothOff), secs(3), &[], None)
            }
            AirplaneOn => (Expression::Notice(Icon::Plane), secs(4), AIRPLANE, None),
            AirplaneOff => (Expression::Happy, secs(3), &[], None),
        };
    let quip = (!lines.is_empty()).then(|| {
        let line = lines[rng.usize(..lines.len())];
        match pct {
            Some(n) => line.replace("{n}", &n.to_string()),
            None => line.to_string(),
        }
    });
    Reaction {
        expression,
        duration,
        quip,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SystemEvent::*;

    const ALL: [SystemEvent; 15] = [
        ChargerConnected,
        ChargerDisconnected,
        BatteryFull,
        BatteryLow(18),
        BatteryCritical(7),
        WifiConnected,
        WifiDisconnected,
        WifiRadioOn,
        WifiRadioOff,
        BluetoothOn,
        BluetoothOff,
        BluetoothDeviceConnected,
        BluetoothDeviceDisconnected,
        AirplaneOn,
        AirplaneOff,
    ];

    #[test]
    fn quip_policy() {
        let mut rng = fastrand::Rng::with_seed(1);
        let talks = |e| {
            reaction_for(e, &mut fastrand::Rng::with_seed(1))
                .quip
                .is_some()
        };
        for e in [
            ChargerConnected,
            ChargerDisconnected,
            BatteryFull,
            BatteryLow(18),
            BatteryCritical(7),
            WifiDisconnected,
            AirplaneOn,
        ] {
            assert!(talks(e), "{e:?} is notable and should quip");
        }
        for e in [
            WifiConnected,
            WifiRadioOn,
            WifiRadioOff,
            BluetoothOn,
            BluetoothOff,
            BluetoothDeviceConnected,
            BluetoothDeviceDisconnected,
            AirplaneOff,
        ] {
            assert!(!talks(e), "{e:?} is small and should stay quiet");
        }
        assert_eq!(
            reaction_for(ChargerConnected, &mut rng).expression,
            Expression::Charged
        );
        assert_eq!(
            reaction_for(WifiDisconnected, &mut rng).expression,
            Expression::Dizzy
        );
        assert_eq!(
            reaction_for(BatteryCritical(7), &mut rng).expression,
            Expression::Panic
        );
    }

    #[test]
    fn battery_quips_mention_the_percentage() {
        for seed in 0..20 {
            let q = reaction_for(BatteryLow(18), &mut fastrand::Rng::with_seed(seed))
                .quip
                .unwrap();
            assert!(q.contains("18%"), "{q}");
            let q = reaction_for(BatteryCritical(7), &mut fastrand::Rng::with_seed(seed))
                .quip
                .unwrap();
            assert!(q.contains("7%"), "{q}");
        }
    }

    #[test]
    fn every_quip_is_short_and_filled_in() {
        for e in ALL {
            for seed in 0..30 {
                let r = reaction_for(e, &mut fastrand::Rng::with_seed(seed));
                assert!(r.duration >= Duration::from_secs(2));
                if let Some(q) = r.quip {
                    assert!(q.chars().count() <= 70 && !q.contains('{'), "{q}");
                }
            }
        }
    }

    #[test]
    fn moods_map_to_faces() {
        assert_eq!(mood_expression(BatteryMood::Low), Expression::Tired);
        assert_eq!(mood_expression(BatteryMood::Critical), Expression::Panic);
    }
}
