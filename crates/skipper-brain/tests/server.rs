//! A real server on a free port, talked to over real sockets.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use skipper_brain::clock::SystemClock;
use skipper_brain::db;
use skipper_brain::mind::{Mind, Settings};
use skipper_brain::server::{self, State, Timing};
use skipper_brain::token::Token;
use skipper_protocol::{BodyEvent, BrainCommand, DeviceKind, Envelope, PROTOCOL_VERSION};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{Error, Message, client::IntoClientRequest};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn start_with(timing: Timing) -> (SocketAddr, Arc<State>) {
    start_as(timing, Settings::default()).await
}

async fn start_as(timing: Timing, settings: Settings) -> (SocketAddr, Arc<State>) {
    let mind = Mind::new(
        db::open_in_memory().unwrap(),
        Arc::new(SystemClock),
        settings,
        1,
    )
    .unwrap();
    let state = State::new(Token::new("s3cret"), 1, timing, mind);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = server::router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, state)
}

async fn start() -> (SocketAddr, Arc<State>) {
    start_with(Timing::default()).await
}

async fn connect(address: SocketAddr, authorization: Option<&str>) -> Result<Socket, Error> {
    let mut request = format!("ws://{address}/ws").into_client_request()?;
    if let Some(value) = authorization {
        request
            .headers_mut()
            .insert("Authorization", value.parse().unwrap());
    }
    Ok(connect_async(request).await?.0)
}

async fn body(address: SocketAddr) -> Socket {
    connect(address, Some("Bearer s3cret")).await.unwrap()
}

async fn send_raw(socket: &mut Socket, text: &str) {
    socket.send(Message::text(text.to_string())).await.unwrap();
}

async fn send(socket: &mut Socket, event: BodyEvent) {
    send_raw(
        socket,
        &serde_json::to_string(&Envelope::new(event)).unwrap(),
    )
    .await;
}

fn hello(id: &str, device: DeviceKind) -> BodyEvent {
    BodyEvent::Hello {
        body_id: id.into(),
        device,
    }
}

/// The next text frame; None once the server has closed.
async fn next(socket: &mut Socket) -> Option<Envelope<BrainCommand>> {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(3), socket.next())
            .await
            .expect("the server said nothing");
        match message {
            Some(Ok(Message::Text(text))) => return Some(serde_json::from_str(&text).unwrap()),
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return None,
            Some(Ok(_)) => {}
        }
    }
}

/// Hello is answered with the face to wear.
async fn greeted(socket: &mut Socket) {
    let reply = next(socket).await.expect("closed instead of answering");
    assert_eq!(reply.protocol_version, PROTOCOL_VERSION);
    assert!(
        matches!(reply.message, BrainCommand::SetMood { .. }),
        "{:?}",
        reply.message
    );
}

fn typed(text: &str) -> BodyEvent {
    BodyEvent::UserText {
        text: text.into(),
        age_seconds: 0,
    }
}

/// The next line spoken, skipping changes of face.
async fn spoken(socket: &mut Socket) -> String {
    loop {
        let command = next(socket).await.expect("closed").message;
        if let BrainCommand::Say { text, .. } = command {
            return text;
        }
    }
}

