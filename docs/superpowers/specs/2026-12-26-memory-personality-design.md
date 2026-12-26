# Memory and personality (stage 2 of 5)

## Why
He stores no facts about you, and every line comes from a fixed list, so he repeats himself and never
refers to anything you told him. After this stage he can recall something from days ago, talk back when you
talk to him, and slowly become someone in particular.

## What you will notice
- **`remember I write best in the mornings`** is kept at once, with or without Claude. `forget ...` drops it
  after a yes. `what do you know about mornings` finds it.
- **Talking.** Anything that isn't a command gets a real answer instead of "Not understood". If you mention
  something lasting, he keeps it and says so: "Noted: the report goes to Priya." Nothing is kept silently.
- **Lines that fit.** Greetings, welcome back, break nudges, finished tasks, focus endings, remarks and the
  debrief are written for the moment, from his mood, the dials and what he remembers.
- **A diary.** Two to four sentences each evening on how the day went, in his voice.
- **A character that grows.** He starts with a written character: history, tastes, what he respects, what
  irritates him. After each diary entry he may form or change one view of his own ("Mondays are not to be
  trusted"). At most 12, and they colour what he says later.
- **Memory on the panel.** The key lights up:

      Memory                                   [ search            ]
      About you          I write best in the mornings      edit  delete
      Projects           The report goes to Priya          edit  delete
      His own views      Mondays are not to be trusted     edit  delete
      Diary              25 Dec  Two objectives down...          delete

## What leaves the laptop
Nothing, until `enabled = true` is set under `[llm]` in `brain.toml`, as with Gmail. Then, per line or
answer, to Claude through the Claude Code already installed and signed in here:

| Sent | Never sent |
| --- | --- |
| What you type to him that isn't a command | Mail: subjects, senders, tasks found in it |
| Up to 8 memories that fit, his views, the last diary entry | Window titles, websites |
| Open tasks you typed, focus state, screen time by app | Reminders, repository and branch names |
| His mood, the dials, time of day, the last 10 lines said | Tokens, files, anything on the clipboard |

Claude Code itself adds the folder it runs in, the Linux version, the date and a device number (seen by
catching a request on this machine). He runs it from an empty folder with a neutral name. With a real sign-in
it may add account details too; that could not be seen, and Anthropic already holds those.

Tasks accepted from mail look like any other today, so migration 0008 marks them. They are left out.

## Approaches
1. **The installed Claude Code (picked in the plan).** No key, no new crate. About 2 s an answer.
2. The Claude API directly. Perhaps a second faster, but needs a key and an HTTP client.
3. A model on this laptop. Private, but gigabytes of memory for weaker writing.

## How it works
- **Tables (0008):** `memories (id, kind, text, at, used)` where kind is you, project or view, with SQLite's
  built-in word search; `diary (day, text)`; `tasks.from_mail`.
- **Choosing what he recalls:** word matches first, then the most recent, 8 at most. No embeddings: a few
  hundred short facts don't need them. The limit is that "car" won't find "van".
- **One caller, `src/llm.rs`** (neutral names, because a local model on your server is to replace Claude): runs `claude -p` with no tools, no plugins or project settings, nothing
  saved, the text on standard input (arguments are visible to other programs). One call at a time.
- **Never in the way.** `Mind` stays instant: it hands out a request and carries on. If no good line is back
  in 5 s, or it fails, the fixed line is said instead. Talking waits up to 20 s with a thinking face.
- **Checked before it is said:** one short paragraph, no emoji, and the facts that must be there (task name,
  minutes) are there. Otherwise the fixed line.
- **Always fixed lines:** reminders, security mail, questions before closing anything, command replies,
  clicks. These must be exact or instant.
- **He only talks.** An answer cannot open, close, add or change anything except a memory, so text pasted to
  him can't make him act.
- **Diary without Claude:** a plain two-line summary from the same numbers.

## Model and limits
- **Sonnet**, low effort. In a trial Haiku was about 20 times cheaper but sounded like a polite assistant;
  Sonnet sounded like him. `model` in `brain.toml` changes it.
- **`calls_per_day = 100`.** Measured at about $0.0035 a line at API prices, so roughly $0.35 on a full day;
  longer talk costs more. It counts against whatever your Claude Code sign-in uses. After the limit he goes
  back to fixed lines and says so once. The panel shows today's count.
- About 150 MB for the 2 s a call runs, separate from the robot's 80 MB.

## Not in it
Acting on what you say in free talk, a daily question, resurfacing links, the plant and cubes (all stage 3);
jobs (stage 4); memory shared between several Skippers (stage 5).

## Rule changes
"No LLM calls until Step B12" becomes: only through `src/llm.rs`, only when switched on, never with
anything in the right-hand column above.

## Checks
- Tests with a stand-in for Claude: good answer, late, broken, empty, over the limit, switched off.
- A test that builds a request from a database full of marked secrets (mail task, repo name, reminder) and
  finds none of them in it.
- Memory: add, find, edit, forget; the diary once a day; views capped at 12.
- Then the real thing: 20 real lines read for voice, and the panel in a browser.
- Done when he brings up, unprompted, something told to him days earlier.
