# Activity Engine: Batches R, E1, E2 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give Skipper his rustic new look and a body that can do more (batch R). Add the activity engine with the first 19 activities (E1, plus edge_peek) and the instant reflexes, including the work-zone rule for nudges (E2).

**Architecture:** The brain's `persona/routine.rs` picks what to do next and when, and sends `BrainCommand::Perform { activity, place, line }`. The body's new `act/` module turns the place into a route, plays the activity's script from `assets/choreography.toml` as a pose overlay, and reports `BodyEvent::ActivityEnded`. Body-side `act/reflex.rs` reacts instantly to the pointer, clicks, drags and presence, and interrupts activities. `act/fallback.rs` keeps him moving while the brain is offline.

**Not in this plan:** props (broom, ball and so on) and the second overlay window for thrown things. They arrive with E5 and E6, where they're first needed.

**Tech Stack:** Rust workspace. Body: winit 0.30 (X11), x11rb 0.14 (+`shape`, a new feature), tiny-skia, serde/toml, fastrand. Brain: tokio/axum, rusqlite, jiff, `Clock`.

**Spec:** `docs/superpowers/specs/2026-12-09-activity-engine-design.md`. Read it before starting. It has the full id list, the place rules and the look.

## Global Constraints

- Follow `.claude/CLAUDE.md`. Its personality rules apply to any text shown. There are no new crates except enabling x11rb's `shape` feature.
- `PROTOCOL_VERSION` goes from 5 to 6, once, in Task 7.
- The robot window never takes focus. Idle CPU stays under 2% and RAM under 80 MB. While nothing moves, the frame rate drops back to what it is today.
- A bad script entry, an unknown activity id or an X11 error is logged and skipped. None of them crash the body.
- Quiet hours or stand down mean no sound, no roaming, and only activities marked `quiet_ok`.
- He never enters the work zone: the active X11 window's frame plus 24 px, while the user was active in the last 2 minutes. If the active window can't be seen (a native Wayland app), the zone is the middle third of the monitor.
- Existing behaviour outranks activities, highest first: wake/sleep, drag, menu/input box, confirm prompt or sticky bubble, close trip/nudge visit, reflexes, activities.
- Activity ids are snake_case strings, exactly as in the spec's id table.
- Brain time comes from `Clock`. Tests use `FakeClock`.
- Pure logic is unit-tested inline (`#[cfg(test)] mod tests`), following the existing style in `render/animation.rs` and `window/flight.rs`.
- Drawing changes add to the existing `SKIPPER_PREVIEW` dev-aid tests in `render/robot.rs`, so the user can eyeball PNGs.
- Before every commit: `cargo test` and `cargo clippy --workspace --all-targets -- -D warnings` must be clean.

## Review Focus

1. **The active window moves, closes or changes while he's out.** The work zone must be worked out again at least every frame he's moving and on every `Active` event. If the zone grows over him, he backs out (Task 16).
2. **Several monitors, and the work area with the GNOME top bar.** Places must land inside `work_areas()` of the monitor he's on, never in the gap between monitors (Task 10).
3. **The brain sends `Perform` while a confirm, sticky bubble, trip, visit, drag or menu is up.** The body answers `ActivityEnded { outcome: Skipped }` and does nothing (Task 11).
4. **The brain goes offline mid-activity, or reconnects.** The running activity finishes; `ActivityEnded` is sent only if the brain is online. The fallback starts only after the activity ends, and stops as soon as the brain is back (Task 15).
5. **The user drags him mid-activity.** The activity is interrupted, the drag wins, and he stays where he's dropped. That spot becomes his saved home, as today. Roaming itself never changes the saved `config.position` (Tasks 11 and 17).

---

## Task 0: Land the wake-and-sleep work

The working tree holds the uncommitted wake-and-sleep change (spec `2026-12-09-wake-and-sleep-design.md`). Everything below builds on it.

- [ ] **Step 1:** Run `cargo test` and `cargo clippy --workspace --all-targets -- -D warnings`. Both should be clean. If not, stop and report to the user; don't fix their in-progress work without asking.
- [ ] **Step 2:** Show the user `git status`, and ask whether to commit it as-is, as `feat: wake up and go to sleep like a small machine`. Commit only on their yes.

---

# Batch R: the look and the rig

## Task 1: A bigger window with the figure inset

**Files:**
- Modify: `crates/skipper/src/app.rs` (`ROBOT_SIZE`), `crates/skipper/src/render/robot.rs`, `crates/skipper/src/render/arm.rs` (`tap_point`, `press_hit_point`), `crates/skipper/src/app/apps.rs` (`perch`), `crates/skipper/src/render/power.rs` (glow centre), `crates/skipper/src/app/wake.rs` (`render_shaped` centre)

**Interfaces:**
- Produces: in `render/robot.rs`, `pub const BOX: (f32, f32) = (160.0, 140.0);` (the window, logical px) and `pub const INSET: (f32, f32) = (20.0, 20.0);` (where the old 120×120 figure box sits inside it). Every renderer keeps drawing in the old 120-box coordinates, under a `pre_translate(INSET.0, INSET.1)`.
- `app.rs`: `ROBOT_SIZE: f64` becomes `ROBOT_W: f64 = 160.0` and `ROBOT_H: f64 = 140.0`.

- [ ] **Step 1: Write failing tests** in `render/arm.rs` tests: `tap_point_is_inside_the_bigger_box`, which asserts that `tap_point()` equals the old value plus `INSET`. In `render/robot.rs` tests: `figure_is_centred_horizontally`, which renders `Pose::rest()` at scale 1 and asserts that the leftmost and rightmost opaque columns are each at least 15 px from the edges of a 160-wide pixmap.
- [ ] **Step 2:** Run `cargo test -p skipper tap_point_is_inside figure_is_centred`. Expect FAIL.
- [ ] **Step 3:** Apply `INSET` in `draw_robot`, in `RobotRenderer::render` (shadow and figure) and in the `tap_point`/`press_hit_point` returns. Use `BOX` for the window size, the glow centre in `power.rs` and the rotation centre in `wake::render_shaped`. In `perch`, use the new hit point.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Also run `SKIPPER_PREVIEW=/tmp/claude-preview/r1.png cargo test -p skipper preview -- --ignored` and check that the figure sits in the middle with room around it.
- [ ] **Step 5:** Commit: `feat: a roomier window around the robot`

## Task 2: Clicks pass through the empty parts of his window

**Files:**
- Modify: `crates/skipper/Cargo.toml` (x11rb features gain `"shape"`), `crates/skipper/src/window/x11.rs`
- Create: `crates/skipper/src/window/hitbox.rs` (add `pub mod hitbox;` to `window/mod.rs`)
- Modify: `crates/skipper/src/app.rs` (`redraw_robot`)

