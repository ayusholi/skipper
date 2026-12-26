//! winit application: owns the windows and wires input, drawing and platform code.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use skipper_protocol::{BodyEvent, Outcome};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::ModifiersState;
use winit::platform::x11::WindowType;
use winit::window::WindowId;

use crate::act::reflex::presence_edge;
use crate::act::script::Catalogue;
use crate::config::{self, Config};
use crate::link::{Link, LinkEvent};
use crate::quiet;
use crate::render::animation::{Animator, Expression, Pose, Turn};
use crate::render::arm::{self, Move, Side};
use crate::render::badge;
use crate::render::bubble::{self, BubbleLayout, Lifetime, Reveal, Tail};
use crate::render::menu::{self, ITEMS, MenuItem};
use crate::render::power::{Look, Power};
use crate::render::reactions::reaction_for;
use crate::render::robot::{FrameKey, RobotRenderer};
use crate::render::text::Text;
use crate::sound::{self, Cue};
use crate::sun;
use crate::tray;
use crate::watch::apps::{Scan, Tracker};
use crate::watch::presence::Presence;
use crate::watch::system::SystemEvent;
use crate::window::geometry::{
    BubblePlacement, Rect, area_for, clamp_to_screen, is_drag, place_bubble_over, place_menu,
};
use crate::window::hitbox;
use crate::window::x11::X11;
use crate::window::{Overlay, start_position};

#[path = "app/apps.rs"]
mod app_closer;
mod badges;
mod brain;
mod clicks;
mod corner;
mod focus;
mod input;
mod nudge;
mod perform;
mod reflexes;
#[path = "app/tray.rs"]
mod tray_menu;
mod usage;
mod wake;
mod weight;
pub(crate) mod yard;

use app_closer::{Closing, Trip};
use badges::Badge;
use brain::{Brain, Item};
use clicks::Clicks;
use input::InputBox;
use weight::Weight;

type Error = Box<dyn std::error::Error>;

/// Messages from background threads into the UI loop.
#[derive(Debug)]
pub enum UserEvent {
    /// Things that just happened on the system.
    System(Vec<SystemEvent>),
    /// The active window became, or stopped being, fullscreen.
    Fullscreen(bool),
    /// Change Skipper's lasting mood.
    Mood(Expression),
    /// How long since the last key press or mouse movement.
    Idle(Duration),
    /// Something was chosen from the tray menu.
    Tray(tray::Action),
    /// The keyboard moved to another window.
    Active(Option<u32>),
    /// The active window moved or was resized.
    ActiveMoved,
    /// A fresh look at the open apps.
    Apps(Scan),
    /// Something started or stopped playing.
    Music(bool),
    /// `skipper --sleep` was run.
    Sleep,
    /// News from the link to the brain.
    Link(LinkEvent),
    /// His spoken line started, lasting this long; None: it won't.
    Voice(u64, Option<Duration>),
}

/// Give up on his voice after this long.
const VOICE_WAIT: Duration = Duration::from_secs(4);
/// Blip this often while his voice loads.
const BLIP_EVERY: Duration = Duration::from_millis(550);
/// The bubble stays this long after he stops talking.
const AFTER_VOICE: Duration = Duration::from_millis(1500);

/// Robot window size in logical px.
const ROBOT_W: f64 = 160.0;
const ROBOT_H: f64 = 140.0;
/// How often the window catches up with the pointer during a drag. Motion events
/// alone won't do: moving the window under the pointer can swallow the next one.
const DRAG_STEP: Duration = Duration::from_millis(16);
/// A menu the pointer never visits closes itself after this long.
const MENU_UNTOUCHED: Duration = Duration::from_secs(5);
/// How often to look at the clock for the start and end of quiet hours.
const QUIET_CHECK: Duration = Duration::from_secs(5);

/// Drawing him is held to about 30 pictures a second, or 20 while he drives or turns, as
/// all of him is drawn anew then. Moving him is held to about 60 steps.
const FRAME: Duration = Duration::from_millis(33);
const MOVING_FRAME: Duration = Duration::from_millis(50);
const STEP: Duration = Duration::from_millis(16);

struct Robot {
    overlay: Overlay,
    animator: Animator,
    weight: Weight,
    /// Which way the middle of his screen is: -1 for left, 1 for right.
    inward: f32,
    /// Where he was when that was last worked out, and when.
    inward_at: Option<((i32, i32), Instant)>,
    next_frame: Instant,
    /// When his pose was last worked out.
    posed: Instant,
    /// Pose to draw on the next RedrawRequested (also used for Expose repaints).
    pose: Pose,
    renderer: RobotRenderer,
    /// Key of the last frame drawn; idle ticks that wouldn't change a pixel are skipped.
    drawn_key: Option<FrameKey>,
    /// The click-through shape as last sent; sent again only when it changes.
    shape: Option<Vec<Rect>>,
    /// Where we last put the window (the WM moves it asynchronously).
    at: (i32, i32),
    /// Lean while flying, radians clockwise.
    tilt: f32,
    /// Switching on or off.
    power: Option<Power>,
    /// Size and glow from switching on or off.
    look: Look,
}

struct Bubble {
    overlay: Overlay,
    layout: BubbleLayout,
    placement: BubblePlacement,
    opened: Instant,
    /// What's currently drawn (typing progress + cursor).
    shown: Reveal,
    life: Lifetime,
    /// What the brain asked to have shown, if that's what this is.
    item: Option<Item>,
    /// Pointer position inside it (physical px).
    cursor: (f64, f64),
    /// His spoken line, while it loads.
    voice: Option<Loading>,
}

#[derive(Clone, Copy)]
struct Loading {
    /// The spoken line's id.
    id: u64,
    since: Instant,
    next_blip: Instant,
}

struct Menu {
    overlay: Overlay,
    hovered: Option<usize>,
    /// The pointer has been inside; leaving again closes the menu.
    entered: bool,
    opened: Instant,
}

