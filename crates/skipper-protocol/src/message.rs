//! The messages. Change a name or a field's meaning and `PROTOCOL_VERSION` goes up.

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 8;

/// Where both ends find the shared token: this keyring entry, or the variable.
pub const TOKEN_SERVICE: &str = "skipper";
pub const TOKEN_USER: &str = "brain-token";
pub const TOKEN_ENV: &str = "SKIPPER_TOKEN";
/// `ActionResult` detail of a close that worked but left the app with another window.
pub const MORE_WINDOWS: &str = "one window of it is still open";

/// One message as it travels. The receiver decides what to do about another version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope<T> {
    pub protocol_version: u32,
    #[serde(flatten)]
    pub message: T,
}

impl<T> Envelope<T> {
    /// `message`, stamped with the version this build speaks.
    pub fn new(message: T) -> Envelope<T> {
        Envelope {
            protocol_version: PROTOCOL_VERSION,
            message,
        }
    }
}

/// Body to brain: what happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BodyEvent {
    /// First message on a connection. The version is in the envelope.
    Hello {
        body_id: String,
        device: DeviceKind,
    },
    /// Typed into the input box, as typed. `age_seconds` is how long it waited
    /// for the brain, so "in 5 minutes" still counts from when it was typed.
    UserText {
        text: String,
        #[serde(default)]
        age_seconds: u64,
    },
    /// The answer to an `ask_confirm`.
    ConfirmAnswer {
        request_id: String,
        yes: bool,
    },
    /// `id` is the clicked `say`'s, if it had one.
    BubbleClicked {
        #[serde(default)]
        id: Option<String>,
    },
    RobotClicked,
    /// At the keyboard, and for how long without a real break.
    UserActive {
        seconds: u64,
        /// Since the last key press or mouse movement: under a minute.
        #[serde(default)]
        idle_seconds: u64,
    },
    /// At the keys again after a real break, with what they seem to be working on.
    Back {
        #[serde(default)]
        work: Work,
    },
    /// No input for this long.
    UserIdle {
        seconds: u64,
    },
    /// An app window has sat unused.
    AppIdle {
        window_id: u32,
        wm_class: String,
        title: String,
        /// Not every window says which process it belongs to.
        pid: Option<u32>,
        idle_minutes: u64,
        memory_mb: u64,
        /// How many windows the app has; `window_id` is the one used last.
        #[serde(default)]
        windows: u32,
    },
    /// Time at the screen since the last of these, by app.
    Usage {
        spans: Vec<AppTime>,
        /// The app in front right now, by name. None: nobody there, or he can't tell.
        #[serde(default)]
        front: Option<String>,
    },
    AppClosed {
        window_id: u32,
        wm_class: String,
    },
    /// Stand down was switched on or off on this device (also sent on connect).
    QuietChanged {
        quiet: bool,
    },
    /// The robot has just started (not a reconnect), with what the user seems
    /// to be working on.
    Awake {
        #[serde(default)]
        work: Work,
    },
    FullscreenChanged {
        fullscreen: bool,
    },
    /// How a `run_action` went.
    ActionResult {
        request_id: String,
        ok: bool,
        detail: Option<String>,
    },
    /// A `perform` has finished, one way or another.
    ActivityEnded {
        /// The id the brain asked for.
        activity: String,
        outcome: Outcome,
    },
    /// Something the robot did by himself, on the spot, that the brain may
    /// want to remark on.
    Reflex {
        kind: ReflexKind,
    },
}

/// Time one app was in front during one hour, with the user there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppTime {
    /// When the hour began, seconds since 1970.
    pub hour: i64,
    /// By name, never a window title. Empty when the body can't tell.
    pub app: String,
    pub millis: u64,
    /// Times the user switched to it from another app.
    #[serde(default)]
    pub switches: u32,
}

/// What the user seems to be busy with, as far as the body can tell.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    /// The git repo touched most recently.
    #[serde(default)]
    pub repo: Option<Repo>,
    /// The app in front, by name. Never a window title.
    #[serde(default)]
    pub app: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    /// The folder's name.
    pub name: String,
    /// None when no branch is checked out.
    #[serde(default)]
    pub branch: Option<String>,
    /// Subject line of the latest commit.
    #[serde(default)]
    pub last_commit: Option<String>,
    /// Since anything in its `.git` last changed.
    #[serde(default)]
    pub minutes_ago: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Laptop,
    Phone,
}

