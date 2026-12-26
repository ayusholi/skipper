//! The command box, in the same holo-terminal style as the bubble.

use tiny_skia::{Paint, Pixmap, Rect, Transform};

use super::bubble::draw_panel;
use super::paint::{GLOW, with_alpha};
use super::text::Text;

/// The longest command that can be typed.
const MAX_CHARS: usize = 240;

/// What's been typed.
#[derive(Default)]
pub struct Field {
    text: String,
}

impl Field {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn insert(&mut self, typed: &str) {
        let room = MAX_CHARS.saturating_sub(self.text.chars().count());
        self.text
            .extend(typed.chars().filter(|c| !c.is_control()).take(room));
    }

    pub fn backspace(&mut self) {
        self.text.pop();
    }

    pub fn clear(&mut self) {
        self.text.clear();
    }
}

/// Logical-px metrics.
const WIDTH: f32 = 260.0;
const HEIGHT: f32 = 40.0;
const PAD_X: f32 = 12.0;
const FONT_PX: f32 = 15.0;

const PROMPT: &str = "> ";
/// Shown while nothing has been typed.
pub const HINT: &str = "focus 45m on report";
const TEXT: [u8; 4] = [0xc4, 0xff, 0xef, 0xff];
const DIM: [u8; 4] = [0x72, 0xf5, 0xd6, 0x66];

/// Window size in physical px.
pub fn size(scale: f32) -> (u32, u32) {
    (
        (WIDTH * scale).ceil() as u32,
        (HEIGHT * scale).ceil() as u32,
    )
}

pub fn draw(pm: &mut Pixmap, text: &Text, field: &Field, hint: &str, scale: f32) {
    if draw_panel(pm, None, scale).is_none() {
        return;
    }
    let px = FONT_PX * scale;
    let y = (pm.height() as f32 - text.line_height(px)) / 2.0;
    let left = PAD_X * scale;
    text.draw(pm, PROMPT, left, y, px, DIM);
    let x = left + text.measure(PROMPT, px);
    let cursor = (px * 0.5).round();
    let room = pm.width() as f32 - x - cursor - PAD_X * scale;

    // Keep the end in view: that's where the typing happens.
    let mut shown = field.text();
    while text.measure(shown, px) > room {
        let mut rest = shown.chars();
        rest.next();
        shown = rest.as_str();
    }
    let end = x + text.measure(shown, px);
    if shown.is_empty() {
        text.draw(pm, hint, x + cursor * 1.5, y, px, DIM);
    } else {
        text.draw(pm, shown, x, y, px, TEXT);
    }
    let mut paint = Paint::default();
    paint.set_color(with_alpha(GLOW, 0.85));
    if let Some(r) = Rect::from_xywh(end, y + px * 0.1, cursor, px * 0.9) {
        pm.fill_rect(r, &paint, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_erasing() {
        let mut f = Field::default();
        f.insert("tim");
        f.insert("er ");
        f.insert("é");
        f.backspace();
        assert_eq!(f.text(), "timer ");
        f.clear();
        f.backspace();
        assert_eq!(f.text(), "");
    }

    #[test]
    fn control_keys_type_nothing_and_length_is_capped() {
        let mut f = Field::default();
        f.insert("\r\u{1b}\u{8}\t\n");
        assert_eq!(f.text(), "");
        f.insert(&"x".repeat(500));
        assert_eq!(f.text().len(), MAX_CHARS);
    }

    #[test]
    fn long_input_still_draws_inside_the_box() {
        let Some(text) = Text::load_mono() else {
            return;
        };
        let (w, h) = size(1.0);
        let mut pm = Pixmap::new(w, h).unwrap();
        let mut f = Field::default();
        draw(&mut pm, &text, &f, HINT, 1.0);
        let empty = pm.data().to_vec();
        f.insert(&"remind me in 25m to stretch ".repeat(4));
        draw(&mut pm, &text, &f, HINT, 1.0);
        assert_ne!(pm.data(), empty.as_slice());
    }
}
