//! Gmail over HTTPS. Errors carry status codes, never message contents.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;
use ureq::Agent;

use super::auth::Credentials;
use super::{Api, Error, HistoryPage, Message};

const API: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
pub(super) const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const TIMEOUT: Duration = Duration::from_secs(30);

/// Answers come back whatever their status, so each one can be judged.
pub(super) fn agent() -> Agent {
    Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Send a form and read the status and whatever JSON came back.
pub(super) fn post(
    agent: &Agent,
    url: &str,
    form: &[(&str, &str)],
) -> Result<(u16, Value), String> {
    let mut answer = agent
        .post(url)
        .send_form(form.iter().copied())
        .map_err(|e| format!("can't reach Google: {e}"))?;
    let status = answer.status().as_u16();
    let body = answer.body_mut().read_json().unwrap_or(Value::Null);
    Ok((status, body))
}

pub struct Http {
    agent: Agent,
    credentials: Credentials,
    api: String,
    token_url: String,
    /// The short-lived token, once fetched.
    access: Mutex<Option<String>>,
}

impl Http {
    /// With Google's addresses.
    pub fn new(credentials: Credentials) -> Http {
        Http::at(credentials, API, TOKEN_URL)
    }

    fn at(credentials: Credentials, api: &str, token_url: &str) -> Http {
        Http {
            agent: agent(),
            credentials,
            api: api.into(),
            token_url: token_url.into(),
            access: Mutex::new(None),
        }
    }

    fn access_token(&self) -> Result<String, Error> {
        let mut kept = self.access.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(token) = kept.as_ref() {
            return Ok(token.clone());
        }
        let form = [
            ("client_id", self.credentials.client_id.as_str()),
            ("client_secret", self.credentials.client_secret.as_str()),
            ("refresh_token", self.credentials.refresh_token.as_str()),
            ("grant_type", "refresh_token"),
        ];
        let (status, body) = post(&self.agent, &self.token_url, &form).map_err(Error::Other)?;
        if matches!(
            body["error"].as_str(),
            Some("invalid_grant" | "invalid_client")
        ) {
            return Err(Error::SignInExpired);
        }
        let token = body["access_token"]
            .as_str()
            .filter(|_| status == 200)
            .ok_or_else(|| Error::Other(format!("Google said {status} to the sign-in")))?;
        *kept = Some(token.to_string());
        Ok(token.to_string())
    }

    /// `Ok(None)`: not found. A refused token is replaced and tried once more.
    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>, Error> {
        for again in [true, false] {
            let token = self.access_token()?;
            let mut answer = self
                .agent
                .get(format!("{}{path}", self.api))
                .header("Authorization", format!("Bearer {token}"))
                .query_pairs(query.iter().copied())
                .call()
                .map_err(|e| Error::Other(format!("can't reach Gmail: {e}")))?;
            match answer.status().as_u16() {
                200 => {
                    return answer
                        .body_mut()
                        .read_json()
                        .map(Some)
                        .map_err(|e| Error::Other(format!("unreadable answer: {e}")));
                }
                404 => return Ok(None),
                401 if again => {
                    *self.access.lock().unwrap_or_else(PoisonError::into_inner) = None;
                }
                status => {
                    // Google's own words name the cause, such as the API being off.
                    let body: Value = answer.body_mut().read_json().unwrap_or(Value::Null);
                    let why: String = body["error"]["message"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(200)
                        .collect();
                    return Err(Error::Other(format!("Gmail said {status} {why}")));
                }
            }
        }
        Err(Error::Other("Gmail refused the token twice".into()))
    }
}

impl Api for Http {
    fn current_history_id(&self) -> Result<String, Error> {
        let profile = self.get("/profile", &[])?.unwrap_or(Value::Null);
        text(&profile["historyId"]).ok_or_else(|| Error::Other("no history id".into()))
    }

    fn history(&self, start: &str, page: Option<&str>) -> Result<HistoryPage, Error> {
        let mut query = vec![("startHistoryId", start), ("maxResults", "500")];
        query.extend(page.map(|p| ("pageToken", p)));
        match self.get("/history", &query)? {
            Some(json) => parse_history(&json),
            None => Err(Error::CursorExpired),
        }
    }

    fn message(&self, id: &str) -> Result<Option<Message>, Error> {
        // Ids are letters and digits; anything else has no business in a path.
        if !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Ok(None);
        }
        let query = [
            ("format", "metadata"),
            ("metadataHeaders", "From"),
            ("metadataHeaders", "Subject"),
        ];
        let found = self.get(&format!("/messages/{id}"), &query)?;
        found.map(|json| parse_message(&json)).transpose()
    }
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(String::from)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub fn parse_history(json: &Value) -> Result<HistoryPage, Error> {
    let history_id =
        text(&json["historyId"]).ok_or_else(|| Error::Other("no history id".into()))?;
    let mut page = HistoryPage {
        next_page: text(&json["nextPageToken"]),
        history_id,
        ..HistoryPage::default()
    };
    for record in list(&json["history"]) {
        let ids = |kind: &str| {
            list(&record[kind])
                .iter()
                .filter_map(|change| text(&change["message"]["id"]))
        };
        page.added.extend(ids("messagesAdded"));
        for kind in ["labelsAdded", "labelsRemoved", "messagesDeleted"] {
            page.touched.extend(ids(kind));
        }
    }
    Ok(page)
}

pub fn parse_message(json: &Value) -> Result<Message, Error> {
    let header = |name: &str| {
        list(&json["payload"]["headers"])
            .iter()
            .find(|h| {
                h["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
            .and_then(|h| text(&h["value"]))
            .unwrap_or_default()
    };
    let millis: i64 = json["internalDate"]
        .as_str()
        .and_then(|d| d.parse().ok())
        .unwrap_or(0);
    Ok(Message {
        id: text(&json["id"]).ok_or_else(|| Error::Other("a message with no id".into()))?,
        labels: list(&json["labelIds"]).iter().filter_map(text).collect(),
        from: header("From"),
        subject: header("Subject"),
        arrived: millis / 1000,
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;

    #[test]
    fn history_sorts_arrivals_from_changes() {
        let page = parse_history(&json!({
            "history": [
                {"messagesAdded": [{"message": {"id": "a"}}]},
                {"labelsAdded": [{"message": {"id": "b"}}],
                 "labelsRemoved": [{"message": {"id": "c"}}]},
                {"messagesDeleted": [{"message": {"id": "d"}}]}
            ],
            "nextPageToken": "n",
            "historyId": "77"
        }))
        .unwrap();
        assert_eq!(page.added, ["a"]);
        assert_eq!(page.touched, ["b", "c", "d"]);
        assert_eq!(page.next_page.as_deref(), Some("n"));
        assert_eq!(page.history_id, "77");
        let quiet = parse_history(&json!({"historyId": "78"})).unwrap();
        assert!(quiet.added.is_empty() && quiet.next_page.is_none());
        assert!(parse_history(&json!({})).is_err());
    }

    #[test]
    fn a_message_is_read_from_its_metadata() {
        let got = parse_message(&json!({
            "id": "a",
            "labelIds": ["INBOX", "UNREAD"],
            "internalDate": "1796726400500",
            "payload": {"headers": [
                {"name": "FROM", "value": "Priya <p@example.com>"},
                {"name": "subject", "value": "Hello"}
            ]}
        }))
        .unwrap();
        assert_eq!(got.id, "a");
        assert_eq!(got.labels, ["INBOX", "UNREAD"]);
        assert_eq!(got.from, "Priya <p@example.com>");
        assert_eq!(got.subject, "Hello");
        assert_eq!(got.arrived, 1_796_726_400);
        let bare = parse_message(&json!({"id": "b"})).unwrap();
        assert!(bare.from.is_empty() && bare.subject.is_empty() && bare.labels.is_empty());
    }

    /// A stand-in Google on loopback: answers in order, and keeps the request lines.
    fn google(answers: Vec<(u16, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                }
                reader.read_exact(&mut vec![0; length]).unwrap();
                log.lock().unwrap().push(first.trim().to_string());
                write!(
                    reader.get_mut(),
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        (address, asked)
    }

    fn client(address: &str) -> Http {
        let credentials = Credentials {
            client_id: "i".into(),
            client_secret: "s".into(),
            refresh_token: "r".into(),
        };
        Http::at(credentials, address, &format!("{address}/token"))
    }

    const TOKEN: (u16, &str) = (200, r#"{"access_token":"t"}"#);

    #[test]
    fn a_refused_token_is_fetched_again_once() {
        let (address, asked) = google(vec![
            TOKEN,
            (401, "{}"),
            TOKEN,
            (200, r#"{"historyId":"5"}"#),
        ]);
        assert_eq!(client(&address).current_history_id().unwrap(), "5");
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 4);
        assert!(asked[3].starts_with("GET /profile "), "{asked:?}");
    }

    #[test]
    fn a_revoked_sign_in_is_told_apart_from_trouble() {
        let (address, _) = google(vec![(400, r#"{"error":"invalid_grant"}"#)]);
        let got = client(&address).current_history_id();
        assert!(matches!(got, Err(Error::SignInExpired)));
        let (address, _) = google(vec![TOKEN, (500, "{}")]);
        let got = client(&address).current_history_id();
        assert!(matches!(got, Err(Error::Other(_))));
    }

    #[test]
    fn missing_things_mean_what_they_should() {
        let (address, asked) = google(vec![TOKEN, (404, "{}"), (404, "{}")]);
        let gmail = client(&address);
        assert!(matches!(
            gmail.history("9", Some("p2")),
            Err(Error::CursorExpired)
        ));
        assert!(gmail.message("abc").unwrap().is_none());
        let asked = asked.lock().unwrap();
        assert!(
            asked[1].starts_with("GET /history?startHistoryId=9&maxResults=500&pageToken=p2 "),
            "{asked:?}"
        );
        assert!(
            asked[2].starts_with(
                "GET /messages/abc?format=metadata&metadataHeaders=From&metadataHeaders=Subject "
            ),
            "{asked:?}"
        );
    }
}
