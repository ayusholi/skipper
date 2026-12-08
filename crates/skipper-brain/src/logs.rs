//! Logging to stdout and to a file that is rotated so it can't grow for ever.

use std::fs::{File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Rotate before the file would pass this.
pub const MAX_BYTES: u64 = 1024 * 1024;

/// `brain.log`, with the one before it kept as `brain.log.1`.
pub struct RotatingFile {
    path: PathBuf,
    file: File,
    size: u64,
    max: u64,
}

impl RotatingFile {
    pub fn open(path: &Path, max: u64) -> io::Result<RotatingFile> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = append_to(path)?;
        let size = file.metadata()?.len();
        Ok(RotatingFile {
            path: path.to_path_buf(),
            file,
            size,
            max,
        })
    }

    fn rotate(&mut self) -> io::Result<()> {
        let mut old = self.path.clone().into_os_string();
        old.push(".1");
        std::fs::rename(&self.path, old)?;
        self.file = append_to(&self.path)?;
        self.size = 0;
        Ok(())
    }
}

fn append_to(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// Send `tracing` output to stdout and, if it can be opened, to `path`.
pub fn init(path: &Path) {
    let (file, problem) = match RotatingFile::open(path, MAX_BYTES) {
        Ok(file) => (Some(file), None),
        Err(e) => (None, Some(e)),
    };
    tracing_subscriber::registry()
        .with(LevelFilter::INFO)
        .with(fmt::layer().with_ansi(io::stdout().is_terminal()))
        .with(file.map(|f| fmt::layer().with_ansi(false).with_writer(Mutex::new(f))))
        .init();
    if let Some(e) = problem {
        tracing::warn!("no log file at {}: {e}", path.display());
    }
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.size > 0 && self.size + buf.len() as u64 > self.max {
            // If it can't be rotated, a long file beats a lost line.
            let _ = self.rotate();
        }
        self.file.write_all(buf)?;
        self.size += buf.len() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    #[test]
    fn rolls_over_and_keeps_one_old_file() {
        let path = test_dir("logs-roll").join("nested/brain.log");
        let mut log = RotatingFile::open(&path, 10).unwrap();
        for line in ["aaaa\n", "bbbb\n", "cccc\n", "dddd\n", "eeee\n"] {
            log.write_all(line.as_bytes()).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "eeee\n");
        let old = path.with_file_name("brain.log.1");
        assert_eq!(std::fs::read_to_string(old).unwrap(), "cccc\ndddd\n");
    }

    #[test]
    fn size_is_remembered_across_restarts() {
        let path = test_dir("logs-restart").join("brain.log");
        std::fs::write(&path, "123456789\n").unwrap();
        RotatingFile::open(&path, 10)
            .unwrap()
            .write_all(b"x\n")
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "x\n");
    }

    #[test]
    fn one_huge_line_is_still_written() {
        let path = test_dir("logs-huge").join("brain.log");
        let mut log = RotatingFile::open(&path, 4).unwrap();
        log.write_all(b"longer than four\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "longer than four\n"
        );
    }
}
