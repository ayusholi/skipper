//! Skipper's shape: a boxy head with a pack on its back, round ears, a small torso and two
//! tracks, and the paint on them. Drawn with [`super::solid`] in his 120x120 box.

use tiny_skia::{Color, PathBuilder, Pixmap, Transform};

use super::animation::{Facing, Pose};
use super::arm;
use super::crew;
use super::face::draw_face;
use super::paint::*;
use super::power::CENTRE;
use super::robot::{Antenna, INSET};
use super::solid::{
    self, CLEATS, Canvas, INK_W, Mat, Mesh, P2, Paint, Place, Slab, V3, curve, merged, project,
    round_box, sub, turned,
};

/// The middle of him, and the floor under him.
const MIDDLE: f32 = 60.0;
const FLOOR: f32 = 114.0;
/// Where the head nods and tilts from.
const NECK: f32 = 86.0;
/// We look at him from a little below, degrees.
const PITCH: f32 = 7.0;
/// How far the head sinks at full crouch, and how tall the torso is left.
const CROUCH_DROP: f32 = 10.0;
const CROUCH_TORSO: f32 = 0.85;
/// Half the width of his tracks, and half their depth.
const TRACKS: P2 = (39.0, 24.0);
/// What sticks out of his head, seen from above: ears, front, back and pack.
const HEAD: [P2; 5] = [
    (51.0, 10.0),
    (51.0, -10.0),
    (43.0, 26.0),
    (43.0, -22.0),
    (24.0, -35.0),
];
/// Length of one track's loop, logical px.
pub const TRACK_LOOP: f32 = 2.0 * 34.0 + std::f32::consts::TAU * 7.0;
/// How far each track is from the middle.
const TRACK_X: f32 = 29.0;
/// Where the speaker grille is on his chest, and where its front is.
pub const GRILLE: (f32, f32, f32) = (60.0, 99.0, 6.0);
const CHEST: f32 = 19.0;
/// The antenna: where the stalk starts, where the bulb sits, and the bend between, degrees.
const STALK: P2 = (60.0, 25.0);
const BULB: P2 = (64.5, 10.5);
const KINK: f32 = 12.0;

/// Half of what `(wide, deep)` shows as when turned.
fn half((wide, deep): P2, yaw: f32) -> f32 {
    let (s, c) = yaw.to_radians().sin_cos();
    wide * c.abs() + deep * s.abs()
}

/// How far his head comes out from the middle on the side `way` is, when turned.
fn head_out(way: f32, yaw: f32) -> f32 {
    let (s, c) = yaw.to_radians().sin_cos();
    let out = HEAD.map(|(x, z)| (x * c).abs() + z * s * way);
    out.into_iter().fold(0.0, f32::max)
}

/// Where his parts are, for one pose. The bob is not in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stance {
    pub head: Place,
    /// The arms hang on it, and what he carries.
    pub torso: Place,
    pub tracks: Place,
    /// How far the whole of him is off upright, degrees clockwise.
    pub off: f32,
}

impl Stance {
    pub fn of(pose: &Pose) -> Stance {
        let (b, t) = (&pose.body, &pose.turn);
        // Scripts are written for facing right.
        let way = if b.facing == Facing::Left { -1.0 } else { 1.0 };
        let round = b.spin.clamp(0.0, 1.0) * 360.0;
        let (body_yaw, head_yaw) = (t.body + round, t.head + round);
        let (crouch, lie) = (b.crouch.clamp(0.0, 1.0), b.lie.clamp(0.0, 1.0) * way);
        let lean = (b.lean.clamp(-25.0, 25.0) * way + t.lean).clamp(-25.0, 25.0);
        let tilt = b.head_tilt.clamp(-30.0, 30.0) * way;
        let foot = half(TRACKS, body_yaw);
        // He tips over the end of the tracks that stays down, so nothing sinks into the floor,
        // nor out of the window as he flies.
        let sinks = |deg: f32| foot * deg.abs().to_radians().sin();
        let lift = sinks(lean) + sinks(t.tilt);
        let sink = crouch * CROUCH_DROP + t.squash * (FLOOR - NECK);
        // Lying down he goes over their other end, and is put back in the middle.
        let end = (MIDDLE - way * foot, FLOOR);
        let across = lie * (55.0 + foot);
        // Past the end of the tracks, his head is what comes down on the floor.
        let (s, c) = (90.0 * lie.abs()).to_radians().sin_cos();
        let over = head_out(-way, head_yaw) - foot;
        let up = (over * s - (FLOOR - NECK - sink) * c).max(0.0);
        let whole = move |[x, y, z]: V3| {
            let (x, y) = turned((x - end.0, y - end.1), -90.0 * lie);
            let (x, y) = (x + end.0 + across, y + end.1 - up);
            let (x, y) = turned((x - MIDDLE, y - FLOOR), lean);
            let (y, z) = turned((y - lift, z), PITCH);
            let (x, y) = (x + MIDDLE - CENTRE.0, y + FLOOR - CENTRE.1);
            let (x, y) = turned((x, y), t.tilt);
            let jolt = b.jolt.clamp(-6.0, 6.0);
            [x + CENTRE.0 + jolt, y + CENTRE.1, z]
        };
        let yaw = |[x, y, z]: V3, deg: f32| {
            let (z, x) = turned((z, x - MIDDLE), deg);
            [x + MIDDLE, y, z]
        };
        let tall = (1.0 - (1.0 - CROUCH_TORSO) * crouch) * (1.0 - t.squash);
        let wide = 1.0 + t.squash * 0.5;
        Stance {
            head: Place::of(|[x, y, z]| {
                let (y, z) = turned((y - NECK, z), t.nod);
                let (x, y) = turned((x - MIDDLE, y), tilt);
                let [x, y, z] = yaw([x + MIDDLE, y + NECK, z], head_yaw);
                whole([x + pose.head.0, y + sink + pose.head.1, z])
            }),
            torso: Place::of(|[x, y, z]| {
                let (x, y) = (MIDDLE + (x - MIDDLE) * wide, FLOOR + (y - FLOOR) * tall);
                whole(yaw([x, y, z * wide], body_yaw))
            }),
            tracks: Place::of(|p| whole(yaw(p, body_yaw))),
            off: lean - 90.0 * lie + t.tilt,
        }
    }