pub struct App {
    x11: Option<X11>,
    robot: Option<Robot>,
    bubble: Option<Bubble>,
    menu: Option<Menu>,
    /// The mood to show outside quiet hours.
    mood: Expression,
    /// The mood on the face now, to notice when it changes.
    shown_mood: Expression,
    /// The brain says unread mail is waiting.
    mail: bool,
    /// Something is playing.
    music: bool,
    /// When the focus session ends.
    focus_until: Option<Instant>,
    /// When input was last read, to notice the machine sleeping.
    idle_read: SystemTime,
    sound: sound::Player,
    next_quiet_check: Instant,
    text: Option<Text>,
    modifiers: ModifiersState,
    config_path: PathBuf,
    config: Config,
    /// Latest pointer position inside the robot window (physical px).
    cursor: (f64, f64),
    /// Where the left button went down, while it's held and no drag has started.
    press: Option<(f64, f64)>,
    /// While dragging: where in the window the pointer grabbed it.
    drag: Option<(i32, i32)>,
    /// Off screen, for either of the two reasons below.
    hidden: bool,
    /// Something is fullscreen.
    fullscreen: bool,
    /// Hidden from the tray menu.
    user_hidden: bool,
    tray: tray::Tray,
    /// What the tray was last told.
    tray_state: Option<tray::State>,
    /// Start on login is switched on.
    autostart: bool,
    input: Option<InputBox>,
    clicks: Clicks,
    /// When each app window was last in use.
    tracker: Tracker,
    /// Whether anyone is at the keys.
    presence: Presence,
    /// Flying out to close a window.
    trip: Option<Trip>,
    /// Flying over to tap the user about mail.
    visit: Option<nudge::Visit>,
    /// A visit, trip or hide cut a flight: he lands when it is over.
    land_pending: bool,
    /// Where the pointer was seen, for a visit.
    pointer: crate::watch::zone::PointerFeed,
    /// The last idle reading.
    last_idle: Duration,
    /// The frame of the window the user is working in, when known.
    active_rect: Option<Rect>,
    /// When to look at the work zone again while an activity runs.
    next_zone_check: Instant,
    /// The zone inputs last dealt with by the idle back-out.
    idle_seen: Option<(Option<Rect>, bool)>,
    /// When to read the pointer next; None while it isn't followed.
    next_poll: Option<Instant>,
    /// Quick reactions to the pointer, clicks and the user's comings and goings.
    reflexes: crate::act::reflex::Reflexes,
    /// Running away from or towards the pointer.
    reflex_move: Option<reflexes::ReflexMove>,
    /// A line that stays, waiting for him to step off the user's work first.
    ring_after_move: Option<brain::Item>,
    /// Something to sense: a pointer reading, an idle reading or a new active window.
    sense_due: bool,
    /// When he may next be moved along.
    next_step: Instant,
    /// The user came back (true) or went away (false), not yet reacted to.
    pending_presence: Option<bool>,
    /// The last idle reading, for presence only: input noticed in between doesn't change it.
    presence_idle: Option<Duration>,
    /// The active window changed to this frame, not yet looked at.
    pending_look: Option<Rect>,
    closing: Option<Closing>,
    brain: Brain,
    /// Icons showing beside the robot.
    badges: Vec<Badge>,
    /// Cubes, plant and crate beside his home.
    corner: corner::Corner,
    /// What stands or flies beside him while he is at something.
    yard: yard::Yard,
    /// When this run began.
    started: Instant,
    /// The brain has been told he's awake (or he has spoken for himself).
    said_awake: bool,
    /// The focused app's name, from the latest scan.
    front_app: Option<String>,
    usage: usage::Usage,
    /// Every activity he knows.
    catalogue: Catalogue,
    /// The activity under way.
    running: Option<perform::Running>,
    /// What he does to keep busy while the brain is offline.
    fallback: crate::act::fallback::Fallback,
    /// `SKIPPER_PERFORM`, until it has run.
    hook: Option<perform::Hook>,
}

impl Robot {
    /// His window, as last placed. For the many looks a second: asking X11 costs two
    /// round trips each.
    fn rect(&self) -> Rect {
        let size = (self.overlay.pixmap.width(), self.overlay.pixmap.height());
        Rect::new(self.at.0, self.at.1, size.0 as i32, size.1 as i32)
    }
}

impl App {
    pub fn new(
        config_path: PathBuf,
        config: Config,
        tray: tray::Tray,
        link: Option<Link>,
        sound: sound::Player,
    ) -> App {
        let text = Text::load_mono();
        if text.is_none() {
            log!("no usable font found; speech bubbles are disabled");
        }
        App {
            x11: None,
            robot: None,
            bubble: None,
            menu: None,
            mood: Expression::Idle,
            shown_mood: Expression::Idle,
            mail: false,
            music: false,
            focus_until: None,
            idle_read: SystemTime::now(),
            sound,
            next_quiet_check: Instant::now(),
            text,
            modifiers: ModifiersState::default(),
            config_path,
            config,
            cursor: (0.0, 0.0),
            press: None,
            drag: None,
            hidden: false,
            fullscreen: false,
            user_hidden: false,
            tray,
            tray_state: None,
            autostart: tray_menu::autostart_enabled(),
            input: None,
            clicks: Clicks::default(),
            tracker: Tracker::default(),
            presence: Presence::default(),
            trip: None,
            visit: None,
            pointer: Default::default(),
            last_idle: Duration::ZERO,
            active_rect: None,
            next_zone_check: Instant::now(),
            idle_seen: None,
            next_poll: None,
            reflexes: crate::act::reflex::Reflexes::new(seed()),
            reflex_move: None,
            land_pending: false,
            ring_after_move: None,
            sense_due: false,
            next_step: Instant::now(),
            pending_presence: None,
            presence_idle: None,
            pending_look: None,
            closing: None,
            brain: Brain::new(link),
            badges: Vec::new(),
            corner: corner::Corner::default(),
            yard: yard::Yard::default(),
            started: Instant::now(),
            said_awake: false,
            front_app: None,
            usage: usage::Usage::default(),
            catalogue: Catalogue::builtin(),
            running: None,
            fallback: crate::act::fallback::Fallback::new(Instant::now(), seed()),
            hook: perform::Hook::from_env(),
        }
    }

