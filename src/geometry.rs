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
    #[cfg_attr(not(test), expect(dead_code, reason = "used from milestone 4 on"))]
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

/// Top-left position for a `w`×`h` window in the bottom-right corner of `area`.
pub fn bottom_right(area: Rect, w: i32, h: i32, margin: i32) -> (i32, i32) {
    (area.x + area.w - w - margin, area.y + area.h - h - margin)
}

#[cfg(test)]
mod tests {
    use super::*;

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
