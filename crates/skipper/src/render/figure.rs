//! Skipper's shape: a boxy head with a pack on its back, round ears, a small torso and two
//! tracks, and the paint on them. Drawn with [`super::solid`] in his 120x120 box.

use tiny_skia::{Color, PathBuilder, Pixmap, Transform};

use super::age::{aged, near};
use super::animation::{Facing, Pose};
use super::arm;
use super::face::draw_face;
use super::gear;
use super::paint::*;
use super::power::CENTRE;
use super::robot::{Antenna, INSET};
use super::solid::{
    self, CLEATS, Canvas, Mat, Mesh, P2, Paint, Place, Slab, V3, curve, merged, norm, project,
    round_box, sub, turned,
};

/// The middle of him, and the floor under him.
pub const MIDDLE: f32 = 60.0;
pub const FLOOR: f32 = 114.0;
/// Where the head nods and tilts from.
const NECK: f32 = 86.0;
/// We look at him from a little below, degrees.
const PITCH: f32 = 7.0;
/// How far the head sinks at full crouch, and how tall the torso is left.
const CROUCH_DROP: f32 = 10.0;
const CROUCH_TORSO: f32 = 0.85;
/// Old paint hardly gleams.
const GLOSS: f32 = 0.22;
/// He has been in service for years, but is looked after.
const AGE: f32 = 0.45;
/// The dark parts: ears, brow, wheels, and round his screen. Light above, dark below.
const IRON: [Color; 2] = [rgb(0x4c, 0x4e, 0x50), rgb(0x2e, 0x30, 0x32)];
/// His stripes.
const CREAM: Color = rgb(0xe9, 0xdf, 0xc4);
/// Bare steel: light above, dark below.
const PLATE: [Color; 2] = [rgb(0xa3, 0xa0, 0x98), rgb(0x6c, 0x68, 0x62)];
/// The cable's sleeve.
const RED: Color = rgb(0xb0, 0x38, 0x28);
/// The dark in a gap, and round what is let into him.
const GAP: Color = rgb(0x20, 0x18, 0x14);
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
/// The antenna: where the stalk starts, where the lamp sits, and the bend between, degrees.
const STALK: P2 = (60.0, 25.0);
const BULB: P2 = (64.5, 10.5);
const KINK: f32 = 12.0;
/// How big the lamp's glass is.
const LAMP: f32 = 4.9;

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
        let round = b.spin * 360.0;
        let (body_yaw, head_yaw) = (t.body + round, t.head + round + b.head_turn * way);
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
        let yaw = |[x, y, z]: V3, deg: f32| {
            let (z, x) = turned((z, x - MIDDLE), deg);
            [x + MIDDLE, y, z]
        };
        // Over backward, whichever way he is turned.
        let over_back = move |p: V3| {
            let [x, y, z] = yaw(p, -body_yaw);
            let (y, z) = turned((y - CENTRE.1, z), b.flip * 360.0);
            yaw([x, y + CENTRE.1, z], body_yaw)
        };
        let whole = move |p: V3| {
            let [x, y, z] = if b.flip == 0.0 { p } else { over_back(p) };
            let (x, y) = turned((x - end.0, y - end.1), -90.0 * lie);
            let (x, y) = (x + end.0 + across, y + end.1 - up);
            let (x, y) = turned((x - MIDDLE, y - FLOOR), lean);
            let (y, z) = turned((y - lift, z), PITCH);
            let (x, y) = (x + MIDDLE - CENTRE.0, y + FLOOR - CENTRE.1);
            let (x, y) = turned((x, y), t.tilt);
            let jolt = b.jolt.clamp(-6.0, 6.0);
            [x + CENTRE.0 + jolt, y + CENTRE.1, z]
        };
        let tall = (1.0 - (1.0 - CROUCH_TORSO) * crouch) * (1.0 - t.squash);
        let wide = 1.0 + t.squash * 0.5;
        Stance {
            head: Place::of(|[x, y, z]| {
                let (y, z) = turned((y - NECK, z), t.nod + b.nod);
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
        let spare = 0.75;
        let skull = corners([18.0, 28.0, -21.0], [102.0, 88.0, 25.0]);
        let pack = corners([36.0, 37.0, -34.0], [84.0, 79.0, -21.0]);
        let ears = corners([9.5, 47.0, -10.0], [110.5, 67.0, 10.0]);
        let torso = corners([24.5, 86.0, -19.0], [95.5, 112.0, 19.0]);
        let tracks = corners([21.0, 100.0, -24.0], [99.0, 114.0, 24.0]);
        let antenna = Antenna::now(pose);
        let mut all = vec![
            round(&self.head, &[skull, pack, ears].concat(), spare),
            round(&self.torso, &torso, spare),
            round(&self.tracks, &tracks, spare),
            round(&self.head, &stalk(&antenna, pose.turn.sway), 7.0),
        ];
        if pose.carry.is_some() {
            let side = CUBE / 2.0;
            let [x, y, z] = HELD;
            let cube = corners(
                [x - side, y - side, z - side],
                [x + side, y + side, z + side],
            );
            all.push(round(&self.torso, &cube, spare));
        }
        if let Some(held) = gear::chest_corners(pose) {
            all.push(round(&self.torso, &held, spare));
        }
        if pose.body.cable > 0.0 {
            all.push(round(&self.torso, &cable(pose.body.cable), 3.0));
        }
        for a in pose.arms.iter().flatten().filter(|a| a.out > 0.02) {
            all.push(round(&self.torso, &arm::reaching(a), 8.0));
        }
        all
    }
}

/// The cube he carries: how big, and where its middle is.
pub(super) const CUBE: f32 = 21.0;
pub(super) const HELD: V3 = [60.0, 99.0, 34.0];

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

/// The cable that works loose at his back, from its socket to its plug, in the torso.
/// `out`: how much of it hangs out.
fn cable(out: f32) -> [V3; 7] {
    const WAY: [V3; 7] = [
        [60.0, 97.0, -18.0],
        [60.0, 101.0, -29.0],
        [60.5, 105.0, -39.0],
        [61.5, 106.0, -49.0],
        [63.0, 102.5, -57.0],
        [64.5, 95.0, -61.0],
        [65.0, 87.0, -60.0],
    ];
    WAY.map(|p| [0, 1, 2].map(|i| WAY[0][i] + (p[i] - WAY[0][i]) * out))
}

fn colour(c: Color) -> [f32; 3] {
    [c.red(), c.green(), c.blue()].map(|v| v * 255.0)
}

pub(super) fn flat(c: Color) -> Mat {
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
pub(super) const CUBE_AREA: [f32; 4] = [0.0, 0.0, CUBE, CUBE];
const FACE_AREA: [f32; 4] = [25.0, 39.0, 95.0, 81.0];

pub(super) fn painted(area: [f32; 4], fine: f32, draw: impl Fn(&mut Pixmap, Transform)) -> Pixmap {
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
    /// The last: whether it's shaded already.
    head: Option<(Place, [V3; 3], bool)>,
}

pub struct Figure {
    scale: f32,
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
    pub fn new(scale: f32) -> Figure {
        // Finer than this can't be seen, and takes room.
        let fine = (scale * 2.0).clamp(2.0, 8.0);
        type Draw = fn(&mut Pixmap, Transform);
        // In the order of the numbers above. The face comes last, and changes.
        let sides: [([f32; 4], Draw); 8] = [
            (HEAD_AREA, paint_head),
            (HEAD_AREA, paint_head_side),
            (HEAD_AREA, paint_head_back),
            (TORSO_AREA, paint_torso),
            (TORSO_AREA, paint_torso_side),
            (CUBE_AREA, |pm, ts| paint_scrap(pm, 71, ts)),
            (CUBE_AREA, paint_main),
            (FACE_AREA, |_, _| ()),
        ];
        // The weathering takes a while; all of them together take as long as the slowest.
        let paints = std::thread::scope(|s| {
            let side = |(area, draw): ([f32; 4], Draw)| {
                s.spawn(move || {
                    let pm = painted(area, fine, draw);
                    Paint::new(&pm, (area[0], area[1]), fine)
                })
            };
            let all = sides.map(side);
            let done = all.into_iter().map(|side| side.join());
            done.map(|p| p.expect("painting never fails")).collect()
        });
        let (head, glass) = head();
        Figure {
            scale,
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

    /// Draws him over `pm`. The bob, the shadow and the flat extras are not his to draw.
    pub fn draw(&mut self, pm: &mut Pixmap, pose: &Pose, stance: &Stance) {
        let (scale, fine) = (self.scale, self.fine);
        let antenna = Antenna::now(pose);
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
                glare(pm, ts);
            });
            self.paints[FACE] = Paint::new(&face, (FACE_AREA[0], FACE_AREA[1]), fine);
            self.face = Some(shown);
        }

        let stage = self.stage.get_or_insert_with(|| Stage {
            layers: [(); 3].map(|()| {
                let mut c = Canvas::new(pm.width(), pm.height());
                c.gloss = GLOSS;
                c
            }),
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
        // With nothing in front of him, his face can change without shading him again.
        let clear = pose.carry.is_none()
            && pose.body.cable == 0.0
            && pose.gear.iter().all(Option::is_none)
            && pose.arms.iter().flatten().all(|a| a.out <= 0.02);
        let head_is = (stance.head, [foot, bend, tip], clear);
        if stage.head != Some(head_is) {
            head.copy(body);
            for m in &self.head {
                put(head, m, m.mat, &stance.head, 0.0);
            }
            let at = |p| stance.head.at(p);
            let wire = flat(IRON[0]);
            let mut rod = |a: V3, b: V3, r: f32, mat: Mat| {
                put(head, &self.tube, mat, &Place::between(at(a), at(b), r), 0.0);
            };
            rod(foot, bend, 0.9, wire);
            rod(bend, tip, 0.9, wire);
            // A spring at the foot.
            let along = |from: V3, to: V3, far: f32| {
                let d = norm(sub(to, from));
                [0, 1, 2].map(|i| from[i] + d[i] * far)
            };
            for up in [2.4, 3.6, 4.8, 6.0] {
                let coil = |up| along(foot, bend, up);
                rod(coil(up), coil(up + 0.7), 2.0, flat(PLATE[0]));
            }
            // Below the glass and above it.
            for (far, r) in [(3.2, 3.7), (-2.7, 3.5)] {
                let end = Place::ball(at(along(tip, bend, far)), r);
                put(head, &self.ball, wire, &end, 0.0);
            }
            if clear {
                head.shade(scale);
            }
            stage.head = Some(head_is);
        }

        top.copy(head);
        if let Some(main) = pose.carry {
            let side = if main { MAIN } else { SCRAP };
            for m in &self.cube {
                put(top, m, Mat::Painted(side), &stance.torso, 0.0);
            }
        }
        if pose.body.cable > 0.0 {
            let way = cable(pose.body.cable).map(|p| stance.torso.at(p));
            let last = way.len() - 2;
            for (i, p) in way.windows(2).enumerate() {
                let (r, c) = if i == last {
                    (2.6, IRON[0])
                } else {
                    (1.5, RED)
                };
                put(
                    top,
                    &self.tube,
                    flat(c),
                    &Place::between(p[0], p[1], r),
                    0.0,
                );
                put(top, &self.ball, flat(c), &Place::ball(p[1], r), 0.0);
            }
        }
        gear::draw_held(top, pose, stance, scale, INSET);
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
            limb(port, elbow, 1.9, PLATE[1]);
            limb(elbow, hand, 1.7, PLATE[1]);
            for tip in arm::fingers(a) {
                limb(hand, tip, 1.0, PLATE[0]);
            }
            for (p, r, c) in [(elbow, 2.7, IRON[0]), (hand, 2.3, PLATE[0])] {
                put(top, &self.ball, flat(c), &Place::ball(at(p), r), 0.0);
            }
        }
        if !clear {
            top.shade(scale);
        }
        // After the shading: these are lights, and his face has to be read from across the room.
        put(top, &self.glass, self.glass.mat, &stance.head, 0.0);
        let lamp = Mat::Lamp(colour(antenna.glass), antenna.lit);
        put(
            top,
            &self.ball,
            lamp,
            &Place::ball(stance.head.at(tip), LAMP),
            0.0,
        );
        top.onto(pm);
    }
}

/// A round plate `r` wide and `h` thick, its middle at the origin, facing forward.
pub(super) fn plate(r: f32, h: f32, bevel: f32, mat: Mat) -> Vec<Mesh> {
    let k = match r {
        5.0.. => 5,
        2.0.. => 3,
        _ => 2,
    };
    let o = round_box(-r, -r, 2.0 * r, 2.0 * r, r, k);
    Slab::new(&o, (0.0, 0.0), (h / 2.0, -h / 2.0), bevel, mat).build()
}

/// What faced forward now faces right, or up.
pub(super) fn sideways(m: Vec<Mesh>, at: V3) -> Vec<Mesh> {
    solid::moved(m, |[x, y, z]| [z, y, -x], at)
}

pub(super) fn upward(m: Vec<Mesh>, at: V3) -> Vec<Mesh> {
    solid::moved(m, |[x, y, z]| [x, -z, y], at)
}

/// Sides are painted by depth and height, not round the outline.
fn by_depth(sides: &mut Mesh) {
    for v in &mut sides.verts {
        v.uv = (MIDDLE - v.p[2], v.p[1]);
    }
}

/// A dark ring round where something is set into him.
fn seat(r: f32, h: f32, at: V3) -> Vec<Mesh> {
    sideways(plate(r, h, 0.3, flat(GAP)), at)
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

    let (dark, steel, cap) = (flat(IRON[0]), flat(PLATE[0]), flat(PAINT));
    for (ear, inner) in [(15.0, 18.6), (105.0, 101.4)] {
        box_.extend(seat(11.3, 7.0, [inner, 57.0, 0.0]));
        box_.extend(sideways(plate(10.0, 8.0, 2.4, dark), [ear, 57.0, 0.0]));
        box_.extend(sideways(plate(6.2, 9.2, 0.8, steel), [ear, 57.0, 0.0]));
        box_.extend(sideways(plate(4.8, 10.4, 1.2, cap), [ear, 57.0, 0.0]));
    }
    // The foot of the antenna.
    box_.extend(upward(plate(6.5, 6.0, 1.6, dark), [60.0, 27.0, 0.0]));
    // A brow over the screen, like the peak of a cap.
    let peak = round_box(28.0, 35.6, 64.0, 3.8, 1.9, 3);
    box_.extend(Slab::new(&peak, (60.0, 37.5), (28.4, 20.0), 1.4, dark).build());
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
    let steel = flat(IRON[0]);
    // The neck, and a port for each arm.
    all.extend(upward(plate(11.0, 9.0, 1.5, steel), [60.0, 87.0, 0.0]));
    for (port, inner) in [(28.0, 30.2), (92.0, 89.8)] {
        all.extend(seat(4.9, 5.0, [inner, 95.5, 2.0]));
        all.extend(sideways(plate(3.8, 6.5, 1.2, steel), [port, 95.5, 2.0]));
    }
    merged(all)
}

/// The track `x` from the middle, with its three wheels.
fn track(x: f32) -> Vec<Mesh> {
    let o = round_box(-24.0, -7.0, 48.0, 14.0, 7.0, 5);
    let rubber = flat(rgb(0x30, 0x31, 0x33));
    // A little dust: these tracks have been places.
    let cleats = [rgb(0x68, 0x63, 0x5a), rgb(0x32, 0x31, 0x30)].map(colour);
    let mut all = Slab {
        mats: [rubber, Mat::Track(cleats), rubber],
        ..Slab::new(&o, (0.0, 0.0), (8.0, -8.0), 1.6, rubber)
    }
    .build();
    for v in &mut all[1].verts {
        v.uv.0 *= CLEATS as f32 / TRACK_LOOP;
    }
    for z in [-16.5, 0.0, 16.5] {
        for (r, wide, c) in [
            (4.8, 17.6, PLATE[1]),
            (3.4, 18.4, IRON[1]),
            (1.6, 19.4, PLATE[0]),
        ] {
            let wheel = plate(r, wide, 0.8, flat(c));
            all.extend(solid::moved(wheel, |v| v, [z, 0.0, 0.0]));
        }
    }
    merged(sideways(all, [MIDDLE + x, 107.0, 0.0]))
}

pub(super) fn cube() -> Vec<Mesh> {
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

/// A window's reflection on old glass, and dust in the corners.
fn glare(pm: &mut Pixmap, ts: Transform) {
    let bar = |x: f32, w: f32| {
        poly(
            &[
                (x, 34.0),
                (x + w, 34.0),
                (x + w - 20.0, 86.0),
                (x - 20.0, 86.0),
            ],
            true,
        )
    };
    fill(
        pm,
        &bar(46.0, 15.0),
        vgrad(
            38.0,
            74.0,
            with_alpha(Color::WHITE, 0.10),
            with_alpha(Color::WHITE, 0.0),
        ),
        ts,
    );
    fill(
        pm,
        &bar(65.0, 4.0),
        vgrad(
            38.0,
            74.0,
            with_alpha(Color::WHITE, 0.07),
            with_alpha(Color::WHITE, 0.0),
        ),
        ts,
    );
    fill(
        pm,
        &rrect(20.0, 70.0, 80.0, 14.0, 1.0),
        vgrad(
            70.0,
            82.0,
            with_alpha(rgb(0x9a, 0x7e, 0x58), 0.0),
            with_alpha(rgb(0x9a, 0x7e, 0x58), 0.22),
        ),
        ts,
    );
}

/// A line cut into the surface: dark, with a lit lower lip.
pub(super) fn groove(pm: &mut Pixmap, path: &tiny_skia::Path, wide: f32, ts: Transform) {
    stroke(
        pm,
        path,
        with_alpha(Color::WHITE, 0.22),
        wide * 0.7,
        ts.pre_translate(wide * 0.35, wide * 0.6),
    );
    stroke(pm, path, with_alpha(GAP, 0.85), wide, ts);
}

fn paint_head(pm: &mut Pixmap, ts: Transform) {
    let head = rrect(0.0, 10.0, 120.0, 100.0, 1.0);
    fill(pm, &head, vgrad(28.0, 88.0, PAINT, PAINT_SHADE), ts);
    aged(pm, ts, 7, AGE, |x, y| {
        // Water stood in one lower corner, and got in at the dent. Elsewhere only chips.
        let corner = near((x - 21.0).hypot(y - 85.0) - 4.0, 4.5) * 1.15;
        let dent = near((x - 23.0).hypot(y - 35.0) - 2.0, 3.0) * 1.1;
        let chips = near(88.0 - y, 1.6) * 0.6 + near((x - 18.0).min(102.0 - x), 1.6) * 0.5;
        (corner + dent + chips).min(1.15)
    });
    // One scratch through the paint to the steel.
    let scratch = line(74.0, 32.6, 82.0, 30.6);
    stroke(pm, &scratch, with_alpha(RUST_DARK, 0.5), 1.1, ts);
    stroke(pm, &scratch, BARE, 0.6, ts);
    // The dark frame his screen sits in.
    let frame = rrect(22.6, 36.6, 74.8, 46.8, 12.0);
    fill(pm, &frame, vgrad(36.0, 84.0, IRON[0], IRON[1]), ts);
    groove(pm, &frame, 0.6, ts);
    weep(pm, 96.5, 84.6, 1.5, ts);
    bolt(pm, 31.0, 32.0, ts);
    bolt(pm, 89.0, 32.0, ts);
}

/// A clean one.
fn bolt(pm: &mut Pixmap, x: f32, y: f32, ts: Transform) {
    dot(pm, x + 0.2, y + 0.4, 1.6, with_alpha(GAP, 0.5), ts);
    dot(pm, x, y, 1.3, PLATE[1], ts);
    dot(pm, x - 0.3, y - 0.4, 0.6, with_alpha(CREAM, 0.7), ts);
}

/// A rivet and the rust that runs from it.
fn weep(pm: &mut Pixmap, x: f32, y: f32, long: f32, ts: Transform) {
    for (wide, a) in [(2.4, 0.45), (1.2, 0.9)] {
        stroke(
            pm,
            &line(x, y + 0.6, x + 0.3, y + long * (1.3 - a * 0.4)),
            with_alpha(RUST, a),
            wide,
            ts,
        );
    }
    dot(
        pm,
        x + 0.3,
        y + 0.5,
        1.9,
        with_alpha(rgb(0x18, 0x0e, 0x08), 0.55),
        ts,
    );
    dot(pm, x, y, 1.5, rgb(0x6b, 0x5a, 0x4c), ts);
    dot(
        pm,
        x - 0.4,
        y - 0.45,
        0.7,
        with_alpha(rgb(0xd8, 0xc8, 0xb4), 0.8),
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
    aged(pm, ts, 19, AGE, |x, y| {
        let corner = near((x - 88.0).hypot(y - 108.0) - 3.0, 4.0) * 1.1;
        (corner + near(110.0 - y, 2.5) * 0.7 + near((x - 29.0).min(91.0 - x), 1.6) * 0.5).min(1.1)
    });
    // Vent slots.
    for i in 0..3 {
        let y = 94.5 + i as f32 * 3.6;
        groove(pm, &line(38.0, y, 52.0, y), 1.5, ts);
    }
    // A captain's two stripes, on a plate of their own.
    let plate = rrect(68.5, 92.6, 19.0, 11.6, 2.2);
    fill(pm, &plate, vgrad(92.6, 104.2, IRON[0], IRON[1]), ts);
    groove(pm, &plate, 0.5, ts);
    for y in [97.8, 101.6] {
        let stripe = poly(&[(71.8, y), (76.0, y - 2.7), (80.2, y)], false);
        stroke(pm, &stripe, CREAM, 1.7, ts);
    }
    paint_grille(pm, ts);
    // Status LED.
    dot(pm, 84.0, 98.4, 1.7, AMBER, ts);
    if let Some(p) = PathBuilder::from_circle(84.0, 98.4, 1.7) {
        stroke(pm, &p, with_alpha(OUTLINE, 0.7), 0.6, ts);
        dot(pm, 83.5, 97.8, 0.55, with_alpha(Color::WHITE, 0.7), ts);
    }
}

fn slots(pm: &mut Pixmap, x: f32, y: f32, w: f32, n: usize, ts: Transform) {
    for i in 0..n {
        let y = y + i as f32 * 4.4;
        groove(pm, &line(x, y, x + w, y), 1.9, ts);
    }
}

fn paint_head_side(pm: &mut Pixmap, ts: Transform) {
    fill(
        pm,
        &rrect(0.0, 10.0, 120.0, 100.0, 1.0),
        vgrad(28.0, 88.0, PAINT, PAINT_SHADE),
        ts,
    );
    aged(pm, ts, 31, AGE, |x, y| {
        let corner = near((x - 78.0).hypot(y - 86.0) - 3.0, 5.0) * 1.1;
        (corner + near(88.0 - y, 1.8) * 0.65 + near((x - 35.0).min(81.0 - x), 1.6) * 0.5).min(1.15)
    });
    groove(pm, &line(48.0, 10.0, 48.0, 100.0), 0.7, ts);
    slots(pm, 53.0, 72.0, 16.0, 3, ts);
    for (x, y) in [(43.0, 34.0), (43.0, 82.0), (77.0, 34.0)] {
        bolt(pm, x, y, ts);
    }
}
fn paint_head_back(pm: &mut Pixmap, ts: Transform) {
    fill(
        pm,
        &rrect(0.0, 10.0, 120.0, 100.0, 1.0),
        vgrad(28.0, 88.0, PAINT, PAINT_SHADE),
        ts,
    );
    aged(pm, ts, 43, AGE, |x, y| {
        let corner = near((x - 97.0).hypot(y - 85.0) - 3.0, 5.0) * 1.1;
        (corner + near(88.0 - y, 2.0) * 0.7 + near((x - 20.0).min(100.0 - x), 1.6) * 0.5).min(1.15)
    });
    slots(pm, 44.0, 46.0, 32.0, 4, ts);
    let plate = rrect(48.0, 66.0, 24.0, 9.0, 1.8);
    fill(pm, &plate, vgrad(66.0, 75.0, PLATE[0], PLATE[1]), ts);
    stroke(pm, &plate, with_alpha(GAP, 0.75), 0.8, ts);
    stroke(
        pm,
        &line(49.6, 66.9, 70.4, 66.9),
        with_alpha(Color::WHITE, 0.35),
        0.5,
        ts,
    );
    for x in [54.0, 60.0, 66.0] {
        dot(pm, x, 70.5, 1.7, STEEL_SHADOW, ts);
    }
    for (x, y) in [(28.0, 36.0), (92.0, 36.0), (28.0, 80.0)] {
        bolt(pm, x, y, ts);
    }
    weep(pm, 92.0, 80.0, 3.0, ts);
}

fn paint_torso_side(pm: &mut Pixmap, ts: Transform) {
    fill(
        pm,
        &rrect(0.0, 80.0, 120.0, 40.0, 1.0),
        vgrad(88.0, 112.0, PAINT, PAINT_SHADE),
        ts,
    );
    aged(pm, ts, 57, AGE, |x, y| {
        (near(110.0 - y, 2.5) * 0.75 + near((x - 41.0).abs().min((79.0 - x).abs()), 1.6) * 0.5)
            .min(1.1)
    });
    for x in [46.0, 74.0] {
        bolt(pm, x, 92.6, ts);
    }
    slots(pm, 66.0, 94.5, 8.0, 2, ts);
}
/// The round speaker grille: four slots and a dent across it.
fn paint_grille(pm: &mut Pixmap, ts: Transform) {
    let (cx, cy, r) = GRILLE;
    dot(pm, cx, cy, r, rgb(0x4e, 0x4a, 0x46), ts);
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
        stroke(pm, &p, with_alpha(GAP, 0.9), 0.9, ts);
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

/// Pressed scrap: old sheet crumpled into a block, with a steel band round it. `seed` makes
/// one unlike the next.
pub(super) fn paint_scrap(pm: &mut Pixmap, seed: u32, ts: Transform) {
    let all = rrect(-2.0, -2.0, CUBE + 4.0, CUBE + 4.0, 0.1);
    fill(pm, &all, vgrad(0.0, CUBE, PAINT, PAINT_SHADE), ts);
    let half = CUBE / 2.0;
    let round = ts.pre_concat(Transform::from_rotate_at(90.0 * seed as f32, half, half));
    // Bits of something else that went in with it.
    for (bit, color) in [
        (
            [(-3.0, 14.5), (6.5, 12.0), (9.0, 24.0), (-3.0, 24.0)],
            rgb(0x86, 0x8e, 0x90),
        ),
        (
            [(11.0, -3.0), (24.0, -3.0), (24.0, 5.0), (13.5, 7.0)],
            rgb(0x9c, 0x54, 0x30),
        ),
    ] {
        fill(pm, &poly(&bit, true), solid(color), round);
    }
    aged(pm, ts, seed, 1.0, |x, y| {
        let edge = x.min(y).min(CUBE - x).min(CUBE - y);
        0.16 + near(edge, 2.4) * 0.5
    });
    // Folds: each a flank in the light and one out of it, meeting in a sharp crease.
    for (a, b, wide) in [
        ((-2.0, 6.0), (9.0, 8.5), 3.4),
        ((9.0, 8.5), (23.0, 5.0), 2.8),
        ((9.0, 8.5), (6.0, -2.0), 2.4),
        ((-2.0, 14.0), (12.0, 16.0), 3.0),
        ((12.0, 16.0), (23.0, 13.0), 3.2),
        ((12.0, 16.0), (15.0, 23.0), 2.6),
    ] {
        let flank = |far: f32| poly(&[a, b, (b.0, b.1 + far), (a.0, a.1 + far * 0.6)], true);
        let (lit, dark) = (Color::WHITE, rgb(0x1c, 0x12, 0x0a));
        fill(pm, &flank(-wide), solid(with_alpha(dark, 0.26)), round);
        fill(pm, &flank(wide), solid(with_alpha(lit, 0.13)), round);
        let crease = line(a.0, a.1, b.0, b.1);
        stroke(pm, &crease, with_alpha(dark, 0.5), 0.35, round);
    }
    let band = rrect(-2.0, 9.4, CUBE + 4.0, 2.2, 0.1);
    fill(
        pm,
        &band,
        solid(with_alpha(GAP, 0.45)),
        ts.pre_translate(0.0, 0.6),
    );
    fill(pm, &band, vgrad(9.4, 11.6, PLATE[0], PLATE[1]), ts);
}

/// A main task's: clean enamel, with a plate screwed to every side.
pub(super) fn paint_main(pm: &mut Pixmap, ts: Transform) {
    let all = rrect(-2.0, -2.0, CUBE + 4.0, CUBE + 4.0, 0.1);
    let (light, deep) = (rgb(0x3c, 0xa8, 0x96), rgb(0x24, 0x78, 0x6a));
    fill(pm, &all, vgrad(0.0, CUBE, light, deep), ts);
    let panel = rrect(3.6, 3.6, CUBE - 7.2, CUBE - 7.2, 1.6);
    let (light, deep) = (rgb(0x74, 0xd8, 0xc2), rgb(0x46, 0xac, 0x98));
    fill(pm, &panel, vgrad(3.0, CUBE - 3.0, light, deep), ts);
    super::crew::grain(pm, ts, 33);
    groove(pm, &panel, 0.45, ts);
    for (x, y) in [(6.2, 6.2), (14.8, 6.2), (6.2, 14.8), (14.8, 14.8)] {
        dot(pm, x + 0.15, y + 0.3, 1.1, with_alpha(GAP, 0.5), ts);
        dot(pm, x, y, 0.85, BARE, ts);
    }
}
