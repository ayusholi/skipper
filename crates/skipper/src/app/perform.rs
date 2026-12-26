//! Doing what the brain says: playing an activity script on the robot window.

use std::time::{Duration, Instant};

use skipper_protocol::{BodyEvent, Outcome, Place};
use winit::event_loop::ActiveEventLoop;

use crate::act::place::{Route, Stage, resolve, route};
use crate::act::player::{Player, Travel};
use crate::act::reflex::presence_edge;
use crate::act::script::{Effect, Gait, Speed, Way};
use crate::config::local_now;
use crate::render::animation::{Body, Expression, Facing};
use crate::render::arm::{ArmPose, Side};
use crate::render::gear::{HELD_MOST, Placed, Spot, Thing, mirror};
use crate::sound::Cue;
use crate::watch::apps::pretty_name;
use crate::watch::shell;
use crate::watch::system;
use crate::watch::zone::{self, NUDGE_STALE};
use crate::window::flight::{Flight, LEG, Phase};
use crate::window::geometry::{
    Rect, area_for, clamp_nudge, clamp_to_screen, figure_rect, outward_dx,
};

use super::{App, robot_area, seed, weight, yard};

/// Frame length while performing (about 30 fps).
const STEP: Duration = Duration::from_millis(33);
/// How many more spots to try for one with room for his things.
const ROOM_TRIES: u32 = 12;
/// The user counts as at work if there was input this recently.
const ACTIVE: Duration = Duration::from_secs(120);
/// The pointer isn't followed once the user has been away this long.
pub(super) const POLL_IDLE: Duration = Duration::from_secs(30);
/// Pointer reading gaps: 10 Hz, and 30 Hz with the pointer near him.
const POLL_SLOW: Duration = Duration::from_millis(100);
const POLL_FAST: Duration = Duration::from_millis(33);
/// "Near him": this far from his window, logical px.
const NEAR: f32 = 200.0;
/// How often the zone is looked at while an activity runs.
const ZONE_CHECK: Duration = Duration::from_secs(1);
/// Speed of a drive out of the zone is moot (he flies), but begin_travel wants one.
const EVADE_SPEED: f32 = 300.0;
/// The dev hook runs its activity this long after he's up.
const HOOK_DELAY: Duration = Duration::from_secs(3);

/// An activity under way.
pub(super) struct Running {
    id: String,
    player: Player,
    from_brain: bool,
    /// The spot `Go` steps head for, chosen once at the start.
    target: Option<(i32, i32)>,
    travel: Option<Moving>,
    /// The current travel is a `Go` (as against a `Nudge`).
    to_place: bool,
    /// The travel just finished: the player hears of it on the next frame.
    arrived: bool,
    gait: Gait,
    /// Sign of the travel along x.
    dir: i32,
    facing: Facing,
    /// He has turned his back to where he was going, and stays side on.
    turned: bool,
    /// The body pose for the frame.
    pub(super) body: Body,
    /// Flying out of the work zone: the script's own moves wait.
    evading: bool,
    /// The zone covers him and no edge is free: moves complete in place, no more zone trips.
    stuck: bool,
    /// He goes, work zone or not: the user just did what this answers.
    crosses: bool,
    /// Said when the first face or arm step fires, or when the script says so.
    line: Option<String>,
    says: bool,
    /// He holds something out to be clicked.
    invites: bool,
    /// Which way is ahead: where there's room for his things.
    ahead: Facing,
    /// The script is for the hand ahead, and ahead is left: all of it goes the other way round.
    mirrored: bool,
    arms: [Option<ArmPose>; 2],
    gear: Vec<Placed>,
    /// What his sign and his battery show.
    notice: u16,
    battery: u16,
}

/// How the window is being moved.
pub(super) enum Moving {
    /// Straight at `px_per_s` (physical).
    Drive {
        from: (i32, i32),
        to: (i32, i32),
        started: Instant,
        px_per_s: f32,
    },
    /// The legs of a flight, in order, never none: one straight, more when it goes round the
    /// work zone. Leg `i` starts when leg `i - 1` ends.
    Fly(Vec<Flight>),
}

impl Running {
    /// Whether the travel under way is a flight.
    pub(super) fn flies(&self) -> bool {
        matches!(self.travel, Some(Moving::Fly(..)))
    }

    /// He was clicked. True if that is what he was waiting for.
    pub(super) fn click(&mut self) -> bool {
        self.player.click()
    }

    pub(super) fn invites(&self) -> bool {
        self.invites
    }

    /// His arms where the script keeps them out, and what he holds.
    pub(super) fn hands(&self) -> ([Option<ArmPose>; 2], [Option<Placed>; HELD_MOST]) {
        let mut held = self.gear.iter().filter(|p| p.at != Spot::Yard).copied();
        (self.arms, std::array::from_fn(|_| held.next()))
    }

    pub(super) fn beside(&self) -> impl Iterator<Item = Placed> {
        yard::beside(&self.gear)
    }

    pub(super) fn ahead(&self) -> Facing {
        self.ahead
    }

    /// Take up where his arms and things are now, the way round he does it, with what's true
    /// on whatever shows something.
    fn take(&mut self, arms: [Option<ArmPose>; 2], gear: Vec<Placed>) {
        let time = local_now();
        let time = u16::from(time.hour) * 60 + u16::from(time.minute);
        self.arms = arms;
        self.gear = gear;
        for p in &mut self.gear {
            p.mark = match p.thing {
                Thing::Clock => time,
                Thing::Battery => self.battery,
                Thing::Sign if p.mark == 0 => self.notice,
                _ => p.mark,
            };
        }
        if self.mirrored {
            mirror(&mut self.arms, &mut self.gear);
        }
    }
}