    /// The face of his chest as seen, for flat things drawn on it; None from behind.
    pub fn chest(&self) -> Option<Transform> {
        let on = |dx: f32, dy: f32| {
            let [x, y, _] = project(self.torso.at([GRILLE.0 + dx, GRILLE.1 + dy, CHEST]));
            (x, y)
        };
        let (o, x, y) = (on(0.0, 0.0), on(1.0, 0.0), on(0.0, 1.0));
        let ts = Transform::from_row(x.0 - o.0, x.1 - o.1, y.0 - o.0, y.1 - o.1, o.0, o.1);
        (ts.sx * ts.sy - ts.kx * ts.ky > 0.05).then_some(ts)
    }

    /// Under the middle of each track, turned as he is.
    pub fn under(&self) -> [Transform; 2] {
        [-TRACK_X, TRACK_X].map(|x| {
            let [x, y, _] = project(self.tracks.at([MIDDLE + x, FLOOR - 1.0, 0.0]));
            Transform::from_translate(x, y).pre_rotate(self.off)
        })
    }

    /// The top right corner of his head, figure coords.
    pub fn brow(&self) -> P2 {
        let [x, y, _] = project(self.head.at([98.0, 33.0, 22.0]));
        (x, y)
    }

    /// The middle of the lamp on his antenna, figure coords.
    pub fn lamp(&self, antenna: &Antenna, sway: f32) -> P2 {
        let [x, y, _] = project(self.head.at(stalk(antenna, sway)[2]));
        (x, y)
    }

    /// Port, elbow and hand as they show, figure coords.
    pub fn joints(&self, a: &arm::ArmPose) -> [P2; 3] {
        arm::reaching(a).map(|p| {
            let [x, y, _] = project(self.torso.at(p));
            (x, y)
        })
    }

