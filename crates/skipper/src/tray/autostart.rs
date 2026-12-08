//! "Start on login": `~/.config/autostart/skipper.desktop`.

use std::io;
use std::path::{Path, PathBuf};

pub fn entry_path() -> Option<PathBuf> {
    Some(
        directories::BaseDirs::new()?
            .config_dir()
            .join("autostart/skipper.desktop"),
    )
}

/// Where `install.sh` puts the program.
pub fn installed_binary() -> Option<PathBuf> {
    Some(
        directories::BaseDirs::new()?
            .home_dir()
            .join(".local/bin/skipper"),
    )
}

/// Is there an entry that the desktop will act on?
pub fn enabled(entry: &Path) -> bool {
    std::fs::read_to_string(entry).is_ok_and(|text| {
        !text
            .lines()
            .any(|l| matches!(l.trim(), "Hidden=true" | "X-GNOME-Autostart-enabled=false"))
    })
}

/// Write or remove the entry. Writing refuses if `binary` isn't there.
pub fn set(entry: &Path, binary: &Path, on: bool) -> io::Result<()> {
    if !on {
        return match std::fs::remove_file(entry) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if !binary.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} is not installed", binary.display()),
        ));
    }
    if let Some(dir) = entry.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Skipper\nComment=A small desktop robot\n\
         Exec={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exec_value(binary)
    );
    std::fs::write(entry, text)
}

/// The `Exec=` value for `binary`.
fn exec_value(binary: &Path) -> String {
    let mut out = String::from("\"");
    for c in binary.to_string_lossy().chars() {
        match c {
            // Escaped for the quoted argument, then again for the file's strings.
            '"' | '`' | '$' => out.extend(['\\', '\\', c]),
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("skipper-auto-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let binary = root.join("bin dir/skipper");
        std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
        std::fs::write(&binary, "").unwrap();
        (root.join("config/autostart/skipper.desktop"), binary)
    }

    #[test]
    fn switching_on_and_off_writes_and_removes_the_entry() {
        let (entry, binary) = dirs("toggle");
        assert!(!enabled(&entry));
        set(&entry, &binary, true).unwrap();
        assert!(enabled(&entry));
        let text = std::fs::read_to_string(&entry).unwrap();
        assert!(text.starts_with("[Desktop Entry]\n"), "{text}");
        assert!(text.contains("\nType=Application\n"), "{text}");
        assert!(
            text.contains(&format!("\nExec=\"{}\"\n", binary.display())),
            "{text}"
        );
        set(&entry, &binary, false).unwrap();
        assert!(!entry.exists());
        set(&entry, &binary, false).unwrap(); // already off is fine
    }

    #[test]
    fn nothing_is_written_for_a_binary_that_is_not_installed() {
        let (entry, binary) = dirs("missing");
        std::fs::remove_file(&binary).unwrap();
        let err = set(&entry, &binary, true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(!entry.exists());
    }

    #[test]
    fn an_entry_disabled_by_another_tool_counts_as_off() {
        let (entry, _) = dirs("hidden");
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        for line in ["Hidden=true", "X-GNOME-Autostart-enabled=false"] {
            std::fs::write(&entry, format!("[Desktop Entry]\n{line}\n")).unwrap();
            assert!(!enabled(&entry), "{line}");
        }
    }

    #[test]
    fn awkward_characters_in_the_path_are_escaped() {
        assert_eq!(
            exec_value(Path::new("/h/a b/skipper")),
            "\"/h/a b/skipper\""
        );
        assert_eq!(exec_value(Path::new("/h/$x%/s")), "\"/h/\\\\$x%%/s\"");
    }
}
