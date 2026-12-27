//! Doing what the brain says, and telling it what came of that.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use skipper_protocol::{Action, BodyEvent, BrainCommand, MORE_WINDOWS, Mood, Outcome, SoundName};
use winit::event::MouseButton;
use winit::event_loop::ActiveEventLoop;

use crate::act::script::Speed;
use crate::config;
use crate::lines;
use crate::link::policy::{self, Kind, Moment, Verdict};
use crate::link::{Link, LinkEvent};
use crate::open;
use crate::render::animation::Expression;
use crate::render::arm::{Move, Side};
use crate::render::bubble::Lifetime;
use crate::render::corner::Stands;
use crate::sound::{Cue, Sound};
use crate::watch::apps::{AppWindow, Offer, Reader, pretty_name};

use super::App;
use super::app_closer::{BUTTONS, Start};

/// A yes covers the action with the same request id for this long.
const APPROVAL: Duration = Duration::from_secs(60);
/// A line arriving this soon after typing counts as the answer to it.
const REPLY: Duration = Duration::from_secs(10);
/// An unanswered question goes away after this, and counts as a no.
const QUESTION_STAYS: Duration = Duration::from_secs(60);
/// How long a line's mood stays on the face.
const FACE: Duration = Duration::from_secs(4);
/// Things waiting for the bubble. Beyond this the oldest goes.
const WAITING: usize = 10;
const MAX_TEXT: usize = 700;
const MAX_LABEL: usize = 14;
const MAX_HINT: usize = 28;

/// Something the brain wants in the bubble.
#[derive(Debug)]
pub(super) enum Item {
    Say {
        text: String,
        sticky: bool,
        mood: Mood,
        sound: Option<SoundName>,
        /// Told back to the brain when clicked.
        id: Option<String>,
    },
    Confirm {
        request_id: String,
        text: String,
        yes: String,
        no: String,
    },
    /// Our own question before closing a window the user hasn't just approved.
    Close { request_id: String, offer: Offer },
}

impl Item {
    fn kind(&self) -> Kind {
        match self {
            Item::Say { sticky: true, .. } => Kind::Sticky,
            Item::Say { .. } => Kind::Remark,
            Item::Confirm { .. } | Item::Close { .. } => Kind::Question,
        }
    }
}

pub(super) struct Brain {
    link: Option<Link>,
    online: bool,
    /// Each with when it joined (its age) and the earliest it may be tried again.
    waiting: VecDeque<(Item, Instant, Option<Instant>)>,
    /// When a failure to open a bubble was last logged.
    failure_logged: Option<Instant>,
    /// The request the user last said yes to.
    approved: Option<(String, Instant)>,
    /// The request whose window is being closed now.
    closing_for: Option<String>,
    typed_at: Option<Instant>,
}

impl Brain {
    pub(super) fn new(link: Option<Link>) -> Brain {
        Brain {
            link,
            online: false,
            waiting: VecDeque::new(),
            failure_logged: None,
            approved: None,
            closing_for: None,
            typed_at: None,
        }
    }

    /// The link is switched on, connected or not.
    pub(super) fn linked(&self) -> bool {
        self.link.is_some()
    }

    pub(super) fn offline(&self) -> bool {
        self.linked() && !self.online
    }

    pub(super) fn online(&self) -> bool {
        self.online
    }

    /// A line that must be read is waiting its turn.
    pub(super) fn waiting_to_ring(&self) -> bool {
        self.waiting.iter().any(|(i, ..)| i.kind() == Kind::Sticky)
    }

    /// Dropped if there's no brain to hear it (only typed text is kept).
    pub(super) fn send(&self, event: BodyEvent) {
        if let Some(link) = &self.link {
            link.send(event);
        }
    }

    fn result(&self, request_id: String, ok: bool, detail: Option<&str>) {
        self.send(BodyEvent::ActionResult {
            request_id,
            ok,
            detail: detail.map(String::from),
        });
    }

