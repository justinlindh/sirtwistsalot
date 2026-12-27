use twist_cube::{Amount, Turn};
use twist_vision::{Loading, Unreadable, check_loading, learn_colors, read, tip_errors};

use super::scene::Material;
use super::sensor::Noise;
use super::*;

const SURE: f32 = 0.6;

fn closed(cube: Cube) -> World {
    World { cube: Some(cube), lid_closed: true, lever_closed: true, lights_on: true, ..World::default() }
}

fn open(cube: Option<Cube>) -> World {
    World { cube, lights_on: true, ..World::default() }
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

/// Tips a little out of square and noise that differs each time, as on a real machine.
fn read_random_cubes(count: u64, seed: u64) {
    let calibration = calibration();
    let mut noise = Noise::new(seed);
    let mut least: f32 = 1.0;
    let mut slowest = [Duration::ZERO; 2];
    for n in 0..count {
        let cube = scrambled(&mut noise);
        let mut world = closed(cube);
        loose_tips(&mut world, &mut noise, 5.0);
        let began = Instant::now();
        let frames = shoot(&world, seed + n);
        let drawn = began.elapsed();
        let reading = read(&frames, &calibration, SURE);
        slowest = [slowest[0].max(drawn), slowest[1].max(began.elapsed() - drawn)];
        assert_eq!(reading.cube, Ok(cube), "cube {n}");
        least = reading.stickers.iter().fold(least, |l, s| l.min(s.confidence));
    }
    println!("{count} cubes, least confidence {least:.3}, slowest drawing and reading {slowest:?}");
}

#[test]
fn random_cubes_are_read() {
    read_random_cubes(25, 1);
}

#[test]
#[ignore = "slow without optimization"]
fn thousand_cubes_part_1() {
    read_random_cubes(250, 10_000);
}

#[test]
#[ignore = "slow without optimization"]
fn thousand_cubes_part_2() {
    read_random_cubes(250, 20_000);
}

#[test]
#[ignore = "slow without optimization"]
fn thousand_cubes_part_3() {
    read_random_cubes(250, 30_000);
}

#[test]
#[ignore = "slow without optimization"]
fn thousand_cubes_part_4() {
    read_random_cubes(250, 40_000);
}

/// Tips a few degrees off, as they may stand while a cube is read.
fn loose_tips(world: &mut World, noise: &mut Noise, degrees: f32) {
    world.tip_error = [(); 6].map(|()| (noise.share() * 2.0 - 1.0) * degrees);
}

/// People drag the corners into place by hand, so they are never exact.
fn misplaced_corners(noise: &mut Noise, pixels: f32) -> Calibration {
    let mut corners = calibration();
    for [x, y] in corners.faces.iter_mut().flatten() {
        *x += (noise.share() * 2.0 - 1.0) * pixels / WIDTH as f32;
        *y += (noise.share() * 2.0 - 1.0) * pixels / HEIGHT as f32;
    }
    corners
}

#[test]
fn only_what_can_be_seen_is_measured() {
    let mut noise = Noise::new(17);
    let mut smallest = f32::INFINITY;
    for n in 0..6 {
        let mut world = closed(Cube::solved());
        loose_tips(&mut world, &mut noise, 5.0);
        let calibration = if n == 0 { calibration() } else { misplaced_corners(&mut noise, 3.0) };
        let reading = read(&shoot(&world, n), &calibration, SURE);
        for id in CAMERAS {
            let camera = Camera::new(id, WIDTH, HEIGHT);
            let scene = Scene::new(&world, &camera, id);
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
                        matches!(shape.material, Material::Stickers(_))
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
    println!("smallest measured area: {smallest:.0} pixels");
    assert!(smallest > 400.0, "{smallest}");
}

/// The tips are orange, so orange that isn't a sticker's must never count for one.
#[test]
fn stickers_beside_the_orange_tips_keep_their_color() {
    let mut noise = Noise::new(18);
    // The two edge stickers next to each hidden corner.
    let beside = [5, 7, 10, 14, 19, 21, 30, 34, 41, 43, 48, 52];
    let mut closest: f32 = 0.0;
    for n in 0..12 {
        // Each color in turn next to the tips, first of all orange.
        let color = [Face::L, Face::R, Face::D, Face::U, Face::F, Face::B][n as usize % 6];
        let mut paint = Cube::solved();
        beside.iter().for_each(|i| paint.0[*i] = color);
        let mut world = closed(paint);
        loose_tips(&mut world, &mut noise, 5.0);
        let corners = misplaced_corners(&mut noise, 3.0);
        let reading = read(&shoot(&world, n), &corners, SURE);
        for i in beside {
            let distances = reading.stickers[i].distances;
            let own = distances[color.index()];
            let others = Face::ALL.into_iter().filter(|f| *f != color);
            let next = others.map(|f| distances[f.index()]).fold(f32::INFINITY, f32::min);
            closest = closest.max(own / next);
            assert!(own < 0.75 * next, "{color:?} at {i}: {distances:?}");
        }
    }
    println!("closest call beside a tip: {closest:.2} of the distance to the next color");
}

/// Every sticker is red or orange, so nothing but its own color helps to name it.
#[test]
fn red_and_orange_are_told_apart() {
    let calibration = calibration();
    let mut noise = Noise::new(3);
    let mut closest: f32 = 0.0;
    for n in 0..8 {
        let paint = Cube([(); 54].map(|()| if noise.next() & 1 == 0 { Face::R } else { Face::L }));
        let mut world = closed(paint);
        loose_tips(&mut world, &mut noise, 5.0);
        let reading = read(&shoot(&world, n), &calibration, SURE);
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
    println!("closest call: {closest:.2} of the distance to the next color");
    assert!(closest < 0.75, "{closest}");
}

#[test]
fn both_exposures_are_needed() {
    let calibration = calibration();
    let cube = scrambled(&mut Noise::new(4));
    let frames = shoot(&closed(cube), 4);
    assert_eq!(read(&frames, &calibration, SURE).cube, Ok(cube));
    let mut short = frames.clone();
    short.top.long = short.top.short.clone();
    short.lower.long = short.lower.short.clone();
    assert!(read(&short, &calibration, SURE).cube.is_err());
    let mut long = frames;
    long.top.short = long.top.long.clone();
    long.lower.short = long.lower.long.clone();
    assert!(read(&long, &calibration, SURE).cube.is_err());
}

#[test]
fn less_light_never_gives_a_wrong_cube() {
    let calibration = calibration();
    let mut noise = Noise::new(5);
    let mut refused = 0;
    for n in 0..24 {
        let cube = scrambled(&mut noise);
        let mut config = default_config();
        // Shorter exposures look the same as less light.
        let less = 1.25f32.powi(n);
        config.short_us = (config.short_us as f32 / less) as u32;
        config.long_us = (config.long_us as f32 / less) as u32;
        match read(&draw(&closed(cube), &config, n as u64), &calibration, SURE).cube {
            Ok(found) => assert_eq!(found, cube, "{less}"),
            Err(problem) => {
                refused += 1;
                assert!(matches!(problem, Unreadable::Unsure | Unreadable::TooDark), "{problem}");
            }
        }
    }
    assert!((4..20).contains(&refused), "{refused}");
}

#[test]
fn a_noisy_sensor_never_gives_a_wrong_cube() {
    let calibration = calibration();
    let mut noise = Noise::new(6);
    let mut refused = 0;
    for n in 0..16 {
        let cube = scrambled(&mut noise);
        let gain = 1.3f32.powi(n);
        let mut config = default_config();
        config.gain = gain;
        config.short_us = (config.short_us as f32 / gain) as u32;
        config.long_us = (config.long_us as f32 / gain) as u32;
        match read(&draw(&closed(cube), &config, n as u64), &calibration, SURE).cube {
            Ok(found) => assert_eq!(found, cube, "{gain}"),
            Err(_) => refused += 1,
        }
    }
    assert!(refused > 0);
}

#[test]
fn dim_or_missing_light_is_too_dark() {
    let calibration = calibration();
    let cube = scrambled(&mut Noise::new(7));
    let mut dim = closed(cube);
    dim.faults.push(MockFault::DimLights);
    assert_eq!(read(&shoot(&dim, 1), &calibration, SURE).cube, Err(Unreadable::TooDark));
    let off = World { lights_on: false, ..closed(cube) };
    let frames = shoot(&off, 1);
    assert_eq!(read(&frames, &calibration, SURE).cube, Err(Unreadable::TooDark));
    assert_eq!(tip_errors(&frames, &calibration), [None; 6]);
    assert_eq!(check_loading(&frames.top.long, &frames.lower.long, &calibration), Loading::Unclear);
}

fn misread(cubes: u64, stickers: impl Iterator<Item = usize> + Clone) -> (u32, u32) {
    let calibration = calibration();
    let mut noise = Noise::new(8);
    let (mut corrected, mut reported) = (0, 0);
    for n in 0..cubes {
        let cube = scrambled(&mut noise);
        for index in stickers.clone().filter(|i| i % 9 != 4 && !HIDDEN.contains(i)) {
            let mut world = closed(cube);
            world.faults.push(MockFault::MisreadSticker { index: index as u8 });
            match read(&shoot(&world, n), &calibration, SURE).cube {
                Ok(found) => {
                    assert_eq!(found, cube, "sticker {index}");
                    corrected += 1;
                }
                Err(_) => reported += 1,
            }
        }
    }
    println!("{corrected} corrected, {reported} reported");
    (corrected, reported)
}

#[test]
fn a_misread_sticker_is_corrected_or_reported() {
    let (corrected, reported) = misread(1, (0..54).step_by(2));
    assert!(corrected > 0 && reported > 0);
}

#[test]
#[ignore = "slow without optimization"]
fn every_misread_sticker_is_corrected_or_reported() {
    misread(12, 0..54);
}

#[test]
fn a_face_between_two_positions_never_gives_a_wrong_cube() {
    let calibration = calibration();
    let mut noise = Noise::new(9);
    for (n, face) in Face::ALL.into_iter().enumerate() {
        for degrees in [4.0, 15.0, -30.0, 45.0] {
            let cube = scrambled(&mut noise);
            let mut world = closed(cube);
            world.turning[face.motor()] = degrees;
            if let Ok(found) = read(&shoot(&world, n as u64), &calibration, SURE).cube {
                assert_eq!(found, cube, "{face:?} at {degrees}");
            }
        }
    }
}

#[test]
fn other_exposure_settings_work() {
    let calibration = calibration();
    let cube = scrambled(&mut Noise::new(10));
    for (short_us, long_us) in [(2500, 50_000), (5000, 25_000)] {
        let config = CameraConfig { short_us, long_us, ..default_config() };
        let reading = read(&draw(&closed(cube), &config, 1), &calibration, SURE);
        assert_eq!(reading.cube, Ok(cube), "{short_us} {long_us}");
    }
}

fn read_with_misplaced_corners(cubes: u64) {
    let mut noise = Noise::new(16);
    let mut worst: f32 = 0.0;
    for n in 0..cubes {
        let corners = misplaced_corners(&mut noise, 3.0);
        let learned = learn_colors(&shoot(&closed(Cube::solved()), n), &corners).unwrap();
        let cube = scrambled(&mut noise);
        let mut world = closed(cube);
        loose_tips(&mut world, &mut noise, 5.0);
        let frames = shoot(&world, n);
        assert_eq!(read(&frames, &learned, SURE).cube, Ok(cube), "{n}");
        for (found, real) in tip_errors(&frames, &learned).into_iter().zip(world.tip_error) {
            worst = worst.max((found.expect("the tip is in view") - real).abs());
        }
    }
    println!("{cubes} cubes with corners up to 3 pixels off, tips wrong by up to {worst:.1} degrees");
}

#[test]
fn slightly_wrong_corners_still_work() {
    read_with_misplaced_corners(6);
}

#[test]
#[ignore = "slow without optimization"]
fn slightly_wrong_corners_work_for_many_cubes() {
    read_with_misplaced_corners(200);
}

#[test]
fn loading_is_checked() {
    let calibration = calibration();
    let mut noise = Noise::new(11);
    let check = |world: &World, seed: u64| {
        let f = shoot(world, seed);
        let short = check_loading(&f.top.short, &f.lower.short, &calibration);
        let long = check_loading(&f.top.long, &f.lower.long, &calibration);
        // The short exposure may be too dark to tell, but must never tell something else.
        assert!(short == long || short == Loading::Unclear, "{short:?} {long:?}");
        long
    };
    for n in 0..12 {
        let cube = if n == 0 { Cube::solved() } else { scrambled(&mut noise) };
        assert_eq!(check(&open(Some(cube)), n), Loading::Right, "{n}");
        let wrong = World { loaded_wrong: true, ..open(Some(cube)) };
        assert_eq!(check(&wrong, n), Loading::Wrong { at: Face::F, found: Face::R }, "{n}");
        assert!(matches!(check(&closed(cube), n), Loading::Unclear), "the tips cover the caps");
    }
    assert_eq!(check(&open(None), 1), Loading::Empty);
    assert_eq!(check(&World { lid_closed: true, lever_closed: true, ..open(None) }, 1), Loading::Empty);
}

#[test]
fn a_wrongly_loaded_or_missing_cube_is_never_read() {
    let calibration = calibration();
    let cube = scrambled(&mut Noise::new(12));
    let wrong = World { loaded_wrong: true, ..closed(cube) };
    assert!(read(&shoot(&wrong, 1), &calibration, SURE).cube.is_err());
    let empty = World { cube: None, ..closed(cube) };
    assert_eq!(read(&shoot(&empty, 1), &calibration, SURE).cube, Err(Unreadable::Unsure));
}

/// How far off the measured angles are at most, for tips up to so many degrees out of square.
fn worst_tip_angle(degrees: f32, pictures: u64) -> f32 {
    let calibration = calibration();
    let mut noise = Noise::new(13);
    let mut worst: f32 = 0.0;
    let mut took = Duration::ZERO;
    for n in 0..pictures {
        let mut world = closed(scrambled(&mut noise));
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
    println!("tips up to {degrees} degrees off: wrong by up to {worst:.2} degrees, {each:?} per reading");
    worst
}

#[test]
fn tip_angles_are_measured() {
    assert!(worst_tip_angle(3.0, 6) < 1.0);
    assert!(worst_tip_angle(10.0, 6) < 2.5);
}

#[test]
#[ignore = "slow without optimization"]
fn many_tip_angles_are_measured() {
    assert!(worst_tip_angle(3.0, 200) < 1.5);
    assert!(worst_tip_angle(10.0, 200) < 3.0);
}

#[test]
fn a_tip_that_is_away_has_no_angle() {
    let calibration = calibration();
    let mut noise = Noise::new(14);
    for n in 0..6 {
        let world = World { lid_closed: false, ..closed(scrambled(&mut noise)) };
        let found = tip_errors(&shoot(&world, n), &calibration);
        assert_eq!(found[Face::U.motor()], None);
        assert!(found[Face::D.motor()].is_some_and(|a| a.abs() < 1.0));
    }
}

#[test]
fn colors_are_learned_only_from_a_solved_cube_in_good_light() {
    let known = calibration();
    let learn = |world: &World| learn_colors(&shoot(world, 2), &known);
    let again = learn(&closed(Cube::solved())).expect("a solved cube");
    assert!((again.exposure_ratio - 8.0).abs() < 0.3, "{}", again.exposure_ratio);
    assert!((again.brightness.iter().sum::<f32>() / 54.0 - 1.0).abs() < 1e-3);
    let mixed = scrambled(&mut Noise::new(15));
    assert_eq!(learn(&closed(mixed)).unwrap_err(), Unreadable::Unsure);
    let turned = Cube::solved().turned([Turn::new(Face::U, Amount::Cw)]);
    assert_eq!(learn(&closed(turned)).unwrap_err(), Unreadable::Unsure);
    let wrong = World { loaded_wrong: true, ..closed(Cube::solved()) };
    assert_eq!(learn(&wrong).unwrap_err(), Unreadable::Unsure);
    let off = World { lights_on: false, ..closed(Cube::solved()) };
    assert_eq!(learn(&off).unwrap_err(), Unreadable::TooDark);
}

#[tokio::test]
async fn a_read_takes_time_and_gives_full_pictures() {
    let cameras = MockCameras::new(SharedWorld::new(closed(Cube::solved())));
    let began = Instant::now();
    let frames = cameras.read().await.unwrap();
    assert!(began.elapsed() >= Duration::from_millis(100));
    for p in [&frames.top.short, &frames.top.long, &frames.lower.short, &frames.lower.long] {
        assert_eq!((p.width, p.height, p.rgb.len()), (1152, 648, 1152 * 648 * 3));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn previews_are_drawn_only_for_watchers() {
    let cameras = MockCameras::new(SharedWorld::new(closed(Cube::solved())));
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
    let world = SharedWorld::new(closed(Cube::solved()));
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
    let folder = std::env::var_os("PICTURES")
        .map_or_else(|| std::env::temp_dir().join("sirtwist-pictures"), std::path::PathBuf::from);
    std::fs::create_dir_all(&folder).unwrap();
    let save = |name: &str, frames: &ReadingFrames| {
        for (camera, shots) in [("top", &frames.top), ("lower", &frames.lower)] {
            for (exposure, p) in [("short", &shots.short), ("long", &shots.long)] {
                let path = folder.join(format!("{name}-{camera}-{exposure}.png"));
                let mut png = png::Encoder::new(std::fs::File::create(&path).unwrap(), p.width, p.height);
                png.set_color(png::ColorType::Rgb);
                png.write_header().unwrap().write_image_data(&p.rgb).unwrap();
            }
        }
        println!("{}", folder.join(name).display());
    };
    let cube = scrambled(&mut Noise::new(42));
    save("closed", &shoot(&closed(cube), 1));
    let mut turning = closed(cube);
    turning.turning[Face::F.motor()] = 30.0;
    turning.tip_error[Face::U.motor()] = 8.0;
    save("turning", &shoot(&turning, 1));
    save("loading", &shoot(&open(Some(cube)), 1));
    save("empty", &shoot(&open(None), 1));
    for (id, name) in CAMERAS.into_iter().zip(["top", "lower"]) {
        let jpeg = draw_preview(&closed(cube), id, &default_config(), 1).unwrap();
        std::fs::write(folder.join(format!("preview-{name}.jpg")), jpeg).unwrap();
    }
}
