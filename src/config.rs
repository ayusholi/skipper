//! Settings: `~/.config/skipper/config.toml`. Every key is optional.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Quiet on purpose.
const DEFAULT_VOLUME: f32 = 0.15;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 0 = plain and polite, 3 = full commander.
    pub sass_level: u8,
    pub sound_enabled: bool,
    /// 0.0 = silent, 1.0 = as loud as the system volume allows.
    pub sound_volume: f32,
    /// Silence everything except the user's own reminders.
    pub stand_down: bool,
    pub break_after_minutes: u32,
    pub app_idle_minutes: u32,
    pub app_min_memory_mb: u32,
    /// WM_CLASS names of apps never to offer to close.
    pub never_flag: Vec<String>,
    /// Robot window's top-left in X root coordinates (physical px). None = default corner.
    pub position: Option<(i32, i32)>,
    // A TOML table, so it has to stay after the plain values.
    pub quiet_hours: QuietHours,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            sass_level: 2,
            sound_enabled: true,
            sound_volume: DEFAULT_VOLUME,
            stand_down: false,
            break_after_minutes: 50,
            app_idle_minutes: 20,
            app_min_memory_mb: 300,
            never_flag: Vec::new(),
            position: None,
            quiet_hours: QuietHours::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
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

/// A wall-clock time, written `"HH:MM"` in the file.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
}

impl TimeOfDay {
    /// The wall clock in the system's time zone.
    pub fn local_now() -> TimeOfDay {
        let now = jiff::ZonedDateTime::now();
        TimeOfDay {
            hour: now.hour() as u8,
            minute: now.minute() as u8,
        }
    }
}

impl TryFrom<String> for TimeOfDay {
    type Error = String;

    fn try_from(text: String) -> Result<TimeOfDay, String> {
        let number = |s: &str, below: u8| {
            let digits = (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
            digits
                .then(|| s.parse().ok())
                .flatten()
                .filter(|&n| n < below)
        };
        text.split_once(':')
            .and_then(|(h, m)| {
                Some(TimeOfDay {
                    hour: number(h, 24)?,
                    minute: number(m, 60)?,
                })
            })
            .ok_or_else(|| format!("{text:?} is not a time like \"23:00\""))
    }
}

impl fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

impl From<TimeOfDay> for String {
    fn from(t: TimeOfDay) -> String {
        t.to_string()
    }
}

impl Config {
    /// `load_from`, but a missing file is first written out with the defaults.
    pub fn load_or_create(path: &Path) -> Config {
        if matches!(path.try_exists(), Ok(false)) {
            match Config::default().save_to(path) {
                Ok(()) => log!("wrote default config to {}", path.display()),
                Err(e) => log!("couldn't create {}: {e}", path.display()),
            }
        }
        Config::load_from(path)
    }

    /// Missing, unreadable or broken file → defaults. A broken file is left alone.
    pub fn load_from(path: &Path) -> Config {
        Config::read(path).unwrap_or_else(|e| {
            log!("using default settings, can't load {}: {e}", path.display());
            Config::default()
        })
    }

    /// Missing file → defaults; anything else that goes wrong is an error.
    fn read(path: &Path) -> std::io::Result<Config> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => return Err(e),
        };
        let mut config: Config = toml::from_str(&text).map_err(std::io::Error::other)?;
        config.sass_level = config.sass_level.min(3);
        // TOML allows nan and inf, which would reach the speakers.
        config.sound_volume = if config.sound_volume.is_finite() {
            config.sound_volume.clamp(0.0, 1.0)
        } else {
            DEFAULT_VOLUME
        };
        Ok(config)
    }

    /// Atomic save: write a temp file next to it, then rename over.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }
}

/// Change one setting. Re-reads the file first so edits made while Skipper was
/// running survive, and refuses to overwrite a file it can't parse.
fn update(path: &Path, change: impl FnOnce(&mut Config)) -> std::io::Result<()> {
    let mut config = Config::read(path)?;
    change(&mut config);
    config.save_to(path)
}

/// Remember the robot's position.
pub fn save_position(path: &Path, position: (i32, i32)) -> std::io::Result<()> {
    update(path, |c| c.position = Some(position))
}

/// Remember the stand-down switch, as carefully as the position.
pub fn save_stand_down(path: &Path, on: bool) -> std::io::Result<()> {
    update(path, |c| c.stand_down = on)
}

/// Remember the sound switch.
pub fn save_sound_enabled(path: &Path, on: bool) -> std::io::Result<()> {
    update(path, |c| c.sound_enabled = on)
}

