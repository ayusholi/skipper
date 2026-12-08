# Skipper's hands

## Intent

Make Skipper feel more physical and interactive. When he does something to the desktop or wants
your attention, he should visibly *do* it with a hand, not just dip or flash. Hands are the
first of three pieces of work (hands, then the mail nudge to the cursor, then music bars); the
nudge will reuse the tap built here.

## Goals

- A jointed mechanical arm with a grabber hand that comes out of a port on his torso for a task
  and folds back when it's done (option B from the mockups).
- One small set of moves any feature can ask for: **extend, tap, press, wave, point, salute,
  retract**.
- Used now in five places:
  1. **Closing an app**: on arrival at the window, the arm reaches up to the window's close
     corner and presses; the polite close request goes out at the moment of the press.
  2. **Nudge**: two or three taps toward the user. Built and testable now; first used by the
     mail nudge (next piece of work).
  3. **Wave**: once, when you click him while he's asleep (quiet hours, stand down) or the brain
     is offline.
  4. **Point**: at a badge when it first appears.
  5. **Salute**: when a reminder (a sticky line) comes up.

## Non-goals

- No arm that reaches outside his own window, and no reaching to arbitrary points (no inverse
  kinematics). He moves himself so the hand lands where it should.
- No hands at rest. His resting look stays exactly as now apart from two small ports.
- No new crates.

## Anti-goals (failure even if it works)

- Idle CPU rises: an arm that is away must cost nothing per frame.
- A gesture delays or blocks the real action (a close request, a bubble, a sound).
- The arm looks floppy or cute-cartoony; he's a small, decisive machine.
- A gesture fires during quiet hours, stand down or fullscreen where it would be noise. (Wave on
  a click is fine: you asked.)

## Constraints

- Stack and rules in `.claude/CLAUDE.md`: tiny-skia drawing, no focus stealing, idle CPU under
  2%, failures logged not fatal.
- Everything is drawn inside the existing 120×120 logical robot box. The torso spans x 29–91,
  y 88–112; the arm and hand must stay within the box at full reach (hand no higher than y ≈ 30,
  no further out than x ≈ 2 or 118).
- Animation logic stays pure and time-driven (`render/animation.rs` style: `Instant` passed in),
  so moves are unit-tested without a display.

## Approaches considered

1. **Set moves, drawn inside his window (picked).** Each move is a short list of keyframes for
   two joint angles (shoulder, elbow) plus grip and how far the arm is out; the renderer blends
   between them. Cheapest, fits the existing pure animator and sprite cache, easy to test.
2. **Inverse kinematics to any target.** Flexible, but he already flies to where he needs to be,
   and it looks stiff without careful tuning.
3. **A separate arm window that can reach past his body.** Lets him reach across the screen, but
   a second always-on-top XWayland window adds stacking and focus risk.

You picked 1.

## Design

### Look

- Two small dark ports on the torso sides, drawn always (at about x 25–31 and 89–95, y 93–100):
  the only change to his resting look.
- Arm: upper arm and forearm as thick rounded strokes in the steel/outline palette, an amber
  elbow joint (`AMBER`, like the status LED), and a two-finger grabber hand that can be open or
  closed.
- The arm slides out of the port (an `out` value 0..1 scales the upper arm from the port) before
  it bends, and slides back in at the end.
- Side: the arm on the side facing the target. Home is bottom-right, so most moves use his left
  (screen-left) arm. A move is mirrored for the right arm.

### Moves

A move is a list of keyframes `(at ms, out, shoulder°, elbow°, grip)` with eased blending. Rough
timings (the builder tunes the numbers):

| Move    | Length  | Shape |
|---------|---------|-------|
| extend  | ~200 ms | out 0→1, arm down |
| retract | ~200 ms | reverse of extend |
| tap     | ~700 ms | extend, raise forearm, 2–3 quick pokes outward, retract |
| press   | ~600 ms | extend, reach up and out to the top corner, close the grip at the hit, hold, retract |
| wave    | ~900 ms | extend, forearm up, 3 side-to-side swings, retract |
| point   | ~800 ms | extend, arm out straight toward the badge side, short hold, retract |
| salute  | ~800 ms | extend, hand to the side of his head, crisp hold, retract |

Moves don't queue. A new move replaces one in progress, except that a **press** during a
close can't be interrupted. While no move is running the arm is "away" and nothing is drawn.

### Where it lives

- `render/arm.rs` (new): pure move definitions, keyframe blending → an `ArmPose`
  (`side`, `out`, `shoulder`, `elbow`, `grip`) for a given time; plus `draw_arm`.
- `render/animation.rs`: `Pose` gains `arm: Option<ArmPose>` (`None` = away). `Animator` gets
  `gesture(now, Move, Side)` and includes an active move in `next_frame`, so the loop runs at
  full frame rate only while an arm is moving and drops back to the low idle rate afterwards.
- `render/robot.rs`: draws the ports in `draw_body`; draws the arm after the body and before the
  head. `FrameKey` gets the arm pose quantised (like gaze); while an arm is moving the sprite
  cache is bypassed, as it is for a swinging head, so the cache doesn't fill with arm frames.
- `app/apps.rs`: the close trip. On arrival (start of `Phase::Press`) start a `press` with the
  arm toward the window's corner. The close request is sent when the press reaches its hit
  keyframe, not at the start of `Phase::Home`. The flight's press phase lengthens to fit the
  move. He perches so the hand's hit point lands on the window's top-right corner (where GNOME
  draws the close button). If hidden mid-flight (fullscreen), skip the move and send the close
  request as now.
- `app.rs` / `app/brain.rs` / `app/badges.rs`: call `gesture` for wave (click while asleep or
  offline), point (a badge first shown), salute (a sticky line shown).

### Rules for gestures

- **Point** and **salute** follow the face: skipped when he's hidden (fullscreen), asleep or
  in stand down. Wave on a click always plays, because you asked.
- A gesture never delays the thing it decorates: the bubble, sound and badge appear on time.
- If drawing an arm fails for any reason, log it and draw him without one.

## Testing

- `render/arm.rs`: each move starts and ends away (`out` = 0); `press` reaches its hit time once;
  mirrored moves are mirror images; poses stay inside the 120×120 box at every sampled time.
- `animation.rs`: `next_frame` is the low idle rate again once a move ends; a new move replaces
  the old; a press isn't replaced.
- `apps.rs`: the close request goes out at the press's hit, once, and still goes out when hidden.
- A dev contact sheet (`SKIPPER_PREVIEW=… cargo test arm_sheet -- --ignored`) showing each
  move's key frames, for checking the look.
- Manual: run `skipper`, trigger each gesture, watch `top` stay under 2% when he's idle.

## Left to the builder

- Exact joint angles, lengths, colours within the existing palette, and timings.
- How the dev aid triggers each gesture by hand, if at all (a menu entry or a debug-only text
  command such as `wave`).
