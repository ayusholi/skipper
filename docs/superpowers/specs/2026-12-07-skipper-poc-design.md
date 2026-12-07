# Skipper POC — Design

Date: 2026-12-07 · Status: approved

## Intent

Skipper is a personal desktop companion: long-term a sarcastic, witty, proactive
little robot (Bender-like attitude, original design). This POC only proves the
"body": a tiny animated robot living in the bottom-right corner of the laptop
screen, which talks back when clicked. The code must stay modular so a
personality/LLM layer, proactive reminders, system tray and start-on-login can be
added later without rewrites.

## Goals

- Single Rust binary, runs on the user's laptop.
- Borderless, transparent, always-on-top window, ~120×120 logical px, pinned to the
  bottom-right of the primary monitor's work area.
- Original vector robot: boxy head, antenna, two expressive eyes, small mouth.
- Idle animation: blink every few seconds (randomised), slight vertical bob.
- Left click (without dragging) → speech bubble with a random sarcastic one-liner
  from a local list of 15–20 original lines; auto-hides after a few seconds.
- Drag to move; position saved to a config file and restored on next start.
- Quit via right-click menu or Ctrl+Q (Esc also closes an open menu/bubble).
- No taskbar / dock / Alt-Tab entry if the platform allows it.

## Non-goals (POC)

LLM, reminders, tray icon, autostart, sound, settings UI, multi-language, Wayland-native
or Windows/macOS support, packaging.

## Anti-goals

- Noticeable idle CPU use (target: well under 1% when idle).
- A large invisible window that swallows clicks meant for apps underneath.
- Any copyrighted art or quoted lines.

## Constraints (verified on the user's machine)

- Ubuntu 26.04.1, GNOME Shell 50.1, Wayland session with XWayland on `:0`.
- Rust 1.100.0.
- Primary monitor `eDP-1` 3456×2160 at 2× scale, positioned at (5120, 2246) in the X
  root; external `DP-5` 5120×2880 at (0,0).
- Ubuntu dock on the LEFT (autohide, intellihide), top bar at top; nothing at the
  bottom-right. `_NET_WORKAREA` is the union of monitors (useless);
  `_GTK_WORKAREAS_D0` holds per-monitor work areas and is the source of truth.
- Wayland forbids self-positioning/always-on-top and GNOME lacks layer-shell, so the
  POC forces X11 (XWayland). `WINIT_UNIX_BACKEND` was removed in winit 0.29; use
  `EventLoopBuilderExtX11::with_x11()` in code.
- Xft.dpi = 192 → winit scale factor 2.0; draw at physical resolution.
- No apt packages needed: winit dlopens X11/xkbcommon (installed), x11rb is pure Rust,
  fonts come from the system (`/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf`).

## Approaches

1. **winit + tiny-skia, presenting via x11rb `PutImage` on the 32-bit ARGB visual**
   (chosen). Small, idle-cheap, full control of X11 hints. Cost: we hand-roll text,
   bubble and menu.
2. winit + softbuffer + tiny-skia. Less code, but softbuffer 0.4.8 documents the top
   byte as must-be-zero: no supported per-pixel alpha. Rejected.
3. eframe/egui with a transparent viewport. Fast to get UI, but much heavier, GPU
   based, less control over X11 hints and window placement. Rejected.

## Design

### Crates
`winit 0.30` (default-features off, `x11` + `rwh_06`), `tiny-skia 0.12`,
`x11rb 0.14`, `fontdue 0.9`, `serde` + `toml` + `directories` for config,
`fastrand` for blink timing and line choice. Ask before adding anything big.

### Windows
- **Robot window**: 120×120 logical, `with_transparent(true)`, `with_decorations(false)`,
  `WindowLevel::AlwaysOnTop`, `with_resizable(false)`, X11 window type `Utility`.
  After creation, via x11rb: `_NET_WM_STATE_SKIP_TASKBAR` + `_NET_WM_STATE_SKIP_PAGER`
  + `_NET_WM_STATE_ABOVE`, `_NET_WM_DESKTOP = 0xFFFFFFFF` (all workspaces).
- **Bubble window** and **menu window**: separate small transparent popups created on
  demand, positioned above/left of the robot and clamped to the work area. Keeps the
  robot window small so it never blocks clicks elsewhere.

### Rendering
tiny-skia `Pixmap` (premultiplied RGBA) → swap to BGRA → `PutImage` ZPixmap depth 32
via a separate x11rb connection onto the winit window id (from `raw-window-handle`).
Redraw only on animation ticks: `ControlFlow::WaitUntil(next_frame)` at ~30 fps while
bobbing/blinking; the bob is slow, so 30 fps is plenty.

### Input
- Left press → remember point; move > 4 px → `window.drag_window()` (WM-driven move).
  Release without drag → toggle bubble.
- On `Moved` event → debounce, then save position.
- Right press → show menu (Say something / Quit). Ctrl+Q quits when focused.

### Positioning
Read `_GTK_WORKAREAS_D<current desktop>`, pick the rectangle intersecting the primary
output (via RandR `GetOutputPrimary`), place at bottom-right minus 16 px margin.
On start, if the saved position isn't fully inside any work area, fall back to default.

### Modules
```
src/main.rs          startup, forces X11
src/app.rs           ApplicationHandler; wires everything
src/platform/x11.rs  hints, work areas, PutImage presenter (only OS-specific code)
src/render/robot.rs  robot drawing from a Pose (eye openness, bob offset, mood)
src/render/bubble.rs speech bubble
src/render/menu.rs   context menu
src/render/text.rs   fontdue wrapper, word wrap
src/animation.rs     blink/bob state machine, pure & time-injected (testable)
src/brain.rs         trait Brain { fn on_click(&mut self) -> String } — LLM/reminders plug in here
src/lines.rs         the 18 one-liners
src/config.rs        ~/.config/skipper/config.toml load/save
```

### Testing
Unit tests for pure logic: work-area selection and clamping, config round-trip,
animation timing, brain line choice. Visual behaviour verified manually after each
milestone with a written "what to check on screen" list.

## Milestones
1. Transparent on-top window bottom-right, skip-taskbar, Ctrl+Q.
2. Static robot drawing.
3. Blink + bob, idle CPU check.
4. Drag + saved position + off-screen recovery.
5. Click → speech bubble with one-liners.
6. Right-click menu + README.

## Builder's calls (left open)
Exact robot proportions/colours, bubble timing, line wording, frame rate tuning.
Defaults set without objection: start on the laptop screen even with the external
monitor connected; visible on all workspaces; one git commit per milestone.
