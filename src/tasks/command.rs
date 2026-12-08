//! What can be typed into the input box. Parsed here, on the laptop.

use std::time::Duration;

use crate::config::TimeOfDay;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    RemindIn(Duration, String),
    RemindAt(TimeOfDay, String),
    Timer(Duration),
    List,
    Cancel(u32),
    Quiet,
    WakeUp,
}

/// Shown when something isn't understood.
pub const EXAMPLES: [&str; 5] = [
    "remind me in 25m to stretch",
    "remind me at 18:30 to call mum",
    "timer 10m",
    "list",
    "cancel 1",
];

/// Longest wait that's accepted.
const MAX: u64 = 30 * 24 * 3600;

/// None = didn't catch that.
pub fn parse(input: &str) -> Option<Command> {
    let words: Vec<&str> = input.split_whitespace().collect();
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    match lower.as_slice() {
        ["list"] => Some(Command::List),
        ["quiet"] => Some(Command::Quiet),
        ["wake", "up"] => Some(Command::WakeUp),
        ["cancel", n] => n
            .trim_start_matches('#')
            .parse()
            .ok()
            .filter(|&n| n > 0)
            .map(Command::Cancel),
        ["timer", rest @ ..] => duration(rest).map(Command::Timer),
        ["remind", "me", kind @ ("in" | "at"), rest @ ..] => {
            let to = rest.iter().position(|w| *w == "to")?;
            // The task as typed, not lowercased.
            let task = words[3 + to + 1..].join(" ");
            if task.is_empty() {
                return None;
            }
            let when = &rest[..to];
            if *kind == "in" {
                Some(Command::RemindIn(duration(when)?, task))
            } else {
                let [time] = when else { return None };
                let time = TimeOfDay::try_from(time.to_string()).ok()?;
                Some(Command::RemindAt(time, task))
            }
        }
        _ => None,
    }
}

/// "25m", "1h30m", "2 hours", "1 hour 15 minutes".
fn duration(words: &[&str]) -> Option<Duration> {
    let text = words.concat();
    let mut rest = text.as_str();
    let mut total: u64 = 0;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        let n: u64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let letters = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let unit = match &rest[..letters] {
            "s" | "sec" | "secs" | "second" | "seconds" => 1,
            "m" | "min" | "mins" | "minute" | "minutes" => 60,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
            _ => return None,
        };
        rest = &rest[letters..];
        total = total.checked_add(n.checked_mul(unit)?)?;
    }
    (1..=MAX)
        .contains(&total)
        .then(|| Duration::from_secs(total))
}

/// "1h30m", for saying back.
pub fn short_duration(d: Duration) -> String {
    let secs = d.as_secs();
    [(secs / 3600, "h"), (secs / 60 % 60, "m"), (secs % 60, "s")]
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn at(hour: u8, minute: u8) -> TimeOfDay {
        TimeOfDay { hour, minute }
    }

    #[test]
    fn the_commands_as_written() {
        use Command::*;
        for (text, command) in [
            (
                "remind me in 25m to stretch",
                RemindIn(secs(1500), "stretch".into()),
            ),
            (
                "remind me at 18:30 to call mum",
                RemindAt(at(18, 30), "call mum".into()),
            ),
            ("timer 10m", Timer(secs(600))),
            ("list", List),
            ("cancel 3", Cancel(3)),
            ("quiet", Quiet),
            ("wake up", WakeUp),
        ] {
            assert_eq!(parse(text), Some(command), "{text}");
        }
    }

    #[test]
    fn spacing_and_case_do_not_matter_but_the_task_is_kept_as_typed() {
        assert_eq!(
            parse("  Remind  Me IN 2 hours TO Email Dr. Rao  "),
            Some(Command::RemindIn(secs(7200), "Email Dr. Rao".into()))
        );
        assert_eq!(parse("WAKE   UP"), Some(Command::WakeUp));
        assert_eq!(parse("cancel #2"), Some(Command::Cancel(2)));
    }

    #[test]
    fn durations() {
        for (text, n) in [
            ("90s", 90),
            ("1h", 3600),
            ("1h30m", 5400),
            ("1h 30m", 5400),
            ("5 min", 300),
            ("5 minutes", 300),
            ("1 hour 15 minutes", 4500),
            ("45 sec", 45),
        ] {
            assert_eq!(
                parse(&format!("timer {text}")),
                Some(Command::Timer(secs(n))),
                "{text}"
            );
        }
    }

    #[test]
    fn nonsense_is_not_guessed_at() {
        for text in [
            "",
            "hello",
            "timer",
            "timer 10",
            "timer 0m",
            "timer m",
            "timer 10m please",
            "timer 999999999999999999h",
            "timer 800h",
            "remind me in 25m",
            "remind me in 25m to",
            "remind me in soon to stretch",
            "remind me at 25:00 to sleep",
            "remind me at 6pm to cook",
            "remind me to stretch",
            "cancel",
            "cancel 0",
            "cancel all",
            "list everything",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn every_example_parses() {
        for e in EXAMPLES {
            assert!(parse(e).is_some(), "{e}");
        }
    }

    #[test]
    fn durations_read_back_short() {
        for (n, text) in [
            (90, "1m30s"),
            (600, "10m"),
            (3600, "1h"),
            (5400, "1h30m"),
            (45, "45s"),
        ] {
            assert_eq!(short_duration(secs(n)), text);
        }
    }
}
