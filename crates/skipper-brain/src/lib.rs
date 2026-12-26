//! The brain: everything the bodies talk to.
//!
//! It will run on a headless server one day, so it must never assume X11 or a desktop.

pub mod breaks;
pub mod clock;
pub mod config;
pub mod crew;
pub mod db;
pub mod found;
pub mod gmail;
pub mod jobs;
pub mod kept;
pub mod llm;
pub mod logs;
pub mod mail;
pub mod memory;
pub mod mind;
pub mod panel;
pub mod paths;
pub mod persona;
pub mod registry;
pub mod reminders;
pub mod server;
pub mod tasks;
pub mod token;
pub mod usage;

/// A fresh, empty directory for one test.
#[cfg(test)]
pub(crate) fn test_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("skipper-brain-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
