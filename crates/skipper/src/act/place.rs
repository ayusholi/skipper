//! Where he goes: turn a `Place` into a spot he is allowed to stand on, and pick
//! how to get there (drive along the bottom, fly everywhere else).

use skipper_protocol::Place;

use crate::window::geometry::Rect;

/// Random candidates tried before giving up.
const TRIES: usize = 12;
/// Gap between the pointer and the window for `NearPointer`.
const POINTER_GAP: i32 = 40;
/// How far the window bottom may be from the area bottom and still count as on the bottom row.
const BOTTOM_SLACK: i32 = 4;

pub struct Stage<'a> {
    /// Work areas, one per monitor (X11::work_areas).
    pub areas: &'a [Rect],
    /// Work zone, already inflated by 24 px; None = user not active.
    pub zone: Option<Rect>,
    /// None when stale.
    pub pointer: Option<(i32, i32)>,
    /// Saved top-left.
    pub home: (i32, i32),
    /// Current top-left.
    pub at: (i32, i32),
    /// Window, physical px.
    pub size: (i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Stay,
    Drive { to: (i32, i32) },
    Fly { to: (i32, i32) },
}

impl Stage<'_> {
    fn rect_at(&self, p: (i32, i32)) -> Rect {
        Rect::new(p.0, p.1, self.size.0, self.size.1)
    }

    /// The area holding the window centre; the nearest one if none does.
    fn monitor(&self) -> Option<Rect> {
        monitor_of(self.areas, self.rect_at(self.at).centre())
    }

    fn clamp(&self, area: Rect, p: (i32, i32)) -> (i32, i32) {
        (
            p.0.clamp(area.x, (area.x + area.w - self.size.0).max(area.x)),
            p.1.clamp(area.y, (area.y + area.h - self.size.1).max(area.y)),
        )
    }

    /// Clamp into `area`, then accept only if the window misses the zone.
    fn accept(&self, area: Rect, p: (i32, i32)) -> Option<(i32, i32)> {
        let p = self.clamp(area, p);
        match self.zone {
            Some(z) if z.intersects(&self.rect_at(p)) => None,
            _ => Some(p),
        }
    }
}

fn dist2(r: &Rect, p: (i32, i32)) -> i64 {
    let dx = (r.x as i64 - p.0 as i64)
        .max(p.0 as i64 - (r.x as i64 + r.w as i64))
        .max(0);
    let dy = (r.y as i64 - p.1 as i64)
        .max(p.1 as i64 - (r.y as i64 + r.h as i64))
        .max(0);
    dx * dx + dy * dy
}

fn monitor_of(areas: &[Rect], p: (i32, i32)) -> Option<Rect> {
    areas
        .iter()
        .find(|a| a.contains_point(p))
        .or_else(|| areas.iter().min_by_key(|a| dist2(a, p)))
        .copied()
}

/// Random value in `lo..=hi` (`lo` if the range is empty).
fn between(rng: &mut fastrand::Rng, lo: i32, hi: i32) -> i32 {
    if hi <= lo { lo } else { rng.i32(lo..=hi) }
}

