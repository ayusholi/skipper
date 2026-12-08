# Skipper

A tiny, sarcastic desktop robot that lives in the bottom-right corner of your screen.
He blinks, bobs, rolls on his tread when you drag him, talks back when you poke him,
and pulls a face on his dot-matrix screen when something happens on your laptop.

Two programs: the robot on your screen, and `skipper-brain`, which does the remembering and
decides what he says. No LLM yet.

## Run

```sh
cargo run --release -p skipper
# or, to cycle through every system-event face every 4 s:
cargo run --release -p skipper -- --demo
# or, to hear every sound once, by name:
cargo run --release -p skipper -- --demo-sounds
```

Building needs the ALSA headers: `sudo apt install libasound2-dev`.

Linux on X11 or XWayland only. On a GNOME Wayland session Skipper forces the X11
backend, so XWayland must be available (it is by default on Ubuntu).

## Install

```sh
./install.sh   # release build, copied to ~/.local/bin/skipper
skipper        # start him; the terminal is yours again
skipper --sleep   # close him
```

`skipper --foreground` stays attached and shows the log; `skipper --help` lists the rest.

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
| Left-click Skipper | He says something (click him again to dismiss; click a passing bubble to pin it) |
| Double-click Skipper | Command box; `Enter` runs it, `Esc` closes it |
| Drag Skipper | Move him; his position is remembered |
| Right-click Skipper | Menu: **Say something** / **Quit Skipper** |

Only the command box ever takes the keyboard.

## Commands

| Type | What happens |
| --- | --- |
| `remind me in 25m to stretch` | Reminder after a delay (`90s`, `1h30m`, `2 hours`) |
| `remind me at 18:30 to call mum` | Reminder at that time, tomorrow if it has passed |
| `remind me in 1h to take the tablets!` | A final `!` marks it important |
| `timer 10m` | A countdown |
| `list` / `cancel 2` | Pending reminders and their numbers; drop one |
| `quiet` / `wake up` | Stand down on and off |
| `stop nagging about breaks for 7 days` | Mute `breaks`, `apps`, `greetings` or `chatter` (7 days if you give none) |
| `status` | How he feels; the numbers go to the brain's log |
| `sass 0` … `sass 3` | Plain and polite … full commander |
| `thanks` | He appreciates it |

The brain understands and answers all of these. A reminder rings with a bubble that stays
until you click it, and is kept in the brain's database until then, so one you never saw comes
back. An important one that is overdue is said plainly, with no jokes. Your own reminders
cannot be muted, and get through quiet hours and stand down.

## Mood

His mood is four numbers (energy, irritation, pride, concern) that drift back to normal with a
half-life of about 3 hours. Ignored break nudges irritate him, thanks make him proud, long
stretches late at night worry him. It shows in his face and in which lines he picks. He also
keeps count of what you accept and dismiss, which nudges a trust number up or down.
The constants are in `crates/skipper-brain/assets/` (`persona.toml`, `appraisals.toml`,
`quips.toml`) and are built into the brain.

## Why he did that

Every decision is one line in `~/.local/state/skipper/brain.log`: the event, the three best
candidate scores, the winner, why, and his mood at the time. `outcome` lines record what you did
about it. Doing nothing for the same reason is logged at most once in 10 minutes, and apps too
small or too recently used to count are not logged.

```sh
grep -hE ' (decision|outcome) event=' ~/.local/state/skipper/brain.log*
```

## Without the brain

He keeps blinking, reacting, beeping, dragging and observing quiet hours, shows a grey dot,
and holds up to 20 typed lines (in memory) for when it returns. `quiet` and `wake up` still
work. **There are no reminders, break nudges or app offers until the brain is back.**

## Idle apps