/// A dev hook: `SKIPPER_PERFORM=<id>[:<place>]`.
pub(super) struct Hook {
    id: String,
    place: Place,
    due: Option<Instant>,
}

impl Hook {
    pub(super) fn from_env() -> Option<Hook> {
        let text = std::env::var("SKIPPER_PERFORM").ok()?;
        let (id, place) = match text.split_once(':') {
            Some((id, place)) => (
                id,
                place_named(place).or_else(|| {
                    log!("SKIPPER_PERFORM: unknown place {place}, using here");
                    None
                }),
            ),
            None => (text.as_str(), None),
        };
        Some(Hook {
            id: id.to_string(),
            place: place.unwrap_or(Place::Here),
            due: None,
        })
    }
}

fn place_named(name: &str) -> Option<Place> {
    serde_json::from_value(serde_json::Value::String(name.into())).ok()
}

/// What to do about the work zone.
#[derive(Debug, PartialEq, Eq)]
enum ZoneResponse {
    Nothing,
    Fly((i32, i32)),
    /// Covered with no free edge.
    Stay,
}

/// What the work zone is on him for, and the way out.
struct ZoneExit {
    zone: Option<Rect>,
    window: Rect,
    trips: bool,
    edge: Option<(i32, i32)>,
}

/// What the work zone is made from: the active window's frame, and whether the user is at work.
type ZoneInputs = (Option<Rect>, bool);

/// What the idle back-out does this frame.
#[derive(Debug, PartialEq, Eq)]
enum IdleStep {
    /// Busy, or this zone was already dealt with: look again later.
    Wait,
    /// The zone is new but doesn't cover him.
    Settled,
    /// Back out to here.
    Out((i32, i32)),
    /// Covered with no free edge.
    NoEdge,
}

/// Whether the idle back-out must wait: something of his own runs, or the user has the
/// menu, the input box, a question or sticky bubble, or a pending ring up. The same gates
/// every other move respects.
fn idle_busy(own: bool, menu_or_input: bool, bubble: bool, ring_pending: bool) -> bool {
    own || menu_or_input || bubble || ring_pending
}

/// The idle back-out: decided once per zone, and only while nothing of his own runs (an
/// activity has `keep_out_of_zone`). `seen`: the zone last dealt with.
fn idle_step(
    busy: bool,
    inputs: ZoneInputs,
    seen: Option<ZoneInputs>,
    covered: bool,
    edge: Option<(i32, i32)>,
) -> IdleStep {
    if busy || seen == Some(inputs) {
        return IdleStep::Wait;
    }
    match zone_response(covered, edge) {
        ZoneResponse::Nothing => IdleStep::Settled,
        ZoneResponse::Fly(to) => IdleStep::Out(to),
        ZoneResponse::Stay => IdleStep::NoEdge,
    }
}

fn zone_response(trips: bool, edge: Option<(i32, i32)>) -> ZoneResponse {
    match (trips, edge) {
        (false, _) => ZoneResponse::Nothing,
        (true, Some(to)) => ZoneResponse::Fly(to),
        (true, None) => ZoneResponse::Stay,
    }
}

/// The fallback shuffle runs whenever there's no brain on the line (offline or not linked at all).
fn fallback_may_run(online: bool, running: bool) -> bool {
    !online && !running
}

/// Why a script can't start: it travels to its place and there's no spot.
fn nowhere_to_go(travels: bool, target: Option<(i32, i32)>) -> Option<&'static str> {
    (travels && target.is_none()).then_some("no spot for its place")
}

/// Why an activity can't start right now, if it can't.
#[allow(clippy::too_many_arguments)]
fn perform_skipped(
    hidden: bool,
    silenced_and_not_quiet_ok: bool,
    busy_flying: bool,
    running_to_the_pointer: bool,
    dragging: bool,
    menu_or_input: bool,
    showing_question_or_sticky: bool,
    sticky_waiting: bool,
    waking_or_sleeping: bool,
    already_running: bool,
) -> Option<&'static str> {
    [
        (hidden, "he's hidden"),
        (silenced_and_not_quiet_ok, "he's quiet"),
        (busy_flying, "he's out on a trip"),
        (running_to_the_pointer, "he's running"),
        (dragging, "he's being dragged"),
        (menu_or_input, "the menu or input box is open"),
        (showing_question_or_sticky, "something is on show"),
        (sticky_waiting, "a reminder is waiting"),
        (waking_or_sleeping, "he's switching on or off"),
        (already_running, "he's already at it"),
    ]
    .into_iter()
    .find_map(|(yes, why)| yes.then_some(why))
}

/// Where a straight drive from `from` to `to` has got to after `now - started`, and whether it
/// has arrived. Physical px.
pub(super) fn drive_at(
    from: (i32, i32),
    to: (i32, i32),
    started: Instant,
    now: Instant,
    px_per_s: f32,
) -> ((i32, i32), bool) {
    let (dx, dy) = ((to.0 - from.0) as f32, (to.1 - from.1) as f32);
    let dist = dx.hypot(dy);
    let walked = now.saturating_duration_since(started).as_secs_f32() * px_per_s;
    if dist <= 0.0 || walked >= dist {
        return (to, true);
    }
    let t = walked / dist;
    (
        (
            from.0 + (dx * t).round() as i32,
            from.1 + (dy * t).round() as i32,
        ),
        false,
    )
}