    /// The window we were closing for the brain has closed, or hasn't.
    pub(super) fn closed(&mut self, ok: bool, more: bool) {
        if let Some(request_id) = self.closing_for.take() {
            let detail = match ok {
                false => Some("it is still open"),
                true => more.then_some(MORE_WINDOWS),
            };
            self.result(request_id, ok, detail);
        }
    }

    fn queue(&mut self, item: Item) {
        // A line sent again replaces the copy still waiting.
        if let Item::Say { id: Some(new), .. } = &item {
            self.waiting
                .retain(|(i, ..)| !matches!(i, Item::Say { id: Some(old), .. } if old == new));
        }
        if self.waiting.len() >= WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back((item, Instant::now(), None));
    }

    /// Its bubble was taken for something else. Remarks aren't worth repeating.
    pub(super) fn put_back(&mut self, item: Item) {
        if item.kind() != Kind::Remark && (self.online || item.kind() == Kind::Sticky) {
            self.waiting.push_front((item, Instant::now(), None));
        }
    }

    /// Its bubble would not open: back in the queue, but not to be tried before `RETRY`
    /// has passed. Lines that stay are kept, never dropped.
    pub(super) fn put_back_later(&mut self, item: Item, now: Instant) {
        let sticky = item.kind() == Kind::Sticky;
        if item.kind() != Kind::Remark && (self.online || sticky) {
            self.waiting.push_front((item, now, Some(now + RETRY)));
        }
    }

    /// Whether to log a failure now: once a minute at most.
    fn log_failure_now(&mut self, now: Instant) -> bool {
        let yes = self
            .failure_logged
            .is_none_or(|t| now.saturating_duration_since(t) >= FAILURE_LOG);
        if yes {
            self.failure_logged = Some(now);
        }
        yes
    }

    /// The earliest retry time still ahead among the waiting items (one already due
    /// must not become a wake in the past).
    pub(super) fn next_retry(&self, now: Instant) -> Option<Instant> {
        self.waiting
            .iter()
            .filter_map(|(_, _, r)| *r)
            .filter(|t| *t > now)
            .min()
    }

    /// The user said yes to this very request a moment ago. Good for one use.
    fn just_approved(&mut self, request_id: &str) -> bool {
        self.approved
            .take()
            .is_some_and(|(id, at)| id == request_id && at.elapsed() < APPROVAL)
    }

    fn replying(&self) -> bool {
        self.typed_at.is_some_and(|t| t.elapsed() < REPLY)
    }

    fn closing_pending(&self) -> bool {
        self.closing_for.is_some()
            || self
                .waiting
                .iter()
                .any(|(i, ..)| matches!(i, Item::Close { .. }))
    }
}

impl App {
    pub(super) fn on_link(&mut self, event_loop: &ActiveEventLoop, news: LinkEvent) {
        match news {
            LinkEvent::Online => {
                self.set_online(true);
                self.fallback.reset(Instant::now());
                // The brain says again if mail is still waiting.
                self.mail = false;
                self.apply_mood(Instant::now());
                self.report_in();
            }
            LinkEvent::Offline => {
                self.set_online(false);
                // Its questions can't be answered any more.
                self.brain.approved = None;
                self.brain
                    .waiting
                    .retain(|(i, ..)| i.kind() != Kind::Question);
                if self.showing_question() {
                    self.close_bubble();
                }
            }
            LinkEvent::QueueFull => {
                self.say(event_loop, lines::QUEUE_FULL, true);
                self.beep(Cue::Own(Sound::Fall));
            }
            LinkEvent::Command(command) => self.obey(event_loop, command),
        }
    }

    fn set_online(&mut self, online: bool) {
        self.brain.online = online;
        // The dot comes or goes.
        if let Some(robot) = self.robot.as_mut() {
            robot.drawn_key = None;
            robot.overlay.window.request_redraw();
        }
    }

    /// What a brain needs to know on every connect.
    fn report_in(&mut self) {
        self.brain.send(BodyEvent::QuietChanged {
            quiet: self.config.stand_down,
        });
        self.brain.send(BodyEvent::FullscreenChanged {
            fullscreen: self.fullscreen,
        });
    }

