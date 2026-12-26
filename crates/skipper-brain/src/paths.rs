//! Where the brain keeps things. Shares the `skipper` folders with the body.

use std::path::PathBuf;

use directories::ProjectDirs;

fn dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", "skipper")
}

/// `~/.config/skipper/brain.toml`
pub fn config() -> PathBuf {
    dirs().map_or_else(
        || "brain.toml".into(),
        |d| d.config_dir().join("brain.toml"),
    )
}

/// `~/.local/share/skipper/brain.db`
pub fn database() -> PathBuf {
    dirs().map_or_else(|| "brain.db".into(), |d| d.data_dir().join("brain.db"))
}

/// `path`, with `~/` as the home folder.
pub fn expand(path: &str) -> PathBuf {
    let home = directories::BaseDirs::new();
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.home_dir().join(rest),
        _ => path.into(),
    }
}

/// The reminders the robot used to keep, to be taken over once.
pub fn old_reminders() -> PathBuf {
    dirs().map_or_else(
        || "reminders.toml".into(),
        |d| d.data_dir().join("reminders.toml"),
    )
}

/// `~/.local/state/skipper/brain.log`
pub fn log() -> PathBuf {
    dirs()
        .and_then(|d| d.state_dir().map(|s| s.join("brain.log")))
        .unwrap_or_else(|| "brain.log".into())
}
