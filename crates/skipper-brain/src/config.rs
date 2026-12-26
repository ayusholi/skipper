//! `brain.toml`. No secrets go in here.

use std::io::ErrorKind;
use std::net::SocketAddr;
use std::path::Path;

use serde::{Deserialize, Serialize};
use skipper_protocol::TimeOfDay;

const HEADER: &str = "# Skipper's brain. Restart it after a change:
#   systemctl --user restart skipper-brain
# The token is not kept here: it lives in the keyring.

";

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Where to listen.
    pub listen: SocketAddr,
    /// 0 = plain and polite, 3 = full commander. `sass N` typed to him overrides it.
    pub sass_level: u8,
    /// Suggest a break after this long without one; 0 = never.
    pub break_after_minutes: u32,
    /// Offer to close an app left unused this long...
    pub app_idle_minutes: u32,
    /// ...that holds more than this.
    pub app_min_memory_mb: u32,
    /// Ask for the day's plan, once a day.
    pub ask_for_plan: bool,
    /// Keep count of screen time and which apps it goes to.
    pub track_apps: bool,
    /// When to sum up the day.
    pub debrief_at: TimeOfDay,
    // TOML tables, so they have to stay after the plain values.
    pub quiet_hours: QuietHours,
    pub gmail: GmailConfig,
    pub llm: LlmConfig,
    pub jobs: JobsConfig,
}

/// Off until switched on: nothing is asked of Google otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GmailConfig {
    /// Also needs `skipper-brain gmail connect <client file>` once.
    pub enabled: bool,
    pub check_seconds: u32,
}

impl Default for GmailConfig {
    fn default() -> GmailConfig {
        GmailConfig {
            enabled: false,
            check_seconds: 60,
        }
    }
}

/// Off until switched on: he then says his own fixed lines, and nothing is sent anywhere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LlmConfig {
    /// Needs Claude Code installed and signed in.
    pub enabled: bool,
    pub model: String,
    pub calls_per_day: u32,
}

impl Default for LlmConfig {
    fn default() -> LlmConfig {
        LlmConfig {
            enabled: false,
            model: "sonnet".into(),
            calls_per_day: 100,
        }
    }
}

/// Off until switched on. What a job sends is only what it was started for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JobsConfig {
    /// Needs Claude Code installed and signed in.
    pub enabled: bool,
    pub model: String,
    /// A job is stopped when it has cost this much, or taken this long.
    pub dollars_per_job: f64,
    pub minutes_per_job: u32,
    /// All jobs of a day together. Each of the crew has a limit of their own, set on the panel.
    pub dollars_per_day: f64,
    /// Jobs done side by side. Each takes about 165 MB while it runs.
    pub at_once: u32,
    /// He takes repositories from here and nowhere else. `~/` means the home folder.
    pub folder: String,
}

impl Default for JobsConfig {
    fn default() -> JobsConfig {
        JobsConfig {
            enabled: false,
            model: "sonnet".into(),
            dollars_per_job: 1.0,
            minutes_per_job: 15,
            dollars_per_day: 5.0,
            at_once: 3,
            folder: "~/Developer".into(),
        }
    }
}

/// Faces only in here, apart from the user's own reminders.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuietHours {
    pub start: TimeOfDay,
    pub end: TimeOfDay,
}

impl Default for QuietHours {
    fn default() -> QuietHours {
        QuietHours {
            start: TimeOfDay {
                hour: 23,
                minute: 0,
            },
            end: TimeOfDay { hour: 8, minute: 0 },
        }
    }
}

impl QuietHours {
    /// Start is included, end isn't, and they may wrap past midnight.
    pub fn contains(&self, now: TimeOfDay) -> bool {
        let minutes = |t: TimeOfDay| u16::from(t.hour) * 60 + u16::from(t.minute);
        let (start, end, now) = (minutes(self.start), minutes(self.end), minutes(now));
        if start <= end {
            (start..end).contains(&now)
        } else {
            now >= start || now < end
        }
    }
}