    /// Boxes round what is drawn of him, figure coords: (left, top, right, bottom).
    pub fn boxes(&self, pose: &Pose) -> Vec<(f32, f32, f32, f32)> {
        let round = |place: &Place, points: &[V3], spare: f32| {
            let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in points {
                let [x, y, _] = project(place.at(*p));
                b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
            (b.0 - spare, b.1 - spare, b.2 + spare, b.3 + spare)
        };
        let corners = |[x0, y0, z0]: V3, [x1, y1, z1]: V3| {
            [0, 1, 2, 3, 4, 5, 6, 7].map(|i| {
                let pick = |bit: usize, a, b| if i & bit == 0 { a } else { b };
                [pick(1, x0, x1), pick(2, y0, y1), pick(4, z0, z1)]
            })
        };
        let ink = INK_W + 0.75;
        let skull = corners([18.0, 28.0, -21.0], [102.0, 88.0, 25.0]);
        let pack = corners([36.0, 37.0, -34.0], [84.0, 79.0, -21.0]);
        let ears = corners([9.5, 47.0, -10.0], [110.5, 67.0, 10.0]);
        let torso = corners([24.5, 86.0, -19.0], [95.5, 112.0, 19.0]);
        let tracks = corners([21.0, 100.0, -24.0], [99.0, 114.0, 24.0]);
        let antenna = Antenna::now(pose);
        let mut all = vec![
            round(&self.head, &[skull, pack, ears].concat(), ink),
            round(&self.torso, &torso, ink),
            round(&self.tracks, &tracks, ink),
            round(&self.head, &stalk(&antenna, pose.turn.sway), 7.0),
        ];
        if pose.carry.is_some() {
            let side = CUBE / 2.0;
            let [x, y, z] = HELD;
            let cube = corners(
                [x - side, y - side, z - side],
                [x + side, y + side, z + side],
            );
            all.push(round(&self.torso, &cube, ink));
        }
        for a in pose.arms.iter().flatten().filter(|a| a.out > 0.02) {
            all.push(round(&self.torso, &arm::reaching(a), 8.0));
        }
        all
    }
}

/// The cube he carries: how big, and where its middle is.
const CUBE: f32 = 21.0;
const HELD: V3 = [60.0, 99.0, 34.0];

/// Foot, bend and tip of the antenna, in the head. `sway`: how far it whips, logical px.
fn stalk(antenna: &Antenna, sway: f32) -> [V3; 3] {
    let tip = (
        BULB.0 + antenna.lean.0 + sway,
        BULB.1 + antenna.lean.1 + sway.abs() * 0.15,
    );
    let half = ((tip.0 - STALK.0) / 2.0, (tip.1 - STALK.1) / 2.0);
    let bend = turned(half, -KINK / 2.0);
    [
        [STALK.0, STALK.1, 0.0],
        [STALK.0 + bend.0, STALK.1 + bend.1, 0.0],
        [tip.0, tip.1, 0.0],
    ]
}

fn colour(c: Color) -> [f32; 3] {
    [c.red(), c.green(), c.blue()].map(|v| v * 255.0)
}

fn flat(c: Color) -> Mat {
    Mat::Flat(colour(c))
}

/// Numbers of his painted sides.
const HEAD_FRONT: usize = 0;
const HEAD_SIDE: usize = 1;
const HEAD_BACK: usize = 2;
const TORSO_FRONT: usize = 3;
const TORSO_SIDE: usize = 4;
const SCRAP: usize = 5;
const MAIN: usize = 6;
const FACE: usize = 7;

/// The areas they cover: left, top, right, bottom.
const HEAD_AREA: [f32; 4] = [14.0, 24.0, 106.0, 92.0];
const TORSO_AREA: [f32; 4] = [26.0, 84.0, 94.0, 116.0];
const CUBE_AREA: [f32; 4] = [0.0, 0.0, CUBE, CUBE];
const FACE_AREA: [f32; 4] = [25.0, 39.0, 95.0, 81.0];

fn painted(area: [f32; 4], fine: f32, draw: impl Fn(&mut Pixmap, Transform)) -> Pixmap {
    let [x0, y0, x1, y1] = area;
    let side = |a: f32, b: f32| (((b - a) * fine).ceil() as u32).max(1);
    let mut pm = Pixmap::new(side(x0, x1), side(y0, y1)).expect("never zero");
    draw(
        &mut pm,
        Transform::from_scale(fine, fine).pre_translate(-x0, -y0),
    );
    pm
}

/// The pictures he is put together from, each kept for as long as it still holds.
struct Stage {
    /// The torso and tracks; with the head on it; with the face, arms and cube too.
    layers: [Canvas; 3],
    body: Option<([Place; 2], [f32; 2])>,
    head: Option<(Place, [V3; 3], Mat)>,
}

pub struct Figure {
    scale: f32,
    coat: Option<skipper_protocol::Paint>,
    fine: f32,
    head: Vec<Mesh>,
    glass: Mesh,
    torso: Vec<Mesh>,
    /// Left and right.
    tracks: [Vec<Mesh>; 2],
    cube: Vec<Mesh>,
    tube: Mesh,
    ball: Mesh,
    paints: Vec<Paint>,
    /// What the last of them shows.
    face: Option<Pose>,
    stage: Option<Stage>,
}

impl Figure {
    /// `coat`: another paint than his own.
    pub fn new(scale: f32, coat: Option<skipper_protocol::Paint>) -> Figure {
        // Finer than this can't be seen, and takes room.
        let fine = (scale * 2.0).clamp(2.0, 8.0);
        let side = |area, draw: fn(&mut Pixmap, Transform)| {
            let mut pm = painted(area, fine, draw);
            if let Some(coat) = coat {
                crew::repaint(&mut pm, coat);
            }
            Paint::new(&pm, (area[0], area[1]), fine)
        };
        // In the order of the numbers above. The face comes last, and changes.
        let paints = vec![
            side(HEAD_AREA, paint_head),
            side(HEAD_AREA, paint_head_side),
            side(HEAD_AREA, paint_head_back),
            side(TORSO_AREA, paint_torso),
            side(TORSO_AREA, paint_torso_side),
            side(CUBE_AREA, paint_scrap),
            side(CUBE_AREA, paint_main),
            side(FACE_AREA, |_, _| ()),
        ];
        let (head, glass) = head();
        Figure {
            scale,
            coat,
            fine,
            head,
            glass,
            torso: torso(),
            tracks: [-TRACK_X, TRACK_X].map(track),
            cube: cube(),
            tube: solid::tube(),
            ball: solid::ball(),
            paints,
            face: None,
            stage: None,
        }
    }

    /// His antenna as it is now, its lamp in the same paint as he is.
    pub fn antenna(&self, pose: &Pose) -> Antenna {
        let mut antenna = Antenna::now(pose);
        if let Some(coat) = self.coat {
            let c = crew::repainted(antenna.bulb.to_color_u8(), coat);
            antenna.bulb = Color::from_rgba8(c.red(), c.green(), c.blue(), c.alpha());
        }
        antenna
    }

