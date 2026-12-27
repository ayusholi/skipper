//! Skipper's faces, as pixel art on the dot-matrix screen.
//!
//! Rule: at most three items per face — two eyes + a mouth, or icon(s) + a mouth.
//! Event faces swap the eyes for the icon that explains what happened.

use tiny_skia::{Pixmap, Transform};

use super::matrix::{COLS, Ink, Item, ROWS, Screen};
use crate::render::animation::{BAR_FRAMES, Expression, Pose};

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

/// Rows of a 10-row eye that blinking closes.
const ALERT_EYE: [&str; 10] = [
    ".#####.", "#######", "#######", "##...##", "##...##", "##...##", "#######", "#######",
    "#######", ".#####.",
];
const ALERT_EYE_ROWS: (usize, usize) = (0, 10);

/// Happy closed arcs.
const PLEASED_EYE: [&str; 4] = ["..###..", ".#####.", "##...##", "#.....#"];

/// Brows slanting down toward the middle over narrowed eyes.
const ANNOYED_LEFT: [&str; 10] = [
    ".......", "##.....", "####...", "..####.", "....###", ".......", "#######", "#######",
    "#######", ".#####.",
];
const ANNOYED_RIGHT: [&str; 10] = [
    ".......", ".....##", "...####", ".####..", "###....", ".......", "#######", "#######",
    "#######", ".#####.",
];
const ANNOYED_EYE_ROWS: (usize, usize) = (6, 10);

/// Shut eyes.
const SLEEPING_EYE: [&str; 2] = ["#.....#", ".#####."];

/// Looking up: one eye open, the other squinting.
const REELS: [[&str; 9]; 4] = [
    [
        "..#####..",
        ".#######.",
        "###...###",
        "###...###",
        "#########",
        "###...###",
        "###...###",
        ".#######.",
        "..#####..",
    ],
    [
        "..#####..",
        ".#######.",
        "#####..##",
        "#####..##",
        "#########",
        "##..#####",
        "##..#####",
        ".#######.",
        "..#####..",
    ],
    [
        "..#####..",
        ".#######.",
        "#########",
        "##..#..##",
        "##..#..##",
        "##..#..##",
        "#########",
        ".#######.",
        "..#####..",
    ],
    [
        "..#####..",
        ".#######.",
        "##..#####",
        "##..#####",
        "#########",
        "#####..##",
        "#####..##",
        ".#######.",
        "..#####..",
    ],
];
/// The tape running between the reels.
const TAPE: [&str; 1] = ["####################"];

/// Drooping at the outer corners (left eye; the right one is its mirror).
const SAD_LEFT: [&str; 6] = [
    "....###", "..#####", ".######", "#######", "#######", ".#####.",
];
const SAD_RIGHT: [&str; 6] = [
    "###....", "#####..", "######.", "#######", "#######", ".#####.",
];
/// Crying eyes: the bottom of the sad eyes, the rest squeezed shut.
const CRY_EYE_ROWS: (usize, usize) = (0, 3);

/// Round eyes under a raised brow line.
const SURPRISED_EYE: [&str; 10] = [
    "..#####..",
    ".........",
    ".#######.",
    "#########",
    "###...###",
    "##.....##",
    "##.....##",
    "###...###",
    "#########",
    ".#######.",
];

/// A spiral; each frame it has gone a quarter turn further.
const DIZZY_EYE: [&str; 9] = [
    "..#####..",
    ".#.....#.",
    "#..##...#",
    "#.#..#..#",
    "#.#.##..#",
    "#.#....#.",
    "#..####..",
    ".#.......",
    "..######.",
];

/// What is left of the picture as his screen goes off.
const LINE: &str = "##############################";

/// Thin arcs, upturned (a laugh).
const LAUGH_EYE: [&str; 3] = ["..###..", ".#...#.", "#.....#"];

const HEART_EYE: [&str; 6] = [
    ".##.##.", "#######", "#######", ".#####.", "..###..", "...#...",
];

/// Eyes cast down.
const DOWN_EYE: [&str; 3] = ["#######", "#######", ".#####."];

/// Level lids over steady eyes.
const FOCUS_EYE: [&str; 6] = [
    "#######", ".......", "#######", "#######", "#######", ".#####.",
];
const FOCUS_EYE_ROWS: (usize, usize) = (2, 6);

