//! The brain service. See the library for what it does.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use skipper_brain::clock::SystemClock;
use skipper_brain::config::GmailConfig;
use skipper_brain::gmail::auth;
use skipper_brain::gmail::http::Http;
use skipper_brain::gmail::watch;
use skipper_brain::jobs::run::{self as run_jobs, Runner};
use skipper_brain::llm::{self, Model};
use skipper_brain::mind::{Mind, Settings};
use skipper_brain::server::{self, State, Timing};
use skipper_brain::token::{self, SecretStore, Source};
use skipper_brain::{config, db, logs, mail, paths};
use tokio::signal::unix::{SignalKind, signal};
use tracing::{error, info, warn};

const USAGE: &str = "usage: skipper-brain
       skipper-brain gmail connect [client file]   (no file: sign in again)
       skipper-brain gmail disconnect";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        return match command(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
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

/// A one-off job from the terminal, not the service.
fn command(args: &[String]) -> Result<(), String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["gmail", "connect"] => gmail_connect(None),
        ["gmail", "connect", file] => gmail_connect(Some(file.as_ref())),
        ["gmail", "disconnect"] => gmail_disconnect(),
        _ => Err(USAGE.into()),
    }
}

fn gmail_connect(client_file: Option<&std::path::Path>) -> Result<(), String> {
    let (client_id, client_secret) = auth::client_for(client_file, &auth::Keyring)?;
    let credentials = auth::connect(client_id, client_secret)?;
    let json = serde_json::to_string(&credentials).map_err(|e| e.to_string())?;
    auth::Keyring
        .set(&json)
        .map_err(|e| format!("can't save the sign-in in the keyring: {e}"))?;
    forget_mailbox()?;
    println!("Connected, and saved in the keyring.");
    if let Some(file) = client_file {
        println!("You can delete {}.", file.display());
    }
    println!(
        "Now set enabled = true under [gmail] in {}",
        paths::config().display()
    );
    println!("and run: systemctl --user restart skipper-brain");
    Ok(())
}

fn gmail_disconnect() -> Result<(), String> {
    if let Some(credentials) = auth::load(&auth::Keyring, |_| None)?
        && let Err(e) = auth::revoke(&credentials)
    {
        println!("Couldn't revoke it with Google ({e}). Remove it at myaccount.google.com.");
    }
    auth::Keyring.delete()?;
    forget_mailbox()?;
    println!("Disconnected. Run: systemctl --user restart skipper-brain");
    Ok(())
}

/// Waiting mail and the reading position belong to one sign-in.
fn forget_mailbox() -> Result<(), String> {
    let database = db::open(&paths::database())?;
    mail::clear(&database).map_err(|e| format!("database: {e}"))
}

/// The watcher, if Gmail is switched on and connected. Trouble here is logged,
/// never fatal.
fn gmail_api(settings: GmailConfig) -> Option<Arc<Http>> {
    if !settings.enabled {
        return None;
    }
    match auth::load(&auth::Keyring, |name| std::env::var(name).ok()) {
        Ok(Some(credentials)) => Some(Arc::new(Http::new(credentials))),
        Ok(None) => {
            warn!("gmail is on but not connected: run skipper-brain gmail connect <client file>");
            None
        }
        Err(e) => {
            warn!("gmail: {e}");
            None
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
    mind.set_repos(paths::expand(&config.jobs.folder));
    let state = State::new(token, schema, Timing::default(), mind);
    // Before the runtime too, for the keyring.
    let gmail = gmail_api(config.gmail);
    let every = Duration::from_secs(u64::from(config.gmail.check_seconds.max(15)));
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("can't start the runtime: {e}"))?
        .block_on(async move {
            if let Some(api) = gmail {
                info!("gmail: checking every {} s", every.as_secs());
                tokio::spawn(watch::watch(state.clone(), api, every));
            }
            if config.llm.enabled {
                let (name, limit) = (config.llm.model, config.llm.calls_per_day);
                info!("model: {name}, at most {limit} calls a day");
                let program = "claude".into();
                tokio::spawn(llm::worker(state.clone(), Model { program, name }));
            }
            if config.jobs.enabled {
                let runner = Runner::new("claude".into(), &config.jobs);
                info!(
                    "jobs: on, with {}, {} at once",
                    config.jobs.model, config.jobs.at_once
                );
                run_jobs::start(&state, runner, config.jobs.at_once);
            }
            serve(config.listen, state).await
        })
}

async fn serve(address: std::net::SocketAddr, state: Arc<State>) -> Result<(), String> {
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|e| format!("can't listen on {address}: {e}"))?;
    let stop = |kind| signal(kind).map_err(|e| format!("can't watch for signals: {e}"));
    let mut terminate = stop(SignalKind::terminate())?;
    let mut interrupt = stop(SignalKind::interrupt())?;
    info!("listening on http://{address} (/health, /ws, /panel)");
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