impl Default for Config {
    fn default() -> Config {
        Config {
            listen: SocketAddr::from(([127, 0, 0, 1], 47800)),
            sass_level: 2,
            break_after_minutes: 50,
            app_idle_minutes: 20,
            app_min_memory_mb: 300,
            ask_for_plan: true,
            track_apps: true,
            debrief_at: TimeOfDay {
                hour: 21,
                minute: 0,
            },
            quiet_hours: QuietHours::default(),
            gmail: GmailConfig::default(),
            llm: LlmConfig::default(),
            jobs: JobsConfig::default(),
        }
    }
}

/// Read `path`, writing the defaults there first if there is no file. A file that
/// can't be read or understood is an error: guessing an address would be worse.
pub fn load_or_create(path: &Path) -> Result<Config, String> {
    let shown = path.display();
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|e| format!("{shown}: {e}")),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let config = Config::default();
            let text = toml::to_string(&config).map_err(|e| e.to_string())?;
            path.parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(path, format!("{HEADER}{text}")))
                .map_err(|e| format!("can't create {shown}: {e}"))?;
            Ok(config)
        }
        Err(e) => Err(format!("can't read {shown}: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    #[test]
    fn missing_file_is_written_with_the_default_address() {
        let path = test_dir("config-new").join("nested/brain.toml");
        let config = load_or_create(&path).unwrap();
        assert_eq!(config.listen.to_string(), "127.0.0.1:47800");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("listen = \"127.0.0.1:47800\""), "{text}");
    }

    #[test]
    fn gmail_is_off_until_switched_on() {
        let path = test_dir("config-gmail").join("brain.toml");
        let made = load_or_create(&path).unwrap();
        assert!(!made.gmail.enabled);
        assert_eq!(made.gmail.check_seconds, 60);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("[gmail]") && text.contains("enabled = false"),
            "{text}"
        );
        std::fs::write(&path, "sass_level = 1\n").unwrap();
        assert!(!load_or_create(&path).unwrap().gmail.enabled);
        std::fs::write(&path, "[gmail]\nenabled = true\n").unwrap();
        assert!(load_or_create(&path).unwrap().gmail.enabled);
    }

    #[test]
    fn the_model_is_off_until_switched_on() {
        let path = test_dir("config-llm").join("brain.toml");
        assert!(!load_or_create(&path).unwrap().llm.enabled);
        std::fs::write(&path, "sass_level = 1\n").unwrap();
        assert!(!load_or_create(&path).unwrap().llm.enabled);
        std::fs::write(&path, "[llm]\nenabled = true\n").unwrap();
        let llm = load_or_create(&path).unwrap().llm;
        assert_eq!((llm.enabled, llm.calls_per_day), (true, 100));
        assert!(!load_or_create(&path).unwrap().jobs.enabled);
    }

    #[test]
    fn quiet_hours_wrap_past_midnight() {
        let hours = QuietHours::default();
        let at = |hour, minute| hours.contains(TimeOfDay { hour, minute });
        assert!(at(23, 0) && at(2, 0) && at(7, 59));
        assert!(!at(22, 59) && !at(8, 0) && !at(14, 0));
        let none = QuietHours {
            start: hours.end,
            end: hours.end,
        };
        assert!(!none.contains(hours.end));
    }

    #[test]
    fn existing_file_is_used_and_left_alone() {
        let path = test_dir("config-kept").join("brain.toml");
        let text = "# mine\nlisten = \"127.0.0.1:5000\"\n";
        std::fs::write(&path, text).unwrap();
        assert_eq!(load_or_create(&path).unwrap().listen.port(), 5000);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn mistakes_are_reported_not_guessed_around() {
        let path = test_dir("config-bad").join("brain.toml");
        for bad in ["listen = \"nowhere\"", "lissen = \"127.0.0.1:1\"", "="] {
            std::fs::write(&path, bad).unwrap();
            assert!(load_or_create(&path).is_err(), "{bad}");
        }
    }
}
