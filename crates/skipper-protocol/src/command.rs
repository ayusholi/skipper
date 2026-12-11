//! What can be typed into the input box. A pure function: no clock, no files.

use std::time::Duration;

use crate::TimeOfDay;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// The wait, the task, and whether it was flagged important (a trailing `!`).
    RemindIn(Duration, String, bool),
    RemindAt(TimeOfDay, String, bool),
    Timer(Duration),
    List,
    Cancel(u32),
    Quiet,
    WakeUp,
    /// "stop nagging about breaks for 7 days". No days = the brain's default.
    StopNagging {
        topic: String,
        days: Option<u32>,
    },
    Status,
    /// 0 to 3.
    Sass(u8),
    Thanks,
    /// An app by the name the user calls it, lowercased. The body works out which.
    Open(String),
    Close(String),
    /// Didn't catch that.
    Unknown,
}

/// Shown when something isn't understood.
pub const EXAMPLES: [&str; 7] = [
    "remind me in 25m to stretch",
    "remind me at 18:30 to call mum",
    "timer 10m",
    "list",
    "cancel 1",
    "open firefox",
    "close firefox",
];

/// Longest wait that's accepted.
const MAX: u64 = 30 * 24 * 3600;

/// Never fails: what isn't a command is [`Command::Unknown`].
pub fn parse(input: &str) -> Command {
    recognise(input).unwrap_or(Command::Unknown)
}

fn recognise(input: &str) -> Option<Command> {
    let words: Vec<&str> = input.split_whitespace().collect();
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    match lower.as_slice() {
        ["list"] => Some(Command::List),
        ["quiet"] => Some(Command::Quiet),
        ["wake", "up"] => Some(Command::WakeUp),
        ["status"] => Some(Command::Status),
        ["sass", level @ ("0" | "1" | "2" | "3")] => level.parse().ok().map(Command::Sass),
        ["thank", "you", rest @ ..] | ["thanks" | "cheers", rest @ ..]
            if matches!(
                rest,
                [] | ["skipper" | "skipper!" | "skipper." | "you!" | "you."]
            ) =>
        {
            Some(Command::Thanks)
        }
        // A lone word may end with punctuation.
        [word] if matches!(word.trim_end_matches(['.', '!']), "thanks" | "cheers") => {
            Some(Command::Thanks)
        }
        ["stop", "nagging", "about", rest @ ..] => stop_nagging(rest),
        ["open" | "launch", rest @ ..] => app_name(rest).map(Command::Open),
        ["close" | "quit", rest @ ..] => app_name(rest).map(Command::Close),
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
            let typed = words[3 + to + 1..].join(" ");
            let task = typed.trim_end_matches('!').trim_end();
            let important = task.len() < typed.trim_end().len() && typed.ends_with('!');
            if task.is_empty() {
                return None;
            }
            let task = task.to_string();
            let when = &rest[..to];
            if *kind == "in" {
                Some(Command::RemindIn(duration(when)?, task, important))
            } else {
                let [time] = when else { return None };
                let time = TimeOfDay::try_from(time.to_string()).ok()?;
                Some(Command::RemindAt(time, task, important))
            }
        }
        _ => None,
    }
}

/// Longest app name, in words. Anything longer is a sentence, not a name.
const MAX_NAME: usize = 3;

fn app_name(words: &[&str]) -> Option<String> {
    let words = words.strip_prefix(&["the"]).unwrap_or(words);
    let words = match words.split_last() {
        Some((last, rest)) if last.trim_end_matches(['.', '!']) == "please" => rest,
        _ => words,
    };
    if words.len() > MAX_NAME {
        return None;
    }
    let name = words.join(" ");
    let name = name.trim_end_matches([',', '.', '!']);
    (!name.is_empty()).then(|| name.to_string())
}

/// Longest a topic can be muted for.
const MAX_DAYS: u32 = 365;

