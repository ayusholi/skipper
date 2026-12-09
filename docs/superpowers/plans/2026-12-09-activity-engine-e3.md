# E3: Emotions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ten emotion activities (plus `grumble`) with new faces, effects and a `Thud`, mood feedback, sass-filtered picking, and the seven E1–E2 leftovers fixed.

**Architecture:** Brain: `activities.toml` gains `sass` ranges and `after` mood shifts, read by `persona/routine.rs` and applied in `mind/mod.rs`. Body: scripts gain an `effect` step and a `jolt` body field; `render/` gains five faces, a falling bolt, a spark burst and a thruster flicker; `app/` fixes landing and work-zone handling. No protocol change (stays v6).

**Tech Stack:** Rust workspace; body winit 0.30 / x11rb 0.14 / tiny-skia; brain tokio / axum / rusqlite / jiff. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-09-activity-engine-e3-design.md` (and the engine spec `docs/superpowers/specs/2026-12-09-activity-engine-design.md` for background). Read both.

## Global Constraints

- `cargo test` and `cargo clippy --workspace --all-targets` clean after every task (baseline: 540 tests pass).
- No new crates. `PROTOCOL_VERSION` stays 6.
- Idle CPU < 2%, RAM < 80 MB: new animations (tears, bolt, spark, thruster) only animate while shown; nothing polls.
- A bad script entry, unknown effect, sound or face name is logged and skipped, never a panic.
- Quiet hours / stand down: no sound, only `quiet_ok` activities.
- Brain time logic uses the fake `Clock` in tests.
- Text shown to the user (none expected here) follows CLAUDE.md's personality rules. No emoji.
- Code comments in the existing style: short, plain doc comments on their own items.
- Commit after each task; messages in `feat:`/`fix:` style, each ending with the line `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. A follow-up (`then`) must obey sass and quiet hours too — e.g. no `angry` as a follow-up at sass 0. (Task 1 test `follow_up_respects_sass`.)
2. Interrupted/skipped activities must not shift mood, and an `ActivityEnded` for an activity that isn't the one being performed must not either. (Task 2 tests.)
3. Brain restart with an empty or missing `activity_log` must start cleanly; rows older than cooldown must not block anything. (Task 2 test `history_reload_empty_db`.)
4. Crying face's tears animate only while `crying` is shown; any other face draws no tear pixels. (Task 4 test.)
5. A nudge visit or close trip that begins while he is mid-flight must end with him on the ground, also when fullscreen hides him in between. (Task 7 tests.)

---

### Task 1: Routine reads `sass` and `after`; sass filters picks and follow-ups

**Files:**
- Modify: `crates/skipper-brain/src/persona/routine.rs`
- Modify: `crates/skipper-brain/src/mind/mod.rs` (`situation()`, the follow-up branch in `activities()`)
- Test: tests module in `routine.rs`

**Interfaces:**
- Produces:
  - `Activity.sass: [u8; 2]` — `#[serde(default = "full_sass")]`, default `[0, 3]`; `from_str` rejects `min > max` or `max > 3` with an error naming the id.
  - `Activity.after: MoodShift` — `#[serde(default)]`; `pub struct MoodShift { energy, irritation, pride, concern: f32 }` (all default 0, `deny_unknown_fields`), with `pub fn levels(&self) -> Levels`.
  - `Situation.sass: u8`.
  - `pub fn Routine::fits(&self, a: &Activity, s: &Situation) -> bool` — quiet-hours rule plus sass range (no cooldown/history check). `allowed()` uses it.
- Consumes: `Levels` from `persona/mood.rs`.

- [ ] **Step 1: Write failing tests** in `routine.rs` tests: 
  - `sass_range_filters_picks`: catalogue with `a` (`sass = [2, 3]`) and `b` (`sass = [0, 1]`); at `sass: 0` picks ⊆ {b}; at `sass: 3` picks ⊆ {a}.
  - `sass_defaults_to_all_levels`: an entry without `sass` is picked at 0 and at 3.
  - `bad_sass_range_is_rejected`: `sass = [3, 1]` and `sass = [0, 4]` → `from_str` is `Err` containing the id.
  - `after_parses_and_defaults_to_zero`: `after = { pride = 0.2 }` → `levels().pride == 0.2`, others 0; missing `after` → all 0.
  - `follow_up_respects_sass`: `fits` is false for `a` at sass 0, true at sass 2; false for a non-`quiet_ok` entry when `quiet`.
  - Update the existing `Situation { .. }` builders in tests to add `sass: 3`.