    fn create_robot(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Error> {
        let x11 = X11::connect()?;
        let size = LogicalSize::new(ROBOT_W, ROBOT_H).into();
        let overlay = Overlay::create(event_loop, &x11, "Skipper", size, WindowType::Utility)?;

        let scale = overlay.window.scale_factor();
        let size = (
            overlay.pixmap.width() as i32,
            overlay.pixmap.height() as i32,
        );
        let (x, y) =
            start_position(&x11, self.config.position, size, scale).ok_or("no monitor found")?;
        if !self.hidden {
            overlay.show(x, y);
        }

        let now = Instant::now();
        let animator = Animator::new(now, seed());
        self.robot = Some(Robot {
            overlay,
            animator,
            weight: Weight::new(now),
            inward: -1.0,
            inward_at: None,
            next_frame: now,
            posed: now,
            pose: Pose::rest(),
            renderer: RobotRenderer::new(scale as f32),
            drawn_key: None,
            shape: None,
            at: (x, y),
            tilt: 0.0,
            power: None,
            look: Look::NORMAL,
        });
        self.x11 = Some(x11);
        self.begin_waking(now);
        Ok(())
    }

    fn save_config(&mut self) {
        let Some(position) = self.config.position else {
            return;
        };
        if let Err(e) = config::save_position(&self.config_path, position) {
            log!("couldn't save {}: {e}", self.config_path.display());
        }
    }

    // ---- robot input ---------------------------------------------------------

    fn on_mouse(&mut self, event_loop: &ActiveEventLoop, button: MouseButton, state: ElementState) {
        // Busy flying, or switching off.
        if self.trip.is_some() || self.sleeping() {
            return;
        }
        match (button, state) {
            (MouseButton::Left, ElementState::Pressed) => {
                self.menu = None;
                self.press = Some(self.cursor);
            }
            (MouseButton::Right, ElementState::Pressed) if self.drag.is_none() => {
                self.toggle_menu(event_loop)
            }
            (MouseButton::Left, ElementState::Released) => {
                if self.drag.is_some() {
                    self.drag_to_pointer();
                    self.end_drag();
                } else if self.press.take().is_some() {
                    // Released without having become a drag: that's a click. A
                    // single one is acted on once a second can't be coming.
                    if self.input.is_some() {
                        self.close_input(true);
                    } else if self.running.as_mut().is_some_and(perform::Running::click) {
                        // It was what he held his hand out for.
                        self.next_step = Instant::now();
                    } else if self.clicks.click(Instant::now()) {
                        self.open_input(event_loop, crate::render::input::HINT);
                    }
                }
            }
            _ => {}
        }
    }

    fn on_cursor(&mut self, pos: (f64, f64)) {
        self.cursor = pos;
        let (Some(start), Some(robot)) = (self.press, self.robot.as_ref()) else {
            return;
        };
        // Not while visiting: a press there is a click.
        if self.visit.is_none() && is_drag(start, pos, robot.overlay.window.scale_factor()) {
            // From here `about_to_wait` follows the pointer.
            self.press = None;
            self.clicks.cancel();
            self.stop_activity(Outcome::Interrupted);
            // He is put where the user wants him: nothing left to land from.
            reflexes::drag_clears_pending(&mut self.land_pending);
            self.drag = Some((start.0.round() as i32, start.1.round() as i32));
            self.reflex_picked_up(Instant::now());
            self.beep(Cue::Dragged);
        }
    }

    /// Move the window under the pointer. False if the left button isn't held.
    fn drag_to_pointer(&mut self) -> bool {
        let (Some(grab), Some(x11), Some(robot)) = (self.drag, &self.x11, &mut self.robot) else {
            return false;
        };
        let Some((pointer, held)) = x11.pointer() else {
            return false;
        };
        let at = (pointer.0 - grab.0, pointer.1 - grab.1);
        if at != robot.at {
            robot.at = at;
            robot.overlay.move_to(at.0, at.1);
        }
        held
    }

    /// Drop the robot: pull it back on screen if need be, and remember the spot.
    fn end_drag(&mut self) {
        if self.drag.take().is_none() {
            return;
        }
        self.reflex_put_down(Instant::now(), !self.hidden);
        let (Some(x11), Some(robot)) = (&self.x11, &mut self.robot) else {
            return;
        };
        let size = robot.overlay.window.inner_size();
        let size = (size.width as i32, size.height as i32);
        let at = clamp_to_screen(robot.at, size, &x11.monitors());
        if at != robot.at {
            robot.at = at;
            robot.overlay.move_to(at.0, at.1);
        }
        self.config.position = Some(at);
        self.corner.moved();
        self.save_config();
    }

    fn on_robot_moved(&mut self, p: PhysicalPosition<i32>) {
        if let Some(robot) = self.robot.as_mut() {
            let s = robot.overlay.window.scale_factor();
            // On his side he goes up and down a wall, on his tracks.
            let on_wall = robot.pose.body.lie > 0.9 && robot.pose.body.aloft > 0.0;
            robot
                .weight
                .on_moved(((p.x as f64 / s) as f32, (p.y as f64 / s) as f32), on_wall);
        }
        self.follow_input();
        self.follow_robot();
    }

    // ---- hiding ----------------------------------------------------------------

    /// Out of the way while something is fullscreen or the user says so.
    fn apply_visibility(&mut self) {
        self.set_hidden(self.fullscreen || self.user_hidden);
    }

    fn set_hidden(&mut self, hidden: bool) {
        if hidden == self.hidden {
            return;
        }
        self.hidden = hidden;
        if hidden {
            log!("hiding");
            self.owe_landing_if_flying();
            self.stop_activity(Outcome::Interrupted);
            self.halt_reflex_move();
            // A line held for his step aside waits for him to come back.
            if let Some(item) = self.ring_after_move.take() {
                self.brain.put_back(item);
            }
            self.end_drag();
            self.press = None;
            self.menu = None;
            self.close_input(false);
            self.close_bubble();
            if let Some(robot) = self.robot.as_ref() {
                robot.overlay.hide();
            }
        } else if let (Some(x11), Some(robot)) = (&self.x11, &mut self.robot) {
            log!("coming back");
            robot.overlay.reshow(x11, robot.at.0, robot.at.1);
            robot.drawn_key = None;
            robot.next_frame = Instant::now();
        }
        if !hidden {
            self.land_if_owed(Instant::now());
        }
    }

    // ---- right-click menu ------------------------------------------------------

    fn toggle_menu(&mut self, event_loop: &ActiveEventLoop) {
        if self.menu.take().is_some() {
            return;
        }
        self.cancel_reflex_move();
        self.stop_activity(Outcome::Interrupted);
        if let Err(e) = self.open_menu(event_loop) {
            log!("couldn't open menu: {e}");
        }
    }

    fn open_menu(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Error> {
        let (Some(x11), Some(robot), Some(text)) = (&self.x11, &self.robot, &self.text) else {
            return Ok(());
        };
        let scale = robot.overlay.window.scale_factor() as f32;
        let (w, h) = menu::menu_size(scale);
        let r = robot.overlay.rect();
        let at = (r.x + self.cursor.0 as i32, r.y + self.cursor.1 as i32);
        let (x, y) = place_menu(at, (w as i32, h as i32), robot_area(x11, robot));
        let mut overlay = Overlay::create(
            event_loop,
            x11,
            "Skipper menu",
            PhysicalSize::new(w, h).into(),
            WindowType::PopupMenu,
        )?;
        menu::draw_menu(&mut overlay.pixmap, text, None, scale);
        overlay.show(x, y);
        self.menu = Some(Menu {
            overlay,
            hovered: None,
            entered: false,
            opened: Instant::now(),
        });
        Ok(())
    }

    fn menu_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        let (Some(m), Some(x11)) = (self.menu.as_mut(), self.x11.as_ref()) else {
            return;
        };
        let scale = m.overlay.window.scale_factor();
        let hover = |m: &mut Menu, row: Option<usize>| {
            if row != m.hovered {
                m.hovered = row;
                if let Some(text) = &self.text {
                    menu::draw_menu(&mut m.overlay.pixmap, text, row, scale as f32);
                }
                m.overlay.window.request_redraw();
            }
        };
        match event {
            WindowEvent::RedrawRequested => m.overlay.present(x11),
            WindowEvent::CursorEntered { .. } => m.entered = true,
            WindowEvent::CursorMoved { position, .. } => {
                m.entered = true;
                hover(m, menu::hit_test(position.y / scale));
            }
            // Not on Focused(false): he never has focus, and XWayland says so as the menu maps.
            WindowEvent::CursorLeft { .. } => self.menu = None,
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            } => {
                let choice = m.hovered.map(|i| ITEMS[i].0);
                self.menu = None;
                match choice {
                    Some(MenuItem::Talk) => self.poke(),
                    Some(MenuItem::Panel) => self.on_typed(event_loop, "panel"),
                    Some(MenuItem::Quit) => self.go_to_sleep(event_loop),
                    None => {}
                }
            }
            _ => {}
        }
    }

