# Skipper

A tiny original desktop robot that lives in the bottom-right corner of my Ubuntu (GNOME) laptop.
Single user (me), local-first, written in Rust. Personal project in a local git repo.

## Stack (keep it)
Body:
- winit 0.30, X11 backend only (runs under XWayland on GNOME Wayland)
- x11rb 0.14 (+randr) for window hints, always-on-top, positioning, and reading other windows
- tiny-skia for drawing, fontdue for text
- serde + toml for config, directories for paths, fastrand for randomness
- tokio-tungstenite for the link to the brain, on its own thread

Brain: tokio + axum, rusqlite (bundled), jiff for time, keyring, tracing.

- Add new crates only when a step needs them; prefer small, pure-Rust crates. Check the current version and API docs before using a crate.

## Rules
- The robot window never takes keyboard focus unless I open the input box.
- CPU low at rest, up to 20% of one core while animating, never in the way of other work. No fixed RAM limit: keep it sensible and say so when it grows. No busy loops: sleep until the next frame or event; drop to a low frame rate when nothing animates.
- A panic or error in any feature (watcher, sound, tray, LLM) must not kill the robot. Log it and carry on.
- Config: `~/.config/skipper/config.toml` for the body, `~/.config/skipper/brain.toml` for the brain
  (create with defaults if missing). Quiet hours are set in both and should match. Data: `~/.local/share/skipper/`. Logs: `~/.local/state/skipper/`.
- Nothing leaves the laptop unless a feature that needs the internet is switched on in config.
- Skipper never closes, kills or changes anything without my confirmation in that moment.
- Close apps politely (ask the window to close), never kill a process.

## Module layout
```
crates/skipper/src/          the body
  main.rs                    event loop wiring only
  app.rs, app/               windows, input, bubbles, badges, doing what the brain says
  app/focus.rs, usage.rs     the focus countdown; adding up screen time
  app/perform.rs, reflexes.rs  running activities (travel, zone, fallback, SKIPPER_PERFORM hook); reflexes
  app/weight.rs              the springs that turn him and give him weight, and which way he faces
  app/corner.rs              the window with the crew, his cubes, plant, crate and painting (render/corner.rs, crew.rs)
  act/                       activity engine: script.rs, player.rs, place.rs, fallback.rs (offline), reflex.rs
  window/                    X11 window setup, always-on-top, positioning, drag, flight, hitbox.rs (shape)
  render/                    face, moods, animations, speech bubble, input box, menu, badges
  render/robot.rs            his pose, the kept pictures, shadow, flame, sparks; figure.rs: his 3D shape and paint;
                             solid.rs: the painter that draws it
  sound/                     synthesized robot beeps
  watch/                     idle, fullscreen, app and system watchers; zone.rs (work zone he keeps out of);
                             shell.rs (every window, from the GNOME add-on)
  tray/                      tray icon, menu, start on login
  link/                      WebSocket client, offline queue
  lines.rs                   the few canned lines for when the brain can't speak
  quiet.rs, login.rs         quiet hours; once-per-login marker
  open.rs                    safe opening of links and apps
  config.rs                  config load/save
  assets/choreography.toml   the activity scripts (built into the binary)

crates/skipper-brain/        the brain
  src/persona/               traits, mood, drives, behaviour picker, quip bank, LineWriter, routine.rs (activity picker)
  src/mind/                  events in, commands out
  src/mind/work.rs           the plan, focus sessions, back from a break, debrief
  src/mind/day.rs            drifting in focus, splitting a task, the question of the day, the score
  src/mind/corner.rs         what stands in his corner, the crate, Sunday's painting
  src/mind/jobs.rs           taking on jobs, saying how they went, the panel's page of them
  src/mind/crew.rs           who gets which job and what it may cost, who stands beside his corner, the crew page
  src/mind/panel.rs          the control panel's state, the log of deeds (what and why), the talk and activity dials
  src/mind/voice.rs          fresh lines, talk and the diary: what a model is told, checking what comes back
  src/llm.rs, memory.rs      the one place that calls a model; facts, views and diary in the database
  src/jobs.rs, jobs/run.rs   the line of jobs and what they cost; doing them: the copy of the repository, what is sent, keeping a fix
  src/crew.rs                the crew's table: names, paint, roles, standing orders, limits
  src/panel.rs               the control panel's web routes: one-time code, cookie, files
  src/reminders.rs, breaks.rs, tasks.rs, kept.rs (the crate)
  src/usage.rs, found.rs     screen time and best hours; possible tasks noticed in mail
  src/server.rs, registry.rs, token.rs     /health, /ws, connected bodies, auth
  src/db.rs, config.rs, clock.rs, paths.rs, logs.rs
  assets/                    persona.toml, appraisals.toml, quips.toml, activities.toml, character.md, panel/ (built into the binary)
  migrations/                numbered SQL files (0004_activity.sql: activity log, 0005_work.sql: tasks and focus,
                             0006_usage.sql: screen time, found tasks, 0007_deeds.sql: what he did and why,
                             0008_memory.sql: memories and diary,
                             0009_day.sql: steps, scores, when nudges were taken,
                             0010_kept.sql: the crate, 0011_jobs.sql: jobs and their steps,
                             0012_crew.sql: the crew, what jobs cost)

gnome-extension/             the GNOME add-on: app in front and window frames, never titles

crates/skipper-protocol/src/ message.rs (BodyEvent, BrainCommand), command.rs (parser), time.rs
```

