# Skipper POC Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tiny transparent, always-on-top animated robot in the bottom-right of the laptop screen that talks back on click, can be dragged, and remembers where it was.

**Architecture:** winit 0.30 forced onto X11 (XWayland) owns windows and input; tiny-skia draws into a premultiplied RGBA pixmap; a separate x11rb connection pushes pixels with `PutImage` onto the window's 32-bit ARGB visual and sets EWMH hints. Pure logic (geometry, animation, config, brain) lives in OS-free modules with unit tests.

**Tech Stack:** Rust 1.100, winit 0.30 (`x11`, `rwh_06`), tiny-skia 0.12, x11rb 0.14 (`randr`), fontdue 0.9, serde/toml/directories, fastrand.

**Spec:** `docs/superpowers/specs/2026-12-07-skipper-poc-design.md`

## Global Constraints

- Robot window 120×120 **logical** px; scale factor is 2.0 here → render at `window.inner_size()` physical px, never hard-code 240.
- Always force X11: `EventLoop::builder().with_x11()`. No Wayland code paths.
- Work area comes from `_GTK_WORKAREAS_D<n>`, never `_NET_WORKAREA`. Margin from work-area edge: 16 logical px.
- All OS-specific code in `src/platform/x11.rs` only.
- Idle CPU well under 1%: never `ControlFlow::Poll`; use `WaitUntil`.
- Pixels handed to X are premultiplied BGRA (tiny-skia gives premultiplied RGBA → swap R/B).
- Config file: `~/.config/skipper/config.toml` (via `directories::ProjectDirs::from("", "", "skipper")`).
- One-liners: 18, original, no quotes from Futurama or anything else.
- No new crates beyond the stack above without asking the user.
- After each task: `cargo test`, `cargo clippy -- -D warnings`, `cargo run`, then give the user a "check on screen" list and wait for their OK before committing.

## Review Focus

1. **Saved position on a monitor that is now gone/moved** (external unplugged) → robot must reappear at default bottom-right, not off-screen. Test: `restore_rejects_offscreen_position` (Task 4).
2. **Corrupt or partial config file** → start with defaults, don't crash, overwrite on next save. Test: `load_corrupt_config_gives_default` (Task 4).
3. **`_GTK_WORKAREAS` missing** (other WM / session) → fall back to the primary output rect. Test: `pick_work_area_falls_back_to_output` (Task 1).
4. **Click that wiggles 1–3 px** must count as a click, not a drag. Test: `small_motion_is_click` (Task 4).
5. **Bubble near screen edge** (robot dragged to top-left) → bubble clamped inside the work area. Test: `bubble_clamped_to_work_area` (Task 5).

---

## File Map

```
Cargo.toml
src/main.rs           startup: forced-X11 event loop, run App
src/app.rs            winit ApplicationHandler; owns windows, Animator, Brain, Config
src/geometry.rs       Rect, work-area picking, default position, clamping, click/drag threshold
src/platform/mod.rs   pub mod x11;
src/platform/x11.rs   X11 struct: hints, work areas, primary output, Presenter
src/render/mod.rs     pub mod robot, bubble, menu, text;
src/render/robot.rs   draw_robot(&mut Pixmap, &Pose)
src/render/text.rs    Text (fontdue) + wrap
src/render/bubble.rs  draw_bubble / bubble_size
src/render/menu.rs    draw_menu / menu hit-testing
src/animation.rs      Animator, Pose
src/brain.rs          trait Brain, LocalLines
src/lines.rs          LINES: [&str; 18]
src/config.rs         Config load/save
README.md             (Task 6)
```

---

### Task 1: Transparent on-top window, bottom-right, skip-taskbar, Ctrl+Q (Milestone 1)

**Files:** Create `Cargo.toml`, `src/main.rs`, `src/app.rs`, `src/geometry.rs`, `src/platform/{mod,x11}.rs`.

