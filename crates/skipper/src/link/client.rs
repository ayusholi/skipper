//! The link's own thread: connect, talk, wait, try again.

use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use skipper_protocol::{BodyEvent, BrainCommand, DeviceKind, Envelope, PROTOCOL_VERSION};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::AUTHORIZATION;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use super::{Backoff, LinkEvent, Outbox, Timing};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A connection that lasted this long was a good one: start the delays over.
const SETTLED: Duration = Duration::from_secs(5);

/// The app has gone, so there's nothing left to do.
struct Finished;

pub(super) struct Worker<'a> {
    pub(super) url: String,
    pub(super) body_id: String,
    pub(super) timing: Timing,
    pub(super) incoming: UnboundedReceiver<BodyEvent>,
    pub(super) outbox: Outbox,
    pub(super) on_event: &'a dyn Fn(LinkEvent) -> bool,
}

impl Worker<'_> {
    pub(super) fn run(mut self, token: &dyn Fn() -> Result<String, String>) {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => return log!("no link to the brain: {e}"),
        };
        let mut backoff = Backoff::new(self.timing.first_retry, self.timing.longest_retry);
        // So a long outage is logged once, not every minute.
        let mut reported = String::new();
        loop {
            // Outside the runtime: the keyring call blocks.
            let secret = token();
            let started = Instant::now();
            let problem = match secret {
                Ok(secret) => match runtime.block_on(self.session(&secret)) {
                    Ok(why) => why,
                    Err(Finished) => return,
                },
                Err(e) => e,
            };
            if started.elapsed() >= SETTLED {
                backoff.reset();
                reported.clear();
            }
            if problem != reported {
                log!("brain: {problem}; will keep trying");
                reported = problem;
            }
            let delay = backoff.delay(fastrand::f64());
            if runtime.block_on(self.wait(delay)).is_err() {
                return;
            }
        }
    }

    /// One connection, from opening to losing it. Returns why it ended.
    async fn session(&mut self, secret: &str) -> Result<String, Finished> {
        let mut socket = match tokio::time::timeout(self.timing.connect, self.open(secret)).await {
            Ok(Ok(socket)) => socket,
            Ok(Err(e)) => return Ok(format!("can't connect: {e}")),
            Err(_) => return Ok("can't connect: timed out".into()),
        };
        let hello = BodyEvent::Hello {
            body_id: self.body_id.clone(),
            device: DeviceKind::Laptop,
        };
        if !send(&mut socket, hello).await {
            return Ok("connection lost".into());
        }
        log!("connected to the brain");
        self.tell(LinkEvent::Online)?;
        let why = self.converse(&mut socket).await?;
        self.tell(LinkEvent::Offline)?;
        Ok(why)
    }

    async fn open(&self, secret: &str) -> Result<Socket, String> {
        let mut request = self
            .url
            .as_str()
            .into_client_request()
            .map_err(|e| e.to_string())?;
        let mut bearer = HeaderValue::from_str(&format!("Bearer {secret}"))
            .map_err(|_| "the token has characters a header can't carry".to_string())?;
        bearer.set_sensitive(true);
        request.headers_mut().insert(AUTHORIZATION, bearer);
        let (socket, _) = connect_async(request).await.map_err(|e| e.to_string())?;
        Ok(socket)
    }

    async fn converse(&mut self, socket: &mut Socket) -> Result<String, Finished> {
        let mut heard = tokio::time::Instant::now();
        loop {
            // A line leaves the queue only once it has been sent.
            while let Some((text, typed)) = self.outbox.0.front() {
                let event = BodyEvent::UserText {
                    text: text.clone(),
                    age_seconds: typed.elapsed().as_secs(),
                };
                if !send(socket, event).await {
                    return Ok("connection lost".into());
                }
                self.outbox.0.pop_front();
            }
            tokio::select! {
                frame = socket.next() => {
                    heard = tokio::time::Instant::now();
                    match frame {
                        Some(Ok(Message::Text(text))) => {
                            match serde_json::from_str::<Envelope<BrainCommand>>(&text) {
                                Ok(e) if e.protocol_version == PROTOCOL_VERSION => {
                                    self.tell(LinkEvent::Command(e.message))?;
                                }
                                Ok(e) => return Ok(format!(
                                    "it speaks protocol {}, I speak {PROTOCOL_VERSION}",
                                    e.protocol_version
                                )),
                                Err(_) => log!("ignored a message from the brain I couldn't read"),
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            return Ok("it closed the connection".into());
                        }
                        Some(Err(e)) => return Ok(format!("connection lost: {e}")),
                        // Pings are answered by the library as it reads.
                        Some(Ok(_)) => {}
                    }
                }
                event = self.incoming.recv() => match event {
                    None => return Err(Finished),
                    Some(BodyEvent::UserText { text, .. }) => self.queue(text)?,
                    Some(event) => {
                        if !send(socket, event).await {
                            return Ok("connection lost".into());
                        }
                    }
                },
                _ = tokio::time::sleep_until(heard + self.timing.silence) => {
                    return Ok("it went quiet".into());
                }
            }
        }
    }

    /// Sit out a delay, still taking what's typed.
    async fn wait(&mut self, delay: Duration) -> Result<(), Finished> {
        let until = tokio::time::Instant::now() + delay;
        loop {
            tokio::select! {
                _ = tokio::time::sleep_until(until) => return Ok(()),
                event = self.incoming.recv() => match event {
                    None => return Err(Finished),
                    Some(BodyEvent::UserText { text, .. }) => self.queue(text)?,
                    // Stale by the time anyone could hear it.
                    Some(_) => {}
                },
            }
        }
    }

    fn queue(&mut self, text: String) -> Result<(), Finished> {
        if self.outbox.push(text) {
            self.tell(LinkEvent::QueueFull)?;
        }
        Ok(())
    }

    fn tell(&self, event: LinkEvent) -> Result<(), Finished> {
        if (self.on_event)(event) {
            Ok(())
        } else {
            Err(Finished)
        }
    }
}

/// False: the connection is no use any more.
async fn send(socket: &mut Socket, event: BodyEvent) -> bool {
    let Ok(text) = serde_json::to_string(&Envelope::new(event)) else {
        return true;
    };
    let sent =
        tokio::time::timeout(Duration::from_secs(10), socket.send(Message::text(text))).await;
    matches!(sent, Ok(Ok(())))
}