Every 30 seconds the robot reports which apps have sat unused. The brain asks about one that has
been idle for `app_idle_minutes` and holds more than `app_min_memory_mb` (both in `brain.toml`),
if you're at the keys and nothing is fullscreen, with **Close** and **Leave it**,
at most once an hour. On **Close** he flies over, presses, and asks the window to close,
as its close button would. If it's still there after 5 seconds he leaves it to you.
He never kills a process. `never_flag = ["spotify"]` in `config.toml` lists apps (by WM_CLASS) to leave alone.

**On GNOME Wayland he only sees apps running under XWayland.** Native Wayland apps are
invisible to him. `skipper --list-windows` shows what he can see. Memory is the sum of
resident memory over the app's processes, which counts shared memory more than once.

## Greeting and breaks

He says hello once per login, by the time of day and his mood. After `break_after_minutes` (in
`brain.toml`) of work without a 5-minute gap he suggests a break; how soon he may say it again is
`nudge` under `[cooldown_seconds]` in `persona.toml` (30 minutes). 0 minutes switches this off. Idle time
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
silence them, except for reminders you set yourself and answers to what you just typed.

## Config

`~/.config/skipper/config.toml` stores the window position. Delete it to send Skipper
back to the default corner. A corrupt file is ignored, and Skipper starts with defaults.

- `sound_enabled`: `false` mutes him.
- `sound_volume` (0.0-1.0): default 0.15.
- `[quiet_hours]` `start` / `end`: Skipper sleeps and says nothing, except reminders you
  set yourself. Equal times switch quiet hours off. This also overrides `--demo-moods`.
- `stand_down`: the same silence, at any hour, until you turn it off.

Settings are read at startup.

The brain has its own file, `~/.config/skipper/brain.toml`: `listen`, `sass_level` (until you
type `sass N`), `break_after_minutes`, `app_idle_minutes`, `app_min_memory_mb` and its own `[quiet_hours]`. **Quiet hours are in both
files**: the robot's decides when he sleeps and mutes, the brain's what he brings up. Keep them
the same.

## Known GNOME quirks

- Fullscreen apps and videos cover him. That's GNOME's stacking rule for "always on top".
- With mixed-DPI monitors, XWayland scales everything to one factor, so he may look
  slightly soft on one of the screens.

## Brain

`./install.sh` also installs `skipper-brain` as a systemd user service. The robot connects
to `brain_url` in `config.toml` (default `ws://127.0.0.1:47800/ws`; empty switches the link
off). A grey dot on his head means no brain.

- Icons from the brain appear beside him: click opens the link, right-click dismisses.
- He opens only `http`, `https` and `mailto` links and installed apps, and never closes a
  window without your yes.

```sh
systemctl --user status skipper-brain
curl http://127.0.0.1:47800/health
journalctl --user -u skipper-brain -f
```

- Address: `listen` in `brain.toml` (default `127.0.0.1:47800`).
- Token: required on `/ws` as `Authorization: Bearer …`. Made on first run and kept in the
  GNOME keyring (service `skipper`, username `brain-token`). Where there is no keyring, set
  `SKIPPER_TOKEN`. A token already in the keyring wins over the variable.
- Database: `~/.local/share/skipper/brain.db`. Schema changes are new numbered files in
  `crates/skipper-brain/migrations/`.
- Log: `~/.local/state/skipper/brain.log`, rotated at 1 MB (one old file kept).
- Remove: `systemctl --user disable --now skipper-brain`.

## Layout

```
crates/skipper/            the body: the robot window, what it draws, hears and does
  src/app*                 windows, input, animation loop
  src/render/              robot, face, speech bubble, input box, menu
  src/window/              X11 hints, positioning, flight
  src/watch/               system, idle, fullscreen and app watchers
  src/link/                the connection to the brain
  src/sound/ src/tray/     beeps; tray icon and start on login
crates/skipper-brain/      the brain service: /health, /ws, token, database, logs
  src/persona/             traits, mood, drives, behaviour picker, line writer
  src/mind/                events in, commands out
  assets/                  persona, appraisals and quips
  migrations/              database schema
crates/skipper-protocol/   body/brain messages and the text-command parser
```

`cargo test` runs the tests of all three.