- [ ] **Step 2:** `cargo test -p skipper-brain routine` → new tests fail to compile/fail.
- [ ] **Step 3: Implement** the fields, validation and `fits`; `situation()` sets `sass: self.sass()`; the follow-up branch in `activities()` replaces `.filter(|a| !situation.quiet || a.quiet_ok)` with `.filter(|a| self.routine.fits(a, &situation))` (borrow as needed).
- [ ] **Step 4:** `cargo test -p skipper-brain` → all pass; clippy clean.
- [ ] **Step 5: Commit** `feat: activities carry a sass range and a mood shift`.

### Task 2: Mood feedback on `Done`; history reloaded at start

**Files:**
- Modify: `crates/skipper-brain/src/persona/mod.rs` (new method)
- Modify: `crates/skipper-brain/src/mind/mod.rs` (`activity_ended`, `Mind::new`)
- Test: `crates/skipper-brain/src/mind/tests.rs`

**Interfaces:**
- Consumes: `Activity.after.levels()` (Task 1); `Routine::remember(id, at)`.
- Produces: `pub fn Persona::shift_mood(&mut self, change: Levels, now: Timestamp)` (calls `Mood::shift`).

- [ ] **Step 1: Write failing tests** in `mind/tests.rs`, following the file's existing `Perform`/`ActivityEnded` test setup (near line 1036):
  - `done_activity_shifts_mood`: add `after = { energy = 0.3 }` to `nap` in `activities.toml` in this task; perform `nap`, report `Done`, assert `mind.mood()` moved by that shift (compare to mood just before, same fake time).
  - `interrupted_activity_leaves_mood`: same, `Interrupted` → mood unchanged. Same for `Skipped`.
  - `stray_ended_leaves_mood`: `ActivityEnded` for an id that isn't `performing` → mood unchanged.
  - `history_reloaded_on_start`: insert an `activity_log` row for `nap` at fake now − 60 s, build `Mind::new` on that db, assert `nap` is never picked across many picks (cooldown holds).
  - `history_reload_empty_db`: fresh db → `Mind::new` is `Ok`.
- [ ] **Step 2:** run → fail.
- [ ] **Step 3: Implement.** In `activity_ended`, after the `performing` check and only for `Outcome::Done`, apply `after` via `persona.shift_mood`. In `Mind::new`, `SELECT at, activity FROM activity_log ORDER BY at DESC, rowid DESC LIMIT 50`, reverse, `routine.remember` each; a query error is logged and ignored.
- [ ] **Step 4:** `cargo test -p skipper-brain` pass; clippy clean.
- [ ] **Step 5: Commit** `feat: finished activities move his mood; history survives a restart`.

### Task 3: Script vocabulary — `effect` step, `jolt`, `Thud`

**Files:**
- Modify: `crates/skipper/src/act/script.rs`, `crates/skipper/src/act/player.rs`
- Modify: `crates/skipper/src/render/animation.rs` (`Body.jolt`)
- Modify: `crates/skipper/src/sound/synth.rs` (`Sound::Thud`)
- Test: tests in those files

**Interfaces:**
- Produces:
  - `pub enum Effect { Spark, Bolt }` in `act/script.rs` with `pub fn from_name(&str) -> Option<Effect>` (`"spark"`, `"bolt"`).
  - `Step::Effect { name: String }` (TOML: `{ do = "effect", name = "bolt" }`); validation logs and drops unknown names like other bad names.
  - `Beat.effects: Vec<Effect>` — each fires once, on entering the step, zero duration (like `Sound`).
  - `Body.jolt: f32` — horizontal offset in logical px, clamped to ±6 by `snapped()`, `0.0` in `NEUTRAL`, does not count against `is_upright()`. `BodyTo.jolt: Option<f32>`, tweened like the others, settles to 0.
  - `Sound::Thud`, name `"thud"`: low (≈70–110 Hz), short (≈120–180 ms), soft attack, quick decay. Added to every exhaustive list/test of sounds.
