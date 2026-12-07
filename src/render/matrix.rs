//! The face screen as a dot-matrix display: a 32×18 grid of square dots, like an old
//! LCD or the original Macintosh, with faint unlit dots always visible.
//!
//! Faces are built from pixel-art [`Item`]s stamped onto a [`Screen`].

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};

use super::paint::{ALERT, AMBER, BOLT, GLOW, with_alpha};

pub const COLS: usize = 32;
pub const ROWS: usize = 18;
/// Grid placement on the head, logical px (the screen glass is 26..94 × 40..80).
const ORIGIN: (f32, f32) = (28.0, 42.0);
const PITCH: f32 = 2.0;
const DOT: f32 = 1.6;

/// Dot colours. Mint is Skipper's normal colour; the others carry meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Mint,
    Bolt,
    Amber,
    Alert,
}

impl Ink {
    fn color(self) -> Color {
        match self {
            Ink::Mint => GLOW,
            Ink::Bolt => BOLT,
            Ink::Amber => AMBER,
            Ink::Alert => ALERT,
        }
    }
}

/// One thing on the screen (an eye, an icon, a mouth): pixel rows at a grid position.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub col: i32,
    pub row: i32,
    pub cells: Vec<Vec<Option<Ink>>>,
}

impl Item {
    /// Parse pixel art: `#` = lit in `ink`, `x` = lit in Alert red, anything else = off.
    pub fn art(col: i32, row: i32, ink: Ink, rows: &[&str]) -> Item {
        let cells = rows
            .iter()
            .map(|r| {
                r.chars()
                    .map(|c| match c {
                        '#' => Some(ink),
                        'x' => Some(Ink::Alert),
                        _ => None,
                    })
                    .collect()
            })
            .collect();
        Item { col, row, cells }
    }

    #[cfg(test)]
    pub fn width(&self) -> usize {
        self.cells.iter().map(Vec::len).max().unwrap_or(0)
    }

    #[cfg(test)]
    pub fn height(&self) -> usize {
        self.cells.len()
    }

    /// Turn off rows `from..to`.
    pub fn hide_rows(mut self, from: usize, to: usize) -> Item {
        for r in self.cells.iter_mut().take(to).skip(from) {
            r.iter_mut().for_each(|c| *c = None);
        }
        self
    }

    /// Turn off every cell of `ink` (e.g. hide a red slash until its frame).
    pub fn without(mut self, ink: Ink) -> Item {
        for c in self.cells.iter_mut().flatten() {
            if *c == Some(ink) {
                *c = None;
            }
        }
        self
    }

    #[cfg(test)]
    /// Fits entirely on the screen.
    pub fn fits(&self) -> bool {
        self.col >= 0
            && self.row >= 0
            && self.col as usize + self.width() <= COLS
            && self.row as usize + self.height() <= ROWS
    }
}

/// The dot grid.
pub struct Screen {
    cells: [[Option<Ink>; COLS]; ROWS],
}

impl Screen {
    pub fn new() -> Screen {
        Screen {
            cells: [[None; COLS]; ROWS],
        }
    }

    /// Light `item`'s dots, shifted by `offset` cells. Off-screen dots are dropped.
    pub fn stamp(&mut self, item: &Item, offset: (i32, i32)) {
        for (r, row) in item.cells.iter().enumerate() {
            for (c, ink) in row.iter().enumerate() {
                let (Some(ink), x, y) = (
                    ink,
                    item.col + offset.0 + c as i32,
                    item.row + offset.1 + r as i32,
                ) else {
                    continue;
                };
                if (0..COLS as i32).contains(&x) && (0..ROWS as i32).contains(&y) {
                    self.cells[y as usize][x as usize] = Some(*ink);
                }
            }
        }
    }

    #[cfg(test)]
    pub fn lit(&self) -> usize {
        self.cells.iter().flatten().filter(|c| c.is_some()).count()
    }

    /// Paint the grid.
    pub fn draw(&self, pm: &mut Pixmap, ts: Transform) {
        draw_unlit(pm, ts, |r, c| self.cells[r][c].is_none());
        draw_lit(pm, ts, 1.0, |r, c| self.cells[r][c]);
    }

