//! New mail, as far as the brain cares: who from and about what. Only Gmail's
//! metadata is ever asked for, and none of it is logged.

pub mod auth;
mod check;
pub mod headers;
pub mod http;
pub mod watch;

pub use check::check;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The place we were reading from is too old for Gmail to remember.
    CursorExpired,
    /// Only signing in again will help.
    SignInExpired,
    /// Try again later.
    Other(String),
}

/// A message's metadata. No `Debug`: it must not end up in a log.
#[derive(Clone)]
pub struct Message {
    pub id: String,
    pub labels: Vec<String>,
    pub from: String,
    pub subject: String,
    /// Seconds since 1970.
    pub arrived: i64,
}

/// One page of what has changed.
#[derive(Clone, Default)]
pub struct HistoryPage {
    pub added: Vec<String>,
    /// Relabelled or deleted.
    pub touched: Vec<String>,
    pub next_page: Option<String>,
    /// Where to read from next time.
    pub history_id: String,
}

pub trait Api {
    fn current_history_id(&self) -> Result<String, Error>;
    fn history(&self, start: &str, page: Option<&str>) -> Result<HistoryPage, Error>;
    /// `Ok(None)`: the message no longer exists.
    fn message(&self, id: &str) -> Result<Option<Message>, Error>;
}

/// Mail waiting to be told about, ready to be said.
#[derive(Clone, PartialEq, Eq)]
pub struct Mail {
    pub id: String,
    pub sender: String,
    pub subject: String,
    pub arrived: i64,
}

/// What one look at Gmail found.
pub struct Check {
    pub arrived: Vec<Mail>,
    /// Waiting mail that has since been read or removed.
    pub gone: Vec<String>,
    pub cursor: String,
}