- [ ] **Step 1: Failing tests:** `effect_fires_once` (player: script `[effect bolt, wait 100]` → first `step` has `effects == [Bolt]`, later steps empty); `unknown_effect_is_skipped`; `jolt_tweens_and_settles` (body `jolt = 4` over 100 ms → mid ≈ 2, after settle 0); `jolt_is_clamped` (`snapped()` of 10 → 6); `thud_renders_short_and_low` in synth tests, matching how `Boing`/`Static` are tested (length bound, non-silent).
- [ ] **Step 2:** run → fail.
- [ ] **Step 3: Implement.** The renderer applies `jolt` as an x translation of the whole figure (in the same place `lean` is applied, `render/robot.rs`); `FrameKey` includes it (snapped to whole px).
- [ ] **Step 4:** `cargo test -p skipper` pass; clippy clean.
- [ ] **Step 5: Commit** `feat: scripts can fire effects and jolt the body; a thud`.

### Task 4: Five new faces

**Files:**
- Modify: `crates/skipper/src/render/animation.rs` (`Expression`, `from_name`, the all-expressions test list)
- Modify: `crates/skipper/src/render/face.rs` (`draw_face`)
- Test: existing face / contact-sheet tests in those files

**Interfaces:**
- Produces: `Expression::{Sad, Crying, Laughing, Embarrassed, Surprised}`, names `sad`, `crying`, `laughing`, `embarrassed`, `surprised`. Not in `MOODS`; no `Cue::Mood` sound.
- Looks (dot-matrix, mint on the screen, like the existing faces):
  - `Sad`: eyes droop at the outer corners, mouth a shallow downward arc.
  - `Crying`: `Sad` eyes shut-ish, plus 2 tear streams under the eyes: single pixels falling down the screen, one step per animation frame, looping. Animated with `pose.frame` the way existing animated faces (e.g. `Charging`, `BatteryCritical`) are.
  - `Laughing`: upturned arc eyes (∩∩), wide open grin.
  - `Embarrassed`: eyes looking down, small flat wavy mouth, 2–3 blush pixels under each eye (a warmer tint if the matrix supports it, else dimmer mint).
  - `Surprised`: wide round eyes, small round "o" mouth (distinct from `Alert` by bigger eyes and a raised brow line).
- `draw_face` stays one swappable function (see memory note); new faces are new match arms / helpers.
- [ ] **Step 1: Failing tests:** `new_faces_have_names` (each name round-trips through `from_name`); `new_faces_draw_distinct_pixels` (render each to a pixmap, pairwise different from each other and from `Idle`); `tears_move_only_when_crying` (crying at frame 0 vs frame 2 differ; `Sad` at frame 0 vs 2 identical). Extend the contact sheet list if one exists.
- [ ] **Step 2:** run → fail. **Step 3:** implement. **Step 4:** `cargo test -p skipper` pass; clippy clean.
- [ ] **Step 5: Commit** `feat: sad, crying, laughing, embarrassed and surprised faces`.

### Task 5: Effects and the thruster on screen

**Files:**
- Modify: `crates/skipper/src/render/animation.rs` (animator state: spark burst, bolt, thruster)
- Modify: `crates/skipper/src/render/robot.rs` (draw bolt and thruster)
- Modify: `crates/skipper/src/app/perform.rs` (`advance_activity`: pass `beat.effects` to the animator)
- Modify: wherever a flight is advanced (`app/reflexes.rs` fly moves, `app/nudge.rs` visits, `app/apps.rs` close trips, activity `Moving::Fly`) to set "flying"
- Test: tests in `animation.rs`

**Interfaces:**
- Consumes: `Effect` (Task 3).
- Produces on the animator (the type that owns `crackle`):
  - `pub fn spark(&mut self, now: Instant)` — `crackle()` returns spark frames 1..=3 for `SPARK_FOR_MS` from `now`, even when not talking. Plays `Sound::Static` is the caller's job (scripts add `sound static` themselves).
  - `pub fn drop_bolt(&mut self, now: Instant)` — `Pose.bolt: Option<f32>`, progress 0..=1 over 1200 ms: pops out from the torso side, falls to the tread floor line with one small bounce, fades over the last 25%; `None` after.
  - `pub fn set_flying(&mut self, on: bool)` — `Pose.thruster: u8`: 0 off, 1..=2 flicker frames alternating every ~80 ms while on.
