//! Only one Skipper at a time, using an abstract Unix socket as the lock. The
//! kernel frees the name when the process dies, so there's no stale file to clean.

use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SLEEP: [u8; 6] = *b"sleep\n";

/// Held for as long as this value lives.
pub struct Instance(#[allow(dead_code)] UnixListener);

/// Abstract names are shared by all users, so ours carries the uid.
pub fn name() -> String {
    let uid = std::fs::metadata("/proc/self").map_or(0, |m| m.uid());
    format!("skipper-{uid}")
}

/// `Ok(None)` means someone else already holds `name`.
pub fn claim(name: &str) -> Result<Option<Instance>> {
    let address = SocketAddr::from_abstract_name(name.as_bytes()).map_err(Error::other)?;
    match UnixListener::bind_addr(&address) {
        Ok(listener) => Ok(Some(Instance(listener))),
        Err(e) if e.kind() == ErrorKind::AddrInUse => Ok(None),
        Err(e) => Err(e),
    }
}

/// Where a running Skipper takes requests: the runtime directory is private to the user.
pub fn control_path() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(Path::new(&dir).join("skipper.sock"))
}

/// Call `on_sleep` when `skipper --sleep` asks. Only the holder of the lock may call this.
pub fn listen(path: &Path, on_sleep: impl Fn() + Send + 'static) -> Result<()> {
    // A file left by an earlier run; holding the lock means nobody is using it.
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    std::thread::Builder::new()
        .name("skipper-control".into())
        .spawn(move || {
            // Kept open until the process ends, which is how the asker knows we've gone.
            let mut askers = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut request = [0; SLEEP.len()];
                let timed = stream.set_read_timeout(Some(Duration::from_secs(1)));
                if timed.is_ok() && stream.read_exact(&mut request).is_ok() && request == SLEEP {
                    on_sleep();
                    askers.push(stream);
                }
            }
        })?;
    Ok(())
}

/// Ask the running Skipper to quit and wait until it has gone. False: none was listening.
pub fn request_sleep(path: &Path, wait: Duration) -> Result<bool> {
    let mut stream = match UnixStream::connect(path) {
        Ok(s) => s,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
            return Ok(false);
        }
        Err(e) => return Err(e),
    };
    stream.write_all(&SLEEP)?;
    stream.set_read_timeout(Some(wait))?;
    // Nothing is sent back; the stream closes when the process exits.
    stream.read_to_end(&mut Vec::new())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_claim_is_refused_until_the_first_is_dropped() {
        let name = format!("skipper-test-{}", std::process::id());
        let first = claim(&name).unwrap();
        assert!(first.is_some());
        assert!(claim(&name).unwrap().is_none());
        drop(first);
        assert!(claim(&name).unwrap().is_some());
    }

    fn socket(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("skipper-{name}-{}.sock", std::process::id()))
    }

    #[test]
    fn sleep_reaches_the_running_one() {
        let path = socket("sleep");
        std::fs::write(&path, "left over from a crash").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        listen(&path, move || tx.send(()).unwrap()).unwrap();
        // The listener outlives this call, as the process would, so it times out
        // waiting for the goodbye but has been heard.
        let err = request_sleep(&path, Duration::from_millis(500)).unwrap_err();
        assert!(
            matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
            "{err}"
        );
        assert!(rx.try_recv().is_ok());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn nobody_listening_is_not_an_error() {
        let path = socket("nobody");
        assert!(!request_sleep(&path, Duration::from_millis(100)).unwrap());
        // A socket file with no process behind it.
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        assert!(!request_sleep(&path, Duration::from_millis(100)).unwrap());
        std::fs::remove_file(&path).unwrap();
    }
}
