# Skipper — System Reactions Design

Date: 2026-12-07 · Status: approved in conversation (detection, thresholds, quip policy chosen by user)

## Intent
Skipper reacts to everyday OS happenings with face-screen expressions (and, for notable
ones, a sarcastic quip), so he feels alive and aware of the laptop he lives on.

## Decisions (user)
- Detection: poll sysfs every 2 s on a background thread. No new dependencies.
  Behind one interface so a D-Bus source (zbus) can replace it later.
- Battery: **Low at ≤20 %**, **Critical at ≤10 %**, only while not on power; both persist
  until plugged in.
- Quips: every event gets an expression; only notable events also get a bubble line.

## Sources (verified on this laptop)
| Signal | sysfs |
|---|---|
| Battery % / status | `power_supply/*` with `type=Battery` and no `scope=Device` (`BAT0`) |
| On power | any `power_supply/*` with `type` Mains/USB and `online=1` (`ADP1`, `ucsi-*`) |
| Wi-Fi radio | `rfkill/*` `type=wlan`, on = `soft=0 && hard=0` |
| Wi-Fi link | `net/*` with a `wireless/` dir and `operstate=up` |
| Bluetooth radio | `rfkill/*` `type=bluetooth` |
| BT devices | count of `bluetooth/hci*:*` entries |
| Airplane | every rfkill device blocked |

## Events → reactions
| Event | Expression | Quip | Kind |
|---|---|---|---|
| Charger connected | Charged (bolt eyes, grin) | yes | moment 4 s |
| Charger disconnected | Startled (round eyes, little jump) | yes | moment 3 s |
| Battery full (100 % on power) | Notice(battery full) | yes | moment 4 s |
| Battery low ≤20 % | Tired (droopy eyes, empty battery icon) | yes | mood, persists |
| Battery critical ≤10 % | Panic (tiny eyes, shaking, red battery) | yes | mood, persists |
| Wi-Fi connected | Happy (^ ^ eyes, Wi-Fi icon) | no | moment 3 s |
| Wi-Fi lost | Dizzy (X eyes, crossed Wi-Fi) | yes | moment 4 s |
| Wi-Fi radio on/off | Notice(Wi-Fi / Wi-Fi off) | no | moment 3 s |
| Bluetooth on/off | Notice(Bluetooth / off) | no | moment 3 s |
| BT device connected/disconnected | Notice(Bluetooth), side glance | no | moment 3 s |
| Airplane mode on | Notice(plane) | yes | moment 4 s |
| Airplane mode off | Happy | no | moment 3 s |

Airplane toggles suppress the per-radio events they cause; radio-off suppresses "Wi-Fi lost".
At startup no events fire, but a low/critical battery mood applies immediately.

Priority on the face: user-click Talking > timed reaction > battery mood > Smug.
A reaction quip replaces any open bubble.

## Approaches
1. sysfs polling (chosen) — zero deps, ≤2 s latency, no names.
2. D-Bus via zbus — instant, names; big dependency tree. Deferred.
3. udev/netlink — instant without D-Bus, but more code and still no names. Rejected for now.

## Structure
- `src/system.rs` — `Snapshot`, `read_snapshot(root)`, `diff(prev, next) -> Vec<SystemEvent>`,
  `battery_mood(snapshot)`, `spawn_watcher(proxy)`.
- `src/reactions.rs` — `SystemEvent -> Reaction { expression, duration, quip }`, quip lists.
- `src/render/paint.rs` (shared drawing helpers), `src/render/face.rs` (all expressions + icons).
- Animator gains `react(now, expr, dur)` and `set_mood(Option<Expression>)`.
- `skipper --demo` cycles through every reaction every 4 s for visual checking.

## Testing
Fixture sysfs trees in a temp dir for `read_snapshot`; pure `diff` tests for every event,
suppression and hysteresis; animator priority tests; a renderer test that every expression
draws something distinct; an ignored contact-sheet PNG test for eyeballing.

## Revision 2 (user feedback, same day)
- Face screen becomes a **mint dot-matrix display** (32×18 dots, faint unlit dots visible),
  classic-Mac pixel-art style, for every expression including Smug and Talking.
- **Max 3 items on screen.** Event faces = icon(s) in the eye zone + a mouth.
  Accent colours allowed for meaning: bolt yellow, low-battery amber, critical red.
- Events reduced to: charger connected/disconnected, battery low (20 %) and critical (10 %),
  Wi-Fi on/off, Bluetooth on/off. Dropped: Wi-Fi link, BT devices, airplane, battery full.
- **No lasting mood.** Low battery reacts only at the moment it crosses a threshold.
- Reactions animate frame by frame (bolts charge up, Wi-Fi arcs appear, plug pulls out,
  battery bar blinks).