async fn wait_for(state: &State, ids: &[&str]) {
    for _ in 0..100 {
        let now: Vec<String> = state.bodies().into_iter().map(|b| b.body_id).collect();
        if now == ids {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("registry is {:?}, wanted {ids:?}", state.bodies());
}

async fn get(address: SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: brain\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}

#[tokio::test]
async fn health_needs_no_token_and_names_no_one() {
    let (address, state) = start().await;
    let mut laptop = body(address).await;
    send(&mut laptop, hello("secret-name", DeviceKind::Laptop)).await;
    greeted(&mut laptop).await;
    wait_for(&state, &["secret-name"]).await;

    let response = get(address, "/health").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let json: serde_json::Value =
        serde_json::from_str(response.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(json["status"], "ok");
    assert_eq!(json["protocol_version"], PROTOCOL_VERSION);
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["bodies"], 1);
    assert!(json["uptime_seconds"].is_u64());
    assert!(!response.contains("secret-name") && !response.contains("s3cret"));
}

#[tokio::test]
async fn the_upgrade_needs_the_token() {
    let (address, _) = start().await;
    for authorization in [None, Some("Bearer wrong"), Some("s3cret")] {
        match connect(address, authorization).await {
            Err(Error::Http(response)) => assert_eq!(response.status(), 401),
            other => panic!("{authorization:?} got {:?}", other.map(|_| "a socket")),
        }
    }
    // A plain request learns nothing more than "no".
    assert!(get(address, "/ws").await.starts_with("HTTP/1.1 401"));
}

#[tokio::test]
async fn several_bodies_at_once() {
    let (address, state) = start().await;
    let mut laptop = body(address).await;
    let mut phone = body(address).await;
    send(&mut laptop, hello("laptop", DeviceKind::Laptop)).await;
    send(&mut phone, hello("phone", DeviceKind::Phone)).await;
    greeted(&mut laptop).await;
    greeted(&mut phone).await;
    wait_for(&state, &["laptop", "phone"]).await;
    assert_eq!(state.bodies()[1].device, DeviceKind::Phone);

    phone.close(None).await.unwrap();
    wait_for(&state, &["laptop"]).await;
    drop(laptop); // no goodbye at all
    wait_for(&state, &[]).await;
}

#[tokio::test]
async fn junk_is_ignored_and_the_connection_survives() {
    let (address, state) = start().await;
    let mut socket = body(address).await;
    send_raw(&mut socket, "not json").await;
    let dance = format!(r#"{{"protocol_version":{PROTOCOL_VERSION},"type":"dance"}}"#);
    send_raw(&mut socket, &dance).await;
    send(&mut socket, BodyEvent::RobotClicked).await; // before hello
    send(&mut socket, hello("  ", DeviceKind::Laptop)).await; // no name
    send(&mut socket, hello("laptop", DeviceKind::Laptop)).await;
    greeted(&mut socket).await;
    send_raw(&mut socket, "{").await;
    send(&mut socket, hello("renamed", DeviceKind::Laptop)).await; // once is enough
    tokio::time::sleep(Duration::from_millis(100)).await;
    wait_for(&state, &["laptop"]).await;
}

#[tokio::test]
async fn another_protocol_version_is_turned_away() {
    let (address, state) = start().await;
    let mut socket = body(address).await;
    send_raw(
        &mut socket,
        r#"{"protocol_version":1,"type":"hello","body_id":"x","device":"laptop"}"#,
    )
    .await;
    assert!(next(&mut socket).await.is_none());
    assert!(state.bodies().is_empty());
}

#[tokio::test]
async fn silence_before_hello_is_not_tolerated() {
    let timing = Timing {
        hello: Duration::from_millis(200),
        ..Timing::default()
    };
    let (address, _) = start_with(timing).await;
    let mut socket = body(address).await;
    assert!(next(&mut socket).await.is_none());
}

#[tokio::test]
async fn a_body_that_stops_answering_pings_is_dropped() {
    let timing = Timing {
        ping: Duration::from_millis(100),
        ..Timing::default()
    };
    let (address, state) = start_with(timing).await;
    let mut quiet = body(address).await;
    send(&mut quiet, hello("quiet", DeviceKind::Phone)).await;
    greeted(&mut quiet).await;
    wait_for(&state, &["quiet"]).await;
    // Never reading again means never answering a ping.
    wait_for(&state, &[]).await;
}

#[tokio::test]
async fn a_body_that_answers_pings_stays() {
    let timing = Timing {
        ping: Duration::from_millis(100),
        ..Timing::default()
    };
    let (address, state) = start_with(timing).await;
    let mut socket = body(address).await;
    send(&mut socket, hello("awake", DeviceKind::Laptop)).await;
    greeted(&mut socket).await;
    // Reading is what answers the pings.
    let reading = tokio::spawn(async move { while socket.next().await.is_some() {} });
    tokio::time::sleep(Duration::from_millis(900)).await;
    wait_for(&state, &["awake"]).await;
    reading.abort();
}

#[tokio::test]
async fn typed_text_is_answered_on_the_same_connection() {
    let (address, _) = start().await;
    let mut laptop = body(address).await;
    let mut phone = body(address).await;
    send(&mut laptop, hello("laptop", DeviceKind::Laptop)).await;
    greeted(&mut laptop).await;
    send(&mut phone, hello("phone", DeviceKind::Phone)).await;
    greeted(&mut phone).await;
    send(&mut phone, typed("remind me in 2h to water the plant")).await;
    assert!(spoken(&mut phone).await.contains("water the plant"));
    send(&mut laptop, typed("list")).await;
    // The laptop's first line is its own answer, not the phone's.
    assert!(spoken(&mut laptop).await.starts_with("1. "));
}

#[tokio::test]
async fn a_due_reminder_arrives_without_being_asked_for() {
    let (address, state) = start().await;
    tokio::spawn(server::ticker(state));
    let mut laptop = body(address).await;
    send(&mut laptop, hello("laptop", DeviceKind::Laptop)).await;
    greeted(&mut laptop).await;
    send(
        &mut laptop,
        BodyEvent::UserText {
            text: "remind me in 1m to stretch".into(),
            // Typed a minute ago, so it's due now.
            age_seconds: 61,
        },
    )
    .await;
    loop {
        let command = next(&mut laptop).await.expect("closed").message;
        if let BrainCommand::Say {
            sticky: true, text, ..
        } = command
        {
            assert!(text.contains("stretch"), "{text}");
            break;
        }
    }
}

/// A whole request; `extra` is header lines, each ending in "\r\n".
async fn ask(address: SocketAddr, line: &str, extra: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!(
        "{line} HTTP/1.1\r\nHost: brain\r\nConnection: close\r\nContent-Length: {}\r\n{extra}\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

/// Types `panel` to him and returns the code in the address he opens.
async fn panel_code(laptop: &mut Socket) -> String {
    let text = "panel".to_string();
    send(
        laptop,
        BodyEvent::UserText {
            text,
            age_seconds: 0,
        },
    )
    .await;
    loop {
        let command = next(laptop).await.expect("still connected").message;
        if let BrainCommand::RunAction { action, .. } = command {
            let skipper_protocol::Action::OpenUrl { url } = action else {
                panic!("not a page: {action:?}");
            };
            return url.split_once("code=").unwrap().1.to_string();
        }
    }
}

#[tokio::test]
async fn the_panel_is_shut_without_a_code() {
    let (address, _) = start().await;
    for path in [
        "/panel",
        "/panel/state",
        "/panel/panel.js",
        "/panel?code=",
        "/panel?code=x",
    ] {
        let response = get(address, path).await;
        assert!(response.starts_with("HTTP/1.1 401"), "{path}: {response}");
        assert!(!response.to_lowercase().contains("set-cookie"), "{path}");
    }
    let guess =
        "Cookie: skipper_panel=\r\nOrigin: http://brain\r\nContent-Type: application/json\r\n";
    let response = ask(address, "POST /panel/do", guess, r#"{"say":"tasks"}"#).await;
    assert!(response.starts_with("HTTP/1.1 401"), "{response}");
}

#[tokio::test]
async fn a_code_opens_the_panel_once_and_only_its_own_page_may_act() {
    let (address, _) = start().await;
    let mut laptop = body(address).await;
    send(&mut laptop, hello("laptop", DeviceKind::Laptop)).await;
    let code = panel_code(&mut laptop).await;

    let opened = get(address, &format!("/panel?code={code}")).await;
    assert!(opened.starts_with("HTTP/1.1 303"), "{opened}");
    assert!(opened.contains("HttpOnly; SameSite=Strict"), "{opened}");
    let session = opened.split("skipper_panel=").nth(1).unwrap();
    let session = session.split(';').next().unwrap();
    assert_ne!(session, code);
    let again = get(address, &format!("/panel?code={code}")).await;
    assert!(again.starts_with("HTTP/1.1 401"), "{again}");

    let cookie = format!("Cookie: other=1; skipper_panel={session}\r\n");
    for path in [
        "",
        "/theme.css",
        "/panel.css",
        "/panel.js",
        "/guide.json",
        "/skipper.png",
        "/crew.webp",
        "/jost.ttf",
    ] {
        let page = ask(address, &format!("GET /panel{path}"), &cookie, "").await;
        assert!(page.starts_with("HTTP/1.1 200"), "{path}");
        assert!(page.contains("default-src 'none'"), "{path}");
    }
    let missing = ask(address, "GET /panel/brain.toml", &cookie, "").await;
    assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");

    let wish = r#"{"say":"add <b>rent</b>"}"#;
    let json = format!("{cookie}Content-Type: application/json\r\n");
    for origin in [
        "",
        "Origin: http://brain:3000\r\n",
        "Origin: https://evil.test\r\n",
        "Origin: null\r\n",
    ] {
        let response = ask(address, "POST /panel/do", &format!("{json}{origin}"), wish).await;
        assert!(response.starts_with("HTTP/1.1 403"), "{origin}: {response}");
    }
    let ours = format!("{json}Origin: http://brain\r\n");
    let response = ask(address, "POST /panel/do", &ours, wish).await;
    assert!(response.contains("On the list: <b>rent</b>."), "{response}");
    let odd = ask(address, "POST /panel/do", &ours, r#"{"run":"rm"}"#).await;
    assert!(odd.starts_with("HTTP/1.1 422"), "{odd}");
    let long = format!(r#"{{"say":"{}"}}"#, "x".repeat(9000));
    let long = ask(address, "POST /panel/do", &ours, &long).await;
    assert!(long.starts_with("HTTP/1.1 413"), "{long}");

    let state = ask(address, "GET /panel/state", &cookie, "").await;
    let state: serde_json::Value =
        serde_json::from_str(state.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    // The refused ones changed nothing.
    assert_eq!(state["him"]["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(state["him"]["tasks"][0]["text"], "<b>rent</b>");
    assert_eq!(state["him"]["connected"], true);
}

/// The real worker with a stand-in for Claude Code: a script that notes what it was given.
#[tokio::test]
async fn a_model_is_asked_quietly_and_its_answer_said() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("skipper-llm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("claude");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > {0}/args\npwd > {0}/pwd\ncat > {0}/input\necho 'Holding the corner.'\n",
        dir.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();

    let settings = Settings {
        llm: true,
        ..Default::default()
    };
    let (address, state) = start_as(Timing::default(), settings).await;
    let model = skipper_brain::llm::Model {
        program: program.display().to_string(),
        name: "sonnet".into(),
    };
    tokio::spawn(skipper_brain::llm::worker(state, model));
    let mut laptop = body(address).await;
    send(&mut laptop, hello("laptop", DeviceKind::Laptop)).await;
    let text = "how is the quiet corner".to_string();
    send(
        &mut laptop,
        BodyEvent::UserText {
            text,
            age_seconds: 0,
        },
    )
    .await;
    loop {
        let command = next(&mut laptop).await.expect("still connected").message;
        if let BrainCommand::Say { text, .. } = command {
            assert_eq!(text, "Holding the corner.");
            break;
        }
    }
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    let args = read("args");
    // What programs on the machine can see holds nothing about the user.
    assert!(!args.contains("quiet corner") && args.contains("--safe-mode"));
    assert!(args.contains("--tools\n\n"), "no tools: {args}");
    assert!(read("input").contains("how is the quiet corner"));
    assert!(read("pwd").trim().ends_with("/skipper"));
    std::fs::remove_dir_all(&dir).unwrap();
}