**Interfaces:**
- Produces: `pub fn hitbox(pose: &Pose, scale: f32) -> Vec<Rect>` in `window/hitbox.rs`. It returns physical-px rectangles relative to the window: one for the head and antenna, one for the torso and treads, and one per arm that's out (covering the arm's joints from `arm::joints`), all shifted by `pose.bob` and `INSET`. Plus `pub fn input_key(pose: &Pose) -> (i32, i32, i32, u8)`: rounded bob, rounded head offset, and a bitmask of the arms that are out. The shape is resent only when this changes.
- Produces: `X11::set_input_shape(&self, win: u32, rects: &[Rect])`. It uses `shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, win, 0, 0, …)` and logs errors without returning them. Check the exact call against docs.rs for x11rb 0.14 `protocol::shape`.
- `Overlay` gains `pub fn xid(&self) -> u32`.

- [ ] **Step 1: Write failing tests** in `hitbox.rs`:
  - `rest_pose_covers_head_and_torso`: the point (80, 60)×scale is inside, and the corners (2, 2) and (158, 2) are outside, at scale 1 and at scale 2.
  - `an_arm_out_adds_a_box`: with `arms: [Some(<Wave fully out>), None]` there are 3 rects, and the hand joint is inside one.
  - `bob_moves_the_boxes`.
- [ ] **Step 2:** Run `cargo test -p skipper hitbox`. Expect FAIL (no module).
- [ ] **Step 3:** Implement. In `redraw_robot`, call `set_input_shape` when `input_key` differs from a new `Robot::shape_key: Option<(i32, i32, i32, u8)>`. Task 5 renames `arm` to `arms`; until then, use `pose.arm` and adapt it in Task 5.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Manual check: run `skipper`, and click on the transparent corner of his window over a terminal; the terminal gets the click. Clicking his body still opens the bubble.
- [ ] **Step 5:** Commit: `feat: clicks go through the empty parts of his window`

## Task 3: Rustic paint and wear

**Files:**
- Modify: `crates/skipper/src/render/paint.rs`, `crates/skipper/src/render/robot.rs` (`draw_body`, `draw_head`, `draw_antenna`, `draw_tread`)

**Interfaces:**
- Produces: palette constants in `paint.rs`: `PAINT` (worn yellow `#d9a531`), `PAINT_SHADE` (ochre `#a8741f`), `BARE` (steel `#8c9298`), `RUST` (`#8a4a24`) and `RUST_DARK` (`#5c2e17`). `OUTLINE`, `GLOW`, `SCREEN_*`, `AMBER`, `ALERT` and `BOLT` are unchanged. `STEEL_*` stays for the arms, neck and patch plate.
- `const MISSING_CLEAT: usize = 5;` in `robot.rs` is the index of the cleat that isn't there. It scrolls with `tread`.

The face screen, `draw_face` and every expression are untouched. The silhouette stays.

- [ ] **Step 1: Write failing tests** in `robot.rs`:
  - `body_is_painted_yellow`: the pixel at torso centre (old-box (60, 100) + INSET) of a scale-1 `Pose::rest()` render has red > blue + 60.
  - `missing_cleat_rolls_with_the_tread`: the tread band rendered at `tread = 0` and at `tread = TREAD_SPACING * 2` differs, and at `tread = TREAD_SPACING * <cleat count>` it is identical to `tread = 0`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Repaint:
  - **Torso:** the paint gradient `PAINT`→`PAINT_SHADE`, with edges rubbed through to `BARE` (2 px strokes on the top corners). Add 3 rivets, each with a 1–2 px `RUST` streak running down, and a grey `STEEL_LIGHT` patch plate with 4 rivets on the lower right.
  - **Head:** a dent in the top-left corner (an inward notch in the outline path), plus a scratch line.
  - **Antenna:** a 12° kink halfway up.
  - **Treads:** `RUST_DARK` rollers, and cleat `MISSING_CLEAT` skipped.
  - Leave room on the chest for the grille (Task 4): a circle at old-box (60, 99), radius 6.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Regenerate the preview and arm sheet PNGs to `/tmp/claude-preview/` and give the user the paths to look at. Iterate on the drawing if it reads as plain rather than old and worn.
- [ ] **Step 5:** Commit: `feat: worn yellow paint, rust and dents`

## Task 4: The broken voice box

**Files:**
- Modify: `crates/skipper/src/render/animation.rs` (`Pose`, `Animator::pose`), `crates/skipper/src/render/robot.rs` (grille plus sparks, and `FrameKey`), `crates/skipper/src/sound/mod.rs` and `synth.rs` (`Sound::Static`, `Sound::Boing`), `crates/skipper/src/sound/cues.rs`, `crates/skipper/src/app.rs` (beep when a bubble opens with talking), `crates/skipper-protocol/src/message.rs` (`SoundName::Static`, `SoundName::Boing`; additive, so the version bump waits for Task 7)

**Interfaces:**
- Produces: `Pose::crackle: u8`, where 0 means a quiet grille and 1–3 are spark frames. While talking, `Animator::pose` sets it to `1 + (ms_since_talk_start / 90) % 3` for the first 600 ms of each talk, and then 0 except for a one-frame flicker every ~1.4 s (driven by the seeded rng). `FrameKey` gains `crackle`.
- Produces: `Sound::Static` (about 350 ms of band-passed noise bursts with two dropouts) and `Sound::Boing` (about 250 ms, a pitch-bent blip), both in `synth::render`.

- [ ] **Step 1: Write failing tests:**
  - `animation.rs` `grille_crackles_when_talk_starts`: after `talk(now, 2s)`, `pose(now + 100ms).crackle` is between 1 and 3, `pose(now + 1s).crackle` is 0 or a single-frame flicker, and with no talk `crackle == 0` for 5 s.
  - `synth.rs` `static_and_boing_render_short_and_in_range`: each is non-empty, under 0.5 s at the synth's sample rate, and `max(abs) <= volume`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement. Draw a round grille of 4 horizontal slots with a dent line across it. With `crackle > 0`, add 2–3 small `BOLT`-coloured spark ticks around it, in a different arrangement per frame. When a brain line opens with `talk = true` (`App::say_with`), also `beep(Cue::Own(Sound::Static))`, which respects quiet and mute through the existing `beep`.
- [ ] **Step 4:** Run `cargo test` (workspace). Expect PASS. Run the preview test with a crackle pose, and check the PNG.
- [ ] **Step 5:** Commit: `feat: his voice box is broken and it sparks`

## Task 5: Two arms and new moves

**Files:**
- Modify: `crates/skipper/src/render/arm.rs`, `crates/skipper/src/render/animation.rs`, `crates/skipper/src/render/robot.rs`, `crates/skipper/src/app.rs` (`gesture`), `crates/skipper/src/window/hitbox.rs`

