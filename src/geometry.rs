//! Pure screen geometry: rectangles, work-area selection, placement.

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

/// The saved position if the whole window fits inside one work area, else `fallback`.
/// Protects against a monitor that was unplugged or rearranged since last run.
pub fn restore_position(
    saved: Option<(i32, i32)>,
    size: (i32, i32),
    areas: &[Rect],
    fallback: (i32, i32),
) -> (i32, i32) {
    match saved {
        Some((x, y))
            if areas
                .iter()
                .any(|a| a.contains_rect(&Rect::new(x, y, size.0, size.1))) =>
        {
            (x, y)
        }
        _ => fallback,
    }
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
    /// Tail tip x, relative to the bubble's left edge.
    pub tail_x: i32,
    /// True when the bubble sits below the robot and the tail points up.
    pub tail_up: bool,
}

/// Put a `bubble`-sized window above-left of the robot's head, tail aimed at the head.
/// If there's no room above, flip below. Always clamped inside `area`.
pub fn place_bubble(robot: Rect, bubble: (i32, i32), area: Rect) -> BubblePlacement {
    let (w, h) = bubble;
    // Aim at the head's upper-left, near the antenna.
    let aim_x = robot.x + robot.w * 2 / 5;
    let above_y = robot.y + robot.h / 5 - h;
    let tail_up = above_y < area.y;
    let y = if tail_up {
        robot.y + robot.h * 4 / 5
    } else {
        above_y
    };
    // Tail sits near the bubble's right end, so the bubble extends to the left.
    let x = aim_x - w * 4 / 5;
    let x = x.clamp(area.x, (area.x + area.w - w).max(area.x));
    let y = y.clamp(area.y, (area.y + area.h - h).max(area.y));
    let margin = w / 8;
    let tail_x = (aim_x - x).clamp(margin, w - margin);
    BubblePlacement {
        x,
        y,
        tail_x,
        tail_up,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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

    const LAPTOP_AREA: Rect = Rect {
        x: 5254,
        y: 2310,
        w: 3322,
        h: 2096,
    };
    const FALLBACK: (i32, i32) = (8304, 4134);

    #[test]
    fn restore_rejects_offscreen_position() {
        assert_eq!(
            restore_position(Some((100, 100)), (240, 240), &[LAPTOP_AREA], FALLBACK),
            FALLBACK
        );
        // Partly off the edge is also rejected.
        assert_eq!(
            restore_position(Some((8500, 4000)), (240, 240), &[LAPTOP_AREA], FALLBACK),
            FALLBACK
        );
        assert_eq!(
            restore_position(None, (240, 240), &[LAPTOP_AREA], FALLBACK),
            FALLBACK
        );
    }

    #[test]
    fn restore_accepts_onscreen_position() {
        assert_eq!(
            restore_position(Some((6000, 3000)), (240, 240), &[LAPTOP_AREA], FALLBACK),
            (6000, 3000)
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

    const AREA: Rect = Rect {
        x: 5254,
        y: 2310,
        w: 3322,
        h: 2096,
    };

    fn inside(area: Rect, p: &BubblePlacement, size: (i32, i32)) -> bool {
        area.contains_rect(&Rect::new(p.x, p.y, size.0, size.1))
    }

    #[test]
    fn bubble_above_left_by_default() {
        let robot = Rect::new(8304, 4134, 240, 240); // bottom-right corner
        let size = (400, 140);
        let p = place_bubble(robot, size, AREA);
        assert!(!p.tail_up);
        assert!(p.x < robot.x, "bubble sits to the left");
        assert!(
            p.y + size.1 <= robot.y + robot.h / 4,
            "bubble sits above the head"
        );
        assert!(inside(AREA, &p, size));
        // Tail tip lands on the robot horizontally.
        let tip = p.x + p.tail_x;
        assert!(
            (robot.x..robot.x + robot.w).contains(&tip),
            "tail tip {tip}"
        );
    }

    #[test]
    fn bubble_clamped_to_work_area() {
        let robot = Rect::new(AREA.x, AREA.y, 240, 240); // dragged to top-left
        let size = (400, 140);
        let p = place_bubble(robot, size, AREA);
        assert!(inside(AREA, &p, size), "{p:?}");
        assert!(
            p.tail_up,
            "no room above, so it flips below with the tail up"
        );
        assert!(p.y >= robot.y + robot.h / 2);
        assert!(p.tail_x > 0 && p.tail_x < size.0);
    }
}