    fn obey(&mut self, event_loop: &ActiveEventLoop, command: BrainCommand) {
        match command {
            BrainCommand::Say {
                text,
                mood,
                sticky,
                sound,
                id,
            } => {
                if sticky {
                    if id.is_some() && id == self.showing_id() {
                        return;
                    }
                    self.make_way(sound);
                }
                self.brain.queue(Item::Say {
                    text: clip(&text, MAX_TEXT),
                    sticky,
                    mood,
                    sound,
                    id,
                });
                self.apply_mood(Instant::now());
            }
            BrainCommand::AskConfirm {
                request_id,
                text,
                yes_label,
                no_label,
            } => self.brain.queue(Item::Confirm {
                request_id,
                text: clip(&text, MAX_TEXT),
                yes: clip(&yes_label, MAX_LABEL),
                no: clip(&no_label, MAX_LABEL),
            }),
            BrainCommand::SetMood { mood } => {
                self.mood = mood.into();
                // Quietly: whatever changed it came with its own sound.
                self.shown_mood = self.mood;
                self.apply_mood(Instant::now());
            }
            BrainCommand::ShowIcon { icon, tooltip, url } => {
                self.show_icon(icon, clip(&tooltip, MAX_TEXT), url)
            }
            BrainCommand::ClearIcon { icon } => self.clear_icon(icon),
            BrainCommand::SetQuiet { quiet } => self.set_stand_down(quiet),
            BrainCommand::Focus { seconds_left } => self.set_focus(seconds_left),
            BrainCommand::Prompt { request_id, hint } => {
                // The keyboard is only ever taken on the user's say-so.
                if self.brain.just_approved(&request_id) {
                    self.open_input(event_loop, &clip(&hint, MAX_HINT));
                } else {
                    log!("not opening the input box: nobody asked for it");
                }
            }
            BrainCommand::Nudge { text } => self.start_visit(clip(&text, MAX_TEXT)),
            BrainCommand::Mail { waiting, chime } => {
                self.mail = waiting;
                // Told while he was on his way over: nothing left to come for.
                if !waiting {
                    self.end_visit();
                }
                self.apply_mood(Instant::now());
                if chime {
                    self.beep(Cue::Mail);
                }
            }
            BrainCommand::Corner {
                cubes,
                plant,
                kept,
                painting,
                show,
            } => {
                let stands = Stands {
                    cubes,
                    plant,
                    kept,
                    painting,
                    crew: Vec::new(),
                };
                self.corner.tell(stands, show, Instant::now());
            }
            BrainCommand::Crew { members } => self.corner.crew(members),
            BrainCommand::RunAction { request_id, action } => self.run_action(request_id, action),
            BrainCommand::Perform {
                activity,
                place,
                line,
                asked,
            } => {
                let line = line.map(|l| clip(&l, MAX_TEXT));
                self.start_activity(activity, place, line, true, asked);
            }
        }
    }

    /// A line that must be read: bring him back from the tray, and clear away
    /// anything that was only passing.
    fn make_way(&mut self, sound: Option<SoundName>) {
        if self.user_hidden {
            self.user_hidden = false;
            self.apply_visibility();
        }
        let passing = self
            .bubble
            .as_ref()
            .is_some_and(|b| b.item.as_ref().is_none_or(|i| i.kind() == Kind::Remark));
        if passing {
            self.close_bubble();
        }
        // Behind a fullscreen window the bubble waits, but the sound doesn't.
        if self.hidden
            && let Some(name) = sound
        {
            self.play(name, true);
        }
    }

    fn showing_id(&self) -> Option<String> {
        match self.bubble.as_ref().and_then(|b| b.item.as_ref()) {
            Some(Item::Say { id, .. }) => id.clone(),
            _ => None,
        }
    }

