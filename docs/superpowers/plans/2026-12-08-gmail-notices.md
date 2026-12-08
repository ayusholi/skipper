# Gmail Notices Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** New Primary mail puts an envelope on Skipper's face with one sound; clicking him says who it is from and the subject.

**Architecture:** The brain polls the Gmail history API, keeps waiting mail in SQLite and lets `Mind` decide what bodies hear. A new `BrainCommand::Mail` drives an envelope face in the body; the existing `RobotClicked` and a sticky `Say` do the telling.

**Tech Stack:** Existing workspace; new in the brain only: `ureq = { version = "3.6", features = ["json"] }`, `sha2 = "0.11"`, `base64 = "0.23"`, `percent-encoding = "2.3"`. Check each API in Context7 before use.

**Spec:** `docs/superpowers/specs/2026-12-08-gmail-notice-design.md`

## Global Constraints
- Off unless `[gmail] enabled = true` in `brain.toml`.
- Scope is exactly `https://www.googleapis.com/auth/gmail.metadata`.
- Sender, subject, tokens and client secret never appear in logs, errors or config.
- Secrets live in the keyring (service `skipper`, user `gmail`) or environment variables.
- A Gmail failure or panic must not stop the brain or the robot.
- The brain must not assume a desktop.
- No test touches the network or the real keyring.
- Skipper's words are plain; no emoji, no jokes around a subject line.
- Work on a branch `gmail-notices`, not `main`.

## Review Focus
1. Encoded (`=?UTF-8?B?…?=`), non-Latin or emoji headers: readable text, no control characters, no panic on cutting (Task 2).
2. `From` with no name, or a quoted name containing a comma: a sensible sender (Task 2).
3. A large backlog over several history pages: all pages read, one sound (Tasks 2 and 3).
4. A message deleted between the history call and its fetch: skipped, the rest still arrive (Task 2).
5. Sign-in expiring while no robot is connected: he still says so when one connects (Task 3).

---

### Task 1: Protocol command, envelope face and arrival sound

**Files:**
- Modify: `crates/skipper-protocol/src/message.rs`, `src/lib.rs` (doc example), `tests/wire.rs`
- Modify: `crates/skipper/src/render/animation.rs`, `render/face.rs`, `sound/cues.rs`, `app.rs`, `app/brain.rs`, `link/tests.rs`
- Modify: `crates/skipper-brain/tests/server.rs` (hard-coded version 2)

**Interfaces:**
- Produces: `BrainCommand::Mail { waiting: bool, chime: bool }` (wire type `mail`), `PROTOCOL_VERSION = 3`, `Expression::Mail`, `Cue::Mail`.

- [ ] **Step 1: Write failing tests**
  - `wire.rs`: add `("mail", Mail { waiting: true, chime: false })` to the brain command list.
  - `sound/cues.rs`:
    ```rust
    #[test]
    fn mail_has_one_sound_and_its_face_none() {
        assert_eq!(sound_for(Cue::Mail), Some(Sound::Trill));
        assert_eq!(sound_for(Cue::Mood(Expression::Mail)), None);
    }
    ```
  - `app.rs` tests, for a new pure function:
    ```rust
    #[test]
    fn what_the_face_shows_first() {
        use Expression::*;
        assert_eq!(lasting_face(true, true, true, Pleased), Alert);
        assert_eq!(lasting_face(false, true, true, Pleased), Mail);
        assert_eq!(lasting_face(false, false, true, Pleased), Sleeping);
        assert_eq!(lasting_face(false, false, false, Pleased), Pleased);
    }
    ```
- [ ] **Step 2:** `cargo test` — expected: does not compile (`Mail` unknown).
- [ ] **Step 3: Implement**
  - Add the variant, bump the version, and update every literal `"protocol_version":2` to 3.
  - `Expression::Mail`: add to `ALL` (now 16), not to `MOODS`. In `face.rs`, two items: a mint envelope (rows 1-10, same art style as `BATTERY`) and `SMILE`.
  - `fn lasting_face(ringing: bool, mail: bool, quiet: bool, mood: Expression) -> Expression` in `app.rs`; `apply_mood` uses it with a new `App.mail: bool`.
  - `apply_mood` makes no mood sound when the face being left is `Mail`.
  - `obey`: `Mail { waiting, chime }` sets `self.mail`, calls `apply_mood`, then `self.beep(Cue::Mail)` if `chime` (so `audible()` applies).
  - `LinkEvent::Online` sets `self.mail = false` and applies the mood; the brain resends if mail waits. Going offline leaves the envelope.
