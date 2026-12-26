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
    /// How much he says unasked, 0 to 3.
    Talk(u8),
    /// How often he finds himself something to do, 0 to 3.
    Activity(u8),
    /// Open the control panel.
    Panel,
    /// A fact to keep, as typed.
    Remember(String),
    Forget(String),
    /// A link or a note for the crate, as typed.
    Keep(String),
    /// What is in the crate, or take out the one with this number.
    Crate(Option<u32>),
    /// What he knows, about this or at all.
    Recall(Option<String>),
    Thanks,
    /// An app by the name the user calls it, lowercased. The body works out which.
    Open(String),
    Close(String),
    /// Today's tasks as typed, the main one first. Never empty.
    Plan(Vec<String>),
    Tasks,
    AddTask(String),
    /// A task's number, or words from it; None = the one in hand.
    Done(Option<String>),
    Drop(String),
    /// Cut this task into small steps.
    Split(String),
    /// How the day went, 1 to 10.
    Rate(u8),
    /// How long, and on what, when said.
    Focus(Option<Duration>, Option<String>),
    StopFocus,
    Debrief,
    /// Screen time and apps, today or this week.
    Today,
    Week,
    /// What he has found that looks like a task.
    Found,
    /// Jobs, which he does by himself: a question for the web...
    Research(String),
    /// ...what has been going on in this repository...
    CatchUp(String),
    /// ...and a small change in one.
    Fix {
        what: String,
        repo: String,
    },
    Jobs,
    /// Stop the job with this number, or the one under way.
    StopJob(Option<u32>),
    StopJobs,
    /// Who is in the crew, and on what.
    Crew,
    /// "scout: research desks": a job for the one with this name.
    Give {
        to: String,
        job: Box<Command>,
    },
    /// Didn't catch that.
    Unknown,
}