**Interfaces:**
- Produces: `Pose::arms: [Option<ArmPose>; 2]` (index 0 is `Side::Left`), which replaces `Pose::arm`. `Animator` keeps `gestures: [Option<(Move, Instant)>; 2]`. `Animator::gesture(now, m, side)` replaces only that side's move. The Press guard still applies on that side. Plus `Animator::both(now, left: Move, right: Move)`.
- New `Move` variants, each a keyframe table that starts and ends tucked (out = 0): `Hold` (forearm forward, grip closed, held 1500 ms), `Wipe` (forearm sweeps ±25° three times, 900 ms), `Scratch` (hand up beside the head, small elbow wiggle, 1100 ms), `HandsOnHips` (shoulder 20°, elbow -110° so the hand rests on the torso side, held 1200 ms), `CoverFace` (hand over the face screen, 1000 ms), `Thump` (two quick inward jabs to the chest grille, 500 ms), `Stretch` (straight up, 900 ms) and `Rub` (hand across the torso front, back and forth, 1000 ms).
- `FrameKey::arm` becomes `arms: [Option<(i32, i32, i32, i32)>; 2]`.

- [ ] **Step 1: Write failing tests** in `animation.rs`:
  - `both_arms_can_be_out`: gesturing `Wave` on Left and `Point` on Right gives both `Some`.
  - `same_side_replaces`.
  - `press_still_guards_its_side_only`: during a Left Press, a Left Wave is ignored but a Right Wave runs.

  In `arm.rs`: `every_move_starts_and_ends_tucked`, which loops over every `Move` and asserts `keys[0].1 == 0.0` and `last.1 == 0.0`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement the keyframes, the mirroring through the existing `Side` code, the drawing of both arms in `draw_figure`, and the `hitbox` update.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Extend `arm_sheet` to show every new move at its midpoint, and check the PNG.
- [ ] **Step 5:** Commit: `feat: two arms and new moves`

## Task 6: Whole-body pose

**Files:**
- Modify: `crates/skipper/src/render/animation.rs` (`Pose`), `crates/skipper/src/render/robot.rs` (`draw_figure`, `FrameKey`, the sprite cache)

**Interfaces:**
- Produces, in `animation.rs`:

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub facing: Facing,     // Left | Right (Right = as drawn today)
    pub head_tilt: f32,     // degrees, + = clockwise, clamp ±30
    pub crouch: f32,        // 0..=1: neck shortens by up to 10 px, torso squashes to 85% height
    pub lean: f32,          // degrees, whole figure about the tread centre, clamp ±25
    pub hop: f32,           // logical px up, added to bob
    pub spin: f32,          // 0..=1 phase of a fake turn: x scale = |cos(πs)|, mirrored past 0.5
    pub lie: f32,           // 0..=1: rotate up to 90° onto his side about the tread's left end
    pub tread_speed: f32,   // multiplier on tread scroll, may be negative
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Facing { Left, Right }
impl Body { pub const NEUTRAL: Body; }
```

  `Pose::body: Body` defaults to `Body::NEUTRAL` in `Pose::rest()`.
- `FrameKey` gains the quantised body (facing, then tilt, lean, lie and spin in whole degrees or 5% steps, and crouch in 5% steps). The sprite fast path is used only when `body == Body::NEUTRAL` (except `facing`, which goes into the sprite key). Otherwise frames are drawn from scratch.

- [ ] **Step 1: Write failing tests** in `robot.rs`:
  - `facing_left_is_a_mirror`: render a rest pose facing Right and facing Left with no arms, flip the Right pixmap horizontally, and assert at least 98% identical pixels. The face screen mirrors too; the character turns.
  - `crouch_lowers_the_head`: the topmost opaque row moves down by at least 6 px at crouch 1.
  - `lying_is_wider_than_tall`: at `lie = 1` the opaque bounding box is wider than it is tall.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement each field as a transform or a geometry tweak in `draw_figure` and `draw_body`, applied about the figure's tread centre (old box (60, 114)). The window box doesn't change.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Add a `body_sheet` preview test (`#[ignore]`, `SKIPPER_PREVIEW`) showing each field at 0.5 and 1, and check it.
- [ ] **Step 5:** Commit: `feat: he can crouch, lean, tilt, turn and lie down`

---

# Batch E1: the engine and the basics

## Task 7: Protocol v6

**Files:**
- Modify: `crates/skipper-protocol/src/message.rs`, `crates/skipper-protocol/src/lib.rs` (re-exports), `crates/skipper-protocol/tests/wire.rs`

**Interfaces:**
- Produces, after Task 4's sounds, with `PROTOCOL_VERSION = 6`:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place { Here, Anywhere, Edge, Corner, Home, NearPointer, NearWork, Bottom }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome { Done, Interrupted, Skipped, Failed }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflexKind { Dragged, Dropped, Poked, Fled, Followed, WavedHello, WavedGoodbye, Flinched }

// BrainCommand:
Perform { activity: String, place: Place, #[serde(default)] line: Option<String> },
// BodyEvent:
ActivityEnded { activity: String, outcome: Outcome },
Reflex { kind: ReflexKind },
```

- [ ] **Step 1: Write failing wire tests** in `tests/wire.rs`, following the file's existing pattern:
  - `perform_wire_shape`: the JSON is exactly `{"protocol_version":6,"type":"perform","activity":"sweep_dust","place":"near_work","line":null}`, and it round-trips.
  - `perform_without_line_parses`.
  - `activity_ended_wire_shape`.
  - `reflex_wire_shape`.
  - Update the existing version assertions to 6.
- [ ] **Step 2:** Run `cargo test -p skipper-protocol`. Expect FAIL.
- [ ] **Step 3:** Add the types, and make every `match` in the brain and body compile. In the body, `obey` logs `Perform` for now; in the brain, `event` ignores the two new events for now.
- [ ] **Step 4:** Run `cargo test` (workspace). Expect PASS.
- [ ] **Step 5:** Commit: `feat: protocol 6 says what to perform and how it went`

## Task 8: Body script format

**Files:**
- Create: `crates/skipper/src/act/mod.rs`, `crates/skipper/src/act/script.rs`, `crates/skipper/assets/choreography.toml` (one entry for now, `look_around`), and `mod act;` in `main.rs`

**Interfaces:**
- Produces, in `act/script.rs` (serde, internally tagged by `do`):

```rust
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Go { #[serde(default)] speed: Speed, #[serde(default)] facing: Gait },  // to the resolved place
    Nudge { dx: f32, #[serde(default)] dy: f32, ms: u32, #[serde(default)] facing: Gait }, // logical px relative move
    Face { expression: String, ms: u32 },          // Expression name in snake_case; "keep" leaves it
    Arm { side: SideName, r#move: String },        // Move name in snake_case; Any side = random
    Arms { left: String, right: String },
    Body { ms: u32, #[serde(flatten)] to: BodyTo }, // tween named fields to values over ms
    Sound { cue: String },
    Wait { ms: u32 },
    Repeat { times: u32, steps: Vec<Step> },
    Random { of: Vec<Vec<Step>> },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)] #[serde(rename_all = "snake_case")]
pub enum Speed { Creep, #[default] Walk, Run }   // 25 / 60 / 220 logical px per second
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)] #[serde(rename_all = "snake_case")]
pub enum Gait { #[default] Forward, Backward, Side }
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)] #[serde(rename_all = "snake_case")]
pub enum SideName { Left, Right, Any }
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)] #[serde(deny_unknown_fields)]
pub struct BodyTo { pub head_tilt: Option<f32>, pub crouch: Option<f32>, pub lean: Option<f32>,
                    pub hop: Option<f32>, pub spin: Option<f32>, pub lie: Option<f32> }

