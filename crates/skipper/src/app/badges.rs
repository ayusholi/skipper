//! The icons beside the robot: one little window each, at most one of a kind.

use std::time::{Duration, Instant};

use skipper_protocol::IconKind;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::platform::x11::WindowType;
use winit::window::WindowId;

use crate::open;
use crate::render::arm::Move;
use crate::render::badge::{self, CELL, POP};
use crate::window::Overlay;
use crate::window::geometry::{Rect, figure_rect, place_badges};

use super::{App, robot_area, side_toward};

const FRAME: Duration = Duration::from_millis(16);
/// From his figure to beyond a hand held out, logical px: his window's margin, and as much as a
/// bubble reaches in over what it sits beside.
const ARM: f32 = 32.0;

pub(super) struct Badge {
    kind: IconKind,
    tooltip: String,
    url: Option<String>,
    born: Instant,
    /// None while hidden, or before it has been made.
    overlay: Option<Overlay>,
    at: (i32, i32),
    /// The bounce is over and the last frame drawn.
    settled: bool,
    /// Its window couldn't be made; don't keep trying.
    failed: bool,
}

impl App {
    pub(super) fn show_icon(&mut self, kind: IconKind, tooltip: String, url: Option<String>) {
        match self.badges.iter_mut().find(|b| b.kind == kind) {
            // Same kind again: new details, and another hop to be noticed.
            Some(badge) => {
                badge.tooltip = tooltip;
                badge.url = url;
                badge.born = Instant::now();
                badge.settled = false;
            }
            None => self.badges.push(Badge {
                kind,
                tooltip,
                url,
                born: Instant::now(),
                overlay: None,
                at: (0, 0),
                settled: false,
                failed: false,
            }),
        }
    }

    pub(super) fn clear_icon(&mut self, kind: IconKind) {
        self.badges.retain(|b| b.kind != kind);
        self.follow_robot();
    }

    /// Make, move and animate the badge windows. Returns when to come back.
    pub(super) fn sync_badges(
        &mut self,
        event_loop: &ActiveEventLoop,
        now: Instant,
    ) -> Option<Instant> {
        if self.badges.is_empty() {
            return None;
        }
        if self.hidden {
            self.badges.iter_mut().for_each(|b| b.overlay = None);
            return None;
        }
        let (Some(x11), Some(robot)) = (&self.x11, &self.robot) else {
            return None;
        };
        let scale = robot.overlay.window.scale_factor() as f32;
        let cell = ((CELL.0 * scale) as i32, (CELL.1 * scale) as i32);
        let size = robot.overlay.window.inner_size();
        let body = figure_rect(
            Rect::new(
                robot.at.0,
                robot.at.1,
                size.width as i32,
                size.height as i32,
            ),
            scale,
        );
        // The column starts above whatever stands beside him.
        let floor = match self.corner.rect() {
            Some(c) if c.intersects(&body) => Rect::new(body.x, body.y, body.w, c.y - body.y),
            _ => body,
        };
        let places = place_badges(floor, cell, self.badges.len(), robot_area(x11, robot));
        let mut wake = None;
        let mut appeared = false;
        let mut point = None;
        for (b, at) in self.badges.iter_mut().zip(places) {
            let since = now.saturating_duration_since(b.born);
            if b.overlay.is_none() && !b.failed {
                let px = PhysicalSize::new(cell.0 as u32, cell.1 as u32).into();
                match Overlay::create(event_loop, x11, "Skipper badge", px, WindowType::Utility) {
                    Ok(mut overlay) => {
                        badge::draw(&mut overlay.pixmap, b.kind, scale, since);
                        overlay.show(at.0, at.1);
                        b.overlay = Some(overlay);
                        b.at = at;
                        appeared = true;
                        // Fresh, not one re-made after a fullscreen spell.
                        if since < POP {
                            point = Some(side_toward(body.x, body.w, at.0));
                        }
                    }
                    Err(e) => {
                        log!("couldn't show a badge: {e}");
                        b.failed = true;
                    }
                }
            }
            let Some(overlay) = b.overlay.as_mut() else {
                continue;
            };
            if b.at != at {
                b.at = at;
                overlay.move_to(at.0, at.1);
            }
            if !b.settled {
                badge::draw(&mut overlay.pixmap, b.kind, scale, since);
                overlay.window.request_redraw();
                if since >= POP {
                    b.settled = true;
                } else {
                    wake = Some(now + FRAME);
                }
            }
        }
        // An open bubble moves over to make room.
        if appeared {
            self.follow_robot();
        }
        if let Some(side) = point {
            self.gesture(Move::Point, side, false);
        }
        wake
    }

