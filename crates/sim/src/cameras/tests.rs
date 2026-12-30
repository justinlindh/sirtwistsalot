use twist_api::Filament;
use twist_cube::check::Impossible;
use twist_cube::{Amount, Turn};
use twist_machine::orientation::Orientation;
use twist_vision::{
    Loading, LoadingWatch, Reading, Recognized, Unreadable, check_loading, face_errors, kinds, learn_colors,
    orientation, read, recognize, tip_errors, unmeasurable,
};

use super::scene::Material;
use super::sensor::Noise;
use super::*;

const SURE: f32 = 0.6;

/// Every kind of cube has to work with every set of tips.
#[derive(Clone, Copy, PartialEq)]
struct Kind {
    tips: Tips,
    stickerless: bool,
}

const KINDS: [Kind; 4] = [
    Kind { tips: Tips::Claw, stickerless: true },
    CORNER,
    Kind { tips: Tips::Claw, stickerless: false },
    Kind { tips: Tips::Corner, stickerless: false },
];
const CORNER: Kind = Kind { tips: Tips::Corner, stickerless: true };

impl Kind {
    const DEMO: Kind = KINDS[0];
}

impl std::fmt::Debug for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}-{}", self.tips, if self.stickerless { "stickerless" } else { "stickers" })
    }
}

/// Learned from a cube of the same make.
fn calibration(kind: Kind) -> Calibration {
    if kind.stickerless {
        return super::calibration(kind.tips);
    }
    static KNOWN: [OnceLock<Calibration>; 2] = [const { OnceLock::new() }; 2];
    let known = &KNOWN[usize::from(kind.tips == Tips::Corner)];
    known
        .get_or_init(|| {
            let world = closed(kind, Cube::solved());
            learn_colors(&shoot(&world, 0), &super::calibration(kind.tips)).expect("a solved cube")
        })
        .clone()
}

fn closed(kind: Kind, cube: Cube) -> World {
    World { lid_closed: true, lever_closed: true, ..open(kind, Some(cube)) }
}

fn open(kind: Kind, cube: Option<Cube>) -> World {
    World { cube, tips: kind.tips, stickerless: kind.stickerless, lights_on: true, ..World::default() }
}

/// Puts the cube in any way.
fn turn_about(world: &mut World, noise: &mut Noise) {
    let ways: Vec<_> = orientation::all().collect();
    (world.up, world.front) = ways[noise.next() as usize % ways.len()];
}

/// Reads the pictures, told how the cube lies.
fn read_world(world: &World, frames: &ReadingFrames, calibration: &Calibration) -> Reading {
    read(frames, calibration, world.up, world.front, SURE)
}

fn scrambled(noise: &mut Noise) -> Cube {
    let turns = (0..60).map(|_| {
        let r = noise.next();
        let amount = [Amount::Cw, Amount::Half, Amount::Ccw][(r >> 8) as usize % 3];
        Turn::new(Face::ALL[r as usize % 6], amount)
    });
    Cube::solved().turned(turns.collect::<Vec<_>>())
}

fn shoot(world: &World, seed: u64) -> ReadingFrames {
    draw(world, &default_config(), seed)
}

/// Faces up to 5 degrees off square, tips up to 10, any way of lying, and noise that differs each time.
fn read_random_cubes(kind: Kind, count: u64, seed: u64) {
    let calibration = calibration(kind);
    let mut noise = Noise::new(seed);
    let mut least: f32 = 1.0;
    let mut slowest = [Duration::ZERO; 2];
    for n in 0..count {
        let cube = scrambled(&mut noise);
        let mut world = closed(kind, cube);
        loose_faces(&mut world, &mut noise, 5.0, 10.0);
        turn_about(&mut world, &mut noise);
        let began = Instant::now();
        let frames = shoot(&world, seed + n);
        let drawn = began.elapsed();
        let reading = read_world(&world, &frames, &calibration);
        slowest = [slowest[0].max(drawn), slowest[1].max(began.elapsed() - drawn)];
        assert_eq!(reading.cube, Ok(cube), "cube {n}");
        least = reading.stickers.iter().fold(least, |l, s| l.min(s.confidence));
    }
    println!("{kind:?}: {count} cubes, least confidence {least:.3}, slowest drawing and reading {slowest:?}");
}

#[test]
fn random_cubes_are_read() {
    for kind in KINDS {
        read_random_cubes(kind, 25, 1);
    }
}

#[test]
#[ignore = "slow without optimization"]
fn thousand_cubes_part_1() {
    for kind in KINDS {
        read_random_cubes(kind, 250, 10_000);
    }
}

#[test]
#[ignore = "slow without optimization"]
fn thousand_cubes_part_2() {
    for kind in KINDS {
        read_random_cubes(kind, 250, 20_000);
    }
}

#[test]
#[ignore = "slow without optimization"]
fn thousand_cubes_part_3() {
    for kind in KINDS {
        read_random_cubes(kind, 250, 30_000);
    }
}

#[test]
#[ignore = "slow without optimization"]
fn thousand_cubes_part_4() {
    for kind in KINDS {
        read_random_cubes(kind, 250, 40_000);
    }
}

/// Tips a few degrees off, as they may stand while a cube is read.
fn loose_tips(world: &mut World, noise: &mut Noise, degrees: f32) {
    world.tip_error = [(); 6].map(|()| (noise.share() * 2.0 - 1.0) * degrees);
}

/// Faces a little off square, and tips further off.
fn loose_faces(world: &mut World, noise: &mut Noise, face: f32, tip: f32) {
    let mut any = |most: f32| [(); 6].map(|()| (noise.share() * 2.0 - 1.0) * most);
    (world.turning, world.tip_error) = (any(face), any(tip));
    for (beyond, turned) in world.tip_error.iter_mut().zip(world.turning) {
        *beyond -= turned;
    }
}

/// People drag the corners into place by hand, so they are never exact.
fn misplaced_corners(kind: Kind, noise: &mut Noise, pixels: f32) -> Calibration {
    let mut corners = calibration(kind);
    for [x, y] in corners.faces.iter_mut().flatten() {
        *x += (noise.share() * 2.0 - 1.0) * pixels / WIDTH as f32;
        *y += (noise.share() * 2.0 - 1.0) * pixels / HEIGHT as f32;
    }
    corners
}

#[test]
fn only_what_can_be_seen_is_measured() {
    for kind in KINDS {
        let mut noise = Noise::new(17);
        let mut smallest = f32::INFINITY;
        for n in 0..6 {
            let mut world = closed(kind, Cube::solved());
            loose_tips(&mut world, &mut noise, 5.0);
            let calibration =
                if n == 0 { calibration(kind) } else { misplaced_corners(kind, &mut noise, 3.0) };
            let reading = read(&shoot(&world, n), &calibration, Face::U, Face::F, SURE);
            for id in CAMERAS {
                let camera = Camera::new(id, WIDTH, HEIGHT);
                let scene = Scene::new(&world, &Make::of(&world), &camera, id);
                let view = View::new(camera, &scene.shapes, &scene.light);
                for (i, sticker) in reading.stickers.iter().enumerate() {
                    let face = Face::ALL[i / 9];
                    if camera_of(face) != id || i % 9 == 4 {
                        continue;
                    }
                    let outline = sticker.outline.map(|[x, y]| [x * WIDTH as f32, y * HEIGHT as f32]);
                    // Where the outline's sides cross a grid laid over it.
                    let mut on_sticker = 0;
                    for n in 0..100 {
                        let (a, b) = ((n % 10) as f32 / 9.0, (n / 10) as f32 / 9.0);
                        let [x, y] = [0, 1].map(|k| {
                            let top = outline[0][k] * (1.0 - a) + outline[1][k] * a;
                            let bottom = outline[3][k] * (1.0 - a) + outline[2][k] * a;
                            top * (1.0 - b) + bottom * b
                        });
                        let own = view.topmost(x, y).is_some_and(|(shape, [u, v])| {
                            let cell = |a: f32| (a / geometry::PITCH + 1.5).floor() as usize;
                            matches!(shape.material, Material::Stickers(_) | Material::Pieces { .. })
                                && geometry::dot(shape.frame.out, Frame::of(face).out) > 0.99
                                && cell(v) * 3 + cell(u) == i % 9
                        });
                        on_sticker += usize::from(own);
                    }
                    assert_eq!(sticker.hidden, HIDDEN.contains(&i), "{i}");
                    if sticker.hidden {
                        assert!(on_sticker < 10, "{i}: {on_sticker} % of a hidden sticker shows");
                    } else {
                        assert_eq!(on_sticker, 100, "{i}: something covers the part that is measured");
                        let area: f32 = (0..4)
                            .map(|k| (outline[k], outline[(k + 1) % 4]))
                            .map(|(p, q)| p[0] * q[1] - p[1] * q[0])
                            .sum();
                        smallest = smallest.min(area.abs() / 2.0);
                    }
                }
            }
        }
        println!("{kind:?}: smallest measured area: {smallest:.0} pixels");
        assert!(smallest > 400.0, "{smallest}");
    }
}

