//! Skipper's faces, as pixel art on the dot-matrix screen.
//!
//! Rule: at most three items per face — two eyes + a mouth, or icon(s) + a mouth.
//! Event faces swap the eyes for the icon that explains what happened.

use tiny_skia::{Pixmap, Transform};

use super::matrix::{Ink, Item, Screen};
use crate::animation::{Expression, Pose};

// ---- eyes ------------------------------------------------------------------

/// Wide-open left eye under a cocked, slanted brow (brow = rows 0-2, eye = rows 3-9).
const SMUG_LEFT: [&str; 10] = [
    "....###", "..##...", "##.....", ".#####.", "#.#####", "#######", "#######", "#######",
    "#######", ".#####.",
];
const SMUG_LEFT_EYE_ROWS: (usize, usize) = (3, 10);

/// Half-lidded right eye: a tilted lid line (rows 3-4) over a short eye (rows 6-9).
const SMUG_RIGHT: [&str; 10] = [
    ".......", ".......", ".......", "###....", "...####", ".......", "#######", "#######",
    "#######", ".#####.",
];
const SMUG_RIGHT_EYE_ROWS: (usize, usize) = (6, 10);

const BOLT: [&str; 10] = [
    "...###", "..###.", ".###..", "######", "######", "..###.", ".###..", "###...", "##....",
    "#.....",
];

// ---- icons -----------------------------------------------------------------

/// Battery outline; bars are added by `items()`.
const BATTERY: [&str; 8] = [
    "#############..",
    "#...........#..",
    "#...........###",
    "#...........###",
    "#...........###",
    "#...........###",
    "#...........#..",
    "#############..",
];

/// Wi-Fi fan: outer arc rows 0-2, middle 3-4, inner 5-6, dot 8.
const WIFI: [&str; 9] = [
    "...#######...",
    ".##.......##.",
    "#...........#",
    "....#####....",
    "..##.....##..",
    ".....###.....",
    "....#...#....",
    ".............",
    "......#......",
];
/// The same with a red slash.
const WIFI_OFF: [&str; 9] = [
    "...#######..x",
    ".##.......#x.",
    "#.........x.#",
    "....####x....",
    "..##...x.##..",
    ".....x##.....",
    "....x...#....",
    "..x..........",
    ".x....#......",
];

const BLUETOOTH: [&str; 11] = [
    "...#...", "...##..", "#..#.#.", ".#.#..#", "..##.#.", "...##..", "..##.#.", ".#.#..#",
    "#..#.#.", "...##..", "...#...",
];
const BLUETOOTH_OFF: [&str; 11] = [
    "...#..x", "...##x.", "#..#x#.", ".#.x..#", "..x#.#.", "..x##..", ".x##.#.", "x#.#..#",
    "#..#.#.", "...##..", "...#...",
];

/// Plug (prongs pointing right) and the wall socket it came out of.
const PLUG: [&str; 7] = [
    "..####...",
    ".#####.##",
    "######...",
    "######...",
    "######...",
    ".#####.##",
    "..####...",
];
const SOCKET: [&str; 7] = [
    ".#####", "..####", "######", "######", "######", "..####", ".#####",
];

// ---- mouths ----------------------------------------------------------------

const SMIRK: [&str; 3] = ["..........#", "#........#.", ".########.."];
const SMILE: [&str; 3] = ["#.........#", ".#.......#.", "..#######.."];
const GRIN: [&str; 4] = ["#########", "#.......#", ".#.....#.", "..#####.."];
const FLAT: [&str; 1] = ["#########"];
const OH: [&str; 4] = [".###.", "#...#", "#...#", ".###."];
const WOBBLY: [&str; 2] = [".##..##..##.", "#..##..##..#"];
const ZIGZAG: [&str; 3] = ["..#...#...#..", ".#.#.#.#.#.#.", "#...#...#...#"];
const TALK: [[&str; 4]; 3] = [
    [".......", "#######", ".......", "......."],
    [".......", ".#####.", "#.....#", ".#####."],
    [".#####.", "#.....#", "#.....#", ".#####."],
];

