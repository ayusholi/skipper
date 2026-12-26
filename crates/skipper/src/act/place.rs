//! Where he goes: turn a `Place` into a spot he is allowed to stand on, and pick
//! how to get there (drive along the bottom, fly everywhere else).

use skipper_protocol::Place;

use crate::window::flight::arc_peak;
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Stay,
    Drive {
        to: (i32, i32),
    },
    /// `via`: up to two waypoints to fly round the work zone, when the straight way crosses it.
    Fly {
        to: (i32, i32),
        via: Vec<(i32, i32)>,
    },
}

impl Stage<'_> {
    pub fn rect_at(&self, p: (i32, i32)) -> Rect {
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

/// A spot about `dist` px directly away from `from`, for running off. The straight line
/// first, then fanned out 40 and 80 degrees either way; each clamped on screen and kept
/// out of the zone. None if every one is blocked or no better than staying.
pub fn away_spot(stage: &Stage, from: (i32, i32), dist: i32) -> Option<(i32, i32)> {
    let area = stage.monitor()?;
    let me = stage.rect_at(stage.at).centre();
    let (dx, dy) = ((me.0 - from.0) as f32, (me.1 - from.1) as f32);
    let len = dx.hypot(dy);
    let (ux, uy) = if len < 1.0 {
        (1.0, 0.0)
    } else {
        (dx / len, dy / len)
    };
    [0.0f32, 40.0, -40.0, 80.0, -80.0]
        .into_iter()
        .find_map(|deg| {
            let (s, c) = deg.to_radians().sin_cos();
            let (vx, vy) = (ux * c - uy * s, ux * s + uy * c);
            let want = (
                stage.at.0 + (vx * dist as f32).round() as i32,
                stage.at.1 + (vy * dist as f32).round() as i32,
            );
            stage.accept(area, want).filter(|&p| p != stage.at)
        })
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
        Route::Fly {
            to,
            via: via_zone(from, to, stage),
        }
    }
}

/// Gap left between a waypoint and the zone it goes round.
const VIA_GAP: i32 = 24;

/// Said once when no way round the zone was found.
static NO_WAY_ROUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Waypoints that take a flight round the zone when the band between the two ends crosses it.
/// One waypoint if that gets round; else up and over (or beside) with two. Empty when the
/// straight way is clear, or nothing gets round (then it flies straight, and says so once).
fn via_zone(from: (i32, i32), to: (i32, i32), stage: &Stage) -> Vec<(i32, i32)> {
    let (via, failed) = round_zone(from, to, stage);
    if failed && !NO_WAY_ROUND.swap(true, std::sync::atomic::Ordering::Relaxed) {
        log!("no way round the work zone: flying straight");
    }
    via
}

/// The box a flight leg sweeps: both windows, and the arc's bulge above them.
fn leg_box(stage: &Stage, a: (i32, i32), b: (i32, i32)) -> Rect {
    let u = stage.rect_at(a).union(&stage.rect_at(b));
    let peak = arc_peak(a, b);
    Rect::new(u.x, u.y - peak, u.w, u.h + peak)
}

