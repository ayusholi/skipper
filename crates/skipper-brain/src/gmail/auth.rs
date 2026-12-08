//! Signing in to Gmail once, and keeping what that gives. The client secret and
//! the tokens go to the keyring (or come from the environment) and are never
//! logged or written to a file.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::http::{TOKEN_URL, agent, post};
use crate::token::SecretStore;

const SCOPE: &str = "https://www.googleapis.com/auth/gmail.metadata";
const SIGN_IN_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
const WAIT: Duration = Duration::from_secs(5 * 60);
const KEYRING_USER: &str = "gmail";
const ENV_ID: &str = "SKIPPER_GMAIL_CLIENT_ID";
const ENV_SECRET: &str = "SKIPPER_GMAIL_CLIENT_SECRET";
const ENV_REFRESH: &str = "SKIPPER_GMAIL_REFRESH_TOKEN";

/// No `Debug`: it must not end up in a log.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
}

/// The keyring entry holding the credentials, as one piece of JSON.
pub struct Keyring;

impl Keyring {
    fn entry() -> Result<keyring::Entry, String> {
        if let Err(e) = keyring::Entry::store_status() {
            return Err(e.to_string());
        }
        keyring::Entry::new(crate::token::SERVICE, KEYRING_USER).map_err(|e| e.to_string())
    }