    /// Something typed. All of it is the brain's to understand.
    pub(super) fn on_typed(&mut self, event_loop: &ActiveEventLoop, typed: &str) {
        let typed = typed.trim();
        if typed.is_empty() {
            return;
        }
        if !self.brain.online
            && let Some(quiet) = policy::while_away(typed)
        {
            // Not queued: it would be stale, or undo a later change.
            self.stand_down_aloud(event_loop, quiet);
            return;
        }
        if !self.brain.linked() {
            self.say(event_loop, lines::NO_BRAIN, true);
            self.beep(Cue::Own(Sound::Hmm));
            return;
        }
        self.brain.send(BodyEvent::UserText {
            text: typed.to_string(),
            age_seconds: 0,
        });
        self.brain.typed_at = Some(Instant::now());
        if self.brain.online {
            if let Some(robot) = self.robot.as_mut() {
                robot
                    .animator
                    .react(Instant::now(), Expression::Thinking, FACE / 2);
            }
        } else {
            self.say(event_loop, lines::OFFLINE, true);
            self.beep(Cue::Own(Sound::Hmm));
        }
    }

    /// Clicked with nothing to dismiss. The brain finds the words; without it,
    /// a face and a chirp.
    pub(super) fn poke(&mut self) {
        if self.brain.online {
            self.brain.send(BodyEvent::RobotClicked);
            return;
        }
        if let Some(robot) = self.robot.as_mut() {
            robot
                .animator
                .react(Instant::now(), Expression::Pleased, FACE / 2);
        }
        self.beep(Cue::Own(Sound::Chirp));
    }

    // ---- stand down ------------------------------------------------------------

    /// Silence everything but the user's reminders until switched off again.
    pub(super) fn set_stand_down(&mut self, on: bool) {
        if self.config.stand_down == on {
            return;
        }
        self.config.stand_down = on;
        if let Err(e) = config::save_stand_down(&self.config_path, on) {
            log!("couldn't save {}: {e}", self.config_path.display());
        }
    }

    /// Switched here rather than by the brain: say so, and let the brain know.
    fn stand_down_aloud(&mut self, event_loop: &ActiveEventLoop, on: bool) {
        if on {
            // Said first, so its sound isn't silenced by what it announces.
            self.say(event_loop, lines::STAND_DOWN, true);
            self.beep(Cue::Own(Sound::Sleepy));
        }
        self.set_stand_down(on);
        self.brain.send(BodyEvent::QuietChanged { quiet: on });
        if !on {
            self.say(event_loop, lines::WAKE_UP, true);
            self.beep(Cue::Own(Sound::Rise));
        }
    }

    pub(super) fn toggle_stand_down(&mut self, event_loop: &ActiveEventLoop) {
        self.stand_down_aloud(event_loop, !self.config.stand_down);
    }

    // ---- the bubble ----------------------------------------------------------

    /// Nothing is in the way of a new bubble.
    fn can_show(&self) -> bool {
        self.robot.is_some()
            && !self.hidden
            && self.bubble.is_none()
            && self.input.is_none()
            && self.menu.is_none()
            && !self.flying()
            && !self.sleeping()
            && !self.waking(Instant::now())
    }

    /// His step aside is over: open the line he was holding, or give it back to the queue.
    pub(super) fn release_after_move(&mut self, event_loop: &ActiveEventLoop) {
        let Some(item) = self.ring_after_move.take() else {
            return;
        };
        match release_after_move(self.can_show()) {
            Release::Present => self.present_item(event_loop, item),
            Release::PutBack => self.brain.put_back(item),
        }
    }

    /// Put up the first waiting thing that may be shown now.
    pub(super) fn show_waiting(&mut self, event_loop: &ActiveEventLoop) {
        if self.brain.waiting.is_empty() {
            return;
        }
        let free = self.can_show() && self.ring_after_move.is_none();
        let silenced = self.silenced();
        let replying = self.brain.replying();
        let mut index = 0;
        let now = Instant::now();
        while let Some((item, since, retry)) = self.brain.waiting.get(index) {
            if !retry_due(*retry, now) {
                index += 1;
                continue;
            }
            let moment = Moment {
                silenced,
                replying,
                free,
                age: since.elapsed(),
            };
            match policy::verdict(item.kind(), moment) {
                Verdict::Hold => index += 1,
                Verdict::Drop => {
                    self.brain.waiting.remove(index);
                }
                Verdict::Show => {
                    if let Some((item, ..)) = self.brain.waiting.remove(index) {
                        self.show_item(event_loop, item);
                    }
                    return;
                }
            }
        }
    }