- Drawing: bolt = a small hex-ish grey/steel shape (≈5 px), clipped to the robot window. Thruster = a small warm glow/flame under the treads, two frames. Both force from-scratch drawing (not cached sprites) only while active; the rest frame rate returns once they end.
- [ ] **Step 1: Failing tests:** `spark_without_talking` (after `spark(t)`, pose at t+100 ms has `crackle` in 1..=3, at t+700 ms 0); `bolt_falls_and_ends` (`bolt` is `Some` and increasing during, `None` at t+1300 ms); `thruster_only_while_flying` (off → 0; on → frames alternate 1/2 over 200 ms; off again → 0); `idle_pose_needs_no_redraw` (with none active, whatever the existing "is animating" / next-frame check is reports nothing extra).
- [ ] **Step 2:** run → fail. **Step 3:** implement; wire `beat.effects` (`Spark` → `spark`, `Bolt` → `drop_bolt`) and flying on/off at every flight start/end. **Step 4:** pass; clippy clean.
- [ ] **Step 5: Commit** `feat: voice-box sparks, a falling bolt and thruster flicker`.

### Task 6: The eleven scripts and their brain entries

**Files:**
- Modify: `crates/skipper/assets/choreography.toml` (11 new scripts; `fix_voice_box` gains `effect spark`)
- Modify: `crates/skipper-brain/assets/activities.toml` (11 new entries; `after` on existing ones)
- Test: `crates/skipper-brain/tests/activities.rs` (already checks ids match both ways), plus `act/script.rs` builtin-load test

**Interfaces:**
- Consumes: Tasks 1, 3, 4, 5 (faces `sad crying laughing embarrassed surprised`, effects `spark bolt`, body `jolt`, sound `thud`, arms `hands_on_hips cover_face wipe wave stretch`).
- Entries (category `emotion`; energy / when / quiet_ok / place from the spec table; `place = "here"` for all):

| id | energy | when | quiet_ok | sass | mood fit | after | then |
|---|---|---|---|---|---|---|---|
| curious | 0 | any | true | – | energy 0.2 | – | – |
| laugh | 1 | any | false | – | energy 0.4, pride 0.3 | energy 0.1, irritation −0.1 | – |
| surprised | 1 | any | false | – | energy 0.2 | – | curious 0.3 |
| proud | 1 | any | false | – | pride 1.0 | pride −0.05 | – |
| embarrassed | 2 | user_idle | false | – | – | – | laugh 0.3 |
| sad | 1 | user_idle | false | – | concern 0.8 | concern 0.05 | curious 0.2 |
| cry | 1 | user_idle | false | – | concern 1.0 | concern −0.2 | – |
| angry | 2 | user_idle | false | [2, 3] | irritation 1.0 | irritation −0.2 | – |
| grumble | 1 | user_idle | false | [0, 1] | irritation 1.0 | irritation −0.15 | – |
| excited | 2 | user_idle | false | – | energy 1.0 | energy −0.1 | – |
| big_jump | 3 | user_idle | false | – | energy 0.8 | energy −0.15, pride 0.1 | proud 0.3 |

  Cooldowns 20–45 min (cry and sad 60), weights 0.6–1.0 (cry 0.3). Existing entries: `nap` energy +0.3, `fast_run` energy −0.1, `random_walk` energy −0.05, `fix_voice_box` irritation +0.05, `clean_self` pride +0.05.
- Scripts follow the spec's scene table; each 2–6 s, ends neutral (the player settles the body). `angry`: several `jolt` repeats (±4, 40–60 ms) with `thud`s, `annoyed` face, a huff (`fall`). `grumble`: `annoyed` face, one jolt + one soft `thud`, back to idle. `sad` and `cry` end on `pleased` or `idle` after a straighten. `big_jump`: crouch 1.0 ~350 ms, hop ≈ 3× `tiny_jump`'s hop, `boing` on launch, `thud` + brief crouch on landing.
- [ ] **Step 1:** add entries and scripts. **Step 2:** `cargo test --workspace` (id-sync test, builtin load, routine validation) pass. 
- [ ] **Step 3: Add test** `emotion_scripts_load_without_skips` in `act/script.rs` tests: loading the builtin choreography logs no dropped step for any of the 11 ids (use whatever the loader returns for drops). Pass.
- [ ] **Step 4:** Manual smoke per id with `SKIPPER_PERFORM=<id>` is the user's; note it in the commit body.
- [ ] **Step 5: Commit** `feat: the emotions: curious, laugh, surprised, proud, embarrassed, sad, cry, angry, grumble, excited, big jump`.

