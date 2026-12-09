# E3: emotions (and the E1–E2 leftovers)

Builds on `2026-12-09-activity-engine-design.md` (the activity engine spec). Main @ aa19e70.

## Intent

Ten emotion activities that make Skipper read as a character with an inner life. The user's
decision: emotions are **him being a character**, not signals about the user. Each one is a tiny
scene with its own in-world cause, never aimed at the user, never a comment on what the user is
doing. Alongside them, the loose ends left from E1–E2 are closed, because several of them (the
mid-air hover, mood feedback, sparks) show up in exactly these scenes.

## Goals

- Ten new activity ids, each a short script in `choreography.toml` plus an entry in
  `activities.toml`: `big_jump`, `excited`, `sad`, `angry`, `curious`, `laugh`, `cry`, `proud`,
  `embarrassed`, `surprised` (spec #4, #21, #22, #24–#30).
- New face expressions and small body effects they need.
- Mood feedback: a finished activity nudges mood.
- Sass changes how angry he gets.
- The seven leftovers below are fixed.

## Non-goals

- Emotions triggered by the user's state or events (mail, reminders, the user being slow). Mood
  makes an emotion likelier; nothing makes one happen.
- Props (`render/props.rs`) — the bolt and the spark here are small one-off effects, not props.
- Protocol changes. `PROTOCOL_VERSION` stays 6.
- Any LLM work.

## Anti-goals

- He looks like he's sulking *at* the user, or crying because of them.
- Sad or cry ends sad. Both always end on a recovery (perk up, shake it off, back to idle).
- Cruelty or anything that could read as distress worth worrying about. Crying is small and brief.
- Loud, lively scenes while the user is working, or anything in quiet hours.
- Idle CPU over 2%: effects animate only while their activity runs.

## The scenes

| id | Scene (cause → reaction → recovery) | Energy | When | Quiet ok |
|---|---|---|---|---|
| `curious` | Notices a spot beside him; leans in, head tilts, `thinking` face, a second tilt the other way, straightens. | 0 | any | yes |
| `laugh` | Shakes on the spot (small fast lean wobble), new `laughing` face (arc eyes, open grin). | 1 | any | no |
| `surprised` | A spark pops from his voice box; new `surprised` face (wide eyes, round mouth), small hop back, blink, idle. | 1 | any | no |
| `proud` | Straightens, both arms `hands_on_hips`, `pleased` face, small chin-up tilt, holds, relaxes. | 1 | any | no |
| `embarrassed` | Lurches forward over nothing (lean + crouch jolt, `Thud`), both arms `cover_face`, new `embarrassed` face (eyes looking down, blush pixels), peeks, recovers. | 2 | user idle | no |
| `sad` | A bolt drops off his side (bolt effect, `Thud`); he looks down at it, new `sad` face (drooped eyes, down mouth), antenna droops, sighs (`Sleepy`/`Fall`), then shrugs, picks up his posture, idle. | 1 | user idle | no |
| `cry` | Sits (crouch 1.0), new `crying` face with falling tear pixels, two sniffs (small hops), wipes with `wipe` arm, perks up to `pleased`, stands. | 1 | user idle | no |
| `angry` | A tread snags (treads stop, tread jolt), `annoyed` face, stomps it free (tread jolts + `Thud`), huff, idle. Two variants, see Sass. | 2 | user idle | no |
| `excited` | Rapid small bounces (hop repeat), `pleased` face, arms `wave` or stretch, `Boing`. | 2 | user idle | no |
| `big_jump` | Crouches deep, launches into a high hop (hop ≈ 3× tiny_jump), lands with a squash and `Thud`. | 3 | user idle | no |

The "Energy" column is the activity's cost. The existing rule (no energy > 1 while the user is
active) already gives "only quiet ones while working": curious, laugh, surprised, proud. None of
the ten are `quiet_ok`, except curious, which is soundless and stays still; so in quiet hours
only curious can appear among them.

Chains (`then`): `embarrassed → laugh 0.3`; `sad → curious 0.2` (he goes to look at the bolt);
`big_jump → proud 0.3`; `surprised → curious 0.3`.

