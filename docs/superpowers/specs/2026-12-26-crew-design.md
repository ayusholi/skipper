# Stage 5: the crew

**Goal:** several Skippers, each with a name, a colour, a role, allowed repositories and a spending limit, working at
the same time. Skipper stays the one you talk to: he hands out the jobs and brings the results.

Status: **built.** Pictures, from before it was: `../mockups/crew/desktop.png` (his real drawing, repainted) and
`../mockups/crew/crew-page.png`.

## What you get
| | |
| --- | --- |
| **Crew to begin with** | Scout (blue, research), Ledger (green, catching up), Wrench (red, fixes) |
| **Your own** | Add, repaint, rename or let go of any on the panel's Crew page. No limit on how many |
| **Handing out** | `research quiet desks` goes to a free member who takes research. `scout: research quiet desks` goes to Scout. `crew` says who is on what |
| **At the same time** | Three jobs at once, the rest wait in line. `at_once` in `brain.toml` changes it |
| **Stopping** | `stop job 3` as now, and `stop all jobs` |

## Each member has
- **Name and paint.** One word, not a command's name. Six paints.
- **What they take:** research, catching up, fixes, or several of these.
- **Standing orders:** a few lines of yours that go with every job of theirs, such as "Prefer official sources".
- **Repositories:** all in `folder`, or only those you tick. The brain checks this before a copy is made.
- **A limit per day:** 2 dollars unless you change it.

## Spending
- Each member's daily limit, and 5 dollars a day for the whole crew (`dollars_per_day`), on top of 1 dollar a job.
- A job gets the least of what is left of the three, less what running jobs may still use. With nothing left it
  waits until tomorrow, and he says so.
- Tried: a job allowed $0.02 stopped at $0.028. It can go over by the step it is on, so the limits are close, not exact.

## On the desktop
- A member at work stands beside his corner at half his size, reels turning, and leaves half a minute after finishing.
  Free ones aren't shown. At most four stand there; the panel shows all.
- They are part of his corner: clicks go through them, and they hide when a window covers the spot.
  `corner = false` hides them too.
- They don't talk, wander or make a sound. Only Skipper speaks: "Scout is back: quiet desks. Open it?"

## The fence stays as it is
No shell, a fresh copy for each job, nothing in your repository without your yes. Two fixes in one repository each get
their own copy and their own branch. **New to Claude:** a member's standing orders, with that member's jobs only.

## How it's built
- Migration 0012: a `crew` table. Jobs already carry a worker's name. Skipper takes a job himself if no member can.
- The runner does up to `at_once` jobs side by side. The panel gets its Crew page.
- One new message from brain to body, `Crew`: who is at work, their paint and face. The body repaints his drawing.
- Cost to the laptop, measured with two at once: about 165 MB and one second of processor time for each job.

## Left out for now
Jobs on a schedule, members passing work to each other, running tests, and voices or memories of their own.

## Settled while building
- Skipper takes a job without a name when everyone who does that kind is busy, too, without their standing orders. He
  doesn't when they are out of money: that would get round their limit.
- A stopped job never says what it cost, so it counts in full. Deleting a job doesn't bring its money back.
- Less than 5 cents left counts as nothing left.

## Checks
Fake-clock tests for handing out, limits and midnight; the runner with several jobs at once on real git repositories;
the private-text test covers standing orders; the page in a browser; processor and memory of the real robot with three
at work; three jobs at once with real Claude on a made-up repository.