pub struct Script { pub id: String, pub steps: Vec<Step> }
pub struct Catalogue { scripts: HashMap<String, Script> }
impl Catalogue {
    pub fn builtin() -> Catalogue;                 // include_str!("../../assets/choreography.toml")
    pub fn parse(text: &str) -> Catalogue;         // per-entry: bad ones logged and skipped
    pub fn get(&self, id: &str) -> Option<&Script>;
    pub fn ids(&self) -> impl Iterator<Item = &str>;
}
```

  The TOML layout is one table per activity: `[look_around]` with `steps = [ { do = "face", … }, … ]`. Validation in `parse` drops a script when an expression name, move name or sound cue doesn't exist (name lookups via `Expression::from_name`, `Move::from_name` and `Sound::from_name`, added in this task as `fn from_name(&str) -> Option<Self>`), or when it has no steps.

- [ ] **Step 1: Write failing tests** in `script.rs`:
  - `builtin_parses`: `Catalogue::builtin().get("look_around")` is `Some`.
  - `a_bad_entry_is_skipped_and_the_rest_load`: parse two tables, one with `expression = "nonsense"`; only the good one is present.
  - `unknown_step_kind_is_skipped`.
  - `repeat_and_random_nest`.
- [ ] **Step 2:** Run `cargo test -p skipper script`. Expect FAIL.
- [ ] **Step 3:** Implement. Parse into `toml::Table` first, then each entry with `Script::deserialize`, so that one bad entry doesn't fail the rest.
- [ ] **Step 4:** Run the tests. Expect PASS.
- [ ] **Step 5:** Commit: `feat: activity scripts as data`

## Task 9: The player

**Files:**
- Create: `crates/skipper/src/act/player.rs`

**Interfaces:**
- Consumes: `Script` and `Step` (Task 8), `Body` (Task 6), `Move` (Task 5).
- Produces:

```rust
/// What an activity adds to the frame. None = leave the base pose alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beat {
    pub face: Option<Expression>,
    pub body: Option<Body>,          // full body, tweened
    pub gestures: Vec<(Side, Move)>, // moves to start this frame (each fires once)
    pub sounds: Vec<Sound>,          // cues to play this frame (each fires once)
    pub travel: Option<Travel>,      // window movement wanted now
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Travel { ToPlace { speed: Speed, gait: Gait }, By { dx: f32, dy: f32, ms: u32, gait: Gait } }

pub struct Player { /* flattened steps with start times, rng, cursor */ }
impl Player {
    pub fn new(script: &Script, start: Instant, seed: u64) -> Player; // Random/Repeat expanded here
    /// Call every frame. `arrived` = the window reached the travel target (the app tells it).
    pub fn step(&mut self, now: Instant, arrived: bool) -> Beat;
    pub fn done(&self) -> bool;
}
```

  Rules:
  - Steps run in order. `Go` blocks until `arrived` is true, or 20 s pass, in which case the player skips ahead.
  - `Nudge` and `Body` take their `ms`. `Face` holds its face for `ms`, then the face falls back to `None`.
  - `Arm`, `Arms` and `Sound` are instant and fire once.
  - Body values tween with smoothstep from the previous values. `Body` fields left as `None` keep their current value.
  - When the player is done, the body tweens back to `Body::NEUTRAL` over 300 ms, and only then does `done()` return true.
- [ ] **Step 1: Write failing tests:**
  - `steps_run_in_order` (face at t=0, then a wait, then a face at the right times).
  - `go_waits_for_arrival`.
  - `go_gives_up_after_20s`.
  - `body_tweens_and_returns_to_neutral`: crouch 0.5 halfway through a 400 ms step, and 0 after done.
  - `gestures_and_sounds_fire_once`.
  - `random_picks_one_branch_and_is_seeded` (same seed, same branch).
  - `repeat_repeats`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the tests. Expect PASS.
- [ ] **Step 5:** Commit: `feat: play an activity script over time`

## Task 10: Where he goes

**Files:**
- Create: `crates/skipper/src/act/place.rs`

**Interfaces:**
- Consumes: `Place` (protocol), `Rect` (`window/geometry.rs`).
- Produces:

```rust
pub struct Stage<'a> {
    pub areas: &'a [Rect],          // work areas, one per monitor (X11::work_areas)
    pub zone: Option<Rect>,         // work zone, already inflated by 24 px; None = user not active
    pub pointer: Option<(i32, i32)>,// None when stale
    pub home: (i32, i32),           // saved top-left
    pub at: (i32, i32),             // current top-left
    pub size: (i32, i32),           // window, physical px
}
/// Top-left where the window should end up, or None if no allowed spot exists.
pub fn resolve(place: Place, stage: &Stage, rng: &mut fastrand::Rng) -> Option<(i32, i32)>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route { Stay, Drive { to: (i32, i32) }, Fly { to: (i32, i32) } }
/// Drive when both ends sit on the same monitor's bottom row (window bottom within 4 px of the
/// area bottom) and the straight line misses the zone; otherwise fly.
pub fn route(from: (i32, i32), to: (i32, i32), stage: &Stage) -> Route;
```

  Place meanings:
  - `Here`: the current position.
  - `Home`: `stage.home`.
  - `Bottom`: a random x on the current monitor's bottom row.
  - `Edge`: a random y against the left or right edge of the current monitor.
  - `Corner`: one of the 4 corners.
  - `Anywhere`: a random spot on the current monitor.
  - `NearPointer`: 40 px beside the pointer on the side away from the zone; `None` if there's no pointer.
  - `NearWork`: beside the zone's left or right side, on the bottom row if it fits, otherwise vertically centred on the zone; `None` if there's no zone.

  Every result is clamped into the monitor's area and must not intersect `zone`. Try 12 random candidates, and if none fit, return `None`.
- [ ] **Step 1: Write failing tests:**
  - `never_lands_in_the_zone` (1000 seeded `Anywhere` resolves with a zone covering 60% of the screen).
  - `near_work_is_beside_not_over`.
  - `bottom_sits_on_the_bottom`.
  - `two_monitors_stay_on_the_current_one`.
  - `top_bar_work_area_is_respected` (the area y starts at 32).
  - `near_pointer_none_when_stale`.
  - `route_drives_along_the_bottom`.
  - `route_flies_when_the_line_crosses_the_zone`.
  - `zone_filling_the_screen_gives_none`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the tests. Expect PASS.
- [ ] **Step 5:** Commit: `feat: turn a place into a spot he's allowed to be`

