//! Skipper's local one-liners. Original lines only.

pub const LINES: [&str; 18] = [
    "Oh good, you clicked me. My day is finally complete.",
    "I'm not lazy. I'm in energy-saving mode. Permanently.",
    "Your desktop is a mess. I say that with love. Mostly.",
    "Beep boop. That's robot for 'what now?'",
    "I've seen your browser tabs. We need to talk.",
    "Sure, poke the robot. Very mature.",
    "I run on electricity and pure disappointment.",
    "Loading enthusiasm... 3%... connection lost.",
    "I'd help, but that sounds like a you problem.",
    "Fun fact: I can't be fired. Can you say the same?",
    "Another click? Should I start charging per poke?",
    "I'm the most productive thing on this screen. Think about it.",
    "Don't worry, I'm judging you quietly.",
    "My antenna picks up one signal: you, procrastinating.",
    "I'd roll my eyes, but they're pixels. Just imagine it.",
    "Hey! Hands off the merchandise.",
    "Somewhere a server is working hard. I am not that server.",
    "I'm small, shiny, and completely unimpressed.",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_eighteen_and_short() {
        assert_eq!(LINES.len(), 18);
        for l in LINES {
            assert!(l.chars().count() <= 70, "too long: {l}");
        }
        let mut sorted = LINES.to_vec();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 18, "lines must be unique");
    }
}
