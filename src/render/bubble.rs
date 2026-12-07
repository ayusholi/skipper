//! The speech bubble, styled as a little holographic terminal: dark glass panel with cut
//! corners, a glowing mint frame, faint scanlines, a `SKIPPER://` header and monospace
//! text that types itself out behind a blinking block cursor.

use std::time::Duration;

use tiny_skia::{FillRule, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Transform};

use super::paint::{GLOW, fill, rgb, stroke, vgrad, with_alpha};
use super::text::Text;

/// Logical-px metrics.
pub const MAX_WIDTH: f32 = 240.0;
const MIN_WIDTH: f32 = 130.0;
const FONT_PX: f32 = 15.0;
const HEADER_PX: f32 = 10.0;
const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 8.0;
/// Space between the header and the message (the divider sits in the middle).
const HEADER_GAP: f32 = 7.0;
const TAIL: f32 = 10.0;
/// Big cut on the top-left and bottom-right corners, small on the other two.
const CHAMFER: f32 = 10.0;
const NICK: f32 = 3.0;
const BORDER: f32 = 1.25;

const HEADER: &str = "SKIPPER://";
const PROMPT: &str = "> ";
const TEXT_COLOR: [u8; 4] = [0xc4, 0xff, 0xef, 0xff];
const DIM_COLOR: [u8; 4] = [0x72, 0xf5, 0xd6, 0x99];

/// Typing speed and cursor blink.
const TYPE_MS: u64 = 28;
const BLINK_MS: u64 = 530;

/// A laid-out bubble, sized in physical px (window size).
pub struct BubbleLayout {
    pub lines: Vec<String>,
    pub width: u32,
    pub height: u32,
}

/// Where the tail goes: `x` in physical px from the bubble's left edge; `up` = above.
#[derive(Clone, Copy, Debug)]
pub struct Tail {
    pub x: f32,
    pub up: bool,
}

/// How much of the message is typed out, and whether the cursor is lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reveal {
    pub chars: usize,
    pub cursor: bool,
}

impl BubbleLayout {
    fn total_chars(&self) -> usize {
        self.lines.iter().map(|l| l.chars().count()).sum()
    }

    /// How long the message takes to type out.
    pub fn typing_time(&self) -> Duration {
        Duration::from_millis(TYPE_MS) * self.total_chars() as u32
    }

    /// What's on screen `elapsed` after the bubble opened. The cursor stays lit while
    /// typing, then blinks.
    pub fn reveal_at(&self, elapsed: Duration) -> Reveal {
        let typed = (elapsed.as_millis() / TYPE_MS as u128) as usize;
        let total = self.total_chars();
        if typed < total {
            return Reveal {
                chars: typed,
                cursor: true,
            };
        }
        let since = elapsed.saturating_sub(self.typing_time()).as_millis() / BLINK_MS as u128;
        Reveal {
            chars: total,
            cursor: since.is_multiple_of(2),
        }
    }

    /// Time from `elapsed` until `reveal_at` changes.
    pub fn next_change(&self, elapsed: Duration) -> Duration {
        let typing = self.typing_time();
        let (from, step) = if elapsed < typing {
            (Duration::ZERO, TYPE_MS)
        } else {
            (typing, BLINK_MS)
        };
        let step = Duration::from_millis(step);
        let into = (elapsed - from).as_nanos() % step.as_nanos();
        step - Duration::from_nanos(into as u64)
    }
}

pub fn layout(text: &Text, line: &str, scale: f32) -> BubbleLayout {
    let px = FONT_PX * scale;
    let indent = text.measure(PROMPT, px);
    let cursor = cursor_width(px);
    let inner_max = (MAX_WIDTH - 2.0 * PAD_X) * scale - indent - cursor;
    let lines = text.wrap(line, px, inner_max);
    let text_w = lines
        .iter()
        .map(|l| text.measure(l, px))
        .fold(0.0, f32::max);
    let width = (text_w + indent + cursor + 2.0 * PAD_X * scale)
        .max(MIN_WIDTH * scale)
        .ceil();
    let body = lines.len() as f32 * text.line_height(px);
    let chrome = (2.0 * PAD_Y + HEADER_GAP + TAIL + 2.0 * BORDER) * scale;
    let height = (body + header_height(text, scale) + chrome).ceil();
    BubbleLayout {
        lines,
        width: width as u32,
        height: height as u32,
    }
}

