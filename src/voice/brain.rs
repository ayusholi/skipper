//! "What should Skipper say?" Today: a shuffled deck of local lines.
//! Later: an LLM-backed personality and proactive reminders implement the same trait.

use crate::voice::lines::LINES;

pub trait Brain {
    /// Something to say when the user clicks Skipper.
    fn on_click(&mut self) -> String;
}

/// Deals lines like a shuffled deck: every line once per round, never the same
/// line twice in a row (even across rounds).
pub struct LocalLines {
    rng: fastrand::Rng,
    deck: Vec<&'static str>,
    last: Option<&'static str>,
}

impl LocalLines {
    pub fn new(seed: u64) -> LocalLines {
        LocalLines {
            rng: fastrand::Rng::with_seed(seed),
            deck: Vec::new(),
            last: None,
        }
    }
}

impl Brain for LocalLines {
    fn on_click(&mut self) -> String {
        if self.deck.is_empty() {
            self.deck = LINES.to_vec();
            self.rng.shuffle(&mut self.deck);
            // We deal from the end; don't open a round with the line we just said.
            if self.deck.len() > 1 && self.deck.last().copied() == self.last {
                self.deck.swap(0, LINES.len() - 1);
            }
        }
        let line = self.deck.pop().expect("deck was just refilled");
        self.last = Some(line);
        line.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_lines_never_repeats_back_to_back() {
        let mut b = LocalLines::new(7);
        let said: Vec<String> = (0..200).map(|_| b.on_click()).collect();
        assert!(said.windows(2).all(|w| w[0] != w[1]));
        assert!(said.iter().all(|s| LINES.contains(&s.as_str())));
    }

    #[test]
    fn local_lines_uses_every_line_each_round() {
        let mut b = LocalLines::new(3);
        let mut round: Vec<String> = (0..LINES.len()).map(|_| b.on_click()).collect();
        round.sort();
        round.dedup();
        assert_eq!(round.len(), LINES.len());
    }
}