    pub fn delete(&self) -> Result<(), String> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

impl SecretStore for Keyring {
    fn get(&self) -> Result<Option<String>, String> {
        match Self::entry()?.get_password() {
            Ok(secret) => Ok(Some(secret).filter(|s| !s.is_empty())),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn set(&self, secret: &str) -> Result<(), String> {
        Self::entry()?
            .set_password(secret)
            .map_err(|e| e.to_string())
    }
}

/// The keyring's; failing that all three variables. `Ok(None)`: not connected.
pub fn load(
    store: &dyn SecretStore,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Option<Credentials>, String> {
    let kept = store.get();
    if let Ok(Some(json)) = &kept {
        // The parser's message could quote the secret, so it isn't passed on.
        return serde_json::from_str(json)
            .map(Some)
            .map_err(|_| "the keyring entry for Gmail is damaged; connect again".into());
    }
    let var = |name| env(name).filter(|v| !v.trim().is_empty());
    if let (Some(client_id), Some(client_secret), Some(refresh_token)) =
        (var(ENV_ID), var(ENV_SECRET), var(ENV_REFRESH))
    {
        return Ok(Some(Credentials {
            client_id,
            client_secret,
            refresh_token,
        }));
    }
    kept.map(|_| None)
        .map_err(|e| format!("can't use the keyring ({e})"))
}

/// The client ID and secret from Google's "Desktop app" file.
pub fn read_client(json: &str) -> Result<(String, String), String> {
    let wrong = || "that isn't the JSON file of a \"Desktop app\" OAuth client".to_string();
    let file: Value = serde_json::from_str(json).map_err(|_| wrong())?;
    let field = |name: &str| file["installed"][name].as_str().map(String::from);
    field("client_id")
        .zip(field("client_secret"))
        .ok_or_else(wrong)
}

/// The client to sign in with: from the file if one is given, else the one kept
/// from last time, so an expired sign-in doesn't need the file again.
pub fn client_for(
    file: Option<&Path>,
    store: &dyn SecretStore,
) -> Result<(String, String), String> {
    if let Some(file) = file {
        let json = std::fs::read_to_string(file)
            .map_err(|e| format!("can't read {}: {e}", file.display()))?;
        return read_client(&json);
    }
    load(store, |_| None)?
        .map(|kept| (kept.client_id, kept.client_secret))
        .ok_or_else(|| "nothing kept from before: give the client file".into())
}

pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub fn sign_in_url(client_id: &str, redirect: &str, state: &str, challenge: &str) -> String {
    let query: Vec<String> = [
        ("client_id", client_id),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("state", state),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ]
    .iter()
    .map(|(name, value)| format!("{name}={}", utf8_percent_encode(value, NON_ALPHANUMERIC)))
    .collect();
    format!("{SIGN_IN_URL}?{}", query.join("&"))
}

/// A decoded query parameter of `GET /?... HTTP/1.1`.
fn parameter(request_line: &str, name: &str) -> Option<String> {
    let target = request_line.split_whitespace().nth(1)?;
    let (_, query) = target.split_once('?')?;
    let value = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)?
        .1;
    Some(percent_decode_str(value).decode_utf8_lossy().into_owned())
}

/// The sign-in code, if this request is Google's answer to us.
pub fn code_from(request_line: &str, state: &str) -> Result<String, String> {
    if parameter(request_line, "state").as_deref() != Some(state) {
        return Err("not an answer to this sign-in".into());
    }
    if let Some(error) = parameter(request_line, "error") {
        return Err(format!("Google said {error}"));
    }
    parameter(request_line, "code").ok_or_else(|| "no code in the answer".into())
}

fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random numbers: {e}"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Sign in with a browser, answering on a loopback port. Prints the link rather
/// than opening it: the brain assumes no desktop.
pub fn connect(client_id: String, client_secret: String) -> Result<Credentials, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("can't listen: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let (state, verifier) = (random()?, random()?);
    let link = sign_in_url(&client_id, &redirect, &state, &challenge(&verifier));
    println!("Open this link in a browser on this computer and sign in:\n\n{link}\n");
    println!("Google may warn that the app isn't verified. It is yours: continue.");
    println!("Waiting up to 5 minutes...");
    let code = wait_for_code(&listener, &state, WAIT)?;
    let form = [
        ("client_id", client_id.as_str()),
        ("client_secret", client_secret.as_str()),
        ("code", code.as_str()),
        ("code_verifier", verifier.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("grant_type", "authorization_code"),
    ];
    let (status, body) = post(&agent(), TOKEN_URL, &form)?;
    let refresh_token = body["refresh_token"]
        .as_str()
        .ok_or_else(|| {
            let why = body["error"].as_str().unwrap_or("no refresh token");
            format!("Google refused the sign-in ({status}: {why})")
        })?
        .to_string();
    Ok(Credentials {
        client_id,
        client_secret,
        refresh_token,
    })
}

/// Serve the loopback port until Google's answer arrives. Anything else that
/// knocks (a favicon, another program) is turned away.
fn wait_for_code(listener: &TcpListener, state: &str, wait: Duration) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let give_up = Instant::now() + wait;
    while Instant::now() < give_up {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some((mut stream, line)) = request_line(stream) else {
            continue;
        };
        let got = code_from(&line, state);
        let ours = parameter(&line, "state").as_deref() == Some(state);
        let (status, page) = match &got {
            Ok(_) => ("200 OK", "Signed in. You can close this tab."),
            Err(_) if ours => ("200 OK", "Not signed in. See the terminal."),
            Err(_) => ("404 Not Found", "Nothing here."),
        };
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\ncontent-type: text/plain\r\ncontent-length: {}\r\n\
             connection: close\r\n\r\n{page}",
            page.len()
        );
        if ours {
            return got;
        }
    }
    Err("nobody signed in within 5 minutes".into())
}

fn request_line(stream: TcpStream) -> Option<(TcpStream, String)> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    // Read the rest of the head, so closing doesn't reset the connection.
    let mut line = String::new();
    while reader.read_line(&mut line).ok()? > 0 && !line.trim().is_empty() {
        line.clear();
    }
    Some((reader.into_inner(), first))
}

/// Tell Google to forget the token. The caller removes it here either way.
pub fn revoke(credentials: &Credentials) -> Result<(), String> {
    let form = [("token", credentials.refresh_token.as_str())];
    match post(&agent(), REVOKE_URL, &form)? {
        (200, _) => Ok(()),
        (status, _) => Err(format!("Google said {status}")),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    struct Store(Result<RefCell<Option<String>>, &'static str>);

    impl SecretStore for Store {
        fn get(&self) -> Result<Option<String>, String> {
            match &self.0 {
                Ok(kept) => Ok(kept.borrow().clone()),
                Err(e) => Err(e.to_string()),
            }
        }

        fn set(&self, secret: &str) -> Result<(), String> {
            if let Ok(kept) = &self.0 {
                *kept.borrow_mut() = Some(secret.into());
            }
            Ok(())
        }
    }

    fn holding(secret: Option<&str>) -> Store {
        Store(Ok(RefCell::new(secret.map(String::from))))
    }

    fn all_env(name: &str) -> Option<String> {
        Some(format!("env:{name}"))
    }

    #[test]
    fn the_keyring_comes_first_then_all_three_variables() {
        let kept = r#"{"client_id":"i","client_secret":"s","refresh_token":"r"}"#;
        let got = load(&holding(Some(kept)), all_env).unwrap().unwrap();
        assert_eq!(got.refresh_token, "r");
        for store in [holding(None), Store(Err("no keyring"))] {
            let got = load(&store, all_env).unwrap().unwrap();
            assert_eq!(got.client_id, "env:SKIPPER_GMAIL_CLIENT_ID");
            assert_eq!(got.client_secret, "env:SKIPPER_GMAIL_CLIENT_SECRET");
            assert_eq!(got.refresh_token, "env:SKIPPER_GMAIL_REFRESH_TOKEN");
        }
    }

    #[test]
    fn nothing_or_part_of_it_is_not_connected() {
        let partial = |name: &str| (name != "SKIPPER_GMAIL_REFRESH_TOKEN").then(|| "x".into());
        assert!(load(&holding(None), partial).unwrap().is_none());
        assert!(load(&holding(None), |_| None).unwrap().is_none());
        assert!(load(&Store(Err("locked")), |_| None).is_err());
    }

    #[test]
    fn a_damaged_entry_is_reported_without_quoting_it() {
        let said = load(&holding(Some("\"hunter2\"")), |_| None).err().unwrap();
        assert!(!said.contains("hunter2"), "{said}");
    }

    #[test]
    fn only_a_desktop_client_file_is_accepted() {
        let good = r#"{"installed":{"client_id":"i","client_secret":"s","project_id":"p"}}"#;
        assert_eq!(read_client(good).unwrap(), ("i".into(), "s".into()));
        let web = r#"{"web":{"client_id":"i","client_secret":"s"}}"#;
        assert!(read_client(web).unwrap_err().contains("Desktop app"));
        assert!(read_client("\"hunter2\"").is_err_and(|e| !e.contains("hunter2")));
    }

    #[test]
    fn signing_in_again_needs_no_file() {
        let kept = r#"{"client_id":"i","client_secret":"s","refresh_token":"old"}"#;
        let got = client_for(None, &holding(Some(kept))).unwrap();
        assert_eq!(got, ("i".into(), "s".into()));
        let none = client_for(None, &holding(None)).unwrap_err();
        assert!(none.contains("client file"), "{none}");
    }

    #[test]
    fn the_challenge_is_the_hashed_verifier() {
        assert_eq!(
            challenge("skipper-test-verifier-0123456789-abcdefghijk"),
            "oaOP7KwzPO-bXUliPy_xCr45cs5Vm2cNFJk5B-01N9I"
        );
    }

    #[test]
    fn the_sign_in_link_asks_for_metadata_only() {
        let url = sign_in_url("my id", "http://127.0.0.1:5000", "st8", "ch4");
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        for part in [
            "client_id=my%20id",
            "redirect_uri=http%3A%2F%2F127%2E0%2E0%2E1%3A5000",
            "scope=https%3A%2F%2Fwww%2Egoogleapis%2Ecom%2Fauth%2Fgmail%2Emetadata&",
            "response_type=code",
            "code_challenge=ch4",
            "code_challenge_method=S256",
            "access_type=offline",
            "prompt=consent",
            "state=st8",
        ] {
            assert!(url.contains(part), "{part} not in {url}");
        }
        assert!(!url.contains("client_secret"));
    }

    #[test]
    fn strays_are_turned_away_until_google_answers() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let browser = std::thread::spawn(move || {
            let ask = |target: &str| {
                let mut stream = TcpStream::connect(address).unwrap();
                write!(stream, "GET {target} HTTP/1.1\r\nhost: x\r\n\r\n").unwrap();
                let mut answer = String::new();
                std::io::Read::read_to_string(&mut stream, &mut answer).unwrap();
                answer
            };
            assert!(ask("/favicon.ico").starts_with("HTTP/1.1 404"));
            assert!(ask("/?code=forged&state=wrong").starts_with("HTTP/1.1 404"));
            assert!(ask("/?code=good&state=st8").contains("Signed in"));
        });
        let code = wait_for_code(&listener, "st8", Duration::from_secs(5)).unwrap();
        assert_eq!(code, "good");
        browser.join().unwrap();
    }

    #[test]
    fn the_code_is_taken_only_with_our_state() {
        let line = "GET /?state=st8&code=4%2F0Ab&scope=x HTTP/1.1";
        assert_eq!(code_from(line, "st8").unwrap(), "4/0Ab");
        assert!(code_from(line, "other").is_err());
        assert!(code_from("GET /?code=abc HTTP/1.1", "st8").is_err());
        assert!(code_from("GET /favicon.ico HTTP/1.1", "st8").is_err());
        let refused = "GET /?error=access_denied&state=st8 HTTP/1.1";
        assert!(
            code_from(refused, "st8")
                .unwrap_err()
                .contains("access_denied")
        );
    }
}