/// The tips are orange or yellow, and what isn't a sticker's color must never count for it.
#[test]
fn stickers_beside_the_tips_keep_their_color() {
    for kind in KINDS {
        let mut noise = Noise::new(18);
        // The two edge stickers next to each hidden corner.
        let beside = [5, 7, 10, 14, 19, 21, 30, 34, 41, 43, 48, 52];
        let mut closest: f32 = 0.0;
        for n in 0..12 {
            // Each color in turn next to the tips.
            let color = [Face::L, Face::R, Face::D, Face::U, Face::F, Face::B][n as usize % 6];
            let mut paint = Cube::solved();
            beside.iter().for_each(|i| paint.0[*i] = color);
            let mut world = closed(kind, paint);
            loose_tips(&mut world, &mut noise, 5.0);
            let corners = misplaced_corners(kind, &mut noise, 3.0);
            let reading = read(&shoot(&world, n), &corners, Face::U, Face::F, SURE);
            for i in beside {
                let distances = reading.stickers[i].distances;
                let own = distances[color.index()];
                let others = Face::ALL.into_iter().filter(|f| *f != color);
                let next = others.map(|f| distances[f.index()]).fold(f32::INFINITY, f32::min);
                closest = closest.max(own / next);
                assert!(own < 0.75 * next, "{color:?} at {i}: {distances:?}");
            }
        }
        println!("{kind:?}: closest call beside a tip: {closest:.2} of the distance to the next color");
    }
}

/// Every sticker is red or orange, so nothing but its own color helps to name it.
#[test]
fn red_and_orange_are_told_apart() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(3);
        let mut closest: f32 = 0.0;
        for n in 0..8 {
            let paint = Cube([(); 54].map(|()| if noise.next() & 1 == 0 { Face::R } else { Face::L }));
            let mut world = closed(kind, paint);
            loose_tips(&mut world, &mut noise, 5.0);
            let reading = read(&shoot(&world, n), &calibration, Face::U, Face::F, SURE);
            for (i, sticker) in reading.stickers.iter().enumerate() {
                if sticker.hidden || i % 9 == 4 {
                    continue;
                }
                let own = sticker.distances[paint.0[i].index()];
                let others = Face::ALL.into_iter().filter(|f| *f != paint.0[i]);
                let next = others.map(|f| sticker.distances[f.index()]).fold(f32::INFINITY, f32::min);
                closest = closest.max(own / next);
            }
        }
        println!("{kind:?}: closest call: {closest:.2} of the distance to the next color");
        assert!(closest < 0.75, "{closest}");
    }
}

#[test]
fn both_exposures_are_needed() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let cube = scrambled(&mut Noise::new(4));
        let frames = shoot(&closed(kind, cube), 4);
        assert_eq!(read(&frames, &calibration, Face::U, Face::F, SURE).cube, Ok(cube));
        let mut short = frames.clone();
        short.top.long = short.top.short.clone();
        short.lower.long = short.lower.short.clone();
        // Bright plastic can just be read without the long exposure, but not as surely.
        let least = |frames: &ReadingFrames| {
            let reading = read(frames, &calibration, Face::U, Face::F, SURE);
            reading.stickers.iter().map(|s| s.confidence).fold(1.0, f32::min)
        };
        assert!(least(&short) < if kind.stickerless { least(&frames) } else { SURE });
        let mut long = frames.clone();
        long.top.short = long.top.long.clone();
        long.lower.short = long.lower.long.clone();
        assert!(read(&long, &calibration, Face::U, Face::F, SURE).cube.is_err());
    }
}

#[test]
fn less_light_never_gives_a_wrong_cube() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(5);
        let mut refused = 0;
        for n in 0..24 {
            let cube = scrambled(&mut noise);
            let mut config = default_config();
            // Shorter exposures look the same as less light.
            let less = 1.25f32.powi(n);
            config.short_us = (config.short_us as f32 / less) as u32;
            config.long_us = (config.long_us as f32 / less) as u32;
            match read(&draw(&closed(kind, cube), &config, n as u64), &calibration, Face::U, Face::F, SURE)
                .cube
            {
                Ok(found) => assert_eq!(found, cube, "{less}"),
                Err(problem) => {
                    refused += 1;
                    assert!(matches!(problem, Unreadable::Unsure | Unreadable::TooDark), "{problem}");
                }
            }
        }
        assert!((4..20).contains(&refused), "{refused}");
    }
}

#[test]
fn a_noisy_sensor_never_gives_a_wrong_cube() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(6);
        let mut refused = 0;
        for n in 0..16 {
            let cube = scrambled(&mut noise);
            let gain = 1.3f32.powi(n);
            let mut config = default_config();
            config.gain = gain;
            config.short_us = (config.short_us as f32 / gain) as u32;
            config.long_us = (config.long_us as f32 / gain) as u32;
            match read(&draw(&closed(kind, cube), &config, n as u64), &calibration, Face::U, Face::F, SURE)
                .cube
            {
                Ok(found) => assert_eq!(found, cube, "{gain}"),
                Err(_) => refused += 1,
            }
        }
        assert!(refused > 0);
    }
}

#[test]
fn dim_or_missing_light_is_too_dark() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let cube = scrambled(&mut Noise::new(7));
        let mut dim = closed(kind, cube);
        dim.faults.push(MockFault::DimLights);
        assert_eq!(
            read(&shoot(&dim, 1), &calibration, Face::U, Face::F, SURE).cube,
            Err(Unreadable::TooDark)
        );
        let off = World { lights_on: false, ..closed(kind, cube) };
        let frames = shoot(&off, 1);
        assert_eq!(read_world(&off, &frames, &calibration).cube, Err(Unreadable::TooDark));
        assert_eq!(tip_errors(&frames, &calibration), [None; 6]);
        assert_eq!(check_loading(&frames, &calibration), Loading::Unclear);
    }
}

fn misread(kind: Kind, cubes: u64, stickers: impl Iterator<Item = usize> + Clone) -> (u32, u32) {
    let calibration = calibration(kind);
    let mut noise = Noise::new(8);
    let (mut corrected, mut reported) = (0, 0);
    for n in 0..cubes {
        let cube = scrambled(&mut noise);
        for index in stickers.clone().filter(|i| i % 9 != 4 && !HIDDEN.contains(i)) {
            let mut world = closed(kind, cube);
            world.faults.push(MockFault::MisreadSticker { index: index as u8 });
            match read(&shoot(&world, n), &calibration, Face::U, Face::F, SURE).cube {
                Ok(found) => {
                    assert_eq!(found, cube, "sticker {index}");
                    corrected += 1;
                }
                Err(_) => reported += 1,
            }
        }
    }
    println!("{kind:?}: {corrected} corrected, {reported} reported");
    (corrected, reported)
}

#[test]
fn a_misread_sticker_is_corrected_or_reported() {
    for kind in KINDS {
        let (corrected, reported) = misread(kind, 1, (0..54).step_by(2));
        assert!(corrected > 0 && reported > 0);
    }
}

#[test]
#[ignore = "slow without optimization"]
fn every_misread_sticker_is_corrected_or_reported() {
    for kind in KINDS {
        misread(kind, 12, 0..54);
    }
}

#[test]
fn a_face_between_two_positions_never_gives_a_wrong_cube() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(9);
        for (n, face) in Face::ALL.into_iter().enumerate() {
            for degrees in [4.0, 15.0, -30.0, 45.0] {
                let cube = scrambled(&mut noise);
                let mut world = closed(kind, cube);
                world.turning[face.motor()] = degrees;
                if let Ok(found) = read(&shoot(&world, n as u64), &calibration, Face::U, Face::F, SURE).cube {
                    assert_eq!(found, cube, "{face:?} at {degrees}");
                }
            }
        }
    }
}

#[test]
fn other_exposure_settings_work() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let cube = scrambled(&mut Noise::new(10));
        for (short_us, long_us) in [(2500, 50_000), (5000, 25_000)] {
            let config = CameraConfig { short_us, long_us, ..default_config() };
            let reading = read(&draw(&closed(kind, cube), &config, 1), &calibration, Face::U, Face::F, SURE);
            assert_eq!(reading.cube, Ok(cube), "{short_us} {long_us}");
        }
    }
}

fn read_with_misplaced_corners(kind: Kind, cubes: u64) {
    let mut noise = Noise::new(16);
    let mut worst: f32 = 0.0;
    for n in 0..cubes {
        let corners = misplaced_corners(kind, &mut noise, 3.0);
        let mut world = closed(kind, Cube::solved());
        turn_about(&mut world, &mut noise);
        let learned = learn_colors(&shoot(&world, n), &corners).unwrap();
        let cube = scrambled(&mut noise);
        world.cube = Some(cube);
        turn_about(&mut world, &mut noise);
        loose_tips(&mut world, &mut noise, 5.0);
        let frames = shoot(&world, n);
        assert_eq!(read_world(&world, &frames, &learned).cube, Ok(cube), "{n}");
        for (found, real) in tip_errors(&frames, &learned).into_iter().zip(world.tip_error) {
            worst = worst.max((found.expect("the tip is in view") - real).abs());
        }
    }
    println!(
        "{kind:?}: {cubes} cubes with corners up to 3 pixels off, tips wrong by up to {worst:.1} degrees"
    );
}

#[test]
fn slightly_wrong_corners_still_work() {
    for kind in KINDS {
        read_with_misplaced_corners(kind, 6);
    }
}

#[test]
#[ignore = "slow without optimization"]
fn slightly_wrong_corners_work_for_many_cubes() {
    for kind in KINDS {
        read_with_misplaced_corners(kind, 200);
    }
}

/// The color names of a cube differ from the places on the machine, unless it lies the usual way.
#[test]
fn every_way_of_loading_is_seen_and_read() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(11);
        for (n, (up, front)) in orientation::all().enumerate() {
            let cube = if n % 6 == 0 { Cube::solved() } else { scrambled(&mut noise) };
            let loading = World { up, front, ..open(kind, Some(cube)) };
            let frames = shoot(&loading, n as u64);
            assert_eq!(check_loading(&frames, &calibration), Loading::Seen { up, front }, "{cube}");
            let mut world = World { up, front, ..closed(kind, cube) };
            loose_tips(&mut world, &mut noise, 3.0);
            let frames = shoot(&world, n as u64);
            assert_eq!(check_loading(&frames, &calibration), Loading::Unclear, "the tips cover the caps");
            let reading = read_world(&world, &frames, &calibration);
            assert_eq!(reading.cube, Ok(cube), "{up:?} {front:?}");
            let colors = orientation::colors_by_side(up, front).unwrap();
            for (sticker, side) in reading.stickers.iter().zip(cube.0) {
                assert_eq!(sticker.color, Some(colors[side.index()]));
            }
        }
    }
}