**Interfaces — Produces:**
- `geometry::Rect { x: i32, y: i32, w: i32, h: i32 }` (`Copy, Debug, PartialEq`) with `fn contains_rect(&self, other: &Rect) -> bool`, `fn intersect_area(&self, other: &Rect) -> i64`.
- `geometry::pick_work_area(areas: &[Rect], primary_output: Rect) -> Rect` — area with largest intersection with the output; if none intersect / empty, returns `primary_output`.
- `geometry::bottom_right(area: Rect, w: i32, h: i32, margin: i32) -> (i32, i32)`.
- `platform::x11::X11::connect() -> anyhow`-free `Result<X11, Box<dyn Error>>`; methods `primary_output(&self) -> Option<Rect>` (RandR `GetOutputPrimary` + `GetCrtcInfo`), `work_areas(&self) -> Vec<Rect>` (reads `_NET_CURRENT_DESKTOP`, then `_GTK_WORKAREAS_D{n}`), `apply_companion_hints(&self, win: u32)` (ClientMessage to root: `_NET_WM_STATE` add `SKIP_TASKBAR`+`SKIP_PAGER`, then `ABOVE`+`STICKY`; `_NET_WM_DESKTOP` = `0xFFFFFFFF`), and `Presenter::new(&X11, win: u32) -> Presenter` with `present(&mut self, pm: &tiny_skia::Pixmap)` (create GC once; `PutImage` ZPixmap, depth 32; split into chunks if request exceeds `maximum_request_bytes`).

- [ ] **Step 1:** `cargo init --name skipper`; add deps: `winit = { version = "0.30", default-features = false, features = ["x11", "rwh_06"] }`, `tiny-skia = "0.12"`, `x11rb = { version = "0.14", features = ["randr"] }`. Expected: `cargo build` succeeds.
- [ ] **Step 2: Failing tests in `geometry.rs`**
  - `pick_work_area_prefers_primary`: areas `[Rect{5254,2310,3322,2096}, Rect{0,0,5120,2880}]`, primary `Rect{5120,2246,3456,2160}` → first.
  - `pick_work_area_falls_back_to_output`: `areas = []` → returns primary.
  - `bottom_right_uses_margin`: `bottom_right(Rect{5254,2310,3322,2096}, 240, 240, 32) == (5254+3322-240-32, 2310+2096-240-32)`.
- [ ] **Step 3:** Run `cargo test geometry` → FAIL (not defined). Implement. Run → PASS.
- [ ] **Step 4:** `main.rs`: build event loop with `with_x11()`, `run_app(&mut App::default())`. `app.rs` `resumed`: create window with `with_inner_size(LogicalSize(120,120))`, `with_transparent(true)`, `with_decorations(false)`, `with_resizable(false)`, `with_window_level(AlwaysOnTop)`, `with_x11_window_type(vec![WindowType::Utility])`, `with_name("skipper","skipper")`, position from `bottom_right(pick_work_area(..), w_phys, h_phys, 16*scale)` with `PhysicalPosition`. Get X window id from `window.window_handle()` → `RawWindowHandle::Xlib(h).window as u32` (or `Xcb`). Call `apply_companion_hints`. On `RedrawRequested`: fill pixmap with semi-transparent teal circle (placeholder, proves alpha), `present`. `KeyboardInput` with Ctrl + `KeyQ` → `event_loop.exit()`.
  - If the robot window's visual isn't depth 32, log it once on stderr (helps debugging transparency).
- [ ] **Step 5:** `cargo clippy -- -D warnings && cargo run`. **User checks:** a soft teal circle in the bottom-right of the *laptop* screen, corners see-through (no black square), stays above a maximised window, no Skipper icon in the dock or Alt-Tab, visible after switching workspace, click it then Ctrl+Q quits.
- [ ] **Step 6:** Commit `feat: transparent always-on-top companion window`.

### Task 2: Static robot drawing (Milestone 2)

**Files:** Create `src/render/{mod,robot}.rs`, `src/animation.rs` (only `Pose`). Modify `app.rs`.

**Interfaces — Produces:** `animation::Pose { eye_open: f32 /*0..=1*/, bob: f32 /*logical px, + = down*/ , look: (f32, f32) /*-1..=1 pupil offset*/ }` with `Pose::rest()` = `{1.0, 0.0, (0.0, 0.0)}`. `render::robot::draw_robot(pm: &mut Pixmap, pose: &Pose, scale: f32)` — clears to transparent, draws in a 120×120 logical box scaled by `scale`.

Design (builder may tune): steel-blue rounded-rect head ~84×64 with dark outline, two round white eyes with dark pupils (`eye_open` squashes eye height; at 0 draw a line), small slightly smug asymmetric mouth, antenna stalk with a warm amber ball tip, little bolt dots on the sides, soft drop shadow ellipse at bottom.

