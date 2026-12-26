//! `GET /health` and the `/ws` the bodies connect to.

use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use axum::extract::State as Shared;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use skipper_protocol::{BodyEvent, BrainCommand, Envelope, PROTOCOL_VERSION};
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tracing::{info, warn};

use crate::gmail::Check;
use crate::jobs::{self, Assignment, End};
use crate::mind::{CrewView, JobsView, MemoryView, Mind, Out, Request, View};
use crate::panel::{self, Wish};
use crate::registry::{Body, Registry};
use crate::token::{self, Token};

/// How the server treats a quiet connection.
#[derive(Clone, Copy)]
pub struct Timing {
    /// A connection must say hello this soon.
    pub hello: Duration,
    /// How often to ping; one that is silent for three of these is dropped.
    pub ping: Duration,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing {
            hello: Duration::from_secs(10),
            ping: Duration::from_secs(30),
        }
    }
}

/// Bigger than any real message.
const MAX_MESSAGE: usize = 64 * 1024;
const MAX_BODY_ID: usize = 128;
/// A body that won't take a message for this long is gone.
const SEND_WAIT: Duration = Duration::from_secs(10);

/// How often time-driven things (reminders) are looked at.
const TICK: Duration = Duration::from_secs(1);
/// Control panels let in at once; the oldest makes way.
const MAX_PANELS: usize = 8;

pub struct State {
    token: Token,
    schema_version: usize,
    timing: Timing,
    started: Instant,
    registry: Mutex<Registry>,
    mind: Mutex<Mind>,
    /// Where to send each connected body's commands, and which connection that is.
    outboxes: Mutex<HashMap<String, (u64, UnboundedSender<BrainCommand>)>>,
    /// Browsers let in to the control panel, newest last. Forgotten when the brain stops.
    panels: Mutex<VecDeque<String>>,
    /// The mind has something to ask a model.
    asking: Notify,
    /// Something may have changed for whoever does the jobs.
    jobs: Notify,
}

impl State {
    pub fn new(token: Token, schema_version: usize, timing: Timing, mind: Mind) -> Arc<State> {
        Arc::new(State {
            token,
            schema_version,
            timing,
            started: Instant::now(),
            registry: Mutex::default(),
            mind: Mutex::new(mind),
            outboxes: Mutex::default(),
            panels: Mutex::default(),
            asking: Notify::new(),
            jobs: Notify::new(),
        })
    }

    /// Write down whatever is only in memory. For shutting down.
    pub fn save(&self) {
        self.mind().save();
    }

    fn mind(&self) -> MutexGuard<'_, Mind> {
        self.mind.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn outboxes(&self) -> MutexGuard<'_, HashMap<String, (u64, UnboundedSender<BrainCommand>)>> {
        self.outboxes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Where Gmail has been read up to, and which mail is still waiting.
    pub fn mail_state(&self) -> (Option<String>, HashSet<String>) {
        self.mind().mail_state()
    }

    pub fn mail_checked(&self, check: Check) {
        self.think(|mind| mind.mail_checked(check));
    }

    pub fn mail_signin_expired(&self) {
        self.think(Mind::mail_signin_expired);
    }

    /// Let the mind do something, and send what comes of it. The mind stays
    /// locked while sending, so commands leave in the order they were decided.
    /// A panic in there costs that one event, not the brain.
    fn think(&self, with: impl FnOnce(&mut Mind) -> Vec<Out>) {
        let mut mind = self.mind();
        let Ok(out) = catch_unwind(AssertUnwindSafe(|| with(&mut mind))) else {
            return;
        };
        let outboxes = self.outboxes();
        for Out { to, command } in out {
            if let Some((_, outbox)) = outboxes.get(&to) {
                let _ = outbox.send(command);
            }
        }
        // Whether or not there is anything to ask: the worker looks for itself.
        self.asking.notify_one();
        self.jobs.notify_waiters();
    }

    fn attach(&self, body: &str, connection: u64, outbox: UnboundedSender<BrainCommand>) {
        self.outboxes()
            .insert(body.to_string(), (connection, outbox));
        self.think(|mind| {
            // Anything on an older connection's screen is gone with it.
            mind.disconnected(body);
            mind.connected(body)
        });
    }

    fn detach(&self, connection: u64) {
        let body = {
            let mut outboxes = self.outboxes();
            let body = outboxes
                .iter()
                .find(|(_, (c, _))| *c == connection)
                .map(|(body, _)| body.clone());
            if let Some(body) = &body {
                outboxes.remove(body);
            }
            body
        };
        if let Some(body) = body {
            self.mind().disconnected(&body);
        }
    }

    // ---- the model ------------------------------------------------------------------

    /// Waits until there is something to ask.
    pub async fn next_request(&self) -> Request {
        loop {
            let request = self.mind().next_request();
            if let Some(request) = request {
                return request;
            }
            self.asking.notified().await;
        }
    }

