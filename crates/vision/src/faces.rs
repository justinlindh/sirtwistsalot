//! Measures how square the cube's faces stand.
//!
//! There is a dark line between any two pieces: a black border on a cube with stickers, and at least a thin
//! gap on a cube of colored plastic. When a face turns, the lines on all its pieces move along. So this looks
//! for the angles at which the most of those lines are where they should be. All six are found together,
//! since a corner piece belongs to three faces.

use twist_cube::Face;

use crate::design::CUBE_HALF;
use crate::map::{Axes, FAR_OFF, Pose, Projection, behind_corners, moved, seen_from_top, turns_with};
use crate::sample::{cameras, sum};
use crate::window::Covers;
use crate::{Calibration, ReadingFrames, Shots};

/// Angles to try, and how finely.
const REACH_DEG: f32 = 11.0;
const COARSE_DEG: f32 = 0.5;
const FINE_DEG: f32 = 0.25;
/// After this much a face is square again.
const QUARTER_DEG: f32 = 90.0;
const NEAR_DEG: f32 = 3.0;
/// The first round is coarse. Each later one starts from what the last one found for the other faces.
const ROUNDS: usize = 6;
/// Angles this close to the clearest one count too, as a share of the whole difference.
const NEARLY: f32 = 0.3;

const PITCH: f32 = 2.0 * CUBE_HALF / 3.0;
/// Distances from the middle of a piece, in millimeters: well on it, near its edge, and at the edge.
const ON: f32 = 7.0;
const NEAR_EDGE: [f32; 3] = [PITCH / 2.0 - 0.6, PITCH / 2.0 - 0.25, PITCH / 2.0];
/// How much each of those counts. A gap between two plastic pieces is thin, and a black border wide.
const WEIGHTS: [f32; 3] = [0.1, 0.2, 0.4];
/// Places along each side of a piece.
const ALONG: [f32; 6] = [-6.5, -4.0, -1.3, 1.3, 4.0, 6.5];
/// A line that is this much darker than the sticker, as a ratio's logarithm, couldn't be clearer.
const CLEAR: f32 = 1.2;
/// Light that is lost in the noise.
const DARK: f32 = 0.004;

/// A face takes part only if its lines are this much clearer at some angle than at others.
const LEAST_CONTRAST: f32 = 0.05;
/// In the end they must be this clear, and this much clearer than a few degrees away.
const LEAST_CLEAR: f32 = 0.33;
const STANDS_OUT: f32 = 0.08;
/// A face needs this many lines in view.
const LEAST_LINES: usize = 20;

/// One place on a line between two pieces.
struct Line<'a> {
    shots: &'a Shots,
    camera: &'a Projection,
    /// The two pieces, by their stickers on this side.
    pieces: [usize; 2],
    /// For each piece, where these places are while every face is square: on it, and near its edge.
    on: [[f32; 3]; 2],
    edge: [[[f32; 3]; 3]; 2],
}

/// Where a piece's turning takes each axis.
type Turned = [[f32; 3]; 3];

fn at(turned: &Turned, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| turned[0][i] * p[0] + turned[1][i] * p[1] + turned[2][i] * p[2])
}

impl Line<'_> {
    fn in_view(&self, pose: &Pose) -> bool {
        (0..2).all(|n| {
            let place = moved(self.pieces[n], self.on[n], pose);
            !behind_corners(place, self.camera.position, pose)
        })
    }

    /// From 0, for no line at all, to 1.
    fn clearness(&self, turned: [&Turned; 2], ratio: f32) -> f32 {
        let light = |place: [f32; 3]| {
            self.shots.light(self.camera.at(place), ratio).map_or(f32::INFINITY, |c| (sum(c) + DARK).ln())
        };
        // Darker than both pieces, since the border between a light and a dark one is no line.
        let on = light(at(turned[0], self.on[0])).min(light(at(turned[1], self.on[1])));
        if on == f32::INFINITY {
            return 0.0;
        }
        let clear = |place: [f32; 3]| ((on - light(place)) / CLEAR).clamp(0.0, 1.0);
        let [a, b] = [0, 1].map(|n| self.edge[n].map(|p| at(turned[n], p)));
        // Each side has its own places near the edge, and they share the one in the middle.
        let middle = std::array::from_fn(|i| (a[2][i] + b[2][i]) / 2.0);
        WEIGHTS[0] * (clear(a[0]) + clear(b[0]))
            + WEIGHTS[1] * (clear(a[1]) + clear(b[1]))
            + WEIGHTS[2] * clear(middle)
    }
}

/// The mean clearness of some lines.
fn clearness(lines: &[&Line], pose: &Pose, ratio: f32) -> f32 {
    let mut known: [Option<Turned>; 54] = [None; 54];
    let mut turned = |sticker: usize| {
        *known[sticker].get_or_insert_with(|| {
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| moved(sticker, a, pose))
        })
    };
    let total: f32 = lines
        .iter()
        .map(|line| {
            let [a, b] = line.pieces.map(&mut turned);
            line.clearness([&a, &b], ratio)
        })
        .sum();
    total / lines.len().max(1) as f32
}

