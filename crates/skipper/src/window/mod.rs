//! X11 window setup, always-on-top, positioning and drag.

pub mod flight;
pub mod geometry;
pub mod hitbox;
mod overlay;
pub mod x11;

pub use overlay::{Overlay, start_position};
