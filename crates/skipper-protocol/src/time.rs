//! A time of day, as written in the config and typed in commands.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A wall-clock time, written `"HH:MM"` in the file.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
}

impl TryFrom<String> for TimeOfDay {
    type Error = String;

    fn try_from(text: String) -> Result<TimeOfDay, String> {
        let number = |s: &str, below: u8| {
            let digits = (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
            digits
                .then(|| s.parse().ok())
                .flatten()
                .filter(|&n| n < below)
        };
        text.split_once(':')
            .and_then(|(h, m)| {
                Some(TimeOfDay {
                    hour: number(h, 24)?,
                    minute: number(m, 60)?,
                })
            })
            .ok_or_else(|| format!("{text:?} is not a time like \"23:00\""))
    }
}

impl fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

impl From<TimeOfDay> for String {
    fn from(t: TimeOfDay) -> String {
        t.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_hh_mm() {
        let t = TimeOfDay::try_from("8:05".to_string()).unwrap();
        assert_eq!((t.hour, t.minute, t.to_string().as_str()), (8, 5, "08:05"));
        assert_eq!(serde_json::to_string(&t).unwrap(), "\"08:05\"");
    }

    #[test]
    fn nonsense_times_are_rejected() {
        for bad in ["24:00", "08:60", "8", "ab:cd", "+8:00"] {
            assert!(TimeOfDay::try_from(bad.to_string()).is_err(), "{bad}");
        }
    }
}
