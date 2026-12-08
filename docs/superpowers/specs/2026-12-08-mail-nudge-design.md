# Mail nudge

## Intent

Mail shows as an envelope on his face and waits for a click. If it goes unseen while you're
working, he should come to you: fly to the pointer, tap toward it with his hand, say who it's
from, and go home. The point is that mail isn't missed because he sat quietly in a corner.

## Goals

- Mail unseen for **2 minutes** after the brain learned of it, while you're at the keys: one
  nudge. Still unseen **10 minutes** after that: one more. Never a third for the same mail.
  New mail starts the count again.
- The nudge: fly to the pointer, **tap** 2–3 times toward it (the tap move from the hands
  work), show the line, go home on a click or after **10 seconds**. A click works as it does
  today (the brain tells the mail and the envelope clears).
- Pointer unknown (GNOME says you're active but the pointer hasn't moved for **30 s**, which
  happens over Wayland-native windows): go to the bottom middle of the screen instead.

## Non-goals / anti-goals

- No nudge in quiet hours, stand down, or fullscreen; none while you're away.
- Never more than two nudges per batch of mail; he must not become a pest.
- He never steals focus; the bubble at the pointer is the same non-focusing bubble.
- A nudge never sends anything off the laptop.

## Approaches

1. **The brain decides, the body flies (picked).** The brain has the mail, its sender and
   subject, and the body's at-the-keys reports; project rules say the brain decides whether
   and when he acts. New command `nudge { text }`.
2. Body times it alone: breaks the brain-decides rule and the body doesn't know the sender.

## Design

**Protocol** (`skipper-protocol`): `BrainCommand::Nudge { text: String }`;
`PROTOCOL_VERSION` 3 → 4.

**Brain** (`mind/mod.rs`): in-memory `MailWatch { since, sent, last }`.
- Started (since = now, sent = 0) when a check adds mail, or when a body connects and mail is
  already waiting and no watch exists. Dropped when the mail is told or all of it is gone.
- On `tick`: due when `sent == 0 && now - since >= 120 s`, or `sent == 1 && now - last >= 600 s`.
  Sent to the last-used connected body only if it isn't quiet (quiet hours or stand down), isn't
  fullscreen and isn't away (`!device.away` and last active within 60 s). If not, it stays due.
- The words: a new quip event `mail_nudge` with one placeholder `{mail}` (the existing
  `announcement`: "Mail from Priya Rao: Invoice for November. And 2 more."), 5–8 lines per
  sass level, all ending with a pointer to click him. Sound `Chirp`.
- Not routed through the behaviour picker: you asked for this rule outright, like telling mail
  on a click. *(My call.)*
- Restarting the brain forgets the count; waiting mail then gets a fresh 2 minutes. *(My call.)*

**Body**:
- Pointer watch: on every idle reading (already arriving every few seconds), sample
  `x11.pointer()`; remember when it last moved. Unknown = idle under 5 s and the pointer
  unchanged for 30 s.
- Spot: robot placed so the tapping hand is just beside the pointer, on the right of it with the
  left arm if he fits, otherwise on its left with the right arm; clamped to the screen. Unknown
  pointer: bottom middle of his work area, left arm.
- Trip: the same flight as closing (out, stay, home) with the stay 10 s and cut short by a
  click. On arrival: tap, then show the line in a bubble lasting 10 s.
- Skipped (and not retried) if he's hidden, silenced, already on a trip, being dragged, or a
  question bubble is up. *(My call: the brain already avoids the common cases; these are rare.)*

## Testing

Brain timing with the fake clock (2 min, 10 min, never a third, quiet/fullscreen/away hold it,
click and gone mail stop it, new mail restarts it). Body: pure `nudge_spot` and pointer-watch
functions; flight stay and cut-short. Manual: leave mail unread for 2 minutes while working, over
an X11 app and over Firefox.