## Task 11: Performing in the app

**Files:**
- Create: `crates/skipper/src/app/act.rs` (`mod act;` in `app.rs`; name the module `perform` if `act` clashes with `crate::act`)
- Modify: `crates/skipper/src/app.rs` (`about_to_wait`, `Robot`, `App` fields), `crates/skipper/src/app/brain.rs` (`obey` → `start_activity`)

**Interfaces:**
- Consumes: `Catalogue`, `Player`, `Beat`, `Travel` (Tasks 8–9), `resolve`, `route`, `Stage` (Task 10), `Flight` (existing).
- Produces:
  - `App::start_activity(&mut self, id: String, place: Place, line: Option<String>, from_brain: bool)`.
  - `App::stop_activity(&mut self, outcome: Outcome)`.
  - A pure `fn perform_skipped(hidden, silenced_and_not_quiet_ok, busy_flying, dragging, menu_or_input, showing_question_or_sticky, waking_or_sleeping, already_running) -> Option<&'static str>`, in the style of `visit_skipped`.
  - `App::running: Option<Running>`, where `struct Running { id: String, player: Player, from_brain: bool, travel: Option<Moving>, line: Option<String> }`, and `enum Moving { Drive { from, to, started, ms }, Fly(Flight) }`.
  - `App::work_zone(&self) -> Option<Rect>`: a stub for now that returns `None`. Task 15 fills it in.
  - `quiet_ok(id) -> bool` comes from a `quiet_ok = true` key on the script, so add `#[serde(default)] quiet_ok: bool` to `Script` in this task.

  Behaviour:
  - **Skipping:** a skipped perform sends `ActivityEnded { Skipped }` and logs why.
  - **Each frame while running:** merge the `Beat` into the pose (face via `animator.react` for the remaining hold, body into `Pose::body`, gestures via `animator.gesture`, sounds via `beep(Cue::Own)`). Advance `Moving`:
    - **Drive** moves at the script's speed along x. `tread_speed` follows the direction (negative for `Gait::Backward`). For `Gait::Side`, facing doesn't flip; otherwise it faces the direction of travel.
    - **Fly** uses the existing `Flight` with no stay, and `robot.tilt` from it, as trips do.
    - Moving the window uses `overlay.move_to` and updates `robot.at`. It must never write `config.position`.
  - **Line:** if `line` is `Some`, say it (non-sticky) when the first `Face` or `Arm` step fires.
  - **When the player is done:** `ActivityEnded { Done }` goes to the brain (if `from_brain` and online), and `running` becomes `None`.
  - **Frame rate:** the ~30 fps path runs while `running.is_some()`. Afterwards it falls back to the existing idle cadence.
  - **Interruptions:** starting a drag, a trip, a visit, the menu, a question, sleep or hiding calls `stop_activity(Interrupted)` first.
  - **Home:** `Place::Home` resolves to `config.position`, or `start_position` if that's unset.
- [ ] **Step 1: Write failing tests** for `perform_skipped`, one per reason plus `none_when_clear`, and for a pure `fn drive_at(from, to, started, now, px_per_s) -> ((i32, i32), bool)` (position and arrived): `drive_reaches_the_end`, `drive_speed_matches`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement and wire.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Manual check: add a temporary dev hook `SKIPPER_PERFORM=look_around`, read once at start, which runs that activity 3 s after waking with `from_brain = false`. Run it and watch it. Keep the hook; it's useful for every later batch. Document it in README's dev section.
- [ ] **Step 5:** Commit: `feat: the body performs activities`

## Task 12: The brain's routine

**Files:**
- Create: `crates/skipper-brain/assets/activities.toml`, `crates/skipper-brain/src/persona/routine.rs` (`pub mod routine;` in `persona/mod.rs`)

**Interfaces:**
- Produces:

```rust
#[derive(Clone, Debug, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Activity {
    pub id: String,
    pub category: String,                 // locomotion | idle | emotion | funny | cleaning | games | tricks | social | helpful | defect
    pub energy: u8,                       // 0..=3
    #[serde(default)] pub mood: MoodFit,  // weights on Levels: energy, irritation, pride, concern (-1..=1 each)
    #[serde(default)] pub when: When,     // any | user_idle | user_away
    #[serde(default)] pub quiet_ok: bool,
    pub place: Place,
    pub cooldown_min: u32,
    pub weight: f32,
    #[serde(default)] pub then: Vec<FollowUp>, // { id, odds }
    #[serde(default)] pub line: Option<String>, // persona Event name to write a line with, if any
}
pub enum UserState { Active, Idle, Away }   // Idle: no input ≥ 2 min; Away: ≥ 15 min
pub struct Situation { pub user: UserState, pub quiet: bool, pub hour: i8, pub mood: Levels }
pub struct Routine { catalogue: Vec<Activity>, history: VecDeque<(String, Timestamp)>, rng: fastrand::Rng }
impl Routine {
    pub fn builtin(seed: u64) -> Routine;                 // include_str!("../../assets/activities.toml")
    pub fn ids(&self) -> impl Iterator<Item = &str>;
    pub fn get(&self, id: &str) -> Option<&Activity>;
    pub fn remember(&mut self, id: &str, at: Timestamp);  // keeps last 50
    pub fn pick(&mut self, s: &Situation, now: Timestamp) -> Option<&Activity>;
    /// Follow-up for `id` if one wins its odds, else None.
    pub fn follow_up(&mut self, id: &str) -> Option<String>;
    pub fn gap(&mut self, s: &Situation) -> Duration;
}
```

  Rules (the numbers are starting points from the spec):
  - **Allowed now:** `when` matches the user state; `quiet` implies `quiet_ok`; the activity is off its cooldown and not among the last 3 picked.
  - **`Active` user:** energy ≤ 1 only.
  - **`Away` user:** only `quiet_ok` activities or ids in `["nap", "sit", "look_around", "breathe", "blink"]`.
  - **Weight:** `weight × (1 + Σ mood fit × level) × time factor`. The time factor is 1.2 for energy ≥ 2 between 08:00 and 12:00, 0.5 for energy ≥ 2 after 22:00, and 1 otherwise. Clamp the weight at ≥ 0.
  - **`gap`:** Active means a uniform 120–480 s; Idle means 20–180 s; Away means 300–900 s. Then apply ±15% jitter.
  - **`follow_up`:** returns the first `then` entry whose odds win.
