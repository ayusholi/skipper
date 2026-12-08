# Gmail notices: design

## Intent
When a new Primary email arrives, Skipper shows an envelope on his face screen and makes one
sound. Clicking him tells me who it is from and its subject.

## Goals
- Notice new Primary mail within about a minute.
- Sender and subject on click, without opening Gmail.

## Non-goals
- Reading bodies or attachments; replying, archiving, marking read or deleting.
- More than one account.
- Signing in on a headless server (reading tokens from the environment is enough for now).
- The mail badges beside the robot (bill, parcel and so on). They stay as they are, unused here.
- Any LLM classifying or summarising.

## Anti-goals
- Beeping for promotions or social mail, or repeatedly for the same mail.
- Making a noise during quiet hours, stand down or a fullscreen app.
- Sender or subject appearing in any log.

## Constraints
- Off unless switched on in `brain.toml`. Nothing leaves the laptop otherwise.
- The brain owns Gmail. It must not assume a desktop. The body only draws, beeps and shows text.
- Secrets live in the keyring (environment variables on a server), never in config or logs.
- A Gmail failure or panic must not stop the brain or the robot.
- Scope: `gmail.metadata` only.

## Approaches
| Approach | Trade-off |
|---|---|
| **A. Check every minute** with the Gmail history API (chosen) | Simple, works anywhere; up to about a minute late |
| B. Gmail push through Cloud Pub/Sub | Faster; more Cloud setup, a renewal job, and still needs checks as a backup |
| C. IMAP with an app password | Near instant; the password opens the whole mailbox |

A was picked: a minute rarely matters for email, and it has the fewest things to break.

## Behaviour
| Case | What happens |
|---|---|
| New Primary mail | Envelope face, one sound |
| Several found in one check | Still one sound |
| More mail while the envelope is up | One more sound for that check |
| Click, one waiting | "Mail from Priya Rao: Invoice for November." |
| Click, several waiting | The newest, then "And 2 more." |
| After he has told me | All waiting mail is cleared, envelope goes |
| Quiet hours, stand down, fullscreen | No sound, then or later; the envelope waits |
| Mail already there when connecting | Ignored |
| Read or removed elsewhere before the click | Dropped; envelope goes if none are left |
| Brain or robot restarted | Waiting mail is still waiting, with no new sound |
| Laptop was asleep or offline | Catches up on the next check, one sound |

- "Primary" means: labelled `INBOX` and `UNREAD`, and none of `CATEGORY_PROMOTIONS`,
  `CATEGORY_SOCIAL`, `CATEGORY_UPDATES`, `CATEGORY_FORUMS`. This also works with tabs turned off.
- The bubble stays until clicked. It is plain: no joke added to someone's subject line.
- Sender is the display name, or the address if there is none. No subject: "(no subject)".
  Long values are cut short with "...".
- A click that dismisses an open bubble does only that. The next click reports the mail.
- A reminder ringing takes the face and the bubble first. The envelope returns afterwards.
- Short system reactions (charger, Wi-Fi) play over the envelope, which then returns.
- The envelope shows in place of the sleeping face during quiet hours.

## Setup
1. Cloud Console (done by me): Gmail API enabled, Desktop client, app **In production**.
2. `skipper-brain gmail connect ~/.local/share/skipper/gmail_client.json`
   - Prints a Google sign-in link, listens on a loopback port, uses PKCE and checks `state`.
   - Stores the client ID, client secret and refresh token in the keyring.
   - Then says the client file can be deleted. It does not delete it.
3. In `brain.toml`, set `enabled = true` under `[gmail]`, and restart the brain.

`skipper-brain gmail disconnect` revokes the token and removes it and any waiting mail.

```toml
[gmail]
enabled = false
check_seconds = 60
```

## Parts
- **Protocol** (version goes to 3): a brain-to-body command carrying whether mail is waiting and
  whether to sound the arrival. Sent on change and on every connect (no sound on connect).
  The click uses the existing `RobotClicked`; the answer is a sticky `Say`.
- **Brain:** a Gmail task on its own, separate from the socket handling; the mind decides what
  to tell bodies. A new numbered migration holds waiting mail (message id, sender, subject,
  arrival time). The last history ID goes in `meta`. Rows are deleted once told.
- **Body:** a new envelope face on the dot-matrix screen (envelope plus mouth, within the
  three-item rule) and an arrival sound that obeys the existing quiet rules.
- **Docs:** README gets the setup steps; both binaries are reinstalled with `./install.sh`.

## Failures
- Network or Google errors: log without mail details, back off, try again.
- History ID too old (404): take the current one and carry on. Mail in the gap is not announced.
- Sign-in revoked or expired: say once "Gmail sign-in expired. Run skipper-brain gmail connect."
  and stop checking until restarted.
- Enabled but never connected, or keyring unavailable: one log line; the rest of the brain works.

## Testing
- Gmail sits behind a trait with a fake; time comes from `Clock`. No test touches the network.
- Cover every row of the behaviour table that the brain or body decides.
- By hand at the end: connect, send myself a mail, see the envelope, click, check the words.

## Left to the builder
- The HTTPS client crate (small; check current docs).
- The exact envelope art, sound and command name.
- Environment variable names for server use.
