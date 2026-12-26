# A worn Skipper and one real crew

**Goal:** they look like real machines, not drawings. Skipper is the battered veteran; the crew are one clean,
professional model, told apart by paint and badge.

Status: approved and built on 2026-12-26. The pictures agreed on are `all.png`, `skipper-turning.png`, `moods.png` and
`any-paint.png` in `../mockups/worn-and-real/`; what came of them is `built.png`. The things beside him followed the same
day, on request: `things.png`. Then he was made smarter and less rusty, also on request: `smarter.png`, before and
after. Last, a new antenna with a lamp, on request: `lamp.png`, by day, after sunset and asleep.

Tried before this and turned down: four bodies with a power each, drawn with ink lines. Too much like a game.

## Both
- No ink lines. Light from the upper left, light from the sky, real shadows of one part on another, a soft shadow on
  the floor.
- Slots, seams and screws are cut into the surface, with a lit edge.

## Skipper
- Same shape, faces and moves. In service for years, but looked after.
- Clean, matt yellow. Rust only in one lower corner, at the small dent, and as a few chips along the edges.
- A dark frame round his screen, and a slim brow over it like the peak of a cap. Dark ears, wheels and antenna.
- His mark: a captain's two cream stripes on his chest, where the crew wear their badges.
- A sprung antenna with a glass lamp in a dark socket and cap. Off by day whatever his mood; from sunset to sunrise lit
  in the colour of his mood; asleep, at any hour, green and breathing over four seconds. A blink or a yawn doesn't
  light it: his eyes have to be shut for 1.3 seconds.
- Sunset is worked out on the laptop (`src/sun.rs`), from the clock and the city the time zone is named after.
- The face stays bright and takes no shadow.

## The crew
- One body: a rounded head, a dark visor with two camera lenses, a graphite body, tracks.
- Six paints, as now. The badge says what they do: a magnifier for research, a list for catching up, a spanner for
  fixes, a gear for several kinds.
- The eyes light up and look about. At work they go from side to side and the light on top pulses, where tape reels
  turned before. Job done: two smiling arcs. Shutters show the other moods.
- Nothing to choose: the badge follows from the jobs they take.

## Approaches
1. **Better light in his own painter (chosen).** No new crate, and every pose and face keeps working.
2. **The graphics card.** The most realistic, but a large dependency and a driver kept awake for a small robot. Ruled
   out for the 3D body too.
3. **Pictures made beforehand in a 3D program.** Good for the crew, who hardly move; not for him, whose lean, tilt, arms
   and faces combine freely. Two ways of drawing would never quite match.

## How it's built
- `render/solid.rs`: the light, the shadows, how much a surface gleams; the ink goes.
- `render/figure.rs`: his paint, with the rust worked out from noise once, when his sides are painted.
- A file of their own for the crew, who are his drawing in another paint now.
- The badge goes in the message that says who is at work. An older message without one gets the gear.
- The panel gets new pictures of all of them. No change to the database.

## The things beside him
- Same places, sizes and meanings as before; made in the same painter (`render/props.rs`), and seen from a little above.
- Cubes are old sheet pressed together with a steel band round it, and no two stand quite alike. A main task's is clean
  teal enamel. The one he carries is the same cube.
- A rusting tin with a plant in it, a slatted crate with what you kept, a linen canvas on an easel with the week
  brushed on, and a plank desk with an enamel mug and his laptop.
- Drawn once and kept until one of them changes: 28 ms for all of them at once, 14 ms for the desk. At his desk he takes
  about 2% of a core, as before.

## Limits
- 20% of a core while he moves, as now. Drawing only, at twice his size, best of several runs (`bench_draw`):

  | ms a frame | 3D body with ink | sketch | built |
  | --- | --- | --- | --- |
  | driving | 3.9 | 5.3 | 2.8 |
  | turning | 3.7 | 5.4 | 2.9 |
  | only the head | 2.9 | 4.4 | 2.4 |
  | only the face | 2.0 | 4.4 | 2.1 |
  | only an arm | 0.3 | 1.0 | 0.5 |

  The ink line cost more than the shadows do. Those are worked out at the final size, a row at a time, and kept while
  only his face changes.
- The real robot on the hidden desktop at scale 2, plugged in, each pair run back to back:

  | of one core | 3D body with ink | built |
  | --- | --- | --- |
  | Driving, the mean of 3 s | 14.0% | 14.6% |
  | Driving, its busiest half second | 32% | 30% |
  | At rest | 1.0% | 1.3% |
  | Three crew at work, he is quiet | 7.5% | 3.9% |
  | Memory | 37 to 42 MB | 44 to 47 MB |

- Painting his sides took 0.46 s in the sketch, which would be felt at start; now 0.05 s, all sides at once.
- What shows at half his size counts.

## Left out
Fire, stretching and the other powers; new activities or voices for the crew; crew who walk about.

## Checks
Every face of his is readable; every paint with every badge; nothing cut off at the edge of a picture; an older message
still works. Pictures of all of it, looked at one by one, then the real robot with three at work.