/// Brain to body: what to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BrainCommand {
    Say {
        text: String,
        mood: Mood,
        /// Stays until clicked.
        sticky: bool,
        /// None = silent.
        sound: Option<SoundName>,
        /// Echoed by `bubble_clicked`.
        #[serde(default)]
        id: Option<String>,
    },
    SetMood {
        mood: Mood,
    },
    /// A question with two buttons; answered with `confirm_answer`.
    AskConfirm {
        request_id: String,
        text: String,
        yes_label: String,
        no_label: String,
    },
    ShowIcon {
        icon: IconKind,
        tooltip: String,
        /// Opened when the icon is clicked.
        url: Option<String>,
    },
    ClearIcon {
        icon: IconKind,
    },
    /// Do something on this device; answered with `action_result`.
    RunAction {
        request_id: String,
        action: Action,
    },
    SetQuiet {
        quiet: bool,
    },
    /// A focus session is on, with this long left. 0 = it's over.
    Focus {
        seconds_left: u64,
    },
    /// Open the input box, showing `hint`. Only obeyed right after the user said
    /// yes to `request_id`: nothing else may take the keyboard.
    Prompt {
        request_id: String,
        hint: String,
    },
    /// Whether unread mail is waiting to be told about. `chime` marks an arrival.
    Mail {
        waiting: bool,
        chime: bool,
    },
    /// Come and tap the user: mail has gone unseen. `text` is said on arrival.
    Nudge {
        text: String,
    },
    /// What stands in his corner, all of it, each time any of it changes.
    Corner {
        /// One for each task finished today, oldest first. True: the main one.
        #[serde(default)]
        cubes: Vec<bool>,
        /// How far the plant has grown: 0, a seed, to 4, in flower.
        #[serde(default)]
        plant: u8,
        /// Things in the crate.
        #[serde(default)]
        kept: u32,
        /// Minutes of focus from Monday to Sunday, once he has painted them. Else empty.
        #[serde(default)]
        painting: Vec<u32>,
        /// Show it for a moment even where a window covers its place.
        #[serde(default)]
        show: bool,
    },
    /// The crew beside his corner, all of it, each time any of it changes. Empty: nobody.
    Crew {
        #[serde(default)]
        members: Vec<Hand>,
    },
    /// Go and do a named activity; answered with `activity_ended`.
    Perform {
        /// An activity id such as `sweep_dust`. The body skips ids it doesn't know.
        activity: String,
        /// Where to do it.
        place: Place,
        /// Said while doing it, if given.
        #[serde(default)]
        line: Option<String>,
        /// It answers something the user just did, so quiet hours don't stop it.
        #[serde(default)]
        asked: bool,
    },
}

/// Where an activity happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Right where he is.
    Here,
    /// Anywhere on the screen outside the work zone.
    Anywhere,
    /// Along a screen edge.
    Edge,
    /// In a screen corner.
    Corner,
    /// His usual corner.
    Home,
    /// Close to the mouse pointer.
    NearPointer,
    /// Close to the window being worked in, but never in front of it.
    NearWork,
    /// Along the bottom of the screen.
    Bottom,
}

/// How an activity ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Ran to the end.
    Done,
    /// Cut short by something that mattered more.
    Interrupted,
    /// Never started: quiet hours, an unknown id, no room.
    Skipped,
    /// Started and went wrong.
    Failed,
}

/// What the robot did on his own, as told in `reflex`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflexKind {
    Dragged,
    Dropped,
    Poked,
    Fled,
    Followed,
    WavedHello,
    WavedGoodbye,
    Flinched,
}

/// One of the crew as it stands there: `thinking` is at work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hand {
    pub paint: Paint,
    pub mood: Mood,
    #[serde(default)]
    pub duty: Duty,
}

/// What a member of the crew is there for, shown as the badge on their chest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Duty {
    Research,
    CatchUp,
    Fix,
    /// More than one of these.
    #[default]
    Several,
}

/// What a member of the crew is painted. Yellow is Skipper's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paint {
    Blue,
    Green,
    Red,
    Violet,
    Orange,
    Silver,
}

/// The robot's lasting moods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    Idle,
    Alert,
    Pleased,
    Annoyed,
    Sleeping,
    Thinking,
}

/// The sounds a body can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundName {
    Chirp,
    Rise,
    Fall,
    Whirr,
    Hmm,
    Trill,
    Sleepy,
    Whoosh,
    Static,
    Boing,
}

/// A small badge by the robot. One of each kind at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconKind {
    Mail,
    MailBill,
    MailParcel,
    MailSecurity,
    MailCalendar,
    Note,
    Idea,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Ask a window to close. Never a kill.
    CloseWindow {
        window_id: u32,
    },
    OpenUrl {
        url: String,
    },
    OpenApp {
        app: String,
    },
    /// Close an app by name. The body asks the user first, always.
    CloseApp {
        app: String,
    },
}