#[test]
#[ignore = "slow without optimization"]
fn many_loadings_are_seen() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(21);
        let mut unclear = 0;
        for n in 0..300 {
            let mut world = open(kind, Some(scrambled(&mut noise)));
            turn_about(&mut world, &mut noise);
            loose_tips(&mut world, &mut noise, 5.0);
            let corners =
                if n % 2 == 0 { calibration.clone() } else { misplaced_corners(kind, &mut noise, 3.0) };
            match check_loading(&shoot(&world, n), &corners) {
                Loading::Unclear => unclear += 1,
                seen => assert_eq!(seen, Loading::Seen { up: world.up, front: world.front }, "{n}"),
            }
        }
        println!("{kind:?}: 300 loadings, 0 wrong, {unclear} unclear");
        assert!(unclear < 10);
    }
}

#[test]
fn a_cube_is_followed_while_it_is_loaded() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(22);
        for solved in [true, false] {
            let mut watch = LoadingWatch::new();
            let mut show = |world: &World| {
                watch.add(&shoot(world, 1), &calibration);
                watch.result()
            };
            let cube = if solved { Cube::solved() } else { scrambled(&mut noise) };
            assert_eq!(show(&open(kind, None)), Loading::Empty);
            let first = World { up: Face::D, front: Face::R, ..open(kind, Some(cube)) };
            let seen = Loading::Seen { up: Face::D, front: Face::R };
            assert_eq!(show(&first), seen);
            // The lever goes in and the lid comes down. The caps are covered, but the cube stays.
            assert_eq!(show(&World { lever_closed: true, ..first.clone() }), seen);
            assert_eq!(show(&World { lever_closed: true, lid_closed: true, ..first.clone() }), seen);
            assert_eq!(show(&World { lights_on: false, ..first.clone() }), Loading::Unclear);
            assert_eq!(show(&World { lever_closed: true, ..first.clone() }), seen);
            // Put back another way too quickly for a photo of the empty machine, with the caps covered.
            let second = World { up: Face::D, front: Face::B, ..first };
            assert_eq!(show(&World { lever_closed: true, ..second.clone() }), Loading::Unclear);
            assert_eq!(show(&second), Loading::Seen { up: Face::D, front: Face::B });
            assert_eq!(show(&open(kind, None)), Loading::Empty);
        }
    }
}

#[test]
fn robot_caps_of_one_color_are_noticed_unless_they_have_dots() {
    const WHITE: [f32; 3] = [0.8, 0.8, 0.8];
    const GRAY: [f32; 3] = [0.3, 0.3, 0.3];
    const BLACK: [f32; 3] = [0.02, 0.02, 0.02];
    let calibration = calibration(Kind::DEMO);
    let mut noise = Noise::new(23);
    for (n, color) in [WHITE, GRAY, BLACK].into_iter().cycle().take(12).enumerate() {
        let mut world = open(Kind::DEMO, Some(scrambled(&mut noise)));
        turn_about(&mut world, &mut noise);
        let look = |caps| {
            let frames = draw_cube(&world, &Make { caps, ..Make::of(&world) }, &default_config(), n as u64);
            check_loading(&frames, &calibration)
        };
        let seen = Loading::Seen { up: world.up, front: world.front };
        assert_eq!(look(Caps::Dotted(color)), seen, "{color:?}");
        assert_eq!(look(Caps::Plain(color)), Loading::SameCaps, "{color:?}");
    }
}

#[test]
fn an_empty_machine_is_noticed() {
    for kind in KINDS {
        let calibration = calibration(kind);
        for (lid_closed, lever_closed) in [(false, false), (false, true), (true, true)] {
            let world = World { lid_closed, lever_closed, ..open(kind, None) };
            assert_eq!(check_loading(&shoot(&world, 1), &calibration), Loading::Empty);
        }
        let world = World { cube: None, ..closed(kind, Cube::solved()) };
        assert_eq!(read_world(&world, &shoot(&world, 1), &calibration).cube, Err(Unreadable::Unsure));
    }
}

#[test]
fn impossible_ways_of_lying_are_refused() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let frames = shoot(&closed(kind, Cube::solved()), 1);
        let reading = read(&frames, &calibration, Face::U, Face::D, SURE);
        assert_eq!(reading.cube, Err(Unreadable::Impossible(Impossible::Centers)));
        // A quarter turn off can't be a possible cube.
        assert!(read(&frames, &calibration, Face::U, Face::R, SURE).cube.is_err());
    }
}

/// Cubes with large areas of one color, where only the gaps between the pieces show how they stand.
fn plain(noise: &mut Noise) -> Cube {
    let count = noise.next() as usize % 4;
    let turns = (0..count).map(|_| Turn::new(Face::ALL[noise.next() as usize % 6], Amount::Half));
    Cube::solved().turned(turns.collect::<Vec<_>>())
}

/// How far off the measured faces are at most.
fn worst_face_angle(kind: Kind, degrees: f32, pictures: u64, misplaced: f32) -> f32 {
    let mut noise = Noise::new(31);
    let mut worst: f32 = 0.0;
    let mut unseen = 0;
    let mut took = Duration::ZERO;
    for n in 0..pictures {
        let corners = misplaced_corners(kind, &mut noise, misplaced);
        let cube = if n % 2 == 0 { plain(&mut noise) } else { scrambled(&mut noise) };
        let mut world = closed(kind, cube);
        turn_about(&mut world, &mut noise);
        loose_faces(&mut world, &mut noise, degrees, 10.0);
        let frames = shoot(&world, n);
        let began = Instant::now();
        let found = face_errors(&frames, &corners);
        took += began.elapsed();
        for ((face, found), real) in Face::MOTORS.into_iter().zip(found).zip(world.turning) {
            // With all faces far off at once, some lines are hidden.
            let Some(found) = found else {
                assert!(degrees > 3.0, "the {face:?} face isn't seen at {real}");
                unseen += 1;
                continue;
            };
            worst = worst.max((found - real).abs());
        }
    }
    let each = took / pictures as u32;
    println!(
        "{kind:?} faces up to {degrees} degrees off, corners {misplaced} pixels: wrong by up to {worst:.2} degrees, {unseen} unseen, {each:?} per reading"
    );
    worst
}

#[test]
fn face_angles_are_measured() {
    for kind in KINDS {
        assert!(worst_face_angle(kind, 2.0, 12, 0.0) < 1.0);
        assert!(worst_face_angle(kind, 6.0, 12, 3.0) < 2.5);
    }
}

#[test]
#[ignore = "slow without optimization"]
fn many_face_angles_are_measured() {
    for kind in KINDS {
        assert!(worst_face_angle(kind, 2.0, 100, 0.0) < 1.5);
        assert!(worst_face_angle(kind, 6.0, 100, 3.0) < 3.0);
    }
}

/// The question that matters after a turn: may the next face turn, or is this one in its way?
fn three_from_five(pictures: usize, misplaced: f32) {
    for kind in KINDS {
        let mut noise = Noise::new(32);
        let mut worst: f32 = 0.0;
        let mut unseen = 0;
        for (n, face) in Face::MOTORS.into_iter().cycle().take(pictures).enumerate() {
            let corners = misplaced_corners(kind, &mut noise, misplaced);
            let cube = if n % 5 < 2 { plain(&mut noise) } else { scrambled(&mut noise) };
            let mut world = closed(kind, cube);
            loose_faces(&mut world, &mut noise, 1.0, 7.0);
            let real = [3.0, 5.0, -3.0, -5.0][n % 4];
            world.turning[face.motor()] = real;
            let Some(found) = face_errors(&shoot(&world, n as u64), &corners)[face.motor()] else {
                unseen += 1;
                continue;
            };
            assert_eq!(found.abs() > 4.0, real.abs() > 4.0, "{face:?} at {real}: {found}");
            assert_eq!(found.signum(), real.signum());
            worst = worst.max((found - real).abs());
        }
        println!(
            "{kind:?}: one face 3 or 5 degrees off, corners {misplaced} pixels: wrong by up to {worst:.2}, {unseen} of {pictures} unseen"
        );
        assert!(unseen * 100 <= pictures, "{unseen}");
    }
}

#[test]
fn three_degrees_are_told_from_five() {
    three_from_five(20, 0.0);
}

#[test]
#[ignore = "slow without optimization"]
fn three_degrees_are_told_from_five_many_times() {
    three_from_five(200, 0.0);
    three_from_five(200, 3.0);
}

/// A corner tip further off than 1.5 degrees blocks the next face.
#[test]
#[ignore = "slow without optimization"]
fn square_corner_tips_are_told_from_ones_that_block() {
    let calibration = calibration(CORNER);
    let mut noise = Noise::new(34);
    let (mut square, mut off): (f32, f32) = (0.0, f32::MAX);
    for n in 0..300 {
        let mut world = closed(CORNER, scrambled(&mut noise));
        turn_about(&mut world, &mut noise);
        loose_faces(&mut world, &mut noise, 3.0, 0.0);
        let real = [(); 6].map(|()| [0.0, 1.5, -1.5][noise.next() as usize % 3]);
        for (tip, (real, face)) in world.tip_error.iter_mut().zip(real.iter().zip(world.turning)) {
            *tip = real - face;
        }
        for (found, real) in tip_errors(&shoot(&world, n), &calibration).into_iter().zip(real) {
            let found = found.expect("the tip is in view").abs();
            if real == 0.0 { square = square.max(found) } else { off = off.min(found) }
        }
    }
    println!("square corner tips read up to {square:.2} degrees, and ones 1.5 off at least {off:.2}");
    assert!(square < 0.75 && off > 0.75, "{square} {off}");
}

