# Worn and Real Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Skipper looks like an old, rusty machine and the crew like one clean model, told apart by paint and badge.

**Architecture:** The painter (`render/solid.rs`) loses its ink line and gains a better lamp and a shadow pass over its
depth picture. His paint is weathered once, when his sides are painted (`render/age.rs`). The crew stop being him in
another paint and get their own model (`render/crew.rs`); what they do reaches the body as `Hand.duty`.

**Tech Stack:** as it is. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-26-worn-and-real-design.md`. `docs/superpowers/mockups/worn-and-real/` holds
the approved pictures, drawn by a sketch whose colours, shapes and numbers were taken over.

## Global Constraints

- 20% of a core while he moves: at 30 frames a second no more than 6 ms a frame for everything. Drawing (`bench_draw`):
  turning at most 4.5 ms, only the face at most 2.5 ms.
- `RobotRenderer::new(2.0)` in at most 0.1 s.
- The face takes no shadow. No activity, sound, line or database changes.
- `cargo test`, `cargo clippy --workspace --all-targets` and `cargo fmt --check` clean after each task.
- Commit only when the user asks.

## Review Focus

1. A brain older than the body sends no `duty`: the gear, not a dropped message (Task 3 `an_older_hand_gets_the_gear`).
2. A member who takes two of the three kinds: the gear, not the first one's badge (Task 3 `the_badge_follows_the_jobs`).
3. A screen at 1.0 or 1.25: the crew are 80 to 100 px wide, and their eyes still show where they look (Task 2
   `eyes_show_at_the_smallest_size`).
4. Without the ink he is a little smaller: clicks still land wherever he is drawn (`he_clicks_wherever_he_is_drawn`).
5. Something in his hands or an arm out at night, on a dark or a light wallpaper: still told apart from him without an
   outline (Task 4, looked at).

---

### Task 1: The light, the shadows and his old paint

**Files:** Create `crates/skipper/src/render/age.rs`. Modify `render/{solid,figure,robot,mod}.rs`.

**Interfaces:** Produces `Canvas::shade(&mut self, scale: f32)`, called once before `onto`; `Canvas.gloss: f32`,
`Canvas.dusty: bool`; `age::{aged, near, noise, cloud}`; `figure::{plate, sideways, upward, groove}` for the crew.
`Mesh.ink` and `INK_W` are gone.

- [x] Failing tests in `solid.rs`: `nothing_is_drawn_round_the_edge` (replaces the ink test: px just outside the block
  are clear), `what_stands_in_front_casts_a_shadow` (a wide block behind a small one: darker down and to the right of the
  small one than up and to the left), `glass_takes_no_shadow`. In `age.rs`: `rust_gathers_where_the_weather_gets_at_it`
  (wear 1 is mostly brown, wear 0 mostly yellow).
- [x] Light and materials as in the sketch. `shade` works on a picture of the depth at the final size, padded, a row at
  a time, so the compiler can do several at once. `aged` works out how far the rust has got once per pixel and looks it
  up for the slope and the stains.
- [x] His sides as in the sketch, for his own paint only; dead ink and rust-dot code removed.
- [x] Tests pass; `bench_draw` within the limits above.

### Task 2: One model for the crew

**Files:** Modify `render/crew.rs`, `render/corner.rs`, `render/{figure,robot}.rs` (his repainting goes).

**Interfaces:** Consumes Task 1. Produces `crew::drawn(hand: Hand, beat: u8, scale: f32) -> Rc<Pixmap>`; `beat` 0 to 3.
`Hand.duty: Duty` comes with this task, as Task 3's first step.

- [x] Failing tests in `crew.rs`: `each_paint_and_badge_differs`, `eyes_show_at_the_smallest_size` (looking left and
  right differ at scale 1), `nothing_is_cut_off` (clear edge at 1.0, 1.25, 2.0 for every mood and beat),
  `only_work_moves` (beats differ for `Thinking` only).
- [x] The sketch's `agent.rs` becomes `crew.rs`. Mood to eyes: `Thinking` looks left, ahead, right, ahead with the lamp
  0.25, 0.65, 1, 0.65; `Pleased` smiles; `Alert` and `Annoyed` slope the shutters; `Sleeping` nearly shut; `Idle` calm.
- [x] `RobotRenderer::painted`, `Figure`'s coat, `repaint` and `repainted` removed.

### Task 3: The badge, from the jobs they take

**Files:** Modify `skipper-protocol/src/{message,lib}.rs`, `tests/wire.rs`; `skipper-brain/src/{crew,panel}.rs`,
`src/mind/crew.rs`, `assets/panel/{panel.js,panel.css,index.html}`; six pictures become `assets/panel/crew.webp`.

**Interfaces:** Produces `enum Duty { Research, CatchUp, Fix, #[default] Several }` (snake_case),
`Hand { paint, mood, #[serde(default)] duty }`, `Member::duty(&self) -> Duty`.

- [x] Failing tests: `an_older_hand_gets_the_gear` (`{"paint":"blue","mood":"idle"}` parses to `Several`),
  `the_badge_follows_the_jobs` (each one alone; two and three give `Several`), a body is told again when a member at
  work gets other jobs.
- [x] `crew.webp`: 6 paints across, 4 badges down, 480x420 each, written by `crew_pictures`. The panel shows the right part
  of it and follows what is ticked.

### Task 4: Look, measure, install

- [x] Pictures of every face, arm move, posture, cube, desk, bolt and flame, and the corner; looked at one by one, on
  light and dark.
- [x] A hidden test desktop with a real robot and three at work: CPU and memory over a minute, at rest and moving.
- [x] README, the design; both programs installed.
