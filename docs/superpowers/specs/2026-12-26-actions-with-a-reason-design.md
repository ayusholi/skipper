# Actions with a reason (stage 3 of 5)

## Why
In the last three days his most common acts were blinking, breathing and looking around. The panel now says
why he did each thing, and the honest answer is mostly "Nothing needed him." After this stage what he does
comes from your tasks, your focus, your day or what he remembers.

Pictures: `docs/superpowers/mockups/yard/preview.png` (open `index.html` beside it for a larger view).

## Half A: help with the work
1. **Morning brief.** When you first sit down (5:00 to 12:00), one message replaces the separate greeting and
   plan question: due today, still open, today's reminders, and one line from yesterday. Then **Plan it**.
2. **Drift.** In a focus session he watches which app is in front (names only, as now). After 4 minutes
   in one that isn't part of the job: "Stremio, 4 minutes. Part of the job?" **It is** and he remembers that
   app counts as work. **Back to it** and he says no more for 10 minutes. The app you were in when focus
   started always counts. He can't tell a work page from a video inside Brave, so for Brave he asks once and
   goes by your answer.
3. **Splitting a task.** `split the report` gives three to five small steps to accept or refuse. They sit under
   the task, and he brings up the next one. Without fresh lines, or for a task from your mail, he asks you
   for the steps instead.
4. **Breaks that suit you.** You took 4 of 15. Each one ignored makes him wait 10 minutes longer before the
   next (up to 90); each one taken brings it 10 back towards your setting. He also stops repeating an
   ignored nudge every half hour: once per stretch, and once more at 2 hours. When you accept or ignore
   them is now written down, so later he can learn your hours. So far only the totals were kept.
5. **One question a day**, at a quiet moment, never in focus: "What does a good day look like for you?" The
   answer goes in his memory. Three days unanswered, and he asks weekly instead.
6. **"How was today, 1 to 10?"** with the debrief. It goes in the diary, and `week` shows the pattern.

## Half B: his corner
7. **Cubes.** Each finished task becomes a cube he carries over and stacks; the main one is green. The stack
   lasts the day. In the morning he clears it away.
8. **The plant** grows with focus: seed, then 1, 3, 8 and 20 hours in the month. It never wilts: he keeps
   score of what you did, not of what you didn't. A new seed on the 1st; grown ones stay on the panel.
9. **The crate.** `keep <link or note>` drops it in. He brings it back when you start a task that shares its
   words, or on Sunday if it never fitted. `crate` lists it.
10. **His desk.** In focus he sits and works at it, and looks up when you drift.
11. **Sunday painting.** Your week as a picture of focus by day, kept on the panel.
12. **Thinking** turns two small tape reels on his face while he waits for words.

The random walks stay but become rare: with something real to do, that comes first.

## Where the corner sits
Beside him at the bottom right, about 160 by 60 pixels, never in the way of a click. It stays while that spot is
empty desktop. When a window covers the spot he hides it, and shows it for 10 seconds at the moments that
matter: a task finished, focus over, the debrief. `corner = false` in `config.toml` switches it off.

## Approaches
1. **The brain decides, the body draws (picked).** One new message says what stands in the corner. Survives the
   brain moving to a server, and the 3D body can draw the same things later.
2. All in the body. Less traffic, but it holds no tasks or memory, by rule.
3. Only on the panel. Far less work, but then he does nothing where you can see it.

## What changes in the rules
- "A model's answer can be said or remembered, never acted on" gets one exception: suggested steps
  become tasks, only after your yes.
- **Sent to Claude, new:** the name of a task you ask him to split, your 1 to 10, and what is in the crate if you
  typed it (never the page behind a link). Drift is decided on the laptop.
- The CPU limit stays; the 80 MB memory limit is gone (your decision), so memory is only reported. The corner is drawn once and not again until it changes.

## Not in it
Calendar and weather in the brief (needs the Google connection), judging websites, blocking apps, jobs
(stage 4).

## Checks
- Tests with a fake clock for the brief, drift, break timing, the daily question, steps and the plant.
- The private-text test grows to cover splitting, the crate and the score.
- The corner drawn at 1x and 2x, and looked at; CPU and memory of the real robot, at rest and while carrying.
- Done when, after a week, most of the panel's log gives a reason other than "Nothing needed him."

## Order
Half A first, installed and used on its own; then half B.

## As built
- The message is `BrainCommand::Corner`. Only the crate is stored; cubes, plant and paintings are worked out from
  the tasks and focus sessions already there.
- A finished task's cube replaces the hop he used to do. He carries it home even over your work, then backs out.
- He clears up and paints only when you are there, and at least a minute after the last exchange.
- At most ten cubes are drawn. The painting makes the corner wider than 160 by 60 on Sunday evenings.
- Measured on a hidden test desktop at 1x: 0.9% of a core at rest, 1.5% in focus, 11.6% while carrying, 21 MB.
