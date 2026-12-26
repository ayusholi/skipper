//! The yard: a see-through window beside him for what stands or flies there while he is at
//! something. It takes no clicks, stays where it is when he moves, and goes when he is done.

use winit::dpi::PhysicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::platform::x11::WindowType;
use winit::window::WindowId;

use crate::render::animation::Facing;
use crate::render::figure::{FLOOR, MIDDLE};
use crate::render::gear::{Placed, Spot, draw_yard};
use crate::render::robot::INSET;
use crate::window::Overlay;
use crate::window::geometry::Rect;

use super::{App, Error};

/// How far it reaches from the spot he stands on, logical px.
pub(crate) const BEHIND: f32 = 60.0;
pub(crate) const AHEAD: f32 = 250.0;
pub(crate) const ABOVE: f32 = 150.0;
pub(crate) const BELOW: f32 = 6.0;
/// Half of him, and the arm he has out.
const HIMSELF: f32 = 60.0;

#[derive(Default)]
pub(super) struct Yard {
    /// Where he stood when the first thing was put there, screen px, and which way is ahead.
    floor: Option<((i32, i32), Facing)>,
    overlay: Option<Overlay>,
    drawn: Vec<Placed>,
    /// Its window couldn't be made; don't keep trying.
    failed: bool,
}

impl Yard {
    pub(super) fn is(&self, id: WindowId) -> bool {
        self.overlay.as_ref().is_some_and(|o| o.window.id() == id)
    }

    /// Where his things are, clear of himself, screen px.
    pub(super) fn things(&self, scale: f32) -> Option<Rect> {
        let (floor, ahead) = self.floor?;
        let yard = around(floor, ahead, scale);
        let clear = ((BEHIND + HIMSELF) * scale).round() as i32;
        let x = match ahead {
            Facing::Left => yard.x,
            Facing::Right => yard.x + clear,
        };
        Some(Rect::new(x, yard.y, yard.w - clear, yard.h))
    }

    pub(super) fn close(&mut self) {
        self.floor = None;
        self.overlay = None;
        self.drawn.clear();
    }
}

/// The floor under the middle of him, his window's top left being `at`.
fn floor_under(at: (i32, i32), scale: f32) -> (i32, i32) {
    let px = |v: f32| (v * scale).round() as i32;
    (at.0 + px(INSET.0 + MIDDLE), at.1 + px(INSET.1 + FLOOR))
}

/// All of the yard round `floor`, screen px.
fn around(floor: (i32, i32), ahead: Facing, scale: f32) -> Rect {
    let px = |v: f32| (v * scale).round() as i32;
    let left = if ahead == Facing::Left { AHEAD } else { BEHIND };
    let (x, y) = (floor.0 - px(left), floor.1 - px(ABOVE));
    Rect::new(x, y, px(BEHIND + AHEAD), px(ABOVE + BELOW))
}

/// Which way there is room for a yard when his window is at `at`: toward the middle of the
/// screen, or away from it if one of `taken` is there. None if there's none.
pub(super) fn room_ahead(at: (i32, i32), area: Rect, taken: &[Rect], scale: f32) -> Option<Facing> {
    let floor = floor_under(at, scale);
    let inward = if floor.0 < area.x + area.w / 2 {
        [Facing::Right, Facing::Left]
    } else {
        [Facing::Left, Facing::Right]
    };
    inward.into_iter().find(|&way| {
        let yard = around(floor, way, scale);
        let fits = match way {
            Facing::Left => yard.x >= area.x,
            Facing::Right => yard.x + yard.w <= area.x + area.w,
        };
        fits && !taken.iter().any(|t| t.intersects(&yard))
    })
}

impl App {
    /// Shows the things that are beside him now. Once a frame, after the activity.
    pub(super) fn sync_yard(&mut self, event_loop: &ActiveEventLoop) {
        let Some(run) = &self.running else {
            if self.yard.floor.is_some() {
                self.yard.close();
                self.follow_robot();
            }
            return;
        };
        let out: Vec<Placed> = run.beside().collect();
        if self.yard.failed || (out.is_empty() && self.yard.floor.is_none()) {
            return;
        }
        let ahead = run.ahead();
        let opens = self.yard.floor.is_none();
        if let Err(e) = self.draw_things(event_loop, out, ahead) {
            log!("couldn't show the things beside him: {e}");
            self.yard.close();
            self.yard.failed = true;
        }
        if opens {
            // What he is saying makes way.
            self.follow_robot();
        }
    }

    fn draw_things(
        &mut self,
        event_loop: &ActiveEventLoop,
        out: Vec<Placed>,
        ahead: Facing,
    ) -> Result<(), Error> {
        let scale = self.scale();
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return Ok(());
        };
        let start = || (floor_under(robot.at, scale), ahead);
        let (floor, ahead) = *self.yard.floor.get_or_insert_with(start);
        let same = self.yard.drawn.len() == out.len()
            && (self.yard.drawn.iter().zip(&out)).all(|(a, b)| a.key(scale) == b.key(scale));
        if self.yard.overlay.is_some() && same {
            return Ok(());
        }
        let place = around(floor, ahead, scale);
        let overlay = match &mut self.yard.overlay {
            Some(overlay) => overlay,
            none => {
                let px = PhysicalSize::new(place.w as u32, place.h as u32).into();
                let title = "Skipper yard";
                let new = Overlay::create(event_loop, x11, title, px, WindowType::Utility)?;
                x11.click_through(new.xid());
                new.show(place.x, place.y);
                none.insert(new)
            }
        };
        let foot = (
            (floor.0 - place.x) as f32 / scale,
            (floor.1 - place.y) as f32 / scale,
        );
        draw_yard(&mut overlay.pixmap, &out, foot, scale);
        overlay.window.request_redraw();
        self.yard.drawn = out;
        Ok(())
    }

    pub(super) fn paint_yard(&mut self) {
        if let (Some(overlay), Some(x11)) = (&mut self.yard.overlay, &self.x11) {
            overlay.present(x11);
        }
    }
}

/// What of `gear` is on the yard.
pub(super) fn beside(gear: &[Placed]) -> impl Iterator<Item = Placed> {
    gear.iter().copied().filter(|p| p.at == Spot::Yard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_toward_the_middle_and_keeps_off_the_work() {
        let area = Rect::new(0, 0, 1920, 1080);
        let (home, left) = ((1744, 924), (0, 924));
        assert_eq!(room_ahead(home, area, &[], 1.0), Some(Facing::Left));
        assert_eq!(room_ahead(left, area, &[], 1.0), Some(Facing::Right));
        // Work beside him: the other way, if there's room there.
        let work = Rect::new(1100, 100, 500, 900);
        let mid = (1620, 924);
        assert_eq!(room_ahead(mid, area, &[work], 1.0), None);
        let mid = (900, 924);
        assert_eq!(room_ahead(mid, area, &[work], 1.0), Some(Facing::Left));
        // All of it stands on his floor, whichever way it opens.
        for (way, scale) in [(Facing::Left, 1.0), (Facing::Right, 2.0)] {
            let floor = floor_under(home, scale);
            let yard = around(floor, way, scale);
            assert!(yard.contains_point(floor), "{way:?}");
            assert_eq!(yard.w, (310.0 * scale) as i32);
            // What he says can go on his other side.
            let open = Yard {
                floor: Some((floor, way)),
                ..Yard::default()
            };
            let things = open.things(scale).unwrap();
            let gap = match way {
                Facing::Left => floor.0 - (things.x + things.w),
                Facing::Right => things.x - floor.0,
            };
            assert_eq!(gap, (HIMSELF * scale) as i32, "{way:?}");
        }
    }
}