/// 3x5 digits.
pub(super) const DIGITS: [[&str; 5]; 10] = [
    ["###", "#.#", "#.#", "#.#", "###"],
    [".#.", "##.", ".#.", ".#.", "###"],
    ["###", "..#", "###", "#..", "###"],
    ["###", "..#", ".##", "..#", "###"],
    ["#.#", "#.#", "###", "..#", "..#"],
    ["###", "#..", "###", "..#", "###"],
    ["###", "#..", "###", "#.#", "###"],
    ["###", "..#", "..#", ".#.", ".#."],
    ["###", "#.#", "###", "#.#", "###"],
    ["###", "#.#", "###", "..#", "###"],
];

/// `n` in the middle of the screen's lower part.
fn number(n: u8) -> Item {
    let digits: Vec<_> = n
        .to_string()
        .bytes()
        .map(|b| DIGITS[usize::from(b - b'0')])
        .collect();
    let rows: Vec<String> = (0..5)
        .map(|r| digits.iter().map(|d| d[r]).collect::<Vec<_>>().join("."))
        .collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let col = (COLS - rows[0].len()) as i32 / 2;
    Item::art(col, 11, Ink::Amber, &rows)
}

// ---- icons -----------------------------------------------------------------

/// A sealed envelope.
const ENVELOPE: [&str; 10] = [
    "###############",
    "##...........##",
    "#.#.........#.#",
    "#..#.......#..#",
    "#...#.....#...#",
    "#....#...#....#",
    "#.....###.....#",
    "#.............#",
    "#.............#",
    "###############",
];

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
const SMALL_O: [&str; 3] = [".##.", "#..#", ".##."];
const FROWN: [&str; 3] = ["..#######..", ".#.......#.", "#.........#"];
const SNORE: [&str; 1] = ["###"];
const SAD_MOUTH: [&str; 2] = [".#######.", "#.......#"];
const LAUGH_MOUTH: [&str; 4] = [
    "#############",
    ".###########.",
    "..#########..",
    "...#######...",
];
const SHY_MOUTH: [&str; 2] = [".##..##.", "#..##..#"];
const OH: [&str; 4] = [".###.", "#...#", "#...#", ".###."];
const WOBBLY: [&str; 2] = [".##..##..##.", "#..##..##..#"];
const ZIGZAG: [&str; 3] = ["..#...#...#..", ".#.#.#.#.#.#.", "#...#...#...#"];
const TALK: [[&str; 4]; 3] = [
    [".......", "#######", ".......", "......."],
    [".......", ".#####.", "#.....#", ".#####."],
    [".#####.", "#.....#", "#.....#", ".#####."],
];

/// Tear streams run this many rows, a tear starting every `TEAR_ROWS` frames.
const TEAR_ROWS: usize = 8;

/// The row a crying eye starts on.
const CRY_EYE_TOP: i32 = 4;
/// The eye is padded with empty rows down to the bottom of the screen, so a tear has room.
const CRY_PADDED_ROWS: usize = ROWS - CRY_EYE_TOP as usize;

/// A squeezed eye with a tear falling under it (`phase` offsets the loop).
fn crying_eye(art: &[&str], col: i32, f: usize, phase: usize, tear_col: usize) -> Item {
    let mut eye =
        Item::art(col, CRY_EYE_TOP, Ink::Mint, art).hide_rows(CRY_EYE_ROWS.0, CRY_EYE_ROWS.1);
    let width = art[0].len();
    // Pad down to the bottom of the screen, then light one tear pixel.
    while eye.cells.len() < CRY_PADDED_ROWS {
        eye.cells.push(vec![None; width]);
    }
    eye.cells[art.len() + (f + phase) % TEAR_ROWS][tear_col] = Some(Ink::Mint);
    eye
}

/// An eye cast down, with blush dots two rows under it.
fn shy_eye(col: i32) -> Item {
    let mut eye = Item::art(col, 7, Ink::Mint, &DOWN_EYE);
    for _ in 0..2 {
        eye.cells.push(vec![None; 7]);
    }
    let mut blush = vec![None; 7];
    for c in [1, 3, 5] {
        blush[c] = Some(Ink::Amber);
    }
    eye.cells.push(blush);
    eye
}

/// A spiral eye after `quarters` quarter turns.
fn dizzy_eye(col: i32, quarters: usize) -> Item {
    let mut eye = Item::art(col, 2, Ink::Mint, &DIZZY_EYE);
    for _ in 0..quarters % 4 {
        let n = eye.cells.len();
        let was = eye.cells.clone();
        for (r, row) in eye.cells.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell = was[n - 1 - c][r];
            }
        }
    }
    eye
}