    // ---- speech bubble -------------------------------------------------------

    /// Hovering holds the bubble open; clicking it pins it.
    fn bubble_event(&mut self, event: WindowEvent) {
        let (Some(b), Some(x11)) = (self.bubble.as_mut(), self.x11.as_ref()) else {
            return;
        };
        match event {
            WindowEvent::RedrawRequested => b.overlay.present(x11),
            WindowEvent::CursorEntered { .. } => b.life.hover(Instant::now(), true),
            WindowEvent::CursorMoved { position, .. } => {
                b.cursor = (position.x, position.y);
                b.life.hover(Instant::now(), true);
            }
            WindowEvent::CursorLeft { .. } => b.life.hover(Instant::now(), false),
            WindowEvent::MouseInput {
                button,
                state: ElementState::Released,
                ..
            } => {
                if b.item.is_some() {
                    self.click_brain_bubble(button);
                } else if self.visit.is_some() {
                    // "Click me" bubble clicked: same as clicking him.
                    self.toggle_bubble();
                } else {
                    b.life.pin();
                }
            }
            _ => {}
        }
    }

    /// A single click on the robot: dismiss what's up, or poke him.
    fn toggle_bubble(&mut self) {
        if self.visit.is_some() {
            // Clicked where he came to nudge: home, and the click tells the mail.
            self.end_visit();
            self.close_bubble();
            self.poke();
        } else if self.dismiss_brain_bubble() {
        } else if self.bubble.is_some() {
            self.close_bubble();
        } else {
            if wants_wave(
                self.shown_mood,
                self.config.stand_down,
                self.brain.offline(),
            ) {
                self.gesture(Move::Wave, Side::Left, true);
            }
            self.poke();
        }
    }

    /// Move an arm. `asked`: the user just did something to him, so it plays
    /// even when he's quiet; otherwise quiet hours and stand down skip it.
    pub(super) fn gesture(&mut self, m: Move, side: Side, asked: bool) {
        if self.hidden || (!asked && self.silenced()) {
            return;
        }
        if let Some(robot) = self.robot.as_mut() {
            let now = Instant::now();
            robot.animator.gesture(now, m, side);
            robot.next_frame = now;
        }
    }

    // ---- quiet and sound -------------------------------------------------------

    fn quiet_hours_now(&self) -> bool {
        quiet::contains(&self.config.quiet_hours, config::local_now())
    }

    /// Quiet hours or stand down.
    fn silenced(&self) -> bool {
        self.config.stand_down || self.quiet_hours_now()
    }

    /// Make the noise for `cue`, if there is one and now is the time for it.
    fn beep(&self, cue: Cue) {
        // During a focus session only the system's own warnings are worth a noise.
        if self.focusing() && !matches!(cue, Cue::System(_)) {
            return;
        }
        if sound::audible(self.config.sound_enabled, self.silenced(), self.hidden)
            && let Some(s) = sound::sound_for(cue)
        {
            self.sound.play(s);
        }
    }

    // ---- mood ------------------------------------------------------------------

