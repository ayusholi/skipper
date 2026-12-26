//! What the body and the brain say to each other, and the text commands.
//!
//! Every message on the wire is an [`Envelope`]: the protocol version next to the
//! message's own fields, which are tagged with `type`:
//!
//! ```json
//! {"protocol_version": 6, "type": "user_text", "text": "timer 10m"}
//! ```

pub mod command;
mod message;
mod time;

pub use command::Command;
pub use message::{
    Action, AppTime, BodyEvent, BrainCommand, DeviceKind, Duty, Envelope, Hand, IconKind,
    MORE_WINDOWS, Mood, Outcome, PROTOCOL_VERSION, Paint, Place, ReflexKind, Repo, SoundName,
    TOKEN_ENV, TOKEN_SERVICE, TOKEN_USER, Work,
};
pub use time::TimeOfDay;