/// How far each face stands from square, in the order U R F D L B. `None` where that isn't sure.
pub fn pose(frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6] {
    let mut best: [Option<f32>; 6] = [None; 6];
    let known = |pose: &[Option<f32>; 6]| pose.iter().flatten().count();
    try_poses(frames, calibration, |found| {
        // The first of the best counts, so the simplest.
        if known(&found.sure) > known(&best) {
            best = found.sure;
        }
        known(&best) == 6
    });
    best
}

/// One way to explain the lines.
pub struct Found {
    /// The angles that are beyond doubt.
    pub sure: [Option<f32>; 6],
    /// The best ones for all six. Most are right even where that isn't sure, and a wrong one shows in the colors
    /// that it finds.
    pub guess: Pose,
}

/// Explains the lines in the simplest way first: all faces are only loose, or one was left between two positions, or
/// two that turned at once. Goes on until `enough` says so.
pub fn try_poses(frames: &ReadingFrames, calibration: &Calibration, mut enough: impl FnMut(Found) -> bool) {
    let cameras = cameras(frames, calibration);
    let lines = lines(frames, calibration, &cameras);
    let search = Search::new(&lines, calibration);
    let from = |start: Pose| {
        let found = search.settle(&start);
        let guess = std::array::from_fn(|f| found[f].unwrap_or(start[f]));
        Found { sure: search.sure(&start, &found), guess }
    };
    if enough(from([0.0; 6])) {
        return;
    }
    // Then the neighbors of such a face can't be made out either.
    let Some(one) = search.far_off() else { return };
    if !enough(from(one)) {
        enough(from(search.opposite_too(one)));
    }
}

/// The best guess for a cube whose faces are only loose. That is enough to find its stickers, since a wrong
/// guess shows in their colors.
pub fn loose_pose(frames: &ReadingFrames, calibration: &Calibration) -> Pose {
    let cameras = cameras(frames, calibration);
    let lines = lines(frames, calibration, &cameras);
    let pose = Search::new(&lines, calibration).settle(&[0.0; 6]);
    pose.map(|p| p.filter(|p| p.abs() <= FAR_OFF).unwrap_or(0.0))
}

struct Search<'a> {
    /// The lines that turn with each face.
    layers: [Vec<&'a Line<'a>>; 6],
    every: Vec<&'a Line<'a>>,
    ratio: f32,
}

impl<'a> Search<'a> {
    fn new(lines: &'a [Line<'a>], calibration: &Calibration) -> Self {
        Search {
            layers: Face::ALL.map(|face| {
                let turns = |l: &&Line| l.pieces.iter().any(|p| turns_with(*p, face));
                lines.iter().filter(turns).collect()
            }),
            every: lines.iter().collect(),
            ratio: calibration.exposure_ratio,
        }
    }

    /// Finds the best angles close to the ones it starts from. `None` where no angle is better than others.
    fn settle(&self, start: &Pose) -> [Option<f32>; 6] {
        let mut pose = *start;
        let mut clear = [false; 6];
        let far = |f: usize| start[f] != 0.0;
        for round in 0..ROUNDS {
            let (reach, step) = match round {
                0 => (REACH_DEG, COARSE_DEG),
                1 => (NEAR_DEG, COARSE_DEG),
                _ => (NEAR_DEG / 2.0, FINE_DEG),
            };
            for face in 0..6 {
                if self.layers[face].len() < LEAST_LINES {
                    continue;
                }
                let best = scan(&self.layers[face], &pose, |f| f == face, reach, step, self.ratio);
                if round == 0 {
                    clear[face] = best.most - best.least > LEAST_CONTRAST;
                }
                if clear[face] {
                    pose[face] += best.turn;
                }
            }
            // When all faces turn alike, each corner piece only twists on the spot. That changes the lines
            // so little that single faces hardly notice it, so look for it by itself.
            let alike = |f: usize| clear[f] && !far(f);
            if round > 0 && (0..6).filter(|f| alike(*f)).count() > 1 {
                let turn = scan(&self.every, &pose, alike, reach, step, self.ratio).turn;
                (0..6).filter(|f| alike(*f)).for_each(|f| pose[f] += turn);
            }
        }
        std::array::from_fn(|f| clear[f].then_some(pose[f]))
    }

    /// Keeps only the angles that are beyond doubt.
    fn sure(&self, start: &Pose, found: &[Option<f32>; 6]) -> [Option<f32>; 6] {
        let pose = std::array::from_fn(|f| found[f].unwrap_or(start[f]));
        std::array::from_fn(|f| {
            found[f].filter(|p| (p - start[f]).abs() < REACH_DEG - COARSE_DEG && self.stands_out(f, &pose))
        })
    }

    /// Whether the lines are clearly there at this angle, and clearly not at others.
    fn stands_out(&self, face: usize, pose: &Pose) -> bool {
        // The corners of a layer in the middle of a turn hide some of them.
        let seen: Vec<&Line> = self.layers[face].iter().filter(|l| l.in_view(pose)).copied().collect();
        if seen.len() < LEAST_LINES {
            return false;
        }
        let clear = |away: f32| {
            let mut pose = *pose;
            pose[face] += away;
            clearness(&seen, &pose, self.ratio)
        };
        let here = clear(0.0);
        let elsewhere = [2.5, 3.5, 4.5, 5.5].map(|away| clear(away).max(clear(-away)));
        here > LEAST_CLEAR && elsewhere.iter().all(|e| here > e + STANDS_OUT)
    }

    /// The one face and angle that would make the most lines clear.
    fn far_off(&self) -> Option<Pose> {
        let count = (QUARTER_DEG / 2.0 / COARSE_DEG) as i32;
        let tries = (0..6).flat_map(|f| (-count..=count).map(move |n| (f, n as f32 * COARSE_DEG)));
        let poses = tries.filter(|(_, turn)| turn.abs() >= FAR_OFF).map(|(f, turn)| {
            let mut pose = [0.0; 6];
            pose[f] = turn;
            pose
        });
        poses
            .map(|pose| (clearness(&self.every, &pose, self.ratio), pose))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, pose)| pose)
    }

    /// Adds the best angle of the face across from the one that is far off. No piece belongs to both, so each has
    /// lines of its own.
    fn opposite_too(&self, mut pose: Pose) -> Pose {
        let Some(far) = pose.iter().position(|p| p.abs() >= FAR_OFF) else { return pose };
        let across = Face::ALL[far].opposite().index();
        let count = (QUARTER_DEG / 2.0 / COARSE_DEG) as i32;
        let tries = (-count..=count).map(|n| n as f32 * COARSE_DEG).filter(|turn| turn.abs() >= FAR_OFF);
        let clear = |turn: f32| {
            let mut pose = pose;
            pose[across] = turn;
            clearness(&self.layers[across], &pose, self.ratio)
        };
        let best = tries.map(|turn| (clear(turn), turn)).max_by(|a, b| a.0.total_cmp(&b.0));
        pose[across] = best.map_or(0.0, |(_, turn)| turn);
        pose
    }
}

