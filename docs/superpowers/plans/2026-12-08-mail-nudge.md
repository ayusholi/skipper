# Mail Nudge Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** When mail sits unseen while the user works, the brain sends a nudge and the robot flies to the pointer, taps, says who it's from and goes home.

**Architecture:** A new `BrainCommand::Nudge { text }` (protocol v4). The brain keeps an in-memory `MailWatch` and sends at 2 min and once more 10 min later, only to an active, not-quiet, not-fullscreen body. The body samples the pointer on each idle reading, picks a spot beside it (or the bottom middle when the pointer is stale), and flies there with the existing `Flight`, now with a variable stay that a click cuts short.

**Tech Stack:** Rust workspace: `skipper-protocol`, `skipper-brain` (FakeClock tests), `skipper` body (x11rb, existing `Flight`, `arm::Move::Tap`). No new crates.

**Spec:** `docs/superpowers/specs/2026-12-08-mail-nudge-design.md`

## Global Constraints

- No new crates. `cargo test` and `cargo clippy --workspace --all-targets` clean after each task.
- Times: first nudge 120 s after the watch starts; second 600 s after the first; never a third per watch; stay 10 s; pointer stale after 30 s unmoved while idle < 5 s.
- No nudge when the body is quiet (quiet hours or stand down), fullscreen, or away (`device.away` or last active over 60 s ago). The robot never takes focus.
- Errors are logged and never panic the robot or the brain.
- Quip lines: 5–8 per sass level, ≤ 90 chars, ASCII, no `!`, deadpan; each contains `{mail}`; no emoji, slang or references.

## Review Focus

1. Mail told (click) between the brain sending a nudge and the robot arriving: the click must still bring him home and show the mail (Task 4 manual check; `come_home` test in Task 3).
2. Mail read elsewhere (all gone) before 2 min: no nudge (Task 2 test `gone_mail_is_not_nudged`).
3. Brain restart with mail waiting: a fresh 2 minutes once a body connects, not an instant nudge (Task 2 test `waiting_mail_at_connect_starts_the_count`).
4. Pointer on another monitor than his home: the spot is clamped onto that monitor (Task 3 test `spot_stays_on_the_pointers_monitor`).
5. Click during the flight out (before arrival): he turns round and goes home; the click still reaches the brain (Task 4 manual check).

---

### Task 1: The nudge message

**Files:** Modify `crates/skipper-protocol/src/message.rs`, `crates/skipper-protocol/tests/wire.rs`.

**Interfaces:** Produces `BrainCommand::Nudge { text: String }` (serde tag `"nudge"`), `PROTOCOL_VERSION = 4`.

- [ ] **Step 1: Failing test** — in `wire.rs` add a `("nudge", Nudge { text: "Mail from A: b.".into() })` round-trip case beside `"mail"`, add `BrainCommand::Nudge { .. } => 8` to the exhaustive match, and change `assert_eq!(brain.len(), 8)` to `9`.
- [ ] **Step 2:** `cargo test -p skipper-protocol` → compile error (no `Nudge`).
- [ ] **Step 3:** Add the variant (doc: "Come and tap the user: unseen mail. `text` is said on arrival.") and bump the version. Make the body and brain compile: body `obey` arm `BrainCommand::Nudge { .. } => {}` for now (Task 4 fills it).
- [ ] **Step 4:** `cargo test` → all pass.
- [ ] **Step 5:** Commit `feat: nudge message (protocol 4)`.

---

### Task 2: The brain decides when

**Files:** Modify `crates/skipper-brain/src/mind/mod.rs`, `src/mind/tests.rs`, `src/persona/event.rs`, `src/persona/bank.rs` (placeholder test tables), `assets/quips.toml`.

**Interfaces:**
- Consumes: `BrainCommand::Nudge`.
- Produces: `Event::MailNudge => "mail_nudge"` with placeholder `mail` (required in every line); `sound_for(MailNudge) = Chirp`.
- In `Mind`: field `mail_watch: Option<MailWatch>`, `struct MailWatch { since: Timestamp, sent: u8, last: Timestamp }`; `fn nudge_mail(&mut self, out: &mut Vec<Out>)` called from `tick`.
- Start: in `mail_checked` when `added > 0` (fresh watch); in `connected` when mail is waiting and `mail_watch.is_none()`. Drop: in `tell_mail`, and in `mail_checked` when nothing is waiting.
- Due: `sent == 0 && now - since >= 120 s` or `sent == 1 && now - last >= 600 s`. Target: `last_used_body()`; held (stays due) if `is_quiet`, `fullscreen`, `away`, or last active over 60 s ago. Line: `say(body, Event::MailNudge, &[("mail", &announcement(newest, others))], Delivery::default(), ...)` but emitted as `BrainCommand::Nudge { text }` rather than `Say` (factor the line lookup out of `say` into `fn line(&mut self, event, vars) -> Option<String>`).