- [ ] **Step 1: Write failing tests** in `routine.rs`, with a fixed `Timestamp` and a seed:
  - `builtin_parses_and_ids_are_unique`.
  - `quiet_only_picks_quiet_ok`.
  - `active_user_gets_low_energy_only`.
  - `away_user_gets_calm_ones`.
  - `cooldown_blocks_repeat`.
  - `last_three_are_not_repeated`.
  - `gap_ranges_by_user_state` (1000 samples within the ±15% bounds).
  - `follow_up_respects_odds` (odds 1.0 always, 0.0 never).
  - `pick_none_when_nothing_allowed`.
- [ ] **Step 2:** Run `cargo test -p skipper-brain routine`. Expect FAIL.
- [ ] **Step 3:** Implement. For now `activities.toml` has just `look_around`; Task 14 fills it.
- [ ] **Step 4:** Run the tests. Expect PASS.
- [ ] **Step 5:** Commit: `feat: the brain picks what to do next`

## Task 13: The routine in the mind

**Files:**
- Create: `crates/skipper-brain/migrations/0004_activity.sql` (`CREATE TABLE activity_log (at INTEGER NOT NULL, activity TEXT NOT NULL, outcome TEXT NOT NULL);` plus an index on `at`), and add it to `MIGRATIONS` in `db.rs`
- Modify: `crates/skipper-brain/src/mind/mod.rs`, `crates/skipper-brain/src/mind/tests.rs`

**Interfaces:**
- Consumes: `Routine` (Task 12), `Perform`, `ActivityEnded` (Task 7).
- Produces:
  - In `Mind`: `routine: Routine`, and per `Device`: `next_activity: Option<Timestamp>` and `performing: Option<(String, Timestamp)>`.
  - On connect, set `next_activity = now + 30 s`.
  - In `tick()`, per connected device, when `next_activity` is due and nothing is performing:
    - Hold back (push it 30 s later) if a reminder is due or ringing, a serious stimulus is pending, a confirm `Ask` is open for that body, or the device is fullscreen.
    - Otherwise pick with `Situation`. The user state comes from `last_active` and the `UserIdle` seconds: Active below 120 s, Idle from 120 s, Away from 900 s. Keep the existing `AWAY` constant for breaks untouched. `quiet` comes from device quiet or quiet hours.
    - Send `Perform { activity, place, line }`. `line` is written through `persona.line(...)` when the activity has a `line` event, otherwise `None`.
    - Set `performing`. As a safety net, if no `ActivityEnded` arrives within 120 s, clear it and schedule normally.
  - On `ActivityEnded`:
    - Insert into `activity_log` and call `routine.remember`.
    - `Done` applies a small appraisal: no new `Appraisal` variants in E1, just call `persona.appraise` only for ids with an existing match; otherwise none.
    - Then `next_activity = now + 0–5 s` if `follow_up` gives one (and that follow-up is sent next instead of a pick), else `now + routine.gap(...)`.
    - `Skipped` or `Failed` reschedules with a gap and no follow-up.
  - Activities don't count toward behaviour cooldowns or rate limits.
- [ ] **Step 1: Write failing tests** in `mind/tests.rs`, using the existing helpers and `FakeClock`:
  - `first_activity_comes_30s_after_connect`.
  - `next_waits_for_activity_ended`.
  - `follow_up_comes_within_5s`.
  - `quiet_hours_only_quiet_ok` (uses a test catalogue in which `look_around` is `quiet_ok`).
  - `held_back_while_question_open`.
  - `held_back_while_fullscreen`.
  - `lost_ended_clears_after_120s`.
  - `activity_is_logged`.
  - `migration_4_applies` (in `db.rs` tests: `schema_version` is 4).
- [ ] **Step 2:** Run `cargo test -p skipper-brain`. Expect FAIL.
- [ ] **Step 3:** Implement. If `Routine::builtin` with only one activity makes the tests trivially pass, add `Routine::from_str(text, seed)` and use a small test catalogue.
- [ ] **Step 4:** Run `cargo test`. Expect PASS.
- [ ] **Step 5:** Commit: `feat: the mind keeps him busy`

## Task 14: The E1 activities

**Files:**
- Modify: `crates/skipper/assets/choreography.toml`, `crates/skipper-brain/assets/activities.toml`
- Create: `crates/skipper-brain/tests/activities.rs` (the parity test)

The activities: `random_walk`, `fast_run`, `tiny_jump`, `walk_backwards`, `walk_sideways`, `tiptoe`, `confused`, `sit`, `nap`, `yawn`, `look_around`, `blink`, `breathe`, `scratch_head`, `clean_self`, `lean_edge`, `wake_up`, `fix_voice_box`, plus `edge_peek` (an E2 item, cheap to add here).

Choreography notes. The values are starting points; the spec's look and intent decide.

| id | place | sketch |
|---|---|---|
| random_walk | anywhere | Go walk; wait 600; look_around-like head tilt ±10 |
| fast_run | edge | crouch .2, Go run, lean 12 while moving, hop 3 on arrival, sound whoosh |
| tiny_jump | here | repeat 3: hop 6 over 180 ms, hop 0 over 180 ms, sound boing (first only) |
| walk_backwards | bottom | Go walk gait backward, face idle |
| walk_sideways | bottom | Go walk gait side, head_tilt 8, arms wipe both (crab feel) |
| tiptoe | anywhere | crouch .35, Go creep, face alert, no sound; quiet_ok |
| confused | here | head_tilt 18, face thinking 1200, head_tilt -14, scratch right, head_tilt 0 |
| sit | here | crouch 1 over 500, face idle 6000, crouch 0; quiet_ok |
| nap | home | Go walk, lie 1 over 800, face sleeping 20000–40000 (random), lie 0, then `then = wake_up 1.0` in brain toml; quiet_ok |
| yawn | here | stretch both, head_tilt -10, face sleeping 900 (eyes shut stands in for the yawn), sound sleepy; quiet_ok |
| look_around | here | head_tilt -15 → 15 → 0 slow, face alert 2000; quiet_ok |
| blink | here | face sleeping 150 ×2 with 200 wait; quiet_ok |
| breathe | here | repeat 3: crouch .08 over 1500, crouch 0 over 1500; quiet_ok |
| scratch_head | here | arm any scratch, head_tilt 10 |
| clean_self | here | arm any rub, then other side rub, face pleased 800 |
| lean_edge | edge | Go walk, lean -12 (towards the edge side) over 600, wait 8000, lean 0; quiet_ok |
| wake_up | here | lie→0 handled; face sleeping 600, stretch both, hop 4, face pleased 800 |
| edge_peek | edge | Go walk; Nudge dx 70% of his width past the edge (the window may go partly off-screen for this step only), face alert 2500, head_tilt ±12, Nudge back |
| fix_voice_box | here | arm right thump, sound static, face annoyed 800, arm right thump, sound static, face idle |

Brain metadata:
- The energies follow the motion: fast_run is 3; tiny_jump, random_walk and walk_sideways are 2; the rest are 0–1.
- The cooldowns are 5–20 min. `nap` is 45 min and `fix_voice_box` is 30 min.
- `then`:
  - `fast_run → [tiny_jump 0.3]`
  - `nap → [wake_up 1.0]`
  - `fix_voice_box → [confused 0.4]`
  - `random_walk → [look_around 0.3]`
