//! The speech bubble, styled as a little holographic terminal: dark glass panel with cut
//! corners, a glowing mint frame, faint scanlines, a `SKIPPER://` header and monospace
//! text that types itself out behind a blinking block cursor.

use std::time::{Duration, Instant};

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

/// An untouched bubble hides this long after opening (or after the pointer leaves).
const HOLD: Duration = Duration::from_secs(6);
/// A very long message still gets this much reading time once typed.
const AFTER_TYPING: Duration = Duration::from_secs(2);

/// When the bubble should go away: hovering holds it open, a click pins it.
pub struct Lifetime {
    hide_at: Instant,
    hovered: bool,
    pinned: bool,
}

impl Lifetime {
    pub fn new(now: Instant, typing: Duration) -> Lifetime {
        Lifetime {
            hide_at: now + HOLD.max(typing + AFTER_TYPING),
            hovered: false,
            pinned: false,
        }
    }

    /// Stays for `hold` unless hovered or pinned.
    pub fn lasting(now: Instant, hold: Duration) -> Lifetime {
        Lifetime {
            hide_at: now + hold,
            hovered: false,
            pinned: false,
        }
    }

    /// Hide at `at` instead (still not while hovered or pinned).
    pub fn end_at(&mut self, at: Instant) {
        self.hide_at = at;
    }

    pub fn hover(&mut self, now: Instant, over: bool) {
        if self.hovered && !over {
            self.hide_at = now + HOLD;
        }
        self.hovered = over;
    }

    pub fn pin(&mut self) {
        self.pinned = true;
    }

    /// When to hide, or None while it's being held open.
    pub fn deadline(&self) -> Option<Instant> {
        (!self.hovered && !self.pinned).then_some(self.hide_at)
    }
}

/// A laid-out bubble, sized in physical px (window size).
pub struct BubbleLayout {
    pub lines: Vec<String>,
    /// Labels and logical widths of the buttons under the message; usually none.
    buttons: Vec<(String, f32)>,
    pub width: u32,
    pub height: u32,
}

/// Where the tail goes: `y` in physical px from the bubble's top; `right` = on the
/// right edge (otherwise the left).
#[derive(Clone, Copy, Debug)]
pub struct Tail {
    pub y: f32,
    pub right: bool,
}

/// How much of the message is typed out, and whether the cursor is lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reveal {
    pub chars: usize,
    pub cursor: bool,
}

impl BubbleLayout {
    /// Each button as (x, y, width, height) in the window, physical px.
    pub fn button_rects(&self, tail_right: bool, s: f32) -> Vec<(f32, f32, f32, f32)> {
        let tail = Tail {
            y: 0.0,
            right: tail_right,
        };
        let (left, _) = sides(self.width as f32, Some(tail), s);
        let y = self.height as f32 - (BORDER + PAD_Y + BUTTON_H) * s;
        let mut x = left + PAD_X * s;
        self.buttons
            .iter()
            .map(|(_, wide)| {
                let rect = (x, y, wide * s, BUTTON_H * s);
                x += (wide + BUTTON_GAP) * s;
                rect
            })
            .collect()
    }

