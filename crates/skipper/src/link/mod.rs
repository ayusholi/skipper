//! The connection to the brain, on its own thread so the window never waits on it.
//!
//! Typed text is kept while the brain is away and sent when it's back. Everything
//! else is only meaningful right now, so it is dropped if there's nobody to tell.

mod client;
pub mod policy;
pub mod token;

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use skipper_protocol::{BodyEvent, BrainCommand};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

/// Typed lines kept while the brain is away.
const QUEUE: usize = 20;

#[derive(Debug)]
pub enum LinkEvent {
    Online,
    Offline,
    Command(BrainCommand),
    /// The queue was full, so the oldest typed line was dropped.
    QueueFull,
}

#[derive(Clone, Copy)]
pub struct Timing {
    /// Wait before the first retry; it doubles from there.
    pub first_retry: Duration,
    pub longest_retry: Duration,
    /// Give up on a connection that hasn't opened in this long.
    pub connect: Duration,
    /// The brain pings every 30 s; this much silence means it's gone.
    pub silence: Duration,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing {
            first_retry: Duration::from_secs(1),
            longest_retry: Duration::from_secs(60),
            connect: Duration::from_secs(10),
            silence: Duration::from_secs(100),
        }
    }
}

/// The delays between attempts: doubling, capped, and spread by up to a fifth
/// either way so several bodies don't all knock at once.
struct Backoff {
    first: Duration,
    longest: Duration,
    next: Duration,
}

impl Backoff {
    fn new(first: Duration, longest: Duration) -> Backoff {
        Backoff {
            first,
            longest,
            next: first,
        }
    }

    /// `chance` is 0..1.
    fn delay(&mut self, chance: f64) -> Duration {
        let base = self.next;
        self.next = (base * 2).min(self.longest);
        base.mul_f64(0.8 + 0.4 * chance.clamp(0.0, 1.0))
            .min(self.longest)
    }

    fn reset(&mut self) {
        self.next = self.first;
    }
}

/// Each line with when it was typed.
#[derive(Default)]
struct Outbox(VecDeque<(String, Instant)>);

impl Outbox {
    /// True if the oldest line had to go to make room.
    fn push(&mut self, text: String) -> bool {
        let full = self.0.len() >= QUEUE;
        if full {
            self.0.pop_front();
        }
        self.0.push_back((text, Instant::now()));
        full
    }
}

#[derive(Clone)]
pub struct Link {
    outgoing: UnboundedSender<BodyEvent>,
}

impl Link {
    /// Connect to `url` and stay connected. `token` is asked before each attempt.
    /// `on_event` returning false ends the thread.
    pub fn start(
        url: String,
        body_id: String,
        token: impl Fn() -> Result<String, String> + Send + 'static,
        timing: Timing,
        on_event: impl Fn(LinkEvent) -> bool + Send + 'static,
    ) -> Option<Link> {
        let (outgoing, incoming) = unbounded_channel();
        let spawned = std::thread::Builder::new()
            .name("skipper-link".into())
            .spawn(move || {
                let worker = client::Worker {
                    url,
                    body_id,
                    timing,
                    incoming,
                    outbox: Outbox::default(),
                    on_event: &on_event,
                };
                // A fault in here must not leave him thinking he's connected.
                if catch_unwind(AssertUnwindSafe(|| worker.run(&token))).is_err() {
                    log!("the link to the brain crashed; it stays off until restart");
                    on_event(LinkEvent::Offline);
                }
            });
        match spawned {
            Ok(_) => Some(Link { outgoing }),
            Err(e) => {
                log!("no link to the brain, couldn't start its thread: {e}");
                None
            }
        }
    }

    /// Never blocks.
    pub fn send(&self, event: BodyEvent) {
        let _ = self.outgoing.send(event);
    }
}

#[cfg(test)]
mod tests;
