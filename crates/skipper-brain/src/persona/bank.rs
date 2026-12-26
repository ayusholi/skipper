//! The quip bank, `assets/quips.toml`, compiled into the binary. Besides the four
//! sass levels a group may have `sharp` lines (irritated) and `smug` ones (proud).

use std::collections::HashMap;

use super::event::Event;

const BUILTIN: &str = include_str!("../../assets/quips.toml");

const LISTS: [&str; 6] = ["sass0", "sass1", "sass2", "sass3", "sharp", "smug"];
const SHARP: usize = 4;
const SMUG: usize = 5;

/// Lines by event, then list.
#[derive(Debug, Default)]
pub struct Bank {
    groups: HashMap<Event, [Vec<String>; 6]>,
}

impl Bank {
    /// Unknown table or list names are errors, so a typo can't silently drop lines.
    pub fn parse(text: &str) -> Result<Bank, String> {
        let tables: HashMap<String, HashMap<String, Vec<String>>> =
            toml::from_str(text).map_err(|e| e.to_string())?;
        let mut bank = Bank::default();
        for (name, levels) in tables {
            let event = *Event::ALL
                .iter()
                .find(|e| e.key() == name)
                .ok_or_else(|| format!("unknown event [{name}]"))?;
            let group = bank.groups.entry(event).or_default();
            for (level, lines) in levels {
                let slot = LISTS
                    .iter()
                    .position(|s| *s == level)
                    .ok_or_else(|| format!("unknown list {level} in [{name}]"))?;
                group[slot] = lines;
            }
        }
        Ok(bank)
    }

    /// The shipped bank. A broken one leaves Skipper mute rather than dead.
    pub fn builtin() -> Bank {
        Bank::parse(BUILTIN).unwrap_or_else(|e| {
            tracing::error!("quip bank is broken, Skipper will stay quiet: {e}");
            Bank::default()
        })
    }

    pub fn lines(&self, event: Event, sass: u8) -> &[String] {
        self.list(event, usize::from(sass.min(3)))
    }

    /// For when he's irritated; often empty.
    pub fn sharp(&self, event: Event) -> &[String] {
        self.list(event, SHARP)
    }

    /// For when he's proud; often empty.
    pub fn smug(&self, event: Event) -> &[String] {
        self.list(event, SMUG)
    }

    fn list(&self, event: Event, slot: usize) -> &[String] {
        self.groups.get(&event).map_or(&[], |g| &g[slot])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_group_has_five_to_eight_lines() {
        let bank = Bank::parse(BUILTIN).unwrap();
        for &e in Event::ALL {
            for sass in 0..=3 {
                let n = bank.lines(e, sass).len();
                assert!((5..=8).contains(&n), "{} sass{sass}: {n}", e.key());
            }
        }
    }

    #[test]
    fn lines_are_unique_short_and_plain() {
        let bank = Bank::parse(BUILTIN).unwrap();
        let mut seen = std::collections::HashSet::new();
        for &e in Event::ALL {
            let all = (0..=3)
                .map(|s| bank.lines(e, s))
                .chain([bank.sharp(e), bank.smug(e)]);
            for list in all {
                for l in list {
                    assert!(seen.insert(l.clone()), "said twice: {l}");
                    assert!(l.chars().count() <= 90, "too long: {l}");
                    assert!(l.is_ascii() && !l.contains('!'), "not deadpan: {l}");
                }
            }
        }
    }

    /// Only placeholders the event can actually supply.
    #[test]
    fn placeholders_match_their_event() {
        let bank = Bank::parse(BUILTIN).unwrap();
        for &e in Event::ALL {
            let allowed: &[&str] = match e {
                Event::ReminderDue => &["task"],
                Event::BreakNudge => &["minutes"],
                Event::AppIdle => &["app", "minutes", "mb"],
                Event::AppClosed | Event::AppStillOpen => &["app"],
                Event::ReminderOverdue | Event::ReminderSet => &["task", "when"],
                Event::ReminderCancelled => &["task"],
                Event::NoSuchReminder => &["number"],
                Event::NotUnderstood => &["example"],
                Event::Status => &["mood"],
                Event::SassSet => &["level"],
                Event::Muted => &["topic", "days"],
                Event::MuteUnknown => &["topic"],
                Event::MailNudge => &["mail"],
                Event::WorkRepo => &["repo", "branch", "last"],
                Event::WorkApp => &["app"],
                Event::FocusStart => &["task", "length"],
                Event::Drift => &["app", "minutes"],
                Event::FocusOver | Event::TaskDone | Event::WelcomeBack => &["task"],
                _ => &[],
            };
            let all = (0..=3)
                .map(|s| bank.lines(e, s))
                .chain([bank.sharp(e), bank.smug(e)]);
            for list in all {
                for l in list {
                    for part in l.split('{').skip(1) {
                        let name = part.split_once('}').expect("unclosed brace").0;
                        assert!(allowed.contains(&name), "{}: {l}", e.key());
                    }
                    // The useful part must always be there.
                    let must = match e {
                        Event::ReminderDue => "{task}",
                        Event::AppIdle => "{mb}",
                        Event::AppClosed | Event::AppStillOpen | Event::Drift => "{app}",
                        Event::ReminderOverdue | Event::ReminderSet | Event::ReminderCancelled => {
                            "{task}"
                        }
                        Event::NotUnderstood => "{example}",
                        Event::Status => "{mood}",
                        Event::SassSet => "{level}",
                        Event::Muted | Event::MuteUnknown => "{topic}",
                        Event::MailNudge => "{mail}",
                        Event::WorkRepo => "{repo}",
                        Event::WorkApp => "{app}",
                        Event::FocusStart
                        | Event::FocusOver
                        | Event::TaskDone
                        | Event::WelcomeBack => "{task}",
                        _ => "",
                    };
                    assert!(l.contains(must), "{}: no {must} in {l}", e.key());
                }
            }
        }
    }

    /// "topic" and "mood" are filled with lowercase words, so they can't open a
    /// sentence.
    #[test]
    fn lowercase_words_never_start_a_sentence() {
        let bank = Bank::parse(BUILTIN).unwrap();
        for &e in Event::ALL {
            for l in (0..=3).flat_map(|s| bank.lines(e, s)) {
                for blank in ["{topic}", "{mood}"] {
                    for (at, _) in l.match_indices(blank) {
                        let before = l[..at].trim_end();
                        assert!(
                            !(before.is_empty() || before.ends_with(['.', '?'])),
                            "{}: {l}",
                            e.key()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_group_names_are_rejected() {
        assert!(Bank::parse("[clik]\nsass0 = [\"x\"]\n").is_err());
        assert!(Bank::parse("[click]\nsass4 = [\"x\"]\n").is_err());
        assert!(Bank::parse("not toml [").is_err());
    }
}
