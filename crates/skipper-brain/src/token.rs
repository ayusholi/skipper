//! The shared token a body must present. Kept in the keyring; `SKIPPER_TOKEN`
//! stands in where there is none. It is never logged or written to a file.

pub use skipper_protocol::{TOKEN_ENV as ENV, TOKEN_SERVICE as SERVICE, TOKEN_USER as USER};

#[derive(Clone)]
pub struct Token(String);

impl Token {
    pub fn new(text: impl Into<String>) -> Token {
        Token(text.into())
    }

    /// True for `Authorization: Bearer <this token>`.
    pub fn accepts(&self, header: Option<&str>) -> bool {
        let Some(offered) = header.and_then(|h| h.strip_prefix("Bearer ")) else {
            return false;
        };
        !self.0.is_empty() && same(offered.as_bytes(), self.0.as_bytes())
    }
}

/// Compare without stopping at the first difference, so timing gives nothing away.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// 64 hex digits nobody can guess.
pub(crate) fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random numbers: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Somewhere a secret can be kept.
pub trait SecretStore {
    /// `Ok(None)`: the store works and holds nothing.
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, secret: &str) -> Result<(), String>;
}

#[derive(Debug, PartialEq)]
pub enum Source {
    Keyring,
    /// Made just now and put in the keyring.
    Generated,
    Env,
}

/// The keyring's token; failing that `SKIPPER_TOKEN`; failing that a new one.
pub fn resolve(store: &dyn SecretStore, env: Option<String>) -> Result<(Token, Source), String> {
    let env = env.map(|e| e.trim().to_string()).filter(|e| !e.is_empty());
    let kept = store.get();
    if let Ok(Some(secret)) = &kept {
        return Ok((Token::new(secret.clone()), Source::Keyring));
    }
    if let Some(secret) = env {
        return Ok((Token::new(secret), Source::Env));
    }
    // Only a working, empty store gets a new token: a failed read must not
    // overwrite the one that may be in there.
    if let Err(e) = kept {
        return Err(format!("can't use the keyring ({e}) and {ENV} is not set"));
    }
    let secret = random()?;
    store
        .set(&secret)
        .map_err(|e| format!("can't save the new token in the keyring ({e}); set {ENV}"))?;
    Ok((Token::new(secret), Source::Generated))
}

/// The GNOME keyring, or any other Secret Service.
pub struct Keyring;

impl Keyring {
    fn entry() -> Result<keyring::Entry, String> {
        if let Err(e) = keyring::Entry::store_status() {
            return Err(e.to_string());
        }
        keyring::Entry::new(SERVICE, USER).map_err(|e| e.to_string())
    }
}

impl SecretStore for Keyring {
    fn get(&self) -> Result<Option<String>, String> {
        match Self::entry()?.get_password() {
            Ok(secret) => Ok(Some(secret).filter(|s| !s.is_empty())),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn set(&self, secret: &str) -> Result<(), String> {
        Self::entry()?
            .set_password(secret)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// A keyring that is empty, filled or broken.
    struct Fake(RefCell<Result<Option<String>, String>>);

    impl Fake {
        fn holding(secret: Option<&str>) -> Fake {
            Fake(RefCell::new(Ok(secret.map(String::from))))
        }

        fn broken() -> Fake {
            Fake(RefCell::new(Err("no secret service".into())))
        }
    }

    impl SecretStore for Fake {
        fn get(&self) -> Result<Option<String>, String> {
            self.0.borrow().clone()
        }

        fn set(&self, secret: &str) -> Result<(), String> {
            self.0.borrow().clone()?;
            *self.0.borrow_mut() = Ok(Some(secret.into()));
            Ok(())
        }
    }

    fn bearer(secret: &str) -> String {
        format!("Bearer {secret}")
    }

    #[test]
    fn first_run_makes_a_token_and_the_second_reuses_it() {
        let store = Fake::holding(None);
        let (first, source) = resolve(&store, None).unwrap();
        assert_eq!(source, Source::Generated);
        let saved = store.get().unwrap().unwrap();
        assert_eq!(saved.len(), 64);
        assert!(saved.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(first.accepts(Some(&bearer(&saved))));
        let (second, source) = resolve(&store, None).unwrap();
        assert_eq!(source, Source::Keyring);
        assert!(second.accepts(Some(&bearer(&saved))));
    }

    #[test]
    fn two_new_tokens_differ() {
        let (a, b) = (Fake::holding(None), Fake::holding(None));
        resolve(&a, None).unwrap();
        resolve(&b, None).unwrap();
        assert_ne!(a.get(), b.get());
    }

    #[test]
    fn the_keyring_comes_before_the_environment() {
        let (token, source) = resolve(&Fake::holding(Some("kept")), Some("env".into())).unwrap();
        assert_eq!(source, Source::Keyring);
        assert!(token.accepts(Some("Bearer kept")));
    }

    #[test]
    fn the_environment_covers_a_missing_or_empty_keyring() {
        for store in [Fake::broken(), Fake::holding(None)] {
            let (token, source) = resolve(&store, Some(" from-env\n".into())).unwrap();
            assert_eq!(source, Source::Env);
            assert!(token.accepts(Some("Bearer from-env")));
        }
        let empty = Fake::holding(None);
        resolve(&empty, Some("from-env".into())).unwrap();
        assert_eq!(empty.get(), Ok(None), "an env token is not copied");
    }

    #[test]
    fn no_keyring_and_no_environment_is_an_error() {
        assert!(resolve(&Fake::broken(), None).is_err());
        assert!(resolve(&Fake::broken(), Some("  ".into())).is_err());
    }

    #[test]
    fn only_the_exact_bearer_header_is_accepted() {
        let token = Token::new("s3cret");
        assert!(token.accepts(Some("Bearer s3cret")));
        for bad in [
            "s3cret",
            "Bearer ",
            "Bearer s3cre",
            "Bearer s3cret2",
            "Basic s3cret",
        ] {
            assert!(!token.accepts(Some(bad)), "{bad}");
        }
        assert!(!token.accepts(None));
        assert!(!Token::new("").accepts(Some("Bearer ")));
    }
}