fn header_height(text: &Text, scale: f32) -> f32 {
    text.line_height(HEADER_PX * scale)
}

fn cursor_width(px: f32) -> f32 {
    (px * 0.5).round()
}

/// The panel outline: cut corners, plus (optionally) a tail notched into the edge
/// facing the robot.
fn outline(w: f32, h: f32, tail: Option<Tail>, s: f32) -> Option<(Path, f32, f32)> {
    let b = BORDER * s;
    let (c, n, half) = (CHAMFER * s, NICK * s, 7.0 * s);
    let tail_h = if tail.is_some() { TAIL * s } else { 0.0 };
    let up = tail.is_some_and(|t| t.up);
    let top = if up { tail_h } else { 0.0 } + b;
    let bottom = if up { h } else { h - tail_h } - b;
    let (left, right) = (b, w - b);
    let notch = tail.map(|t| {
        (
            t.x.clamp(left + c + half, right - c - half),
            t.x.clamp(left + c, right - c),
        )
    });

    let mut pb = PathBuilder::new();
    pb.move_to(left + c, top);
    if let (Some((tx, tip)), true) = (notch, up) {
        pb.line_to(tx - half, top);
        pb.line_to(tip, b);
        pb.line_to(tx + half, top);
    }
    pb.line_to(right - n, top);
    pb.line_to(right, top + n);
    pb.line_to(right, bottom - c);
    pb.line_to(right - c, bottom);
    if let (Some((tx, tip)), false) = (notch, up) {
        pb.line_to(tx + half, bottom);
        pb.line_to(tip, h - b);
        pb.line_to(tx - half, bottom);
    }
    pb.line_to(left + n, bottom);
    pb.line_to(left, bottom - n);
    pb.line_to(left, top + c);
    pb.close();
    Some((pb.finish()?, top, bottom))
}

/// Clear `pm` and paint the holo panel filling it: dark glass, scanlines, glowing frame,
/// corner brackets. Returns the panel's top and bottom edges (physical px).
pub(super) fn draw_panel(pm: &mut Pixmap, tail: Option<Tail>, s: f32) -> Option<(f32, f32)> {
    pm.fill(tiny_skia::Color::TRANSPARENT);
    let id = Transform::identity();
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let (path, top, bottom) = outline(w, h, tail, s)?;
    let (left, right) = (BORDER * s, w - BORDER * s);

    // Dark glass.
    let glass_top = with_alpha(rgb(0x10, 0x22, 0x2b), 0.95);
    let glass_bottom = with_alpha(rgb(0x05, 0x0c, 0x11), 0.95);
    fill(pm, &path, vgrad(top, bottom, glass_top, glass_bottom), id);

    // Scanlines, clipped to the panel.
    if let Some(mut mask) = Mask::new(pm.width(), pm.height()) {
        mask.fill_path(&path, FillRule::Winding, true, id);
        let mut paint = Paint::default();
        paint.set_color(with_alpha(GLOW, 0.05));
        let mut y = top;
        while y < bottom {
            if let Some(r) = Rect::from_xywh(0.0, y, w, s) {
                pm.fill_rect(r, &paint, id, Some(&mask));
            }
            y += 3.0 * s;
        }
    }

    // Frame: soft glow, crisp line, brighter brackets on the two big cuts.
    stroke(pm, &path, with_alpha(GLOW, 0.16), 4.5 * s, id);
    stroke(pm, &path, with_alpha(GLOW, 0.85), BORDER * s, id);
    let (c, arm) = (CHAMFER * s, 9.0 * s);
    let mut br = PathBuilder::new();
    br.move_to(left, top + c + arm);
    br.line_to(left, top + c);
    br.line_to(left + c, top);
    br.move_to(right, bottom - c - arm);
    br.line_to(right, bottom - c);
    br.line_to(right - c, bottom);
    if let Some(br) = br.finish() {
        stroke(pm, &br, GLOW, 2.5 * s, id);
    }
    Some((top, bottom))
}

