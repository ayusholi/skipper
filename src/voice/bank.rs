//! The offline quip bank, `assets/quips.toml`, compiled into the binary.

use std::collections::HashMap;

use super::Event;

const BUILTIN: &str = include_str!("../../assets/quips.toml");

/// Lines by event, then sass level 0..=3.
#[derive(Debug, Default)]
pub struct Bank {
    groups: HashMap<Event, [Vec<String>; 4]>,
}

impl Bank {
    /// Unknown table or list names are errors, so a typo can't silently drop lines.
    pub fn parse(text: &str) -> Result<Bank, String> {
        let tables: HashMap<String, HashMap<String, Vec<String>>> =
            toml::from_str(text).map_err(|e| e.to_string())?;
        let mut bank = Bank::default();
        for (name, levels) in tables {
            let event = Event::ALL
                .into_iter()
                .find(|e| e.key() == name)
                .ok_or_else(|| format!("unknown event [{name}]"))?;
            let group = bank.groups.entry(event).or_default();
            for (level, lines) in levels {
                let slot = ["sass0", "sass1", "sass2", "sass3"]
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
            log!("quip bank is broken, Skipper will stay quiet: {e}");
            Bank::default()
        })
    }

    pub fn lines(&self, event: Event, sass: u8) -> &[String] {
        self.groups
            .get(&event)
            .map_or(&[], |g| &g[usize::from(sass.min(3))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_group_has_five_to_eight_lines() {
        let bank = Bank::parse(BUILTIN).unwrap();
        for e in Event::ALL {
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
        for e in Event::ALL {
            for sass in 0..=3 {
                for l in bank.lines(e, sass) {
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
        for e in Event::ALL {
            let allowed: &[&str] = match e {
                Event::ReminderDue => &["task"],
                Event::BreakNudge => &["minutes"],
                Event::AppIdle => &["app", "minutes", "mb"],
                Event::AppClosed | Event::AppStillOpen => &["app"],
                Event::ReminderOverdue | Event::ReminderSet => &["task", "when"],
                Event::ReminderCancelled => &["task"],
                Event::NoSuchReminder => &["number"],
                Event::NotUnderstood => &["example"],
                _ => &[],
            };
            for sass in 0..=3 {
                for l in bank.lines(e, sass) {
                    for part in l.split('{').skip(1) {
                        let name = part.split_once('}').expect("unclosed brace").0;
                        assert!(allowed.contains(&name), "{}: {l}", e.key());
                    }
                    // The useful part must always be there.
                    let must = match e {
                        Event::ReminderDue => "{task}",
                        Event::AppIdle => "{mb}",
                        Event::AppClosed | Event::AppStillOpen => "{app}",
                        Event::ReminderOverdue | Event::ReminderSet | Event::ReminderCancelled => {
                            "{task}"
                        }
                        Event::NotUnderstood => "{example}",
                        _ => "",
                    };
                    assert!(l.contains(must), "{}: no {must} in {l}", e.key());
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