    fn show_item(&mut self, event_loop: &ActiveEventLoop, item: Item) {
        if item.kind() != Kind::Remark {
            self.stop_activity(Outcome::Interrupted);
        }
        // A line that stays must not sit over his work: step beside it first.
        if matches!(item, Item::Say { sticky: true, .. })
            && let Some(spot) = self.reminder_step_aside()
        {
            self.cancel_reflex_move();
            self.run_to(
                Instant::now(),
                Some(spot),
                Speed::Run,
                (Expression::Idle, Duration::ZERO),
                false,
            );
            if self.reflex_move.is_some() {
                self.ring_after_move = Some(item);
                return;
            }
        }
        self.present_item(event_loop, item);
    }

    pub(super) fn present_item(&mut self, event_loop: &ActiveEventLoop, item: Item) {
        match &item {
            Item::Say { text, .. } => self.say(event_loop, text, true),
            Item::Confirm { text, yes, no, .. } => {
                self.say_with(event_loop, text, true, &[yes, no])
            }
            Item::Close { offer, .. } => {
                let text = format!("Close {}? Your call.", offer.name);
                self.say_with(event_loop, &text, true, &BUTTONS);
            }
        }
        let Some(bubble) = self.bubble.as_mut() else {
            // A line that stays is not lost: it goes back, to be tried again calmly.
            let now = Instant::now();
            if self.brain.log_failure_now(now) {
                log!("couldn't show what the brain sent: trying again in a few seconds");
            }
            return self.brain.put_back_later(item, now);
        };
        match item.kind() {
            Kind::Sticky => bubble.life.pin(),
            Kind::Question => bubble.life = Lifetime::lasting(Instant::now(), QUESTION_STAYS),
            Kind::Remark => {}
        }
        // A reminder (a line that stays until clicked) gets a salute.
        if item.kind() == Kind::Sticky {
            self.gesture(Move::Salute, Side::Left, false);
        }
        match &item {
            Item::Say {
                mood,
                sound,
                sticky,
                ..
            } => {
                if let (Some(robot), face) = (self.robot.as_mut(), (*mood).into())
                    && face != Expression::Idle
                {
                    robot.animator.react(Instant::now(), face, FACE);
                }
                if let Some(name) = *sound {
                    self.play(name, *sticky || self.brain.replying());
                }
            }
            Item::Confirm { .. } | Item::Close { .. } => self.beep(Cue::Own(Sound::Hmm)),
        }
        if let Some(bubble) = self.bubble.as_mut() {
            bubble.item = Some(item);
        }
        self.apply_mood(Instant::now());
    }

    /// `urgent` gets through quiet hours, as the text does.
    fn play(&self, name: SoundName, urgent: bool) {
        if self.config.sound_enabled && (urgent || !(self.silenced() || self.hidden)) {
            self.sound.play(match name {
                SoundName::Chirp => Sound::Chirp,
                SoundName::Rise => Sound::Rise,
                SoundName::Fall => Sound::Fall,
                SoundName::Whirr => Sound::Whirr,
                SoundName::Hmm => Sound::Hmm,
                SoundName::Trill => Sound::Trill,
                SoundName::Sleepy => Sound::Sleepy,
                SoundName::Whoosh => Sound::Whoosh,
                SoundName::Static => Sound::Static,
                SoundName::Boing => Sound::Boing,
            });
        }
    }

    pub(super) fn showing_sticky(&self) -> bool {
        self.bubble
            .as_ref()
            .and_then(|b| b.item.as_ref())
            .is_some_and(|i| i.kind() == Kind::Sticky)
    }

    pub(super) fn showing_question(&self) -> bool {
        self.bubble
            .as_ref()
            .and_then(|b| b.item.as_ref())
            .is_some_and(|i| i.kind() == Kind::Question)
    }