    pub fn answered(&self, id: u64, answer: Result<String, String>) {
        self.think(|mind| mind.answered_by_model(id, answer));
    }

    // ---- jobs -----------------------------------------------------------------------

    /// Waits for the mind to have this, looking again whenever something has happened.
    async fn once<T>(&self, mut had: impl FnMut(&mut Mind) -> Option<T>) -> T {
        loop {
            // Before looking, so that nothing happening meanwhile is missed.
            let happened = self.jobs.notified();
            let has = had(&mut self.mind());
            if let Some(has) = has {
                return has;
            }
            happened.await;
        }
    }

    /// Waits for a job someone can do now.
    pub async fn next_job(&self) -> Assignment {
        let given = self.once(Mind::next_job).await;
        self.think(Mind::job_begun);
        given
    }

    /// Waits until the user has stopped this one.
    pub async fn job_called_off(&self, id: i64) {
        self.once(|mind| (!mind.on_job(id)).then_some(())).await;
    }

    pub fn job_step(&self, id: i64, text: String) {
        self.mind().job_step(id, &text);
    }

    pub fn job_ended(&self, id: i64, end: End) {
        self.think(|mind| mind.job_ended(id, &end));
    }

    /// Put the change a job has ready into its repository.
    async fn bring_in(&self, id: i64) -> Result<(), String> {
        let ready = self.mind().ready_job(id);
        let (repo, bundle) = ready.ok_or("There is nothing waiting there.")?;
        jobs::run::keep(&repo, id, &bundle).await
    }

    // ---- the control panel --------------------------------------------------------

    /// Swap a fresh code for a session, once.
    pub fn open_panel(&self, code: &str) -> Option<String> {
        if !self.mind().redeem_panel_code(code) {
            return None;
        }
        let session = token::random().inspect_err(|e| warn!("{e}")).ok()?;
        let mut panels = self.panels();
        if panels.len() >= MAX_PANELS {
            panels.pop_front();
        }
        panels.push_back(session.clone());
        Some(session)
    }

    pub fn panel_open(&self, session: &str) -> bool {
        self.panels()
            .iter()
            .any(|kept| token::same(kept.as_bytes(), session.as_bytes()))
    }

    pub fn memory_view(&self, find: &str) -> MemoryView {
        self.mind().memory_view(find)
    }

    pub fn jobs_view(&self, open: Option<i64>, of: &str) -> JobsView {
        self.mind().jobs_view(open, of)
    }

    pub fn crew_view(&self) -> CrewView {
        self.mind().crew_view()
    }

    pub fn panel_view(&self) -> View {
        self.mind().view()
    }

    /// Do what the page asked, and return what he had to say about it.
    pub async fn panel_wish(&self, wish: Wish) -> String {
        // Git takes its time, so the mind isn't kept waiting for it.
        let mut brought_in = Ok(());
        if let Wish::KeepJob(id) = wish {
            brought_in = self.bring_in(id).await;
        }
        let mut reply = String::new();
        self.think(|mind| {
            let (said, out) = match wish {
                Wish::Say(text) => mind.panel_said(&text),
                Wish::Perform(activity) => mind.panel_perform(&activity),
                Wish::Done(id) => mind.panel_done(id),
                Wish::Reopen(id) => mind.panel_reopen(id),
                Wish::Remember(text) => mind.panel_remember(&text),
                Wish::Edit { id, text } => mind.panel_edit(id, &text),
                Wish::Forget(id) => mind.panel_forget(id),
                Wish::ForgetDay(day) => mind.panel_forget_day(&day),
                Wish::Uncrate(id) => mind.panel_uncrate(id),
                Wish::KeepJob(id) => mind.panel_keep_job(id, brought_in),
                Wish::DropJob(id) => mind.panel_drop_job(id),
                Wish::DeleteJob(id) => mind.panel_delete_job(id),
                Wish::SaveMember(member) => mind.panel_save_member(member),
                Wish::LetGo(id) => mind.panel_let_go(id),
            };
            reply = said;
            out
        });
        reply
    }

    pub fn uptime(&self) -> Duration {
        self.started.elapsed()
    }

    fn panels(&self) -> MutexGuard<'_, VecDeque<String>> {
        self.panels.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn bodies(&self) -> Vec<Body> {
        self.registry().bodies()
    }

    /// A panic elsewhere must not take the registry down with it.
    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Runs for as long as the server does.
pub async fn ticker(state: Arc<State>) {
    let mut ticks = tokio::time::interval(TICK);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        state.think(Mind::tick);
    }
}

pub fn router(state: Arc<State>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/ws", any(upgrade))
        .merge(panel::routes())
        .with_state(state)
}

/// Open to anyone who can reach the port, so it names nobody.
async fn health(Shared(state): Shared<Arc<State>>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "protocol_version": PROTOCOL_VERSION,
        "schema_version": state.schema_version,
        "bodies": state.bodies().len(),
        "uptime_seconds": state.started.elapsed().as_secs(),
    }))
}