    /// Alert while something must be read, then waiting mail, asleep during
    /// quiet hours, else the usual mood.
    fn apply_mood(&mut self, now: Instant) {
        let quiet = self.quiet_hours_now();
        let focusing = self.focusing();
        let dancing = self.music && !self.silenced();
        let ringing = self.brain.waiting_to_ring() || self.showing_sticky();
        if let Some(robot) = self.robot.as_mut() {
            let mood = lasting_face(ringing, focusing, self.mail, quiet, self.mood);
            robot.animator.set_mood(now, mood);
            robot.animator.set_dancing(dancing);
            if mood != self.shown_mood {
                // The envelope going isn't a change of mood.
                let from_mail = self.shown_mood == Expression::Mail;
                self.shown_mood = mood;
                // A reminder has its own sound.
                if !ringing && !from_mail {
                    self.beep(Cue::Mood(mood));
                }
            }
        }
    }

    /// Show `line` in a bubble (replacing any open one). `talk` flaps the mouth.
    fn say(&mut self, event_loop: &ActiveEventLoop, line: &str, talk: bool) {
        self.say_with(event_loop, line, talk, &[]);
    }

    /// `say`, with buttons under the line.
    fn say_with(&mut self, event_loop: &ActiveEventLoop, line: &str, talk: bool, buttons: &[&str]) {
        self.close_bubble();
        if let Err(e) = self.open_bubble(event_loop, line, talk, buttons) {
            log!("couldn't open speech bubble: {e}");
        }
    }

    fn open_bubble(
        &mut self,
        event_loop: &ActiveEventLoop,
        line: &str,
        talk: bool,
        buttons: &[&str],
    ) -> Result<(), Error> {
        // Nothing to say it next to.
        if self.hidden {
            return Ok(());
        }
        let audible = sound::audible(self.config.sound_enabled, self.silenced(), self.hidden);
        let anchor = self.bubble_anchor();
        let (zone, corner) = self.not_over();
        let (Some(x11), Some(robot), Some(text), Some(anchor)) =
            (&self.x11, &mut self.robot, &self.text, anchor)
        else {
            return Ok(());
        };
        let scale = robot.overlay.window.scale_factor() as f32;
        let layout = bubble::layout_with(text, line, buttons, scale);
        let size = (layout.width as i32, layout.height as i32);
        let placement = place_bubble_over(anchor, size, robot_area(x11, robot), zone, corner);

        let px = PhysicalSize::new(layout.width, layout.height).into();
        let mut overlay =
            Overlay::create(event_loop, x11, "Skipper says", px, WindowType::Tooltip)?;
        let shown = layout.reveal_at(Duration::ZERO);
        draw_bubble_into(&mut overlay, text, &layout, placement, scale, shown);
        overlay.show(placement.x, placement.y);

        let now = Instant::now();
        let typing = layout.typing_time();
        if talk {
            // Mouth flaps while the text types out.
            robot.animator.talk(now, typing.max(ms(600)));
        }
        // With his voice on: blips while it loads (see `type_bubble`), then the
        // voice, then the bubble goes (see `voice_started`).
        let voice = (talk && audible)
            .then(|| self.sound.speak(line))
            .flatten()
            .map(|id| Loading {
                id,
                since: now,
                next_blip: now,
            });
        self.bubble = Some(Bubble {
            overlay,
            layout,
            placement,
            opened: now,
            shown,
            life: Lifetime::new(now, typing),
            item: None,
            cursor: (0.0, 0.0),
            voice,
        });
        if talk && voice.is_none() {
            // The broken voice box. `beep` keeps it quiet in quiet hours and when muted.
            self.beep(Cue::Own(crate::sound::Sound::Static));
        }
        Ok(())
    }

    /// Advance the bubble's typing/cursor; returns when it next needs a redraw.
    fn type_bubble(&mut self, now: Instant) -> Option<Instant> {
        if let Some(v) = self.bubble.as_ref().and_then(|b| b.voice) {
            if now >= v.since + VOICE_WAIT {
                log!("his voice took too long, carrying on without it");
                self.sound.hush();
                self.voice_started(v.id, None);
            } else if now >= v.next_blip {
                self.beep(Cue::Own(crate::sound::Sound::Blip));
                if let Some(v) = self.bubble.as_mut().and_then(|b| b.voice.as_mut()) {
                    v.next_blip = now + BLIP_EVERY;
                }
            }
        }
        let (Some(b), Some(text), Some(robot)) = (self.bubble.as_mut(), &self.text, &self.robot)
        else {
            return None;
        };
        let elapsed = now.saturating_duration_since(b.opened);
        let reveal = b.layout.reveal_at(elapsed);
        let mut next = now + b.layout.next_change(elapsed);
        if let Some(v) = b.voice {
            next = next.min(v.next_blip);
        }
        if reveal != b.shown {
            b.shown = reveal;
            let scale = robot.overlay.window.scale_factor() as f32;
            draw_bubble_into(&mut b.overlay, text, &b.layout, b.placement, scale, reveal);
            b.overlay.window.request_redraw();
        }
        Some(next)
    }

    /// His spoken line `id` started, lasting `length`, or won't (None). The
    /// bubble then stays until he's done talking.
    fn voice_started(&mut self, id: u64, length: Option<Duration>) {
        let (Some(b), Some(robot)) = (self.bubble.as_mut(), self.robot.as_mut()) else {
            return;
        };
        if b.voice.is_none_or(|v| v.id != id) {
            return;
        }
        b.voice = None;
        let now = Instant::now();
        match length {
            Some(length) => {
                robot.animator.talk(now, length);
                b.life.end_at(now + length + AFTER_VOICE);
            }
            None => self.beep(Cue::Own(crate::sound::Sound::Static)),
        }
    }