    /// A click inside a bubble the brain filled.
    pub(super) fn click_brain_bubble(&mut self, button: MouseButton) {
        if !self.showing_question() {
            // Read and acknowledged.
            let id = self.showing_id();
            self.brain.send(BodyEvent::BubbleClicked { id });
            let item = self.bubble.as_mut().and_then(|b| b.item.take());
            if item.is_some_and(|i| i.kind() == Kind::Sticky) {
                self.close_bubble();
                self.apply_mood(Instant::now());
            } else if let Some(bubble) = self.bubble.as_mut() {
                bubble.life.pin();
            }
            return;
        }
        // Only one of its buttons is an answer.
        let Some(bubble) = self.bubble.as_ref() else {
            return;
        };
        if button != MouseButton::Left {
            return;
        }
        let scale = bubble.overlay.window.scale_factor() as f32;
        let at = (bubble.cursor.0 as f32, bubble.cursor.1 as f32);
        let chosen = bubble
            .layout
            .button_at(at, bubble.placement.tail_right, scale);
        if let Some(chosen) = chosen {
            self.settle_question(chosen == 0);
        }
    }

    /// The robot was clicked while a question or a sticky line was up: that
    /// dismisses it. False if there was neither.
    pub(super) fn dismiss_brain_bubble(&mut self) -> bool {
        let kind = self.bubble.as_ref().and_then(|b| b.item.as_ref());
        match kind.map(Item::kind) {
            Some(Kind::Question) => self.settle_question(false),
            Some(Kind::Sticky) => {
                let id = self.showing_id();
                self.brain.send(BodyEvent::BubbleClicked { id });
                if let Some(bubble) = self.bubble.as_mut() {
                    bubble.item = None;
                }
                self.close_bubble();
                self.apply_mood(Instant::now());
            }
            Some(Kind::Remark) | None => return false,
        }
        true
    }

    /// The bubble's time is up. An unanswered question counts as a no.
    pub(super) fn expire_bubble(&mut self) {
        if self.showing_question() {
            self.settle_question(false);
        } else {
            self.close_bubble();
        }
    }

    fn settle_question(&mut self, yes: bool) {
        let item = self.bubble.as_mut().and_then(|b| b.item.take());
        self.close_bubble();
        match item {
            Some(Item::Confirm { request_id, .. }) => {
                if yes {
                    self.brain.approved = Some((request_id.clone(), Instant::now()));
                }
                self.brain
                    .send(BodyEvent::ConfirmAnswer { request_id, yes });
            }
            Some(Item::Close { request_id, offer }) => {
                if yes {
                    self.begin_close(request_id, offer);
                } else {
                    self.brain.result(request_id, false, Some("you said no"));
                }
            }
            Some(Item::Say { .. }) | None => {}
        }
    }

    // ---- actions -------------------------------------------------------------

    fn run_action(&mut self, request_id: String, action: Action) {
        match action {
            Action::OpenUrl { url } => {
                if !open::safe_url(&url) {
                    let why = "only http, https and mailto links are opened";
                    self.brain.result(request_id, false, Some(why));
                } else if open::is_panel(&url, &self.config.brain_url) {
                    open::launch_panel(url, self.launched(request_id));
                } else {
                    self.launch("xdg-open", url, request_id);
                }
            }
            Action::OpenApp { app } => match open::find_app(&app, &open::data_dirs()) {
                Some(found) => self.launch("gtk-launch", found.id, request_id),
                None => {
                    let why = format!("nothing installed is called {app}");
                    self.brain.result(request_id, false, Some(&why));
                }
            },
            Action::CloseApp { app } => self.close_by_name(request_id, &app),
            Action::CloseWindow { window_id } => self.close_for_brain(request_id, window_id),
        }
    }

    fn launch(&self, program: &'static str, argument: String, request_id: String) {
        open::launch(program, argument, self.launched(request_id));
    }