    /// The robot, widened to take in the badges and an arm he holds out, so the bubble
    /// doesn't cover them.
    pub(super) fn bubble_anchor(&self) -> Option<Rect> {
        let robot = self.robot.as_ref()?;
        let scale = robot.overlay.window.scale_factor() as f32;
        let robot = figure_rect(robot.overlay.rect(), scale);
        let out = self.running.as_ref().map(|run| run.hands().0);
        let robot = with_arms(robot, out.unwrap_or_default().map(|a| a.is_some()), scale);
        let shown = self.badges.iter().filter(|b| b.overlay.is_some());
        Some(shown.fold(robot, |all, b| {
            let width = b.overlay.as_ref().map_or(0, |o| o.rect().w);
            let left = all.x.min(b.at.0);
            let right = (all.x + all.w).max(b.at.0 + width);
            Rect::new(left, all.y, right - left, all.h)
        }))
    }

    /// Where the badges on show are, screen px.
    pub(super) fn badge_rects(&self) -> Vec<Rect> {
        self.badges
            .iter()
            .filter_map(|b| b.overlay.as_ref().map(|o| o.rect()))
            .collect()
    }

    pub(super) fn badge_for(&self, id: WindowId) -> Option<IconKind> {
        self.badges
            .iter()
            .find(|b| b.overlay.as_ref().is_some_and(|o| o.window.id() == id))
            .map(|b| b.kind)
    }

    pub(super) fn badge_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        kind: IconKind,
        event: WindowEvent,
    ) {
        let Some(b) = self.badges.iter_mut().find(|b| b.kind == kind) else {
            return;
        };
        match event {
            WindowEvent::RedrawRequested => {
                if let (Some(overlay), Some(x11)) = (b.overlay.as_mut(), &self.x11) {
                    overlay.present(x11);
                }
            }
            // Hovering says what it is, if nothing else is being said.
            WindowEvent::CursorEntered { .. } => {
                if self.bubble.is_none() && self.input.is_none() && !b.tooltip.is_empty() {
                    let tooltip = b.tooltip.clone();
                    self.say(event_loop, &tooltip, false);
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            } => match &b.url {
                Some(url) if open::safe_url(url) => {
                    open::launch("xdg-open", url.clone(), |outcome| {
                        if let Err(e) = outcome {
                            log!("{e}");
                        }
                    });
                }
                Some(_) => log!("not opening a badge link that isn't web or mail"),
                None => {}
            },
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state: ElementState::Released,
                ..
            } => self.clear_icon(kind),
            _ => {}
        }
    }
}

/// `robot` with room for the arms that are out, left and right, and what they hold.
fn with_arms(robot: Rect, out: [bool; 2], scale: f32) -> Rect {
    let [left, right] = out.map(|out| if out { (ARM * scale).round() as i32 } else { 0 });
    Rect::new(robot.x - left, robot.y, robot.w + left + right, robot.h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bubble_starts_beyond_the_arm_he_holds_out() {
        let area = Rect::new(0, 0, 1920, 1080);
        let robot = Rect::new(1764, 924, 120, 120);
        let bubble = |out| {
            let anchor = with_arms(robot, out, 1.0);
            let at = crate::window::geometry::place_bubble(anchor, (220, 100), area, None);
            at.x + 220
        };
        // His window, and so whatever he holds, ends 20 px left of his figure.
        assert!(bubble([true, false]) <= robot.x - 20);
        assert!(bubble([false, false]) > robot.x);
    }
}