    fn close_bubble(&mut self) {
        // A line not yet spoken goes with it.
        self.sound.hush();
        // Dropping it destroys the window. Whatever still needs an answer waits.
        if let Some(item) = self.bubble.take().and_then(|b| b.item) {
            self.brain.put_back(item);
        }
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.hush();
        }
    }

    /// What a bubble stays beside if it can, and what it goes above: the work and his corner,
    /// or the things he is busy with.
    fn not_over(&self) -> (Option<Rect>, Option<Rect>) {
        match self.yard.things(self.scale()) {
            Some(things) => (Some(things), Some(things)),
            None => (self.work_zone(), self.corner.rect()),
        }
    }

    /// Keep the bubble next to the robot while it's dragged.
    fn follow_robot(&mut self) {
        let anchor = self.bubble_anchor();
        let (zone, corner) = self.not_over();
        let (Some(x11), Some(robot), Some(bubble), Some(text), Some(anchor)) =
            (&self.x11, &self.robot, &mut self.bubble, &self.text, anchor)
        else {
            return;
        };
        let size = (bubble.layout.width as i32, bubble.layout.height as i32);
        let placement = place_bubble_over(anchor, size, robot_area(x11, robot), zone, corner);
        if placement == bubble.placement {
            return;
        }
        let w = &bubble.overlay.window;
        w.set_outer_position(PhysicalPosition::new(placement.x, placement.y));
        if (placement.tail_y, placement.tail_right)
            != (bubble.placement.tail_y, bubble.placement.tail_right)
        {
            let scale = w.scale_factor() as f32;
            draw_bubble_into(
                &mut bubble.overlay,
                text,
                &bubble.layout,
                placement,
                scale,
                bubble.shown,
            );
            bubble.overlay.window.request_redraw();
        }
        bubble.placement = placement;
    }

    fn redraw_robot(&mut self) {
        let offline = self.brain.offline();
        let (Some(robot), Some(x11)) = (self.robot.as_mut(), self.x11.as_ref()) else {
            return;
        };
        if robot.look == Look::NORMAL {
            robot
                .renderer
                .render(&mut robot.overlay.pixmap, &robot.pose);
        } else {
            wake::render_shaped(robot);
        }
        if offline {
            let scale = robot.overlay.window.scale_factor() as f32;
            badge::offline_dot(&mut robot.overlay.pixmap, &robot.pose, scale);
        }
        robot.drawn_key = Some(robot.renderer.key(&robot.pose));
        // While flying or waking the figure is tilted or scaled, so the shape is left as is.
        if robot.tilt == 0.0 && robot.look == Look::NORMAL {
            let scale = robot.overlay.window.scale_factor() as f32;
            let shape = hitbox::hitbox(&robot.pose, scale);
            if robot.shape.as_ref() != Some(&shape) {
                x11.set_input_shape(robot.overlay.xid(), &shape);
                robot.shape = Some(shape);
            }
        }
        robot.overlay.present(x11);
    }
}