/// Shown when something isn't understood.
pub const EXAMPLES: [&str; 9] = [
    "focus 45m on the report",
    "plan the report, call the bank",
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
        ["talk", level @ ("0" | "1" | "2" | "3")] => level.parse().ok().map(Command::Talk),
        ["activity", level @ ("0" | "1" | "2" | "3")] => level.parse().ok().map(Command::Activity),
        // Before `open`, which would look for an app called that.
        ["panel"] | ["control", "panel"] => Some(Command::Panel),
        ["open", rest @ ..]
            if matches!(
                rest.strip_prefix(&["the"]).unwrap_or(rest),
                ["panel"] | ["control", "panel"]
            ) =>
        {
            Some(Command::Panel)
        }
        // "Remember to" is a task; anything else is a fact.
        ["remember", "to", _, ..] => Some(Command::AddTask(words[2..].join(" "))),
        ["remember", "that", _, ..] => Some(Command::Remember(words[2..].join(" "))),
        ["remember", _, ..] => Some(Command::Remember(words[1..].join(" "))),
        ["forget", "that" | "about", _, ..] => Some(Command::Forget(words[2..].join(" "))),
        ["forget", _, ..] => Some(Command::Forget(words[1..].join(" "))),
        ["keep", _, ..] => Some(Command::Keep(words[1..].join(" "))),
        ["crate"] => Some(Command::Crate(None)),
        ["crate", n] => {
            let n = n.trim_start_matches('#').parse().ok().filter(|&n| n > 0);
            n.map(|n| Command::Crate(Some(n)))
        }
        ["memory" | "memories"] => Some(Command::Recall(None)),
        [
            "what",
            "do",
            "you",
            "know" | "remember" | "know?" | "remember?",
            rest @ ..,
        ] => match rest {
            [] => Some(Command::Recall(None)),
            ["about", _, ..] => {
                let about = words[5..].join(" ");
                Some(Command::Recall(Some(about.trim_end_matches('?').into())))
            }
            _ => None,
        },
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
        ["plan" | "tasks"] => Some(Command::Tasks),
        ["plan", ..] => Some(split_tasks(&words[1..].join(" ")))
            .filter(|tasks| !tasks.is_empty())
            .map(Command::Plan),
        ["add" | "task", _, ..] => Some(Command::AddTask(words[1..].join(" "))),
        ["done"] => Some(Command::Done(None)),
        ["done", _, ..] => Some(Command::Done(Some(words[1..].join(" ")))),
        ["drop", _, ..] => Some(Command::Drop(words[1..].join(" "))),
        ["split", "the", _, ..] => Some(Command::Split(words[2..].join(" "))),
        ["split", _, ..] => Some(Command::Split(words[1..].join(" "))),
        ["stop"] | ["stop" | "end", "focus"] => Some(Command::StopFocus),
        ["debrief"] | ["wrap", "up"] => Some(Command::Debrief),
        ["today"] | ["screen", "time"] | ["my", "day"] => Some(Command::Today),
        ["week"] | ["my", "week"] | ["this", "week"] => Some(Command::Week),
        ["found" | "suggest" | "pending"] | ["what", "am", "i", "missing" | "missing?"] => {
            Some(Command::Found)
        }
        ["research", _, ..] => Some(Command::Research(words[1..].join(" "))),
        ["catch", "me", "up", "on", repo @ ..] | ["catch", "up", "on", repo @ ..] => {
            repo_name(repo).map(Command::CatchUp)
        }
        ["fix", rest @ ..] => {
            // The last "in" is the one before the repository.
            let at = rest.iter().rposition(|w| *w == "in").filter(|at| *at > 0)?;
            Some(Command::Fix {
                what: words[1..=at].join(" "),
                repo: repo_name(&rest[at + 1..])?,
            })
        }
        ["jobs"] => Some(Command::Jobs),
        ["crew"] => Some(Command::Crew),
        ["stop", "jobs"] | ["stop", "all", "jobs"] => Some(Command::StopJobs),
        ["stop", "job"] => Some(Command::StopJob(None)),
        ["stop", "job", n] => {
            let n = n.trim_start_matches('#').parse().ok().filter(|&n| n > 0);
            n.map(|n| Command::StopJob(Some(n)))
        }
        // Said the way people say it.
        ["todo" | "todo:", _, ..] => Some(Command::AddTask(words[1..].join(" "))),
        ["need" | "have", "to", _, ..] | ["don't" | "dont", "forget", _, ..]
            if lower[2] != "to" =>
        {
            Some(Command::AddTask(words[2..].join(" ")))
        }
        ["i", "need" | "have" | "want", "to", _, ..]
        | ["don't" | "dont", "forget", "to", _, ..] => Some(Command::AddTask(words[3..].join(" "))),
        ["i", "must", _, ..] => Some(Command::AddTask(words[2..].join(" "))),
        ["focus", rest @ ..] => focus(rest, &words[1..]),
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
        [_, _, ..] if words[0].len() > 1 && words[0].ends_with(':') => {
            let job = recognise(&words[1..].join(" "))?;
            let to = words[0].trim_end_matches(':').to_string();
            use Command::{CatchUp, Fix, Research};
            matches!(job, Research(_) | CatchUp(_) | Fix { .. }).then(|| Command::Give {
                to,
                job: Box::new(job),
            })
        }
        // Last: a lone word may be any of the commands above.
        [n] | ["rate" | "today:", n] | [n, "out", "of", "10"] => {
            let score = n.strip_suffix("/10").unwrap_or(n).trim_end_matches('.');
            let score = score.parse().ok().filter(|n| (1..=10).contains(n));
            score.map(Command::Rate)
        }
        _ => None,
    }
}

/// The day a task is due, as typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Today,
    Tomorrow,
    /// The next one, today included. Monday is 0.
    Weekday(u8),
    /// Year, month, day. Not checked against the calendar.
    Date(i16, i8, i8),
}

/// "pay rent by friday" is "pay rent", due on Friday. A task that is only a day is left as it is.
pub fn split_due(text: &str) -> (String, Option<Due>) {
    let words: Vec<&str> = text.split_whitespace().collect();
    let whole = (words.join(" "), None);
    let Some((last, rest)) = words.split_last() else {
        return whole;
    };
    let last = last.trim_end_matches(['.', '!']).to_lowercase();
    let (rest, by) = match rest.split_last() {
        Some((by, before)) if matches!(by.to_lowercase().as_str(), "by" | "due") => (before, true),
        _ => (rest, false),
    };
    let due = match last.as_str() {
        "today" | "tonight" => Some(Due::Today),
        "tomorrow" => Some(Due::Tomorrow),
        // Without "by" these could be part of the task: "write up monday".
        _ if by => weekday(&last).or_else(|| date(&last)),
        _ => None,
    };
    match due {
        Some(due) if !rest.is_empty() => (rest.join(" "), Some(due)),
        _ => whole,
    }
}

fn weekday(word: &str) -> Option<Due> {
    const DAYS: [&str; 7] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    let long_enough = word.len() >= 3;
    let day = DAYS
        .iter()
        .position(|d| long_enough && d.starts_with(word))?;
    Some(Due::Weekday(day as u8))
}