struct Best {
    /// How far to turn from where the scan began.
    turn: f32,
    most: f32,
    least: f32,
}

/// Turns some faces through a range of angles and looks for the clearest lines.
fn scan(
    lines: &[&Line],
    from: &Pose,
    turns: impl Fn(usize) -> bool,
    reach: f32,
    step: f32,
    ratio: f32,
) -> Best {
    let count = (reach / step).round() as i32;
    let tried: Vec<(f32, f32)> = (-count..=count)
        .map(|n| {
            let turn = n as f32 * step;
            let pose = std::array::from_fn(|f| from[f] + if turns(f) { turn } else { 0.0 });
            (turn, clearness(lines, &pose, ratio))
        })
        .collect();
    let most = tried.iter().map(|t| t.1).fold(0.0, f32::max);
    let least = tried.iter().map(|t| t.1).fold(f32::INFINITY, f32::min);
    // The lines have some width, so take the middle of the angles that fit about as well.
    let limit = most - NEARLY * (most - least);
    let weights = || tried.iter().map(|(turn, clear)| (turn, (clear - limit).max(0.0)));
    let total: f32 = weights().map(|(_, w)| w).sum();
    let turn = if total > 0.0 { weights().map(|(t, w)| t * w).sum::<f32>() / total } else { 0.0 };
    Best { turn, most, least }
}

/// All the lines that the cameras can see.
fn lines<'a>(
    frames: &'a ReadingFrames,
    calibration: &Calibration,
    cameras: &'a [Projection; 2],
) -> Vec<Line<'a>> {
    let mut lines = Vec::with_capacity(400);
    for face in Face::ALL {
        let top = seen_from_top(face);
        let camera = &cameras[usize::from(top)];
        let shots = if top { &frames.top } else { &frames.lower };
        let axes = Axes::of(face);
        let covers = Covers::new(face, camera, calibration.tips, 0.0);
        let first = face.index() * 9;
        // Between each piece and the next one across, and the next one down.
        let across = (0..9).filter(|i| i % 3 < 2).map(|i| (i, i + 1, [1.0, 0.0]));
        let down = (0..6).map(|i| (i, i + 3, [0.0, 1.0]));
        for (a, b, way) in across.chain(down) {
            for along in ALONG {
                let place = |piece: usize, far: f32| {
                    let [u, v] = [piece % 3, piece / 3].map(|n| (n as f32 - 1.0) * PITCH);
                    axes.place(u + way[0] * far + way[1] * along, v + way[1] * far + way[0] * along, 0.0)
                };
                let line = Line {
                    shots,
                    camera,
                    pieces: [first + a, first + b],
                    on: [place(a, ON), place(b, -ON)],
                    edge: [NEAR_EDGE.map(|far| place(a, far)), NEAR_EDGE.map(|far| place(b, -far))],
                };
                if line.on.iter().chain(line.edge.iter().flatten()).all(|p| covers.leave(*p)) {
                    lines.push(line);
                }
            }
        }
    }
    lines
}