    /// Tells the brain how a launch went.
    fn launched(&self, request_id: String) -> impl FnOnce(Result<(), String>) + Send + 'static {
        let link = self.brain.link.clone();
        move |outcome| {
            if let Err(e) = &outcome {
                log!("{e}");
            }
            if let Some(link) = link {
                link.send(BodyEvent::ActionResult {
                    request_id,
                    ok: outcome.is_ok(),
                    detail: outcome.err(),
                });
            }
        }
    }

    /// Never without the user's yes: either the one just given for this request,
    /// or one asked for here and now.
    fn close_for_brain(&mut self, request_id: String, window: u32) {
        let busy = self.flying()
            || self.closing.is_some()
            || self.brain.closing_pending()
            || self
                .bubble
                .as_ref()
                .is_some_and(|b| matches!(b.item, Some(Item::Close { .. })));
        if busy {
            let why = "busy with another window";
            return self.brain.result(request_id, false, Some(why));
        }
        let offer = match self.closable(window) {
            Ok(offer) => offer,
            Err(why) => return self.brain.result(request_id, false, Some(why)),
        };
        if self.brain.just_approved(&request_id) {
            self.begin_close(request_id, offer);
        } else {
            self.brain.queue(Item::Close { request_id, offer });
        }
    }

    /// Find a window of the app they named, then go through the usual asking.
    fn close_by_name(&mut self, request_id: String, wanted: &str) {
        let Ok(scan) = Reader::open(self.config.never_flag.clone()).and_then(|r| r.scan()) else {
            let why = "couldn't look at the windows";
            return self.brain.result(request_id, false, Some(why));
        };
        let installed = open::find_app(wanted, &open::data_dirs());
        match window_of(&scan.windows, wanted, installed.as_ref()) {
            Some(window) => self.close_for_brain(request_id, window),
            None => {
                let why = match installed {
                    Some(app) => format!(
                        "I can't see a {} window. If it's open, it's out of my reach: close it yourself",
                        app.name
                    ),
                    None => format!("I see no window called {wanted}"),
                };
                self.brain.result(request_id, false, Some(&why));
            }
        }
    }

    /// Whether `app` has a window besides `closed`. A failed look counts as no.
    pub(super) fn more_windows(&self, app: &str, closed: u32) -> bool {
        Reader::open(self.config.never_flag.clone())
            .and_then(|r| r.scan())
            .is_ok_and(|scan| another_window(&scan.windows, app, closed))
    }

    /// The window, if it's one that may be closed at all.
    fn closable(&self, window: u32) -> Result<Offer, &'static str> {
        let scan = Reader::open(self.config.never_flag.clone())
            .and_then(|r| r.scan())
            .map_err(|_| "couldn't look at the windows")?;
        let found = scan
            .windows
            .iter()
            .find(|w| w.id == window)
            .ok_or("there is no such window")?;
        if let Some(why) = found.ignored {
            return Err(refusal(why));
        }
        if !found.closable {
            return Err("it doesn't take close requests");
        }
        let app = found.app();
        Ok(Offer {
            name: pretty_name(&found.class),
            window,
            windows: 1,
            minutes: 0,
            mb: scan.memory.get(&app).copied().unwrap_or(0),
            app,
        })
    }

    fn begin_close(&mut self, request_id: String, offer: Offer) {
        let (app, window) = (offer.app.clone(), offer.window);
        match self.start_close(offer) {
            Start::Flying => self.brain.closing_for = Some(request_id),
            Start::AlreadyGone => {
                let detail = if self.more_windows(&app, window) {
                    MORE_WINDOWS
                } else {
                    "it was already closed"
                };
                self.brain.result(request_id, true, Some(detail))
            }
            Start::Failed(why) => self.brain.result(request_id, false, Some(why)),
        }
    }
}

/// The newest window belonging to what was asked for, by its class.
fn window_of(windows: &[AppWindow], wanted: &str, app: Option<&open::App>) -> Option<u32> {
    let mut names = vec![wanted.to_lowercase()];
    if let Some(app) = app {
        names.push(app.id.to_lowercase());
        names.extend(app.class.as_ref().map(|c| c.to_lowercase()));
    }
    let ours = |w: &&AppWindow| {
        let class = w.class.to_lowercase();
        let short = class.rsplit('.').next().unwrap_or(&class);
        names
            .iter()
            .any(|n| *n == class || n == short || *n == w.instance.to_lowercase())
    };
    let newest = || windows.iter().rev().filter(ours);
    newest()
        .find(|w| w.ignored.is_none() && w.closable)
        .or_else(|| newest().next())
        .map(|w| w.id)
}

