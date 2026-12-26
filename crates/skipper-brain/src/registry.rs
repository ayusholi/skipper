//! Which bodies are connected right now.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use skipper_protocol::{BodyEvent, DeviceKind};

#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub body_id: String,
    pub device: DeviceKind,
    /// When the person was last known to be using it.
    pub last_active: SystemTime,
    connection: u64,
}

#[derive(Default)]
pub struct Registry {
    bodies: HashMap<String, Body>,
    connections: u64,
}

impl Registry {
    /// Add a body, replacing an earlier connection with the same id. The number
    /// returned names this connection.
    pub fn join(&mut self, body_id: &str, device: DeviceKind, now: SystemTime) -> u64 {
        self.connections += 1;
        let body = Body {
            body_id: body_id.to_string(),
            device,
            last_active: now,
            connection: self.connections,
        };
        self.bodies.insert(body.body_id.clone(), body);
        self.connections
    }

    /// Forget a connection. A newer one for the same body is left in place.
    pub fn leave(&mut self, connection: u64) {
        self.bodies.retain(|_, b| b.connection != connection);
    }

    /// Note what an event says about when the person was last there.
    pub fn saw(&mut self, connection: u64, event: &BodyEvent, now: SystemTime) {
        use BodyEvent::*;
        let when = match event {
            UserText { .. }
            | ConfirmAnswer { .. }
            | BubbleClicked { .. }
            | RobotClicked
            | UserActive { .. }
            | Awake { .. }
            | Back { .. } => Some(now),
            UserIdle { seconds } => now.checked_sub(Duration::from_secs(*seconds)),
            Hello { .. }
            | QuietChanged { .. }
            | AppIdle { .. }
            | AppClosed { .. }
            | Usage { .. }
            | FullscreenChanged { .. }
            | ActionResult { .. }
            | ActivityEnded { .. }
            | Reflex { .. } => None,
        };
        let body = self
            .bodies
            .values_mut()
            .find(|b| b.connection == connection);
        if let (Some(body), Some(when)) = (body, when) {
            body.last_active = when;
        }
    }

    /// Everyone connected, in id order.
    pub fn bodies(&self) -> Vec<Body> {
        let mut all: Vec<Body> = self.bodies.values().cloned().collect();
        all.sort_by(|a, b| a.body_id.cmp(&b.body_id));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn ids(r: &Registry) -> Vec<String> {
        r.bodies().into_iter().map(|b| b.body_id).collect()
    }

    #[test]
    fn holds_several_bodies() {
        let mut r = Registry::default();
        let phone = r.join("phone", DeviceKind::Phone, at(1));
        r.join("laptop", DeviceKind::Laptop, at(2));
        assert_eq!(ids(&r), ["laptop", "phone"]);
        assert_eq!(r.bodies()[1].device, DeviceKind::Phone);
        r.leave(phone);
        assert_eq!(ids(&r), ["laptop"]);
    }

    #[test]
    fn a_reconnect_replaces_and_the_old_one_leaving_changes_nothing() {
        let mut r = Registry::default();
        let old = r.join("laptop", DeviceKind::Laptop, at(1));
        let new = r.join("laptop", DeviceKind::Laptop, at(2));
        assert_ne!(old, new);
        r.leave(old);
        r.saw(old, &BodyEvent::RobotClicked, at(50));
        assert_eq!(r.bodies()[0].last_active, at(2));
        assert_eq!(r.bodies().len(), 1);
    }

    #[test]
    fn last_active_follows_what_the_person_did() {
        let mut r = Registry::default();
        let c = r.join("laptop", DeviceKind::Laptop, at(1000));
        let last = |r: &Registry| r.bodies()[0].last_active;
        r.saw(
            c,
            &BodyEvent::UserText {
                text: "list".into(),
                age_seconds: 0,
            },
            at(1100),
        );
        assert_eq!(last(&r), at(1100));
        // Idle for five minutes: they were last there five minutes ago.
        r.saw(c, &BodyEvent::UserIdle { seconds: 300 }, at(1500));
        assert_eq!(last(&r), at(1200));
        // Things the machine does by itself say nothing about the person.
        let result = BodyEvent::ActionResult {
            request_id: "1".into(),
            ok: true,
            detail: None,
        };
        r.saw(c, &result, at(1600));
        r.saw(
            c,
            &BodyEvent::FullscreenChanged { fullscreen: true },
            at(1601),
        );
        assert_eq!(last(&r), at(1200));
        r.saw(
            c,
            &BodyEvent::UserActive {
                seconds: 10,
                idle_seconds: 0,
            },
            at(1700),
        );
        assert_eq!(last(&r), at(1700));
        r.saw(c, &BodyEvent::UserIdle { seconds: u64::MAX }, at(1800));
        assert_eq!(last(&r), at(1700), "nonsense is ignored");
    }
}