/// "2026-12-25"
fn date(word: &str) -> Option<Due> {
    let mut parts = word.splitn(3, '-');
    let year = parts.next()?.parse().ok().filter(|y| *y >= 2000)?;
    let (month, day) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some(Due::Date(year, month, day))
}

/// "a, b, c": what's between the commas, without the empty ones.
pub fn split_tasks(text: &str) -> Vec<String> {
    let parts = text.split(',').map(str::trim);
    parts.filter(|t| !t.is_empty()).map(String::from).collect()
}

/// "45m on report", "45", "on report", "report" or nothing. `typed` is `words`
/// before lowercasing.
fn focus(words: &[&str], typed: &[&str]) -> Option<Command> {
    // The longest start that reads as a time; a bare number is minutes.
    let time = |n: usize| match &words[..n] {
        [m] if m.bytes().all(|b| b.is_ascii_digit()) => duration(&[m, "m"]),
        time => duration(time),
    };
    let starts_with_digit = words
        .first()
        .is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit()));
    let (length, used) = if starts_with_digit {
        let used = (1..=words.len()).rev().find(|&n| time(n).is_some())?;
        (time(used), used)
    } else {
        (None, 0)
    };
    let task = &typed[used..];
    let task = match task {
        [first, rest @ ..] if first.eq_ignore_ascii_case("on") => {
            // "on" what?
            (!rest.is_empty()).then_some(())?;
            rest
        }
        _ => task,
    };
    let task = (!task.is_empty()).then(|| task.join(" "));
    Some(Command::Focus(length, task))
}

