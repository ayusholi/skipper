//! Small persisted settings: `~/.config/skipper/config.toml`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Robot window's top-left in X root coordinates (physical px). None = default corner.
    pub position: Option<(i32, i32)>,
}

impl Config {
    /// Missing file → defaults. Unreadable/corrupt file → defaults plus a warning;
    /// the next save overwrites it.
    pub fn load_from(path: &Path) -> Config {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Config::default(),
            Err(e) => {
                eprintln!(
                    "skipper: can't read {}: {e}; using defaults",
                    path.display()
                );
                return Config::default();
            }
        };
        toml::from_str(&text).unwrap_or_else(|e| {
            eprintln!("skipper: ignoring broken {}: {e}", path.display());
            Config::default()
        })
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
}
