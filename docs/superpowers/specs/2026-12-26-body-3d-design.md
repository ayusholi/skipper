# The 3D body

**Goal:** Skipper turns, looks round and moves with weight, and is still himself. Design A, two tracks, chosen from the
pictures.

Status: **waiting for approval.** Pictures: `../mockups/body/turning.png`, `moving.png` and `moving.gif`. The sketch that
drew them is in `../mockups/body/sketch/`; it is for reference, not for use as it is.

## What changes
| | |
| --- | --- |
| **Shape** | Real depth: a boxy head with a pack on its back, round ears, a small torso, two tracks with rusty wheels |
| **Turning** | To any angle, instead of flipping like a sheet of paper. His dent and grey plate stay on their own side |
| **At rest** | Turned about 18 degrees toward the middle of the screen, where your work is |
| **Looking** | The head turns toward what he looks at, up to 35 degrees; the eyes do the rest. Then the body follows, if he goes there |
| **Driving** | Turned 60 degrees, so his face stays in view. The tracks run at the speed he moves |
| **Weight** | He leans back setting off, tips forward braking, sinks a little on landing, and his antenna whips |

## What stays
- Every face, drawn by the same code, now on a curved screen. Every activity, sound, reaction and line.
- Size and window, bubbles, menu, badges. His corner, desk, cubes, plant and crate stay flat; the outline and paint match.
- The rules: he never takes the keyboard, and clicks beside him go through. The click area follows his new outline.

## The parts not in the pictures
- **Arms:** the same moves, from the ports on his sides, with depth. To press a close button he faces you squarely, so
  the hand lands on the same spot as now.
- **Lying down:** he tips over the end of his tracks, as now.
- **Carrying:** the cube is a real cube, held in front.
- **Flame, sparks and the bolt he drops:** drawn flat, at the right place on his body.
- **The crew:** the same body in their own paint, turned toward their cubes. The panel gets new pictures of all of them.
- **The line where his dent meets the top of the head** gets tidied.

## Ways to build it
1. **A small painter of our own, on the processor (chosen).** About 300 lines, no new crate. It has been tried: the
   pictures come from it.
2. **The graphics card.** Cheap to draw, but a large new dependency, more memory, and a graphics driver kept awake for
   one small robot. Not tried.
3. **Pictures made beforehand for each angle.** Cheapest to show, but lean, tilt, arms and faces can't be combined
   without thousands of them.

## Processor
The limit stays 20% of one core while he moves. Measured at your screen's scale, drawing only:

| | A frame | At 30 a second |
| --- | --- | --- |
| Today, flat | 2.5 ms | 7% |
| First sketch | 20 ms | 60% |
| Sketch behind the pictures | 9 ms | 28% |
| Sketch now, looks the same | 7.1 ms | 21% |

So it is close, not there. In this order:
1. Keep the drawn body while only the head or face moves, which is most of the time.
2. Skip what can't be seen. Outlines take a third of the time, and most of each one is hidden behind him.
3. If the real robot is still over 20%, he turns and drives at 20 frames a second instead of 30. That gives 14%.

At rest he bobs by moving a saved picture, as now, and is only redrawn for a blink or a new face, so it should stay near
today's 0.7%. A crew member's few pictures are
drawn once and kept. Memory: about 10 MB more, by estimate.

## How it's built
- `render/solid.rs`: the painter. `render/figure.rs`: his shape and paint. `robot.rs` keeps the pose, the cache and the
  flat extras, and the old flat figure is deleted at the end.
- `app/weight.rs`: the springs. Given where he should face and how fast he moves, they give the angles and the lean.
- Body only. The brain and the messages between them don't change.
- Steps, each with its tests: 1) shape, turning and faces; 2) arms, lying, carrying, crew; 3) weight, looking, clicks;
  4) measuring, new pictures, deleting the flat figure. You get it when all four are done.

## Left out for now
A turning floor or camera, shadows on windows, 3D cubes and plant in his corner, new activities, and other body shapes
for the crew.

## Checks
Tests for: the pressing hand's spot, clicks at several angles, the springs always coming to rest, nothing cut off at the
window's edge in any activity, and drawing never failing at odd sizes. Pictures of every face, arm move and activity,
looked at one by one. The real robot on the hidden desktop: processor and memory at rest, driving, dancing, and with
three crew at work.