- [ ] **Step 1: Failing tests** in `mind/tests.rs` (helper `fn nudges(c: &[BrainCommand]) -> Vec<String>` collecting `Nudge` texts):

```rust
#[test]
fn unseen_mail_nudges_at_two_minutes_while_working() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    assert!(nudges(&r.work(1)).is_empty());
    let n = nudges(&r.work(2));
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(n[0].contains("Priya Rao") && n[0].contains("Invoice for November"), "{n:?}");
}

#[test]
fn second_nudge_after_ten_more_minutes_and_never_a_third() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    assert_eq!(nudges(&r.work(3)).len(), 1);
    assert!(nudges(&r.work(9)).is_empty());
    assert_eq!(nudges(&r.work(2)).len(), 1);
    assert!(nudges(&r.work(30)).is_empty());
}

#[test]
fn new_mail_starts_the_count_again() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    r.work(15);
    r.checked(found(vec![mail("a", "Sam", "Lunch?", 900)], &[]));
    assert_eq!(nudges(&r.work(3)).len(), 1);
}

#[test]
fn no_nudge_when_away_quiet_or_fullscreen_but_it_stays_due() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    r.send(BodyEvent::UserIdle { seconds: 600 });
    assert!(nudges(&r.pass(5)).is_empty(), "away");
    r.send(BodyEvent::QuietChanged { quiet: true });
    assert!(nudges(&r.work(2)).is_empty(), "stand down");
    r.send(BodyEvent::QuietChanged { quiet: false });
    r.send(BodyEvent::FullscreenChanged { fullscreen: true });
    assert!(nudges(&r.work(2)).is_empty(), "fullscreen");
    r.send(BodyEvent::FullscreenChanged { fullscreen: false });
    assert_eq!(nudges(&r.work(1)).len(), 1, "due as soon as allowed");
}

#[test]
fn no_nudge_in_quiet_hours() {
    let mut r = rig(23, 30); // inside the default quiet hours
    r.checked(found(vec![invoice()], &[]));
    assert!(nudges(&r.work(5)).is_empty());
}

#[test]
fn a_click_stops_the_nudges() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    r.work(1);
    r.click();
    assert!(nudges(&r.work(20)).is_empty());
}

#[test]
fn gone_mail_is_not_nudged() {
    let mut r = rig(10, 0);
    r.checked(found(vec![invoice()], &[]));
    r.checked(found(vec![], &["inv"]));
    assert!(nudges(&r.work(5)).is_empty());
}

#[test]
fn waiting_mail_at_connect_starts_the_count() {
    // Same database, new brain: mail is waiting when the body connects.
    // (Build with the file-backed pattern of `a_body_that_connects_later_sees_waiting_mail_silently`.)
    // Assert: no nudge in the first minute of work, one by minute 3.
}
```

Check the default quiet hours in `Settings::default()` before relying on 23:30; pick a time inside them. In `bank.rs` tests add `Event::MailNudge => &["mail"]` and require `"{mail}"`.

- [ ] **Step 2:** `cargo test -p skipper-brain` → compile errors (no `Event::MailNudge`, no `Nudge` emitted).
- [ ] **Step 3:** Implement as in Interfaces. Add `[mail_nudge]` to `quips.toml`, sass0–sass3, 5 lines each, every line `{mail}` first then a short close, e.g. sass0 `"{mail} Click me when you have a moment."`, sass3 `"{mail} Two minutes unread. Click me."`. Log `decided`/`held` the way other nudges do so `recent_log` explains it.
- [ ] **Step 4:** `cargo test -p skipper-brain` → all pass.
- [ ] **Step 5:** Commit `feat: the brain nudges about unseen mail`.

---

### Task 3: Where to go, and a stay that can be cut short (pure, body)

