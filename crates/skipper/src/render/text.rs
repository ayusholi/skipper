//! Minimal text: a system font (fontdue), greedy word wrap, alpha-blended glyphs.

use tiny_skia::Pixmap;

/// Fonts tried in order; the last resort asks fontconfig.
const SANS: [&str; 3] = [
    "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
];
/// Terminal-style faces for the speech bubble.
const MONO: [&str; 3] = [
    "/usr/share/fonts/truetype/ubuntu/UbuntuMono-B.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
];

pub struct Text {
    font: fontdue::Font,
}

impl Text {
    #[cfg(test)]
    pub fn load_system() -> Option<Text> {
        load_first(&SANS, "sans")
    }

    /// A monospace font, falling back to any sans.
    pub fn load_mono() -> Option<Text> {
        load_first(&MONO, "monospace").or_else(|| load_first(&SANS, "sans"))
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Text> {
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok()?;
        Some(Text { font })
    }

    /// Distance between baselines of consecutive lines, px.
    pub fn line_height(&self, px: f32) -> f32 {
        self.font
            .horizontal_line_metrics(px)
            .map_or(px * 1.3, |m| m.new_line_size)
    }

    /// Advance width of `s` at size `px`, including kerning.
    pub fn measure(&self, s: &str, px: f32) -> f32 {
        let mut w = 0.0;
        let mut prev = None;
        for c in s.chars() {
            if let Some(p) = prev {
                w += self.font.horizontal_kern(p, c, px).unwrap_or(0.0);
            }
            w += self.font.metrics(c, px).advance_width;
            prev = Some(c);
        }
        w
    }

    /// Greedy word wrap, keeping the line breaks already there. A single word wider
    /// than `max_w` gets a line to itself.
    pub fn wrap(&self, s: &str, px: f32, max_w: f32) -> Vec<String> {
        s.lines()
            .flat_map(|l| self.wrap_line(l, px, max_w))
            .collect()
    }

    fn wrap_line(&self, s: &str, px: f32, max_w: f32) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        for word in s.split_whitespace() {
            let candidate = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if cur.is_empty() || self.measure(&candidate, px) <= max_w {
                cur = candidate;
            } else {
                lines.push(std::mem::replace(&mut cur, word.to_string()));
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        lines
    }

    /// Draw one line with its top-left at (`x`, `y`). `rgba` is straight (not premultiplied).
    pub fn draw(&self, pm: &mut Pixmap, s: &str, x: f32, y: f32, px: f32, rgba: [u8; 4]) {
        let ascent = self
            .font
            .horizontal_line_metrics(px)
            .map_or(px * 0.9, |m| m.ascent);
        let baseline = y + ascent;
        let (pw, ph) = (pm.width() as i32, pm.height() as i32);
        let data = pm.data_mut();
        let mut pen = x;
        let mut prev = None;
        for c in s.chars() {
            if let Some(p) = prev {
                pen += self.font.horizontal_kern(p, c, px).unwrap_or(0.0);
            }
            prev = Some(c);
            let (m, cov) = self.font.rasterize(c, px);
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
            for row in 0..m.height as i32 {
                for col in 0..m.width as i32 {
                    let (tx, ty) = (gx + col, gy + row);
                    if tx < 0 || ty < 0 || tx >= pw || ty >= ph {
                        continue;
                    }
                    let a =
                        cov[(row * m.width as i32 + col) as usize] as u32 * rgba[3] as u32 / 255;
                    if a == 0 {
                        continue;
                    }
                    // Premultiplied source-over.
                    let i = ((ty * pw + tx) * 4) as usize;
                    for ch in 0..3 {
                        let src = rgba[ch] as u32 * a / 255;
                        data[i + ch] = (src + data[i + ch] as u32 * (255 - a) / 255) as u8;
                    }
                    data[i + 3] = (a + data[i + 3] as u32 * (255 - a) / 255) as u8;
                }
            }
            pen += m.advance_width;
        }
    }
}

fn load_first(candidates: &[&str], fc_pattern: &str) -> Option<Text> {
    let fc = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", fc_pattern])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok());
    candidates
        .iter()
        .map(|p| p.to_string())
        .chain(fc)
        .find_map(|path| Text::from_bytes(&std::fs::read(path).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text() -> Option<Text> {
        let t = Text::load_system();
        if t.is_none() {
            eprintln!("no system font found; skipping");
        }
        t
    }

    #[test]
    fn wrap_respects_width() {
        let Some(t) = text() else { return };
        let s = "I'm the most productive thing on this screen. Think about it.";
        let lines = t.wrap(s, 28.0, 400.0);
        assert!(lines.len() >= 2, "should wrap: {lines:?}");
        for l in &lines {
            assert!(t.measure(l, 28.0) <= 400.0, "{l:?} is too wide");
        }
        assert_eq!(lines.join(" "), s, "wrapping must not lose or change words");
    }

    #[test]
    fn wrap_keeps_line_breaks() {
        let Some(t) = text() else { return };
        assert_eq!(t.wrap("one two\nthree", 28.0, 4000.0), ["one two", "three"]);
    }

    #[test]
    fn overlong_word_gets_its_own_line() {
        let Some(t) = text() else { return };
        let lines = t.wrap("a Supercalifragilisticexpialidocious b", 28.0, 100.0);
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn draw_puts_ink_on_pixmap() {
        let Some(t) = text() else { return };
        let mut pm = Pixmap::new(200, 50).unwrap();
        t.draw(&mut pm, "Hi!", 5.0, 5.0, 28.0, [0, 0, 0, 255]);
        let inked = pm.pixels().iter().filter(|p| p.alpha() > 128).count();
        assert!(inked > 30, "only {inked} pixels inked");
    }
}