#[test]
fn a_face_between_two_positions_is_measured() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(33);
        let mut worst: f32 = 0.0;
        for (n, face) in Face::MOTORS.into_iter().cycle().take(36).enumerate() {
            let mut world = closed(kind, scrambled(&mut noise));
            loose_faces(&mut world, &mut noise, 1.0, 3.0);
            let real = [12.0, -20.0, 30.0, -36.0, 42.0, -42.0][n / 6];
            world.turning[face.motor()] = real;
            let found = face_errors(&shoot(&world, n as u64), &calibration)[face.motor()];
            let found = found.unwrap_or_else(|| panic!("{face:?} isn't seen at {real}"));
            worst = worst.max((found - real).abs());
        }
        println!("{kind:?}: one face 12 to 42 degrees off: wrong by up to {worst:.2}");
        assert!(worst < 2.0, "{worst}");
    }
}

#[test]
fn faces_that_cannot_be_seen_have_no_angle() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let empty = World { cube: None, ..closed(kind, Cube::solved()) };
        assert_eq!(face_errors(&shoot(&empty, 1), &calibration), [None; 6]);
        let dark = World { lights_on: false, ..closed(kind, Cube::solved()) };
        assert_eq!(face_errors(&shoot(&dark, 1), &calibration), [None; 6]);
    }
}

/// How far off the measured angles are at most, for tips up to so many degrees out of square.
fn worst_tip_angle(kind: Kind, degrees: f32, pictures: u64) -> f32 {
    let calibration = calibration(kind);
    let mut noise = Noise::new(13);
    let mut worst: f32 = 0.0;
    let mut took = Duration::ZERO;
    for n in 0..pictures {
        let mut world = closed(kind, scrambled(&mut noise));
        loose_tips(&mut world, &mut noise, degrees);
        let frames = shoot(&world, n);
        let began = Instant::now();
        let found = tip_errors(&frames, &calibration);
        took += began.elapsed();
        for ((face, found), real) in Face::MOTORS.into_iter().zip(found).zip(world.tip_error) {
            let found = found.unwrap_or_else(|| panic!("the {face:?} tip isn't seen at {real}"));
            worst = worst.max((found - real).abs());
        }
    }
    let each = took / pictures as u32;
    println!(
        "{kind:?} tips up to {degrees} degrees off: wrong by up to {worst:.2} degrees, {each:?} per reading"
    );
    worst
}

#[test]
fn tip_angles_are_measured() {
    for kind in KINDS {
        assert!(worst_tip_angle(kind, 3.0, 6) < 1.0);
        assert!(worst_tip_angle(kind, 10.0, 6) < 2.5);
    }
}

#[test]
#[ignore = "slow without optimization"]
fn many_tip_angles_are_measured() {
    for kind in KINDS {
        assert!(worst_tip_angle(kind, 3.0, 200) < 1.5);
        assert!(worst_tip_angle(kind, 10.0, 200) < 3.0);
    }
}

#[test]
fn a_tip_that_is_away_has_no_angle() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(14);
        for n in 0..6 {
            let world = World { lid_closed: false, ..closed(kind, scrambled(&mut noise)) };
            let found = tip_errors(&shoot(&world, n), &calibration);
            assert_eq!(found[Face::U.motor()], None);
            assert!(found[Face::D.motor()].is_some_and(|a| a.abs() < 1.0));
        }
    }
}

#[test]
fn colors_are_learned_only_from_a_solved_cube_in_good_light() {
    for kind in KINDS {
        let known = calibration(kind);
        let learn = |world: &World| learn_colors(&shoot(world, 2), &known);
        let again = learn(&closed(kind, Cube::solved())).expect("a solved cube");
        assert!((again.exposure_ratio - 8.0).abs() < 0.3, "{}", again.exposure_ratio);
        assert!((again.brightness.iter().sum::<f32>() / 54.0 - 1.0).abs() < 1e-3);
        let mixed = scrambled(&mut Noise::new(15));
        assert_eq!(learn(&closed(kind, mixed)).unwrap_err(), Unreadable::Unsure);
        let turned = Cube::solved().turned([Turn::new(Face::U, Amount::Cw)]);
        assert_eq!(learn(&closed(kind, turned)).unwrap_err(), Unreadable::Unsure);
        for (up, front) in orientation::all().step_by(5) {
            let other = learn(&World { up, front, ..closed(kind, Cube::solved()) }).expect("any way will do");
            for (a, b) in other.references.iter().flatten().zip(again.references.iter().flatten()) {
                assert!(
                    (a - b).abs() < 0.06,
                    "{up:?} {front:?}: {:?} {:?}",
                    other.references,
                    again.references
                );
            }
        }
        let off = World { lights_on: false, ..closed(kind, Cube::solved()) };
        assert_eq!(learn(&off).unwrap_err(), Unreadable::TooDark);
    }
}