fn another_window(windows: &[AppWindow], app: &str, closed: u32) -> bool {
    windows
        .iter()
        .any(|w| w.id != closed && w.ignored.is_none() && w.app() == app)
}

/// The reason a window is left alone, as something to say.
fn refusal(label: &str) -> &'static str {
    match label {
        "Skipper itself" => "that's me. I'm not closing myself",
        "desktop" => "that's part of the desktop. It stays",
        "never_flag" => "that one is on your leave-alone list",
        _ => "that isn't a window I can close",
    }
}

/// At most `max` characters, with nothing the font can't be asked to draw.
fn clip(text: &str, max: usize) -> String {
    text.chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .take(max)
        .collect()
}

/// Wait this long before trying a bubble that would not open again.
const RETRY: Duration = Duration::from_secs(3);
/// Log a failing bubble at most this often.
const FAILURE_LOG: Duration = Duration::from_secs(60);

/// Whether a queued item may be tried now.
fn retry_due(not_before: Option<Instant>, now: Instant) -> bool {
    not_before.is_none_or(|t| now >= t)
}

/// What to do with a line held while he stepped aside.
#[derive(Debug, PartialEq, Eq)]
enum Release {
    Present,
    PutBack,
}

/// Present it only if a bubble could open now; otherwise it rejoins the queue.
fn release_after_move(can_show: bool) -> Release {
    if can_show {
        Release::Present
    } else {
        Release::PutBack
    }
}

#[cfg(test)]
mod release_tests {
    use super::*;

    #[test]
    fn a_failed_item_waits_then_shows() {
        let now = Instant::now();
        assert!(retry_due(None, now));
        let later = now + RETRY;
        assert!(!retry_due(Some(later), now));
        assert!(!retry_due(Some(later), later - Duration::from_millis(1)));
        assert!(retry_due(Some(later), later));
    }

    #[test]
    fn a_held_line_is_presented_only_when_a_bubble_can_open() {
        assert_eq!(release_after_move(true), Release::Present);
        assert_eq!(release_after_move(false), Release::PutBack);
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn a_window_is_matched_by_what_the_app_calls_itself() {
        let window = |id, class: &str| AppWindow {
            id,
            class: class.into(),
            ..Default::default()
        };
        let windows = [
            window(1, "Brave-browser"),
            window(2, "org.gnome.Calculator"),
        ];
        let brave = open::App {
            id: "brave_brave".into(),
            name: "Brave Web Browser".into(),
            class: Some("brave-browser".into()),
        };
        assert_eq!(window_of(&windows, "brave", Some(&brave)), Some(1));
        assert_eq!(window_of(&windows, "calculator", None), Some(2));
        assert_eq!(window_of(&windows, "firefox", None), None);
    }

    fn window(id: u32, ignored: Option<&'static str>) -> AppWindow {
        AppWindow {
            id,
            class: "Gimp".into(),
            ignored,
            closable: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_popup_does_not_stand_in_for_the_app() {
        let popup = window(2, Some("not a main window"));
        let windows = [window(1, None), popup.clone()];
        assert_eq!(window_of(&windows, "gimp", None), Some(1));
        // Nothing better: pick it, so the refusal can say why.
        assert_eq!(window_of(&[popup], "gimp", None), Some(2));
    }

    #[test]
    fn closing_one_window_of_several_leaves_the_app_open() {
        let windows = [window(1, None), window(2, None)];
        assert!(another_window(&windows, "gimp", 2));
        assert!(!another_window(&windows[1..], "gimp", 2));
        let popup = [window(3, Some("not a main window"))];
        assert!(!another_window(&popup, "gimp", 2));
    }

    #[test]
    fn a_refusal_is_a_sentence_not_a_label() {
        assert_eq!(
            refusal("never_flag"),
            "that one is on your leave-alone list"
        );
        for label in ["Skipper itself", "desktop", "not a main window"] {
            assert_ne!(refusal(label), label);
        }
    }
}
