//! Only one Skipper at a time, using an abstract Unix socket as the lock. The
//! kernel frees the name when the process dies, so there's no stale file to clean.

use std::io::{Error, ErrorKind, Result};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{SocketAddr, UnixListener};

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
}
