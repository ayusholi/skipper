//! The few lines the robot has of its own, for when the brain can't speak for
//! it. Everything else it says comes from the brain.

pub const OFFLINE: &str = "Brain offline. I'll pass it on.";
pub const NO_BRAIN: &str = "No brain configured. Set brain_url in my config.";
pub const QUEUE_FULL: &str = "Queue full. The oldest note was dropped.";
pub const STAND_DOWN: &str = "Standing down. I'll keep quiet.";
pub const WAKE_UP: &str = "Back on duty.";
/// Said on start when the brain can't give the greeting.
pub const AWAKE_OFFLINE: &str =
    "Up and running. My brain isn't answering, so this is all I've got.";
pub const AWAKE_ALONE: &str = "Up and running. No brain configured, so I'll keep it short.";
pub const ERROR: &str = "That didn't work. It's in my log.";
pub const NOT_INSTALLED: &str = "Not installed yet. Run ./install.sh first.";

pub fn closed(app: &str) -> String {
    format!("{app} closed.")
}

pub fn one_closed(app: &str) -> String {
    format!("One window closed. {app} is still open.")
}

pub fn still_open(app: &str) -> String {
    format!("{app} is still open. Have a look.")
}