## Build and test
- `cargo test` and `cargo clippy --workspace --all-targets` cover all three crates.
- `./install.sh` installs both binaries and restarts the brain service. Restart the robot with
  `skipper --sleep`, then `skipper`.
- Time-dependent brain logic takes a `Clock`, so tests use a fake one.

## Personality (for all text Skipper shows)
Skipper is an original small robot who talks like a dry, decisive field commander.
Short (1-3 sentences), useful part first, joke optional and last. Deadpan. Light tactical words
(objective, intel, perimeter, stand down) only now and then. No emoji, no slang, no catchphrases,
no quotes from films or shows, no references to penguins or any other characters.
Protective of me: when something is serious, drop the jokes and be plain and kind.
Sass level 0-3 from `brain.toml`, or `sass N` typed to him: 0 plain and polite, 3 full commander.
Never cruel.

## Architecture (from Step B1 on)
Skipper is a Cargo workspace with three crates:
- `skipper` (the body): the robot window. It draws, plays sounds, watches the desktop and runs
  desktop actions. It holds no reminders, memory or personality logic. It reports events to the
  brain and does what the brain tells it.
- `skipper-brain`: a long-running service (tokio + axum). It owns the personality engine,
  reminders, memory, tools, Notion, Gmail, notifications and, later, the LLM. It must never
  assume X11 or a desktop, because it will later run on a headless Linux server.
- `skipper-protocol`: the shared message types (serde, JSON) and the text-command parser.
  Every message carries a protocol version.

Body and brain talk over one WebSocket. The brain's address and auth token come from config,
never hard-coded. If the brain is unreachable, the body keeps working: faces, sounds, drag,
quiet hours, plus a canned "brain offline" line. It queues typed text and resends it on reconnect.

## Brain rules
- All brain state lives in one SQLite file (`~/.local/share/skipper/brain.db` on the laptop).
  Schema changes go through numbered migrations.
- Secrets (Notion token, Gmail tokens, WebSocket token) are never written into config files or
  logs. On the laptop they live in the GNOME keyring (Secret Service). On a server they come from
  environment variables (a systemd EnvironmentFile with 600 permissions).
- Every tool or action has a risk level: `auto`, `confirm` (Skipper asks in the bubble and waits
  for my yes) or `never`. Closing apps is always `confirm`.
- The personality engine decides whether and when Skipper acts. Text generation (quip bank now,
  LLM later) only decides the words.
- A model is called only through `src/llm.rs`, only when `[llm] enabled = true`. Claude Code is what it calls
  for now; a local model on the user's server is to replace it, so nothing else may know which model it is.
- What is sent is put together only in `Mind::briefing` (`src/mind/voice.rs`). Never send mail or tasks from
  mail, reminders, window titles, or repository names. The test `nothing_private_is_ever_sent` guards this.
- Jobs are the exception: started by me, `[jobs] enabled = true`, put together only in `src/jobs/run.rs`. They send
  what I asked, the standing orders of whoever does it and the committed files of the repository I named, nothing else he knows. No shell, ever, without a
  sandbox. File tools stay in a fresh copy (`--restricted`), and a change reaches my repository only as a branch,
  after my yes. Tests: `tests/jobs.rs`.
- A model's answer can be said or remembered, never acted on. A fixed line stands by for every one.
  One exception: suggested steps for a task are added, only after my yes.