**Files:** Modify `crates/skipper/src/window/flight.rs`; create `crates/skipper/src/app/nudge.rs` (pure fns + tests; declared `mod nudge;` in `app.rs`).

**Interfaces:**
- `Flight` gets a `stay: Duration` field. `Flight::new` keeps `stay = PRESS` (closing unchanged). New `Flight::staying(now, home, target, stay) -> Flight` and `fn come_home(&mut self, now: Instant)` (ends the stay now, or flies back from where it is if still going out: set `target` to the current position and the home leg to start now). The `Phase::Press` name stays (the stay).
- `pub(super) struct PointerWatch { at: Option<(i32, i32)>, moved: Option<Instant> }` with `fn saw(&mut self, now: Instant, at: Option<(i32, i32)>)` and `fn known(&self, now: Instant, idle: Duration) -> Option<(i32, i32)>` — `None` when never seen, or when `idle < 5 s` and unmoved for ≥ 30 s.
- `pub(super) fn nudge_spot(pointer: Option<(i32, i32)>, size: (i32, i32), scale: f32, area: Rect, monitors: &[Rect]) -> ((i32, i32), Side)` — with a pointer: robot to its right, left arm, so the left hand's tap point (from `arm::joints` at the tap's reach, about (4, 104) logical) is 8 logical px right of the pointer; if that doesn't fit on the pointer's monitor, mirror to its left with the right arm. Clamp with `clamp_to_screen`. No pointer: bottom middle of `area` (`area.x + (area.w - size.0)/2`, `area.y + area.h - size.1`), `Side::Left`.

- [ ] **Step 1: Failing tests**

```rust
// flight.rs
#[test]
fn a_long_stay_ends_early_when_called_home() {
    let t0 = Instant::now();
    let mut f = Flight::staying(t0, (1000, 800), (200, 100), Duration::from_secs(10));
    assert_eq!(f.frame(t0 + Duration::from_secs(5)).phase, Phase::Press);
    f.come_home(t0 + Duration::from_secs(5));
    assert_eq!(f.frame(t0 + Duration::from_millis(5100)).phase, Phase::Home);
    assert_eq!(f.frame(t0 + Duration::from_secs(6)).phase, Phase::Done);
}

#[test]
fn called_home_on_the_way_out_turns_round() {
    let t0 = Instant::now();
    let mut f = Flight::staying(t0, (1000, 800), (200, 100), Duration::from_secs(10));
    let mid = f.frame(t0 + Duration::from_millis(300)).at;
    f.come_home(t0 + Duration::from_millis(300));
    let next = f.frame(t0 + Duration::from_millis(310));
    assert_eq!(next.phase, Phase::Home);
    assert!((next.at.0 - mid.0).abs() < 30, "{mid:?} {next:?}");
    assert_eq!(f.frame(t0 + Duration::from_millis(300) + LEG).phase, Phase::Done);
}

// nudge.rs
#[test]
fn stale_pointer_is_unknown() {
    let t0 = Instant::now();
    let mut w = PointerWatch::default();
    assert_eq!(w.known(t0, Duration::ZERO), None);
    w.saw(t0, Some((500, 500)));
    assert_eq!(w.known(t0 + Duration::from_secs(10), Duration::ZERO), Some((500, 500)));
    w.saw(t0 + Duration::from_secs(31), Some((500, 500)));
    assert_eq!(w.known(t0 + Duration::from_secs(31), Duration::from_secs(1)), None);
    // Idle and still: the pointer is where it was left.
    assert_eq!(w.known(t0 + Duration::from_secs(31), Duration::from_secs(20)), Some((500, 500)));
    w.saw(t0 + Duration::from_secs(32), Some((600, 500)));
    assert_eq!(w.known(t0 + Duration::from_secs(32), Duration::ZERO), Some((600, 500)));
}

#[test]
fn spot_is_beside_the_pointer() {
    let m = Rect::new(0, 0, 1920, 1080);
    let ((x, y), side) = nudge_spot(Some((800, 500)), (120, 120), 1.0, m, &[m]);
    assert_eq!(side, Side::Left);
    assert!(x > 800 && x < 820 && (380..=420).contains(&y), "{x},{y}");
}

#[test]
fn spot_flips_at_the_right_edge() {
    let m = Rect::new(0, 0, 1920, 1080);
    let ((x, _), side) = nudge_spot(Some((1900, 500)), (120, 120), 1.0, m, &[m]);
    assert_eq!(side, Side::Right);
    assert!(x + 120 <= 1900, "{x}");
}

#[test]
fn spot_stays_on_the_pointers_monitor() {
    let (a, b) = (Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 2560, 1440));
    let ((x, y), _) = nudge_spot(Some((2000, 20)), (240, 240), 2.0, a, &[a, b]);
    assert!(b.x <= x && x + 240 <= b.x + b.w && y >= 0, "{x},{y}");
}

#[test]
fn no_pointer_means_bottom_middle() {
    let area = Rect::new(0, 32, 1920, 1048);
    let ((x, y), side) = nudge_spot(None, (120, 120), 1.0, area, &[Rect::new(0, 0, 1920, 1080)]);
    assert_eq!((x, y, side), (900, 960, Side::Left));
}
```