/// Height of each bar, one row per step of the loop.
const BARS: [[usize; 7]; BAR_FRAMES as usize] = [
    [5, 9, 13, 7, 10, 4, 8],
    [8, 12, 9, 11, 6, 7, 5],
    [12, 8, 5, 14, 9, 11, 7],
    [9, 5, 8, 10, 13, 8, 11],
    [6, 10, 12, 6, 11, 14, 8],
    [11, 14, 7, 9, 7, 10, 5],
    [7, 11, 10, 13, 5, 6, 10],
    [4, 7, 14, 8, 12, 9, 13],
];

/// Seven bars standing on one line.
fn bars(frame: usize) -> Item {
    const TALL: usize = 14;
    let heights = BARS[frame % BARS.len()];
    let cells = (0..TALL)
        .map(|row| {
            let mut line = Vec::with_capacity(heights.len() * 4);
            for h in heights {
                let lit = (TALL - row <= h).then_some(Ink::Mint);
                line.extend([lit, lit, lit, None]);
            }
            line.pop();
            line
        })
        .collect();
    Item {
        col: 2,
        row: 2,
        cells,
    }
}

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
        Idle => {
            let mut v = smug_eyes();
            v.push(mint(10, 13, &SMIRK));
            v
        }
        Alert => vec![
            blink(&ALERT_EYE, 5, ALERT_EYE_ROWS),
            blink(&ALERT_EYE, 20, ALERT_EYE_ROWS),
            mint(14, 13, &SMALL_O),
        ],
        Pleased => vec![
            mint(5, 4, &PLEASED_EYE),
            mint(20, 4, &PLEASED_EYE),
            mint(11, 12, &GRIN),
        ],
        Heart => {
            let eye = |col| Item::art(col, 4, Ink::Alert, &HEART_EYE);
            vec![eye(5), eye(20), mint(11, 12, &GRIN)]
        }
        Annoyed => vec![
            blink(&ANNOYED_LEFT, 5, ANNOYED_EYE_ROWS),
            blink(&ANNOYED_RIGHT, 20, ANNOYED_EYE_ROWS),
            mint(10, 13, &FROWN),
        ],
        Sleeping => vec![
            mint(5, 8, &SLEEPING_EYE),
            mint(20, 8, &SLEEPING_EYE),
            mint(15, 14, &SNORE),
        ],
        Thinking => vec![
            mint(4, 3, &REELS[f % 4]),
            mint(19, 3, &REELS[f % 4]),
            mint(6, 14, &TAPE),
        ],
        Mail => vec![mint(8, 1, &ENVELOPE), mint(10, 13, &SMILE)],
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
        Sad => vec![
            mint(5, 4, &SAD_LEFT),
            mint(20, 4, &SAD_RIGHT),
            mint(11, 13, &SAD_MOUTH),
        ],
        Crying => vec![
            crying_eye(&SAD_LEFT, 5, f, 0, 4),
            crying_eye(&SAD_RIGHT, 20, f, TEAR_ROWS / 2, 2),
            mint(11, 13, &SAD_MOUTH),
        ],
        Laughing => vec![
            mint(5, 5, &LAUGH_EYE),
            mint(20, 5, &LAUGH_EYE),
            mint(9, 11, &LAUGH_MOUTH),
        ],
        Embarrassed => vec![shy_eye(5), shy_eye(20), mint(12, 15, &SHY_MOUTH)],
        Surprised => vec![
            mint(4, 1, &SURPRISED_EYE),
            mint(19, 1, &SURPRISED_EYE),
            mint(14, 13, &OH),
        ],
        Dizzy => vec![dizzy_eye(4, f), dizzy_eye(19, f), mint(10, 13, &WOBBLY)],
        // The picture shrinks to a line, the line to a dot, and the dot blips once.
        Out => match f {
            0 => vec![mint(1, 7, &[LINE; 4])],
            1 => vec![mint(1, 8, &[LINE; 2])],
            2 => vec![mint(9, 8, &[&LINE[..14]; 2])],
            3 | 4 | 6 => vec![mint(15, 8, &[&LINE[..2]; 2])],
            _ => vec![],
        },
        Music => vec![bars(f)],
        Focus => vec![
            blink(&FOCUS_EYE, 5, FOCUS_EYE_ROWS),
            blink(&FOCUS_EYE, 20, FOCUS_EYE_ROWS),
            number(pose.frame),
        ],
    };
    v.truncate(3);
    v
}

/// A reaction's animation has finished by this frame.
const SETTLED_FRAME: u8 = 8;

fn screen_for(pose: &Pose) -> Screen {
    let mut screen = Screen::new();
    let look = (
        (pose.look.0.clamp(-1.0, 1.0) * 1.5).round() as i32,
        pose.look.1.clamp(-1.0, 1.0).round() as i32,
    );
    for item in items(pose) {
        screen.stamp(&item, look);
    }
    screen
}

