# The activity engine (and a rustic new look)

## Intent

Skipper should never just sit there. He should be busy with something all the time: walking somewhere,
sweeping a corner, kicking a ball, nodding off, peeking round the screen edge. He picks these at
random moments. Sometimes one follows straight on from another, and sometimes there are a few
minutes between them. The aim is the liveliest desktop robot there is, and a companion rather than
a widget.

The engine is the robot's working heart. The first list of activities is the 100 below. The user
will edit and add to it later, so adding or tuning an activity must not mean touching engine code.

He also gets a new look: an old, worn, rustic little work robot. He keeps his own silhouette and
his face screen, and he has one endearing defect, a broken voice box (he can't talk yet).

## Goals

- **Always something going on.** The gaps between activities vary: 0 to 5 s for chained ones
  (slip, then embarrassed), up to several minutes when you're busy. He is never frozen. Between
  activities he still blinks, breathes and looks around.
- **The whole desktop is his stage**, apart from the window you're working in (see Roaming).
- **Instant reflexes.** Pointer flee and follow, eyes tracking the cursor, a flinch at a nearby
  click, a reaction to being dragged, a wave hello when you come back. These happen without a
  round trip to the brain, and they interrupt whatever he's doing. Afterwards he carries on.
- **Not distracting.** He never crosses or covers the window you're working in. That includes
  nudges and reminders: he comes up to its edge, not over it.
- **Data-driven activities.** Each activity is a short script of steps in a TOML file built into
  the body. The brain's picking metadata lives in a TOML file built into the brain.
- **A rustic redesign** with more body to act with: two arms, head tilt, crouch, hop, facing
  left or right, lying down, and props.
- **The defect:** a dented speaker grille on his chest. When he "speaks" (a bubble opens) it
  sputters static and sparks. Now and then he thumps his chest to fix it. The text bubble works
  as it does today.

## Non-goals

- No legs. He keeps his treads, and the activities written for legs are adapted to treads (see the
  catalogue).
- No real voice. That waits for the LLM step, and the defect is the in-world reason.
- Activities change nothing on the user's machine. "Cleaning", "organising" and "window cleaning"
  are pretend: drawn props and dust motes, never real files or windows.
- No new LLM calls. Choosing the next activity is ordinary scored picking.

## Anti-goals (failure even if it technically works)

- He walks across the text you're reading, or a click meant for the window underneath lands on
  his transparent box.
- He's busy all the time in a frantic way. The rhythm must have long calm stretches.
- He looks like a copy of a film robot. CLAUDE.md says he is original and references no other
  characters. The look borrows the genre (a boxy salvage work-bot, worn yellow paint, rust,
  treads), not any one character's design.
- Idle CPU over 2% or RAM over 80 MB because something animates or polls continuously.
- A broken activity script or prop crashes the robot. It should be logged and skipped.

## Constraints (from CLAUDE.md and the code as it is)

- Body: winit 0.30 on X11/XWayland, x11rb 0.14, tiny-skia, fontdue. Brain: tokio and axum, with no
  desktop assumptions. Shared types go in `skipper-protocol`, and changing them bumps
  `PROTOCOL_VERSION` (today it's 5, so this makes it 6).
- The personality engine (brain) decides whether and when he acts. The body holds no
  personality logic, with one exception: the reflex rules and the offline shuffle, which are
  mechanical.
- The robot window never takes focus. Sleep between frames, and drop to a low frame rate when
  nothing moves.
- Quiet hours and stand down: no sounds, no roaming, only resting activities (sit, nap, blink,
  breathe).
- Existing behaviour must keep working and takes priority over activities: bubbles, confirm
  prompts, mail badge, nudge flights, close trips, wake and sleep, drag, the menu, fullscreen
  hiding.
- **XWayland limits what the body can see.** `active_window` and `frame_rect` only see X11
  windows, and the pointer position from `QueryPointer` goes stale while the pointer is over a
  native Wayland window. Reflexes and the work-zone rule have to degrade gracefully (see below).
- Work in progress: the wake-and-sleep change (`2026-12-09-wake-and-sleep-design.md`) is
  uncommitted in the tree. It gets finished and committed before this work starts.

## Approaches considered

1. **The brain decides everything.** It picks every activity and every reaction, and the body
   just performs. This fits "the personality engine decides", but reflexes would lag over the
   socket and he'd freeze while the brain is offline.
2. **The body runs the engine itself.** Instant, and works offline, but it splits the personality
   across two places, breaks the body/brain rule, and wouldn't move to the server later.
3. **The brain decides, and the body has reflexes (chosen).** The brain picks activities and
   timing ("his will"). The body owns a small fixed set of instant reflexes and a fallback shuffle
   for when the brain is offline. Choreography is data in the body.

The user picked 3.

## Decisions made with the user

- Approach 3.
- Roaming covers the whole desktop (not a bottom strip or the corner).
- He never goes over the window you're working in, including for nudges and reminders. He stays
  around it.
- The look is rustic, old and worn, with a broken voice box as the defect.
- He gets around along the bottom and the side edges, and flies or hovers to reach other places.

## Design

### How the parts fit

```
brain  persona/routine.rs   picks next activity + when ──Perform{activity, place}──▶ body
                            (mood, time, history, user state)                   act/player.rs
       ◀── ActivityEnded{activity, outcome} ──────────────────────────────────── (runs the script)
                                                                                act/reflex.rs
                                                                                (interrupts, instant)
                                                                                act/fallback.rs
                                                                                (brain offline)
```

### Protocol v6 (`skipper-protocol`)

- `BrainCommand::Perform { activity: String, place: Place }`. Activity ids are snake_case
  strings (`sweeping_dust`) so new activities need no protocol change.
- `Place` is abstract, so the brain knows nothing about pixels: `Here`, `Anywhere`, `Edge`
  (any screen edge), `Corner`, `Home`, `NearPointer`, `NearWork` (beside the working window,
  never over it), `Bottom` (bottom of the screen).
- `BodyEvent::ActivityEnded { activity, outcome }`, where `outcome` is `Done`, `Interrupted`
  (by a reflex or existing behaviour), `Skipped` (unknown id, or the place was impossible) or
  `Failed`.
- `BodyEvent::Reflex { kind }` reports reflexes that are worth a mood change (dragged, poked,
  waved hello, ran from the pointer), so the brain can let them shift mood and chain a
  follow-up, for example a sulk after a rough drag.
- The existing `UserActive` and `UserIdle` events already tell the brain whether you're busy.

### Brain: the routine (`crates/skipper-brain/src/persona/routine.rs`)

- **`assets/activities.toml`** has one entry per activity: `id`, `category`, `energy` (cost
  0 to 3), `mood` (which mood levels make it likelier: energy, pride, irritation, concern),
  `when` (`any`, `user_idle`, `user_away`, `quiet_ok`), `place` (the default `Place`),
  `cooldown_min`, `weight`, and `then` (optional follow-ups with odds, such as
  `slipping → [embarrassed 0.5, laughing 0.2]`).
- **Picking.** A weighted random choice over the activities that are allowed right now. Weights
  are multiplied by mood fit and time of day (lively in the morning, calmer late). Anything still
  on its cooldown is out, and so is anything done in the last 3 picks, which avoids repetition.
  This is #100, "creating its own routine". It goes through the same hard rules as behaviours,
  so quiet hours and stand down filter it.
- **Gaps.** After `ActivityEnded`:
  - a `then` follow-up, when one wins its odds, goes out after 0 to 5 s;
  - otherwise the gap is drawn by user state: you're active means 2 to 8 min and low-energy
    activities only; you're idle (more than 2 min) means 20 s to 3 min, anything goes; you're
    away (more than 15 min) means mostly nap, sit and charge, with long gaps.
  Every gap is jittered so there's no visible beat.
- **Mood feedback.** A finished activity nudges mood a little. A successful game raises pride, a
  long run lowers energy, and so on. These go through the existing `Mood::shift`.
- **History.** A new migration adds `activity_log(at, activity, outcome)`. The brain keeps the
  last 50 in memory for cooldowns and repeat-avoidance.
- **Timing uses `Clock`,** so tests drive it with the fake clock.
- `tick()` already runs on a timer. The routine sets the next due time and `tick` sends the
  `Perform` when it comes due.

### Body: activities (`crates/skipper/src/act/`, a new module)

- **`assets/choreography.toml`** (built in with `include_str!`) has one script per activity id.
  A script is a list of steps, and each step has a duration:
  - `go { to, speed, facing }`: drive somewhere (`to` is the resolved place, or an offset);
    `facing` can be `forward`, `backward` (#5) or `side` (#6).
  - `face { expression }`: set the face screen.
  - `arm { side, move }` / `arms { left, right }`: one of the arm moves, extended (see Rig).
  - `body { tilt, crouch, lean, hop, spin, lie }`: whole-body pose changes, tweened.
  - `prop { name, attach, action }`: show or hide a prop, held in a grip or placed beside him.
  - `sound { cue }` and `wait`. `repeat { times, steps }` covers loops such as sweeping
    strokes or push-ups.
  - `random { … }` picks one of several sub-steps, so the same activity varies each time.
- **`act/script.rs`** loads and validates the TOML. Bad entries are logged and dropped, and the
  rest load.
- **`act/player.rs`** is pure: given a script, a start time and `now`, it returns a pose overlay
  (body pose, arms, face, prop state) plus the window position target. It is unit-tested like
  `animation.rs` and `flight.rs`.
- **`act/place.rs`** turns a `Place` into a point on a monitor and plans the route there, keeping
  out of the work zone.
- **`act/reflex.rs`** (pure rules plus a small state) covers: pointer near and fast means flee
  (#52); pointer near and slow means eyes track, sometimes with a reach or poke (#56, #57) or a
  follow (#51); a click within about 60 px of him means a flinch, jump or surprise (#60); drag
  start and end mean dangling, then a dizzy wobble or a huff (#80); you come back after being
  away means a wave hello (#54); you leave means a wave goodbye (#55). Reflexes interrupt the
  current activity, which ends as `Interrupted`. After a reflex he settles and waits for the
  brain.
- **`act/fallback.rs`**: while the brain is offline, a local shuffle runs a short whitelist of
  harmless activities (blink, look around, short walk, sit, stretch, yawn) on simple random gaps.
  No personality, just "not frozen".
- **Priority, highest first:** wake/sleep, drag, the menu and input box, confirm prompts and
  bubbles, close trips and nudge flights, reflexes, then activities. A higher one pauses or
  cancels a lower one.

### Roaming and the work zone

- **Getting around (the user picked "bottom and edges").** He drives along the bottom of the work
  area and climbs the left and right screen edges, rotated 90° (#87). To reach anywhere else
  he flies there in the existing tilted arc and hovers, with his treads idling and a small
  thruster flicker under him. Floors on window tops are a possible later addition and are not
  part of this work.
- **The work zone** is the frame of the active X11 window plus a 24 px margin, while you were
  active in the last 2 minutes. Routes and targets never enter it, and if a window moves over him
  he backs out of the way. `NearWork` means a spot right beside it: on the bottom, on an edge, or hovering at its side.
- **When the body can't see the active window** (a native Wayland app is focused), the work zone
  becomes "the middle of the screen". While you're active he stays along the bottom and near
  the edges. Once you're idle, the whole desktop is open again.
- **When the pointer position is stale** (it hasn't changed while you're active, which usually
  means it's over a Wayland window), the pointer reflexes switch off rather than reacting to an
  old position.
- **Click-through.** Add the x11rb `shape` feature and set the window's input shape to his body
  outline (a few rectangles, updated when the pose changes enough). Clicks on the empty part of
  his box pass through to what's underneath.
- **Home** is the configured bottom-right spot. He returns there for nap and charge.

### Rig: more body to act with (`render/`)

- **Two arms at once.** `Pose::arm: Option<ArmPose>` becomes `arms: [Option<ArmPose>; 2]`.
  New moves: `Hold` (grip a prop), `Sweep`, `Wipe`, `Throw`, `Catch`, `Clap`, `HandsOnHips`
  (arms akimbo against the torso), `CoverFace`, `Scratch` (head), `Heart` (both arms), `Thumb`,
  `HighFive`, `Shake` (handshake), `Cross` (crossed arms). These are keyframes, the same as
  today's moves.
- **Body pose:** `facing` (left or right; the whole figure is mirrored), `head_tilt` (degrees),
  `crouch` (0 to 1: the neck lowers and the torso squashes), `lean`, `hop` (an extra bob),
  `spin` (a squash on the x axis that fakes a turn), `lie` (the whole figure rotated onto its
  side for nap, playing dead and slipping), `tread_speed`.
- **Props** (`render/props.rs`): small vector drawings, each with a grip point. Batch by batch:
  broom, rag, mop, vacuum nozzle, trash bag, bin, watering can, plant, ball, hoop, brush and
  canvas, blocks, book, tiny keyboard, fishing rod, paper plane, notice board, gift box, charging
  pad, ladder, dust motes. Props that leave his reach (the ball, the plane) are drawn in a second
  click-through overlay window (the existing `Overlay` type), so his own window stays small. It
  opens beside him, 250 px ahead and 60 behind, only where neither the work nor his corner is
  (`app/yard.rs`); the things themselves are in `render/gear.rs`.
- **Window size:** the robot box grows from 120×120 to about 160×140 logical px, so the arms and
  props fit. With click-through, the larger box costs nothing.
- `FrameKey` and the sprite cache gain the new fields. During activities he draws from scratch
  (as he already does while the head swings), and he drops back to cached sprites when still.

### The rustic redesign

The silhouette stays: square head, face screen, springy neck, antenna, torso, treads, side arm
ports. The face screen and all its expressions stay exactly as they are.

- **Paint:** worn yellow and ochre over bare steel. Edges are rubbed through to grey, there are
  rust streaks under the rivets, and one panel has been patched with a mismatched grey plate.
- **Wear:** a dent in the head's top corner, the antenna slightly bent, scratches on the torso,
  and one tread cleat missing (you see the gap roll round).
- **The defect:** a round speaker grille on the chest with a dent across it. When a bubble opens,
  the grille flickers, a few sparks pop and a short crackle sound plays (a new synthesized `Static`
  sound). Speaking still works through the bubble. Now and then the brain schedules
  `fix_voice_box` (an extra activity): he thumps his chest twice, the grille sputters, and
  nothing is fixed.
- **Palette:** the changes live in `render/paint.rs`. The screen glow stays mint, so the face
  still reads as the face.

### Sounds

Existing cues are reused where they fit. New synthesized cues: `Static` (the defect), `Sweep`
(a soft hiss), `Boing` (jumps), `Thud` (falls), `Clap`. All respect quiet hours and the mute
setting as today.

### Activity catalogue: what each one becomes, and in which batch

Treads instead of legs. Where an item names legs or feet, here is the adaptation.

| Batch | Activities | Notes |
|---|---|---|
| **E1: engine plus basics** | 1 random walk, 2 fast run, 3 tiny jump, 5 backwards, 6 sideways, 7 tiptoe, 23 confused, 61 sit, 63 yawn, 64 look around, 65 blink, 66 breathing, 67 scratch head | Tiptoe: slow treads, crouched, eyes darting, no sound. Sideways: facing the viewer and sliding. Sit: crouch all the way down onto the treads. 65 and 66 already exist and become activity ids too. |
| **E2: reflexes** | 51, 52, 53, 54, 55, 56, 57, 60, 80 | Body-side reflexes. 53 (look at the user) is a face expression with the head centred. |
| **E3: emotions** | 4, 21, 22, 24, 25, 26, 27, 28, 29, 30 | Hands on hips (28) uses both arms against the torso. Stomping (24) is tread jolts. Crying (27): sits, and the face shows tear pixels. |
| **E4: funny** | 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 8, 9, 10 | Tail chasing (34): spinning after a loose cable on his back. Backflip (36): a hop and full rotation, landing on his side, then he rights himself. Crawl (9): fully crouched, slow, the head low. Stretching walk (10): arms up, neck extended. Built 2026-12-26, with two changes: sneak (38) hides behind the edge of the screen instead of stalking the pointer, and crawl and stretching walk go out and back from where he stands, since a walk from his own spot flies. |
| **E5: cleaning** | 11–20 | Dust motes appear where he sweeps and fade. Window cleaning (19): wiping in the air as if on glass, never touching a real window. Watering (18): a plant prop that perks up. Built 2026-12-26. |
| **E6: games and hobbies** | 41–50 | Ball, hoop, canvas, blocks, book, keyboard, rod, plane props. The plane and a kicked ball fly in the overlay window. Built 2026-12-26. Painting (43) is `paint_canvas`, as `paint` is the weekly picture in his corner. |
| **E7: physical tricks** | 81–90 | Climbing (81): a ladder prop. Wall climbing (87): drives up a screen edge, rotated 90°. Rolling (83): curls (crouch plus lie) and rolls. Balance on one leg (84): balances on one tread corner, tilted. Hopping (85): little alternating hops. Built 2026-12-26. |
| **E8: social** | 71–79, 94 | High-five (71) and handshake (73) trigger when you click his raised hand during the gesture. Thumbs up, clap, celebrate (72, 75, 94) chain after `CloseDone`, a reminder marked done, or a finished break. Built 2026-12-26: a thumbs up for a closed app, applause for a reminder, and the celebration once they are back from the break. |
| **E9: helpful** | 91–99 (100 is the engine itself) | Notice board (91): holds up a sign with the mail or reminder icon, and sits alongside the badge rather than replacing it. Time (92): a holographic clock above his head. Break reminder (93): existing `WorkedTooLong` nudges are performed as this activity, beside the work window. Battery (97): reads the real battery level the system watcher already has. Charging (98): drives home to a charging-pad prop and the bolt face shows. Gift (96): a gift box that opens on click and shows a small quip. Built 2026-12-26, with two changes: the clock is a real one he holds at his chest, as his window has no room above his head, and the bell on the notice board stands for the next reminder within a day. A break is always suggested in words; the sign beside the work comes on top, when there is room. |

### The full list (ids)

The user's list, with the id each one gets. The batch is in brackets.

| # | id | # | id |
|---|---|---|---|
| 1 | random_walk [E1] | 51 | follow_cursor [E2] |
| 2 | fast_run [E1] | 52 | flee_cursor [E2] |
| 3 | tiny_jump [E1] | 53 | look_at_user [E2] |
| 4 | big_jump [E3] | 54 | wave_hello [E2] |
| 5 | walk_backwards [E1] | 55 | wave_goodbye [E2] |
| 6 | walk_sideways [E1] | 56 | eyes_on_cursor [E2] |
| 7 | tiptoe [E1] | 57 | poke_cursor [E2] |
| 8 | run_circles [E4] | 58 | edge_peek [E2] |
| 9 | crawl [E4] | 59 | window_watch [E2] |
| 10 | stretch_walk [E4] | 60 | click_flinch [E2] |
| 11 | sweep_dust [E5] | 61 | sit [E1] |
| 12 | pick_rubbish [E5] | 62 | nap [E1] |
| 13 | vacuum [E5] | 63 | yawn [E1] |
| 14 | mop [E5] | 64 | look_around [E1] |
| 15 | organise [E5] | 65 | blink [E1] |
| 16 | dust_off [E5] | 66 | breathe [E1] |
| 17 | empty_bin [E5] | 67 | scratch_head [E1] |
| 18 | water_plant [E5] | 68 | clean_self [E1] |
| 19 | clean_window [E5] | 69 | lean_edge [E1] |
| 20 | take_out_rubbish [E5] | 70 | wake_up [E1] |
| 21 | excited [E3] | 71 | high_five [E8] |
| 22 | sad [E3] | 72 | thumbs_up [E8] |
| 23 | confused [E1] | 73 | handshake [E8] |
| 24 | angry [E3] | 74 | point_at [E8] |
| 25 | curious [E3] | 75 | clap [E8] |
| 26 | laugh [E3] | 76 | heart [E8] |
| 27 | cry [E3] | 77 | shake_head [E8] |
| 28 | proud [E3] | 78 | nod [E8] |
| 29 | embarrassed [E3] | 79 | call_attention [E8] |
| 30 | surprised [E3] | 80 | dragged [E2] |
| 31 | slip [E4] | 81 | climb_ladder [E7] |
| 32 | bump_wall [E4] | 82 | slide [E7] |
| 33 | doze_standing [E4] | 83 | roll [E7] |
| 34 | chase_tail [E4] | 84 | balance [E7] |
| 35 | dance [E4] | 85 | hop [E7] |
| 36 | backflip [E4] | 86 | spin_jump [E7] |
| 37 | dizzy [E4] | 87 | wall_climb [E7] |
| 38 | sneak [E4] | 88 | duck [E7] |
| 39 | play_dead [E4] | 89 | somersault [E7] |
| 40 | celebrate_nothing [E4] | 90 | balance_object [E7] |
| 41 | football [E6] | 91 | notice_board [E9] |
| 42 | basketball [E6] | 92 | show_time [E9] |
| 43 | paint [E6] | 93 | break_reminder [E9] |
| 44 | ball_toss [E6] | 94 | celebrate_work [E8] |
| 45 | build_blocks [E6] | 95 | search [E9] |
| 46 | read_book [E6] | 96 | bring_gift [E9] |
| 47 | play_keyboard [E6] | 97 | check_battery [E9] |
| 48 | exercise [E6] | 98 | recharge [E9] |
| 49 | fish [E6] | 99 | explore [E9] |
| 50 | paper_plane [E6] | 100 | (the routine itself) |
| – | fix_voice_box [R] | | |

Batch E1 also covers 62 nap (lie down, eyes shut, Z pixels), 68 clean_self (brushes his torso with
one grabber), 69 lean_edge (drives to a screen edge and leans back on it) and 70 wake_up (the
end of a nap, reusing the wake animation's eyes). Batch E2 also covers 58 edge_peek (he hides past a
screen edge with only the head showing) and 59 window_watch (head and eyes turn toward a window
that just opened or moved; the work window is the most interesting).

### Testing

- `player.rs`, `place.rs`, `reflex.rs` and the brain's `routine.rs` are pure and unit-tested:
  scripts give the expected poses at given times, routes avoid the work zone, reflexes fire and
  interrupt as expected, and picks honour cooldowns, quiet hours and mood weights (with the fake
  clock).
- A workspace test checks that every id in the brain's `activities.toml` has a script in the
  body's `choreography.toml`, and the other way round.
- Wire test for protocol v6.
- Visual checks: each batch adds its activities to the existing preview/snapshot path
  (`draw_robot` under `cfg(test)`) so frames can be eyeballed as PNGs.
- A CPU check after each batch: idle between activities stays under 2%.

### Settled after the builder review

- **What the first plan covers:** batches R, E1 and E2 task by task. Each later batch gets its own
  short plan once the one before it has landed and been tried on the desktop. *(My call.)*
- **Nudges and reminders** follow the work-zone rule from E2. The mail nudge, break nudges and
  reminder trips stop beside the work window instead of flying to the pointer, as the user asked
  ("specially for nudges and reminders"). If the pointer is outside the work zone, he can still
  go to the pointer.
- **Activities and the brain's hard rules:** a silent activity doesn't count against the rate
  limits for speaking or nudging. A due reminder, a serious event or an open confirm prompt holds
  back the next `Perform` until it's dealt with, and a running activity is interrupted for it.
  Quiet hours and stand down filter the list to `quiet_ok`. *(My call.)*
- **Words in activities:** `Perform` gets an optional `line: Option<String>`. The brain writes it
  through the `LineWriter` (the quip bank now, the LLM later), for the gift quip, the notice board
  and the like. The body never makes up activity text. *(My call.)*
- **Idle and away:** `UserIdle { seconds }` and `UserActive` already carry the timing. The brain
  keeps "last active" and works out idle (2 min or more) and away (15 min or more) from its
  `Clock`. Away isn't stand down: it narrows the list to calm activities (nap, sit, recharge,
  look_around) with long gaps. Sounds stay on, unless it's quiet hours. *(My call.)*

## Left to the builder

- Exact keyframes, durations, tween curves and prop drawings, within the look described here.
- Gap and weight numbers, which are starting points to tune by feel.
- How the input shape is approximated (rectangles are fine).
- Whether `act/` script steps are an enum with serde, or something similar.
- File splits inside `act/` and `render/`, keeping to the CLAUDE.md layout. Add `act/` to the
  module layout in CLAUDE.md.

## Calls I made (for the user to check)

- Window grows to about 160×140, with click-through to make that harmless.
- Thrown props fly in a second overlay window.
- While a native Wayland app is focused, the work zone is the middle of the screen.
- Build order E1 to E9, with the rustic redesign and rig coming first (batch R, before E1).
- The extra `fix_voice_box` activity for the defect.
