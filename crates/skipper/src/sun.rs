//! Whether the sun is down here. Worked out from the clock and the city the time zone is
//! named after, so nothing is asked of the internet.

use std::sync::OnceLock;

use crate::config::local_now;

/// Which city is where, by time zone. Comes with every Linux.
const CITIES: &str = "/usr/share/zoneinfo/zone.tab";
/// The sun's middle is this far below the horizon as its upper edge goes, degrees.
const EDGE: f64 = -0.833;

/// Degrees north and east.
type Spot = (f64, f64);

/// shortcut: a city at the other end of a wide time zone is up to an hour out; let the
/// place be set in config.toml if that's ever noticed.
pub fn is_down() -> bool {
    static HERE: OnceLock<Option<Spot>> = OnceLock::new();
    let here = HERE.get_or_init(|| {
        let zone = jiff::tz::TimeZone::system();
        let spot = std::fs::read_to_string(CITIES)
            .ok()
            .and_then(|cities| find(&cities, zone.iana_name()?));
        if spot.is_none() {
            log!("don't know where this time zone is: taking 19:00 to 7:00 as night");
        }
        spot
    });
    match here {
        Some(spot) => height(*spot, jiff::Timestamp::now().as_second()) < EDGE,
        None => !(7..19).contains(&local_now().hour),
    }
}

fn find(cities: &str, zone: &str) -> Option<Spot> {
    let mut lines = cities.lines().map(|line| line.split('\t'));
    let spot = lines.find_map(|mut line| {
        let spot = line.nth(1)?;
        (line.next()? == zone).then_some(spot)
    })?;
    // Such as +513030-0000731: degrees, minutes and perhaps seconds, north then east.
    let east = spot.rfind(['+', '-']).filter(|at| *at > 0)?;
    let (north, east) = spot.split_at_checked(east)?;
    Some((degrees(north, 2)?, degrees(east, 3)?))
}

/// `long`: how many figures the whole degrees have.
fn degrees(text: &str, long: usize) -> Option<f64> {
    let sign = if text.starts_with('-') { -1.0 } else { 1.0 };
    let part = |from: usize, to: usize| text.get(from..to)?.parse::<f64>().ok();
    let end = 1 + long;
    let seconds = part(end + 2, end + 4).unwrap_or(0.0);
    Some(sign * (part(1, end)? + part(end, end + 2)? / 60.0 + seconds / 3600.0))
}

/// How high the sun stands, degrees, at a time in seconds since 1970. The Astronomical
/// Almanac's short formulas, good to a hundredth of a degree.
fn height((north, east): Spot, time: i64) -> f64 {
    let days = time as f64 / 86400.0 - 10957.5;
    let mean = 280.460 + 0.985_647_4 * days;
    let round = (357.528 + 0.985_600_3 * days).to_radians();
    let along = (mean + 1.915 * round.sin() + 0.020 * (2.0 * round).sin()).to_radians();
    let tipped = 23.439_f64.to_radians();
    let up = (tipped.sin() * along.sin()).asin();
    let across = (tipped.cos() * along.sin()).atan2(along.cos());
    let turned = (280.460_618 + 360.985_647_366 * days + east).to_radians() - across;
    let north = north.to_radians();
    let high = north.sin() * up.sin() + north.cos() * up.cos() * turned.cos();
    high.asin().to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONDON: Spot = (51.508, -0.125);
    const SYDNEY: Spot = (-33.867, 151.217);
    const TROMSO: Spot = (69.65, 18.96);

    fn down(spot: Spot, at: &str) -> bool {
        let at: jiff::Timestamp = at.parse().unwrap();
        height(spot, at.as_second()) < EDGE
    }

    #[test]
    fn it_sets_and_rises_when_the_almanac_says() {
        // Up at the first time and down at the second, or the other way round.
        for (spot, up, dark) in [
            (LONDON, "2026-12-26T15:50:00Z", "2026-12-26T16:03:00Z"),
            (LONDON, "2026-12-26T08:12:00Z", "2026-12-26T07:59:00Z"),
            (LONDON, "2026-06-21T20:15:00Z", "2026-06-21T20:28:00Z"),
            (LONDON, "2026-06-21T03:50:00Z", "2026-06-21T03:36:00Z"),
            (SYDNEY, "2026-12-26T09:01:00Z", "2026-12-26T09:14:00Z"),
        ] {
            assert!(!down(spot, up), "{spot:?} {up}");
            assert!(down(spot, dark), "{spot:?} {dark}");
        }
    }

    #[test]
    fn far_north_it_may_not_rise_or_set_all_day() {
        for hour in 0..24 {
            assert!(down(TROMSO, &format!("2026-12-21T{hour:02}:00:00Z")));
            assert!(!down(TROMSO, &format!("2026-06-21T{hour:02}:00:00Z")));
        }
    }

    #[test]
    fn a_time_zone_is_looked_up_by_its_city() {
        let table = "# code\tspot\tzone\n\
            GB\t+513030-0000731\tEurope/London\n\
            AU\t-3352+15113\tAustralia/Sydney\tNew South Wales\n\
            XX\tbroken\tNo/Where\nXY\t+51-1\tToo/Short\nXZ\n";
        let near = |zone, (n, e): Spot| {
            let (north, east) = find(table, zone).unwrap();
            assert!(
                (north - n).abs() < 0.01 && (east - e).abs() < 0.01,
                "{zone}"
            );
        };
        near("Europe/London", LONDON);
        near("Australia/Sydney", SYDNEY);
        for zone in ["No/Where", "Too/Short", "Etc/UTC", ""] {
            assert_eq!(find(table, zone), None, "{zone}");
        }
    }
}