/// Top-left where the window should end up, or None if no allowed spot exists.
pub fn resolve(place: Place, stage: &Stage, rng: &mut fastrand::Rng) -> Option<(i32, i32)> {
    let area = stage.monitor()?;
    let (w, h) = stage.size;
    let (left, right) = (area.x, area.x + area.w - w);
    let (top, bottom) = (area.y, area.y + area.h - h);
    match place {
        Place::Here => {
            let on_monitor = area.contains_point(stage.rect_at(stage.at).centre());
            let p = stage.accept(area, stage.at)?;
            (on_monitor && p == stage.at).then_some(p)
        }
        Place::Home => {
            let home_area = monitor_of(stage.areas, stage.rect_at(stage.home).centre())?;
            stage.accept(home_area, stage.home)
        }
        Place::Bottom => {
            (0..TRIES).find_map(|_| stage.accept(area, (between(rng, left, right), bottom)))
        }
        Place::Edge => (0..TRIES).find_map(|_| {
            let x = if rng.bool() { left } else { right };
            stage.accept(area, (x, between(rng, top, bottom)))
        }),
        Place::Corner => (0..TRIES).find_map(|_| {
            let x = if rng.bool() { left } else { right };
            let y = if rng.bool() { top } else { bottom };
            stage.accept(area, (x, y))
        }),
        Place::Anywhere => (0..TRIES).find_map(|_| {
            stage.accept(area, (between(rng, left, right), between(rng, top, bottom)))
        }),
        Place::NearPointer => {
            let (px, py) = stage.pointer?;
            let y = py - h / 2;
            let right_side = (px + POINTER_GAP, y);
            let left_side = (px - POINTER_GAP - w, y);
            // Away from the zone first.
            let away_is_right = match stage.zone {
                Some(z) => z.centre().0 <= px,
                None => rng.bool(),
            };
            let (first, second) = if away_is_right {
                (right_side, left_side)
            } else {
                (left_side, right_side)
            };
            // Clamping at a screen edge can slide the window over the pointer; skip such spots.
            let beside = |p| {
                stage
                    .accept(area, p)
                    .filter(|&q| !stage.rect_at(q).contains_point((px, py)))
            };
            beside(first).or_else(|| beside(second))
        }
        Place::NearWork => {
            let z = stage.zone?;
            let sides = if rng.bool() {
                [z.x - w, z.x + z.w]
            } else {
                [z.x + z.w, z.x - w]
            };
            sides.iter().find_map(|&x| stage.accept(area, (x, bottom)))
        }
    }
}