### Task 7: He lands after a cut flight (the hover bug)

**Files:**
- Modify: `crates/skipper/src/app.rs` (state: `land_pending: bool`)
- Modify: `crates/skipper/src/app/nudge.rs`, `crates/skipper/src/app/apps.rs`, hide/unhide handling (fullscreen), `crates/skipper/src/app/reflexes.rs` (`land`, `lands_after`)
- Test: pure helpers' tests in `reflexes.rs`

**Interfaces:**
- Consumes: `App::land(now)`, `lands_after(flying, landing)`.
- Produces: `fn must_land(cut_mid_air: bool, pending: bool) -> bool`-style pure helper(s) as needed; `land_pending` set when a nudge visit, close trip or hide starts while a flight (activity fly, reflex fly, not a landing) is in progress; cleared by calling `land(now)` when the visit/trip finishes (phase `Done`) and on unhide, and by a drag (the user put him somewhere).
- [ ] **Step 1: Failing tests** (pure): `visit_cut_flight_lands_after` (in flight + visit starts → pending; visit done → land requested, pending cleared); `hide_cut_flight_lands_on_unhide`; `grounded_start_needs_no_landing` (not flying → no pending); `drag_clears_pending`. Structure the decision as a small pure state function so these run without X11.
- [ ] **Step 2:** fail. **Step 3:** implement and wire. **Step 4:** pass; clippy clean.
- [ ] **Step 5: Commit** `fix: he lands after a visit, trip or hide cuts a flight`.

### Task 8: Work zone — backing out when idle; flights go round it

**Files:**
- Modify: `crates/skipper/src/act/place.rs` (`Route`, `route`)
- Modify: `crates/skipper/src/app/perform.rs` (`keep_out_of_zone` → also when no activity runs), and every `Route::Fly` consumer (`moving_for` etc.)
- Test: `place.rs` and `perform.rs` tests

**Interfaces:**
- Produces:
  - `Route::Fly { to: (i32, i32), via: Option<(i32, i32)> }` — `via` is set when the straight from→to band (`stage.rect_at(from).union(&stage.rect_at(to))`) intersects the zone: a waypoint outside the zone, first choice above it (`zone.y - size.h - 24`) if that is inside the monitor's area, else beside it on the side nearer `from`. The flight flies `from → via → to` as two legs.
  - `pub(super) fn keep_clear_when_idle(&mut self, now: Instant)` in `perform.rs`: when no activity, move, visit or trip is running and the zone covers his figure, he moves to `resolve(Place::Edge, ..)` (or the existing `zone_response` logic), at most once per zone change; nothing when no free edge (log once).
- [ ] **Step 1: Failing tests:** `flight_across_zone_goes_via` (zone in the middle, from bottom-left to top-right → `via` is `Some` and neither leg's band intersects the zone); `flight_clear_of_zone_has_no_via`; `via_falls_back_beside_when_no_room_above` (zone touching the area top); `idle_robot_under_zone_backs_out` (pure decision helper: covered + nothing running → move target outside zone; covered + activity running → leave it to `keep_out_of_zone`).
- [ ] **Step 2:** fail. **Step 3:** implement; call `keep_clear_when_idle` from the same place `refresh_active` updates the zone. **Step 4:** pass; clippy clean.
- [ ] **Step 5: Commit** `fix: flights go round the work window, and he backs out when it lands on him`.

---

## After all tasks

- Whole-branch review (most capable model), one fix wave if needed.
- Update the handoff file and `MEMORY.md`'s activity-engine note.
- User: `./install.sh`, `skipper --sleep`, `skipper`; `SKIPPER_PERFORM=<id>` for each new id; `pidstat`/`ps` check against 2% / 80 MB.
