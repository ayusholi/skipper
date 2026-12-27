# Skipper

A tiny, sarcastic desktop robot that lives in the bottom-right corner of your screen.
He blinks, bobs, turns and rolls on his tracks when you drag him, talks back when you poke him,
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
# or, to run one activity 3 s after he wakes (id, then an optional place; default `here`):
SKIPPER_PERFORM=look_around cargo run --release -p skipper
SKIPPER_PERFORM=look_around:bottom cargo run --release -p skipper
# or, to draw one activity as a film strip, without a robot (SKIPPER_SEED picks another ending):
SKIPPER_SCENE=football SKIPPER_PREVIEW=/tmp/football.png cargo test -p skipper scene_sheet -- --ignored
```

The places are `here`, `anywhere`, `edge`, `corner`, `home`, `near_pointer`, `near_work` and
`bottom`. The hook is read once at start.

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
| Control panel | Same as typing `panel` |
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
| Right-click Skipper | Menu: **Say something** / **Control panel** / **Quit Skipper** |

Only the command box ever takes the keyboard.

## Commands

| Type | What happens |
| --- | --- |
| `remind me in 25m to stretch` | Reminder after a delay (`90s`, `1h30m`, `2 hours`) |
| `remind me at 18:30 to call mum` | Reminder at that time, tomorrow if it has passed |
| `remind me in 1h to take the tablets!` | A final `!` marks it important |
| `timer 10m` | A countdown |
| `plan the report, call the bank, gym` | Today's tasks, main one first (up to four) |
| `tasks` | What's open, numbered |
| `add email Dr. Rao` / `drop 2` | One more; one less (by number or words) |
| `done` / `done 2` / `done report` | Finished: the one in hand, or that one |
| `split the report` | Three to five small steps, added if you say yes. `done` then ticks them off one by one |
| `focus 45m on the report` | A focus session (45m if you give no time, 3h at most) |
| `stop` | End the session early |
| `debrief` | The day so far |
| `add pay rent by friday` | A task with a day: `today`, `tomorrow`, `by friday`, `by 2026-12-25` |
| `I need to call the bank` | Added to the list (also `don't forget to ...`, `todo ...`) |
| `pending` | What he has found in your mail that looks like a task |
| `today` / `week` | Screen time, most used apps and, after a week, your best hours; how you scored the days |
| `7` | In the evening: how the day was, 1 to 10. Goes with that day's diary page |
| `list` / `cancel 2` | Pending reminders and their numbers; drop one |
| `open firefox` / `close firefox` | Opens an app; asks its window to close |
| `quiet` / `wake up` | Stand down on and off |
| `stop nagging about breaks for 7 days` | Mute `breaks`, `apps`, `greetings`, `chatter`, `questions` or `drifting` (7 days if you give none) |
| `status` | How he feels; the numbers go to the brain's log |
| `sass 0` … `sass 3` | Plain and polite … full commander |
| `talk 0` … `talk 3` | How much he says unasked: only reminders and breaks … a fact with every other activity |
| `activity 0` … `activity 3` | How often he finds himself something to do: only with a cause … constantly |
| `panel` | Opens the control panel |
| `remember I write best in the mornings` | Kept, word for word (`remember to ...` is a task) |
| `what do you know about Priya` / `memories` | What he has on that; the latest |
| `forget Priya` | Drops it, after a yes |
| `keep https://example.com/lease` / `keep ask Sam about the lease` | Into the crate, for when a task needs it |
| `crate` / `crate 2` | What's in it, numbered; take one out (a link opens) |
| `research which desk is quietest` | A [job](#jobs): he searches the web and brings a short report |
| `catch me up on skipper` | A job: what changed in that repository lately, and what looks unfinished |
| `fix the typo in the notes in skipper` | A job: he makes the change in a copy, and you decide |
| `scout: research which desk is quietest` | The same, for one of [the crew](#the-crew) by name |
| `jobs` / `crew` | What's running and waiting; who is on what, and today's spending |
| `stop job` / `stop job 3` / `stop all jobs` | Stop the one running, that one, or all of them and the line |
| `thanks` | He appreciates it |
| anything else | A real answer, with [fresh lines](#memory-and-talk) switched on |

The brain understands and answers all of these. A reminder rings with a bubble that stays
until you click it, and is kept in the brain's database until then, so one you never saw comes
back. An important one that is overdue is said plainly, with no jokes. Your own reminders
cannot be muted, and get through quiet hours and stand down.

## Control panel

`panel` opens a window of its own: today's tasks, screen time by hour, the focus clock, what he is
doing and why, his mood, the dials (sass, talk, activity) and a log of what he did today with the
reason for each. The box at the bottom takes anything his own box takes.

Its **Guide** page lists what he can do, by subject, with a button beside each. **Try it** does it now; **Fill in** puts the
words in the box for you to change and send, for whatever costs money or changes your own things. The text is
in `crates/skipper-brain/assets/panel/guide.json`; a test fails if a command in the table above, or an activity, isn't in it.

The window is a small script, `crates/skipper/assets/panel.js`, around a page the brain serves. It needs `gjs` and
WebKitGTK 4.1 (`gir1.2-webkit2-4.1`); without them the page opens in your browser. Typing `panel` again brings the
window to the front and loads the page afresh. It takes about 200 MB while open. Links in job reports open in your browser.

The brain serves it to this laptop only. `panel` opens it with a code that works once, within a minute;
after that the window stays let in until it is closed or the brain restarts. Then type `panel` again.
Nothing on the page comes from the internet. The log is kept for 30 days in `brain.db`.

To change the look, edit `crates/skipper-brain/assets/panel/theme.css` and run `./install.sh`.

## Memory and talk

He keeps what you tell him to `remember`, writes a short diary entry each evening, and shows both on the
panel under **Memory**, where you can search, correct or delete any of it. All of it is in `brain.db`.

With fresh lines switched on he also answers when you talk to him, writes greetings, break nudges,
finished-task lines and the debrief for the moment, keeps lasting things you mention (always saying "Noted"),
and slowly forms up to 12 views of his own. In `~/.config/skipper/brain.toml`:

```toml
[llm]
enabled = true
model = "sonnet"
calls_per_day = 100
```

Then `systemctl --user restart skipper-brain`. It uses the Claude Code installed and signed in here, and
counts against that account. If an answer is late, wrong or over the limit he uses a stock line.

| Sent to Claude | Never sent |
| --- | --- |
| What you type that isn't a command, and the last 10 things said | Mail, and tasks he found in it |
| Up to 8 memories, his views, the last diary entry, your 1 to 10 for the day | Window titles, websites, files |
| Tasks you typed and their steps, focus state, screen time by app | Reminders, repository and branch names |
| The crate: notes, and links without what follows `?` or `#` | The page behind a link, tokens and passwords he holds |
| His mood, the sass dial, the time | |

Claude Code adds the folder it runs in (`/tmp/skipper`), the Linux version, the date and a device number.
A mistyped command counts as talk, so it is sent too. His character is in
`crates/skipper-brain/assets/character.md`. To use another model, such as one on your own server, change
`ask` in `crates/skipper-brain/src/llm.rs`.

## Your working day

- **Morning brief.** The first time you sit down between 5:00 and 12:00, one message has what is due, what
  is still open, today's reminders and how yesterday went, and asks for the plan.
- **Plan.** If you first sit down later, up to 17:00, he only asks for your main objective and up to three more tasks.
  **Plan it** opens the command box; separate them with commas. Unfinished tasks stay open until you
  finish or drop them.
- **Focus.** He takes up a post beside your work with the minutes left on his screen, and holds mail,
  break nudges, app offers and wandering until the time is up. Your reminders still ring. Click him
  for the time left. Then he asks if it's done.
- **Drifting.** After 4 minutes of focus time in an app that isn't part of the job he asks about it. The app
  you started in always counts. **It is** and he remembers that it counts as work (`forget Figma` undoes it);
  **Back to it** and he leaves it for 10 minutes. He knows app names only, so all of a browser is one app.
  Needs the GNOME add-on for Wayland apps, and `track_apps` on.
- **Steps.** `split the report` offers small steps, written by the model with fresh lines on. Without them, or
  for a task from your mail, he asks you to type them. He then brings up the next step instead of the whole task.
- **Back from a break** (5 minutes or more, or the lid shut), he says where you left off, at most every
  half hour. `stop nagging about greetings` mutes it.
- **Debrief.** Once in the evening: done, time focused, carried over. He asks how the day was, 1 to 10.
- **A question a day**, between 10:00 and 20:00 once you've been left alone for an hour, so he gets to know you.
  The answer goes in his memory. After three in a row without an answer he asks weekly.
- **Breaks.** Nudges wait for a 10-second pause in your typing, for up to 10 minutes. Each one you ignore makes
  the next stretch 10 minutes longer, up to 90; each one you take brings it back. One nudge per stretch, and
  one more at 2 hours.

In `brain.toml`: `ask_for_plan = false` stops the morning brief and the question about the plan; `debrief_at = "21:00"` sets the time.
Tasks and sessions are in `brain.db`. They stay on the laptop unless [fresh lines](#memory-and-talk) are on.

### His lamp

The lamp on his antenna is off by day and comes on at sunset, in the colour of his mood. While he sleeps it
glows green, slowly brighter and dimmer, like something on charge. He works out sunset from the clock and the city your
time zone is named after, so nothing is asked of the internet.

### His corner

What you get done stands beside his home at the bottom right. Clicks go through it.

- **Cubes.** One for each task finished today, green for the main one. He carries it over and stacks it. He clears
  the stack away the next morning, once you're there.
- **The plant** grows with the month's focus: 1, 3, 8 and 20 hours. It never wilts. A new seed on the 1st.
- **The crate** holds what you told him to `keep`. When you start a focus session on a task that shares a word
  with something in it, he brings that up. On Sunday he asks about what no task has needed.
- **The painting.** On Sunday evening, your week as bars of focus by day, until Monday morning.
- **His desk.** While you focus he sits at it, wherever he took his post, and looks up when there's something to say.

The panel's Memory page has the crate, the weeks and the plants. When a window covers the spot the corner hides; it shows for 10 seconds
when a task is done, focus is over or the debrief starts. `corner = false` in `config.toml` switches it off.
Without the GNOME add-on he only knows about the window in front. With it, a window on another workspace
also counts as covering the spot.

### Jobs

Work he and his crew do by themselves while you get on with yours. Off until you switch it on in
`~/.config/skipper/brain.toml`, then `systemctl --user restart skipper-brain`:

```toml
[jobs]
enabled = true
model = "sonnet"
dollars_per_job = 1.0
minutes_per_job = 15
dollars_per_day = 5.0
at_once = 3
folder = "~/Developer"
```

It uses the Claude Code installed and signed in here. He takes repositories only from `folder`. When a job is over he
says so at a moment that suits. The panel's **Jobs** page has the line, what he did step by step, the cost and the
report. On a subscription the cost is what it would be at API prices.

- **Nothing is changed without your yes.** A fix is made in a fresh copy. **Keep as a branch** puts it in your
  repository as `skipper/job-3`; your files and the branch you're on stay as they are, and merging is up to you.
- **A fix is not tested.** He gets no shell, so nothing in a repository is ever run. He says what to run.
- **What is sent to Claude**, only when you start a job: what you asked, the standing orders of whoever does it and, for a repository, the files he reads and
  the recent commit messages of every branch. The copy holds only what is committed on the branch you're on, so not `.env` files that
  git ignores, nor changes you haven't committed. A secret that *is* committed can be read.
- If the brain stops during a job, that job counts as failed. It isn't begun again by itself.

### The crew

Smaller robots in other colours that do the jobs while Skipper keeps you company. To begin with there are Scout
(research), Ledger (catching up) and Wrench (fixes). Their badge says what they do: a magnifier for research, a list for
catching up, a spanner for fixes, a gear for more than one of these. On the panel's **Crew** page you add, rename, repaint or let go of
any of them, and set for each:

- **what they take**, and which repositories they may work on
- **standing orders**: a few lines that go to Claude with each of their jobs, such as "Prefer official sources"
- **a limit in dollars a day**, 2 unless you change it

A job goes to someone free who takes it. If there's nobody like that, or they are all busy, Skipper does it himself,
without their standing orders. `scout:` before a job gives it to Scout and nobody else. Up to `at_once` jobs run side by
side, each in a copy of its own and at about 165 MB of memory.

While they work they stand beside [his corner](#his-corner), four at most, and leave half a minute after they're done.
Clicks go through them, and only Skipper talks.

**Spending.** A job may cost what is left of its own limit, of the member's day and of `dollars_per_day`, whichever is
least. With nothing left it waits until tomorrow; he doesn't step in for one who has run out. A job that is stopped never
says what it cost, so it counts in full. Limits are checked between steps, so a job can go over by the step it is on.

### Tasks from your mail

When a new subject line asks for something (an invoice, a deadline, an interview, a reply), he keeps it
and later asks whether it goes on the list. Nothing is added without your yes. It is a plain word
match on the subject and sender, so it will miss some and be wrong about others.

### Screen time

He counts minutes per app and hour, and how often you switch, while you are there (input in the last
5 minutes, or a fullscreen video) and the screen is unlocked. App names only: never window titles or
websites. It stays in `brain.db`. `track_apps = false` in `brain.toml` stops it. "Best hours" weighs
focus sessions, finished tasks and staying in one app, over the last 28 days.

GNOME hides Wayland windows from other programs, so `install.sh` adds a small GNOME add-on
(`gnome-extension/`) that tells him which app is in front and where its window is. Log out and back in
once to load it. With it he also parks beside, and can close, Wayland apps such as Brave.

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

**Without the GNOME add-on (see Screen time) he only sees apps running under XWayland.** Native Wayland apps are
invisible to him. `skipper --list-windows` shows what he can see. Memory is the sum of
resident memory over the app's processes, which counts shared memory more than once.

## Greeting and breaks

He switches on like an old tube screen (dot, line, picture) and, every time he starts, says hello
by the time of day and his mood, plus a word on what you're working on: the git repo touched last
in `work_dirs` (`config.toml`, default `["~/Developer"]`; name, branch and last commit subject,
read from `.git`), else the app in front. Not in quiet hours or stand down, or with greetings
muted. `skipper --sleep` (or Quit) lets him nod off and switch off to a dot first. After `break_after_minutes` (in
`brain.toml`) of work without a 5-minute gap he suggests a break, later if you keep ignoring him
(see [Your working day](#your-working-day)). 0 minutes switches this off. Idle time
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
- `corner`: `false` hides [his corner](#his-corner).

Settings are read at startup.

The brain has its own file, `~/.config/skipper/brain.toml`: `listen`, `sass_level` (until you
type `sass N`), `break_after_minutes`, `app_idle_minutes`, `app_min_memory_mb`, `ask_for_plan`, `track_apps`, `debrief_at`, `[llm]`, `[jobs]` and its own `[quiet_hours]`. **Quiet hours are in both
files**: the robot's decides when he sleeps and mutes, the brain's what he brings up. Keep them
the same.

## Gmail

New unread mail on your Primary tab puts an envelope on his screen with one sound. Click him
for the sender and subject. Off until you set it up:

1. In [Google Cloud Console](https://console.cloud.google.com/) make a project, enable the
   **Gmail API**, set up the consent screen as External, and create an OAuth client of type
   **Desktop app**. Download its JSON file.
2. Publish the app (**In production**). In "Testing" the sign-in expires every 7 days.
3. `skipper-brain gmail connect <the JSON file>`, open the link it prints and sign in. Google
   warns that the app isn't verified; it is your own. Then delete the JSON file.
   If the sign-in later expires, `skipper-brain gmail connect` with no file signs in again.
4. In `brain.toml` set `enabled = true` under `[gmail]`, and
   `systemctl --user restart skipper-brain`.

```toml
[gmail]
enabled = false
check_seconds = 60   # at least 15
```

- He asks only for `gmail.metadata`: sender, subject and labels, never the message.
- The sign-in is kept in the GNOME keyring (service `skipper`, username `gmail`). Without a
  keyring set `SKIPPER_GMAIL_CLIENT_ID`, `SKIPPER_GMAIL_CLIENT_SECRET` and
  `SKIPPER_GMAIL_REFRESH_TOKEN`.
- Sender and subject sit in `brain.db` until he has told you, and are never logged.
- Quiet hours, stand down and fullscreen show the envelope without a sound.
- Mail read elsewhere before you click is dropped. Mail already there when you connect is ignored.
- To stop: `skipper-brain gmail disconnect`, then restart the brain.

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
- Gmail: see [Gmail](#gmail) above.
- Database: `~/.local/share/skipper/brain.db`. Schema changes are new numbered files in
  `crates/skipper-brain/migrations/`.
- Log: `~/.local/state/skipper/brain.log`, rotated at 1 MB (one old file kept).
- Remove: `systemctl --user disable --now skipper-brain`.

## Layout

```
crates/skipper/            the body: the robot window, what it draws, hears and does
  src/app*                 windows, input, animation loop
  src/render/              robot, face, speech bubble, input box, menu
  src/act/ assets/         activity scripts (choreography.toml), player, places, offline fallback, reflexes
  src/window/              X11 hints, positioning, flight, click-through shape
  src/watch/               system, idle, fullscreen and app watchers, the work zone
  src/link/                the connection to the brain
  src/sound/ src/tray/     beeps; tray icon and start on login
crates/skipper-brain/      the brain service: /health, /ws, /panel, token, database, logs
  src/persona/             traits, mood, drives, behaviour picker, routine, line writer
  src/mind/                events in, commands out
  assets/                  persona, character, appraisals, quips, the activity table; panel/ is the control panel's page
  migrations/              database schema
crates/skipper-protocol/   body/brain messages and the text-command parser
```

`cargo test` runs the tests of all three.