Mood fit (makes them likelier; numbers are the builder's to tune): angry ← irritation;
proud ← pride; excited and big_jump ← energy; sad and cry ← concern; laugh ← energy and pride.

## Sass

Sass lives in the brain (`brain.toml`, or `sass N` typed). The routine filters by it with **data,
not a protocol change**: `activities.toml` entries may carry `sass = [min, max]` (inclusive,
default `[0, 3]`), and `Situation` gains `sass`.

- `angry` has `sass = [2, 3]`: the full fit (several stomps, a huff, a shake).
- `grumble` (a new id, `sass = [0, 1]`): frown, one stomp, back to idle. Same category and mood
  fit as angry.

## Mood feedback

`activities.toml` entries gain an optional `after = { energy, irritation, pride, concern }`. When
the body reports `ActivityEnded { outcome: Done }`, the brain applies it with `Mood::shift`.
Interrupted, skipped or failed activities apply nothing. Starting values (builder tunes): laugh
energy +0.1 irritation −0.1; angry/grumble irritation −0.2; big_jump energy −0.15 pride +0.1;
proud pride −0.05 (it's spent); cry concern −0.2; sad concern +0.05; excited energy −0.1;
run/fast_run energy −0.1; nap energy +0.3. Existing E1 activities get values where obvious.

## Body additions

- **Faces** (`render/face.rs`, via `Expression` and `from_name`): `sad`, `crying` (tears animate:
  a few mint pixels fall down the screen, looping only while shown), `laughing`, `embarrassed`,
  `surprised`. `draw_face` stays a single swappable function (memory: more expressions coming).
  They are not lasting `MOODS`.
- **Effects:** a new script step `effect { name }` with two names:
  - `spark`: triggers the voice-box spark burst (the existing talk sparks, ~600 ms) without a
    bubble. Used by `surprised` and by `fix_voice_box` (fixes the missing sputter).
  - `bolt`: a small bolt pops off his side and falls with a bounce to the floor line, then fades
    (~1.2 s). Drawn within his own window; if it would leave the window, it fades early.
- **Tread jolt:** a new `Body` field `jolt` (0–1) that shakes the treads/body sideways in a few
  quick frames; used for the stomp and the snag.
- **Sound:** a new synthesized `Thud` (low, short, soft thump). Respects quiet hours and mute.

## Leftovers fixed in E3

1. **Mid-air hover.** A `land_pending` flag: set when a flight is cut by a nudge visit, a close
   trip or hide. He lands when the trip/visit ends and on unhide, instead of returning to the
   captured mid-air point.
2. **Mood feedback** — above.
3. **`fix_voice_box` sputter** — the `spark` effect.
4. **Thruster flicker while flying:** a small flickering flame/glow under him while airborne
   (spec: "a small thruster flicker under him"). Animates only in flight.
5. **Backing out:** if, while he's idle, the work zone moves over him, he drives (or flies) to the
   nearest spot outside it.
6. **Flights avoid the work zone:** flight paths route around it, as walks already do.
7. **History on start:** the brain loads the last 50 rows of `activity_log` into the routine's
   history at startup, so cooldowns survive a restart.

## Constraints

From CLAUDE.md and the engine spec: no focus stealing, idle CPU < 2%, RAM < 80 MB, a broken
script is logged and skipped, priorities unchanged (reflexes and existing behaviour beat
activities), quiet hours mean no sound and only quiet activities. Brain logic is tested with the
fake `Clock`. `cargo test` and `cargo clippy --workspace --all-targets` stay clean.

## Approaches considered

1. **Sass via a protocol field** (`Perform { intensity }`): flexible, but a protocol bump for one
   activity.
2. **Sass via data — a `sass` range per activity, two ids (chosen).** No protocol change, fits
   "adding an activity must not touch engine code", and any later activity can do the same.
3. **Sass decided in the body:** breaks the rule that personality lives in the brain.

Emotion triggers: mood-weighted random picking (chosen, per the user) versus event-triggered
reactions (rejected: makes emotions about the user).

## Left to the builder

Exact timings, pose numbers, pixel art of the faces and tears, mood numbers, the `Thud` synth
recipe, the thruster look, and how the bolt is drawn. Contact-sheet tests for new faces like the
existing ones. Build order is the plan's call.
