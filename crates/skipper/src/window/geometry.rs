//! Pure screen geometry: rectangles, work-area selection, placement.

use crate::render::robot::{FIGURE, INSET};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    fn right(&self) -> i64 {
        self.x as i64 + self.w as i64
    }

    fn bottom(&self) -> i64 {
        self.y as i64 + self.h as i64
    }

    /// True if `other` lies entirely inside `self`.
    pub fn contains_rect(&self, other: &Rect) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    /// True if the two rectangles share any area (touching edges don't count).
    pub fn intersects(&self, other: &Rect) -> bool {
        self.intersect_area(other) > 0
    }

    /// True if the point lies inside (left/top edges inclusive, right/bottom exclusive).
    pub fn contains_point(&self, p: (i32, i32)) -> bool {
        (p.0 as i64) >= self.x as i64
            && (p.0 as i64) < self.right()
            && (p.1 as i64) >= self.y as i64
            && (p.1 as i64) < self.bottom()
    }

    /// Centre point (rounded down).
    pub fn centre(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    /// Smallest rectangle covering both.
    pub fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect::new(
            x,
            y,
            (self.right().max(other.right()) - x as i64) as i32,
            (self.bottom().max(other.bottom()) - y as i64) as i32,
        )
    }

    /// Overlapping area in px² (0 if disjoint).
    pub fn intersect_area(&self, other: &Rect) -> i64 {
        let w = self.right().min(other.right()) - (self.x.max(other.x) as i64);
        let h = self.bottom().min(other.bottom()) - (self.y.max(other.y) as i64);
        if w > 0 && h > 0 { w * h } else { 0 }
    }
}

/// The work area overlapping the primary output most; the output itself if none does.
pub fn pick_work_area(areas: &[Rect], primary_output: Rect) -> Rect {
    areas
        .iter()
        .map(|a| (a.intersect_area(&primary_output), *a))
        .filter(|(overlap, _)| *overlap > 0)
        .max_by_key(|(overlap, _)| *overlap)
        .map(|(_, a)| a)
        .unwrap_or(primary_output)
}

/// The usable area for something at `rect`: the work area of the monitor it's on most,
/// that monitor itself if the WM publishes no work area for it, and `rect` only if no
/// monitor is known at all.
pub fn area_for(work_areas: &[Rect], monitors: &[Rect], rect: Rect) -> Rect {
    let monitor = pick_work_area(monitors, rect);
    pick_work_area(work_areas, monitor)
}

/// Top-left position for a `w`×`h` window in the bottom-right corner of `area`.
pub fn bottom_right(area: Rect, w: i32, h: i32, margin: i32) -> (i32, i32) {
    (area.x + area.w - w - margin, area.y + area.h - h - margin)
}

/// `pos` if a `size` window there is fully visible, else the closest position that
/// puts it wholly on one monitor. Covers an unplugged or rearranged monitor.
pub fn clamp_to_screen(pos: (i32, i32), size: (i32, i32), monitors: &[Rect]) -> (i32, i32) {
    let rect = Rect::new(pos.0, pos.1, size.0, size.1);
    let mut visible = 0;
    for (i, m) in monitors.iter().enumerate() {
        // Mirrored outputs report the same rectangle; count it once.
        if !monitors[..i].contains(m) {
            visible += m.intersect_area(&rect);
        }
    }
    if visible >= size.0 as i64 * size.1 as i64 {
        return pos;
    }
    let into = |m: &Rect| {
        (
            pos.0.clamp(m.x, (m.x + m.w - size.0).max(m.x)),
            pos.1.clamp(m.y, (m.y + m.h - size.1).max(m.y)),
        )
    };
    let moved = |p: &(i32, i32)| {
        let (dx, dy) = (p.0 as i128 - pos.0 as i128, p.1 as i128 - pos.1 as i128);
        dx * dx + dy * dy
    };
    monitors.iter().map(into).min_by_key(moved).unwrap_or(pos)
}

/// How far past a left or right screen edge an `offscreen` nudge may carry the window,
/// as a fraction of the window's width.
pub const OFFSCREEN_FRACTION: f32 = 0.7;