    /// Paint a cross-fade from `old` to `self`; `t` runs 0..=1. Dots that are the
    /// same in both stay fully lit.
    pub fn draw_blend(&self, pm: &mut Pixmap, ts: Transform, old: &Screen, t: f32) {
        let same = |r: usize, c: usize| self.cells[r][c] == old.cells[r][c];
        draw_unlit(pm, ts, |r, c| !same(r, c) || self.cells[r][c].is_none());
        draw_lit(pm, ts, 1.0, |r, c| self.cells[r][c].filter(|_| same(r, c)));
        draw_lit(pm, ts, 1.0 - t, |r, c| {
            old.cells[r][c].filter(|_| !same(r, c))
        });
        draw_lit(pm, ts, t, |r, c| self.cells[r][c].filter(|_| !same(r, c)));
    }
}

fn dot_position(r: usize, c: usize) -> (f32, f32) {
    (ORIGIN.0 + c as f32 * PITCH, ORIGIN.1 + r as f32 * PITCH)
}

/// The faint dots of the switched-off display.
fn draw_unlit(pm: &mut Pixmap, ts: Transform, wanted: impl Fn(usize, usize) -> bool) {
    let mut off = PathBuilder::new();
    for r in 0..ROWS {
        for c in 0..COLS {
            if wanted(r, c) {
                let (x, y) = dot_position(r, c);
                push_square(&mut off, x, y, DOT);
            }
        }
    }
    fill(pm, off, with_alpha(GLOW, 0.06), ts);
}

/// Lit dots with their halos. All dots of one colour go into one path, so this is a
/// handful of fills.
fn draw_lit(
    pm: &mut Pixmap,
    ts: Transform,
    alpha: f32,
    cell: impl Fn(usize, usize) -> Option<Ink>,
) {
    let inks = [Ink::Mint, Ink::Bolt, Ink::Amber, Ink::Alert];
    let mut core: Vec<PathBuilder> = inks.iter().map(|_| PathBuilder::new()).collect();
    let mut halo: Vec<PathBuilder> = inks.iter().map(|_| PathBuilder::new()).collect();
    for r in 0..ROWS {
        for c in 0..COLS {
            let Some(ink) = cell(r, c) else { continue };
            let i = inks.iter().position(|&k| k == ink).unwrap_or(0);
            let (x, y) = dot_position(r, c);
            push_square(&mut halo[i], x - 0.35, y - 0.35, DOT + 0.7);
            push_square(&mut core[i], x, y, DOT);
        }
    }
    for (i, ink) in inks.iter().enumerate() {
        fill(
            pm,
            std::mem::take(&mut halo[i]),
            with_alpha(ink.color(), 0.3 * alpha),
            ts,
        );
        fill(
            pm,
            std::mem::take(&mut core[i]),
            with_alpha(ink.color(), alpha),
            ts,
        );
    }
}

fn push_square(pb: &mut PathBuilder, x: f32, y: f32, size: f32) {
    if let Some(r) = Rect::from_xywh(x, y, size, size) {
        pb.push_rect(r);
    }
}

fn fill(pm: &mut Pixmap, pb: PathBuilder, color: Color, ts: Transform) {
    let Some(path) = pb.finish() else { return };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    pm.fill_path(&path, &paint, FillRule::Winding, ts, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_parses_inks() {
        let it = Item::art(1, 2, Ink::Bolt, &["#.x", ".#."]);
        assert_eq!((it.width(), it.height()), (3, 2));
        assert_eq!(it.cells[0], vec![Some(Ink::Bolt), None, Some(Ink::Alert)]);
        assert_eq!(it.clone().without(Ink::Alert).cells[0][2], None);
        assert_eq!(it.hide_rows(0, 1).cells[0], vec![None, None, None]);
    }

    #[test]
    fn stamp_clips_and_counts() {
        let mut s = Screen::new();
        s.stamp(&Item::art(30, 0, Ink::Mint, &["####"]), (0, 0));
        assert_eq!(s.lit(), 2, "two dots fall off the right edge");
    }
}