- [ ] **Step 4:** `cargo test && cargo clippy --workspace --all-targets` — all pass, including the existing three-items face test.
- [ ] **Step 5:** `SKIPPER_PREVIEW` face contact sheet (the ignored test in `face.rs`); look at the picture and check the envelope reads as an envelope.
- [ ] **Step 6:** Commit `feat: envelope face and mail command`.

### Task 2: Gmail checking (pure logic, no network)

**Files:**
- Create: `crates/skipper-brain/src/gmail/mod.rs`, `gmail/check.rs`, `gmail/headers.rs`
- Modify: `crates/skipper-brain/src/lib.rs` (`pub mod gmail;`), `Cargo.toml` (`base64`)

**Interfaces** (types in `gmail/mod.rs`):
```rust
pub enum Error { CursorExpired, SignInExpired, Other(String) }
pub struct Message { pub id: String, pub labels: Vec<String>, pub from: String, pub subject: String, pub arrived: i64 }
pub struct HistoryPage { pub added: Vec<String>, pub touched: Vec<String>, pub next_page: Option<String>, pub history_id: String }
pub trait Api {
    fn current_history_id(&self) -> Result<String, Error>;
    fn history(&self, start: &str, page: Option<&str>) -> Result<HistoryPage, Error>;
    /// `Ok(None)`: the message no longer exists.
    fn message(&self, id: &str) -> Result<Option<Message>, Error>;
}
pub struct Mail { pub id: String, pub sender: String, pub subject: String, pub arrived: i64 }
pub struct Check { pub arrived: Vec<Mail>, pub gone: Vec<String>, pub cursor: String }
```
- `check.rs`: `pub fn check(api: &dyn Api, cursor: Option<&str>, waiting: &HashSet<String>) -> Result<Check, Error>`
- `headers.rs`: `pub fn sender(from: &str) -> String`, `pub fn subject(raw: &str) -> String`

`touched` holds ids with labels added or removed, or deleted.

- [ ] **Step 1: Write failing tests** with a `Fake` implementing `Api` from vectors and maps.
  - `no_cursor_takes_the_current_one_and_announces_nothing`
  - `only_unread_primary_inbox_mail_arrives`: ids labelled `[INBOX, UNREAD]` and `[INBOX, UNREAD, CATEGORY_PERSONAL]` arrive; each of `CATEGORY_PROMOTIONS`, `_SOCIAL`, `_UPDATES`, `_FORUMS`, a read one and a non-inbox one do not.
  - `an_expired_cursor_starts_again`: `history` returns `CursorExpired` → empty lists, cursor is the current one.
  - `every_page_is_read_and_ids_are_not_repeated`
  - `a_vanished_message_is_skipped`: `message` gives `None` for one of two → the other arrives.
  - `waiting_mail_read_or_deleted_elsewhere_is_gone`: touched, waiting id that is now read or `None` is in `gone`; still-unread one is not.
  - `other_errors_leave_the_cursor_alone`: a failing `message` returns `Err`, so the caller retries from the same cursor.
  - Headers:
    ```rust
    assert_eq!(sender("Priya Rao <priya@example.com>"), "Priya Rao");
    assert_eq!(sender("\"Rao, Priya\" <priya@example.com>"), "Rao, Priya");
    assert_eq!(sender("<priya@example.com>"), "priya@example.com");
    assert_eq!(sender("priya@example.com"), "priya@example.com");
    assert_eq!(sender(""), "an unknown sender");
    assert_eq!(subject(""), "(no subject)");
    assert_eq!(subject("=?UTF-8?B?SMOp?="), "Hé");
    assert_eq!(subject("=?utf-8?Q?H=C3=A9_you?="), "Hé you");
    assert_eq!(subject("a\r\n\tb"), "a b");
    assert_eq!(subject(&"é".repeat(200)), format!("{}...", "é".repeat(117)));
    assert_eq!(sender(&"n".repeat(60)), format!("{}...", "n".repeat(37)));
    ```
- [ ] **Step 2:** `cargo test -p skipper-brain gmail` — expected FAIL.
- [ ] **Step 3: Implement.** Subjects are cut to 120 characters and senders to 40, counting characters. Collapse whitespace and control characters. A malformed encoded word is kept as written.
- [ ] **Step 4:** Same command — PASS.
- [ ] **Step 5:** Commit `feat: work out which mail is new`.

