//! The control panel: a page served to this machine's browser. `panel`, typed to him,
//! opens it with a code that works once; from then on a cookie lets it in.

use std::sync::Arc;

use axum::extract::{Path, Query, State as Shared};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, COOKIE, HOST, LOCATION, ORIGIN,
    REFERRER_POLICY, SET_COOKIE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router, extract::DefaultBodyLimit};
use serde::Deserialize;
use serde_json::json;
use tracing::{info, warn};

use crate::crew::Member;
use crate::server::State;

const COOKIE_NAME: &str = "skipper_panel";
/// Bigger than anything the page sends.
const MAX_BODY: usize = 8 * 1024;
/// Everything the page needs comes from here, and nothing may frame it.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; \
                      img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; \
                      frame-ancestors 'none'";
const CLOSED: &str = "Skipper's control panel is closed. Type panel to him to open it.";

macro_rules! file {
    ($name:literal) => {
        include_bytes!(concat!("../assets/panel/", $name)).as_slice()
    };
}

fn file(name: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match name {
        "theme.css" => ("text/css", file!("theme.css")),
        "panel.css" => ("text/css", file!("panel.css")),
        "panel.js" => ("text/javascript", file!("panel.js")),
        "skipper.png" => ("image/png", file!("skipper.png")),
        "blue.png" => ("image/png", file!("blue.png")),
        "green.png" => ("image/png", file!("green.png")),
        "red.png" => ("image/png", file!("red.png")),
        "violet.png" => ("image/png", file!("violet.png")),
        "orange.png" => ("image/png", file!("orange.png")),
        "silver.png" => ("image/png", file!("silver.png")),
        "michroma.ttf" => ("font/ttf", file!("michroma.ttf")),
        "jost.ttf" => ("font/ttf", file!("jost.ttf")),
        "doto.ttf" => ("font/ttf", file!("doto.ttf")),
        _ => return None,
    })
}

pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/panel", get(page))
        .route("/panel/state", get(state))
        .route("/panel/memory", get(memory))
        .route("/panel/jobs", get(jobs))
        .route("/panel/crew", get(crew))
        .route("/panel/do", post(act))
        .route("/panel/{file}", get(asset))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

#[derive(Deserialize)]
struct Opening {
    code: Option<String>,
}

async fn page(
    Shared(state): Shared<Arc<State>>,
    Query(opening): Query<Opening>,
    headers: HeaderMap,
) -> Response {
    if let Some(code) = opening.code {
        let Some(session) = state.open_panel(&code) else {
            warn!("refused a panel code");
            // An old link in a window that is already let in still works.
            return if allowed(&state, &headers) {
                (StatusCode::SEE_OTHER, [(LOCATION, "/panel")]).into_response()
            } else {
                closed()
            };
        };
        info!("control panel opened");
        let cookie = format!("{COOKIE_NAME}={session}; Path=/panel; HttpOnly; SameSite=Strict");
        // On to the address without the code, so it isn't kept in the history.
        return (
            StatusCode::SEE_OTHER,
            [(LOCATION, "/panel".to_string()), (SET_COOKIE, cookie)],
        )
            .into_response();
    }
    if !allowed(&state, &headers) {
        return closed();
    }
    served("text/html; charset=utf-8", file!("index.html"))
}

async fn asset(
    Shared(state): Shared<Arc<State>>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !allowed(&state, &headers) {
        return closed();
    }
    match file(&name) {
        Some((kind, bytes)) => served(kind, bytes),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn state(Shared(state): Shared<Arc<State>>, headers: HeaderMap) -> Response {
    if !allowed(&state, &headers) {
        return closed();
    }
    let view = state.panel_view();
    let up = state.uptime().as_secs();
    (
        [(CACHE_CONTROL, "no-store")],
        Json(json!({ "up_seconds": up, "him": view })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    find: String,
}

async fn memory(
    Shared(state): Shared<Arc<State>>,
    Query(search): Query<Search>,
    headers: HeaderMap,
) -> Response {
    if !allowed(&state, &headers) {
        return closed();
    }
    let view = state.memory_view(&search.find);
    ([(CACHE_CONTROL, "no-store")], Json(view)).into_response()
}

#[derive(Deserialize)]
struct Which {
    /// The job to show in full.
    open: Option<i64>,
    /// Only the jobs of this one.
    #[serde(default)]
    of: String,
}

async fn jobs(
    Shared(state): Shared<Arc<State>>,
    Query(which): Query<Which>,
    headers: HeaderMap,
) -> Response {
    if !allowed(&state, &headers) {
        return closed();
    }
    let view = state.jobs_view(which.open, &which.of);
    ([(CACHE_CONTROL, "no-store")], Json(view)).into_response()
}

async fn crew(Shared(state): Shared<Arc<State>>, headers: HeaderMap) -> Response {
    if !allowed(&state, &headers) {
        return closed();
    }
    ([(CACHE_CONTROL, "no-store")], Json(state.crew_view())).into_response()
}

/// What the page can ask for. Anything he understands can be `say`d.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Wish {
    Say(String),
    Done(i64),
    Reopen(i64),
    Remember(String),
    Edit {
        id: i64,
        text: String,
    },
    Forget(i64),
    ForgetDay(String),
    /// Take this out of the crate.
    Uncrate(i64),
    /// Put the change this job has ready into its repository, as a branch.
    KeepJob(i64),
    /// Throw that change away.
    DropJob(i64),
    /// Take a job off the page.
    DeleteJob(i64),
    /// Take this one into the crew, or change them.
    SaveMember(Member),
    LetGo(i64),
}

async fn act(
    Shared(state): Shared<Arc<State>>,
    headers: HeaderMap,
    Json(wish): Json<Wish>,
) -> Response {
    if !allowed(&state, &headers) {
        return closed();
    }
    if !from_the_page(&headers) {
        warn!("refused a panel request from another page");
        return StatusCode::FORBIDDEN.into_response();
    }
    Json(json!({ "reply": state.panel_wish(wish).await })).into_response()
}

fn allowed(state: &State, headers: &HeaderMap) -> bool {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .any(|(name, session)| name == COOKIE_NAME && state.panel_open(session))
}

/// Cookies are shared between ports, so another local page could send ours along.
fn from_the_page(headers: &HeaderMap) -> bool {
    let text = |name| headers.get(name).and_then(|v| v.to_str().ok());
    match (text(ORIGIN), text(HOST)) {
        (Some(origin), Some(host)) => origin
            .strip_prefix("http://")
            .or_else(|| origin.strip_prefix("https://"))
            .is_some_and(|from| from == host),
        _ => false,
    }
}

fn closed() -> Response {
    (StatusCode::UNAUTHORIZED, CLOSED).into_response()
}

fn served(kind: &'static str, bytes: &'static [u8]) -> Response {
    (
        [
            (CONTENT_TYPE, kind),
            (CONTENT_SECURITY_POLICY, POLICY),
            (X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (REFERRER_POLICY, "no-referrer"),
            // A new build may bring a new page.
            (CACHE_CONTROL, "no-cache"),
        ],
        bytes,
    )
        .into_response()
}
