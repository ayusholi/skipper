//! What Skipper's face does when something happens on the system: which face and for
//! how long. Events are faces only — no speech bubbles.

use std::time::Duration;

use crate::render::animation::Expression;
use crate::watch::system::SystemEvent;

#[derive(Debug, PartialEq, Eq)]
pub struct Reaction {
    pub expression: Expression,
    pub duration: Duration,
}

pub fn reaction_for(event: SystemEvent) -> Reaction {
    use SystemEvent::*;
    let secs = Duration::from_secs;
    let (expression, duration) = match event {
        ChargerConnected => (Expression::Charging, secs(4)),
        ChargerDisconnected => (Expression::Unplugged, secs(3)),
        BatteryLow(_) => (Expression::BatteryLow, secs(5)),
        BatteryCritical(_) => (Expression::BatteryCritical, secs(5)),
        WifiOn => (Expression::WifiOn, secs(3)),
        WifiOff => (Expression::WifiOff, secs(3)),
        BluetoothOn => (Expression::BluetoothOn, secs(3)),
        BluetoothOff => (Expression::BluetoothOff, secs(3)),
    };
    Reaction {
        expression,
        duration,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SystemEvent::*;

    const ALL: [SystemEvent; 8] = [
        ChargerConnected,
        ChargerDisconnected,
        BatteryLow(18),
        BatteryCritical(7),
        WifiOn,
        WifiOff,
        BluetoothOn,
        BluetoothOff,
    ];

    #[test]
    fn each_event_has_its_own_face() {
        let mut faces: Vec<Expression> = ALL.iter().map(|&e| reaction_for(e).expression).collect();
        faces.dedup();
        assert_eq!(faces.len(), ALL.len());
        assert!(!faces.contains(&Expression::Idle) && !faces.contains(&Expression::Talking));
    }

    #[test]
    fn reactions_last_a_few_seconds() {
        for e in ALL {
            let d = reaction_for(e).duration;
            assert!(
                (Duration::from_secs(2)..=Duration::from_secs(6)).contains(&d),
                "{e:?}: {d:?}"
            );
        }
    }
}
