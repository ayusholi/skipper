use std::net::SocketAddr;
use std::sync::mpsc::{Receiver, Sender, channel};

use futures_util::{SinkExt, StreamExt};
use skipper_protocol::{Envelope, Mood, PROTOCOL_VERSION};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

use super::*;

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn delays_double_up_to_a_minute() {
    let t = Timing::default();
    let mut b = Backoff::new(t.first_retry, t.longest_retry);
    let seen: Vec<u64> = (0..8).map(|_| b.delay(0.5).as_secs()).collect();
    assert_eq!(seen, [1, 2, 4, 8, 16, 32, 60, 60]);
    b.reset();
    assert_eq!(b.delay(0.5), Duration::from_secs(1));
}

#[test]
fn delays_are_jittered_but_never_past_the_cap() {
    let mut b = Backoff::new(Duration::from_secs(10), Duration::from_secs(60));
    assert_eq!(b.delay(0.0), Duration::from_secs(8));
    assert_eq!(b.delay(1.0), Duration::from_secs(24));
    b.delay(0.5);
    assert_eq!(b.delay(1.0), Duration::from_secs(60));
}

#[test]
fn the_outbox_keeps_the_newest_twenty() {
    let mut o = Outbox::default();
    for n in 0..20 {
        assert!(!o.push(n.to_string()));
    }
    assert!(o.push("20".into()));
    assert_eq!(o.0.len(), 20);
    assert_eq!(o.0.front().unwrap().0, "1");
}

// ---- against a pretend brain ------------------------------------------------

enum Heard {
    Opened(Option<String>),
    Message(BodyEvent),
    Closed,
}

/// What a test tells the pretend brain to do.
enum Order {
    Send(String),
    HangUp,
}

struct Brain {
    address: SocketAddr,
    heard: Receiver<Heard>,
    orders: tokio::sync::mpsc::UnboundedSender<Order>,
}

/// Serves one connection at a time, until the test ends.
fn brain_on(address: &str) -> Brain {
    let (heard_tx, heard) = channel();
    let (orders, mut order_rx) = tokio::sync::mpsc::unbounded_channel::<Order>();
    let (bound_tx, bound) = channel();
    let address = address.to_string();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let listener = TcpListener::bind(&address).await.unwrap();
            bound_tx.send(listener.local_addr().unwrap()).unwrap();
            while let Ok((stream, _)) = listener.accept().await {
                let seen = heard_tx.clone();
                #[allow(clippy::result_large_err)]
                let note = move |request: &Request, response: Response| {
                    let auth = request.headers().get("authorization");
                    let auth = auth.and_then(|v| v.to_str().ok()).map(String::from);
                    let _ = seen.send(Heard::Opened(auth));
                    Ok(response)
                };
                let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, note).await else {
                    continue;
                };
                loop {
                    tokio::select! {
                        frame = ws.next() => match frame {
                            Some(Ok(Message::Text(text))) => {
                                let e: Envelope<BodyEvent> = serde_json::from_str(&text).unwrap();
                                assert_eq!(e.protocol_version, PROTOCOL_VERSION);
                                let _ = heard_tx.send(Heard::Message(e.message));
                            }
                            Some(Ok(_)) => {}
                            _ => break,
                        },
                        order = order_rx.recv() => match order {
                            Some(Order::Send(text)) => ws.send(Message::text(text)).await.unwrap(),
                            Some(Order::HangUp) => break,
                            None => return,
                        },
                    }
                }
                drop(ws);
                let _ = heard_tx.send(Heard::Closed);
            }
        });
    });
    Brain {
        address: bound.recv_timeout(WAIT).unwrap(),
        heard,
        orders,
    }
}

impl Brain {
    fn opened(&self) -> Option<String> {
        match self.heard.recv_timeout(WAIT) {
            Ok(Heard::Opened(auth)) => auth,
            _ => panic!("nobody connected"),
        }
    }

    fn message(&self) -> BodyEvent {
        match self.heard.recv_timeout(WAIT) {
            Ok(Heard::Message(m)) => m,
            _ => panic!("no message"),
        }
    }

    fn say_hello_back(&self, text: &str) {
        self.orders.send(Order::Send(text.into())).unwrap();
    }
}

fn quick() -> Timing {
    Timing {
        first_retry: Duration::from_millis(50),
        longest_retry: Duration::from_millis(200),
        connect: Duration::from_secs(2),
        silence: Duration::from_secs(30),
    }
}