- [ ] **Step 2:** `cargo test -p skipper flight:: nudge::` → compile errors.
- [ ] **Step 3:** Implement as in Interfaces.
- [ ] **Step 4:** `cargo test -p skipper` → all pass (the existing flight tests unchanged).
- [ ] **Step 5:** Commit `feat: where a nudge goes, and a stay that ends on a click`.

---

### Task 4: The robot comes over

**Files:** Modify `crates/skipper/src/app.rs`, `app/brain.rs`, `app/nudge.rs`, `render/arm.rs` (drop `allow(dead_code)` on `Tap`).

**Interfaces:**
- Consumes: Task 3's `Flight::staying`, `come_home`, `PointerWatch`, `nudge_spot`; `Move::Tap`; `App::gesture`.
- `App` fields: `pointer: PointerWatch`, `last_idle: Duration`, `visit: Option<Visit>`; `struct Visit { flight: Flight, phase: Phase, side: Side, text: String }` in `nudge.rs`.
- `fn start_visit(&mut self, text: String)` (from `obey` on `Nudge`): skipped with a `log!` when `hidden`, `silenced()`, `trip`/`visit` already set, `drag` set, or `showing_question()` (make it `pub(super)`). Target from `nudge_spot(self.pointer.known(now, self.last_idle), size, scale, robot_area(..), &x11.monitors())`; stay 10 s; `beep(Cue::Flying)`.
- `fn advance_visit(&mut self, event_loop, now) -> Option<Instant>`: like `advance_trip` (move the overlay, tilt, `drawn_key = None`); on entering `Phase::Press`: `gesture(Move::Tap, side, true)`, then `say(event_loop, &text, true)` and set the bubble's life to `Lifetime::lasting(now, 10 s)`; on `Done`: clear `visit`. Wakes every `FLIGHT_STEP`. Hidden mid-visit: jump home (`robot.at = home`, clear the visit).
- `UserEvent::Idle(idle)`: `self.last_idle = idle; self.pointer.saw(Instant::now(), self.x11.as_ref().and_then(|x| x.pointer()).map(|(p, _)| p))`.
- Clicks: `on_mouse` lets clicks through during a visit; `toggle_bubble`, when `visit` is set, calls `visit.flight.come_home(now)` before its usual work (so the click still reaches the brain and the mail is told). A drag during a visit is ignored (no drag start while `visit` is set).
- `about_to_wait`: include the visit's wake; treat `visit.is_some()` like `trip.is_some()` for the frame step.

- [ ] **Step 1: Failing test** in `app/nudge.rs`: a pure `fn visit_skipped(hidden: bool, silenced: bool, busy: bool, dragging: bool, asking: bool) -> Option<&'static str>` returning the reason, with a test that each flag alone skips and all-false is `None`. Run → compile error.
- [ ] **Step 2:** Implement the helper and the wiring above.
- [ ] **Step 3:** `cargo test && cargo clippy --workspace --all-targets` → all pass, no warnings.
- [ ] **Step 4: By hand** (`./install.sh`, `skipper --sleep`, `skipper`): send yourself mail, keep working over an X11 app (e.g. a terminal) and over Firefox; after 2 minutes he flies to the pointer (or bottom middle over Firefox), taps, shows the line; click him: he goes home and tells the mail. Repeat without clicking: he leaves after 10 s; 10 minutes later he comes once more; then never again.
- [ ] **Step 5:** Commit `feat: he comes over and taps you about unseen mail`.
