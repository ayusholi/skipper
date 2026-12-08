//! The brain's token, found the way the brain finds it: the keyring, then
//! `SKIPPER_TOKEN`. The body never makes one up, and never logs it.

use skipper_protocol::{TOKEN_ENV, TOKEN_SERVICE, TOKEN_USER};

/// Blocks while it talks to the keyring, so not for the UI thread.
pub fn read() -> Result<String, String> {
    choose(from_keyring(), std::env::var(TOKEN_ENV).ok())
}

fn choose(keyring: Result<String, String>, env: Option<String>) -> Result<String, String> {
    let usable = |s: String| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    let (kept, why) = match keyring {
        Ok(secret) => (usable(secret), "it is empty".to_string()),
        Err(e) => (None, e),
    };
    kept.or_else(|| env.and_then(usable))
        .ok_or_else(|| format!("no token: keyring ({why}), and {TOKEN_ENV} is not set"))
}

fn from_keyring() -> Result<String, String> {
    if let Err(e) = keyring::Entry::store_status() {
        return Err(e.to_string());
    }
    keyring::Entry::new(TOKEN_SERVICE, TOKEN_USER)
        .and_then(|e| e.get_password())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::choose;

    #[test]
    fn the_keyring_first_then_the_environment() {
        let env = || Some("from-env".to_string());
        assert_eq!(choose(Ok("kept".into()), env()).unwrap(), "kept");
        assert_eq!(choose(Err("locked".into()), env()).unwrap(), "from-env");
        assert_eq!(choose(Ok("".into()), env()).unwrap(), "from-env");
        assert!(choose(Err("locked".into()), Some(" ".into())).is_err());
        assert!(choose(Err("locked".into()), None).is_err());
    }
}