### Task 3: The mind holds and tells mail

**Files:**
- Create: `crates/skipper-brain/migrations/0003_mail.sql`, `src/mail.rs` (table access)
- Modify: `src/db.rs` (list the migration), `src/lib.rs`, `src/mind/mod.rs`, `src/mind/tests.rs`

**Interfaces:**
- Consumes: `gmail::{Mail, Check}`, `BrainCommand::Mail`.
- Schema: `mail (id TEXT PRIMARY KEY, sender TEXT NOT NULL, subject TEXT NOT NULL, arrived INTEGER NOT NULL)`. Cursor is `meta` key `gmail_history_id`.
- `mail.rs`: `add(db, &Mail) -> rusqlite::Result<bool>` (false if already there), `remove`, `all` (newest first), `clear` (rows and cursor).
- `Mind`: `pub fn mail_state(&self) -> (Option<String>, HashSet<String>)`, `pub fn mail_checked(&mut self, check: Check) -> Vec<Out>`, `pub fn mail_signin_expired(&mut self) -> Vec<Out>`.

- [ ] **Step 1: Write failing tests** (use `rig`, `lines`; a helper `check(&["a"])` builds a `Check`).
  - `new_mail_shows_and_chimes_once`: three mails in one check → exactly one `Mail { waiting: true, chime: true }`; a second check with new mail chimes again; the same ids again produce nothing.
  - `quiet_stand_down_and_fullscreen_show_without_a_chime`: `rig(23, 30)`, `QuietChanged`, `FullscreenChanged` each give `chime: false`, and nothing chimes later.
  - `a_click_says_who_and_what_then_clears`: one line exactly `"Mail from Priya Rao: Invoice for November."`, `sticky: true`, `sound: None`, `id: None`, followed by `Mail { waiting: false, chime: false }`; the next click is an ordinary quip or nothing.
  - `several_name_the_newest`: `"Mail from Priya Rao: Invoice for November. And 2 more."`
  - `a_subject_ending_in_punctuation_gets_no_extra_stop`: `"Mail from Sam: Lunch?"`
  - `mail_gone_elsewhere_clears_the_envelope`: `gone` for the only mail → `Mail { waiting: false, chime: false }`.
  - `a_body_that_connects_later_sees_waiting_mail_silently`, including a new `Mind` on the same database file.
  - `expired_signin_is_said_once_even_if_nobody_was_there`: call with the body disconnected, then connect → exactly one sticky `"Gmail sign-in expired. Run skipper-brain gmail connect."`; reconnecting does not repeat it.
  - `sender_and_subject_are_never_logged`: after arrival and click, no `recent_log()` line contains either.
- [ ] **Step 2:** `cargo test -p skipper-brain mind` — expected FAIL.
- [ ] **Step 3: Implement.** `RobotClicked` checks waiting mail before `react`. `connected` sends `Mail { waiting: true, chime: false }` only if mail waits. Chime is `!is_quiet(body) && !fullscreen`. `mail_checked` saves rows and cursor in one transaction. Database errors go through `ok()`.
- [ ] **Step 4:** `cargo test -p skipper-brain` — PASS (update the schema count in any test that pins it).
- [ ] **Step 5:** Commit `feat: the brain keeps and announces new mail`.

### Task 4: Sign-in, the real API, the watcher and docs

**Files:**
- Create: `src/gmail/auth.rs`, `gmail/http.rs`, `gmail/watch.rs`
- Modify: `src/config.rs`, `src/main.rs`, `src/server.rs`, `Cargo.toml`, `README.md`, `.gitignore` (add `client_secret*.json`)

