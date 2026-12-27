# Control panel (stage 1 of 5)

## Why
Skipper has done 717 activities since 10 December, against 7 tasks and one focus session. There is nowhere
to see what he knows, why he acts, or to steer him. The panel is that place, and later stages (memory,
actions with a reason, jobs, crew) each add a section to it.

## What it does
- **Today.** Tasks (add, tick), screen time by hour and top apps, the focus countdown with start and stop.
- **Him.** What he is doing now and why, his mood on four meters, and a log of what he did and why.
- **Steering.** Dials for sass, talk and activity (0 to 3 each), a stand-down switch, and a box that takes
  anything his own input box takes.
- **Opening it.** `panel` typed to him, "Control panel" in his right-click menu and in the tray.

Mockup: `docs/superpowers/mockups/control-panel/index.html` (made-up data).

## Not in it
Memory, Jobs and Crew sections (their keys are shown switched off), editing or reordering tasks,
history before today, use from another device.

## Approaches
1. **A web page served by the brain (picked in the plan).** Uses the web server already there, is easy to
   restyle, and survives the brain moving to a server.
2. A window drawn in Rust like his bubbles. No browser, but every list, dial and text field by hand.
3. A desktop shell around a web page. The same page plus a large dependency.
   **Taken up on 2026-12-27**, around approach 1: Ubuntu already has gjs and WebKitGTK 4.1, so the shell is one
   script (`crates/skipper/assets/panel.js`) and no new crate. The browser is the fallback.

## How it works
- **Files** are built into the brain (`crates/skipper-brain/assets/panel/`): page, layout, `theme.css`,
  fonts (Michroma, Jost, Doto; open licences kept beside them). Nothing is loaded from the internet.
- **Reading:** `GET /panel/state` returns everything as JSON. The page asks every 2 s, and not at all while
  hidden.
- **Acting:** `POST /panel/do {"say": text}` runs the text through the same command parser as typed text, so a
  button and a typed command can't behave differently. Two new commands: `talk N` and `activity N`.
  The answer appears in his bubble and comes back to the page.
  Ticking a task sends its own number (`done`, `reopen`), because places in the list can shift.
- **Reasons:** a table `deeds (at, what, why)`, migration 0007, written in plain words where decisions and
  activities are already logged. Kept for 30 days.
- **Dials:** `talk` 0 stops unasked greetings and app offers (reminders and breaks stay), 1 is as before, 2 and
  3 add a true remark to a quarter or half of his activities. The fixed talkativeness trait turned out to
  change nothing you could notice, so it stays as it was. `activity` stretches or shrinks the wait
  between activities, and 0 means only activities with a cause. Both are kept in `meta`, like sass.

## Safety
- `panel` makes a random code that works once, within a minute, and opens the page with it. The page swaps
  it for a cookie scripts can't read. The WebSocket token never reaches the browser.
- Every panel request needs the cookie. Requests that act also need the panel's own origin.
- Text from tasks and mail is shown as text, never as HTML. A content policy blocks outside scripts.
- Still listens on 127.0.0.1 only. Closing an app from the box still asks on the robot.

## Rule changes
CPU: up to 20% of one core while animating, low at rest. RAM limit stays 80 MB. Only the brain runs at
low priority: apps he opens would inherit it from the robot.

## Checks
Tests for the code (once, expiry), cookie and origin refusals, state contents, both new commands, and
deeds. Then the real page in a browser against the running brain, and CPU and RAM of the robot.