- [ ] **Step 1: Test** `robot_corners_transparent_center_opaque`: 240×240 pixmap, `draw_robot(..., &Pose::rest(), 2.0)` → pixel (0,0) alpha 0, pixel (120,120) alpha 255.
- [ ] **Step 2:** Run → FAIL; implement with tiny-skia paths; run → PASS.
- [ ] **Step 3:** Replace placeholder circle in `app.rs`. `cargo run`. **User checks:** robot looks crisp (not blurry—proves 2× rendering), boxy head, antenna, two eyes, mouth, edges anti-aliased against desktop, no dark fringe around outline.
- [ ] **Step 4:** Commit `feat: draw Skipper robot`.

### Task 3: Blink and bob (Milestone 3)

**Files:** Modify `src/animation.rs`, `src/app.rs`.

**Interfaces — Produces:** `Animator::new(start: Instant, seed: u64)`, `fn pose(&mut self, now: Instant) -> Pose`, `fn next_frame(&self, now: Instant) -> Instant` (now + 33 ms). Bob: `bob = 2.0 * sin(2π·t/3.0s)` logical px. Blink: closes over 80 ms, opens over 120 ms; gap random 2.5–6 s via `fastrand::Rng::with_seed(seed)`; 1 in 6 blinks is a double blink.

- [ ] **Step 1: Tests**
  - `bob_stays_within_two_px`: sample 0..10 s every 10 ms, `|bob| <= 2.0`.
  - `eyes_open_most_of_the_time`: over 60 s at 10 ms steps, ≥ 90% of samples have `eye_open == 1.0`, and at least 8 samples have `eye_open < 0.2`.
  - `blink_gap_in_range`: consecutive blink starts are 2.5–6 s apart (double-blink second blink excepted, ≤ 0.4 s).
- [ ] **Step 2:** Run → FAIL; add `fastrand = "2"`; implement; run → PASS.
- [ ] **Step 3:** In `app.rs`: `about_to_wait` → `request_redraw()` when `now >= next`, `set_control_flow(WaitUntil(next_frame))`.
- [ ] **Step 4:** `cargo run`, then `top -p $(pgrep skipper)` for 20 s. **User checks:** gentle bob, blinks every few seconds, occasional double blink, no flicker/tearing; CPU column stays low (report the number; target < 1–2%; if higher, drop to 20 fps).
- [ ] **Step 5:** Commit `feat: idle blink and bob animation`.

### Task 4: Drag and remembered position (Milestone 4)

**Files:** Create `src/config.rs`. Modify `geometry.rs`, `app.rs`, `Cargo.toml` (`serde` w/ derive, `toml`, `directories`).

**Interfaces — Produces:**
- `config::Config { position: Option<(i32, i32)> }` (serde, default); `Config::load_from(path: &Path) -> Config` (missing/corrupt → `Default`, warn on stderr), `fn save_to(&self, path: &Path) -> io::Result<()>` (create dirs; write temp file then rename), `config::default_path() -> PathBuf`.
- `geometry::restore_position(saved: Option<(i32,i32)>, size: (i32,i32), areas: &[Rect], fallback: (i32,i32)) -> (i32,i32)` — saved only if the whole window rect lies inside one area.
- `geometry::DRAG_THRESHOLD_PX: f64 = 4.0` (logical); `geometry::is_drag(start: (f64,f64), now: (f64,f64), scale: f64) -> bool`.

- [ ] **Step 1: Tests**
  - `config_round_trip` (tempdir under `std::env::temp_dir()` + unique name): save `Some((10,20))`, load → equal.
  - `load_missing_config_gives_default`, `load_corrupt_config_gives_default` (file contains `position = "nope`).
  - `restore_rejects_offscreen_position`: saved `(100, 100)` with areas only the laptop rect → fallback.
  - `restore_accepts_onscreen_position`.
  - `small_motion_is_click`: 3 logical px at scale 2 (6 physical) → `false`; 5 logical → `true`.
- [ ] **Step 2:** Run → FAIL; implement; run → PASS.
- [ ] **Step 3:** `app.rs`: left press → record cursor pos; `CursorMoved` past threshold while pressed → `window.drag_window()` and mark dragging; `WindowEvent::Moved(p)` → store, save after 500 ms of no moves (handled in `about_to_wait`); startup uses `restore_position`.
- [ ] **Step 4:** `cargo run`. **User checks:** drag it to the middle of the laptop screen; it follows the pointer; quit (Ctrl+Q); `cat ~/.config/skipper/config.toml` shows a position; rerun → it reappears there. Then edit the file to `position = [-9999, 0]`, rerun → back to bottom-right.
- [ ] **Step 5:** Commit `feat: drag to move and remember position`.

