//! Right-click menu, in the same holo-terminal style as the speech bubble.

use tiny_skia::{Paint, Pixmap, Rect, Transform};

use super::bubble::draw_panel;
use super::paint::{ALERT, GLOW, with_alpha};
use super::text::Text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Talk,
    Panel,
    Quit,
}

pub const ITEMS: [(MenuItem, &str); 3] = [
    (MenuItem::Talk, "Say something"),
    (MenuItem::Panel, "Control panel"),
    (MenuItem::Quit, "Quit Skipper"),
];

/// Logical-px metrics.
const WIDTH: f32 = 160.0;
const ROW_H: f32 = 28.0;
const PAD_Y: f32 = 6.0;
const PAD_X: f32 = 14.0;
const FONT_PX: f32 = 14.0;

const TEXT: [u8; 4] = [0xc4, 0xff, 0xef, 0xff];
const QUIT_HOT: [u8; 4] = [0xff, 0x8a, 0x80, 0xff];

/// Window size in physical px.
pub fn menu_size(scale: f32) -> (u32, u32) {
    let h = 2.0 * PAD_Y + ITEMS.len() as f32 * ROW_H;
    ((WIDTH * scale).ceil() as u32, (h * scale).ceil() as u32)
}

/// Which row is under logical y (from the window's top), if any.
pub fn hit_test(y: f64) -> Option<usize> {
    let row = (y - PAD_Y as f64) / ROW_H as f64;
    (row >= 0.0 && (row as usize) < ITEMS.len()).then_some(row as usize)
}

pub fn draw_menu(pm: &mut Pixmap, text: &Text, hovered: Option<usize>, scale: f32) {
    let s = scale;
    if draw_panel(pm, None, s).is_none() {
        return;
    }
    let px = FONT_PX * s;
    let lh = text.line_height(px);
    for (i, (item, label)) in ITEMS.iter().enumerate() {
        let top = (PAD_Y + i as f32 * ROW_H) * s;
        let hot = hovered == Some(i);
        let quit = *item == MenuItem::Quit;
        let accent = if quit { ALERT } else { GLOW };
        if hot {
            // Highlight band with a solid marker on the left.
            let band = Rect::from_xywh(
                5.0 * s,
                top + 3.0 * s,
                pm.width() as f32 - 10.0 * s,
                (ROW_H - 6.0) * s,
            );
            let mark = Rect::from_xywh(5.0 * s, top + 3.0 * s, 3.0 * s, (ROW_H - 6.0) * s);
            let mut paint = Paint::default();
            for (r, a) in [(band, 0.16), (mark, 0.95)] {
                if let Some(r) = r {
                    paint.set_color(with_alpha(accent, a));
                    pm.fill_rect(r, &paint, Transform::identity(), None);
                }
            }
        }
        let color = match (hot, quit) {
            (true, true) => QUIT_HOT,
            (true, false) => TEXT,
            (false, _) => [TEXT[0], TEXT[1], TEXT[2], 0xb0],
        };
        let y = top + (ROW_H * s - lh) / 2.0;
        let label = if hot {
            format!("> {label}")
        } else {
            format!("  {label}")
        };
        text.draw(pm, &label, PAD_X * s, y, px, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_maps_rows() {
        assert_eq!(hit_test(10.0), Some(0));
        assert_eq!(hit_test(40.0), Some(1));
        assert_eq!(hit_test(200.0), None);
        assert_eq!(hit_test(2.0), None, "top padding is not a row");
        assert_eq!(ITEMS[0].0, MenuItem::Talk);
        assert_eq!(ITEMS[1].0, MenuItem::Panel);
        assert_eq!(ITEMS[2], (MenuItem::Quit, "Quit Skipper"));
    }

    #[test]
    fn hover_changes_the_drawing() {
        let Some(t) = Text::load_mono() else { return };
        let (w, h) = menu_size(2.0);
        let draw = |hovered| {
            let mut pm = Pixmap::new(w, h).unwrap();
            draw_menu(&mut pm, &t, hovered, 2.0);
            pm
        };
        let (none, talk, quit) = (draw(None), draw(Some(0)), draw(Some(2)));
        assert_ne!(none.data(), talk.data());
        assert_ne!(talk.data(), quit.data());
        assert_eq!(
            none.pixel(0, 0).unwrap().alpha(),
            0,
            "cut corner is see-through"
        );
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/m.png cargo test menu_preview -- --ignored`
    #[test]
    #[ignore]
    fn menu_preview() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let t = Text::load_mono().unwrap();
        let (w, h) = menu_size(2.0);
        let mut sheet = Pixmap::new(2 * w + 60, h + 40).unwrap();
        sheet.fill(tiny_skia::Color::from_rgba8(0x3a, 0x40, 0x4a, 255));
        for (i, hovered) in [Some(1), Some(2)].into_iter().enumerate() {
            let mut pm = Pixmap::new(w, h).unwrap();
            draw_menu(&mut pm, &t, hovered, 2.0);
            let x = 20 + i as i32 * (w as i32 + 20);
            sheet.draw_pixmap(
                x,
                20,
                pm.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
        }
        sheet.save_png(path).unwrap();
    }
}
