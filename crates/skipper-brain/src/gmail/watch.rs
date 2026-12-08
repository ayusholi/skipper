//! Looking at Gmail now and then, for as long as it works.

use std::sync::Arc;
use std::time::Duration;

use tracing::{info, warn};

use super::{Api, Error, check};
use crate::server::State;

/// The longest wait after repeated trouble. Short, because the usual trouble is a
/// laptop without a network, and mail should be noticed soon after it returns.
const SLOWEST: Duration = Duration::from_secs(2 * 60);

/// Runs until only signing in again would help. A failure or a panic costs one look.
pub async fn watch(state: Arc<State>, api: Arc<dyn Api + Send + Sync>, every: Duration) {
    let mut failures = 0;
    loop {
        // Read first and let go: the network must not hold up the mind.
        let (cursor, waiting) = state.mail_state();
        let gmail = api.clone();
        let looked =
            tokio::task::spawn_blocking(move || check(gmail.as_ref(), cursor.as_deref(), &waiting));
        match looked.await {
            Ok(Ok(found)) => {
                if failures > 0 {
                    info!("gmail: working again");
                }
                failures = 0;
                state.mail_checked(found);
            }
            Ok(Err(Error::SignInExpired)) => {
                warn!("gmail: sign-in expired; run skipper-brain gmail connect, then restart me");
                state.mail_signin_expired();
                return;
            }
            Ok(Err(e)) => {
                failures += 1;
                // Once per spell of trouble, not once a minute all night.
                if failures == 1 {
                    warn!("gmail: {e:?}; will keep trying");
                }
            }
            Err(_) => {
                failures += 1;
                warn!("gmail: the check failed; will keep trying");
            }
        }
        tokio::time::sleep(delay(every, failures)).await;
    }
}

/// Doubled for each failure in a row.
fn delay(every: Duration, failures: u32) -> Duration {
    let doubled = every.saturating_mul(1 << failures.min(16));
    doubled.min(SLOWEST.max(every))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::super::{Error, HistoryPage, Message};
    use super::*;
    use crate::clock::SystemClock;
    use crate::mind::{Mind, Settings};
    use crate::server::Timing;
    use crate::token::Token;

    #[test]
    fn failures_back_off_but_catch_up_soon() {
        let minute = Duration::from_secs(60);
        assert_eq!(delay(minute, 0), minute);
        assert_eq!(delay(minute, 1), minute * 2);
        // Back online, new mail must not wait long to be noticed.
        assert_eq!(delay(minute, 2), minute * 2);
        assert_eq!(delay(minute, 40), minute * 2);
        assert_eq!(delay(minute * 60, 3), minute * 60);
    }

    /// Panics, then fails, then works, then wants a new sign-in.
    #[derive(Default)]
    struct Moody(AtomicU32);

    impl Api for Moody {
        fn current_history_id(&self) -> Result<String, Error> {
            match self.0.fetch_add(1, Ordering::SeqCst) {
                0 => panic!("a bad day"),
                1 => Err(Error::Other("offline".into())),
                _ => Ok("7".into()),
            }
        }

        fn history(&self, _: &str, _: Option<&str>) -> Result<HistoryPage, Error> {
            Err(Error::SignInExpired)
        }

        fn message(&self, _: &str) -> Result<Option<Message>, Error> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn trouble_is_survived_and_a_dead_sign_in_ends_it() {
        let db = crate::db::open_in_memory().unwrap();
        let mind = Mind::new(db, Arc::new(SystemClock), Settings::default(), 1).unwrap();
        let state = State::new(Token::new("t"), 3, Timing::default(), mind);
        let api = Arc::new(Moody::default());
        let watching = watch(state.clone(), api.clone(), Duration::from_millis(1));
        tokio::time::timeout(Duration::from_secs(5), watching)
            .await
            .expect("it should stop at the dead sign-in");
        assert_eq!(api.0.load(Ordering::SeqCst), 3);
        assert_eq!(state.mail_state().0.as_deref(), Some("7"));
    }
}