**Interfaces:**
- Consumes: `Api`, `check`, the three `Mind` methods, `token::SecretStore`.
- `config.rs`: `pub gmail: Gmail { enabled: bool /* false */, check_seconds: u32 /* 60 */ }`, the last field so TOML tables stay at the end.
- `auth.rs`: `struct Credentials { client_id, client_secret, refresh_token }` (serde, kept as one JSON secret; no `Debug`); `load(store: &dyn SecretStore, env: impl Fn(&str) -> Option<String>) -> Result<Option<Credentials>, String>`; `connect(client_file: &Path) -> Result<Credentials, String>`; `disconnect()`. Env names: `SKIPPER_GMAIL_CLIENT_ID`, `SKIPPER_GMAIL_CLIENT_SECRET`, `SKIPPER_GMAIL_REFRESH_TOKEN`.
- Pure helpers: `read_client(json: &str)`, `challenge(verifier: &str) -> String`, `sign_in_url(client_id, redirect, state, challenge) -> String`, `code_from(request_line: &str, state: &str) -> Result<String, String>`.
- `http.rs`: `pub struct Http` implementing `Api`; `pub fn parse_history(&Value) -> Result<HistoryPage, Error>`, `pub fn parse_message(&Value) -> Result<Message, Error>`.
- `server.rs`: public `State::mail_state`, `State::mail_checked`, `State::mail_signin_expired`, going through `think`.
- `watch.rs`: `pub async fn watch(state: Arc<State>, api: Arc<dyn Api + Send + Sync>, every: Duration)`; `fn delay(every: Duration, failures: u32) -> Duration`.

- [ ] **Step 1: Write failing tests**
  - Config: a file without `[gmail]` loads as disabled; a new file contains `enabled = false`.
  - `assert_eq!(challenge("skipper-test-verifier-0123456789-abcdefghijk"), "oaOP7KwzPO-bXUliPy_xCr45cs5Vm2cNFJk5B-01N9I");`
  - `sign_in_url` contains the metadata scope, `code_challenge_method=S256`, `access_type=offline`, `prompt=consent`, `state`, and no client secret.
  - `code_from`: right state gives the code; wrong or missing state and `error=access_denied` are errors.
  - `load`: keyring first, then all three env variables, partial env is `Ok(None)`.
  - `parse_history` / `parse_message` on small JSON fixtures: `messagesAdded` → `added`; `labelsAdded`, `labelsRemoved`, `messagesDeleted` → `touched`; headers matched case-insensitively; `internalDate` milliseconds → seconds.
  - `delay(60 s, 0) == 60 s`, grows by doubling, never over 15 minutes.
  - `watch` with a fake `Api` under paused tokio time: `SignInExpired` ends the loop; a panic or `Other` in one check does not.
- [ ] **Step 2:** `cargo test -p skipper-brain` — expected FAIL.
- [ ] **Step 3: Implement**
  - `connect`: listen on `127.0.0.1:0`, print the link (never log it), give up after 5 minutes, ignore requests without a code or error (favicon), exchange with PKCE at `https://oauth2.googleapis.com/token`, require a refresh token, then clear mail rows and cursor.
  - `disconnect`: revoke at `https://oauth2.googleapis.com/revoke`, delete the keyring entry even if revoking fails, clear mail and cursor, say to restart the brain.
  - `http.rs`: base `https://gmail.googleapis.com/gmail/v1/users/me`; `/profile`, `/history?startHistoryId=&maxResults=500&pageToken=`, `/messages/{id}?format=metadata&metadataHeaders=From&metadataHeaders=Subject`. 30 s timeout. Refresh the access token when missing or on 401 (once). History 404 → `CursorExpired`; message 404 → `None`; `invalid_grant` → `SignInExpired`.
  - `watch.rs`: each check in `spawn_blocking`, with no mind lock held during network calls; a minimum of 15 s.
  - `main.rs`: `skipper-brain gmail connect <file>` and `gmail disconnect` print their result and exit; load credentials before the runtime starts; spawn the watcher only if enabled and connected, otherwise one log line.
  - README: Cloud Console steps, the two commands, the config block, what is stored and how to switch off.
- [ ] **Step 4:** `cargo test && cargo clippy --workspace --all-targets` — PASS, no warnings.
- [ ] **Step 5:** Commit `feat: connect Gmail and watch for new mail`.

### Task 5: Try it for real (with the user)

- [ ] **Step 1:** `./install.sh`, then `skipper --sleep && skipper`.
- [ ] **Step 2:** The user runs `skipper-brain gmail connect ~/.local/share/skipper/gmail_client.json` and signs in.
- [ ] **Step 3:** Set `enabled = true` in `brain.toml`; `systemctl --user restart skipper-brain`.
- [ ] **Step 4:** The user sends themselves a mail. Expect within about 60 s: envelope and one sound. Click: sender and subject. Envelope gone.
- [ ] **Step 5:** Send another and read it elsewhere before clicking: the envelope goes. If a header shows raw or garbled, add it to the `headers.rs` tests and fix.
- [ ] **Step 6:** Check `~/.local/state/skipper/brain.log` holds no sender or subject, and idle CPU and RAM of both processes are still within the project limits.