pub(super) fn draw_face(pm: &mut Pixmap, pose: &Pose, ts: Transform) {
    let screen = screen_for(pose);
    if pose.blend < 1.0 {
        let old = screen_for(&Pose {
            expression: pose.from,
            frame: SETTLED_FRAME,
            mouth: 0.0,
            ..*pose
        });
        screen.draw_blend(pm, ts, &old, pose.blend);
    } else {
        screen.draw(pm, ts);
    }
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
            from: expression,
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
    fn the_focus_face_shows_the_minutes() {
        for n in [0, 9, 45, 180, 255] {
            let items = items(&pose(Expression::Focus, n));
            assert!(items.iter().all(Item::fits), "{n}");
        }
        assert_ne!(number(45), number(46));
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
    fn mood_eyes_differ_from_each_other() {
        let eyes: Vec<_> = Expression::MOODS
            .iter()
            .map(|&e| items(&pose(e, 0))[..2].to_vec())
            .collect();
        for (i, a) in eyes.iter().enumerate() {
            for b in &eyes[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn each_mood_changes_the_antenna() {
        // Everything above the head is antenna.
        let top = |e| face(e).data()[..320 * 4 * 90].to_vec();
        let tops: Vec<_> = Expression::MOODS.iter().map(|&e| top(e)).collect();
        for (i, a) in tops.iter().enumerate() {
            for b in &tops[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn half_blended_face_is_neither_end() {
        let mut pm = Pixmap::new(320, 280).unwrap();
        let half = Pose {
            from: Expression::Idle,
            blend: 0.5,
            ..pose(Expression::Annoyed, 8)
        };
        draw_robot(&mut pm, &half, 2.0);
        assert_ne!(pm.data(), face(Expression::Idle).data());
        assert_ne!(pm.data(), face(Expression::Annoyed).data());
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
        let mut pm = Pixmap::new(320, 280).unwrap();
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

    const NEW_FACES: [Expression; 5] = [
        Expression::Sad,
        Expression::Crying,
        Expression::Laughing,
        Expression::Embarrassed,
        Expression::Surprised,
    ];

    #[test]
    fn new_faces_have_names() {
        for (e, name) in
            NEW_FACES
                .iter()
                .zip(["sad", "crying", "laughing", "embarrassed", "surprised"])
        {
            assert_eq!(Expression::from_name(name), Some(*e));
        }
    }

    #[test]
    fn new_faces_draw_distinct_pixels() {
        let mut faces = vec![(Expression::Idle, face(Expression::Idle))];
        faces.extend(NEW_FACES.iter().map(|&e| (e, face(e))));
        for (i, (ea, a)) in faces.iter().enumerate() {
            for (eb, b) in &faces[i + 1..] {
                assert_ne!(a.data(), b.data(), "{ea:?} looks identical to {eb:?}");
            }
        }
    }

    #[test]
    fn his_screen_goes_off_a_line_then_a_dot_then_black() {
        let lit = |frame| screen_for(&pose(Expression::Out, frame)).lit();
        assert!(lit(0) > lit(1) && lit(1) > lit(2) && lit(2) > lit(3));
        assert!(lit(3) > 0, "the dot");
        assert_eq!((lit(7), lit(SETTLED_FRAME)), (0, 0), "black");
    }

    #[test]
    fn tears_move_only_when_crying() {
        assert_ne!(
            items(&pose(Expression::Crying, 0)),
            items(&pose(Expression::Crying, 2))
        );
        assert_eq!(
            items(&pose(Expression::Sad, 0)),
            items(&pose(Expression::Sad, 2))
        );
        // The stream loops: the same frame, one loop later.
        assert_eq!(
            items(&pose(Expression::Crying, 1)),
            items(&pose(Expression::Crying, 9))
        );
    }

    /// Dev aid: `SKIPPER_PREVIEW=/tmp/faces.png cargo test contact_sheet -- --ignored`
    #[test]
    #[ignore]
    fn contact_sheet() {
        let path = std::env::var("SKIPPER_PREVIEW").expect("set SKIPPER_PREVIEW");
        let cols = 5;
        let rows = Expression::ALL.len().div_ceil(cols) as u32;
        let mut sheet = Pixmap::new(320 * cols as u32, 280 * rows).unwrap();
        sheet.fill(tiny_skia::Color::from_rgba8(0xd8, 0xdd, 0xe3, 255));
        for (i, &e) in Expression::ALL.iter().enumerate() {
            let (x, y) = ((i % cols) as i32 * 320, (i / cols) as i32 * 280);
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
