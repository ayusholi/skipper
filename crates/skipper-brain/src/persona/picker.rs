//! Chooses a line by event and sass level, avoiding recent ones, and fills placeholders.

use std::collections::VecDeque;

use super::bank::Bank;
#[cfg(test)]
use super::event::Event;

/// A line isn't repeated while it's among this many most recent ones.
const REMEMBER: usize = 10;

pub struct Picker {
    bank: Bank,
    rng: fastrand::Rng,
    /// Every distinct line said, as written in the bank; newest last.
    said: VecDeque<String>,
}

impl Picker {
    pub fn new(bank: Bank, seed: u64) -> Picker {
        Picker {
            bank,
            rng: fastrand::Rng::with_seed(seed),
            said: VecDeque::new(),
        }
    }

    /// By event and sass level.
    #[cfg(test)]
    fn pick(&mut self, event: Event, sass: u8, vars: &[(&str, &str)]) -> Option<String> {
        let lines = self.bank.lines(event, sass).to_vec();
        self.choose(&lines, vars)
    }

    pub fn bank(&self) -> &Bank {
        &self.bank
    }

    /// A filled-in line from `lines`, or None if none of them can be filled. When
    /// every one is recent, the one said longest ago comes round again.
    pub fn choose(&mut self, lines: &[String], vars: &[(&str, &str)]) -> Option<String> {
        let usable: Vec<(&String, String)> = lines
            .iter()
            .filter_map(|l| Some((l, fill(l, vars)?)))
            .collect();
        // Position in the history, newest last; None = never said (or long forgotten).
        let when = |line: &String| self.said.iter().position(|s| s == line);
        let recent_from = self.said.len().saturating_sub(REMEMBER);
        let fresh: Vec<usize> = (0..usable.len())
            .filter(|&i| when(usable[i].0).is_none_or(|at| at < recent_from))
            .collect();
        let chosen = if fresh.is_empty() {
            (0..usable.len()).min_by_key(|&i| when(usable[i].0))?
        } else {
            fresh[self.rng.usize(..fresh.len())]
        };
        let (template, line) = (usable[chosen].0.clone(), usable[chosen].1.clone());
        self.said.retain(|s| *s != template);
        self.said.push_back(template);
        if self.said.len() > REMEMBER {
            self.said.pop_front();
        }
        Some(line)
    }
}

/// `line` with every `{name}` replaced, or None if a value is missing.
fn fill(line: &str, vars: &[(&str, &str)]) -> Option<String> {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after.split_once('}')?;
        let (_, value) = vars.iter().find(|(n, _)| *n == name)?;
        out.push_str(before);
        out.push_str(value);
        rest = after;
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker(click: &[&str]) -> Picker {
        let lines: Vec<String> = click.iter().map(|l| format!("{l:?}")).collect();
        let text = format!("[click]\nsass1 = [{}]\n", lines.join(", "));
        Picker::new(Bank::parse(&text).unwrap(), 11)
    }

    fn click(p: &mut Picker) -> String {
        p.pick(Event::Click, 1, &[]).unwrap()
    }

    #[test]
    fn never_repeats_one_of_the_last_ten() {
        let names: Vec<String> = (0..14).map(|i| format!("line {i}")).collect();
        let mut p = picker(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let said: Vec<String> = (0..500).map(|_| click(&mut p)).collect();
        for w in said.windows(11) {
            assert!(!w[..10].contains(&w[10]), "{w:?}");
        }
    }

    /// Fewer lines than the memory: use each once before any comes back.
    #[test]
    fn small_group_reuses_the_longest_unsaid_line() {
        let mut p = picker(&["a", "b", "c", "d", "e"]);
        let said: Vec<String> = (0..50).map(|_| click(&mut p)).collect();
        for w in said.windows(5) {
            let mut five = w.to_vec();
            five.sort();
            assert_eq!(five, ["a", "b", "c", "d", "e"]);
        }
    }

    #[test]
    fn picks_only_from_the_asked_sass_level() {
        let bank = Bank::parse("[click]\nsass0 = [\"polite\"]\nsass3 = [\"commander\"]\n");
        let mut p = Picker::new(bank.unwrap(), 1);
        assert_eq!(p.pick(Event::Click, 0, &[]).unwrap(), "polite");
        assert_eq!(p.pick(Event::Click, 3, &[]).unwrap(), "commander");
        assert_eq!(p.pick(Event::Click, 1, &[]), None, "empty group");
        assert_eq!(p.pick(Event::Error, 0, &[]), None, "missing event");
    }

    #[test]
    fn fills_placeholders() {
        let vars = [("app", "Files"), ("minutes", "20")];
        assert_eq!(
            fill("{app}: idle {minutes} min. {app}.", &vars).unwrap(),
            "Files: idle 20 min. Files."
        );
        // Braces inside a value are text, not another placeholder.
        assert_eq!(
            fill("Due: {task}.", &[("task", "fix {app}")]).unwrap(),
            "Due: fix {app}."
        );
        assert_eq!(fill("Close {app}?", &[]), None);
    }

    #[test]
    fn skips_lines_it_cannot_fill() {
        let mut p = picker(&["{minutes} minutes in.", "Stand up."]);
        for _ in 0..5 {
            assert_eq!(click(&mut p), "Stand up.");
        }
    }
}
