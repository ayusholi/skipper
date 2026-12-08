//! A hello, once per login.

use std::path::{Path, PathBuf};

use crate::config::TimeOfDay;
use crate::voice::Event;

/// The greeting that suits the time.
pub fn for_time(now: TimeOfDay) -> Event {
    match now.hour {
        5..12 => Event::GreetingMorning,
        12..17 => Event::GreetingAfternoon,
        17..22 => Event::GreetingEvening,
        _ => Event::GreetingNight,
    }
}

pub fn greeted(marker: &Path) -> bool {
    marker.exists()
}

pub fn mark_greeted(marker: &Path) -> std::io::Result<()> {
    std::fs::write(marker, b"")
}

/// In the runtime directory, which the system empties at logout.
pub fn marker_path() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(Path::new(&dir).join("skipper-greeted"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_greeting_follows_the_clock() {
        for (hour, event) in [
            (4, Event::GreetingNight),
            (5, Event::GreetingMorning),
            (11, Event::GreetingMorning),
            (12, Event::GreetingAfternoon),
            (16, Event::GreetingAfternoon),
            (17, Event::GreetingEvening),
            (21, Event::GreetingEvening),
            (22, Event::GreetingNight),
        ] {
            assert_eq!(for_time(TimeOfDay { hour, minute: 0 }), event, "{hour}");
        }
    }

    #[test]
    fn once_marked_it_stays_marked() {
        let marker = std::env::temp_dir().join(format!("skipper-greet-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        assert!(!greeted(&marker));
        mark_greeted(&marker).unwrap();
        assert!(greeted(&marker));
        std::fs::remove_file(&marker).unwrap();
    }
}
