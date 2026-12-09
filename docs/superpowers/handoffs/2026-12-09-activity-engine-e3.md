# Handoff: Skipper activity engine — after E1–E2, starting E3

Date: 2026-12-09. Paste or point a new chat at this file.

## Done and merged (main @ aa19e70, local only, not pushed)
- Spec: `docs/superpowers/specs/2026-12-09-activity-engine-design.md`
- Plan R/E1/E2: `docs/superpowers/plans/2026-12-09-activity-engine-r-e1-e2.md` (Tasks 0–20, all complete)
- Built: rustic look and rig (R); brain routine + 19 activities + offline fallback (E1);
  work zone, pointer feed, reflexes, nudges/reminders and their bubbles keep off the work window,
  brain hears reflexes, rest frame rate 100 ms (E2). Protocol v6.
- 540 tests pass, clippy clean. Executed subagent-driven (Sonnet implementers, per-task reviews,
  final Opus whole-branch review + one fix wave).
- Worktree `/home/honeybadger/Developer/skipper-activity-engine` (branch `activity-engine`) still
  exists; its `.superpowers/sdd/2026-12-09-activity-engine-r-e1-e2/progress.md` ledger holds every
  ruling and deferred minor. Delete the worktree when no longer needed.

## Not yet done by the user
- `./install.sh`, restart (`skipper --sleep`, then `skipper`), then live check:
  `pidstat -p $(pgrep -x skipper) 5 24` and `ps -o rss= -p $(pgrep -x skipper)` — targets < 2% CPU,
  < 80 MB. Install also applies migration 0004 to the real brain.db.
- Manual checks: click-through around him, clicking him still works, `SKIPPER_PERFORM=<id>`.

## Known open bug (fold into E3)
- He can be left hovering mid-air (possibly over the work window) when a flight is cut by a mail
  nudge visit or close trip (they fly home to the captured mid-air `at`), or by hide→unhide.
  Fix: a `land_pending` flag; land on unhide and when the trip/visit ends.

## E3 (emotions) — brainstorming in progress, no design doc yet
Activities (spec ids): 4 big_jump, 21 excited, 22 sad, 24 angry, 25 curious, 26 laugh, 27 cry,
28 proud, 29 embarrassed, 30 surprised.

User decision: emotions are **him being a character**, not signals about the user.

Proposed to the user (awaiting their correction/approval):
- Each emotion is a tiny scene with its own in-world cause, never aimed at the user: sad = a bolt
  drops off; cry = sits, tears on the face screen, sniffs and perks up; angry = stuck tread, stomps
  it free; embarrassed = trips over nothing, covers face; surprised = spark pops from the voice box;
  curious = leans in, head tilt at a spot; laugh = shakes, arc eyes; proud = hands on hips;
  excited = bounces; big jump = crouch then high hop.
- Sad/cry always end on a recovery.
- Mood weights them (irritated → stomps more, proud → hands on hips) but doesn't trigger them.
- While the user is active only quiet ones (curious, small laugh); lively ones when idle; none in
  quiet hours. Sass 0 → softer angry (frown, one stomp); sass 3 → full fit.
- Activities feed back into mood (laugh +energy, stomp −irritation, big jump −energy) — the
  spec's "Mood feedback", deferred from E1.

Leftovers to fold into E3: the hovering bug; mood feedback; fix_voice_box grille sputter; thruster
flicker while flying; backing out when a window moves over him while idle; flights not crossing
the work zone; brain reloading recent activity_log on start.

Needs for E3 (from recon): new face expressions (none exist for sad/cry/laugh/embarrassed/
surprised; keep draw_face swappable), tear pixels, tread-jolt stomp, `Thud` sound.

## Next steps
1. Get the user's corrections on the E3 proposal above, then lay out approaches, write the E3
   design doc (`docs/superpowers/specs/`), builder check, user approval.
2. Write the E3 plan (writing-plans), execute subagent-driven on Sonnet as before.
