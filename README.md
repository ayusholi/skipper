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
# or, to hear every sound once, by name:
cargo run --release -- --demo-sounds
```

Building needs the ALSA headers: `sudo apt install libasound2-dev`.

Linux on X11 or XWayland only. On a GNOME Wayland session Skipper forces the X11
backend, so XWayland must be available (it is by default on Ubuntu).

## Install

```sh
./install.sh   # release build, copied to ~/.local/bin/skipper
```

## Tray

The tray icon needs GNOME's AppIndicator extension, which on Ubuntu is turned on with
`gnome-extensions enable ubuntu-appindicators@ubuntu.com`. Without it Skipper runs
as usual, and the icon appears if the extension is enabled later.

| Menu | What it does |
| --- | --- |
| Hide / Show robot | Takes him off screen; a reminder going off brings him back |
| Stand down | Same as typing `quiet` / `wake up` |
| Sound | Mutes or unmutes him |
| Start on login | Writes or removes `~/.config/autostart/skipper.desktop` (install first) |
| Open config | Opens `config.toml`; changes apply at the next start |
| Quit | Quits |

## Controls

| Action | What happens |
| --- | --- |
| Left-click Skipper | He says something (click him again to dismiss; click the bubble to pin it) |
| Double-click Skipper | Command box; `Enter` runs it, `Esc` closes it |
| Drag Skipper | Move him; his position is remembered |
| Right-click Skipper | Menu: **Say something** / **Quit Skipper** |

Only the command box ever takes the keyboard.

## Commands

| Type | What happens |
| --- | --- |
| `remind me in 25m to stretch` | Reminder after a delay (`90s`, `1h30m`, `2 hours`) |
| `remind me at 18:30 to call mum` | Reminder at that time, tomorrow if it has passed |
| `timer 10m` | A countdown |
| `list` | Pending reminders and their numbers |
| `cancel 2` | Drop reminder 2 |
| `quiet` / `wake up` | Stand down on and off |

A reminder rings with a bubble that stays until you click it. It's kept in
`~/.local/share/skipper/reminders.toml` until then, so a missed one comes back as
overdue after a restart. Commands are parsed on the laptop.

## Idle apps

Every 30 seconds he looks at the open windows. An app unused for `app_idle_minutes` that
holds more than `app_min_memory_mb` gets a question with **Close** and **Leave it**,
at most once an hour. On **Close** he flies over, presses, and asks the window to close,
as its close button would. If it's still there after 5 seconds he leaves it to you.
He never kills a process. `never_flag = ["spotify"]` lists apps (by WM_CLASS) to leave alone.

**On GNOME Wayland he only sees apps running under XWayland.** Native Wayland apps are
invisible to him. `skipper --list-windows` shows what he can see. Memory is the sum of
resident memory over the app's processes, which counts shared memory more than once.

## Greeting and breaks

He says hello once per login. After `break_after_minutes` of work without a 5-minute
gap he suggests a break, then leaves it 30 minutes; 0 switches this off. Idle time
comes from the X11 ScreenSaver extension, or from GNOME where that's missing (Wayland).

## What he reacts to

His face changes and he beeps, with no speech, when:

- the charger is plugged in or pulled out
- the battery drops to 20 % and again at 10 % (only while unplugged)
- Wi-Fi is switched on or off
- Bluetooth is switched on or off

These are read from `/sys/class` every 2 seconds, which costs almost no CPU.

## Sounds

Short beeps, generated in code. He chirps when poked, whirrs when dragged, and has a
sound for each mood and system event. Quiet hours, stand down and a fullscreen app
silence them, except for reminders you set yourself.

## Config

`~/.config/skipper/config.toml` stores the window position. Delete it to send Skipper
back to the default corner. A corrupt file is ignored, and Skipper starts with defaults.

- `sass_level` (0-3): 0 is plain and polite, 3 is full commander.
- `sound_enabled`: `false` mutes him.
- `sound_volume` (0.0-1.0): default 0.15.
- `[quiet_hours]` `start` / `end`: Skipper sleeps and says nothing, except reminders you
  set yourself. Equal times switch quiet hours off. This also overrides `--demo-moods`.
- `stand_down`: the same silence, at any hour, until you turn it off.

Settings are read at startup. His lines live in `assets/quips.toml` and are built into
the binary.

## Known GNOME quirks

- Fullscreen apps and videos cover him. That's GNOME's stacking rule for "always on top".
- With mixed-DPI monitors, XWayland scales everything to one factor, so he may look
  slightly soft on one of the screens.

## Layout

```
src/main.rs         startup, forced-X11 event loop, system watcher
src/app.rs          windows, input, animation loop
src/animation.rs    blink, bob, talking, reactions, head-lag physics
src/system.rs       sysfs snapshot + event detection
src/reactions.rs    event -> face
src/sound/          synthesized beeps and when to play them
src/tray/           tray icon, menu and start on login
src/voice/          what he says: quip bank, line picker, when to stay silent
src/render/         robot, dot-matrix face, speech bubble, menu, text
src/platform/x11.rs EWMH hints, work areas, pixel upload
```