/// The travel a route means from `at`, started `now`; None for staying put. A drive goes at
/// `px_per_s` (physical).
pub(super) fn moving_for(
    route: Route,
    at: (i32, i32),
    now: Instant,
    px_per_s: f32,
) -> Option<Moving> {
    match route {
        Route::Stay => None,
        Route::Drive { to } => Some(Moving::Drive {
            from: at,
            to,
            started: now,
            px_per_s,
        }),
        Route::Fly { to, via } => {
            let mut from = at;
            let legs = via
                .into_iter()
                .chain([to])
                .zip(0u32..)
                .map(|(next, i)| {
                    let leg = Flight::staying(now + LEG * i, from, next, Duration::ZERO);
                    from = next;
                    leg
                })
                .collect();
            Some(Moving::Fly(legs))
        }
    }
}

/// Where a travel has got to at `now` (physical px), how far the lean is, and whether it is over.
pub(super) fn travel_at(moving: &Moving, now: Instant) -> ((i32, i32), f32, bool) {
    match moving {
        Moving::Drive {
            from,
            to,
            started,
            px_per_s,
        } => {
            let (at, done) = drive_at(*from, *to, *started, now, *px_per_s);
            (at, 0.0, done)
        }
        Moving::Fly(legs) => {
            // No stay: past a leg's outward run that leg is over.
            for leg in legs {
                let frame = leg.frame(now);
                if frame.phase == Phase::Out {
                    return (frame.at, frame.tilt, false);
                }
            }
            (legs.last().map_or((0, 0), |l| l.target), 0.0, true)
        }
    }
}

/// Which way he faces while travelling by `gait` towards `dir` (sign of the x travel).
fn facing_for(gait: Gait, dir: i32, now: Facing) -> Facing {
    let towards = match dir.signum() {
        1 => Facing::Right,
        -1 => Facing::Left,
        _ => return now,
    };
    match gait {
        Gait::Forward => towards,
        Gait::Side => now,
        Gait::Backward if towards == Facing::Right => Facing::Left,
        Gait::Backward => Facing::Right,
    }
}

/// Asked for, he may go over the window being worked in: to his corner, or because someone
/// wants to see it. Beside the work is the one place that needs to know where the work is.
fn crosses_work(place: Place) -> bool {
    place != Place::NearWork
}

/// The other way round.
fn flipped(f: Facing) -> Facing {
    match f {
        Facing::Left => Facing::Right,
        Facing::Right => Facing::Left,
    }
}

/// Facing for a run that starts at an edge spot: towards the nearer side of its
/// monitor, so a `turn` puts his back to the wall even if he never has to drive.
fn edge_facing(target_x: i32, size_w: i32, area: Rect) -> Facing {
    if target_x + size_w / 2 < area.x + area.w / 2 {
        Facing::Left
    } else {
        Facing::Right
    }
}

/// Where a stopped activity leaves the window: back wholly on screen.
fn rest_position(at: (i32, i32), size: (i32, i32), monitors: &[Rect]) -> (i32, i32) {
    clamp_to_screen(at, size, monitors)
}

impl Running {
    /// Side on while he drives forward or backward, else a little that way.
    pub(super) fn stands(&self) -> weight::Facing {
        let way = if self.facing == Facing::Left {
            -1.0
        } else {
            1.0
        };
        let drives = self.travel.is_some() && self.gait != Gait::Side;
        match drives || self.turned {
            true => weight::Facing::Side(way),
            false => weight::Facing::Rest(way),
        }
    }
}