### Task 5: Speech bubble with one-liners (Milestone 5)

**Files:** Create `src/lines.rs`, `src/brain.rs`, `src/render/{text,bubble}.rs`. Modify `app.rs`, `geometry.rs`, `Cargo.toml` (`fontdue`).

**Interfaces — Produces:**
- `lines::LINES: [&str; 18]` — original, sarcastic, ≤ 70 chars each.
- `trait Brain { fn on_click(&mut self) -> String; }`; `LocalLines::new(seed: u64)` implements it, never repeats the previous line.
- `render::text::Text::load_system() -> Option<Text>` (tries `/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf`, then `fc-match -f %{file} sans`); `fn wrap(&self, s: &str, px: f32, max_w: f32) -> Vec<String>`; `fn draw(&self, pm: &mut Pixmap, s: &str, x: f32, y: f32, px: f32, rgba: [u8;4])`.
- `render::bubble::bubble_size(text: &Text, line: &str, scale: f32) -> (u32, u32)` (max width 220 logical, 14 px font, 10 px padding, tail 10 px); `draw_bubble(pm, text, line, scale)` — white rounded rect, dark outline, tail pointing down-right toward the robot.
- `geometry::place_bubble(robot: Rect, bubble: (i32,i32), area: Rect) -> (i32,i32)` — above-left of robot, clamped inside `area`.

- [ ] **Step 1: Tests**
  - `lines_are_eighteen_and_short`: len 18, each `chars().count() <= 70`, all unique.
  - `local_lines_never_repeats_back_to_back`: 200 calls.
  - `wrap_respects_width` (skip if `Text::load_system()` is `None`): every wrapped line measures ≤ max_w.
  - `bubble_clamped_to_work_area`: robot at work-area top-left → bubble rect fully inside area.
- [ ] **Step 2:** Run → FAIL; implement; run → PASS.
- [ ] **Step 3:** `app.rs`: left release without drag → if bubble open, close it; else create bubble window (same attributes as robot but `WindowType::Tooltip`, no focus: `with_active(false)`), size/position from above, apply hints, draw once. Auto-close after 6 s. Robot shows a "talking" pose (mouth open) while bubble is up — add `talking: bool` to `Pose`. Bubble follows if the robot is dragged.
- [ ] **Step 4:** `cargo run`. **User checks:** click → bubble with a sarcastic line above-left, text sharp and wrapped, tail points at Skipper; click again → closes; leave → disappears after ~6 s; drag robot to top-left corner and click → bubble still fully on screen; no dock icon appears for the bubble.
- [ ] **Step 5:** Commit `feat: speech bubble with sarcastic one-liners`.

### Task 6: Right-click menu and README (Milestone 6)

**Files:** Create `src/render/menu.rs`, `README.md`. Modify `app.rs`.

**Interfaces — Produces:** `enum MenuItem { Talk, Quit }`; `render::menu::ITEMS: [(MenuItem, &str); 2] = [(Talk, "Say something"), (Quit, "Quit Skipper")]`; `menu_size(text, scale) -> (u32,u32)`; `draw_menu(pm, text, hovered: Option<usize>, scale)`; `hit_test(y_logical: f64) -> Option<usize>`.

- [ ] **Step 1: Tests** `hit_test_maps_rows` (row height 28 logical, 6 px top padding: y=10 → 0, y=40 → 1, y=200 → None).
- [ ] **Step 2:** Run → FAIL; implement; run → PASS.
- [ ] **Step 3:** `app.rs`: right press → open menu window (`WindowType::PopupMenu`) next to robot, clamped with `place_bubble`-style helper; hover highlights; click item acts; `Focused(false)` or Esc closes it; Esc also closes bubble.
- [ ] **Step 4:** README: what it is, `cargo run --release`, controls, config location, X11/XWayland note, known GNOME quirks (fullscreen apps cover it; Ctrl+Q needs focus).
- [ ] **Step 5:** `cargo run --release`. **User checks:** right-click → small menu; hover highlight; "Say something" shows bubble; clicking elsewhere closes menu; "Quit Skipper" exits.
- [ ] **Step 6:** Commit `feat: right-click menu and README`.