pub fn draw_bubble(
    pm: &mut Pixmap,
    text: &Text,
    l: &BubbleLayout,
    tail: Tail,
    scale: f32,
    reveal: Reveal,
) {
    let s = scale;
    let id = Transform::identity();
    let Some((top, _)) = draw_panel(pm, Some(tail), s) else {
        return;
    };
    let (left, right) = (BORDER * s, l.width as f32 - BORDER * s);

    // Header: tag on the left, three status pips on the right, divider underneath.
    let (x0, x1) = (left + PAD_X * s, right - PAD_X * s);
    let header_y = top + PAD_Y * s;
    let header_h = header_height(text, s);
    text.draw(pm, HEADER, x0, header_y, HEADER_PX * s, DIM_COLOR);
    let pip = 3.0 * s;
    for (i, a) in [0.3, 0.6, 1.0].iter().enumerate() {
        let x = x1 - (3 - i) as f32 * pip - (2 - i) as f32 * 2.0 * s;
        let y = header_y + (header_h - pip) / 2.0;
        if let Some(r) = Rect::from_xywh(x, y, pip, pip) {
            let mut paint = Paint::default();
            paint.set_color(with_alpha(GLOW, *a));
            pm.fill_rect(r, &paint, id, None);
        }
    }
    let div_y = header_y + header_h + HEADER_GAP * s / 2.0;
    let mut div = PathBuilder::new();
    div.move_to(x0, div_y);
    div.line_to(x1, div_y);
    if let Some(div) = div.finish() {
        stroke(pm, &div, with_alpha(GLOW, 0.22), s, id);
    }

    // Message, typed out up to `reveal.chars`.
    let px = FONT_PX * s;
    let lh = text.line_height(px);
    let indent = text.measure(PROMPT, px);
    let mut y = header_y + header_h + HEADER_GAP * s;
    text.draw(pm, PROMPT, x0, y, px, DIM_COLOR);
    let mut left_to_type = reveal.chars;
    let mut cursor = (x0 + indent, y);
    for line in &l.lines {
        let shown: String = line.chars().take(left_to_type).collect();
        let n = shown.chars().count();
        text.draw(pm, &shown, x0 + indent, y, px, TEXT_COLOR);
        cursor = (x0 + indent + text.measure(&shown, px), y);
        left_to_type -= n;
        if n < line.chars().count() {
            break;
        }
        y += lh;
    }
    if reveal.cursor
        && let Some(r) = Rect::from_xywh(
            cursor.0 + s,
            cursor.1 + lh * 0.12,
            cursor_width(px),
            lh * 0.72,
        )
    {
        let mut paint = Paint::default();
        paint.set_color(with_alpha(GLOW, 0.9));
        pm.fill_rect(r, &paint, id, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: &str = "I'm the most productive thing on this screen. Think about it.";
    const ALL: Reveal = Reveal {
        chars: usize::MAX,
        cursor: true,
    };

    fn font() -> Option<Text> {
        Text::load_mono()
    }

    #[test]
    fn layout_fits_and_grows_with_text() {
        let Some(t) = font() else { return };
        let short = layout(&t, "Beep.", 2.0);
        let long = layout(&t, LONG, 2.0);
        assert!(
            long.height > short.height,
            "long line should wrap onto more rows"
        );
        assert!(long.width as f32 <= MAX_WIDTH * 2.0 + 1.0);
        assert!(short.width < long.width);
        assert!(short.width as f32 >= MIN_WIDTH * 2.0, "room for the header");
    }

    #[test]
    fn types_out_then_blinks() {
        let Some(t) = font() else { return };
        let l = layout(&t, "Beep boop.", 2.0);
        let ms = Duration::from_millis;
        assert_eq!(
            l.reveal_at(ms(0)),
            Reveal {
                chars: 0,
                cursor: true
            }
        );
        assert_eq!(
            l.reveal_at(ms(TYPE_MS * 4 + 1)),
            Reveal {
                chars: 4,
                cursor: true
            }
        );
        let done = l.typing_time();
        assert_eq!(
            l.reveal_at(done),
            Reveal {
                chars: 10,
                cursor: true
            }
        );
        assert!(!l.reveal_at(done + ms(BLINK_MS + 1)).cursor);
        assert!(l.reveal_at(done + ms(2 * BLINK_MS + 1)).cursor);
        assert_eq!(l.next_change(ms(TYPE_MS + 5)), ms(TYPE_MS - 5));
        assert_eq!(l.next_change(done + ms(30)), ms(BLINK_MS - 30));
    }

    fn bright(pm: &Pixmap) -> usize {
        pm.pixels()
            .iter()
            .filter(|p| p.green() > 0xd0 && p.alpha() > 0xd0)
            .count()
    }

    #[test]
    fn partial_text_draws_less() {
        let Some(t) = font() else { return };
        let l = layout(&t, LONG, 2.0);
        let tail = Tail {
            x: l.width as f32 * 0.8,
            up: false,
        };
        let draw = |reveal| {
            let mut pm = Pixmap::new(l.width, l.height).unwrap();
            draw_bubble(&mut pm, &t, &l, tail, 2.0, reveal);
            bright(&pm)
        };
        let none = draw(Reveal {
            chars: 0,
            cursor: false,
        });
        let some = draw(Reveal {
            chars: 10,
            cursor: false,
        });
        let all = draw(Reveal {
            chars: usize::MAX,
            cursor: false,
        });
        assert!(none < some && some < all, "{none} < {some} < {all}");
    }

    #[test]
    fn tail_is_drawn_where_asked() {
        let Some(t) = font() else { return };
        let l = layout(&t, "Sure, poke the robot. Very mature.", 2.0);
        let mut pm = Pixmap::new(l.width, l.height).unwrap();
        let tail_x = l.width as f32 * 0.8;
        draw_bubble(
            &mut pm,
            &t,
            &l,
            Tail {
                x: tail_x,
                up: false,
            },
            2.0,
            ALL,
        );
        let a = |x: f32, y: u32| pm.pixel(x as u32, y).unwrap().alpha();
        assert_eq!(a(0.0, l.height - 1), 0, "bottom-left corner is clear");
        assert!(
            a(tail_x, l.height - 6) > 200,
            "tail reaches down under tail_x"
        );
        assert_eq!(
            a(l.width as f32 * 0.2, l.height - 6),
            0,
            "no tail elsewhere"
        );
        assert_eq!(a(1.0, 1), 0, "top-left corner is cut");
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/b.png cargo test bubble_preview -- --ignored`
    #[test]
    #[ignore]
    fn bubble_preview() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let t = font().unwrap();
        let l = layout(&t, LONG, 2.0);
        let mut sheet = Pixmap::new(l.width + 40, l.height + 40).unwrap();
        sheet.fill(tiny_skia::Color::from_rgba8(0x3a, 0x40, 0x4a, 255));
        let mut pm = Pixmap::new(l.width, l.height).unwrap();
        draw_bubble(
            &mut pm,
            &t,
            &l,
            Tail {
                x: l.width as f32 * 0.8,
                up: false,
            },
            2.0,
            ALL,
        );
        sheet.draw_pixmap(
            20,
            20,
            pm.as_ref(),
            &Default::default(),
            Transform::identity(),
            None,
        );
        sheet.save_png(path).unwrap();
    }
}