/// "the hair atelier repo" is "hair atelier".
fn repo_name(words: &[&str]) -> Option<String> {
    let words = words.strip_prefix(&["the"]).unwrap_or(words);
    let name = words.join(" ");
    let name = name.trim_end_matches([',', '.', '!', '?']);
    let name = name.strip_suffix(" repo").unwrap_or(name);
    (!name.is_empty() && words.len() <= MAX_NAME + 1).then(|| name.to_string())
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
    fn splitting_a_task_and_scoring_a_day() {
        for text in ["split the Q4 report", "Split Q4 report"] {
            assert_eq!(parse(text), Command::Split("Q4 report".into()), "{text}");
        }
        for text in ["7", "7/10", "7.", "rate 7", "7 out of 10"] {
            assert_eq!(parse(text), Command::Rate(7), "{text}");
        }
        for text in ["split", "0", "11", "7/12", "-3", "rate it"] {
            assert_eq!(parse(text), Command::Unknown, "{text}");
        }
        assert_eq!(parse("stop"), Command::StopFocus);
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
    fn due_days() {
        use Due::*;
        for (text, task, due) in [
            ("pay rent by Friday", "pay rent", Some(Weekday(4))),
            ("call mum tomorrow", "call mum", Some(Tomorrow)),
            (
                "send it by 2026-12-25.",
                "send it",
                Some(Date(2026, 12, 25)),
            ),
            ("write up monday", "write up monday", None),
            ("stand by me", "stand by me", None),
            ("tomorrow", "tomorrow", None),
            ("by friday", "by friday", None),
            ("", "", None),
        ] {
            assert_eq!(split_due(text), (task.into(), due), "{text}");
        }
    }

    #[test]
    fn a_task_said_in_passing_is_added() {
        for text in [
            "I need to call the Bank",
            "need to call the Bank",
            "don't forget to call the Bank",
            "don't forget call the Bank",
            "todo call the Bank",
            "i must call the Bank",
        ] {
            assert_eq!(
                parse(text),
                Command::AddTask("call the Bank".into()),
                "{text}"
            );
        }
        assert_eq!(parse("i need to"), Command::Unknown);
        assert_eq!(parse("don't forget to"), Command::Unknown);
        assert_eq!(parse("screen time"), Command::Today);
        assert_eq!(parse("week"), Command::Week);
        assert_eq!(parse("pending"), Command::Found);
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
    fn tasks_and_focus() {
        use Command::*;
        let text = |t: &str| Some(t.to_string());
        for (typed, want) in [
            (
                "plan Q4 report, call Mum, , gym",
                Plan(vec!["Q4 report".into(), "call Mum".into(), "gym".into()]),
            ),
            ("plan", Tasks),
            ("tasks", Tasks),
            ("add Email Dr. Rao", AddTask("Email Dr. Rao".into())),
            ("done", Done(None)),
            ("done 2", Done(text("2"))),
            ("done Q4 report", Done(text("Q4 report"))),
            ("drop gym", Drop("gym".into())),
            ("focus", Focus(None, None)),
            ("focus 45m", Focus(Some(secs(2700)), None)),
            ("focus 45", Focus(Some(secs(2700)), None)),
            (
                "Focus 1h 30m on Q4 Report",
                Focus(Some(secs(5400)), text("Q4 Report")),
            ),
            ("focus on Q4 Report", Focus(None, text("Q4 Report"))),
            ("focus Report on tax", Focus(None, text("Report on tax"))),
            ("stop", StopFocus),
            ("stop focus", StopFocus),
            ("debrief", Debrief),
            ("wrap up", Debrief),
            ("plan , ,", Unknown),
            ("add", Unknown),
            ("focus on", Unknown),
            ("focus 45m on", Unknown),
            ("focus 0m", Unknown),
            ("focus 45m report", Focus(Some(secs(2700)), text("report"))),
        ] {
            assert_eq!(parse(typed), want, "{typed}");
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
    fn remembering() {
        let fact = |t: &str| t.to_string();
        for (text, command) in [
            (
                "remember I write best early",
                Command::Remember(fact("I write best early")),
            ),
            (
                "Remember that Priya reads it",
                Command::Remember(fact("Priya reads it")),
            ),
            ("remember to call mum", Command::AddTask(fact("call mum"))),
            ("forget about Priya", Command::Forget(fact("Priya"))),
            (
                "don't forget to call mum",
                Command::AddTask(fact("call mum")),
            ),
            (
                "what do you know about Priya?",
                Command::Recall(Some(fact("Priya"))),
            ),
            ("what do you remember?", Command::Recall(None)),
            (
                "Keep https://Example.com/A",
                Command::Keep(fact("https://Example.com/A")),
            ),
            ("crate", Command::Crate(None)),
            ("crate #2", Command::Crate(Some(2))),
            ("crate 0", Command::Unknown),
            ("keep", Command::Unknown),
            ("memories", Command::Recall(None)),
            ("remember", Command::Unknown),
            ("what do you know how to do", Command::Unknown),
        ] {
            assert_eq!(parse(text), command, "{text}");
        }
    }

    #[test]
    fn the_panel_and_its_dials() {
        for text in [
            "panel",
            "Control panel",
            "open panel",
            "open the control panel",
        ] {
            assert_eq!(parse(text), Command::Panel, "{text}");
        }
        assert_eq!(
            parse("open solar panel"),
            Command::Open("solar panel".into())
        );
        assert_eq!(parse("talk 0"), Command::Talk(0));
        assert_eq!(parse("activity 3"), Command::Activity(3));
        for bad in ["talk", "talk 4", "activity", "activity high"] {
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
    fn jobs() {
        let fix = |what: &str, repo: &str| Command::Fix {
            what: what.into(),
            repo: repo.into(),
        };
        for (text, want) in [
            (
                "research Best desk under 300?",
                Command::Research("Best desk under 300?".into()),
            ),
            (
                "catch me up on the hair atelier repo.",
                Command::CatchUp("hair atelier".into()),
            ),
            ("Catch up on skipper", Command::CatchUp("skipper".into())),
            (
                "fix the Typo in the README in skipper",
                fix("the Typo in the README", "skipper"),
            ),
            ("jobs", Command::Jobs),
            ("crew", Command::Crew),
            ("stop all jobs", Command::StopJobs),
            (
                "Scout: research Best desk under 300?",
                Command::Give {
                    to: "Scout".into(),
                    job: Box::new(Command::Research("Best desk under 300?".into())),
                },
            ),
            (
                "todo: research desks",
                Command::AddTask("research desks".into()),
            ),
            ("scout: open firefox", Command::Unknown),
            ("scout: ada: research desks", Command::Unknown),
            ("stop job", Command::StopJob(None)),
            ("stop job #3", Command::StopJob(Some(3))),
            ("stop", Command::StopFocus),
            // Talk, or tasks, and nothing to spend money on.
            ("fix the tap", Command::Unknown),
            ("fix in skipper", Command::Unknown),
            ("research", Command::Unknown),
            ("catch me up", Command::Unknown),
            ("stop job x", Command::Unknown),
            (
                "add fix the tap in the kitchen",
                Command::AddTask("fix the tap in the kitchen".into()),
            ),
        ] {
            assert_eq!(parse(text), want, "{text}");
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