impl App {
    /// Events change the face and beep; speech is for clicks.
    fn on_system(&mut self, events: Vec<SystemEvent>) {
        let Some(robot) = self.robot.as_mut() else {
            return;
        };
        let now = Instant::now();
        for &event in &events {
            let r = reaction_for(event);
            robot.animator.react(now, r.expression, r.duration);
        }
        // Several at once (airplane mode) show the last face, so beep for that one.
        if let Some(&event) = events.last() {
            self.beep(Cue::System(event));
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Idle(idle) => {
                let read = SystemTime::now();
                let gap = read
                    .duration_since(std::mem::replace(&mut self.idle_read, read))
                    .unwrap_or_default();
                // The first reading only sets the baseline: no goodbye at startup.
                let before = self.presence_idle.replace(idle);
                let back = before.is_some_and(|b| focus::back_from_break(b, gap, idle));
                if let Some(back) = before.and_then(|b| presence_edge(b, idle)) {
                    self.pending_presence = Some(back);
                }
                self.sense_due = true;
                self.last_idle = idle;
                self.pointer.set_input_idle(idle);
                let pointer = self.x11.as_ref().and_then(|x| x.pointer());
                self.pointer.saw(Instant::now(), pointer);
                let reading = self.presence.reading(SystemTime::now(), idle);
                self.brain.send(reading);
                self.note_usage();
                if back {
                    let work = self.work();
                    self.brain.send(BodyEvent::Back { work });
                }
            }
            UserEvent::Active(window) => {
                let now = Instant::now();
                self.tracker.focus(now, window);
                self.note_input();
                let before = self.active_rect;
                self.refresh_active();
                self.keep_clear_when_idle(now);
                if self.active_rect != before && self.active_rect.is_some() {
                    self.pending_look = self.active_rect;
                }
                self.note_usage();
                self.sense_due = true;
                // A running activity looks at the new zone on its next frame.
                self.next_zone_check = now;
            }
            UserEvent::ActiveMoved => {
                let now = Instant::now();
                self.refresh_active();
                self.keep_clear_when_idle(now);
                self.next_zone_check = now;
            }
            UserEvent::Apps(scan) => self.on_scan(scan),
            UserEvent::Voice(id, length) => self.voice_started(id, length),
            UserEvent::Music(playing) => {
                self.music = playing;
                let now = Instant::now();
                self.apply_mood(now);
                if let Some(robot) = self.robot.as_mut() {
                    robot.next_frame = now;
                }
            }
            UserEvent::Sleep => self.go_to_sleep(event_loop),
            UserEvent::Link(news) => self.on_link(event_loop, news),
            UserEvent::System(events) => self.on_system(events),
            UserEvent::Fullscreen(on) => {
                self.fullscreen = on;
                self.brain
                    .send(BodyEvent::FullscreenChanged { fullscreen: on });
                self.apply_visibility();
            }
            UserEvent::Tray(action) => self.on_tray(event_loop, action),
            UserEvent::Mood(mood) => {
                self.mood = mood;
                self.apply_mood(Instant::now());
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.robot.is_some() {
            return;
        }
        if let Err(e) = self.create_robot(event_loop) {
            log!("could not start: {e}");
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let id_of = |o: &Overlay| o.window.id();
        if let Some(kind) = self.badge_for(id) {
            return self.badge_event(event_loop, kind, event);
        }
        if self.corner.is(id) {
            if event == WindowEvent::RedrawRequested {
                self.paint_corner();
            }
            return;
        }
        if self.yard.is(id) {
            if event == WindowEvent::RedrawRequested {
                self.paint_yard();
            }
            return;
        }
        if self.input.as_ref().is_some_and(|i| id_of(&i.overlay) == id) {
            return self.input_event(event_loop, event);
        }
        match route(
            id,
            self.robot.as_ref().map(|r| id_of(&r.overlay)),
            self.bubble.as_ref().map(|b| id_of(&b.overlay)),
            self.menu.as_ref().map(|m| id_of(&m.overlay)),
        ) {
            Target::Robot => {}
            Target::Menu => return self.menu_event(event_loop, event),
            Target::Bubble => return self.bubble_event(event),
            // A window we already closed: winit still delivers its queued input.
            Target::Stale => return,
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => self.redraw_robot(),
            WindowEvent::CursorMoved { position, .. } => self.on_cursor((position.x, position.y)),
            WindowEvent::MouseInput { button, state, .. } => {
                self.on_mouse(event_loop, button, state)
            }
            WindowEvent::Moved(p) => self.on_robot_moved(p),
            _ => {}
        }
    }

    /// Drive the animation: wake ~30×/s, redraw only if something changed, then sleep.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        self.report_awake(event_loop, now);
        self.show_waiting(event_loop);
        if now >= self.next_quiet_check {
            self.next_quiet_check = now + QUIET_CHECK;
            self.apply_mood(now);
            // Also changed by hand or by other tools.
            self.autostart = tray_menu::autostart_enabled();
        }
        self.sync_tray();
        self.check_focus(now);
        // Moving his window sends an event back. Were each event to bring the next step, he'd
        // step as fast as X answers.
        let early = (now < self.next_step).then_some(self.next_step);
        if early.is_none() {
            self.next_step = now + STEP;
        }
        let trip_wake = early.or_else(|| self.advance_trip(now));
        let visit_wake = early.or_else(|| self.advance_visit(event_loop, now));
        let hook_wake = self.check_hook(now);
        let poll_wake = self.poll_pointer(now);
        if std::mem::take(&mut self.sense_due) {
            self.sense_reflexes(now);
        }
        let move_wake = early.or_else(|| self.advance_reflex_move(now));
        // The step aside is over, or was cut short: the line opens wherever he is.
        if self.reflex_move.is_none() {
            self.release_after_move(event_loop);
        }
        let act_wake = early.or_else(|| self.advance_activity(event_loop, now));
        self.sync_yard(event_loop);
        self.keep_clear_when_idle(now);
        let fallback_wake = self.check_fallback(now);
        let closing_wake = self.check_closing(event_loop, now);
        // The thruster burns whenever any flight is on: an activity's, a reflex's, a
        // nudge visit or a close trip. Worked out here each frame, so a flight that
        // ends, is cut short or is hidden away needs no call of its own.
        let flying = thruster_on(
            self.running.as_ref().is_some_and(perform::Running::flies),
            self.reflex_move
                .as_ref()
                .is_some_and(reflexes::ReflexMove::flies),
            self.visit.is_some(),
            self.trip.is_some(),
            self.hidden,
        );
        if let Some(robot) = self.robot.as_mut() {
            robot.animator.set_flying(flying);
        }
        if self.hidden {
            // Hidden while switching off: nothing left to show.
            if self.sleeping() {
                return event_loop.exit();
            }
            self.sync_badges(event_loop, now);
            self.sync_corner(event_loop, now);
            // Nothing to animate; look in once a second.
            let wake = closing_wake.map_or(now + Duration::from_secs(1), |t| {
                t.min(now + Duration::from_secs(1))
            });
            event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
            return;
        }
        if self.clicks.single(now) {
            self.toggle_bubble();
        }
        let hide_at = self.bubble.as_ref().and_then(|b| b.life.deadline());
        if hide_at.is_some_and(|t| now >= t) {
            self.expire_bubble();
        }
        // If the button is already up, we missed the release.
        if self.drag.is_some() && !self.drag_to_pointer() {
            self.end_drag();
        }
        if self.drag.is_some()
            && let Some(robot) = self.robot.as_mut()
        {
            robot.animator.dangle(now);
        }
        let drag_wake = self.drag.map(|_| now + DRAG_STEP);
        // After the activity, which may be holding it.
        let corner_wake = self.sync_corner(event_loop, now);
        // After the drag, so they move with him.
        let badge_wake = self.sync_badges(event_loop, now);
        let menu_wake = match &self.menu {
            Some(m) if !m.entered && now >= m.opened + MENU_UNTOUCHED => {
                self.menu = None;
                None
            }
            Some(m) if !m.entered => Some(m.opened + MENU_UNTOUCHED),
            _ => None,
        };
        let bubble_wake = self.type_bubble(now);
        let acting = self
            .running
            .as_ref()
            .map(|r| r.body)
            .or_else(|| self.reflex_move.as_ref().map(|m| m.body()));
        let (desk, carry) = (self.at_desk(), self.corner.cube());
        let held = self.running.as_ref().map(perform::Running::hands);
        let (reach, gear) = held.unwrap_or_default();
        // At his desk he looks at his work, and up while something is being said.
        let speaking = self.bubble.is_some();
        let facing = self.facing(now);
        let Some(robot) = self.robot.as_mut() else {
            return;
        };
        if desk != robot.pose.desk {
            robot.next_frame = now;
        }
        let busy = self.trip.is_some() || self.visit.is_some() || acting.is_some();
        if busy {
            let still = robot.weight.is_settled();
            let frame = if still { FRAME } else { MOVING_FRAME };
            robot.next_frame = robot.next_frame.min(robot.posed + frame);
        }
        if now >= robot.next_frame {
            robot.posed = now;
            if !App::step_power(robot, now) {
                log!("asleep");
                return event_loop.exit();
            }
            let base = robot.animator.pose(now);
            let look = match (desk, speaking) {
                (true, false) => (0.7, 1.0),
                (true, true) => (0.0, -1.0),
                _ => base.look,
            };
            robot.weight.step(now, weight::Aim::new(facing, look));
            robot.pose = Pose {
                bob: base.bob + robot.look.bob,
                tread: robot.weight.tread(),
                turn: Turn {
                    tilt: robot.tilt.to_degrees(),
                    ..robot.weight.turn()
                },
                body: acting.unwrap_or(base.body),
                arms: if carry.is_some() {
                    arm::carrying()
                } else {
                    [0, 1].map(|i| reach[i].or(base.arms[i]))
                },
                look,
                carry,
                gear,
                desk,
                dark: sun::is_down(),
                ..base
            };
            if robot.drawn_key != Some(robot.renderer.key(&robot.pose)) {
                robot.overlay.window.request_redraw();
            }
            // A steady rate while he is being moved or powering up; otherwise the animator
            // says how soon the next frame is worth drawing.
            robot.next_frame = if !robot.weight.is_settled() {
                now + MOVING_FRAME
            } else if self.drag.is_some() || robot.power.is_some() {
                now + FRAME
            } else {
                robot.animator.next_frame(now)
            };
        }
        let hide_at = self.bubble.as_ref().and_then(|b| b.life.deadline());
        let wake = [
            bubble_wake,
            menu_wake,
            hide_at,
            drag_wake,
            self.clicks.deadline(),
            trip_wake,
            visit_wake,
            closing_wake,
            badge_wake,
            corner_wake,
            hook_wake,
            act_wake,
            fallback_wake,
            poll_wake,
            move_wake,
            self.brain.next_retry(now),
        ]
        .into_iter()
        .flatten()
        .fold(robot.next_frame, Instant::min);
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.end_drag();
    }
}

fn draw_bubble_into(
    o: &mut Overlay,
    text: &Text,
    l: &BubbleLayout,
    p: BubblePlacement,
    scale: f32,
    reveal: Reveal,
) {
    let tail = Tail {
        y: p.tail_y as f32,
        right: p.tail_right,
    };
    bubble::draw_bubble(&mut o.pixmap, text, l, tail, scale, reveal);
}

/// Which of our windows an event belongs to.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    Robot,
    Bubble,
    Menu,
    /// Not a live window of ours (e.g. a bubble closed a moment ago).
    Stale,
}

fn route<T: PartialEq>(id: T, robot: Option<T>, bubble: Option<T>, menu: Option<T>) -> Target {
    let is = |w: &Option<T>| w.as_ref().is_some_and(|w| *w == id);
    if is(&menu) {
        Target::Menu
    } else if is(&bubble) {
        Target::Bubble
    } else if is(&robot) {
        Target::Robot
    } else {
        Target::Stale
    }
}

/// Work area of the monitor the robot is on (primary output as a last resort).
fn robot_area(x11: &X11, robot: &Robot) -> Rect {
    area_for(&x11.work_areas(), &x11.monitors(), robot.overlay.rect())
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

/// The thruster burns whenever any flight is on (an activity's, a reflex's, a visit or a
/// trip) and he is on show.
fn thruster_on(activity: bool, reflex: bool, visit: bool, trip: bool, hidden: bool) -> bool {
    !hidden && (activity || reflex || visit || trip)
}

/// A click while he's asleep (sleeping face or stand down) or without his
/// brain gets a wave.
fn wants_wave(shown_mood: Expression, stand_down: bool, offline: bool) -> bool {
    shown_mood == Expression::Sleeping || stand_down || offline
}

/// The arm on the side of the robot that `target_x` is on.
fn side_toward(robot_x: i32, robot_w: i32, target_x: i32) -> Side {
    if target_x < robot_x + robot_w / 2 {
        Side::Left
    } else {
        Side::Right
    }
}

fn lasting_face(
    ringing: bool,
    focusing: bool,
    mail: bool,
    quiet: bool,
    mood: Expression,
) -> Expression {
    if ringing {
        Expression::Alert
    } else if focusing {
        Expression::Focus
    } else if mail {
        Expression::Mail
    } else if quiet {
        Expression::Sleeping
    } else {
        mood
    }
}

#[cfg(test)]
mod tests {
    use super::thruster_on;
    use crate::render::animation::Expression;
    use crate::render::arm::Side;

    #[test]
    fn thruster_only_while_airborne_and_shown() {
        assert!(!thruster_on(false, false, false, false, false));
        assert!(!thruster_on(false, false, false, false, true));
        // Each flight source alone lights it, unless he is hidden.
        for source in 0..4 {
            let on = |hidden| {
                let f = |n| source == n;
                thruster_on(f(0), f(1), f(2), f(3), hidden)
            };
            assert!(on(false), "source {source}");
            assert!(!on(true), "hidden, source {source}");
        }
    }

    #[test]
    fn waves_when_asleep_or_offline() {
        assert!(super::wants_wave(Expression::Sleeping, false, false));
        assert!(super::wants_wave(Expression::Idle, false, true));
        // Stand down is asleep too, though his face isn't.
        assert!(super::wants_wave(Expression::Idle, true, false));
        assert!(!super::wants_wave(Expression::Idle, false, false));
    }

    #[test]
    fn points_toward_the_badge() {
        assert_eq!(super::side_toward(1000, 240, 900), Side::Left);
        assert_eq!(super::side_toward(1000, 240, 1300), Side::Right);
    }

    #[test]
    fn what_the_face_shows_first() {
        use crate::render::animation::Expression::*;
        assert_eq!(super::lasting_face(true, true, true, true, Pleased), Alert);
        assert_eq!(super::lasting_face(false, true, true, true, Pleased), Focus);
        assert_eq!(super::lasting_face(false, false, true, true, Pleased), Mail);
        assert_eq!(
            super::lasting_face(false, false, false, true, Pleased),
            Sleeping
        );
        assert_eq!(
            super::lasting_face(false, false, false, false, Pleased),
            Pleased
        );
    }

    use super::*;

    #[test]
    fn events_for_unknown_windows_are_dropped() {
        // Ids: robot 1, bubble 2, menu 3. A just-closed bubble's late click (id 9)
        // must not reach the robot and reopen a bubble.
        let r = |id| route(id, Some(1), Some(2), Some(3));
        assert_eq!(r(1), Target::Robot);
        assert_eq!(r(2), Target::Bubble);
        assert_eq!(r(3), Target::Menu);
        assert_eq!(r(9), Target::Stale);
        assert_eq!(
            route(2, Some(1), None, None),
            Target::Stale,
            "bubble already closed"
        );
    }
}
