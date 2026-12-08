//! Plain-text log file with one rotated predecessor.

use std::fmt::Arguments;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Rotate once the file would grow past this.
const MAX_BYTES: u64 = 1024 * 1024;

static FILE: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());

/// `log!("...")`: one line to stderr and, after `init`, to the log file.
macro_rules! log {
    ($($arg:tt)*) => {
        $crate::logging::write(format_args!($($arg)*))
    };
}

/// Start logging to `path`. Panics get logged there too.
pub fn init(path: PathBuf) {
    if FILE.set(path).is_err() {
        return;
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        to_file(&format!("{info}"));
        default_hook(info);
    }));
}

pub fn write(message: Arguments) {
    let message = message.to_string();
    // Not eprintln!: it panics if stderr has gone away.
    let _ = writeln!(std::io::stderr(), "skipper: {message}");
    to_file(&message);
}

fn to_file(message: &str) {
    let Some(path) = FILE.get() else {
        return;
    };
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let line = format!("{} [{}] {message}", timestamp(now), std::process::id());
    // A log that can't be written must never stop the robot.
    let _ = append(path, &line, MAX_BYTES);
}

/// Append one line, first moving a full file to `<name>.log.1`.
fn append(path: &Path, line: &str, max_bytes: u64) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    if size > 0 && size + line.len() as u64 + 1 > max_bytes {
        std::fs::rename(path, path.with_extension("log.1"))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(format!("{line}\n").as_bytes())
}

/// `YYYY-MM-DDTHH:MM:SSZ` for seconds since the Unix epoch.
fn timestamp(secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Days to calendar date (Howard Hinnant's civil_from_days).
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// `~/.local/state/skipper/skipper.log` (respects `$XDG_STATE_HOME`).
pub fn default_path() -> PathBuf {
    directories::ProjectDirs::from("", "", "skipper")
        .and_then(|d| d.state_dir().map(|s| s.join("skipper.log")))
        .unwrap_or_else(|| PathBuf::from("skipper.log"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_log(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("skipper-log-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("nested").join("skipper.log")
    }

    #[test]
    fn lines_are_appended() {
        let path = temp_log("append");
        append(&path, "one", 1000).unwrap();
        append(&path, "two", 1000).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\ntwo\n");
    }

    #[test]
    fn full_log_rotates_and_only_one_old_file_is_kept() {
        let path = temp_log("rotate");
        for line in ["aaaaaaa", "bbbbbbb", "ccccccc"] {
            append(&path, line, 10).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ccccccc\n");
        let old = path.with_extension("log.1");
        assert_eq!(std::fs::read_to_string(old).unwrap(), "bbbbbbb\n");
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            2
        );
    }

    #[test]
    fn timestamps_are_utc_calendar_time() {
        assert_eq!(timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(timestamp(951_827_696), "2000-02-29T12:34:56Z");
        assert_eq!(timestamp(1_798_761_599), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn default_path_is_under_state_dir() {
        assert!(default_path().ends_with("skipper/skipper.log"));
    }
}