fn body(address: SocketAddr, timing: Timing) -> (Link, Receiver<LinkEvent>) {
    let (tx, rx): (Sender<LinkEvent>, _) = channel();
    let link = Link::start(
        format!("ws://{address}/ws"),
        "test-body".into(),
        || Ok("s3cret".into()),
        timing,
        move |e| tx.send(e).is_ok(),
    )
    .unwrap();
    (link, rx)
}

fn next(events: &Receiver<LinkEvent>) -> LinkEvent {
    events.recv_timeout(WAIT).expect("no link event")
}

fn text(t: &str) -> BodyEvent {
    BodyEvent::UserText {
        text: t.into(),
        age_seconds: 0,
    }
}

fn is_hello(e: BodyEvent) -> bool {
    matches!(e, BodyEvent::Hello { body_id, .. } if body_id == "test-body")
}

#[test]
fn connects_with_the_token_says_hello_and_passes_commands_on() {
    let brain = brain_on("127.0.0.1:0");
    let (link, events) = body(brain.address, quick());
    assert_eq!(brain.opened().as_deref(), Some("Bearer s3cret"));
    assert!(is_hello(brain.message()));
    assert!(matches!(next(&events), LinkEvent::Online));

    brain.say_hello_back("not json");
    brain.say_hello_back(&format!(
        r#"{{"protocol_version":{PROTOCOL_VERSION},"type":"set_mood","mood":"pleased"}}"#
    ));
    assert!(matches!(
        next(&events),
        LinkEvent::Command(BrainCommand::SetMood {
            mood: Mood::Pleased
        })
    ));

    let clicked = BodyEvent::BubbleClicked { id: None };
    link.send(clicked.clone());
    assert_eq!(brain.message(), clicked);
}

#[test]
fn text_typed_while_away_arrives_after_hello_and_other_events_do_not() {
    // A port with nothing on it yet.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = port.local_addr().unwrap();
    drop(port);
    let (link, events) = body(address, quick());
    link.send(text("first"));
    link.send(BodyEvent::RobotClicked);
    link.send(text("second"));
    std::thread::sleep(Duration::from_millis(300));

    let brain = brain_on(&address.to_string());
    brain.opened();
    assert!(is_hello(brain.message()));
    assert_eq!(brain.message(), text("first"));
    assert_eq!(brain.message(), text("second"));
    assert!(matches!(next(&events), LinkEvent::Online));
}

#[test]
fn queued_text_says_how_long_it_waited() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = port.local_addr().unwrap();
    drop(port);
    let (link, _events) = body(address, quick());
    link.send(text("timer 10m"));
    std::thread::sleep(Duration::from_millis(1200));

    let brain = brain_on(&address.to_string());
    brain.opened();
    assert!(is_hello(brain.message()));
    match brain.message() {
        BodyEvent::UserText { age_seconds, .. } => assert!(age_seconds >= 1, "{age_seconds}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn comes_back_after_the_brain_hangs_up() {
    let brain = brain_on("127.0.0.1:0");
    let (link, events) = body(brain.address, quick());
    brain.opened();
    brain.message();
    assert!(matches!(next(&events), LinkEvent::Online));

    brain.orders.send(Order::HangUp).unwrap();
    assert!(matches!(next(&events), LinkEvent::Offline));
    assert!(matches!(brain.heard.recv_timeout(WAIT), Ok(Heard::Closed)));
    brain.opened();
    assert!(is_hello(brain.message()), "hello on every connect");
    assert!(matches!(next(&events), LinkEvent::Online));
    link.send(text("still here"));
    assert_eq!(brain.message(), text("still here"));
}

#[test]
fn a_silent_brain_is_given_up_on() {
    let brain = brain_on("127.0.0.1:0");
    let timing = Timing {
        silence: Duration::from_millis(200),
        ..quick()
    };
    let (_link, events) = body(brain.address, timing);
    assert!(matches!(next(&events), LinkEvent::Online));
    assert!(matches!(next(&events), LinkEvent::Offline));
}

#[test]
fn a_full_queue_is_reported() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = port.local_addr().unwrap();
    drop(port);
    let (link, events) = body(address, quick());
    for n in 0..=QUEUE {
        link.send(text(&n.to_string()));
    }
    assert!(matches!(next(&events), LinkEvent::QueueFull));
}
