//! Animation state. Pure: time comes in from outside, so it can be unit-tested.

/// Everything the renderer needs to know about how Skipper looks right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// 1.0 = eyes fully open, 0.0 = closed.
    pub eye_open: f32,
    /// Vertical offset in logical px (+ = down).
    pub bob: f32,
    /// Pupil/gaze offset, each axis in -1.0..=1.0.
    pub look: (f32, f32),
}

impl Pose {
    pub fn rest() -> Pose {
        Pose { eye_open: 1.0, bob: 0.0, look: (0.0, 0.0) }
    }
}