#[tokio::test]
async fn a_read_takes_time_and_gives_full_pictures() {
    let cameras = MockCameras::new(SharedWorld::new(closed(Kind::DEMO, Cube::solved())));
    let began = Instant::now();
    let frames = cameras.read().await.unwrap();
    assert!(began.elapsed() >= Duration::from_millis(100));
    for p in [&frames.top.short, &frames.top.long, &frames.lower.short, &frames.lower.long] {
        assert_eq!((p.width, p.height, p.rgb.len()), (1152, 648, 1152 * 648 * 3));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn previews_are_drawn_only_for_watchers() {
    let cameras = MockCameras::new(SharedWorld::new(closed(Kind::DEMO, Cube::solved())));
    let mut top = cameras.preview(CameraId::Top);
    let wait = Duration::from_secs(10);
    for _ in 0..3 {
        tokio::time::timeout(wait, top.changed()).await.unwrap().unwrap();
        let jpeg = top.borrow_and_update().clone().expect("a picture");
        assert_eq!(jpeg[..2], [0xFF, 0xD8]);
    }
    assert!(cameras.0.previews[1].borrow().is_none(), "nobody watches the lower camera");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unplugged_camera_is_missing() {
    let world = SharedWorld::new(closed(Kind::DEMO, Cube::solved()));
    let cameras = MockCameras::new(world.clone());
    let mut up = cameras.is_up(CameraId::Top);
    let mut preview = cameras.preview(CameraId::Top);
    let wait = Duration::from_secs(10);
    tokio::time::timeout(wait, preview.wait_for(Option::is_some)).await.unwrap().unwrap();
    assert!(*up.borrow_and_update());
    world.lock().faults.push(MockFault::CameraUnplugged { camera: CameraId::Top });
    tokio::time::timeout(wait, up.wait_for(|up| !up)).await.unwrap().unwrap();
    tokio::time::timeout(wait, preview.wait_for(Option::is_none)).await.unwrap().unwrap();
    assert_eq!(cameras.read().await.unwrap_err(), CameraError::Missing(CameraId::Top));
    assert!(*cameras.is_up(CameraId::Lower).borrow());
    world.lock().faults.clear();
    assert!(cameras.read().await.is_ok());
    assert!(*cameras.is_up(CameraId::Top).borrow());
}

/// Writes pictures to look at into the folder named by `PICTURES`, or else a temporary one.
#[test]
#[ignore = "writes files"]
fn sample_pictures() {
    for kind in KINDS {
        let folder = std::env::var_os("PICTURES")
            .map_or_else(|| std::env::temp_dir().join("sirtwist-pictures"), std::path::PathBuf::from);
        std::fs::create_dir_all(&folder).unwrap();
        let save = |name: &str, frames: &ReadingFrames| {
            for (camera, shots) in [("top", &frames.top), ("lower", &frames.lower)] {
                for (exposure, p) in [("short", &shots.short), ("long", &shots.long)] {
                    let path = folder.join(format!("{kind:?}-{name}-{camera}-{exposure}.png"));
                    let mut png = png::Encoder::new(std::fs::File::create(&path).unwrap(), p.width, p.height);
                    png.set_color(png::ColorType::Rgb);
                    png.write_header().unwrap().write_image_data(&p.rgb).unwrap();
                }
            }
            println!("{}", folder.display());
        };
        let cube = scrambled(&mut Noise::new(42));
        save("closed", &shoot(&closed(kind, cube), 1));
        let mut turning = closed(kind, cube);
        turning.turning[Face::F.motor()] = 30.0;
        turning.tip_error[Face::U.motor()] = 8.0;
        save("turning", &shoot(&turning, 1));
        save("loading", &shoot(&open(kind, Some(cube)), 1));
        save("empty", &shoot(&open(kind, None), 1));
        for (id, name) in CAMERAS.into_iter().zip(["top", "lower"]) {
            let jpeg = draw_preview(&closed(kind, cube), id, false, 1).unwrap();
            std::fs::write(folder.join(format!("{kind:?}-preview-{name}.jpg")), jpeg).unwrap();
        }
    }
}

/// After a stop in the middle of a turn, a face stays wherever it was. The software can only put it right
/// if it still sees how the cube lies.
#[test]
fn a_cube_with_a_face_between_positions_still_shows_how_it_lies() {
    for kind in KINDS {
        let calibration = calibration(kind);
        let mut noise = Noise::new(35);
        for (n, face) in Face::MOTORS.into_iter().cycle().take(36).enumerate() {
            let mut world = open(kind, Some(scrambled(&mut noise)));
            turn_about(&mut world, &mut noise);
            world.turning[face.motor()] = [45.0, -45.0, 20.0, -30.0, 10.0, 38.0][n / 6];
            let seen = Loading::Seen { up: world.up, front: world.front };
            let mut watch = LoadingWatch::new();
            watch.add(&shoot(&world, n as u64), &calibration);
            assert_eq!(watch.result(), seen, "{face:?} at {}", world.turning[face.motor()]);
            (world.lever_closed, world.lid_closed) = (true, true);
            watch.add(&shoot(&world, n as u64 + 1), &calibration);
            assert_eq!(watch.result(), seen, "{face:?} closed");
        }
    }
}

/// How far the measured pieces are from their colors on average. It tells when to learn the colors again.
fn mean_distance(reading: &Reading) -> f32 {
    let measured = reading.stickers.iter().enumerate().filter(|(i, s)| i % 9 != 4 && !s.hidden);
    let own: Vec<f32> = measured.filter_map(|(_, s)| s.color.map(|c| s.distances[c.index()])).collect();
    own.iter().sum::<f32>() / own.len().max(1) as f32
}

/// The colors were learned from another cube, stickered instead of stickerless or the other way round.
#[test]
fn a_cube_of_another_make_is_read_or_refused() {
    let mut noise = Noise::new(42);
    for kind in KINDS {
        let other = Kind { stickerless: !kind.stickerless, ..kind };
        let calibration = calibration(other);
        let (mut read, mut most) = (0, 0.0f32);
        for n in 0..10 {
            let cube = scrambled(&mut noise);
            let mut world = closed(kind, cube);
            turn_about(&mut world, &mut noise);
            let reading = read_world(&world, &shoot(&world, n), &calibration);
            most = most.max(mean_distance(&reading));
            if let Ok(found) = reading.cube {
                assert_eq!(found, cube);
                read += 1;
            }
        }
        println!("{kind:?} with the colors of {other:?}: {read} of 10 read, mean distance up to {most:.3}");
    }
}

/// Makes each channel of each color a little brighter or darker, and each color a little paler.
fn other_shades(shades: Shades, noise: &mut Noise, most: f32) -> Shades {
    shades.map(|color| {
        let pale = noise.share() * most * 0.1;
        color.map(|c| (c * ((noise.share() * 2.0 - 1.0) * most).exp() + pale).min(0.92))
    })
}

#[test]
#[ignore = "slow without optimization"]
fn shades_may_differ_from_the_calibrated_ones() {
    for kind in [CORNER, KINDS[2]] {
        let calibration = calibration(kind);
        for most in [0.0, 0.1, 0.2, 0.3, 0.4, 0.6] {
            let mut noise = Noise::new(41);
            let (mut read, mut refused, mut wrong, mut unseen) = (0, 0, 0, 0);
            let mut means: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
            for n in 0..60 {
                let cube = scrambled(&mut noise);
                let mut world = closed(kind, cube);
                turn_about(&mut world, &mut noise);
                let make = Make::of(&world);
                let make = Make { shades: other_shades(make.shades, &mut noise, most), ..make };
                let frames = draw_cube(&world, &make, &default_config(), n);
                let reading = read_world(&world, &frames, &calibration);
                let good = reading.cube == Ok(cube);
                match reading.cube {
                    Ok(found) if found == cube => read += 1,
                    Ok(_) => wrong += 1,
                    Err(_) => refused += 1,
                }
                means[usize::from(good)].push(mean_distance(&reading));
                let loading = World { lid_closed: false, lever_closed: false, ..world };
                let frames = draw_cube(&loading, &make, &default_config(), n);
                match check_loading(&frames, &calibration) {
                    Loading::Seen { up, front } => assert_eq!((up, front), (loading.up, loading.front)),
                    _ => unseen += 1,
                }
            }
            let ends = means.map(|mut m| {
                m.sort_by(f32::total_cmp);
                (m.first().copied(), m.last().copied())
            });
            println!(
                "{kind:?} shades up to {most}: {read} read, {refused} refused, {wrong} wrong, \
                 {unseen} loadings unclear, mean distance when refused and read {ends:.3?}"
            );
            assert_eq!(wrong, 0);
            assert!(most > 0.2 || refused == 0);
        }
    }
}

/// How far apart the learned colors are in two calibrations, at the color that differs most.
fn moved(a: &Calibration, b: &Calibration) -> f32 {
    let share = |c: [f32; 3]| c.map(|v| (v / (c[0] + c[1] + c[2]) + 0.02).cbrt());
    let far = |(a, b): (&[f32; 3], &[f32; 3])| {
        share(*a).iter().zip(share(*b)).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt()
    };
    a.references.iter().zip(&b.references).map(far).fold(0.0, f32::max)
}

/// The colors of a cube by place, whichever way it lies.
fn known(world: &World) -> [Face; 54] {
    let sides = twist_vision::orientation::colors_by_side(world.up, world.front).unwrap();
    world.cube.unwrap().0.map(|side| sides[side.index()])
}

#[test]
fn the_colors_follow_a_cube_in_changing_light() {
    for kind in KINDS {
        let mut calibration = calibration(kind);
        let mut noise = Noise::new(51);
        for n in 0..40 {
            let mut world = closed(kind, scrambled(&mut noise));
            turn_about(&mut world, &mut noise);
            // In the end the light has a third more red and a third less blue.
            let share = n as f32 / 40.0;
            world.light = [(0.3 * share).exp(), 1.0, (-0.3 * share).exp()];
            let frames = shoot(&world, n);
            let reading = read_world(&world, &frames, &calibration);
            assert_eq!(reading.cube, Ok(world.cube.unwrap()), "{kind:?} picture {n}");
            assert!(mean_distance(&reading) < 0.035, "{kind:?} picture {n}: {}", mean_distance(&reading));
            calibration = twist_vision::follow_colors(&frames, &calibration, &known(&world));
        }
    }
}

#[test]
fn one_odd_picture_hardly_moves_the_colors() {
    let calibration = calibration(CORNER);
    let mut noise = Noise::new(52);
    let world = closed(CORNER, scrambled(&mut noise));
    let frames = shoot(&world, 1);
    // Every color is said to be another one.
    let wrong = known(&world).map(|c| c.opposite());
    let after = twist_vision::follow_colors(&frames, &calibration, &wrong);
    assert!(moved(&calibration, &after) < 0.0105, "{}", moved(&calibration, &after));
    assert_eq!(read_world(&world, &frames, &after).cube, Ok(world.cube.unwrap()));

    // Even if it happens again and again, no color goes where another one belongs.
    let mut after = calibration;
    for _ in 0..300 {
        after = twist_vision::follow_colors(&frames, &after, &wrong);
    }
    let apart = |a: usize, b: usize| {
        let mut one = after.clone();
        one.references[a] = one.references[b];
        moved(&after, &one)
    };
    assert!((0..6).all(|a| (0..a).all(|b| apart(a, b) > 0.05)));
}

#[test]
fn a_cube_with_other_shades_is_read_and_spoils_nothing() {
    for kind in [CORNER, KINDS[2]] {
        let first = calibration(kind);
        let mut noise = Noise::new(53);
        let make = Make::of(&closed(kind, Cube::solved()));
        for _ in 0..4 {
            let make = Make { shades: other_shades(make.shades, &mut noise, 0.35), ..make };
            let mut calibration = first.clone();
            for n in 0..20 {
                let mut world = closed(kind, scrambled(&mut noise));
                turn_about(&mut world, &mut noise);
                let frames = draw_cube(&world, &make, &default_config(), n);
                assert_eq!(read_world(&world, &frames, &calibration).cube, Ok(world.cube.unwrap()));
                calibration = twist_vision::follow_colors(&frames, &calibration, &known(&world));
            }
            // Back to the first cube.
            for n in 0..5 {
                let mut world = closed(kind, scrambled(&mut noise));
                turn_about(&mut world, &mut noise);
                assert_eq!(read_world(&world, &shoot(&world, n), &calibration).cube, Ok(world.cube.unwrap()));
            }
        }
    }
}

#[test]
fn a_cube_with_other_shades_shows_how_it_lies() {
    for kind in [CORNER, KINDS[0]] {
        let calibration = calibration(kind);
        let mut noise = Noise::new(54);
        let mut unclear = 0;
        for n in 0..40 {
            let mut world = open(kind, Some(scrambled(&mut noise)));
            turn_about(&mut world, &mut noise);
            let make = Make::of(&world);
            let make = Make { shades: other_shades(make.shades, &mut noise, 0.35), ..make };
            match check_loading(&draw_cube(&world, &make, &default_config(), n), &calibration) {
                Loading::Seen { up, front } => assert_eq!((up, front), (world.up, world.front)),
                _ => unclear += 1,
            }
        }
        println!("{kind:?}: {unclear} of 40 unclear");
        assert!(unclear <= 1);
    }
}

#[test]
fn the_brightest_sticker_shows_how_the_exposure_fits() {
    for kind in KINDS {
        let mut noise = Noise::new(55);
        let mut world = closed(kind, scrambled(&mut noise));
        let level = |light: f32, world: &mut World| {
            world.light = [light; 3];
            twist_vision::brightest(&shoot(world, 1), &calibration(kind))
        };
        let usual = level(1.0, &mut world);
        println!("{kind:?}: {usual:.2}");
        assert!((0.5..0.85).contains(&usual), "{kind:?}: {usual}");
        assert!(level(0.5, &mut world) < 0.6 * usual);
        assert!(level(1.8, &mut world) > 0.9);
    }
}

// Cubes that are remembered from before the power went.

/// The same cube, put in with these colors up and in front. Its stickers are given by color.
fn lying(by_color: &Cube, up: Face, front: Face) -> World {
    let way = twist_machine::orientation::Orientation::new(up, front).unwrap();
    World { cube: Some(way.load(by_color)), up, front, ..World::default() }
}

/// What the cameras say about `there` if `before` is remembered.
fn is_same(kind: Kind, before: &World, there: &World, noise: &mut Noise) -> Option<bool> {
    let cubes = [before.cube.unwrap()];
    let mut world = closed(kind, there.cube.unwrap());
    (world.up, world.front) = (there.up, there.front);
    // As a run leaves them.
    loose_faces(&mut world, noise, 3.0, 3.0);
    let frames = shoot(&world, noise.next());
    let found = recognize(&frames, &calibration(kind), before.up, before.front, &cubes, SURE)?;
    Some(found != Recognized::Other)
}

/// Compares every way of lying with one that is remembered.
fn remember_random_cubes(kind: Kind, cubes: u64, seed: u64) {
    println!("seed {seed}");
    let mut noise = Noise::new(seed);
    let ways: Vec<_> = orientation::all().collect();
    let mut unclear = 0;
    for n in 0..cubes {
        let cube = if n == 0 { Cube::solved() } else { scrambled(&mut noise) };
        let (up, front) = ways[noise.next() as usize % ways.len()];
        let before = lying(&cube, up, front);
        for way in &ways {
            let found = is_same(kind, &before, &lying(&cube, way.0, way.1), &mut noise);
            unclear += u32::from(found.is_none() && *way == (up, front));
            assert_eq!(found == Some(true), *way == (up, front) && found.is_some(), "cube {n}, {way:?}");
        }
        let other = is_same(kind, &before, &lying(&scrambled(&mut noise), up, front), &mut noise);
        assert_ne!(other, Some(true), "another cube, {n}");
    }
    println!("{kind:?}: {cubes} cubes, {unclear} of them too unclear to recognize at first");
    assert!(u64::from(unclear) * 20 <= cubes);
}

#[test]
fn a_remembered_cube_is_told_from_the_same_one_lying_another_way() {
    for kind in KINDS {
        remember_random_cubes(kind, 2, 31);
    }
}

#[test]
#[ignore = "slow without optimization"]
fn many_remembered_cubes_are_told_from_the_same_ones_lying_another_way() {
    for kind in KINDS {
        remember_random_cubes(kind, 12, 41);
    }
}

/// As little as two cubes can differ by: three edges of one layer, where three stickers show it.
#[test]
fn a_remembered_cube_is_told_from_its_nearest_relatives() {
    let mut noise = Noise::new(51);
    for kind in KINDS {
        for text in
            ["R U' R U R U R U' R' U' R2", "R' F R' B2 R F' R' B2 R2", "R U R' U' R' F R2 U' R' U' R U R' F'"]
        {
            let cube = scrambled(&mut noise);
            let before = lying(&cube, Face::U, Face::F);
            let turns = twist_cube::notation::parse(text).unwrap().turns;
            let there = lying(&cube.turned(turns), Face::U, Face::F);
            assert_ne!(is_same(kind, &before, &there, &mut noise), Some(true), "{kind:?} {text}");
        }
        // Around a core that is turned by a quarter, two pieces can trade places alone. No reading fits that.
        let edges = twist_cube::EDGES.iter().map(|e| e.to_vec());
        let corners = twist_cube::CORNERS.iter().map(|c| c.to_vec());
        for pieces in [edges.collect::<Vec<_>>(), corners.collect()] {
            for other in 1..4 {
                let before = lying(&Cube::solved(), Face::U, Face::F);
                let mut there = before.clone();
                let stickers = &mut there.cube.as_mut().unwrap().0;
                pieces[0].iter().zip(&pieces[other]).for_each(|(a, b)| stickers.swap(*a, *b));
                assert_ne!(is_same(kind, &before, &there, &mut noise), Some(true), "{kind:?} {other}");
            }
        }
    }
}

/// Two stickers of each corner and both of each edge are what the comparison stands on.
#[test]
fn every_piece_shows_enough_to_be_known() {
    for kind in [Kind::DEMO, CORNER] {
        let world = closed(kind, Cube::solved());
        let reading = read_world(&world, &shoot(&world, 1), &calibration(kind));
        let seen = |s: &usize| !reading.stickers[*s].hidden;
        assert_eq!((0..54).filter(|s| s % 9 != 4).filter(seen).count(), 42);
        for corner in twist_cube::CORNERS.iter() {
            assert!(corner.iter().filter(|s| seen(s)).count() >= 2);
        }
        for edge in twist_cube::EDGES.iter() {
            assert!(edge.iter().all(&seen));
        }
    }
}

const FILAMENTS: [Filament; 8] = [
    Filament::AsDrawn,
    Filament::Black,
    Filament::White,
    Filament::AvocadoGreen,
    Filament::Violet,
    Filament::BabyBlue,
    Filament::ClearBlue,
    Filament::BlackAbs,
];

/// How often each tip was told right, not at all and wrong.
fn tell_kinds(kind: Kind, pictures: u64, most: f32, change: impl Fn(&mut World, u64)) -> [u32; 3] {
    let calibration = calibration(kind);
    let mut noise = Noise::new(23);
    let mut told = [0; 3];
    for n in 0..pictures {
        let mut world = closed(kind, scrambled(&mut noise));
        loose_tips(&mut world, &mut noise, most);
        change(&mut world, n);
        // Whichever tips the software believes in.
        for tips in [Tips::Claw, Tips::Corner] {
            let calibration = Calibration { tips, ..calibration.clone() };
            for found in kinds(&shoot(&world, n), &calibration) {
                told[found.map_or(1, |t| if t == kind.tips { 0 } else { 2 })] += 1;
            }
        }
    }
    told
}

#[test]
fn the_kind_of_tips_is_told_whatever_their_color() {
    for filament in FILAMENTS {
        for kind in KINDS {
            let told = tell_kinds(kind, 5, 10.0, |world, _| world.filament = filament);
            println!("{filament:?} {kind:?}: {told:?}");
            // Seen through, a tip more than a few degrees off is harder to tell. All six count together.
            let least = if filament == Filament::ClearBlue { 30 } else { 50 };
            assert!(told[0] >= least && told[2] == 0, "{filament:?} {kind:?}: {told:?}");
        }
    }
}

/// So the first guided steps need no answer about the tips.
#[test]
fn the_kind_of_tips_is_told_before_anybody_has_placed_the_corners() {
    let faces = twist_machine::calibration::CalibrationData::default().vision.faces;
    let mut noise = Noise::new(5);
    for kind in KINDS {
        let calibration = Calibration { faces, tips: Tips::Claw, ..calibration(kind) };
        for n in 0..4 {
            let mut world = closed(kind, scrambled(&mut noise));
            loose_tips(&mut world, &mut noise, 5.0);
            assert_eq!(kinds(&shoot(&world, n), &calibration), [Some(kind.tips); 6]);
        }
    }
}

#[test]
fn black_and_translucent_tips_are_known_to_be_no_good() {
    for filament in FILAMENTS {
        for kind in KINDS {
            let bad = matches!(filament, Filament::Black | Filament::BlackAbs | Filament::ClearBlue);
            let mut noise = Noise::new(3);
            for n in 0..5 {
                let mut world = World { filament, ..closed(kind, scrambled(&mut noise)) };
                loose_tips(&mut world, &mut noise, 8.0);
                let found = unmeasurable(&shoot(&world, n), &calibration(kind));
                assert_eq!(found, bad, "{filament:?} {kind:?} {n}");
            }
        }
    }
}

/// How exactly angles are measured in the colors that work.
#[test]
fn angles_are_measured_whatever_the_color() {
    let works = [Filament::White, Filament::AvocadoGreen, Filament::Violet, Filament::BabyBlue];
    for filament in works {
        for kind in [Kind::DEMO, CORNER] {
            let tried = try_filament(filament, kind, 6);
            let worst = tried.errors.iter().copied().fold(0.0, f32::max);
            println!("{filament:?} {kind:?}: wrong by up to {worst:.2} degrees");
            assert!(
                tried.unseen == 0 && worst < 1.5,
                "{filament:?} {kind:?}: {worst}, {} unseen",
                tried.unseen
            );
            assert_eq!((tried.known, tried.read, tried.loaded), (6, 6, 3), "{filament:?} {kind:?}");
        }
    }
}

/// What the machine can still do with tips of each color. `PICTURES` says how many of each kind.
#[test]
#[ignore = "takes minutes"]
fn what_works_with_each_filament() {
    let pictures: u64 = std::env::var("PICTURES").ok().and_then(|n| n.parse().ok()).unwrap_or(40);
    for filament in FILAMENTS {
        for tips in [Tips::Claw, Tips::Corner] {
            let parts: Vec<_> = std::thread::scope(|scope| {
                let kinds = [true, false].map(|stickerless| Kind { tips, stickerless });
                let work = kinds.map(|kind| scope.spawn(move || try_filament(filament, kind, pictures)));
                work.into_iter().map(|w| w.join().unwrap()).collect()
            });
            let sum = |f: fn(&Tried) -> u32| parts.iter().map(f).sum::<u32>();
            let mut errors: Vec<f32> = parts.iter().flat_map(|p| p.errors.clone()).collect();
            errors.sort_by(f32::total_cmp);
            let at = |s: f32| errors.get(((errors.len() as f32 - 1.0) * s) as usize).copied().unwrap_or(99.0);
            let tips_seen = pictures * 12;
            println!(
                "R {filament:?} {tips:?}: kind right {}/{} wrong {} | angle unseen {:.1}% median {:.2} 95% {:.2} 99% {:.2} off by >1.5: {:.1}% | read {} wrong {} of {} | way seen {} wrong {} of {}",
                sum(|p| p.known),
                2 * pictures,
                sum(|p| p.mistaken),
                sum(|p| p.unseen) as f32 * 100.0 / tips_seen as f32,
                at(0.5),
                at(0.95),
                at(0.99),
                errors.iter().filter(|e| **e > 1.5).count() as f32 * 100.0 / tips_seen as f32,
                sum(|p| p.read),
                sum(|p| p.misread),
                2 * pictures,
                sum(|p| p.loaded),
                sum(|p| p.misloaded),
                2 * (pictures / 2),
            );
        }
    }
}

#[derive(Default)]
struct Tried {
    known: u32,
    mistaken: u32,
    unseen: u32,
    errors: Vec<f32>,
    read: u32,
    misread: u32,
    loaded: u32,
    misloaded: u32,
}

/// With what was learned with the usual tips.
fn try_filament(filament: Filament, kind: Kind, pictures: u64) -> Tried {
    let calibration = calibration(kind);
    let mut noise = Noise::new(77);
    let mut tried = Tried::default();
    for n in 0..pictures {
        let cube = scrambled(&mut noise);
        let mut world = World { filament, ..closed(kind, cube) };
        loose_tips(&mut world, &mut noise, 4.0);
        turn_about(&mut world, &mut noise);
        let frames = shoot(&world, n);
        let told = kinds(&frames, &calibration);
        let of = |tips| told.iter().filter(|t| **t == Some(tips)).count();
        let wrong = of(if kind.tips == Tips::Claw { Tips::Corner } else { Tips::Claw });
        tried.known += u32::from(of(kind.tips) >= 4 && wrong == 0);
        tried.mistaken += u32::from(wrong > 0);
        for (found, real) in tip_errors(&frames, &calibration).into_iter().zip(world.tip_error) {
            match found {
                Some(found) => tried.errors.push((found - real).abs()),
                None => tried.unseen += 1,
            }
        }
        match read_world(&world, &frames, &calibration).cube {
            Ok(seen) if seen == cube => tried.read += 1,
            Ok(_) => tried.misread += 1,
            Err(_) => {}
        }
        if n % 2 == 0 {
            let (up, front) = (world.up, world.front);
            (world.lid_closed, world.lever_closed) = (false, false);
            let mut watch = LoadingWatch::new();
            (0..2).for_each(|k| watch.add(&shoot(&world, 1000 + 2 * n + k), &calibration));
            match watch.result() {
                Loading::Seen { up: u, front: f } if (u, f) == (up, front) => tried.loaded += 1,
                Loading::Seen { .. } => tried.misloaded += 1,
                _ => {}
            }
        }
    }
    tried
}

/// With the machine's lights, and by a room that is far darker.
#[test]
fn movement_is_told_from_noise() {
    let look = |world: &World, n| twist_vision::Scene::of(&shoot(world, n));
    for light in [None, Some(0.03)] {
        for kind in KINDS {
            let mut world = open(kind, Some(scrambled(&mut Noise::new(8))));
            world.filament = Filament::Violet;
            if let Some(light) = light {
                (world.lights_on, world.room_light) = (false, light);
            }
            let before = look(&world, 0);
            for n in 1..15 {
                assert!(!look(&world, n).moved_since(&before), "{light:?} {kind:?}: noise");
            }
            let empty = World { cube: None, ..world.clone() };
            assert!(look(&empty, 20).moved_since(&before), "{light:?} {kind:?}: the cube is out");
            // One tip of the same color is about the least that anybody does.
            let mut odd = empty.clone();
            odd.faults.push(MockFault::OddTip { face: Face::L });
            let seen = look(&odd, 21).moved_since(&look(&empty, 22));
            assert!(seen || light.is_some(), "{light:?} {kind:?}: one tip is swapped");
        }
    }
}

/// However long drawing takes, since a computer may be busy.
#[tokio::test(start_paused = true)]
async fn pictures_take_as_long_as_real_ones_by_the_clock_of_the_simulation() {
    let cameras = MockCameras::with_seed(SharedWorld::new(closed(Kind::DEMO, Cube::solved())), 1);
    let config = default_config();
    let began = tokio::time::Instant::now();
    cameras.read().await.unwrap();
    let exposures = Duration::from_micros(u64::from(config.short_us + config.long_us));
    let extra = began.elapsed().checked_sub(exposures + FRAME_TIME * 2).expect("it came too soon");
    assert!(extra < Duration::from_millis(5), "{extra:?} too late");
}

/// The power may go in the middle of a turn. What the pictures say about that side then has to be right, or
/// nothing at all.
#[test]
fn a_side_in_the_middle_of_a_turn_never_seems_square() {
    use twist_machine::brains::{Reader, RealReader};
    for tips in Tips::ALL {
        let calibration = super::calibration(tips);
        for (n, degrees) in (5..90).step_by(8).enumerate() {
            let face = Face::MOTORS[n % 6];
            let mut world = closed(Kind::DEMO, Cube::solved());
            world.fit(tips);
            world.turning[face.motor()] = degrees as f32;
            let angles = RealReader.angles(&shoot(&world, n as u64), &calibration);
            let wrong_by = |angle: f32| (angle - degrees as f32 + 45.0).rem_euclid(90.0) - 45.0;
            let (tip, side) = (angles.tips[face.motor()], angles.faces[face.motor()]);
            assert!(
                side.is_some_and(|a| wrong_by(a).abs() < 1.5),
                "{tips:?} {face:?} at {degrees}: {side:?}"
            );
            assert!(tip.is_none_or(|a| wrong_by(a).abs() < 12.0), "{tips:?} {face:?} at {degrees}: {tip:?}");
        }
    }
}

/// Robot tips turn two opposite sides at once, so both can be left anywhere.
#[test]
fn two_opposite_sides_in_the_middle_of_a_turn_are_both_measured() {
    use twist_machine::brains::{Reader, RealReader};
    let calibration = super::calibration(Tips::Claw);
    for (n, degrees) in (-75..90).step_by(15).enumerate() {
        let face = [Face::R, Face::U, Face::F][n % 3];
        for other in [degrees, -degrees, 2 * degrees] {
            let mut world = closed(Kind::DEMO, Cube::solved());
            let sides = [(face, degrees), (face.opposite(), other)];
            sides.iter().for_each(|(side, at)| world.turning[side.motor()] = *at as f32);
            let faces = RealReader.angles(&shoot(&world, n as u64), &calibration).faces;
            for (side, at) in sides {
                let off = faces[side.motor()].map(|a| (a - at as f32 + 45.0).rem_euclid(90.0) - 45.0);
                assert!(off.is_some_and(|off| off.abs() < 1.5), "{side:?} at {at}, {sides:?}: {faces:?}");
            }
        }
    }
}

fn leave_two_layers_crooked(world: &mut World, noise: &mut Noise) {
    let side = Face::MOTORS[noise.next() as usize % 6];
    for side in [side, side.opposite()] {
        world.turning[side.motor()] = (noise.next() % 91) as f32 - 45.0;
    }
}

/// Somebody opens the machine, and puts the cube back another way while no photo is taken. Its layers may be crooked
/// before and after.
fn turned_round_is_noticed(count: u64, seed: u64) {
    println!("seed {seed}");
    let mut noise = Noise::new(seed);
    let calibration = super::calibration(Tips::Claw);
    let mut kept = 0;
    for n in 0..count {
        let mut world = open(Kind::DEMO, Some(scrambled(&mut noise)));
        world.lever_closed = n % 2 == 0;
        turn_about(&mut world, &mut noise);
        if n % 3 > 0 {
            leave_two_layers_crooked(&mut world, &mut noise);
        }
        let mut watch = LoadingWatch::new();
        watch.add(&shoot(&world, 3 * n), &calibration);
        watch.add(&shoot(&world, 3 * n + 1), &calibration);
        kept += u64::from(watch.stayed());

        let way = |w: &World| Orientation::new(w.up, w.front).unwrap();
        let old = way(&world);
        let usual = old.unload(&world.cube.unwrap());
        if n % 3 == 1 {
            leave_two_layers_crooked(&mut world, &mut noise);
        }
        while way(&world) == old {
            turn_about(&mut world, &mut noise);
        }
        world.cube = Some(way(&world).load(&usual));
        for again in 0..3 {
            watch.add(&shoot(&world, 1000 * count + 3 * n + again), &calibration);
            assert!(!watch.stayed(), "cube {n}, photo {again}");
        }
    }
    println!("{kept} of {count} were seen to stay before that");
    assert!(kept * 10 >= count * 9, "{kept} of {count}");
}

#[test]
fn a_cube_that_was_turned_round_has_not_stayed() {
    turned_round_is_noticed(12, 7);
}

#[test]
#[ignore = "takes minutes: cargo test --release -p twist-sim --lib -- --ignored --nocapture many_cubes_turned_round"]
fn many_cubes_turned_round_have_not_stayed() {
    turned_round_is_noticed(400, 8);
}

/// A cube that the power left in the middle of a turn, and what is known of it.
struct Left {
    world: World,
    /// The cube is the one with number 1, or nearly the one next to it in the run, from 3 on.
    known: Vec<Cube>,
    sides: Vec<Face>,
}

impl Left {
    /// These sides stand at these angles. Everything else is a little loose, as when it's at rest.
    fn at(kind: Kind, noise: &mut Noise, sides: &[(Face, f32)]) -> Self {
        let cube = scrambled(noise);
        let mut world = closed(kind, cube);
        world.fit(kind.tips);
        turn_about(&mut world, noise);
        loose_faces(&mut world, noise, 2.5, 2.5);
        let mut known = vec![scrambled(noise), cube, scrambled(noise)];
        for (side, degrees) in sides {
            let slack = (world.play + world.hub_play) / 2.0;
            world.turning[side.motor()] = *degrees;
            world.tip_error[side.motor()] = (noise.share() * 2.0 - 1.0) * slack;
            known.extend([Amount::Cw, Amount::Ccw].map(|amount| cube.turned([Turn::new(*side, amount)])));
        }
        Left { world, known, sides: sides.iter().map(|(side, _)| *side).collect() }
    }

    /// Anywhere up to halfway. Robot tips also turn two sides at once.
    fn anywhere(kind: Kind, noise: &mut Noise) -> Self {
        let side = Face::ALL[noise.next() as usize % 6];
        let pair = kind.tips == Tips::Claw && noise.next().is_multiple_of(4);
        let sides = [side, side.opposite()].map(|side| (side, noise.share() * 90.0 - 45.0));
        Left::at(kind, noise, &sides[..if pair { 2 } else { 1 }])
    }

    /// What the cameras say if this is inside instead.
    fn look(&self, there: &World, kind: Kind, noise: &mut Noise) -> Option<Recognized> {
        let frames = shoot(there, noise.next());
        recognize(&frames, &calibration(kind), self.world.up, self.world.front, &self.known, SURE)
    }

    /// Then it may as well count as the next quarter turn.
    fn is_halfway(&self, side: Face) -> bool {
        self.world.turning[side.motor()].abs() > 42.0
    }

    fn is_right(&self, found: Option<Recognized>) -> bool {
        match found {
            Some(Recognized::This(1)) => true,
            Some(Recognized::This(which)) => {
                which > 2 && self.sides.iter().any(|side| self.is_halfway(*side))
            }
            _ => false,
        }
    }

    fn at_text(&self) -> String {
        let at = |side: &Face| format!("{side:?} at {:.1}", self.world.turning[side.motor()]);
        self.sides.iter().map(at).collect::<Vec<_>>().join(", ")
    }
}

/// These need the corners of the turning side to be left out of what is measured: just off square, where they begin to
/// cover the stickers beside them, and near the middle of a turn, where they hide the most lines.
#[test]
fn a_cube_is_recognized_wherever_a_turn_was_cut_off() {
    use Face::{B, D, F, L, R, U};
    let mut noise = Noise::new(31);
    for kind in [Kind::DEMO, CORNER] {
        for at in
            [(U, 9.4), (F, 10.1), (L, -9.0), (B, 5.5), (F, 41.7), (R, 42.4), (F, -43.3), (L, 44.8), (D, 45.0)]
        {
            let it = Left::at(kind, &mut noise, &[at]);
            let found = it.look(&it.world, kind, &mut noise);
            assert!(it.is_right(found), "{kind:?}, {}: {found:?}", it.at_text());
        }
    }
    for (side, one, other) in
        [(L, -35.1, 39.7), (R, -43.6, -42.1), (F, 41.5, 36.1), (D, 34.0, -34.4), (L, -8.3, -10.0)]
    {
        let it = Left::at(Kind::DEMO, &mut noise, &[(side, one), (side.opposite(), other)]);
        let found = it.look(&it.world, Kind::DEMO, &mut noise);
        assert!(it.is_right(found), "{}: {found:?}", it.at_text());
    }
}

/// `CUBES` for each kind, shared by `PARTS` programs that each have their own `PART`. `SEED` repeats a round, and
/// `KIND` takes only one of the four.
fn many(usual: u64) -> impl Iterator<Item = (Kind, u64, Noise)> {
    let from_env =
        |name: &str, usual: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual);
    let seed = from_env("SEED", u64::from(rand::random::<u16>()));
    println!("seed {seed}");
    let (part, parts) = (from_env("PART", 0), from_env("PARTS", 1));
    let cubes = (part..from_env("CUBES", usual)).step_by(parts as usize);
    let only = from_env("KIND", 4) as usize;
    let kinds = (0..4).filter(move |kind| only == 4 || only == *kind);
    kinds.flat_map(move |kind| {
        let noise = move |n| Noise::new((seed * 4 + kind as u64).wrapping_mul(1_000_003).wrapping_add(n));
        cubes.clone().map(move |n| (KINDS[kind], n, noise(n)))
    })
}

#[test]
#[ignore = "takes minutes: cargo test -p twist-sim --lib -- --ignored --nocapture many_cubes_are_recognized"]
fn many_cubes_are_recognized_wherever_a_turn_was_cut_off() {
    let (mut missed, mut wrong, mut all) = (0, 0, 0);
    for (kind, n, mut noise) in many(100) {
        let it = Left::anywhere(kind, &mut noise);
        let found = it.look(&it.world, kind, &mut noise);
        all += 1;
        if !it.is_right(found) {
            println!("{kind:?}, cube {n}, {}: {found:?}", it.at_text());
            let another = matches!(found, Some(Recognized::This(_)));
            missed += u32::from(!another);
            wrong += u32::from(another);
        }
    }
    println!("{missed} of {all} not recognized, {wrong} taken for another state");
    assert!(wrong == 0 && missed * 100 <= all);
}

/// Somebody has put the cube back another way, turned it by hand, or put in another one. Layers stand anywhere, or are
/// at rest as somebody would leave them.
fn others_are_told_apart(cubes: impl Iterator<Item = (Kind, u64, Noise)>) {
    // For each kind of change, how many there were, how many weren't clear, and how many were taken for the
    // remembered cube.
    let mut tally = std::collections::BTreeMap::<&str, [u32; 3]>::new();
    for (kind, n, mut noise) in cubes {
        let resting = n % 2 == 1;
        let it = match resting {
            true => Left::at(kind, &mut noise, &[]),
            false => Left::anywhere(kind, &mut noise),
        };
        let (cube, up, front) = (it.known[1], it.world.up, it.world.front);
        let by_color = Orientation::new(up, front).unwrap().unload(&cube);
        let mut others: Vec<(&str, World)> = orientation::all()
            .filter(|way| *way != (up, front))
            .map(|way| ("lies another way", lying(&by_color, way.0, way.1)))
            .collect();
        let mut add = |what, cube: Cube| {
            // What the run could have led to isn't another cube.
            if !it.known.contains(&cube) {
                others.push((what, World { cube: Some(cube), up, front, ..World::default() }));
            }
        };
        add("another cube", scrambled(&mut noise));
        for face in Face::ALL.into_iter().filter(|face| !(it.sides.contains(face) && it.is_halfway(*face))) {
            for amount in [Amount::Cw, Amount::Ccw] {
                add("a quarter turn by hand", cube.turned([Turn::new(face, amount)]));
            }
            add("a half turn by hand", cube.turned([Turn::new(face, Amount::Half)]));
        }
        if resting {
            // As little as turning by hand can change. Beside a turning side, too few of these can be seen.
            for text in ["R2 U R U R' U' R' U' R' U R'", "F2 D F D F' D' F' D' F' D F'"] {
                let turns = twist_cube::notation::parse(text).unwrap().turns;
                add("three edges by hand", cube.turned(turns));
            }
        }
        for (what, there) in others {
            let world = World { cube: there.cube, up: there.up, front: there.front, ..it.world.clone() };
            let found = it.look(&world, kind, &mut noise);
            let [all, unclear, wrong] = tally.entry(what).or_default();
            *all += 1;
            *unclear += u32::from(found.is_none());
            if let Some(Recognized::This(which)) = found {
                println!("{kind:?}, cube {n}, {}: {what}, but taken for {which}", it.at_text());
                *wrong += 1;
            }
        }
    }
    for (what, [all, unclear, wrong]) in &tally {
        println!("{what}: {wrong} of {all} taken for the remembered one, {unclear} unclear");
    }
    assert!(tally.values().all(|[_, _, wrong]| *wrong == 0));
}

/// The turning side itself was turned halfway round by hand. Only its own stickers show that, and some of them may look
/// the same either way.
fn taken_for_unturned(kind: Kind, noise: &mut Noise) -> Option<bool> {
    let it = Left::anywhere(kind, noise);
    let side = it.sides[0];
    let turned = it.known[1].turned([Turn::new(side, Amount::Half)]);
    let world = World { cube: Some(turned), ..it.world.clone() };
    // Halfway, the turn could have gone on to there.
    let apart = !it.is_halfway(side) && it.world.turning[side.motor()].abs() > 3.0;
    apart.then(|| matches!(it.look(&world, kind, noise), Some(Recognized::This(_))))
}

/// Of this front side, one sticker in view is all that differs.
#[test]
fn a_single_sticker_on_the_turning_side_is_enough() {
    assert_eq!(taken_for_unturned(KINDS[2], &mut Noise::new(286 * 1_000_003 + 28)), Some(false));
}

#[test]
#[ignore = "takes minutes: cargo test -p twist-sim --lib -- --ignored --nocapture many_turning_sides"]
fn many_turning_sides_that_were_turned_by_hand_are_noticed() {
    let looks: Vec<bool> =
        many(100).filter_map(|(kind, _, mut noise)| taken_for_unturned(kind, &mut noise)).collect();
    let wrong = looks.iter().filter(|wrong| **wrong).count();
    println!("{wrong} of {} taken for the remembered one", looks.len());
    // A side that looks the same either way can't show it.
    assert!(wrong * 50 <= looks.len());
}

#[test]
fn a_cube_in_the_middle_of_a_turn_is_told_from_others() {
    others_are_told_apart((0..2).map(|n| (Kind::DEMO, n, Noise::new(5 + n))));
}

#[test]
#[ignore = "takes minutes: cargo test -p twist-sim --lib -- --ignored --nocapture many_cubes_in_the_middle"]
fn many_cubes_in_the_middle_of_a_turn_are_told_from_others() {
    others_are_told_apart(many(10));
}