async fn upgrade(
    Shared(state): Shared<Arc<State>>,
    headers: HeaderMap,
    socket: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    // The token is checked before anything else is said about the request.
    let offered = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok());
    if !state.token.accepts(offered) {
        warn!("refused a connection without the right token");
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match socket {
        Ok(socket) => socket
            .max_message_size(MAX_MESSAGE)
            .on_upgrade(move |socket| serve_body(state, socket)),
        Err(rejection) => rejection.into_response(),
    }
}

/// Who a connection turned out to be, once it has said hello.
type Joined = Option<(u64, String)>;

/// One connection, from upgrade to close.
async fn serve_body(state: Arc<State>, mut socket: WebSocket) {
    let mut joined = None;
    let (outbox, mut commands) = unbounded_channel();
    let why = converse(&state, &mut socket, &mut joined, &outbox, &mut commands).await;
    if let Some((connection, _)) = joined {
        state.registry().leave(connection);
        state.detach(connection);
    }
    info!(bodies = state.bodies().len(), "connection ended: {why}");
}

/// Talk until there's a reason to stop, and return it. `joined` is set once the
/// body has said hello.
async fn converse(
    state: &State,
    socket: &mut WebSocket,
    joined: &mut Joined,
    outbox: &UnboundedSender<BrainCommand>,
    commands: &mut UnboundedReceiver<BrainCommand>,
) -> &'static str {
    let Timing { hello, ping } = state.timing;
    let hello_by = tokio::time::Instant::now() + hello;
    let mut heard = tokio::time::Instant::now();
    let mut pings = tokio::time::interval_at(heard + ping, ping);
    loop {
        let message = tokio::select! {
            message = socket.recv() => message,
            // Never None: this task holds a sender.
            Some(command) = commands.recv() => {
                if !say(socket, command).await {
                    return "couldn't send";
                }
                continue;
            }
            _ = tokio::time::sleep_until(hello_by), if joined.is_none() => {
                return "no hello";
            }
            _ = pings.tick() => {
                if heard.elapsed() > ping * 3 {
                    return "stopped answering";
                }
                if !send(socket, Message::Ping(Default::default())).await {
                    return "couldn't send";
                }
                continue;
            }
        };
        heard = tokio::time::Instant::now();
        let text = match message {
            Some(Ok(Message::Text(text))) => text,
            Some(Ok(Message::Close(_))) | None => return "closed by the body",
            Some(Err(_)) => return "connection error",
            Some(Ok(_)) => continue,
        };
        // The version first: another one may not parse as anything we know.
        match serde_json::from_str::<Version>(&text) {
            Ok(v) if v.protocol_version != PROTOCOL_VERSION => {
                warn!(
                    theirs = v.protocol_version,
                    ours = PROTOCOL_VERSION,
                    "version mismatch"
                );
                let close = CloseFrame {
                    code: close_code::PROTOCOL,
                    reason: "protocol version mismatch".into(),
                };
                send(socket, Message::Close(Some(close))).await;
                return "protocol version mismatch";
            }
            _ => {}
        }
        // What was typed is private, so neither the text nor the error is logged.
        let Ok(Envelope { message: event, .. }) =
            serde_json::from_str::<Envelope<BodyEvent>>(&text)
        else {
            warn!(bytes = text.len(), "ignored a message I couldn't read");
            continue;
        };
        match (joined.as_ref(), event) {
            (None, BodyEvent::Hello { body_id, device }) => {
                if body_id.trim().is_empty() || body_id.len() > MAX_BODY_ID {
                    warn!("ignored a hello with an unusable body id");
                    continue;
                }
                let connection = state.registry().join(&body_id, device, SystemTime::now());
                info!(body = %body_id, ?device, bodies = state.bodies().len(), "hello");
                state.attach(&body_id, connection, outbox.clone());
                *joined = Some((connection, body_id));
            }
            (None, _) => warn!("ignored a message sent before hello"),
            (Some(_), BodyEvent::Hello { .. }) => warn!("ignored a second hello"),
            (Some((connection, body)), event) => {
                // That it arrived, never what it said.
                if let BodyEvent::UserText { text, .. } = &event {
                    info!(characters = text.chars().count(), "typed text received");
                }
                state.registry().saw(*connection, &event, SystemTime::now());
                state.think(|mind| mind.event(body, event));
            }
        }
    }
}

#[derive(Deserialize)]
struct Version {
    protocol_version: u32,
}

async fn say(socket: &mut WebSocket, command: BrainCommand) -> bool {
    match serde_json::to_string(&Envelope::new(command)) {
        Ok(text) => send(socket, Message::text(text)).await,
        Err(e) => {
            warn!("couldn't encode a command: {e}");
            true
        }
    }
}

/// False: the connection is no use any more.
async fn send(socket: &mut WebSocket, message: Message) -> bool {
    matches!(
        tokio::time::timeout(SEND_WAIT, socket.send(message)).await,
        Ok(Ok(()))
    )
}