/// Drive when both ends sit on the same monitor's bottom row (window bottom within 4 px of the
/// area bottom) and the straight line misses the zone; otherwise fly.
pub fn route(from: (i32, i32), to: (i32, i32), stage: &Stage) -> Route {
    if from == to {
        return Route::Stay;
    }
    let (a, b) = (stage.rect_at(from), stage.rect_at(to));
    let drive = monitor_of(stage.areas, a.centre()).is_some_and(|area| {
        let on_row = |r: &Rect| {
            area.contains_point(r.centre()) && (area.y + area.h - (r.y + r.h)).abs() <= BOTTOM_SLACK
        };
        on_row(&a) && on_row(&b) && stage.zone.is_none_or(|z| !z.intersects(&a.union(&b)))
    });
    if drive {
        Route::Drive { to }
    } else {
        Route::Fly { to }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (i32, i32) = (160, 140);
    const SCREEN: Rect = Rect::new(0, 0, 1920, 1080);

    fn stage<'a>(areas: &'a [Rect], zone: Option<Rect>) -> Stage<'a> {
        Stage {
            areas,
            zone,
            pointer: None,
            home: (1760, 940),
            at: (1760, 940),
            size: SIZE,
        }
    }

    fn rect(p: (i32, i32)) -> Rect {
        Rect::new(p.0, p.1, SIZE.0, SIZE.1)
    }

    #[test]
    fn never_lands_in_the_zone() {
        let areas = [SCREEN];
        // 60% of the screen: x 0..1152.
        let zone = Rect::new(0, 0, 1152, 1080);
        let st = stage(&areas, Some(zone));
        let mut rng = fastrand::Rng::with_seed(7);
        let mut found = 0;
        for _ in 0..1000 {
            if let Some(p) = resolve(Place::Anywhere, &st, &mut rng) {
                found += 1;
                assert!(!zone.intersects(&rect(p)), "{p:?}");
                assert!(SCREEN.contains_rect(&rect(p)));
            }
        }
        assert!(found > 900, "only {found} of 1000 resolved");
    }

    #[test]
    fn near_work_is_beside_not_over() {
        let areas = [SCREEN];
        let zone = Rect::new(500, 100, 800, 700);
        let st = stage(&areas, Some(zone));
        let mut rng = fastrand::Rng::with_seed(3);
        for _ in 0..50 {
            let p = resolve(Place::NearWork, &st, &mut rng).unwrap();
            assert!(!zone.intersects(&rect(p)));
            assert!(p.0 + SIZE.0 == zone.x || p.0 == zone.x + zone.w, "{p:?}");
            assert_eq!(p.1, 1080 - SIZE.1, "bottom row fits");
        }
        // Zone reaching the bottom: still beside it.
        let tall = Rect::new(500, 0, 800, 1080);
        let st = stage(&areas, Some(tall));
        let p = resolve(Place::NearWork, &st, &mut rng).unwrap();
        assert!(!tall.intersects(&rect(p)));
        assert!(p.0 + SIZE.0 == tall.x || p.0 == tall.x + tall.w, "{p:?}");
        // No zone, no NearWork.
        assert_eq!(
            resolve(Place::NearWork, &stage(&areas, None), &mut rng),
            None
        );
    }

    #[test]
    fn bottom_sits_on_the_bottom() {
        let areas = [SCREEN];
        let st = stage(&areas, None);
        let mut rng = fastrand::Rng::with_seed(5);
        for _ in 0..100 {
            let p = resolve(Place::Bottom, &st, &mut rng).unwrap();
            assert_eq!(p.1 + SIZE.1, SCREEN.y + SCREEN.h);
            assert!(p.0 >= 0 && p.0 + SIZE.0 <= SCREEN.w);
        }
    }

    #[test]
    fn edge_and_corner_hug_the_sides() {
        let areas = [SCREEN];
        let st = stage(&areas, None);
        let mut rng = fastrand::Rng::with_seed(9);
        for _ in 0..100 {
            let e = resolve(Place::Edge, &st, &mut rng).unwrap();
            assert!(e.0 == 0 || e.0 == 1920 - SIZE.0);
            let c = resolve(Place::Corner, &st, &mut rng).unwrap();
            assert!(c.0 == 0 || c.0 == 1920 - SIZE.0);
            assert!(c.1 == 0 || c.1 == 1080 - SIZE.1);
        }
    }

    #[test]
    fn two_monitors_stay_on_the_current_one() {
        let areas = [Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 1280, 1024)];
        let mut st = stage(&areas, None);
        st.at = (2500, 800);
        let mut rng = fastrand::Rng::with_seed(11);
        for place in [Place::Anywhere, Place::Bottom, Place::Edge, Place::Corner] {
            for _ in 0..100 {
                let p = resolve(place, &st, &mut rng).unwrap();
                assert!(areas[1].contains_rect(&rect(p)), "{place:?} {p:?}");
            }
        }
    }

    #[test]
    fn home_resolves_on_its_own_monitor() {
        let areas = [Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 1280, 1024)];
        let mut st = stage(&areas, None);
        st.home = (3000, 860); // second monitor, bottom right
        st.at = (100, 100); // currently on the first
        let mut rng = fastrand::Rng::with_seed(1);
        assert_eq!(resolve(Place::Home, &st, &mut rng), Some((3000, 860)));
    }

    #[test]
    fn near_pointer_never_covers_the_pointer_at_a_screen_edge() {
        let areas = [SCREEN];
        let mut st = stage(&areas, None);
        // Pointer 10 px from the right edge: the right side clamps back over the pointer.
        st.pointer = Some((1910, 500));
        let mut rng = fastrand::Rng::with_seed(6);
        for _ in 0..20 {
            let p = resolve(Place::NearPointer, &st, &mut rng).unwrap();
            assert!(!rect(p).contains_point((1910, 500)), "{p:?}");
        }
        // Screen narrower than window+gap: both sides cover the pointer.
        let narrow = [Rect::new(0, 0, 200, 600)];
        let mut st = stage(&narrow, None);
        st.at = (0, 0);
        st.pointer = Some((100, 300));
        assert_eq!(resolve(Place::NearPointer, &st, &mut rng), None);
    }

    #[test]
    fn top_bar_work_area_is_respected() {
        let areas = [Rect::new(0, 32, 1920, 1048)];
        let st = stage(&areas, None);
        let mut rng = fastrand::Rng::with_seed(13);
        for place in [Place::Anywhere, Place::Edge, Place::Corner] {
            for _ in 0..200 {
                let p = resolve(place, &st, &mut rng).unwrap();
                assert!(p.1 >= 32, "{place:?} {p:?}");
            }
        }
    }

    #[test]
    fn near_pointer_none_when_stale() {
        let areas = [SCREEN];
        let mut st = stage(&areas, None);
        let mut rng = fastrand::Rng::with_seed(2);
        assert_eq!(resolve(Place::NearPointer, &st, &mut rng), None);
        st.pointer = Some((800, 500));
        let p = resolve(Place::NearPointer, &st, &mut rng).unwrap();
        assert!(p.0 == 840 || p.0 + SIZE.0 == 760);
    }

    #[test]
    fn near_pointer_goes_away_from_the_zone() {
        let areas = [SCREEN];
        let zone = Rect::new(0, 0, 700, 1080);
        let mut st = stage(&areas, Some(zone));
        st.pointer = Some((800, 500));
        let mut rng = fastrand::Rng::with_seed(2);
        assert_eq!(resolve(Place::NearPointer, &st, &mut rng), Some((840, 430)));
    }

    #[test]
    fn here_and_home_respect_the_zone() {
        let areas = [SCREEN];
        let mut rng = fastrand::Rng::with_seed(2);
        let st = stage(&areas, None);
        assert_eq!(resolve(Place::Here, &st, &mut rng), Some((1760, 940)));
        assert_eq!(resolve(Place::Home, &st, &mut rng), Some((1760, 940)));
        let zone = Rect::new(1000, 500, 900, 580);
        let st = stage(&areas, Some(zone));
        assert_eq!(resolve(Place::Here, &st, &mut rng), None);
        assert_eq!(resolve(Place::Home, &st, &mut rng), None);
    }

    #[test]
    fn empty_areas_give_none() {
        let st = stage(&[], None);
        let mut rng = fastrand::Rng::with_seed(1);
        assert_eq!(resolve(Place::Anywhere, &st, &mut rng), None);
    }

    #[test]
    fn route_drives_along_the_bottom() {
        let areas = [SCREEN];
        let st = stage(&areas, None);
        let from = (1760, 940);
        let to = (200, 938); // within 4 px of the bottom
        assert_eq!(route(from, to, &st), Route::Drive { to });
        assert_eq!(route(from, from, &st), Route::Stay);
        // Leaving the bottom row flies.
        assert_eq!(route(from, (200, 300), &st), Route::Fly { to: (200, 300) });
    }

    #[test]
    fn route_flies_when_the_line_crosses_the_zone() {
        let areas = [SCREEN];
        let zone = Rect::new(800, 700, 400, 380);
        let st = stage(&areas, Some(zone));
        assert_eq!(
            route((1760, 940), (200, 940), &st),
            Route::Fly { to: (200, 940) }
        );
        // Same trip clear of the zone drives.
        let zone = Rect::new(800, 100, 400, 300);
        let st = stage(&areas, Some(zone));
        assert_eq!(
            route((1760, 940), (200, 940), &st),
            Route::Drive { to: (200, 940) }
        );
    }

    #[test]
    fn route_flies_between_monitors() {
        let areas = [Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 1920, 1080)];
        let st = stage(&areas, None);
        assert_eq!(
            route((1000, 940), (2500, 940), &st),
            Route::Fly { to: (2500, 940) }
        );
    }

    #[test]
    fn zone_filling_the_screen_gives_none() {
        let areas = [SCREEN];
        let st = stage(&areas, Some(SCREEN));
        let mut rng = fastrand::Rng::with_seed(4);
        for place in [
            Place::Here,
            Place::Home,
            Place::Anywhere,
            Place::Bottom,
            Place::Edge,
            Place::Corner,
            Place::NearWork,
        ] {
            assert_eq!(resolve(place, &st, &mut rng), None, "{place:?}");
        }
    }
}
