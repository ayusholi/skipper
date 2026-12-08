//! The brain service. See the library for what it does.

use std::process::ExitCode;
use std::sync::Arc;

use skipper_brain::clock::SystemClock;
use skipper_brain::mind::{Mind, Settings};
use skipper_brain::server::{self, State, Timing};
use skipper_brain::token::{self, Source};
use skipper_brain::{config, db, logs, paths};
use tokio::signal::unix::{SignalKind, signal};
use tracing::{error, info, warn};

fn main() -> ExitCode {
    logs::init(&paths::log());
    std::panic::set_hook(Box::new(|panic| error!("{panic}")));
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let config_path = paths::config();
    let config = config::load_or_create(&config_path)?;
    info!("config: {}", config_path.display());
    let database_path = paths::database();
    // Held open for as long as the brain runs.
    let database = db::open(&database_path)?;
    let schema = db::schema_version(&database)?;
    info!("database: {} (schema {schema})", database_path.display());

    // Before the async runtime: the keyring calls block.
    let env = std::env::var(token::ENV).ok();
    let (token, source) = token::resolve(&token::Keyring, env)?;
    let kept = format!(
        "the keyring (service \"{}\", username \"{}\")",
        token::SERVICE,
        token::USER
    );
    match source {
        Source::Keyring => info!("token: in {kept}"),
        Source::Generated => info!("token: made a new one and saved it in {kept}"),
        Source::Env => info!("token: from the {} environment variable", token::ENV),
    }

    if !config.listen.ip().is_loopback() {
        warn!(
            "listening beyond this machine without TLS: the token and messages travel unencrypted"
        );
    }
    let mut mind = Mind::new(
        database,
        Arc::new(SystemClock),
        Settings::from(&config),
        fastrand::u64(..),
    )?;
    match mind.import_reminders(&paths::old_reminders()) {
        Ok(0) => {}
        Ok(n) => info!("took over {n} reminders from the robot's old file"),
        Err(e) => warn!("couldn't take over the old reminders: {e}"),
    }
    let state = State::new(token, schema, Timing::default(), mind);
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("can't start the runtime: {e}"))?
        .block_on(serve(config.listen, state))
}

async fn serve(address: std::net::SocketAddr, state: Arc<State>) -> Result<(), String> {
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|e| format!("can't listen on {address}: {e}"))?;
    let stop = |kind| signal(kind).map_err(|e| format!("can't watch for signals: {e}"));
    let mut terminate = stop(SignalKind::terminate())?;
    let mut interrupt = stop(SignalKind::interrupt())?;
    info!("listening on http://{address} (/health, /ws)");
    tokio::spawn(server::ticker(state.clone()));
    axum::serve(listener, server::router(state.clone()))
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = interrupt.recv() => {}
            }
        })
        .await
        .map_err(|e| format!("server failed: {e}"))?;
    state.save();
    info!("stopped");
    Ok(())
}