/// An `offscreen` nudge's `dx` is a distance, not a direction: it points at whichever
/// side edge of the nearest monitor the window is closer to.
pub fn outward_dx(dx: f32, at: (i32, i32), size: (i32, i32), monitors: &[Rect]) -> f32 {
    let cx = at.0 + size.0 / 2;
    let Some(m) = monitors.iter().min_by_key(|m| (cx - (m.x + m.w / 2)).abs()) else {
        return dx;
    };
    if cx < m.x + m.w / 2 {
        -dx.abs()
    } else {
        dx.abs()
    }
}

/// Where a nudge to `want` ends up. Normally wholly on screen; when `offscreen`, the
/// window may stick out past the left or right edge of the nearest monitor by up to
/// `OFFSCREEN_FRACTION` of its width. Vertically it always stays on screen.
pub fn clamp_nudge(
    want: (i32, i32),
    size: (i32, i32),
    monitors: &[Rect],
    offscreen: bool,
) -> (i32, i32) {
    if !offscreen {
        return clamp_to_screen(want, size, monitors);
    }
    let (cx, cy) = (want.0 + size.0 / 2, want.1 + size.1 / 2);
    let dist = |m: &Rect| {
        let (dx, dy) = (cx - (m.x + m.w / 2), cy - (m.y + m.h / 2));
        dx as i64 * dx as i64 + dy as i64 * dy as i64
    };
    let Some(m) = monitors.iter().min_by_key(|m| dist(m)) else {
        return want;
    };
    let out = (size.0 as f32 * OFFSCREEN_FRACTION) as i32;
    (
        want.0
            .clamp(m.x - out, (m.x + m.w - size.0 + out).max(m.x - out)),
        want.1.clamp(m.y, (m.y + m.h - size.1).max(m.y)),
    )
}

/// Pointer travel (logical px) before a press becomes a drag instead of a click.
pub const DRAG_THRESHOLD_PX: f64 = 4.0;

/// Positions are physical px; `scale` = physical px per logical px.
pub fn is_drag(start: (f64, f64), now: (f64, f64), scale: f64) -> bool {
    let (dx, dy) = ((now.0 - start.0) / scale, (now.1 - start.1) / scale);
    dx.hypot(dy) > DRAG_THRESHOLD_PX
}

/// Where the speech bubble window goes, and where its tail points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BubblePlacement {
    pub x: i32,
    pub y: i32,
    /// Tail tip y, relative to the bubble's top edge.
    pub tail_y: i32,
    /// True when the bubble is left of the robot, so the tail is on its right edge.
    pub tail_right: bool,
}

/// The figure's own 120x120 box inside the robot `window` (the window has a
/// transparent margin). Bubbles, badges and the like anchor to this, not the window.
pub fn figure_rect(window: Rect, scale: f32) -> Rect {
    let (w, h) = (
        (FIGURE.0 * scale).round() as i32,
        (FIGURE.1 * scale).round() as i32,
    );
    Rect::new(
        window.x + (INSET.0 * scale).round() as i32,
        window.y + (INSET.1 * scale).round() as i32,
        w,
        h,
    )
}

/// Put a `bubble`-sized window beside the robot's face: on the left if it fits,
/// else on the right, else on whichever side has more space. Clamped inside `area`.
/// `avoid`: the work zone. If the chosen side's bubble lands on it and the other side
/// fits and misses it, use the other side.
pub fn place_bubble(
    robot: Rect,
    bubble: (i32, i32),
    area: Rect,
    avoid: Option<Rect>,
) -> BubblePlacement {
    let (w, h) = bubble;
    // The robot window has a clear margin round the head; let the tail reach into it.
    let overlap = robot.w / 12;
    let left_x = robot.x - w + overlap;
    let right_x = robot.x + robot.w - overlap;
    let fits_left = left_x >= area.x;
    let fits_right = right_x + w <= area.x + area.w;
    let more_room_left = robot.x - area.x >= area.x + area.w - (robot.x + robot.w);
    let tail_right = fits_left || (!fits_right && more_room_left);
    let face_y = robot.y + robot.h / 2;
    let y = (face_y - h / 2).clamp(area.y, (area.y + area.h - h).max(area.y));
    let at = |tail_right: bool| {
        let x = if tail_right { left_x } else { right_x };
        x.clamp(area.x, (area.x + area.w - w).max(area.x))
    };
    let hits = |x: i32| avoid.is_some_and(|z| z.intersects(&Rect::new(x, y, w, h)));
    let mut tail_right = tail_right;
    if hits(at(tail_right)) {
        let other = !tail_right;
        let other_fits = if other { fits_left } else { fits_right };
        if other_fits && !hits(at(other)) {
            tail_right = other;
        }
    }
    let x = at(tail_right);
    let margin = h / 8;
    let tail_y = (face_y - y).clamp(margin, h - margin);
    BubblePlacement {
        x,
        y,
        tail_y,
        tail_right,
    }
}