    /// Draws him over `pm`. The bob, the shadow and the flat extras are not his to draw.
    pub fn draw(&mut self, pm: &mut Pixmap, pose: &Pose, stance: &Stance) {
        let (scale, fine) = (self.scale, self.fine);
        let antenna = self.antenna(pose);
        // Only what the face is drawn from, so a turn doesn't paint it again.
        let shown = Pose {
            eye_open: pose.eye_open,
            look: pose.look,
            expression: pose.expression,
            from: pose.from,
            blend: pose.blend,
            mouth: pose.mouth,
            frame: pose.frame,
            ..Pose::rest()
        };
        if self.face != Some(shown) {
            let face = painted(FACE_AREA, fine, |pm, ts| {
                let screen = rrect(20.0, 34.0, 80.0, 52.0, 1.0);
                let glass = vgrad(40.0, 80.0, SCREEN_TOP, SCREEN_BOTTOM);
                fill(pm, &screen, glass, ts);
                draw_face(pm, &shown, ts);
            });
            self.paints[FACE] = Paint::new(&face, (FACE_AREA[0], FACE_AREA[1]), fine);
            self.face = Some(shown);
        }

        let stage = self.stage.get_or_insert_with(|| Stage {
            layers: [(); 3].map(|()| Canvas::new(pm.width(), pm.height())),
            body: None,
            head: None,
        });
        let [body, head, top] = &mut stage.layers;
        let paints = &self.paints;
        let put = |on: &mut Canvas, m: &Mesh, mat: Mat, at: &Place, roll: f32| {
            on.draw(m, mat, paints, at, roll, scale, INSET);
        };

        // Turning on the spot, the tracks run against each other.
        let ahead = if pose.turn.body < 0.0 { -1.0 } else { 1.0 };
        let run = pose.tread * ahead;
        let twist = pose.turn.body.to_radians() * TRACK_X;
        let rolls = [run + twist, run - twist]
            .map(|px| px.rem_euclid(TRACK_LOOP) * CLEATS as f32 / TRACK_LOOP);
        let body_is = ([stance.torso, stance.tracks], rolls);
        if stage.body != Some(body_is) {
            body.clear();
            for (track, roll) in self.tracks.iter().zip(rolls) {
                for m in track {
                    put(body, m, m.mat, &stance.tracks, roll);
                }
            }
            for m in &self.torso {
                put(body, m, m.mat, &stance.torso, 0.0);
            }
            stage.body = Some(body_is);
            stage.head = None;
        }

        let [foot, bend, tip] = stalk(&antenna, pose.turn.sway);
        let lamp = flat(antenna.bulb);
        let head_is = (stance.head, [foot, bend, tip], lamp);
        if stage.head != Some(head_is) {
            head.copy(body);
            for m in &self.head {
                put(head, m, m.mat, &stance.head, 0.0);
            }
            let at = |p| stance.head.at(p);
            let wire = flat(rgb(0x4d, 0x57, 0x61));
            for (a, b) in [(foot, bend), (bend, tip)] {
                let stalk = Place::between(at(a), at(b), 0.9);
                put(head, &self.tube, wire, &stalk, 0.0);
            }
            put(head, &self.ball, lamp, &Place::ball(at(tip), 4.4), 0.0);
            stage.head = Some(head_is);
        }

        top.copy(head);
        put(top, &self.glass, self.glass.mat, &stance.head, 0.0);
        if let Some(main) = pose.carry {
            let side = if main { MAIN } else { SCRAP };
            for m in &self.cube {
                put(top, m, Mat::Painted(side), &stance.torso, 0.0);
            }
        }
        for a in pose.arms.iter().flatten().filter(|a| a.out > 0.02) {
            let [port, elbow, hand] = arm::reaching(a);
            let at = |p| stance.torso.at(p);
            let mut limb = |from: V3, to: V3, r: f32, c: Color| {
                // Folded up it has no length to draw.
                if sub(at(to), at(from)).iter().any(|d| d.abs() > 0.05) {
                    let place = Place::between(at(from), at(to), r);
                    put(top, &self.tube, flat(c), &place, 0.0);
                }
            };
            limb(port, elbow, 1.9, STEEL_DARK);
            limb(elbow, hand, 1.7, STEEL_DARK);
            for tip in arm::fingers(a) {
                limb(hand, tip, 1.0, STEEL_LIGHT);
            }
            for (p, r, c) in [(elbow, 2.7, AMBER), (hand, 2.3, STEEL_LIGHT)] {
                put(top, &self.ball, flat(c), &Place::ball(at(p), r), 0.0);
            }
        }
        top.onto(pm);
    }
}

/// A round plate `r` wide and `h` thick, its middle at the origin, facing forward.
fn plate(r: f32, h: f32, bevel: f32, mat: Mat) -> Vec<Mesh> {
    let k = match r {
        5.0.. => 5,
        2.0.. => 3,
        _ => 2,
    };
    let o = round_box(-r, -r, 2.0 * r, 2.0 * r, r, k);
    Slab::new(&o, (0.0, 0.0), (h / 2.0, -h / 2.0), bevel, mat).build()
}

/// What faced forward now faces right, or up.
fn sideways(m: Vec<Mesh>, at: V3) -> Vec<Mesh> {
    solid::moved(m, |[x, y, z]| [z, y, -x], at)
}

fn upward(m: Vec<Mesh>, at: V3) -> Vec<Mesh> {
    solid::moved(m, |[x, y, z]| [x, z, -y], at)
}

/// Sides are painted by depth and height, not round the outline.
fn by_depth(sides: &mut Mesh) {
    for v in &mut sides.verts {
        v.uv = (MIDDLE - v.p[2], v.p[1]);
    }
}

/// A dark ring round where something is set into him.
fn seat(r: f32, h: f32, at: V3) -> Vec<Mesh> {
    let mut ring = sideways(plate(r, h, 0.3, flat(OUTLINE)), at);
    ring.iter_mut().for_each(|m| m.ink = false);
    ring
}

/// The head without its glass, and the glass.
fn head() -> (Vec<Mesh>, Mesh) {
    // Round corners, but the top left one is knocked in toward the screen.
    let mut o: Vec<P2> = (0..8).map(|i| (31.0 + 7.25 * i as f32, 28.0)).collect();
    o.extend(curve(
        (89.0, 28.0),
        (96.2, 28.0),
        (102.0, 33.8),
        (102.0, 41.0),
        5,
    ));
    o.extend([41.0, 50.0, 60.0, 68.0].map(|y| (102.0, y)));
    o.extend(curve(
        (102.0, 75.0),
        (102.0, 82.2),
        (96.2, 88.0),
        (89.0, 88.0),
        5,
    ));
    o.extend((0..3).map(|i| (89.0 - 29.0 * i as f32, 88.0)));
    o.extend(curve(
        (31.0, 88.0),
        (23.8, 88.0),
        (18.0, 82.2),
        (18.0, 75.0),
        5,
    ));
    o.extend([75.0, 64.0, 52.0].map(|y| (18.0, y)));
    o.extend(curve(
        (18.0, 41.0),
        (18.0, 38.0),
        (19.0, 36.0),
        (21.0, 34.5),
        4,
    ));
    o.extend([(21.0, 34.5), (26.5, 37.0), (25.0, 31.0)]);
    o.extend(curve((25.0, 31.0), (27.0, 29.0), (28.5, 28.0), (31.0, 28.0), 3).skip(1));
    let whole = round_box(18.0, 28.0, 84.0, 60.0, 13.0, 5);
    let window = round_box(26.0, 40.0, 68.0, 40.0, 9.0, 4);
    let sides = [HEAD_FRONT, HEAD_SIDE, HEAD_BACK].map(Mat::Painted);
    let mut box_ = Slab {
        taper: 0.93,
        window: Some((&window, 2.4, Mat::Glass(FACE))),
        behind: Some(&whole),
        mats: sides,
        ..Slab::new(&o, (60.0, 58.0), (25.0, -21.0), 5.0, sides[0])
    }
    .build();
    by_depth(&mut box_[1]);
    let glass = box_.pop().expect("a window has glass");

    let pack = round_box(36.0, 37.0, 48.0, 42.0, 11.0, 4);
    let mut pack = Slab {
        taper: 0.84,
        mats: [HEAD_BACK, HEAD_SIDE, HEAD_BACK].map(Mat::Painted),
        ..Slab::new(&pack, (60.0, 58.0), (-14.0, -34.0), 5.0, sides[2])
    }
    .build();
    by_depth(&mut pack[1]);
    box_.extend(pack);

    let (steel, dark) = (flat(STEEL_SHADOW), flat(STEEL_DARK));
    for (ear, inner) in [(15.0, 18.6), (105.0, 101.4)] {
        box_.extend(seat(11.3, 7.0, [inner, 57.0, 0.0]));
        box_.extend(sideways(plate(10.0, 8.0, 2.4, steel), [ear, 57.0, 0.0]));
        box_.extend(sideways(plate(4.0, 11.0, 1.2, dark), [ear, 57.0, 0.0]));
    }
    // The foot of the antenna.
    box_.extend(upward(plate(6.5, 6.0, 1.6, steel), [60.0, 27.0, 0.0]));
    (merged(box_), glass)
}

fn torso() -> Vec<Mesh> {
    let o = round_box(29.0, 88.0, 62.0, 24.0, 9.0, 5);
    let front = Mat::Painted(TORSO_FRONT);
    let side = Mat::Painted(TORSO_SIDE);
    let mut all = Slab {
        mats: [front, side, side],
        ..Slab::new(&o, (60.0, 100.0), (CHEST, -CHEST), 4.0, front)
    }
    .build();
    by_depth(&mut all[1]);
    let steel = flat(STEEL_SHADOW);
    // The neck, and a port for each arm.
    all.extend(upward(plate(11.0, 9.0, 1.5, steel), [60.0, 87.0, 0.0]));
    for (port, inner) in [(28.0, 30.2), (92.0, 89.8)] {
        all.extend(seat(4.9, 5.0, [inner, 95.5, 2.0]));
        all.extend(sideways(plate(3.8, 6.5, 1.2, steel), [port, 95.5, 2.0]));
    }
    merged(all)
}

/// The track `x` from the middle, with its three rusty wheels.
fn track(x: f32) -> Vec<Mesh> {
    let o = round_box(-24.0, -7.0, 48.0, 14.0, 7.0, 5);
    let rubber = flat(rgb(0x29, 0x30, 0x3b));
    let mut all = Slab {
        mats: [rubber, Mat::Track, rubber],
        ..Slab::new(&o, (0.0, 0.0), (8.0, -8.0), 1.6, rubber)
    }
    .build();
    for v in &mut all[1].verts {
        v.uv.0 *= CLEATS as f32 / TRACK_LOOP;
    }
    for z in [-16.5, 0.0, 16.5] {
        for (r, wide, c) in [(4.6, 17.6, RUST_DARK), (1.8, 19.4, RUST)] {
            let wheel = plate(r, wide, 0.8, flat(c));
            all.extend(solid::moved(wheel, |v| v, [z, 0.0, 0.0]));
        }
    }
    merged(sideways(all, [MIDDLE + x, 107.0, 0.0]))
}

fn cube() -> Vec<Mesh> {
    let [x, y, z] = HELD;
    let half = CUBE / 2.0;
    let o = round_box(x - half, y - half, CUBE, CUBE, 1.6, 2);
    let any = Mat::Painted(SCRAP);
    let mut all = Slab::new(&o, (x, y), (z + half, z - half), 1.2, any).build();
    for (i, m) in all.iter_mut().enumerate() {
        for v in &mut m.verts {
            let across = match i {
                // Round the sides, whichever of the two it isn't flat along.
                1 => (v.p[2] - z) + if v.p[0] > x { half } else { -half } + half,
                _ => v.p[0] - x + half,
            };
            let down = match i {
                1 if (v.p[1] - y).abs() > half - 0.1 => v.p[0] - x + half,
                _ => v.p[1] - y + half,
            };
            v.uv = (across.rem_euclid(CUBE), down);
        }
    }
    merged(all)
}

fn paint_head(pm: &mut Pixmap, ts: Transform) {
    let head = rrect(0.0, 10.0, 120.0, 100.0, 1.0);
    fill(pm, &head, vgrad(28.0, 88.0, PAINT, PAINT_SHADE), ts);
    // Top sheen.
    stroke(
        pm,
        &line(34.0, 32.8, 62.0, 32.8),
        with_alpha(Color::WHITE, 0.3),
        2.0,
        ts,
    );
    // A long scratch through the paint to the steel, and a few chips.
    stroke(
        pm,
        &line(44.0, 36.0, 56.0, 31.2),
        with_alpha(BARE, 0.9),
        0.9,
        ts,
    );
    for (x, y, r) in [(70.0, 35.0, 1.1), (37.0, 85.0, 1.0), (82.0, 85.0, 1.3)] {
        dot(pm, x, y, r, BARE, ts);
    }
    // Battle scuffs, top right.
    stroke(
        pm,
        &line(87.0, 34.0, 93.0, 39.0),
        with_alpha(RUST_DARK, 0.55),
        1.2,
        ts,
    );
    stroke(
        pm,
        &line(91.0, 33.0, 96.0, 37.5),
        with_alpha(RUST_DARK, 0.4),
        1.0,
        ts,
    );
    // Rust creeping up from the bottom edge, and running down from the scuffs.
    for (x, y, r, a) in [
        (22.5, 80.0, 3.4, 0.55),
        (28.0, 85.0, 2.8, 0.6),
        (41.0, 86.2, 2.2, 0.5),
        (98.5, 70.0, 2.6, 0.5),
        (93.0, 79.0, 3.0, 0.55),
    ] {
        dot(pm, x, y, r, with_alpha(RUST, a), ts);
        dot(pm, x, y + 0.5, r * 0.5, with_alpha(RUST_DARK, a), ts);
    }
    stroke(
        pm,
        &line(90.5, 39.5, 91.3, 47.0),
        with_alpha(RUST, 0.7),
        1.2,
        ts,
    );
    // Rivets, one with a rust streak below it.
    stroke(
        pm,
        &line(96.4, 84.0, 96.4, 87.0),
        with_alpha(RUST, 0.8),
        1.1,
        ts,
    );
    for x in [24.0, 96.0] {
        dot(pm, x, 83.0, 1.6, STEEL_SHADOW, ts);
    }
    // Paint rubbed through to bare steel along the top-right corner, and the dent's rim.
    let mut pb = PathBuilder::new();
    pb.move_to(88.0, 29.7);
    pb.cubic_to(94.0, 29.7, 100.3, 34.0, 100.3, 40.0);
    if let Some(p) = pb.finish() {
        stroke(pm, &p, BARE, 1.8, ts);
    }
    stroke(
        pm,
        &line(21.6, 35.6, 26.0, 37.7),
        with_alpha(RUST_DARK, 0.8),
        1.0,
        ts,
    );
}
fn paint_torso(pm: &mut Pixmap, ts: Transform) {
    // Torso: a sturdy little box, nearly as wide as the face screen, in old yellow paint.
    fill(
        pm,
        &rrect(0.0, 80.0, 120.0, 40.0, 1.0),
        vgrad(88.0, 112.0, PAINT, PAINT_SHADE),
        ts,
    );
    // Grime where the rain runs off the shoulders.
    stroke(
        pm,
        &line(36.0, 90.6, 84.0, 90.6),
        with_alpha(Color::WHITE, 0.22),
        1.4,
        ts,
    );
    // Vent slots.
    for i in 0..3 {
        let y = 94.5 + i as f32 * 3.6;
        stroke(
            pm,
            &line(38.0, y, 52.0, y),
            with_alpha(RUST_DARK, 0.75),
            1.8,
            ts,
        );
    }
    // Scratches through the paint.
    for (a, b) in [((40.0, 102.0), (47.0, 99.5)), ((67.0, 91.5), (72.5, 92.0))] {
        stroke(
            pm,
            &line(a.0, a.1, b.0, b.1),
            with_alpha(BARE, 0.85),
            0.9,
            ts,
        );
    }
    // Mismatched grey plate, bolted over a patched hole, lower right.
    let plate = rrect(68.0, 93.5, 20.0, 10.5, 1.8);
    fill(pm, &plate, vgrad(93.5, 104.0, STEEL_LIGHT, STEEL_DARK), ts);
    stroke(pm, &plate, OUTLINE, 1.3, ts);
    for (x, y) in [(70.6, 96.0), (85.4, 96.0), (70.6, 101.6), (85.4, 101.6)] {
        dot(pm, x, y, 1.1, STEEL_SHADOW, ts);
    }
    // Paint rubbed through to bare steel on the top corners.
    for mirror in [false, true] {
        let x = |v: f32| if mirror { 120.0 - v } else { v };
        let mut pb = PathBuilder::new();
        pb.move_to(x(30.9), 97.0);
        pb.cubic_to(x(30.9), 92.0, x(34.0), 89.8, x(40.0), 89.8);
        if let Some(p) = pb.finish() {
            stroke(pm, &p, BARE, 2.0, ts);
        }
    }
    // Rivets, each weeping a little rust.
    for (x, y, len) in [(34.0, 92.8, 5.5), (86.5, 92.0, 4.0), (34.0, 100.5, 3.0)] {
        stroke(
            pm,
            &line(x + 0.4, y + 1.0, x + 0.4, y + len),
            with_alpha(RUST, 0.9),
            1.2,
            ts,
        );
        dot(pm, x, y, 1.5, STEEL_SHADOW, ts);
        dot(pm, x - 0.3, y - 0.3, 0.6, BARE, ts);
    }
    // Rust blooming along the bottom of the paint.
    for (x, y, r) in [(33.0, 101.0, 3.0), (51.0, 104.5, 2.2), (90.0, 100.0, 2.8)] {
        dot(pm, x, y, r, with_alpha(RUST, 0.6), ts);
        dot(
            pm,
            x + 0.4,
            y + 0.6,
            r * 0.5,
            with_alpha(RUST_DARK, 0.6),
            ts,
        );
    }
    paint_grille(pm, ts);
    // Status LED.
    dot(pm, 78.0, 98.5, 2.4, AMBER, ts);
    if let Some(p) = PathBuilder::from_circle(78.0, 98.5, 2.4) {
        stroke(pm, &p, with_alpha(OUTLINE, 0.6), 1.0, ts);
    }
}

fn slots(pm: &mut Pixmap, x: f32, y: f32, w: f32, n: usize, ts: Transform) {
    for i in 0..n {
        let y = y + i as f32 * 4.4;
        stroke(
            pm,
            &line(x, y, x + w, y),
            with_alpha(RUST_DARK, 0.75),
            2.0,
            ts,
        );
    }
}
fn weather(pm: &mut Pixmap, rust: &[(f32, f32, f32)], rivets: &[(f32, f32)], ts: Transform) {
    for &(x, y, r) in rust {
        dot(pm, x, y, r, with_alpha(RUST, 0.55), ts);
        dot(pm, x, y + 0.5, r * 0.5, with_alpha(RUST_DARK, 0.55), ts);
    }
    for &(x, y) in rivets {
        stroke(
            pm,
            &line(x + 0.4, y + 1.0, x + 0.4, y + 4.0),
            with_alpha(RUST, 0.8),
            1.1,
            ts,
        );
        dot(pm, x, y, 1.6, STEEL_SHADOW, ts);
    }
}
/// Across: depth, 60 is the middle. The same for both sides.
fn paint_head_side(pm: &mut Pixmap, ts: Transform) {
    fill(
        pm,
        &rrect(0.0, 10.0, 120.0, 100.0, 1.0),
        vgrad(28.0, 88.0, PAINT, PAINT_SHADE),
        ts,
    );
    stroke(
        pm,
        &line(48.0, 10.0, 48.0, 100.0),
        with_alpha(RUST_DARK, 0.5),
        1.0,
        ts,
    );
    slots(pm, 53.0, 72.0, 16.0, 3, ts);
    stroke(
        pm,
        &line(66.0, 36.0, 74.0, 40.0),
        with_alpha(BARE, 0.9),
        0.9,
        ts,
    );
    weather(
        pm,
        &[(42.0, 82.0, 3.2), (76.0, 84.0, 3.0), (72.0, 46.0, 2.0)],
        &[(43.0, 36.0), (43.0, 78.0), (77.0, 34.0)],
        ts,
    );
}
fn paint_head_back(pm: &mut Pixmap, ts: Transform) {
    fill(
        pm,
        &rrect(0.0, 10.0, 120.0, 100.0, 1.0),
        vgrad(28.0, 88.0, PAINT, PAINT_SHADE),
        ts,
    );
    slots(pm, 44.0, 46.0, 32.0, 4, ts);
    let plate = rrect(48.0, 66.0, 24.0, 9.0, 1.8);
    fill(pm, &plate, vgrad(66.0, 75.0, STEEL_LIGHT, STEEL_DARK), ts);
    stroke(pm, &plate, OUTLINE, 1.2, ts);
    for x in [54.0, 60.0, 66.0] {
        dot(pm, x, 70.5, 1.7, STEEL_SHADOW, ts);
    }
    weather(
        pm,
        &[(28.0, 82.0, 3.4), (90.0, 80.0, 3.0), (78.0, 85.0, 2.2)],
        &[(28.0, 36.0), (92.0, 36.0), (28.0, 78.0), (92.0, 78.0)],
        ts,
    );
}
fn paint_torso_side(pm: &mut Pixmap, ts: Transform) {
    fill(
        pm,
        &rrect(0.0, 80.0, 120.0, 40.0, 1.0),
        vgrad(88.0, 112.0, PAINT, PAINT_SHADE),
        ts,
    );
    weather(
        pm,
        &[(48.0, 101.0, 2.6), (72.0, 99.0, 2.4)],
        &[(46.0, 93.0), (74.0, 93.0)],
        ts,
    );
    slots(pm, 66.0, 94.5, 8.0, 2, ts);
}
/// The round speaker grille: four slots and a dent across it.
fn paint_grille(pm: &mut Pixmap, ts: Transform) {
    let (cx, cy, r) = GRILLE;
    dot(pm, cx, cy, r, STEEL_SHADOW, ts);
    for i in 0..4 {
        let dy = -3.6 + i as f32 * 2.4;
        let half = (r * r - (dy * dy + 1.0)).max(0.0).sqrt() - 0.8;
        stroke(
            pm,
            &line(cx - half, cy + dy, cx + half, cy + dy),
            with_alpha(OUTLINE, 0.85),
            1.0,
            ts,
        );
    }
    if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
        stroke(pm, &p, OUTLINE, 1.4, ts);
    }
    // The dent: a bright edge and a dark one, slanting across the slots.
    stroke(
        pm,
        &line(cx - 5.2, cy + 2.6, cx + 5.0, cy - 2.4),
        with_alpha(BARE, 0.9),
        0.9,
        ts,
    );
    stroke(
        pm,
        &line(cx - 5.0, cy + 3.5, cx + 5.2, cy - 1.5),
        with_alpha(OUTLINE, 0.9),
        0.9,
        ts,
    );
}