/// What follows "stop nagging about": a topic, and perhaps "for N days".
fn stop_nagging(words: &[&str]) -> Option<Command> {
    let (topic, days) = match words {
        [topic @ .., "for", n, unit]
            if matches!(unit.trim_end_matches(['.', '!']), "day" | "days") =>
        {
            let n: u32 = n.parse().ok()?;
            (topic, Some((1..=MAX_DAYS).contains(&n).then_some(n)?))
        }
        // "for" with something else after it isn't a topic.
        _ if words.contains(&"for") => return None,
        _ => (words, None),
    };
    let topic = topic.join(" ");
    let topic = topic.trim_end_matches(['.', '!']);
    (!topic.is_empty()).then(|| Command::StopNagging {
        topic: topic.to_string(),
        days,
    })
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
                RemindIn(secs(1500), "stretch".into(), false),
            ),
            (
                "remind me at 18:30 to call mum",
                RemindAt(at(18, 30), "call mum".into(), false),
            ),
            ("timer 10m", Timer(secs(600))),
            ("list", List),
            ("cancel 3", Cancel(3)),
            ("quiet", Quiet),
            ("wake up", WakeUp),
        ] {
            assert_eq!(parse(text), command, "{text}");
        }
    }

    #[test]
    fn spacing_and_case_do_not_matter_but_the_task_is_kept_as_typed() {
        assert_eq!(
            parse("  Remind  Me IN 2 hours TO Email Dr. Rao  "),
            Command::RemindIn(secs(7200), "Email Dr. Rao".into(), false)
        );
        assert_eq!(parse("WAKE   UP"), Command::WakeUp);
        assert_eq!(parse("cancel #2"), Command::Cancel(2));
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
                Command::Timer(secs(n)),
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
            "quiet please",
            "wake",
            "wake up now",
            "cancel -1",
            "cancel 1 2",
            "cancel 99999999999",
            "remind me at to call",
            "remind me at 18:30",
            "remind me at 18:30 call mum",
            "remind me at 18:60 to call",
            "remind you in 5m to stretch",
            "set a timer 10m",
            "timer -5m",
            "timer 1.5h",
        ] {
            assert_eq!(parse(text), Command::Unknown, "{text:?}");
        }
    }

    #[test]
    fn a_task_may_contain_the_word_to() {
        assert_eq!(
            parse("remind me at 09:00 to go to the bank"),
            Command::RemindAt(at(9, 0), "go to the bank".into(), false)
        );
    }

    #[test]
    fn odd_input_does_not_panic() {
        for text in [
            "\u{0}",
            "remind me in",
            "timer é5m",
            "cancel #",
            "   ",
            "ＬＩＳＴ",
        ] {
            assert_eq!(parse(text), Command::Unknown, "{text:?}");
        }
    }

    #[test]
    fn a_trailing_exclamation_mark_flags_it_important() {
        assert_eq!(
            parse("remind me in 5m to take the tablets!"),
            Command::RemindIn(secs(300), "take the tablets".into(), true)
        );
        assert_eq!(
            parse("remind me at 09:00 to call the bank !!"),
            Command::RemindAt(at(9, 0), "call the bank".into(), true)
        );
        assert_eq!(parse("remind me in 5m to !"), Command::Unknown);
    }

    #[test]
    fn stop_nagging() {
        let stop = |topic: &str, days| Command::StopNagging {
            topic: topic.into(),
            days,
        };
        for (text, want) in [
            ("stop nagging about breaks", stop("breaks", None)),
            (
                "Stop nagging about Breaks for 7 days",
                stop("breaks", Some(7)),
            ),
            (
                "stop nagging about closing apps for 1 day",
                stop("closing apps", Some(1)),
            ),
            ("stop nagging about breaks.", stop("breaks", None)),
        ] {
            assert_eq!(parse(text), want, "{text}");
        }
        for bad in [
            "stop nagging",
            "stop nagging about",
            "stop nagging about for 3 days",
            "stop nagging about breaks for days",
            "stop nagging about breaks for 0 days",
            "stop nagging about breaks for 9999 days",
            "stop nagging about breaks for 3 weeks",
        ] {
            assert_eq!(parse(bad), Command::Unknown, "{bad}");
        }
    }

    #[test]
    fn status_sass_and_thanks() {
        assert_eq!(parse("status"), Command::Status);
        assert_eq!(parse("sass 0"), Command::Sass(0));
        assert_eq!(parse("SASS 3"), Command::Sass(3));
        for text in ["thanks", "Thank you", "thanks skipper!", "cheers."] {
            assert_eq!(parse(text), Command::Thanks, "{text}");
        }
        for bad in [
            "sass",
            "sass 4",
            "sass -1",
            "sass two",
            "status report",
            "no thanks",
        ] {
            assert_eq!(parse(bad), Command::Unknown, "{bad}");
        }
    }

    #[test]
    fn open_and_close() {
        let open = |a: &str| Command::Open(a.into());
        let close = |a: &str| Command::Close(a.into());
        for (text, want) in [
            ("open brave", open("brave")),
            ("Open VS Code", open("vs code")),
            ("launch the terminal.", open("terminal")),
            ("close chrome", close("chrome")),
            ("Quit Firefox!", close("firefox")),
            ("close firefox please", close("firefox")),
            ("open vs code, please.", open("vs code")),
            ("open visual studio code please", open("visual studio code")),
        ] {
            assert_eq!(parse(text), want, "{text}");
        }
        for bad in [
            "open",
            "close",
            "close the",
            "close please",
            "open the pod bay doors for me",
        ] {
            assert_eq!(parse(bad), Command::Unknown, "{bad}");
        }
    }

    #[test]
    fn every_example_parses() {
        for e in EXAMPLES {
            assert_ne!(parse(e), Command::Unknown, "{e}");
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
