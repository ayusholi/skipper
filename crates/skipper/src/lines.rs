//! The few lines the robot has of its own, for when the brain can't speak for
//! it. Everything else it says comes from the brain.

pub const OFFLINE: &str = "Brain offline. I'll pass it on.";
pub const NO_BRAIN: &str = "No brain configured. Set brain_url in my config.";
pub const QUEUE_FULL: &str = "Queue full. The oldest note was dropped.";
pub const STAND_DOWN: &str = "Standing down. I'll keep quiet.";
pub const WAKE_UP: &str = "Back on duty.";
pub const ERROR: &str = "That didn't work. It's in my log.";
pub const NOT_INSTALLED: &str = "Not installed yet. Run ./install.sh first.";

pub fn closed(app: &str) -> String {
    format!("{app} closed.")
}

pub fn still_open(app: &str) -> String {
    format!("{app} is still open. Have a look.")
}