/// The waypoints, and whether a way round was needed but not found. Starting on the zone
/// (a back-out, or only his transparent margin) the first leg isn't judged, since its box
/// holds his own window; no way found then is not a failure to report.
fn round_zone(from: (i32, i32), to: (i32, i32), stage: &Stage) -> (Vec<(i32, i32)>, bool) {
    let none = (Vec::new(), false);
    let Some(zone) = stage.zone else {
        return none;
    };
    // Really covered (his centre is under the window): straight out, whichever way is shortest.
    if zone.contains_point(stage.rect_at(from).centre()) {
        return none;
    }
    if !zone.intersects(&leg_box(stage, from, to)) {
        return none;
    }
    let Some(area) = monitor_of(stage.areas, stage.rect_at(from).centre()) else {
        return none;
    };
    let on_zone = zone.intersects(&stage.rect_at(from));
    let (w, h) = stage.size;
    let above = zone.y - h - VIA_GAP;
    let (near, far) = if from.0 + w / 2 < zone.x + zone.w / 2 {
        (zone.x - w, zone.x + zone.w)
    } else {
        (zone.x + zone.w, zone.x - w)
    };
    let one = [
        (from.0, above),
        (to.0, above),
        (near, from.1),
        (near, to.1),
        (far, from.1),
        (far, to.1),
    ]
    .map(|p| vec![p]);
    let two = [
        vec![(from.0, above), (to.0, above)],
        vec![(near, from.1), (near, to.1)],
        vec![(far, from.1), (far, to.1)],
    ];
    let clear = |via: &Vec<(i32, i32)>| {
        let mut at = from;
        via.iter().chain([&to]).enumerate().all(|(i, &next)| {
            let hit = zone.intersects(&leg_box(stage, at, next));
            at = next;
            !hit || (i == 0 && on_zone)
        }) && via.iter().all(|&p| {
            let spot = stage.rect_at(p);
            area.contains_rect(&spot) && !zone.intersects(&spot)
        })
    };
    let found = one.into_iter().chain(two).find(clear);
    let failed = found.is_none() && !on_zone;
    (found.unwrap_or_default(), failed)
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
    fn away_spot_runs_directly_away() {
        let areas = [SCREEN];
        let st = stage(&areas, None);
        // Window centre is (1840, 1010); the threat is to its left.
        let to = away_spot(&st, (1700, 1010), 250).unwrap();
        // No room straight on at the corner: it fans out and goes up the edge.
        assert!(to.0 == 1760 && to.1 < 940, "{to:?}");
        let mut st = stage(&areas, None);
        st.at = (900, 500);
        let to = away_spot(&st, (800, 570), 250).unwrap();
        assert!(to.0 > 900 + 200, "{to:?}");
    }

    #[test]
    fn away_spot_keeps_out_of_the_zone() {
        let areas = [SCREEN];
        let mut st = stage(&areas, Some(Rect::new(1100, 300, 500, 400)));
        st.at = (900, 500);
        // Straight away is right, into the zone: it turns aside.
        let to = away_spot(&st, (800, 570), 250).unwrap();
        assert!(
            !Rect::new(1100, 300, 500, 400).intersects(&rect(to)),
            "{to:?}"
        );
        // Everything blocked: nothing.
        let mut st = stage(&areas, Some(Rect::new(0, 0, 1920, 1080)));
        st.at = (900, 500);
        assert_eq!(away_spot(&st, (800, 570), 250), None);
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
        assert_eq!(
            route(from, (200, 300), &st),
            Route::Fly {
                to: (200, 300),
                via: Vec::new()
            }
        );
    }

    #[test]
    fn route_flies_when_the_line_crosses_the_zone() {
        let areas = [SCREEN];
        let zone = Rect::new(800, 700, 400, 380);
        let st = stage(&areas, Some(zone));
        let Route::Fly { to, via } = route((1760, 940), (200, 940), &st) else {
            panic!("a flight");
        };
        assert_eq!(to, (200, 940));
        assert_eq!(via.len(), 2, "up and over");
        // Same trip clear of the zone drives.
        let zone = Rect::new(800, 100, 400, 300);
        let st = stage(&areas, Some(zone));
        assert_eq!(
            route((1760, 940), (200, 940), &st),
            Route::Drive { to: (200, 940) }
        );
    }

    #[test]
    fn flight_across_zone_goes_via() {
        let areas = [SCREEN];
        let zone = Rect::new(800, 400, 400, 400);
        let st = stage(&areas, Some(zone));
        let (from, to) = ((100, 940), (1700, 100));
        let Route::Fly { to: end, via } = route(from, to, &st) else {
            panic!("a flight");
        };
        assert_eq!(end, to);
        assert_eq!(via.len(), 1);
        let via = via[0];
        let band = |a: (i32, i32), b: (i32, i32)| st.rect_at(a).union(&st.rect_at(b));
        assert!(!zone.intersects(&band(from, via)));
        assert!(!zone.intersects(&band(via, to)));
        assert!(SCREEN.contains_rect(&st.rect_at(via)));
        assert!(via.1 <= zone.y - SIZE.1 - 24, "above the zone first");
    }

    #[test]
    fn bottom_to_bottom_flight_goes_up_and_over() {
        let areas = [SCREEN];
        // Reaches the screen bottom, so the bottom row is cut.
        let zone = Rect::new(800, 500, 400, 580);
        let st = stage(&areas, Some(zone));
        let (from, to) = ((1700, 940), (100, 940));
        let Route::Fly { via, .. } = route(from, to, &st) else {
            panic!("a flight");
        };
        assert_eq!(via.len(), 2);
        let mut at = from;
        for &next in via.iter().chain([&to]) {
            let band = st.rect_at(at).union(&st.rect_at(next));
            assert!(!zone.intersects(&band), "{at:?} to {next:?}");
            at = next;
        }
        assert!(via.iter().all(|&p| SCREEN.contains_rect(&st.rect_at(p))));
    }

    #[test]
    fn margin_overlap_still_goes_round() {
        let areas = [SCREEN];
        let zone = Rect::new(800, 400, 400, 400);
        let st = stage(&areas, Some(zone));
        // Only the edge of his window touches the zone.
        let (from, to) = ((1150, 780), (150, 780));
        assert!(zone.intersects(&st.rect_at(from)));
        let (via, failed) = round_zone(from, to, &st);
        assert!(!failed);
        assert!(!via.is_empty(), "round, not across");
        assert!(via.iter().all(|p| p.1 < zone.y), "up and over: {via:?}");
        let mut at = via[0];
        for &next in via[1..].iter().chain([&to]) {
            assert!(!zone.intersects(&st.rect_at(at).union(&st.rect_at(next))));
            at = next;
        }
    }

    #[test]
    fn covered_back_out_goes_straight() {
        let areas = [SCREEN];
        let zone = Rect::new(1000, 400, 600, 500);
        let st = stage(&areas, Some(zone));
        // His centre (1180, 570) is inside the zone; the nearest edge is the left one.
        let from = (1100, 500);
        assert!(zone.contains_point(st.rect_at(from).centre()));
        let (via, failed) = round_zone(from, (800, 500), &st);
        assert!(via.is_empty() && !failed, "{via:?}");
    }

    #[test]
    fn arc_peak_counts_against_the_zone() {
        let areas = [SCREEN];
        let zone = Rect::new(800, 300, 400, 200);
        let st = stage(&areas, Some(zone));
        // The straight box passes just under the zone, but the arc bulges up into it.
        let (from, to) = ((100, 520), (1300, 520));
        assert!(!zone.intersects(&st.rect_at(from).union(&st.rect_at(to))));
        let (via, _) = round_zone(from, to, &st);
        assert!(!via.is_empty(), "the arc would clip the zone");
        let mut at = from;
        for &next in via.iter().chain([&to]) {
            assert!(!zone.intersects(&leg_box(&st, at, next)), "{at:?} {next:?}");
            at = next;
        }
    }

    #[test]
    fn starting_on_the_zone_does_not_log_no_way_round() {
        let areas = [SCREEN];
        // The zone covers the whole screen: nothing gets round, but that is no report.
        let st = stage(&areas, Some(SCREEN));
        let (via, failed) = round_zone((1000, 500), (100, 100), &st);
        assert!(via.is_empty() && !failed);
        // Standing clear, the same failure is reported.
        let zone = Rect::new(0, 300, 1920, 780);
        let st = stage(&areas, Some(zone));
        assert!(round_zone((100, 100), (100, 940), &st).1);
    }

    #[test]
    fn flight_clear_of_zone_has_no_via() {
        let areas = [SCREEN];
        let st = stage(&areas, Some(Rect::new(800, 600, 400, 300)));
        assert_eq!(
            route((100, 100), (1700, 100), &st),
            Route::Fly {
                to: (1700, 100),
                via: Vec::new()
            }
        );
        let st = stage(&areas, None);
        assert!(matches!(
            route((100, 940), (1700, 100), &st),
            Route::Fly { ref via, .. } if via.is_empty()
        ));
    }

    #[test]
    fn via_falls_back_beside_when_no_room_above() {
        let areas = [SCREEN];
        // Touches the top of the area: no room above.
        let zone = Rect::new(600, 0, 600, 600);
        let st = stage(&areas, Some(zone));
        let (from, to) = ((100, 940), (1500, 300));
        let Route::Fly { via, .. } = route(from, to, &st) else {
            panic!("a flight");
        };
        assert_eq!(via.len(), 1);
        let via = via[0];
        let band = |a: (i32, i32), b: (i32, i32)| st.rect_at(a).union(&st.rect_at(b));
        assert!(!zone.intersects(&band(from, via)));
        assert!(!zone.intersects(&band(via, to)));
        assert!(
            via.0 + SIZE.0 <= zone.x || via.0 >= zone.x + zone.w,
            "beside"
        );
    }

    #[test]
    fn route_flies_between_monitors() {
        let areas = [Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 1920, 1080)];
        let st = stage(&areas, None);
        assert_eq!(
            route((1000, 940), (2500, 940), &st),
            Route::Fly {
                to: (2500, 940),
                via: Vec::new()
            }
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
