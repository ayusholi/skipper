# Waking up and going to sleep

## Intent

Starting Skipper should look like switching on a small machine, and `skipper --sleep` should look
like it nodding off and switching off. Every start ends with a line that fits the time of day and
what you seem to be working on. The words come from the quip bank now and from the LLM later.

## Goals

- **Wake (about 1.5 s):** a glowing dot appears, stretches into a line and opens into the robot
  like an old tube screen. His eyes stay shut for a moment, then open, and he gives a small hop. The
  sound is `Whirr`.
- **Sleep (about 2.1 s):** his eyes close and he sinks a little. Then the screen collapses into a
  line, the line shrinks to a dot, the dot blips once and fades out, and the process exits. The
  sound is `Sleepy`. The same thing happens for `skipper --sleep`, Quit in the menu and Quit in the
  tray.
- **Greeting on every start:** the time-of-day greeting, plus a line about your work when the body
  can see it.
  - **Repo:** the git repo under `work_dirs` (default `~/Developer`) that was touched most recently.
    The body reads its name, branch and last commit subject from `.git` without running git. The
    brain only mentions it if it was touched within the last 12 hours.
  - **App:** if there's no recent repo, the name of the app in front (X11/XWayland windows only).
    Window titles are never sent.
- If the brain is offline at start, he says a canned line of his own once.

## Non-goals

- No greeting in quiet hours or stand down, or when greetings are muted. He wakes up silently
  with the sleeping face.
- Reconnecting to the brain does not count as a start, so it gets no greeting.
- The animations never take focus, and they don't run while he's hidden (going to sleep while
  hidden exits at once).

## Design

**Protocol (v5):** `BodyEvent::Login { session }` is replaced by `BodyEvent::Awake { work }`, sent
once per start when the wake animation finishes and the brain is online (within 60 s of start).
`Work { repo: Option<Repo>, app: Option<String> }`;
`Repo { name, branch, last_commit, minutes_ago }`.

**Brain:** `Stimulus::Login` becomes `Stimulus::Wake`. Its only candidates are `Quip` and `LlmSay`,
because you asked for a line every time. It is also exempt from cooldowns. The hard rules (quiet,
muted) still apply. The line is built in two parts:

- the greeting for the time of day (`greeting_*`), then
- `work_repo` (`{repo}`, `{branch}`, `{last}`) or `work_app` (`{app}`).

Both parts go through the `LineWriter`, so the LLM can take over the words later.

**Body:**

- `render/power.rs` (pure) gives the scale, glow and bob for each moment of waking or sleeping.
- The app draws the robot scaled about the window centre, with the glow over it.
- Brain lines wait until the robot has finished waking.
- `watch/work.rs` finds the repo.
- The once-per-login marker (`login.rs`) is removed, since the greeting is now once per start.

## Testing

- **Power timeline:** starts as a dot, full size when done, the sleep ends as a dot, and the
  lengths are as stated.
- **Repo scan:** run against temporary `.git` folders.
- **Brain:** greets on every wake, follows the time of day, mentions the repo, uses the app
  without a repo, ignores a stale repo, and stays silent in quiet hours.
- **Wire:** a shape test for `awake`.
