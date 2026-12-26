# Work partner (project 1 of 3)

## Why
Skipper has performed 487 activities and rung about 13 reminders. He feels like a pet. He should make
the day more productive: know today's objective, protect focus, and close the day. Projects 2 (3D
body) and 3 (conversation) follow, each with its own design.

## What he does
- **Plan.** Once a day, between 05:00 and 17:00, a minute after you're at the keys, he asks for the
  main objective and up to three more tasks. "Plan it" opens the input box; tasks are split by commas,
  main one first. `plan a, b, c` works at any time.
- **Focus.** `focus 45m on report`. He parks beside the work, shows the minutes left on his screen,
  and holds mail, break nudges, app offers, activities and pointer games. Reminders still ring. At the
  end he asks if it's done; a yes is celebrated. Default 45m, limit 3h.
- **Back from a break** (5 minutes or more, suspend included): where you left off, at most every 30 min.
- **Debrief** at `debrief_at` (default 21:00: the logs show work runs to 23:00) or on `debrief`: done,
  time focused, carried over. Unfinished tasks simply stay open.
- **Breaks** wait for 10 s without input, for up to 10 minutes past due.

## Not in it
Free-text understanding, calendars, projects, priorities beyond "main", editing tasks, statistics.

## Rules
- Unasked lines obey quiet hours, stand down, fullscreen and presence. Typed answers always come.
- The input box opens only from a click on "Plan it" (the body checks the yes itself).
- A focus session is in the database, so it survives a brain restart; the body counts down alone if
  the brain goes away.

## Approaches
1. **Brain holds tasks and sessions in SQLite, the body only shows a countdown (picked).** Fits the
   body/brain split and gives project 3 its history.
2. Tasks in Notion. Useful later; needs the internet and a token for the core loop.
3. A Markdown task file. Easy to edit by hand, but two writers and no session history.

## Parts
- Protocol 7: `focus {seconds_left}`, `prompt {request_id, hint}`, body event `back {work}`,
  `user_active.idle_seconds`.
- Brain: migration 0005, `tasks.rs` (storage), `mind/work.rs` (behaviour), quips, activity `take_post`.
- Body: `app/focus.rs`, `Expression::Focus`, input hint.