- `when = user_away` for `nap`.

- [ ] **Step 1: Write the failing parity test** in `crates/skipper-brain/tests/activities.rs`: read both TOML files via `include_str!("../../skipper/assets/choreography.toml")` and `include_str!("../assets/activities.toml")`, parse the top-level table keys and `[[activity]] id`s, and assert the two id sets are equal. Also add a body test, `builtin_has_every_e1_activity`, which loops over the 19 ids and asserts that `Catalogue::builtin().get(id)` is `Some` (so a typo'd field that gets skipped is caught).
- [ ] **Step 2:** Run `cargo test`. Expect FAIL.
- [ ] **Step 3:** Write the 19 scripts and the metadata.
- [ ] **Step 4:** Run `cargo test`. Expect PASS. Use `SKIPPER_PERFORM=<id>` to watch each one, and adjust timings until it reads well. Restart the brain with `./install.sh`, then watch him for 15 minutes, both while working and while idle.
- [ ] **Step 5:** Commit: `feat: first activities: walking, jumping, sitting, napping and more`

## Task 15: Offline fallback

**Files:**
- Create: `crates/skipper/src/act/fallback.rs`
- Modify: `crates/skipper/src/app/act.rs`

**Interfaces:**
- Produces: `pub struct Fallback { next: Instant, rng: fastrand::Rng, last: Option<&'static str> }`, with:
  - `pub fn new(now: Instant, seed: u64) -> Fallback`;
  - `pub fn due(&mut self, now: Instant, quiet: bool) -> Option<(&'static str, Place)>`, which picks from `[("look_around", Here), ("random_walk", Bottom), ("sit", Here), ("yawn", Here), ("blink", Here), ("scratch_head", Here)]`, never the same twice in a row, with quiet allowing only the `quiet_ok` ones. Gaps are 45–240 s;
  - `pub fn reset(&mut self, now: Instant)`.
- The app calls `due` only while `brain.offline()` and nothing is running. Fallback activities run with `from_brain = false`. When the brain comes online, `reset` is called and any running fallback activity finishes normally.
- [ ] **Step 1: Write failing tests:**
  - `nothing_before_the_first_gap`.
  - `never_twice_in_a_row` (200 picks).
  - `quiet_picks_only_quiet_ok`.
  - `gap_in_range`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement and wire.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Manual check: stop the brain service; within 4 min he does something; restart the brain.
- [ ] **Step 5:** Commit: `feat: he keeps busy when the brain is offline`

---

# Batch E2: reflexes and the work zone

## Task 16: Seeing the work zone and a fresh pointer

**Files:**
- Create: `crates/skipper/src/watch/zone.rs` (`pub mod zone;` in `watch/mod.rs`)
- Modify: `crates/skipper/src/app/act.rs` (`work_zone` becomes real), `crates/skipper/src/app.rs` (pointer polling)

**Interfaces:**
- Produces:
  - `pub fn work_zone(active: Option<Rect>, monitor: Rect, user_active_within_2min: bool) -> Option<Rect>`: no zone when the user isn't active. With an active window, the zone is its frame inflated by 24 px. When the active window is unknown, it's the middle third of the monitor (full height).
  - `pub struct PointerFeed { … }` with `saw(now, pos: Option<((i32, i32), bool)>)`, `fresh(now) -> Option<(i32, i32)>`, `velocity() -> (f32, f32)` (px/s, from the last 3 samples) and `clicked() -> Option<(i32, i32)>` (a button-down edge seen since the last call). The pointer counts as **stale** when its position hasn't changed for 3 s while `UserActive` says input is happening, which means it's over a Wayland-native window.
  - The app polls `x11.pointer()` at 10 Hz while visible and the user is active within 30 s, and at 30 Hz while the pointer is within 200 px of him; otherwise it doesn't poll. The poll runs in `about_to_wait` on its own deadline; there's no extra thread.
  - The active window rect comes from `X11::active_window()` + `frame_rect()` on each `UserEvent::Active` and once a second while running an activity.
- [ ] **Step 1: Write failing tests:**
  - `zone_inflates_the_active_frame`.
  - `no_zone_when_idle`.
  - `unknown_window_uses_middle_third`.
  - `pointer_goes_stale_when_still_while_active`.
  - `velocity_from_samples`.
  - `click_edge_reported_once`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement and wire the real `work_zone` into `Stage`. While an activity runs, if the zone now intersects his window, he stops the current `Go` and flies to `resolve(Place::Edge)` before carrying on. Make this a pure helper, `fn must_leave(at: Rect, zone: Option<Rect>) -> bool`, and test it.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Manual check: start `fast_run` via `SKIPPER_PERFORM`, with an X11 app (xterm) focused across the middle of the screen; he never crosses it.
- [ ] **Step 5:** Commit: `feat: he knows where you're working and keeps out`

## Task 17: Reflexes

**Files:**
- Create: `crates/skipper/src/act/reflex.rs`
- Modify: `crates/skipper/src/app/act.rs`, `crates/skipper/src/app.rs` (drag start/end hooks), `crates/skipper/src/app/brain.rs` (send `BodyEvent::Reflex`)

**Interfaces:**
- Consumes: `PointerFeed` (Task 16), `Place` and `resolve` (Task 10).
- Produces:

```rust
pub struct Senses { pub me: Rect, pub pointer: Option<(i32, i32)>, pub velocity: (f32, f32),
                    pub clicked: Option<(i32, i32)>, pub came_back: bool, pub went_away: bool,
                    pub active_changed_to: Option<Rect>, pub quiet: bool }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reflex {
    Flee { from: (i32, i32) },          // #52  pointer within 90 px and speed > 1200 px/s
    Follow { to: (i32, i32) },          // #51  pointer 150–400 px away, slow, user idle-ish; 1 in 4 chance
    Track { look: (f32, f32) },         // #56  pointer within 400 px: eyes only
    Poke { side: Side },                // #57  pointer within 50 px and still ≥ 1.5 s
    Flinch,                             // #60  click within 60 px of his rect
    WaveHello, WaveGoodbye,             // #54 #55
    LookAt { look: (f32, f32) },        // #59  a new active window: eyes towards its centre for 1.5 s
    LookAtUser,                         // #53  2% chance per minute while the user is idle: eyes centred, head_tilt 0, 2 s
}
pub struct Reflexes { cooldowns: HashMap<&'static str, Instant>, rng: fastrand::Rng }
impl Reflexes {
    pub fn new(seed: u64) -> Reflexes;
    /// At most one reflex per call; Track/LookAt are "soft" (don't interrupt activities).
    pub fn sense(&mut self, now: Instant, s: &Senses) -> Option<Reflex>;
}
pub fn interrupts(r: Reflex) -> bool;  // all but Track, LookAt, LookAtUser
```

  - **Cooldowns:** Flee 10 s, Follow 60 s, Poke 30 s, Flinch 3 s, waves 5 min. In quiet, only Track, LookAt and Flinch fire (Flinch without sound).
  - **Priority** when several qualify: Flinch > Flee > Poke > WaveHello/WaveGoodbye > Follow > LookAt > Track.
  - **The app's response to each reflex:**
    - `Flee`: stop the activity (`Interrupted`), resolve a spot 250 px directly away (clamped, outside the zone), drive or fly there at run speed, then `react(Alert, 800ms)`.
    - `Follow`: go to `NearPointer` at walk speed.
    - `Track`/`LookAt`: set `Pose::look` from the reflex (an override on the animator for 1.5 s; add `Animator::look_at(now, look, for)`).
    - `Poke`: `gesture(Tap)` toward the pointer side.
    - `Flinch`: `react(Alert, 600ms)` + hop 5, then `Boing`.
    - `WaveHello`: `gesture(Wave)` + `react(Pleased, 1.2s)`.
    - `WaveGoodbye`: `gesture(Wave)` + `react(Idle)`.
  - **Dragging** (#80) is handled in the existing drag code. At drag start: `stop_activity(Interrupted)`, `body.lie = 0`, `react(Alert)`, arms `Stretch` both (dangling), and send `Reflex { Dragged }`. At drag end: a short wobble (lean ±8 twice over 600 ms) and send `Reflex { Dropped }`.
  - The body sends `Reflex { kind }` for `Dragged`, `Dropped`, `Flinched` (as Poked's sibling), `Fled`, `Followed`, `WavedHello` and `WavedGoodbye`. A click *on* him stays `RobotClicked` as today.
  - **Presence:** `came_back` / `went_away` come from the idle readings: idle ≥ 15 min followed by active means came back; active followed by idle ≥ 15 min means went away. Make the edge detection a small pure helper in `reflex.rs`, `fn presence_edge(prev_idle: Duration, idle: Duration) -> Option<bool>`.
- [ ] **Step 1: Write failing tests** in `reflex.rs`, one per reflex trigger, plus:
  - `priority_flinch_beats_flee`.
  - `cooldowns_hold`.
  - `quiet_allows_only_soft_and_flinch`.
  - `interrupts_classification`.
  - `presence_edges`.
  - `no_pointer_no_pointer_reflexes`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement and wire the app responses as listed.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Manual check on an X11 app: whip the pointer at him (he flees), hover still beside him (he pokes), click beside him (he flinches), drag him (he dangles and wobbles), and leave for 15 min (he waves when you're back).
- [ ] **Step 5:** Commit: `feat: reflexes for the pointer, clicks, dragging and coming back`

## Task 18: Nudges and reminders stop beside your work

**Files:**
- Modify: `crates/skipper/src/app/nudge.rs` (visit target), `crates/skipper/src/app/act.rs` (expose `Stage`)

**Interfaces:**
- Consumes: `resolve`, `Stage` (Task 10), `work_zone` (Task 16).
- Produces: a pure `fn visit_target(pointer: Option<(i32, i32)>, stage: &Stage, rng) -> Option<(i32, i32)>`:
  - if the pointer is fresh and outside the zone, the current pointer-side target (unchanged behaviour);
  - otherwise `resolve(Place::NearWork)`;
  - otherwise `resolve(Place::NearPointer)`;
  - otherwise `None`, and the visit is skipped with the log line "nowhere to stand".
  The tap still happens on arrival, toward the zone side.
- Any running activity is interrupted when a visit starts (this is already in the priority order; check it).
- [ ] **Step 1: Write failing tests** in `nudge.rs`:
  - `visit_goes_to_pointer_outside_zone`.
  - `visit_stops_beside_the_zone_when_pointer_inside`.
  - `visit_never_lands_in_zone` (200 seeded runs).
  - `visit_skipped_when_nowhere`.
- [ ] **Step 2:** Run the tests. Expect FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test -p skipper`. Expect PASS. Manual check: with an X11 app focused and the pointer in it, trigger a mail nudge. One way is a test hook already used in earlier mail-nudge work; otherwise wait for real mail, and say so in the report. He lands beside the window, not on it.
- [ ] **Step 5:** Commit: `fix: nudges stop beside your work, never over it`

## Task 19: The brain hears reflexes

**Files:**
- Modify: `crates/skipper-brain/src/mind/mod.rs`, `crates/skipper-brain/src/persona/appraisal.rs`, `crates/skipper-brain/assets/appraisals.toml`, `crates/skipper-brain/src/mind/tests.rs`

**Interfaces:**
- Consumes: `BodyEvent::Reflex` (Task 7), `Routine::follow_up` and the scheduling from Task 13.
- Produces:
  - New `Appraisal` variants `Manhandled` (from `Dragged`) and `Welcomed` (from `WavedHello`), with level changes in `appraisals.toml`: Manhandled is irritation +0.15 and energy +0.05; Welcomed is energy +0.15 and pride +0.05. They're tuned in the toml, and the existing appraisal tests must still validate the file.
  - `Dropped`: if irritation > 0.6 and nothing is performing, schedule `confused` within 0–3 s. This is the "huff" until E3 adds `angry`.
  - Other reflex kinds are logged only.
- [ ] **Step 1: Write failing tests:**
  - `drag_irritates`.
  - `hello_cheers_him_up`.
  - `rough_drop_schedules_confused` (FakeClock; set irritation high via repeated drags).
  - `other_reflexes_change_nothing`.
- [ ] **Step 2:** Run `cargo test -p skipper-brain`. Expect FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test`. Expect PASS.
- [ ] **Step 5:** Commit: `feat: being dragged or welcomed moves his mood`

## Task 20: Wrap-up

- [ ] **Step 1:** Update the module layout in `.claude/CLAUDE.md` (add `act/` with its files, `watch/zone.rs`, `window/hitbox.rs`, `persona/routine.rs`, and the assets `choreography.toml` and `activities.toml`), and README's feature list and dev hook.
- [ ] **Step 2: CPU and RAM check.** Run `./install.sh`, restart the robot, leave him for 10 min with the user idle, and sample with `pidstat -p $(pgrep -x skipper) 5 24` and `ps -o rss= -p $(pgrep -x skipper)`. Expect an average %CPU under 2 between activities and RSS under 80 MB. If over, fix it first: common causes are polling the pointer while it isn't needed, or redrawing when the `FrameKey` hasn't changed.
- [ ] **Step 3:** Run `cargo test` and `cargo clippy --workspace --all-targets -- -D warnings`. Both should be clean.
- [ ] **Step 4:** Commit: `docs: module layout for the activity engine`
- [ ] **Step 5:** Report to the user: what to watch for, the `SKIPPER_PERFORM` hook, and that E3 (emotions) is the next plan.
