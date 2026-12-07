# System Reactions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Skipper reacts to battery, charger, Wi-Fi, Bluetooth and airplane-mode changes with expressions and occasional quips.
**Architecture:** background thread polls sysfs every 2 s → pure `diff` → events sent to the winit loop as user events → `reactions` maps to expression/quip → Animator/bubble.
**Tech Stack:** existing crates only.
**Spec:** `docs/superpowers/specs/2026-12-07-system-reactions-design.md`

## Global Constraints
- No new dependencies. Poll interval 2 s. Low ≤20 %, critical ≤10 % (only when not on power).
- Idle CPU stays well under 1 %.
- Quips original, ≤70 chars; `{n}` is replaced with battery %.
- Face drawing lives in `render/face.rs`; every expression is an `Expression` variant.

## Review Focus
1. Missing sysfs entries (desktop without battery / BT) → those fields `None`, no events, no crash. Test: `snapshot_without_battery_or_radios`.
2. Battery hovering at 20↔21 % → no repeated Low events. Test: `low_battery_has_hysteresis`.
3. Airplane mode toggle → one Airplane event, not Wi-Fi/BT spam. Test: `airplane_suppresses_radio_events`.
4. Startup with already-low battery → mood applied, no quip burst. Test: `first_snapshot_emits_nothing`.
5. Event arrives while user's bubble is open → quip replaces it, Talking still wins on click. Test: `talking_beats_reaction_beats_mood`.

### Task 7: sysfs snapshot, diff, watcher
**Files:** `src/system.rs`, `src/main.rs` (EventLoop with user events).
**Produces:** `Snapshot { battery: Option<u8>, charging_status: Option<String>, on_power: Option<bool>, wifi_radio: Option<bool>, wifi_link: Option<bool>, bt_radio: Option<bool>, bt_devices: Option<usize> }`; `read_snapshot(root: &Path) -> Snapshot`; `SystemEvent` enum; `diff(prev: &Snapshot, next: &Snapshot) -> Vec<SystemEvent>`; `battery_mood(&Snapshot) -> Option<BatteryMood>`; `spawn_watcher(root, interval, send: impl Fn(Snapshot, Vec<SystemEvent>))`.
- [ ] Tests: fixture tree read; each event; hysteresis; airplane suppression; radio-off suppresses link-lost; first snapshot no events. RED → implement → GREEN.

### Task 8: expressions and icons
**Files:** `src/render/paint.rs`, `src/render/face.rs`, `src/render/robot.rs`, `src/animation.rs` (Expression variants).
**Produces:** `Expression::{Smug, Talking, Charged, Startled, Tired, Panic, Happy, Dizzy, Notice(Icon)}`, `Icon::{BatteryFull, BatteryLow, Wifi, WifiOff, Bluetooth, BluetoothOff, Plane}`; `face::draw_face(pm, pose, ts)`.
- [ ] Test `every_expression_is_distinct` (pairwise different pixels). Contact-sheet PNG (ignored test) eyeballed.

### Task 9: reactions + animator priority
**Files:** `src/reactions.rs`, `src/animation.rs`.
**Produces:** `reaction_for(event, battery: Option<u8>, rng) -> Reaction { expression, duration, quip: Option<String> }`; `Animator::react(now, Expression, Duration)`, `Animator::set_mood(Option<Expression>)`; Startled jump and Panic shake applied in `pose()`.
- [ ] Tests: quip policy per event, `{n}` substitution, `talking_beats_reaction_beats_mood`, reaction expires.

### Task 10: wire into app + demo mode
**Files:** `src/app.rs`, `src/main.rs`.
- [ ] `UserEvent::System(Snapshot, Vec<SystemEvent>)`; mood from `battery_mood`; reactions → animator + bubble (`open_bubble_with(line)`).
- [ ] `skipper --demo`: cycles every reaction every 4 s.
- [ ] Manual check list for the user.