    /// Which button is under `at` (window px).
    pub fn button_at(&self, at: (f32, f32), tail_right: bool, s: f32) -> Option<usize> {
        self.button_rects(tail_right, s)
            .iter()
            .position(|&(x, y, w, h)| (x..x + w).contains(&at.0) && (y..y + h).contains(&at.1))
    }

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

/// Button metrics, logical px.
const BUTTON_H: f32 = 24.0;
const BUTTON_PAD: f32 = 10.0;
const BUTTON_GAP: f32 = 8.0;
const BUTTON_PX: f32 = 13.0;

#[cfg(test)]
pub fn layout(text: &Text, line: &str, scale: f32) -> BubbleLayout {
    layout_with(text, line, &[], scale)
}

pub fn layout_with(text: &Text, line: &str, buttons: &[&str], scale: f32) -> BubbleLayout {
    let buttons: Vec<(String, f32)> = buttons
        .iter()
        .map(|label| {
            let wide = text.measure(label, BUTTON_PX) + 2.0 * BUTTON_PAD;
            (label.to_string(), wide)
        })
        .collect();
    let gaps = BUTTON_GAP * buttons.len().saturating_sub(1) as f32;
    let row_w = (buttons.iter().map(|b| b.1).sum::<f32>() + gaps) * scale;
    let row_h = if buttons.is_empty() {
        0.0
    } else {
        (BUTTON_H + BUTTON_GAP) * scale
    };
    let px = FONT_PX * scale;
    let indent = text.measure(PROMPT, px);
    let cursor = cursor_width(px);
    let inner_max = (MAX_WIDTH - 2.0 * PAD_X) * scale - indent - cursor;
    let lines = text.wrap(line, px, inner_max);
    let text_w = lines
        .iter()
        .map(|l| text.measure(l, px))
        .fold(0.0, f32::max);
    let width = (text_w + indent + cursor).max(row_w) + 2.0 * PAD_X * scale;
    let width = width.max(MIN_WIDTH * scale);
    // The tail sits outside the panel, on one side.
    let width = (width + TAIL * scale).ceil();
    let body = lines.len() as f32 * text.line_height(px);
    let chrome = (2.0 * PAD_Y + HEADER_GAP + 2.0 * BORDER) * scale;
    let height = (body + row_h + header_height(text, scale) + chrome).ceil();
    BubbleLayout {
        lines,
        buttons,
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

/// The panel's left and right edges for a bitmap `w` wide (physical px).
fn sides(w: f32, tail: Option<Tail>, s: f32) -> (f32, f32) {
    let b = BORDER * s;
    match tail {
        Some(t) if t.right => (b, w - b - TAIL * s),
        Some(_) => (b + TAIL * s, w - b),
        None => (b, w - b),
    }
}

/// The panel outline: cut corners, plus (optionally) a tail notched into the side
/// facing the robot.
fn outline(w: f32, h: f32, tail: Option<Tail>, s: f32) -> Option<(Path, f32, f32)> {
    let b = BORDER * s;
    let (c, n, half) = (CHAMFER * s, NICK * s, 7.0 * s);
    let (top, bottom) = (b, h - b);
    let (left, right) = sides(w, tail, s);

    let mut pb = PathBuilder::new();
    pb.move_to(left + c, top);
    pb.line_to(right - n, top);
    pb.line_to(right, top + n);
    if let Some(t) = tail.filter(|t| t.right) {
        let y = t.y.max(top + n + half).min(bottom - c - half);
        pb.line_to(right, y - half);
        pb.line_to(w - b, y);
        pb.line_to(right, y + half);
    }
    pb.line_to(right, bottom - c);
    pb.line_to(right - c, bottom);
    pb.line_to(left + n, bottom);
    pb.line_to(left, bottom - n);
    if let Some(t) = tail.filter(|t| !t.right) {
        let y = t.y.max(top + c + half).min(bottom - n - half);
        pb.line_to(left, y + half);
        pb.line_to(b, y);
        pb.line_to(left, y - half);
    }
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
    let (left, right) = sides(w, tail, s);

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
    let (left, right) = sides(l.width as f32, Some(tail), s);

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

    // Buttons, along the bottom.
    for ((x, y, w, h), (label, _)) in l.button_rects(tail.right, s).into_iter().zip(&l.buttons) {
        let Some(rect) = Rect::from_xywh(x, y, w, h) else {
            continue;
        };
        let path = PathBuilder::from_rect(rect);
        let mut paint = Paint::default();
        paint.set_color(with_alpha(GLOW, 0.14));
        pm.fill_rect(rect, &paint, id, None);
        stroke(pm, &path, with_alpha(GLOW, 0.85), BORDER * s, id);
        let px = BUTTON_PX * s;
        let at = (
            x + (w - text.measure(label, px)) / 2.0,
            y + (h - text.line_height(px)) / 2.0,
        );
        text.draw(pm, label, at.0, at.1, px, TEXT_COLOR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const LONG: &str = "I'm the most productive thing on this screen. Think about it.";
    const ALL: Reveal = Reveal {
        chars: usize::MAX,
        cursor: true,
    };

    fn font() -> Option<Text> {
        Text::load_mono()
    }

    #[test]
    fn buttons_make_room_and_can_be_hit_where_they_are_drawn() {
        let Some(t) = font() else { return };
        let plain = layout(&t, "Close it?", 2.0);
        let asking = layout_with(&t, "Close it?", &["Close", "Leave it"], 2.0);
        assert!(asking.height > plain.height);
        for right in [true, false] {
            let rects = asking.button_rects(right, 2.0);
            assert_eq!(rects.len(), 2);
            for (i, (x, y, w, h)) in rects.iter().copied().enumerate() {
                assert!(x >= 0.0 && x + w <= asking.width as f32, "{right} {i}");
                assert!(y >= 0.0 && y + h <= asking.height as f32, "{right} {i}");
                let hit = asking.button_at((x + w / 2.0, y + h / 2.0), right, 2.0);
                assert_eq!(hit, Some(i));
            }
            assert!(rects[0].0 + rects[0].2 < rects[1].0, "they don't overlap");
            assert_eq!(asking.button_at((1.0, 1.0), right, 2.0), None);
        }
        assert_eq!(plain.button_at((10.0, 10.0), true, 2.0), None);
        let tail = Tail {
            y: 20.0,
            right: true,
        };
        let mut with = Pixmap::new(asking.width, asking.height).unwrap();
        draw_bubble(&mut with, &t, &asking, tail, 2.0, ALL);
        let (x, y, w, h) = asking.button_rects(true, 2.0)[0];
        let edge = with.pixel((x + w / 2.0) as u32, y as u32).unwrap();
        assert!(edge.green() > 100, "button outline missing: {edge:?} {h}");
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
        assert!(long.width as f32 <= (MAX_WIDTH + TAIL) * 2.0 + 1.0);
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
            y: l.height as f32 * 0.5,
            right: true,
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
    fn tail_points_out_of_the_chosen_side() {
        let Some(t) = font() else { return };
        let l = layout(&t, LONG, 2.0);
        for right in [true, false] {
            let mut pm = Pixmap::new(l.width, l.height).unwrap();
            let y = l.height as f32 * 0.5;
            draw_bubble(&mut pm, &t, &l, Tail { y, right }, 2.0, ALL);
            let a = |x: u32, y: f32| pm.pixel(x, y as u32).unwrap().alpha();
            let (near, far) = if right {
                (l.width - 6, 5)
            } else {
                (5, l.width - 6)
            };
            assert!(a(near, y) > 100, "tail reaches out (right={right})");
            assert_eq!(a(near, 8.0), 0, "no panel beside the tail");
            assert!(a(far, y) > 200, "other side is the panel itself");
        }
    }

    #[test]
    fn hides_after_six_seconds() {
        let t0 = Instant::now();
        let life = Lifetime::new(t0, Duration::from_secs(1));
        assert_eq!(life.deadline(), Some(t0 + Duration::from_secs(6)));
        let long = Lifetime::new(t0, Duration::from_secs(7));
        assert_eq!(
            long.deadline(),
            Some(t0 + Duration::from_secs(9)),
            "never hides mid-sentence"
        );
    }

    #[test]
    fn stays_while_hovered_then_counts_again() {
        let t0 = Instant::now();
        let mut life = Lifetime::new(t0, Duration::ZERO);
        life.hover(t0, true);
        assert_eq!(life.deadline(), None);
        let left = t0 + Duration::from_secs(60);
        life.hover(left, false);
        assert_eq!(life.deadline(), Some(left + Duration::from_secs(6)));
    }

    #[test]
    fn clicking_pins_it() {
        let t0 = Instant::now();
        let mut life = Lifetime::new(t0, Duration::ZERO);
        life.pin();
        life.hover(t0, true);
        life.hover(t0, false);
        assert_eq!(life.deadline(), None);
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
                y: l.height as f32 * 0.5,
                right: true,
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
