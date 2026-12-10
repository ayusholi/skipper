# Dancing to music

## Intent
When something is playing, Skipper enjoys it: bars on his face screen, head swaying.

## Behaviour
- Playing: a looping bar pattern replaces the smirk; the head tilts gently left and right.
- Paused or stopped: back to the smirk within a couple of seconds.
- Anything that matters more wins: talking, system warnings, mail, alerts, an annoyed or
  pleased face, activity faces, sleep. Quiet hours and stand down: no dancing.

## Approaches
- Set dance loop (chosen): light, simple, doesn't match the song.
- Follow the speaker output: matches the song; needs audio capture and more CPU.

## Constraints
- "Playing" comes from MPRIS on the session bus, polled every 2 s. It can't tell music from video.
- Drawn at about 10 frames a second while dancing, to stay within the CPU budget.
- A missing or failing bus is logged once; the robot carries on.
