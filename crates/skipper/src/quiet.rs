//! Quiet hours. The robot sleeps and keeps its sounds down; this works with or
//! without a brain.

use crate::config::{QuietHours, TimeOfDay};

/// Start is included, end isn't, and they may wrap past midnight.
pub fn contains(hours: &QuietHours, now: TimeOfDay) -> bool {
    let minutes = |t: TimeOfDay| u16::from(t.hour) * 60 + u16::from(t.minute);
    let (start, end, now) = (minutes(hours.start), minutes(hours.end), minutes(now));
    if start <= end {
        (start..end).contains(&now)
    } else {
        now >= start || now < end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: u8, minute: u8) -> TimeOfDay {
        TimeOfDay { hour, minute }
    }

    #[test]
    fn they_may_wrap_past_midnight() {
        let hours = QuietHours::default();
        for (time, quiet) in [
            (at(22, 59), false),
            (at(23, 0), true),
            (at(2, 0), true),
            (at(7, 59), true),
            (at(8, 0), false),
            (at(14, 0), false),
        ] {
            assert_eq!(contains(&hours, time), quiet, "{time}");
        }
    }

    #[test]
    fn or_sit_within_one_day() {
        let hours = QuietHours {
            start: at(13, 0),
            end: at(14, 30),
        };
        assert!(contains(&hours, at(13, 0)) && contains(&hours, at(14, 29)));
        assert!(!contains(&hours, at(12, 59)) && !contains(&hours, at(14, 30)));
    }

    #[test]
    fn equal_start_and_end_means_none() {
        let hours = QuietHours {
            start: at(9, 0),
            end: at(9, 0),
        };
        assert!(!contains(&hours, at(9, 0)) && !contains(&hours, at(21, 0)));
    }
}