/// `~/.config/skipper/config.toml` (respects `$XDG_CONFIG_HOME`).
pub fn default_path() -> PathBuf {
    directories::ProjectDirs::from("", "", "skipper")
        .map(|d| d.config_dir().join("config.toml"))
        .unwrap_or_else(|| PathBuf::from("skipper-config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("skipper-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("nested").join("config.toml")
    }

    #[test]
    fn config_round_trip() {
        let path = temp_file("round-trip");
        let cfg = Config {
            position: Some((10, 20)),
            sass_level: 3,
            sound_enabled: false,
            ..Config::default()
        };
        cfg.save_to(&path).unwrap();
        assert_eq!(Config::load_from(&path), cfg);
    }

    #[test]
    fn load_missing_config_gives_default() {
        assert_eq!(Config::load_from(&temp_file("missing")), Config::default());
    }

    #[test]
    fn load_corrupt_config_gives_default() {
        let path = temp_file("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "position = \"nope").unwrap();
        assert_eq!(Config::load_from(&path), Config::default());
    }

    #[test]
    fn default_path_is_under_config_dir() {
        assert!(default_path().ends_with("skipper/config.toml"));
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn defaults_are_the_agreed_ones() {
        let c = Config::default();
        assert_eq!(c.sass_level, 2);
        assert!(c.sound_enabled);
        assert_eq!(c.sound_volume, 0.15);
        assert_eq!(c.quiet_hours.start.to_string(), "23:00");
        assert_eq!(c.quiet_hours.end.to_string(), "08:00");
        assert_eq!(c.position, None);
        assert_eq!(c.break_after_minutes, 50);
        assert_eq!(c.app_idle_minutes, 20);
        assert_eq!(c.app_min_memory_mb, 300);
        assert!(c.never_flag.is_empty());
    }

    #[test]
    fn every_setting_is_optional() {
        let path = temp_file("partial");
        write(&path, "sass_level = 0\n[quiet_hours]\nstart = \"22:30\"\n");
        let c = Config::load_from(&path);
        assert_eq!(c.sass_level, 0);
        assert_eq!(c.quiet_hours.start.to_string(), "22:30");
        assert_eq!(c.quiet_hours.end.to_string(), "08:00");
        assert_eq!(c.break_after_minutes, 50);
    }

    #[test]
    fn missing_file_is_written_with_defaults() {
        let path = temp_file("create");
        assert_eq!(Config::load_or_create(&path), Config::default());
        let text = std::fs::read_to_string(&path).unwrap();
        for key in [
            "sass_level",
            "sound_enabled",
            "sound_volume",
            "stand_down",
            "break_after_minutes",
            "app_idle_minutes",
            "app_min_memory_mb",
            "never_flag",
            "[quiet_hours]",
        ] {
            assert!(text.contains(key), "{key} missing from:\n{text}");
        }
        assert_eq!(Config::load_from(&path), Config::default());
    }

    #[test]
    fn existing_file_is_not_rewritten_on_load() {
        let path = temp_file("keep");
        write(&path, "# mine\nsass_level = 1\n");
        assert_eq!(Config::load_or_create(&path).sass_level, 1);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# mine\nsass_level = 1\n"
        );
    }

    #[test]
    fn sass_level_is_capped_at_three() {
        let path = temp_file("sass");
        write(&path, "sass_level = 9\n");
        assert_eq!(Config::load_from(&path).sass_level, 3);
    }

    #[test]
    fn volume_is_kept_between_silent_and_full() {
        let path = temp_file("volume");
        for (written, read) in [("7.0", 1.0), ("-1.0", 0.0), ("nan", 0.15), ("0.5", 0.5)] {
            write(&path, &format!("sound_volume = {written}\n"));
            assert_eq!(Config::load_from(&path).sound_volume, read, "{written}");
        }
    }

    #[test]
    fn nonsense_times_are_rejected() {
        for bad in ["24:00", "08:60", "8", "ab:cd", "+8:00"] {
            assert!(TimeOfDay::try_from(bad.to_string()).is_err(), "{bad}");
        }
    }

    #[test]
    fn saving_position_keeps_hand_edited_settings() {
        let path = temp_file("save-position");
        write(&path, "sass_level = 0\n");
        save_position(&path, (5, 6)).unwrap();
        let c = Config::load_from(&path);
        assert_eq!((c.sass_level, c.position), (0, Some((5, 6))));
    }

    #[test]
    fn stand_down_is_off_by_default_and_survives_a_restart() {
        let path = temp_file("stand-down");
        write(&path, "sass_level = 0\n");
        assert!(!Config::load_from(&path).stand_down);
        save_stand_down(&path, true).unwrap();
        let c = Config::load_from(&path);
        assert_eq!((c.stand_down, c.sass_level), (true, 0));
        save_stand_down(&path, false).unwrap();
        assert!(!Config::load_from(&path).stand_down);
    }

    #[test]
    fn the_sound_switch_survives_a_restart() {
        let path = temp_file("sound-switch");
        write(&path, "sass_level = 0\n");
        save_sound_enabled(&path, false).unwrap();
        let c = Config::load_from(&path);
        assert_eq!((c.sound_enabled, c.sass_level), (false, 0));
    }

    #[test]
    fn local_now_is_a_real_time() {
        let now = TimeOfDay::local_now();
        assert!(now.hour < 24 && now.minute < 60);
    }

    #[test]
    fn saving_position_never_overwrites_a_broken_file() {
        let path = temp_file("save-broken");
        write(&path, "sass_level = oops\n");
        assert!(save_position(&path, (5, 6)).is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "sass_level = oops\n"
        );
    }
}