/// The items that make up `pose`'s face (never more than three).
pub(super) fn items(pose: &Pose) -> Vec<Item> {
    use Expression::*;
    let f = pose.frame as usize;
    let blink = |art: &[&str], col, (top, bottom): (usize, usize)| {
        let eye = Item::art(col, 1, Ink::Mint, art);
        let shut = ((bottom - top) as f32 * (1.0 - pose.eye_open.clamp(0.0, 1.0))).round() as usize;
        if shut >= bottom - top {
            // Fully closed: just the bottom line of the eye.
            eye.hide_rows(top, bottom - 1)
        } else {
            eye.hide_rows(top, top + shut)
        }
    };
    let smug_eyes = || {
        vec![
            blink(&SMUG_LEFT, 5, SMUG_LEFT_EYE_ROWS),
            blink(&SMUG_RIGHT, 20, SMUG_RIGHT_EYE_ROWS),
        ]
    };
    let mint = |col, row, art: &[&str]| Item::art(col, row, Ink::Mint, art);

    let mut v = match pose.expression {
        Smug => {
            let mut v = smug_eyes();
            v.push(mint(10, 13, &SMIRK));
            v
        }
        Talking => {
            let frame = ((pose.mouth.clamp(0.0, 1.0) * 2.0).round() as usize).min(2);
            let mut v = smug_eyes();
            v.push(mint(13, 12, &TALK[frame]));
            v
        }
        Charging => {
            // Bolts charge up top-to-bottom, then stay lit.
            let shown = (2 + f * 2).min(BOLT.len());
            let bolt = |col| Item::art(col, 1, Ink::Bolt, &BOLT).hide_rows(shown, BOLT.len());
            vec![bolt(7), bolt(20), mint(11, 13, &GRIN)]
        }
        Unplugged => {
            // Plug starts in the socket and slides out to the left.
            let col = 15 - (f as i32 * 3).min(10);
            vec![mint(col, 3, &PLUG), mint(22, 3, &SOCKET), mint(13, 12, &OH)]
        }
        BatteryLow => {
            let mut b = Item::art(8, 2, Ink::Amber, &BATTERY);
            if f % 4 < 2 {
                // One last bar, blinking.
                for row in b.cells.iter_mut().take(6).skip(2) {
                    row[2] = Some(Ink::Amber);
                    row[3] = Some(Ink::Amber);
                }
            }
            vec![b, mint(10, 13, &WOBBLY)]
        }
        BatteryCritical => {
            let b = Item::art(8, 2, Ink::Alert, &BATTERY);
            let b = if f.is_multiple_of(2) {
                b
            } else {
                b.hide_rows(0, BATTERY.len())
            };
            vec![b, mint(9, 13, &ZIGZAG)]
        }
        WifiOn => {
            // Dot first, then each arc lights up outward.
            let first_row = [7, 7, 5, 5, 3, 3].get(f).copied().unwrap_or(0);
            vec![
                mint(9, 1, &WIFI).hide_rows(0, first_row),
                mint(10, 13, &SMILE),
            ]
        }
        WifiOff => {
            let icon = mint(9, 1, &WIFI_OFF);
            let icon = if f < 3 {
                icon.without(Ink::Alert)
            } else {
                icon
            };
            vec![icon, mint(11, 14, &FLAT)]
        }
        BluetoothOn => vec![mint(12, 1, &BLUETOOTH), mint(10, 13, &SMILE)],
        BluetoothOff => {
            let icon = mint(12, 1, &BLUETOOTH_OFF);
            let icon = if f < 3 {
                icon.without(Ink::Alert)
            } else {
                icon
            };
            vec![icon, mint(11, 14, &FLAT)]
        }
    };
    v.truncate(3);
    v
}

pub(super) fn draw_face(pm: &mut Pixmap, pose: &Pose, ts: Transform) {
    let mut screen = Screen::new();
    let look = (
        (pose.look.0.clamp(-1.0, 1.0) * 1.5).round() as i32,
        pose.look.1.clamp(-1.0, 1.0).round() as i32,
    );
    for item in items(pose) {
        screen.stamp(&item, look);
    }
    screen.draw(pm, ts);
}

#[cfg(test)]
mod tests {
    use super::super::robot::draw_robot;
    use super::*;

    fn pose(expression: Expression, frame: u8) -> Pose {
        let mouth = if expression == Expression::Talking {
            0.8
        } else {
            0.0
        };
        Pose {
            expression,
            mouth,
            frame,
            ..Pose::rest()
        }
    }

    #[test]
    fn at_most_three_items_and_all_on_screen() {
        for e in Expression::ALL {
            for f in 0..40 {
                let items = items(&pose(e, f));
                assert!(
                    items.len() <= 3,
                    "{e:?} frame {f} has {} items",
                    items.len()
                );
                for it in &items {
                    assert!(
                        it.fits(),
                        "{e:?} frame {f}: item at ({},{}) spills off",
                        it.col,
                        it.row
                    );
                }
            }
        }
    }

    #[test]
    fn blinking_hides_eye_but_keeps_brow() {
        let lit = |open| {
            let mut s = Screen::new();
            for it in items(&Pose {
                eye_open: open,
                ..Pose::rest()
            }) {
                s.stamp(&it, (0, 0));
            }
            s.lit()
        };
        assert!(lit(0.0) < lit(0.5) && lit(0.5) < lit(1.0));
        assert!(lit(0.0) > 20, "brows, closed-eye lines and mouth remain");
    }

    #[test]
    fn reactions_animate() {
        for e in [
            Expression::Charging,
            Expression::Unplugged,
            Expression::WifiOn,
            Expression::BatteryLow,
        ] {
            let first = items(&pose(e, 0));
            assert!(
                (1..8).any(|f| items(&pose(e, f)) != first),
                "{e:?} should change over frames"
            );
        }
    }

    fn face(expression: Expression) -> Pixmap {
        let mut pm = Pixmap::new(240, 240).unwrap();
        draw_robot(&mut pm, &pose(expression, 8), 2.0);
        pm
    }

    #[test]
    fn every_expression_is_distinct() {
        let faces: Vec<(Expression, Pixmap)> =
            Expression::ALL.iter().map(|&e| (e, face(e))).collect();
        for (i, (ea, a)) in faces.iter().enumerate() {
            for (eb, b) in &faces[i + 1..] {
                assert_ne!(a.data(), b.data(), "{ea:?} looks identical to {eb:?}");
            }
        }
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/faces.png cargo test contact_sheet -- --ignored`
    #[test]
    #[ignore]
    fn contact_sheet() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let cols = 5;
        let rows = Expression::ALL.len().div_ceil(cols) as u32;
        let mut sheet = Pixmap::new(240 * cols as u32, 240 * rows).unwrap();
        sheet.fill(tiny_skia::Color::from_rgba8(0xd8, 0xdd, 0xe3, 255));
        for (i, &e) in Expression::ALL.iter().enumerate() {
            let (x, y) = ((i % cols) as i32 * 240, (i / cols) as i32 * 240);
            let f = face(e);
            sheet.draw_pixmap(
                x,
                y,
                f.as_ref(),
                &Default::default(),
                Default::default(),
                None,
            );
        }
        sheet.save_png(path).unwrap();
    }
}