/// `place_bubble`, but above `corner` if it would land on that.
pub fn place_bubble_over(
    robot: Rect,
    bubble: (i32, i32),
    area: Rect,
    avoid: Option<Rect>,
    corner: Option<Rect>,
) -> BubblePlacement {
    let p = place_bubble(robot, bubble, area, avoid);
    match corner {
        Some(c) if c.intersects(&Rect::new(p.x, p.y, bubble.0, bubble.1)) => {
            let above = Rect::new(area.x, area.y, area.w, c.y - area.y);
            place_bubble(robot, bubble, above, avoid)
        }
        _ => p,
    }
}

/// Where his corner of `size` goes: on the floor beside the figure, on the left if there's
/// room and else on the right.
pub fn place_corner(robot: Rect, size: (i32, i32), area: Rect) -> Rect {
    let (w, h) = size;
    // Up to his treads, which are narrower than his head.
    let overlap = robot.w / 10;
    let left = robot.x + overlap - w;
    let x = if left >= area.x {
        left
    } else {
        robot.x + robot.w - overlap
    };
    let y = (robot.y + robot.h - h).clamp(area.y, (area.y + area.h - h).max(area.y));
    Rect::new(x, y, w, h)
}

/// Top-left for a context menu of `size` opened at `at` (root px): down-right of the
/// cursor when it fits, flipped up/left when it doesn't, always inside `area`.
pub fn place_menu(at: (i32, i32), size: (i32, i32), area: Rect) -> (i32, i32) {
    let (w, h) = size;
    let x = if at.0 + w > area.x + area.w {
        at.0 - w
    } else {
        at.0
    };
    let y = if at.1 + h > area.y + area.h {
        at.1 - h
    } else {
        at.1
    };
    (
        x.clamp(area.x, (area.x + area.w - w).max(area.x)),
        y.clamp(area.y, (area.y + area.h - h).max(area.y)),
    )
}

