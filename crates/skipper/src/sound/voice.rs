//! Spoken lines. `voice.py` (Piper plus the effects) runs once per line, on this
//! thread, so nothing heavy stays in memory between lines.

use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel};

use super::{Clip, Lines};

/// What `voice.py` writes: s16le mono at this rate.
pub const RATE: u32 = 22_050;
const MODEL: &str = "en_US-lessac-medium.onnx";

/// Start the voice thread. None if there's nowhere it could be installed.
pub fn spawn(clips: SyncSender<Clip>, lines: Arc<Lines>) -> Option<Sender<(u64, String)>> {
    let dir = directories::ProjectDirs::from("", "", "skipper")?
        .data_dir()
        .join("voice");
    let (send, requests) = channel();
    let spawned = std::thread::Builder::new()
        .name("skipper-voice".into())
        .spawn(move || run(&dir, requests, clips, &lines));
    match spawned {
        Ok(_) => Some(send),
        Err(e) => {
            log!("no voice, couldn't start its thread: {e}");
            None
        }
    }
}

fn run(dir: &Path, requests: Receiver<(u64, String)>, clips: SyncSender<Clip>, lines: &Lines) {
    let mut warned = false;
    for (id, line) in requests {
        // Skip lines whose bubble has gone, before and after the slow part.
        if !lines.wanted(id) {
            continue;
        }
        let made = match catch_unwind(AssertUnwindSafe(|| make(dir, &line))) {
            Ok(Ok(samples)) => Some(samples),
            Ok(Err(e)) => {
                if !warned {
                    log!("voice failed, crackling instead: {e}");
                    warned = true;
                }
                None
            }
            Err(_) => {
                log!("voice panicked, carrying on");
                None
            }
        };
        if !lines.wanted(id) {
            continue;
        }
        let sent = made.is_some_and(|s| clips.try_send(Clip::Speech(id, s)).is_ok());
        if !sent {
            (lines.started)(id, None);
        }
    }
}

// shortcut: a voice.py that hangs stalls the voice (not the robot); add a timeout if it ever does.
fn make(dir: &Path, line: &str) -> std::io::Result<Vec<f32>> {
    let path = |name: &str| -> PathBuf { dir.join(name) };
    let mut child = Command::new(path("venv/bin/python"))
        .arg("-I")
        .arg(path("voice.py"))
        .arg(path(MODEL))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // A bubble line is far smaller than the pipe, so this can't block. If it fails,
    // the exit status below says why, and the child still gets reaped.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(line.as_bytes());
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(std::io::Error::other(format!(
            "voice.py {}: {}",
            out.status,
            why.lines().last().unwrap_or("")
        )));
    }
    Ok(samples(&out.stdout))
}

fn samples(raw: &[u8]) -> Vec<f32> {
    raw.as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b) as f32 / 32768.0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_audio_becomes_samples() {
        let raw = [0x00, 0x80, 0x00, 0x00, 0xff, 0x7f, 0x01];
        assert_eq!(samples(&raw), vec![-1.0, 0.0, 32767.0 / 32768.0]);
    }

    #[test]
    fn a_missing_install_is_an_error_not_a_panic() {
        assert!(make(Path::new("/nonexistent/skipper-voice"), "Hi.").is_err());
    }
}
