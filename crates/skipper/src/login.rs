//! A name for this desktop login, so the brain can greet once per login.

use std::path::{Path, PathBuf};

/// The id kept at `path`, made up and written there the first time.
pub fn id(path: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(found) if !found.trim().is_empty() => return Ok(found.trim().to_string()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let id = format!("{:016x}", fastrand::u64(..));
    std::fs::write(path, &id)?;
    Ok(id)
}

/// In the runtime directory, which the system empties at logout.
pub fn path() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(Path::new(&dir).join("skipper-session"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_lasts_as_long_as_the_file() {
        let path = std::env::temp_dir().join(format!("skipper-session-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let first = id(&path).unwrap();
        assert!(!first.is_empty());
        assert_eq!(id(&path).unwrap(), first);
        // Logging out empties the runtime directory.
        std::fs::remove_file(&path).unwrap();
        assert_ne!(id(&path).unwrap(), first);
        std::fs::remove_file(&path).unwrap();
    }
}
