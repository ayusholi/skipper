# Skipper

A tiny, sarcastic desktop robot that lives in the bottom-right corner of your screen.
He blinks, bobs, rolls on his tread when you drag him, talks back when you poke him,
and pulls a face on his dot-matrix screen when something happens on your laptop.

This is the proof of concept: one Rust binary, no LLM yet.

## Run

```sh
cargo run --release
# or, to cycle through every system-event face every 4 s:
cargo run --release -- --demo
```

Linux on X11 or XWayland only. On a GNOME Wayland session Skipper forces the X11
backend, so XWayland must be available (it is by default on Ubuntu).

## Controls

| Action | What happens |
| --- | --- |
| Left-click Skipper | He says something (click again, or click the bubble, to dismiss) |
| Drag Skipper | Move him; his position is remembered |
| Right-click Skipper | Menu: **Say something** / **Quit Skipper** |
| `Esc` | Close the menu or speech bubble |
| `Ctrl+Q` | Quit (Skipper's window needs keyboard focus) |

## What he reacts to

His face changes, with no speech, when:

- the charger is plugged in or pulled out
- the battery drops to 20 % and again at 10 % (only while unplugged)
- Wi-Fi is switched on or off
- Bluetooth is switched on or off

These are read from `/sys/class` every 2 seconds, which costs almost no CPU.

## Config

`~/.config/skipper/config.toml` stores the window position. Delete it to send Skipper
back to the default corner. A corrupt file is ignored, and Skipper starts with defaults.

## Known GNOME quirks

- Fullscreen apps and videos cover him. That's GNOME's stacking rule for "always on top".
- `Ctrl+Q` and `Esc` only work while his window has keyboard focus. GNOME doesn't give
  focus to tool windows on its own, so click him first, or use the right-click menu.
- With mixed-DPI monitors, XWayland scales everything to one factor, so he may look
  slightly soft on one of the screens.

## Layout

```
src/main.rs         startup, forced-X11 event loop, system watcher
src/app.rs          windows, input, animation loop
src/animation.rs    blink, bob, talking, reactions, head-lag physics
src/system.rs       sysfs snapshot + event detection
src/reactions.rs    event -> face
src/brain.rs        what he says (swappable for an LLM later)
src/render/         robot, dot-matrix face, speech bubble, menu, text
src/platform/x11.rs EWMH hints, work areas, pixel upload
```