impl App {
    /// The frame of the active window, widened, while the user is at work: he stays out of it.
    pub(super) fn work_zone(&self) -> Option<Rect> {
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return None;
        };
        zone::work_zone(
            self.active_rect,
            robot_area(x11, robot),
            self.last_idle < ACTIVE,
        )
    }

    /// The user just did something: the idle clock starts again.
    pub(super) fn note_input(&mut self) {
        self.last_idle = Duration::ZERO;
        self.pointer.set_input_idle(Duration::ZERO);
    }

    /// Read the active window's frame again. His own windows don't count: the last
    /// other one stands.
    pub(super) fn refresh_active(&mut self) {
        let Some(x11) = &self.x11 else {
            return;
        };
        if let Some(desktop) = shell::current() {
            let front = desktop.front();
            if front.is_some_and(shell::Win::is_skipper) {
                return;
            }
            self.active_rect =
                front.and_then(|w| x11.width().and_then(|width| desktop.frame(w, width)));
            self.front_app = front.map(|w| {
                if w.name.is_empty() {
                    pretty_name(&w.class)
                } else {
                    w.name.clone()
                }
            });
            return;
        }
        let Some(win) = x11.active_window() else {
            self.active_rect = None;
            return;
        };
        let mine = self.robot.as_ref().map(|r| r.overlay.xid());
        let input = self.input.as_ref().map(|i| i.overlay.xid());
        if Some(win) == mine || Some(win) == input {
            return;
        }
        self.active_rect = x11.frame_rect(win);
    }

    /// Read the pointer on its own schedule: 10 Hz while he's shown and the user is about,
    /// 30 Hz with the pointer near him. Returns when to read next.
    pub(super) fn poll_pointer(&mut self, now: Instant) -> Option<Instant> {
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return None;
        };
        if self.hidden || self.last_idle > POLL_IDLE {
            self.next_poll = None;
            return None;
        }
        let due = *self.next_poll.get_or_insert(now);
        if now < due {
            return Some(due);
        }
        let reading = x11.pointer();
        let near = reading.is_some_and(|(p, _)| {
            let r = robot.rect();
            let (dx, dy) = (
                (r.x - p.0).max(p.0 - (r.x + r.w)).max(0) as f32,
                (r.y - p.1).max(p.1 - (r.y + r.h)).max(0) as f32,
            );
            dx.hypot(dy) < NEAR * self.scale()
        });
        if self.pointer.saw(now, reading) {
            self.note_input();
            // The pointer moving after a long absence is the user back, if no idle
            // reading has said so yet.
            if self
                .presence_idle
                .is_some_and(|i| presence_edge(i, Duration::ZERO) == Some(true))
            {
                self.pending_presence = Some(true);
                self.presence_idle = Some(Duration::ZERO);
            }
        }
        self.sense_due = true;
        let next = now + if near { POLL_FAST } else { POLL_SLOW };
        self.next_poll = Some(next);
        Some(next)
    }

    /// Whether the work zone covers him and, if it does, the edge he could go to instead.
    fn zone_exit(&self) -> Option<ZoneExit> {
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return None;
        };
        let zone = self.work_zone();
        let window = robot.overlay.rect();
        let trips = zone::must_leave(figure_rect(window, self.scale()), zone);
        let edge = if trips {
            let areas = x11.work_areas();
            let stage = Stage {
                areas: &areas,
                zone,
                pointer: None,
                home: robot.at,
                at: robot.at,
                size: (window.w, window.h),
            };
            let rng = &mut fastrand::Rng::with_seed(seed() ^ 0x51ed_270b_a5c3_9f17);
            resolve(Place::Edge, &stage, rng)
        } else {
            None
        };
        Some(ZoneExit {
            zone,
            window,
            trips,
            edge,
        })
    }

    /// What the work zone is made from, cheap to read: the active window's frame, and
    /// whether the user is at work.
    fn zone_inputs(&self) -> ZoneInputs {
        (self.active_rect, self.last_idle < ACTIVE)
    }

    /// When nothing of his own is running and the work window lands on him, back out to a
    /// free edge. Once per change of zone, and looked at again each frame so a zone that
    /// came while he was busy is dealt with when he is free. With no edge free he goes to his
    /// own spot, where the user is used to him.
    pub(super) fn keep_clear_when_idle(&mut self, now: Instant) {
        let busy = self.running.is_some()
            || self.reflex_move.is_some()
            || self.flying()
            || self.drag.is_some()
            || self.hidden
            || self.waking(now)
            || self.sleeping();
        let busy = idle_busy(
            busy,
            self.menu.is_some() || self.input.is_some(),
            self.showing_question() || self.showing_sticky(),
            self.ring_after_move.is_some(),
        );
        let inputs = self.zone_inputs();
        // The cheap gate: no X round trip unless there is something to decide.
        if idle_step(busy, inputs, self.idle_seen, false, None) == IdleStep::Wait {
            return;
        }
        let Some(exit) = self.zone_exit() else {
            return;
        };
        self.idle_seen = Some(inputs);
        match idle_step(busy, inputs, None, exit.trips, exit.edge) {
            IdleStep::Out(to) => {
                log!("the work window is on him: he backs out");
                self.run_to(
                    now,
                    Some(to),
                    Speed::Run,
                    (Expression::Idle, Duration::ZERO),
                    false,
                );
            }
            IdleStep::NoEdge => {
                log!("the work zone covers him and no edge is free: to his own spot");
                let home = self.home();
                let then = (Expression::Idle, Duration::ZERO);
                self.run_to(now, home, Speed::Run, then, false);
            }
            IdleStep::Wait | IdleStep::Settled => {}
        }
    }

    /// If the work zone now covers him, fly to an edge it leaves free and carry on. With no
    /// edge free he stays put and the rest of the activity runs without travel.
    fn keep_out_of_zone(&mut self, run: &mut Running, now: Instant) {
        if run.evading || run.stuck || run.crosses {
            return;
        }
        let Some(ZoneExit {
            zone,
            window,
            trips,
            edge,
        }) = self.zone_exit()
        else {
            return;
        };
        let scale = self.scale();
        let ZoneResponse::Fly(to) = zone_response(trips, edge) else {
            if trips {
                log!("the work zone covers him and no edge is free: staying put");
                run.stuck = true;
                run.travel = None;
                run.arrived = true;
            }
            return;
        };
        log!("{} left the work zone", run.id);
        // A later `Go` must not head back in.
        let hits = |p: (i32, i32)| {
            zone.is_some_and(|z| z.intersects(&Rect::new(p.0, p.1, window.w, window.h)))
        };
        if run.target.is_none_or(hits) {
            run.target = Some(to);
        }
        self.begin_travel(run, now, to, EVADE_SPEED * scale, run.gait, true);
        run.evading = run.travel.is_some();
    }

    /// Run activity `id` at `place`. `from_brain`: the brain asked, so it is told how it ended.
    pub(super) fn start_activity(
        &mut self,
        id: String,
        place: Place,
        line: Option<String>,
        from_brain: bool,
        asked: bool,
    ) {
        let now = Instant::now();
        self.refresh_active();
        let skip = |app: &App, why: &str| {
            log!("not performing {id}: {why}");
            if from_brain && app.brain.online() {
                app.brain.send(BodyEvent::ActivityEnded {
                    activity: id.clone(),
                    outcome: Outcome::Skipped,
                });
            }
        };
        let Some(script) = self.catalogue.get(&id) else {
            return skip(self, "unknown activity");
        };
        let quiet_ok = script.quiet_ok;
        let travels = script.goes_to_place();
        let (has_yard, handed, says) = (script.has_yard(), script.handed(), script.says());
        let invites = script.invites();
        let battery = match script.uses(Thing::Battery) {
            true => system::read_snapshot(std::path::Path::new("/sys/class")).battery,
            false => Some(0),
        };
        let Some(battery) = battery else {
            return skip(self, "no battery here");
        };
        if let Some(why) = perform_skipped(
            self.hidden,
            self.silenced() && !quiet_ok && !asked,
            self.flying(),
            self.reflex_move.is_some(),
            self.drag.is_some(),
            self.menu.is_some() || self.input.is_some(),
            self.showing_question() || self.showing_sticky(),
            self.brain.waiting_to_ring(),
            self.waking(now) || self.sleeping(),
            self.running.is_some(),
        ) {
            return skip(self, why);
        }
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return skip(self, "the robot isn't up");
        };
        let size = robot.overlay.window.inner_size();
        let size = (size.width as i32, size.height as i32);
        // The idle readings are 15 s apart: look again now.
        self.pointer.saw(now, x11.pointer());
        let areas = x11.work_areas();
        let home = self.home().unwrap_or(robot.at);
        let stage = Stage {
            areas: &areas,
            zone: self.work_zone(),
            pointer: self.pointer.fresh(now, NUDGE_STALE),
            home,
            at: robot.at,
            size,
        };
        let crosses = asked && (crosses_work(place) || has_yard);
        let stage = Stage {
            zone: stage.zone.filter(|_| !crosses),
            ..stage
        };
        let mut rng = fastrand::Rng::with_seed(seed() ^ 0x9e37_79b9_7f4a_7c15);
        let mut pick = || match crosses && place == Place::Home {
            true => Some(home),
            false => resolve(place, &stage, &mut rng),
        };
        let mut target = pick();
        if let Some(why) = nowhere_to_go(travels, target) {
            return skip(self, &format!("{why} ({place:?})"));
        }
        let scale = robot.overlay.window.scale_factor() as f32;
        let monitors = x11.monitors();
        let taken: Vec<Rect> = stage.zone.into_iter().chain(self.corner.rect()).collect();
        let way = |target: Option<(i32, i32)>| {
            let spot = target.filter(|_| travels).unwrap_or(robot.at);
            let area = area_for(&areas, &monitors, stage.rect_at(spot));
            match has_yard {
                true => yard::room_ahead(spot, area, &taken, scale),
                false if spot.0 + size.0 / 2 < area.x + area.w / 2 => Some(Facing::Right),
                false => Some(Facing::Left),
            }
        };
        // Another spot may have the room this one hasn't.
        let mut ahead = way(target);
        for _ in 0..ROOM_TRIES {
            if ahead.is_none() {
                target = pick();
                ahead = way(target);
            }
        }
        let Some(ahead) = ahead else {
            return skip(self, "no room for his things");
        };
        // The words that come with a sign are the next reminder.
        let notice = match (&line, self.mail) {
            (Some(_), _) => 2,
            (None, true) => 1,
            (None, false) => 0,
        };
        let player = Player::new(script, now, seed());
        log!("performing {id} ({place:?})");
        self.running = Some(Running {
            id,
            player,
            from_brain,
            target,
            travel: None,
            to_place: false,
            arrived: false,
            gait: Default::default(),
            dir: 0,
            facing: match (place, target) {
                (Place::Edge, Some(t)) => areas
                    .iter()
                    .find(|a| a.contains_point((t.0 + size.0 / 2, t.1 + size.1 / 2)))
                    .or(areas.first())
                    .map_or(Facing::Right, |a| edge_facing(t.0, size.0, *a)),
                _ if handed => ahead,
                _ if robot.inward < 0.0 => Facing::Left,
                _ => Facing::Right,
            },
            turned: false,
            body: Body::NEUTRAL,
            evading: false,
            stuck: false,
            crosses,
            line,
            says,
            invites,
            ahead,
            mirrored: handed && ahead == Facing::Left,
            arms: [None; 2],
            gear: Vec::new(),
            notice,
            battery: battery.into(),
        });
        if let Some(robot) = self.robot.as_mut() {
            robot.next_frame = now;
        }
    }

    /// End the activity, if one is running, and tell the brain how it went.
    pub(super) fn stop_activity(&mut self, outcome: Outcome) {
        let Some(run) = self.running.take() else {
            return;
        };
        log!("{} ended: {outcome:?}", run.id);
        self.corner.let_go(Instant::now());
        if run.crosses {
            // Back out of the work he crossed, if he's still in it.
            self.idle_seen = None;
        }
        let flying = matches!(run.travel, Some(Moving::Fly(..)));
        // A fresh gap before the fallback picks anything again.
        self.fallback.reset(Instant::now());
        // An interrupted edge peek must not leave him partly off-screen.
        if let (Some(x11), Some(robot)) = (&self.x11, self.robot.as_mut()) {
            let size = robot.overlay.window.inner_size();
            let size = (size.width as i32, size.height as i32);
            let at = rest_position(robot.at, size, &x11.monitors());
            if at != robot.at {
                robot.at = at;
                robot.overlay.move_to(at.0, at.1);
            }
        }
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.set_activity_face(None);
            robot.tilt = 0.0;
            robot.next_frame = Instant::now();
        }
        // Cut short in the air: he comes down rather than hover, maybe over the work.
        if flying {
            self.land(Instant::now());
        }
        if run.from_brain && self.brain.online() {
            self.brain.send(BodyEvent::ActivityEnded {
                activity: run.id,
                outcome,
            });
        }
    }

    /// Play one frame of the activity. Returns when it next needs attention.
    pub(super) fn advance_activity(
        &mut self,
        event_loop: &ActiveEventLoop,
        now: Instant,
    ) -> Option<Instant> {
        let mut run = self.running.take()?;
        if now >= self.next_zone_check {
            self.next_zone_check = now + ZONE_CHECK;
            self.refresh_active();
            self.keep_out_of_zone(&mut run, now);
        }
        let beat = run.player.step(now, std::mem::take(&mut run.arrived));
        run.take(beat.arms, beat.gear);

        if let Some(robot) = self.robot.as_mut() {
            robot.animator.set_activity_face(beat.face);
            for &(side, m) in &beat.gestures {
                let side = match (run.mirrored, side) {
                    (false, side) => side,
                    (true, Side::Left) => Side::Right,
                    (true, Side::Right) => Side::Left,
                };
                robot.animator.gesture(now, m, side);
            }
            for &effect in &beat.effects {
                match effect {
                    Effect::Spark => robot.animator.spark(now),
                    Effect::Bolt => robot.animator.drop_bolt(now),
                    Effect::PickUp => self.corner.hold(true),
                    Effect::HoldCorner => self.corner.hold(false),
                    Effect::PutDown => self.corner.let_go(now),
                }
            }
        }
        for &sound in &beat.sounds {
            self.beep(Cue::Own(sound));
        }
        let reaches = run.arms.iter().any(Option::is_some);
        let shows = beat.face.is_some() || !beat.gestures.is_empty() || reaches;
        if (beat.say || shows && !run.says)
            && let Some(line) = run.line.take()
        {
            self.say(event_loop, &line, true);
        }

        let mut skipped = false;
        match beat.travel {
            // Nowhere to go: the move is over before it starts.
            Some(Travel::ToPlace { .. } | Travel::By { .. }) if run.stuck => run.arrived = true,
            Some(Travel::ToPlace { to, speed, gait })
                if !(run.travel.is_some() && run.to_place) =>
            {
                let spot = match to {
                    // One stop of several that can't be had is left out.
                    Some(place) => self.spot_for(place, run.crosses).or(Some(self.at())),
                    None => run.target,
                };
                run.target = spot;
                match spot {
                    Some(target) => self.begin_travel(
                        &mut run,
                        now,
                        target,
                        speed.px_per_sec() * self.scale(),
                        gait,
                        true,
                    ),
                    None => skipped = true,
                }
            }
            Some(Travel::By {
                dx,
                dy,
                ms,
                gait,
                offscreen,
            }) if !run.evading => {
                let scale = self.scale();
                if let (Some(x11), Some(robot)) = (&self.x11, &self.robot) {
                    let size = robot.overlay.window.inner_size();
                    let size = (size.width as i32, size.height as i32);
                    let area = [robot_area(x11, robot)];
                    let dx = if offscreen {
                        outward_dx(dx, robot.at, size, &area)
                    } else if run.mirrored {
                        -dx
                    } else {
                        dx
                    };
                    let want = (
                        robot.at.0 + (dx * scale).round() as i32,
                        robot.at.1 + (dy * scale).round() as i32,
                    );
                    let to = clamp_nudge(want, size, &area, offscreen);
                    let dist = ((to.0 - robot.at.0) as f32).hypot((to.1 - robot.at.1) as f32);
                    let px_per_s = dist / (ms.max(1) as f32 / 1000.0);
                    self.begin_travel(&mut run, now, to, px_per_s, gait, false);
                }
            }
            None if run.to_place && run.travel.is_some() && !run.evading => {
                // The player gave up on the `Go`: stop where he is.
                run.travel = None;
                run.to_place = false;
                self.set_tilt(0.0);
            }
            _ => {}
        }
        if skipped {
            self.running = Some(run);
            self.stop_activity(Outcome::Skipped);
            return None;
        }

        match beat.turn {
            Some(Way::Round) => {
                run.facing = flipped(run.facing);
                run.turned = true;
            }
            Some(Way::Ahead) => {
                run.facing = run.ahead;
                run.turned = false;
            }
            None => {}
        }
        self.advance_moving(&mut run, now);
        run.facing = if run.travel.is_some() {
            facing_for(run.gait, run.dir, run.facing)
        } else {
            run.facing
        };
        run.body = Body {
            facing: run.facing,
            ..beat.body.unwrap_or(Body::NEUTRAL)
        };

        let done = run.player.done();
        self.running = Some(run);
        if done {
            self.stop_activity(Outcome::Done);
            return None;
        }
        Some(now + STEP)
    }

    pub(super) fn scale(&self) -> f32 {
        self.robot
            .as_ref()
            .map_or(1.0, |r| r.overlay.window.scale_factor() as f32)
    }

    pub(super) fn set_tilt(&mut self, tilt: f32) {
        if let Some(robot) = self.robot.as_mut() {
            robot.tilt = tilt;
        }
    }

    /// Start moving to `to`: drive if the route says so, else fly.
    fn begin_travel(
        &mut self,
        run: &mut Running,
        now: Instant,
        to: (i32, i32),
        px_per_s: f32,
        gait: Gait,
        to_place: bool,
    ) {
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            run.arrived = true;
            return;
        };
        let at = robot.at;
        let route = if to_place {
            let size = robot.overlay.window.inner_size();
            let areas = x11.work_areas();
            let stage = Stage {
                areas: &areas,
                zone: self.work_zone().filter(|_| !run.crosses),
                pointer: None,
                home: at,
                at,
                size: (size.width as i32, size.height as i32),
            };
            route(at, to, &stage)
        } else if to == at {
            Route::Stay
        } else {
            Route::Drive { to }
        };
        run.gait = gait;
        run.to_place = to_place;
        run.dir = (to.0 - at.0).signum();
        run.travel = moving_for(route, at, now, px_per_s);
        if run.travel.is_none() {
            run.arrived = true;
        }
        if matches!(run.travel, Some(Moving::Fly(..))) {
            self.beep(Cue::Flying);
        }
    }

    fn at(&self) -> (i32, i32) {
        self.robot.as_ref().map_or((0, 0), |r| r.at)
    }

    /// Where `place` is now, for a script that goes to more than one.
    fn spot_for(&self, place: Place, crosses: bool) -> Option<(i32, i32)> {
        let (x11, robot) = (self.x11.as_ref()?, self.robot.as_ref()?);
        let window = robot.rect();
        let stage = Stage {
            areas: &x11.work_areas(),
            zone: self.work_zone().filter(|_| !crosses),
            pointer: self.pointer.fresh(Instant::now(), NUDGE_STALE),
            home: self.home()?,
            at: robot.at,
            size: (window.w, window.h),
        };
        resolve(place, &stage, &mut fastrand::Rng::with_seed(seed()))
    }

    /// Move the window along the current travel.
    fn advance_moving(&mut self, run: &mut Running, now: Instant) {
        let Some(moving) = &run.travel else {
            return;
        };
        let (at, tilt, done) = travel_at(moving, now);
        if let Some(robot) = self.robot.as_mut()
            && at != robot.at
        {
            robot.at = at;
            robot.overlay.move_to(at.0, at.1);
        }
        self.set_tilt(tilt);
        if done {
            run.travel = None;
            run.evading = false;
            run.arrived = true;
        }
    }

    /// While the brain is offline, give him something small to do now and then. Returns when
    /// the next one is due, only while that's worth waking for.
    pub(super) fn check_fallback(&mut self, now: Instant) -> Option<Instant> {
        if !fallback_may_run(self.brain.online(), self.running.is_some()) {
            return None;
        }
        if self.focusing() {
            return None;
        }
        let silenced = self.silenced();
        let catalogue = &self.catalogue;
        let quiet_ok = |id: &str| catalogue.get(id).is_some_and(|s| s.quiet_ok);
        if let Some((id, place)) = self.fallback.due(now, silenced, &quiet_ok) {
            self.start_activity(id.to_string(), place, None, false, false);
        }
        Some(self.fallback.next())
    }

    /// The dev hook: run its activity a few seconds after he's up.
    pub(super) fn check_hook(&mut self, now: Instant) -> Option<Instant> {
        let up = !self.waking(now) && !self.sleeping();
        let hook = self.hook.as_mut()?;
        if !up {
            return None;
        }
        let due = *hook.due.get_or_insert(now + HOOK_DELAY);
        if now < due {
            return Some(due);
        }
        let hook = self.hook.take()?;
        self.start_activity(hook.id, hook.place, None, false, false);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_free_edge_means_stay() {
        assert_eq!(zone_response(false, Some((1, 1))), ZoneResponse::Nothing);
        assert_eq!(zone_response(true, Some((1, 1))), ZoneResponse::Fly((1, 1)));
        assert_eq!(zone_response(true, None), ZoneResponse::Stay);
    }

    #[test]
    fn asked_for_he_crosses_the_work_but_beside_it_he_must_know_where_it_is() {
        for place in [Place::Home, Place::Edge, Place::Bottom, Place::Anywhere] {
            assert!(crosses_work(place), "{place:?}");
        }
        assert!(!crosses_work(Place::NearWork));
    }

    #[test]
    fn idle_robot_under_zone_backs_out() {
        let areas = [Rect::new(0, 0, 1920, 1080)];
        let zone = Rect::new(1000, 500, 900, 580);
        let stage = Stage {
            areas: &areas,
            zone: Some(zone),
            pointer: None,
            home: (1760, 940),
            at: (1760, 940),
            size: (160, 140),
        };
        let covered = zone::must_leave(Rect::new(1760, 940, 160, 140), Some(zone));
        assert!(covered);
        let edge = resolve(Place::Edge, &stage, &mut fastrand::Rng::with_seed(3));
        let IdleStep::Out(to) = idle_step(false, INPUTS, None, covered, edge) else {
            panic!("he backs out");
        };
        assert!(!zone.intersects(&Rect::new(to.0, to.1, 160, 140)));
        // No free edge: stay.
        assert_eq!(
            idle_step(false, INPUTS, None, covered, None),
            IdleStep::NoEdge
        );
        // A zone that misses him settles.
        assert_eq!(
            idle_step(false, INPUTS, None, false, edge),
            IdleStep::Settled
        );
    }

    const INPUTS: ZoneInputs = (
        Some(Rect {
            x: 0,
            y: 0,
            w: 1,
            h: 1,
        }),
        true,
    );

    #[test]
    fn menu_or_input_waits() {
        assert!(!idle_busy(false, false, false, false));
        for i in 0..4 {
            let f = |n| i == n;
            assert!(idle_busy(f(0), f(1), f(2), f(3)), "{i}");
        }
    }

    #[test]
    fn busy_waits() {
        assert_eq!(
            idle_step(true, INPUTS, None, true, Some((0, 0))),
            IdleStep::Wait
        );
    }

    #[test]
    fn backs_out_after_busy_ends() {
        let edge = Some((5, 6));
        // The zone came while he was busy: nothing recorded, so once free he goes.
        assert_eq!(idle_step(true, INPUTS, None, true, edge), IdleStep::Wait);
        assert_eq!(
            idle_step(false, INPUTS, None, true, edge),
            IdleStep::Out((5, 6))
        );
    }

    #[test]
    fn no_repeat_for_same_zone() {
        assert_eq!(
            idle_step(false, INPUTS, Some(INPUTS), true, Some((5, 6))),
            IdleStep::Wait
        );
        let moved = (Some(Rect::new(1, 1, 1, 1)), true);
        assert_eq!(
            idle_step(false, moved, Some(INPUTS), true, Some((5, 6))),
            IdleStep::Out((5, 6))
        );
    }

    #[test]
    fn a_flight_round_the_zone_flies_every_leg() {
        let t0 = Instant::now();
        let route = Route::Fly {
            to: (1000, 100),
            via: vec![(0, 0), (500, 0)],
        };
        let m = moving_for(route, (0, 900), t0, 100.0).unwrap();
        assert!(matches!(&m, Moving::Fly(legs) if legs.len() == 3));
        for leg in 0..3 {
            let (_, _, done) = travel_at(&m, t0 + LEG * leg + LEG / 2);
            assert!(!done, "leg {leg}");
        }
        let (at, _, done) = travel_at(&m, t0 + LEG * 3 + Duration::from_millis(10));
        assert!(done);
        assert_eq!(at, (1000, 100));
    }

    #[test]
    fn fallback_runs_with_no_brain_and_nothing_running() {
        assert!(fallback_may_run(false, false), "offline or unlinked");
        assert!(!fallback_may_run(true, false), "brain is up");
        assert!(!fallback_may_run(false, true), "already at it");
    }

    #[test]
    fn none_when_clear() {
        assert_eq!(
            perform_skipped(
                false, false, false, false, false, false, false, false, false, false
            ),
            None
        );
    }

    #[test]
    fn each_reason_skips_the_activity_with_its_own_words() {
        let why = [
            "he's hidden",
            "he's quiet",
            "he's out on a trip",
            "he's running",
            "he's being dragged",
            "the menu or input box is open",
            "something is on show",
            "a reminder is waiting",
            "he's switching on or off",
            "he's already at it",
        ];
        for (i, want) in why.into_iter().enumerate() {
            let f = |n| i == n;
            let skip = perform_skipped(f(0), f(1), f(2), f(3), f(4), f(5), f(6), f(7), f(8), f(9));
            assert_eq!(skip, Some(want), "{i}");
        }
    }

    #[test]
    fn no_spot_only_matters_to_a_script_that_travels() {
        assert!(nowhere_to_go(true, None).is_some());
        assert_eq!(nowhere_to_go(true, Some((1, 2))), None);
        assert_eq!(nowhere_to_go(false, None), None);
    }

    #[test]
    fn drive_reaches_the_end() {
        let t0 = Instant::now();
        let (at, arrived) = drive_at(
            (0, 900),
            (500, 900),
            t0,
            t0 + Duration::from_secs(10),
            100.0,
        );
        assert_eq!((at, arrived), ((500, 900), true));
        let (at, arrived) = drive_at((0, 0), (0, 0), t0, t0, 100.0);
        assert_eq!((at, arrived), ((0, 0), true), "nowhere to go");
    }

    #[test]
    fn drive_speed_matches() {
        let t0 = Instant::now();
        let (at, arrived) = drive_at(
            (100, 900),
            (1100, 900),
            t0,
            t0 + Duration::from_secs(2),
            120.0,
        );
        assert_eq!((at, arrived), ((340, 900), false));
        // Leftwards too.
        let (at, _) = drive_at(
            (1100, 900),
            (100, 900),
            t0,
            t0 + Duration::from_secs(1),
            60.0,
        );
        assert_eq!(at, (1040, 900));
    }

    #[test]
    fn facing_follows_the_gait() {
        use Facing::*;
        assert_eq!(facing_for(Gait::Forward, 1, Left), Right);
        assert_eq!(facing_for(Gait::Forward, -1, Right), Left);
        assert_eq!(facing_for(Gait::Backward, 1, Right), Left);
        assert_eq!(facing_for(Gait::Backward, -1, Left), Right);
        assert_eq!(facing_for(Gait::Side, -1, Right), Right, "side keeps it");
        assert_eq!(facing_for(Gait::Forward, 0, Left), Left, "still: keep it");
    }

    #[test]
    fn places_are_named_in_snake_case() {
        assert_eq!(place_named("near_pointer"), Some(Place::NearPointer));
        assert_eq!(place_named("bottom"), Some(Place::Bottom));
        assert_eq!(place_named("nowhere"), None);
        for p in [
            Place::Here,
            Place::Anywhere,
            Place::Edge,
            Place::Corner,
            Place::Home,
            Place::NearPointer,
            Place::NearWork,
            Place::Bottom,
        ] {
            let name = serde_json::to_value(p).unwrap();
            assert_eq!(place_named(name.as_str().unwrap()), Some(p));
        }
    }

    #[test]
    fn turn_flips_facing() {
        assert_eq!(flipped(Facing::Left), Facing::Right);
        assert_eq!(flipped(Facing::Right), Facing::Left);
    }

    #[test]
    fn edge_spots_face_the_nearer_wall() {
        let area = Rect::new(0, 0, 1000, 600);
        assert_eq!(edge_facing(0, 160, area), Facing::Left);
        assert_eq!(edge_facing(840, 160, area), Facing::Right);
    }

    #[test]
    fn a_stopped_activity_pulls_him_back_on_screen() {
        let m = [Rect::new(0, 0, 1000, 600)];
        assert_eq!(rest_position((900, 100), (160, 140), &m), (840, 100));
        assert_eq!(rest_position((-100, 100), (160, 140), &m), (0, 100));
        assert_eq!(rest_position((400, 100), (160, 140), &m), (400, 100));
    }
}