/// Where `count` badges of `cell` size go: a column beside the robot, stacked up
/// from its base, on the left if there's room and else on the right.
pub fn place_badges(robot: Rect, cell: (i32, i32), count: usize, area: Rect) -> Vec<(i32, i32)> {
    let (w, h) = cell;
    // Like the bubble, they reach a little into the robot window's clear margin.
    let overlap = robot.w / 12;
    let left = robot.x + overlap - w;
    let x = if left >= area.x {
        left
    } else {
        robot.x + robot.w - overlap
    };
    // High enough for the whole column to fit under the top of the screen.
    let base = (robot.y + robot.h)
        .max(area.y + count as i32 * h)
        .min(area.y + area.h);
    (1..=count as i32).map(|n| (x, base - n * h)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::robot::BOX;

    #[test]
    fn his_corner_stands_on_his_floor_and_the_bubble_above_it() {
        let area = Rect::new(0, 0, 1920, 1080);
        let robot = Rect::new(1780, 950, 120, 120);
        let corner = place_corner(robot, (160, 60), area);
        assert_eq!(corner, Rect::new(1632, 1010, 160, 60));
        let p = place_bubble_over(robot, (300, 100), area, None, Some(corner));
        assert!(p.tail_right && p.y + 100 <= corner.y, "{p:?}");
        assert!((0..100).contains(&p.tail_y));
        // Nothing in the way: as ever.
        let far = Some(Rect::new(0, 0, 50, 50));
        let plain = place_bubble(robot, (300, 100), area, None);
        assert_eq!(place_bubble_over(robot, (300, 100), area, None, far), plain);
        // No room on the left.
        let corner = place_corner(Rect::new(20, 950, 120, 120), (160, 60), area);
        assert_eq!(corner.x, 128);
    }

    #[test]
    fn rect_helpers() {
        let a = Rect::new(0, 0, 100, 50);
        // Touching edges don't intersect; overlap does.
        assert!(!a.intersects(&Rect::new(100, 0, 10, 10)));
        assert!(!a.intersects(&Rect::new(0, 50, 10, 10)));
        assert!(a.intersects(&Rect::new(99, 49, 10, 10)));
        // Left/top inclusive, right/bottom exclusive.
        assert!(a.contains_point((0, 0)));
        assert!(a.contains_point((99, 49)));
        assert!(!a.contains_point((100, 25)));
        assert!(!a.contains_point((50, 50)));
        assert!(!a.contains_point((-1, 0)));
        assert_eq!(a.centre(), (50, 25));
        assert_eq!(Rect::new(-100, -40, 60, 20).centre(), (-70, -30));
        // Union, including negative coordinates.
        assert_eq!(
            a.union(&Rect::new(-30, -10, 20, 20)),
            Rect::new(-30, -10, 130, 60)
        );
        assert_eq!(a.union(&Rect::new(10, 10, 5, 5)), a);
    }

    #[test]
    fn bubble_hugs_the_figure_not_the_window() {
        let area = Rect::new(0, 0, 1920, 1080);
        for scale in [1.0f32, 2.0] {
            let s = |v: f32| (v * scale) as i32;
            // The figure at the same spot as the old 120 window was.
            let old = Rect::new(1500, 600, s(120.0), s(120.0));
            let window = Rect::new(1500 - s(INSET.0), 600 - s(INSET.1), s(BOX.0), s(BOX.1));
            assert_eq!(figure_rect(window, scale), old);
            let bubble = (s(200.0), s(60.0));
            assert_eq!(
                place_bubble(figure_rect(window, scale), bubble, area, None),
                place_bubble(old, bubble, area, None)
            );
        }
    }

    #[test]
    fn area_without_work_areas_uses_the_robots_monitor() {
        let left = Rect::new(0, 0, 1920, 1080);
        let right = Rect::new(1920, 0, 2560, 1440);
        let robot = Rect::new(4000, 1200, 240, 240);
        assert_eq!(
            area_for(&[], &[left, right], robot),
            right,
            "no _GTK_WORKAREAS: monitor"
        );
        let work = Rect::new(1920, 32, 2560, 1360);
        assert_eq!(
            area_for(&[work], &[left, right], robot),
            work,
            "work area wins"
        );
        // Work areas known only for the other monitor: still the robot's monitor.
        let left_work = Rect::new(0, 32, 1920, 1048);
        assert_eq!(area_for(&[left_work], &[left, right], robot), right);
        assert_eq!(
            area_for(&[], &[], robot),
            robot,
            "nothing known: last resort"
        );
    }

    #[test]
    fn menu_opens_at_cursor_and_stays_in_work_area() {
        let area = Rect::new(0, 0, 1000, 800);
        assert_eq!(
            place_menu((100, 100), (200, 80), area),
            (100, 100),
            "room: opens down-right"
        );
        assert_eq!(
            place_menu((950, 780), (200, 80), area),
            (750, 700),
            "corner: opens up-left"
        );
        assert_eq!(
            place_menu((-50, 900), (200, 80), area),
            (0, 720),
            "never off the area"
        );
    }

    const LAPTOP_AREA: Rect = Rect {
        x: 5254,
        y: 2310,
        w: 3322,
        h: 2096,
    };
    const EXTERNAL_AREA: Rect = Rect {
        x: 0,
        y: 0,
        w: 5120,
        h: 2880,
    };
    const LAPTOP_OUTPUT: Rect = Rect {
        x: 5120,
        y: 2246,
        w: 3456,
        h: 2160,
    };

    #[test]
    fn pick_work_area_prefers_primary() {
        let got = pick_work_area(&[LAPTOP_AREA, EXTERNAL_AREA], LAPTOP_OUTPUT);
        assert_eq!(got, LAPTOP_AREA);
    }

    #[test]
    fn pick_work_area_falls_back_to_output() {
        assert_eq!(pick_work_area(&[], LAPTOP_OUTPUT), LAPTOP_OUTPUT);
        // Areas that don't touch the primary output also fall back.
        let far = Rect {
            x: 0,
            y: 0,
            w: 100,
            h: 100,
        };
        assert_eq!(pick_work_area(&[far], LAPTOP_OUTPUT), LAPTOP_OUTPUT);
    }

    #[test]
    fn bottom_right_uses_margin() {
        assert_eq!(
            bottom_right(LAPTOP_AREA, 240, 240, 32),
            (5254 + 3322 - 240 - 32, 2310 + 2096 - 240 - 32)
        );
    }

    #[test]
    fn contains_rect_works() {
        let inner = Rect {
            x: 6000,
            y: 3000,
            w: 240,
            h: 240,
        };
        assert!(LAPTOP_AREA.contains_rect(&inner));
        assert!(!EXTERNAL_AREA.contains_rect(&inner));
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    const LAPTOP: Rect = Rect::new(5120, 2246, 3456, 2160);
    const EXTERNAL: Rect = Rect::new(0, 0, 5120, 2880);
    const SCREENS: [Rect; 2] = [LAPTOP, EXTERNAL];

    fn clamp(x: i32, y: i32) -> (i32, i32) {
        clamp_to_screen((x, y), (240, 240), &SCREENS)
    }

    #[test]
    fn visible_positions_are_left_alone() {
        assert_eq!(clamp(6000, 3000), (6000, 3000));
        assert_eq!(clamp(100, 100), (100, 100));
        // Straddling the seam between two monitors is still fully visible.
        assert_eq!(clamp(5000, 2500), (5000, 2500));
    }

    #[test]
    fn partly_hidden_is_nudged_back_onto_its_monitor() {
        assert_eq!(clamp(8500, 4300), (8576 - 240, 4406 - 240));
        assert_eq!(clamp(-50, -60), (0, 0));
    }

    #[test]
    fn lost_monitor_goes_to_the_nearest_one() {
        assert_eq!(clamp(12000, 3000), (8576 - 240, 3000));
        assert_eq!(
            clamp_to_screen((8300, 4100), (240, 240), &[EXTERNAL]),
            (5120 - 240, 2880 - 240),
            "laptop screen gone"
        );
        assert_eq!(
            clamp_to_screen((7, 8), (240, 240), &[]),
            (7, 8),
            "no monitors known: leave it"
        );
    }

    #[test]
    fn small_motion_is_click() {
        assert!(
            !is_drag((100.0, 100.0), (106.0, 100.0), 2.0),
            "3 logical px is still a click"
        );
        assert!(
            is_drag((100.0, 100.0), (110.0, 100.0), 2.0),
            "5 logical px is a drag"
        );
        assert!(is_drag((100.0, 100.0), (100.0, 90.0), 2.0));
    }
}

#[cfg(test)]
mod bubble_tests {
    use super::*;

    const AREA: Rect = Rect::new(5254, 2310, 3322, 2096);
    const SIZE: (i32, i32) = (400, 140);

    fn inside(p: &BubblePlacement) -> bool {
        AREA.contains_rect(&Rect::new(p.x, p.y, SIZE.0, SIZE.1))
    }

    #[test]
    fn sits_left_of_the_robot_when_there_is_room() {
        let robot = Rect::new(8304, 4134, 240, 240); // bottom-right corner
        let p = place_bubble(robot, SIZE, AREA, None);
        assert!(p.tail_right, "tail on the edge facing the robot");
        assert!(p.x < robot.x && p.x + SIZE.0 <= robot.x + robot.w / 8);
        assert_eq!(p.y + p.tail_y, robot.y + robot.h / 2, "aims at the face");
        assert!(inside(&p));
    }

    #[test]
    fn flips_to_the_right_when_the_left_is_full() {
        let robot = Rect::new(AREA.x, 3000, 240, 240);
        let p = place_bubble(robot, SIZE, AREA, None);
        assert!(!p.tail_right);
        assert!(p.x >= robot.x + robot.w * 7 / 8, "{p:?}");
        assert!(inside(&p));
    }

    #[test]
    fn avoids_the_work_zone_by_taking_the_other_side() {
        let robot = Rect::new(6500, 3000, 240, 240);
        let normal = place_bubble(robot, SIZE, AREA, None);
        assert!(normal.tail_right, "prefers the left");
        let zone = Rect::new(normal.x - 50, normal.y - 50, 300, 300);
        let p = place_bubble(robot, SIZE, AREA, Some(zone));
        assert!(!p.tail_right);
        assert!(!zone.intersects(&Rect::new(p.x, p.y, SIZE.0, SIZE.1)));
    }

    #[test]
    fn keeps_its_side_when_both_are_blocked() {
        let robot = Rect::new(6500, 3000, 240, 240);
        let zone = Rect::new(AREA.x, AREA.y, AREA.w, AREA.h);
        assert_eq!(
            place_bubble(robot, SIZE, AREA, Some(zone)),
            place_bubble(robot, SIZE, AREA, None)
        );
    }

    #[test]
    fn stays_inside_at_the_top_edge() {
        let robot = Rect::new(AREA.x, AREA.y, 240, 240);
        let p = place_bubble(robot, (400, 400), AREA, None);
        assert_eq!(p.y, AREA.y);
        assert!(p.tail_y > 0 && p.tail_y < 400);
    }

    #[test]
    fn badges_stack_up_beside_the_robot() {
        let area = Rect::new(0, 0, 1000, 800);
        let robot = Rect::new(870, 670, 120, 120);
        let at = place_badges(robot, (30, 34), 3, area);
        assert_eq!(at, [(850, 756), (850, 722), (850, 688)]);
        // No room on the left: they go right.
        let at = place_badges(Rect::new(0, 100, 120, 120), (30, 34), 1, area);
        assert_eq!(at, [(110, 186)]);
        // Too many for the height above him: they stay on screen.
        let at = place_badges(Rect::new(870, 0, 120, 120), (30, 34), 7, area);
        assert!(at.iter().all(|&(_, y)| y >= 0 && y + 34 <= 800), "{at:?}");
        assert!(place_badges(robot, (30, 34), 0, area).is_empty());
    }

    #[test]
    fn nudge_clamp_allows_seventy_percent_off_the_sides_only_when_asked() {
        let m = [Rect::new(0, 0, 1000, 600)];
        let size = (160, 140);
        // Not offscreen: pulled fully back in.
        assert_eq!(clamp_nudge((900, 100), size, &m, false), (840, 100));
        // Offscreen: right edge may go 112 px past the monitor.
        assert_eq!(clamp_nudge((900, 100), size, &m, true), (900, 100));
        assert_eq!(clamp_nudge((990, 100), size, &m, true), (952, 100));
        // Left side, the same.
        assert_eq!(clamp_nudge((-50, 100), size, &m, true), (-50, 100));
        assert_eq!(clamp_nudge((-300, 100), size, &m, true), (-112, 100));
        // Vertical stays on screen either way.
        assert_eq!(clamp_nudge((900, 900), size, &m, true), (900, 460));
        assert_eq!(clamp_nudge((900, -40), size, &m, true), (900, 0));
    }

    #[test]
    fn offscreen_dx_points_at_the_nearer_side() {
        let m = [Rect::new(0, 0, 1000, 600)];
        let size = (160, 140);
        assert_eq!(outward_dx(112.0, (840, 100), size, &m), 112.0);
        assert_eq!(outward_dx(112.0, (0, 100), size, &m), -112.0);
        assert_eq!(outward_dx(-112.0, (840, 100), size, &m), 112.0);
    }
}