/// Pressed scrap: creased, with a dent on every side.
fn paint_scrap(pm: &mut Pixmap, ts: Transform) {
    let all = rrect(-2.0, -2.0, CUBE + 4.0, CUBE + 4.0, 1.0);
    let (light, deep) = (rgb(0xe0, 0xa8, 0x2e), rgb(0x7a, 0x53, 0x10));
    fill(pm, &all, vgrad(0.0, CUBE, light, rgb(0xb8, 0x80, 0x1a)), ts);
    for (x0, y0, x1, y1) in [
        (3.0, 6.0, 12.0, 8.5),
        (8.0, 12.5, 17.5, 11.0),
        (4.0, 16.0, 10.0, 17.5),
    ] {
        stroke(pm, &line(x0, y0, x1, y1), deep, 1.3, ts);
    }
    dot(pm, 16.0, 5.0, 1.4, BARE, ts);
}

/// A main task's: clean, with a panel let into every side.
fn paint_main(pm: &mut Pixmap, ts: Transform) {
    let all = rrect(-2.0, -2.0, CUBE + 4.0, CUBE + 4.0, 1.0);
    fill(
        pm,
        &all,
        vgrad(0.0, CUBE, rgb(0x3f, 0xcf, 0xb4), rgb(0x27, 0x9c, 0x87)),
        ts,
    );
    let panel = rrect(4.5, 4.5, CUBE - 9.0, CUBE - 9.0, 2.0);
    fill(pm, &panel, solid(GLOW), ts);
    stroke(pm, &panel, rgb(0x1f, 0x85, 0x73), 1.4, ts);
}
