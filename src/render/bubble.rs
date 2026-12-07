//! The speech bubble: rounded card with a tail pointing at Skipper.

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

use super::text::Text;

/// Logical-px metrics.
pub const MAX_WIDTH: f32 = 220.0;
const FONT_PX: f32 = 14.0;
const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 9.0;
const TAIL: f32 = 11.0;
const RADIUS: f32 = 12.0;
const BORDER: f32 = 2.0;

const FILL: [u8; 4] = [0xfb, 0xfc, 0xfe, 0xff];
const BORDER_COLOR: [u8; 4] = [0x1b, 0x24, 0x30, 0xff];
const TEXT_COLOR: [u8; 4] = [0x1b, 0x24, 0x30, 0xff];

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

pub fn layout(text: &Text, line: &str, scale: f32) -> BubbleLayout {
    let px = FONT_PX * scale;
    let inner_max = (MAX_WIDTH - 2.0 * PAD_X) * scale;
    let lines = text.wrap(line, px, inner_max);
    let text_w = lines
        .iter()
        .map(|l| text.measure(l, px))
        .fold(0.0, f32::max);
    // Never narrower than the tail needs.
    let width = (text_w + 2.0 * PAD_X * scale).max(70.0 * scale).ceil();
    let height = (lines.len() as f32 * text.line_height(px) + (2.0 * PAD_Y + TAIL) * scale).ceil();
    BubbleLayout {
        lines,
        width: width as u32,
        height: height as u32,
    }
}

pub fn draw_bubble(pm: &mut Pixmap, text: &Text, l: &BubbleLayout, tail: Tail, scale: f32) {
    pm.fill(Color::TRANSPARENT);
    let (w, h) = (l.width as f32, l.height as f32);
    let (tail_h, b) = (TAIL * scale, BORDER * scale);
    // Card occupies everything except the tail strip.
    let card_top = if tail.up { tail_h } else { 0.0 } + b / 2.0;
    let card_bottom = if tail.up { h } else { h - tail_h } - b / 2.0;
    let (left, right) = (b / 2.0, w - b / 2.0);
    let r = RADIUS * scale;

    // One outline path: rounded card with the tail notched into the top or bottom edge.
    let half = 7.0 * scale;
    let tx = tail.x.clamp(left + r + half, right - r - half);
    let tip_x = tail.x.clamp(left + r, right - r);
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(left + r, card_top);
    if tail.up {
        pb.line_to(tx - half, card_top);
        pb.line_to(tip_x, b / 2.0);
        pb.line_to(tx + half, card_top);
    }
    pb.line_to(right - r, card_top);
    pb.cubic_to(
        right - r + k,
        card_top,
        right,
        card_top + r - k,
        right,
        card_top + r,
    );
    pb.line_to(right, card_bottom - r);
    pb.cubic_to(
        right,
        card_bottom - r + k,
        right - r + k,
        card_bottom,
        right - r,
        card_bottom,
    );
    if !tail.up {
        pb.line_to(tx + half, card_bottom);
        pb.line_to(tip_x, h - b / 2.0);
        pb.line_to(tx - half, card_bottom);
    }
    pb.line_to(left + r, card_bottom);
    pb.cubic_to(
        left + r - k,
        card_bottom,
        left,
        card_bottom - r + k,
        left,
        card_bottom - r,
    );
    pb.line_to(left, card_top + r);
    pb.cubic_to(
        left,
        card_top + r - k,
        left + r - k,
        card_top,
        left + r,
        card_top,
    );
    pb.close();
    let Some(path) = pb.finish() else { return };

    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color_rgba8(FILL[0], FILL[1], FILL[2], FILL[3]);
    pm.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    paint.set_color_rgba8(
        BORDER_COLOR[0],
        BORDER_COLOR[1],
        BORDER_COLOR[2],
        BORDER_COLOR[3],
    );
    let stroke = Stroke {
        width: b,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);

    let px = FONT_PX * scale;
    let lh = text.line_height(px);
    let mut y = card_top + PAD_Y * scale - b / 2.0;
    for line in &l.lines {
        text.draw(pm, line, PAD_X * scale, y, px, TEXT_COLOR);
        y += lh;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fits_and_grows_with_text() {
        let Some(t) = Text::load_system() else { return };
        let short = layout(&t, "Beep.", 2.0);
        let long = layout(
            &t,
            "I'm the most productive thing on this screen. Think about it.",
            2.0,
        );
        assert!(
            long.height > short.height,
            "long line should wrap onto more rows"
        );
        assert!(long.width as f32 <= MAX_WIDTH * 2.0 + 1.0);
        assert!(short.width < long.width);
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/b.png cargo test bubble_preview -- --ignored`
    #[test]
    #[ignore]
    fn bubble_preview() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let t = Text::load_system().unwrap();
        let l = layout(
            &t,
            "I'm the most productive thing on this screen. Think about it.",
            2.0,
        );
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
        );
        pm.save_png(path).unwrap();
    }

    #[test]
    fn tail_is_drawn_where_asked() {
        let Some(t) = Text::load_system() else { return };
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
        );
        let a = |x: f32, y: u32| pm.pixel(x as u32, y).unwrap().alpha();
        assert_eq!(a(0.0, l.height - 1), 0, "bottom-left corner is clear");
        assert!(
            a(tail_x, l.height - 6) > 200,
            "tail reaches toward the bottom under tail_x"
        );
        assert_eq!(
            a(l.width as f32 * 0.2, l.height - 6),
            0,
            "no tail elsewhere"
        );
    }
}
