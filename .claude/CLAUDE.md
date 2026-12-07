# Skipper

A tiny original desktop robot that lives in the bottom-right corner of my Ubuntu (GNOME) laptop.
Single user (me), local-first, written in Rust. Personal project, no repo yet.

## Stack (keep it)
- winit 0.30, X11 backend only (runs under XWayland on GNOME Wayland)
- x11rb 0.14 (+randr) for window hints, always-on-top, positioning, and reading other windows
- tiny-skia for drawing, fontdue for text
- serde + toml for config, directories for paths, fastrand for randomness
- Add new crates only when a step needs them; prefer small, pure-Rust crates. Check the current version and API docs before using a crate.

## Rules
- The robot window never takes keyboard focus unless I open the input box.
- Idle CPU under 2%, RAM under 80 MB. No busy loops: sleep until the next frame or event; drop to a low frame rate when nothing animates.
- A panic or error in any feature (watcher, sound, tray, LLM) must not kill the robot. Log it and carry on.
- Config: `~/.config/skipper/config.toml` (create with defaults if missing). Data: `~/.local/share/skipper/`. Logs: `~/.local/state/skipper/`.
- Nothing leaves the laptop unless a feature that needs the internet is switched on in config.
- Skipper never closes, kills or changes anything without my confirmation in that moment.
- Close apps politely (ask the window to close), never kill a process.

## Module layout
src/main.rs        event loop wiring only
src/window/        X11 window setup, always-on-top, positioning, drag
src/render/        face, moods, animations, speech bubble, input box
src/voice/         personality: quip bank, sass level, line picking (text only)
src/sound/         synthesized robot beeps
src/tasks/         reminders, timers, break nudges, greeting
src/watch/         idle detection, app watcher
src/tray/          tray icon and menu
src/config.rs      config load/save

## Personality (for all text Skipper shows)
Skipper is an original small robot who talks like a dry, decisive field commander.
Short (1-3 sentences), useful part first, joke optional and last. Deadpan. Light tactical words
(objective, intel, perimeter, stand down) only now and then. No emoji, no slang, no catchphrases,
no quotes from films or shows, no references to penguins or any other characters.
Protective of me: when something is serious, drop the jokes and be plain and kind.
Sass level 0-3 from config: 0 plain and polite, 3 full commander. Never cruel.