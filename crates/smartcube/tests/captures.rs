//! What real cubes sent, recorded by the people behind smartcube-web-bluetooth.

use twist_cube::Cube;
use twist_smartcube::packet::{Generation, Said};
use twist_smartcube::session::{Report, Session, Turned};
use twist_smartcube::{Address, Cipher};

struct Capture {
    address: Address,
    generation: Generation,
    turns: Vec<String>,
    /// Each with its time in milliseconds.
    packets: Vec<(u64, Vec<u8>)>,
}

fn load(text: &str) -> Capture {
    let value = |key: &str| {
        let line = text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(' '));
        line.unwrap_or_else(|| panic!("no {key}"))
    };
    let bytes = |hex: &str| {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    };
    let packets = text.lines().filter(|l| l.starts_with(|c: char| c.is_ascii_digit()));
    Capture {
        address: value("address").parse().unwrap(),
        generation: if value("generation") == "2" { Generation::Two } else { Generation::Four },
        turns: value("turns").split(' ').map(Into::into).collect(),
        packets: packets
            .map(|l| {
                let (at, hex) = l.split_once(' ').unwrap();
                (at.parse().unwrap(), bytes(hex))
            })
            .collect(),
    }
}

const CAPTURES: [(&str, &str); 4] = [
    ("i Carry", include_str!("captures/i-carry.txt")),
    ("12 ui", include_str!("captures/12ui.txt")),
    ("i4", include_str!("captures/i4.txt")),
    ("16 ui", include_str!("captures/16ui.txt")),
];

/// Hands over the packets, but first how the cube was at the beginning, which the recordings only ask for at
/// their end. `lose` says which packets get lost.
fn replay(capture: &Capture, addresses: &[Address], lose: impl Fn(usize) -> bool) -> Vec<Report> {
    let began = capture.packets[0].0;
    let mut session = Session::new(capture.generation, addresses, 0);
    let cipher = Cipher::new(capture.address);
    let mut reports = Vec::new();
    for (i, (at, packet)) in capture.packets.iter().enumerate() {
        if !lose(i) {
            session.receive(packet, at - began);
        }
        reports.extend(session.reports());
        if i == 0 {
            let counter = first_counter(capture);
            let start = Said::State { counter: counter.into(), cube: Cube::solved() };
            let packet = cipher.encrypt(&capture.generation.say(&start)).unwrap();
            session.receive(&packet, at - began);
        }
    }
    reports
}

/// The cube's counter before its first turn.
fn first_counter(capture: &Capture) -> u8 {
    let cipher = Cipher::new(capture.address);
    let mut first = None;
    for (_, packet) in &capture.packets {
        for said in capture.generation.read(&cipher.decrypt(packet).unwrap()).unwrap() {
            if let Said::Recent { counter, .. } | Said::Turned { counter, .. } = said {
                first = first.or(Some(counter.wrapping_sub(1)));
            }
        }
    }
    first.unwrap()
}

fn turns(reports: &[Report]) -> Vec<Turned> {
    reports.iter().filter_map(|r| if let Report::Turned(t) = r { Some(*t) } else { None }).collect()
}

#[test]
fn every_packet_can_be_read() {
    for (name, text) in CAPTURES {
        let capture = load(text);
        let cipher = Cipher::new(capture.address);
        for (at, packet) in &capture.packets {
            let plain = cipher.decrypt(packet).unwrap();
            assert!(capture.generation.read(&plain).is_some(), "{name} at {at}: {plain:02X?}");
        }
    }
}

#[test]
fn every_turn_arrives_once_and_in_order() {
    for (name, text) in CAPTURES {
        let capture = load(text);
        let reports = replay(&capture, &[capture.address], |_| false);
        let turned = turns(&reports);
        let names: Vec<String> = turned.iter().map(|t| t.turn.to_string()).collect();
        assert_eq!(names, capture.turns, "{name}");
        assert!(turned.iter().all(|t| t.unsure == 0), "{name}");
        assert!(turned.windows(2).all(|w| w[0].clock < w[1].clock), "{name}");
        // Such as the 30 turns of two T permutations, which cancel out.
        assert!(turned.last().unwrap().cube.is_solved(), "{name}");
        assert!(!reports.contains(&Report::Unreadable));
    }
}

#[test]
fn the_cubes_clock_fits_ours() {
    for (name, text) in CAPTURES {
        let capture = load(text);
        let turned = turns(&replay(&capture, &[capture.address], |_| false));
        let (first, last) = (turned[0].clock, turned.last().unwrap().clock);
        let ours = capture.packets.last().unwrap().0 - capture.packets[0].0;
        assert!(last - first > 1000 && last - first < ours, "{name}: {} of {ours}", last - first);
    }
}

#[test]
fn the_right_address_is_found_among_two() {
    for (name, text) in CAPTURES {
        let capture = load(text);
        if capture.packets.len() < 100 {
            continue;
        }
        let wrong = Address([1, 2, 3, 4, 5, 6]);
        let mut session = Session::new(capture.generation, &[wrong, capture.address], 0);
        for (at, packet) in &capture.packets {
            session.receive(packet, at - capture.packets[0].0);
        }
        // It only gets this far with the right key.
        assert!(session.reports().iter().any(|r| matches!(r, Report::Battery(_) | Report::Is(_))), "{name}");
    }
}

#[test]
fn a_wrong_address_is_noticed() {
    for (name, text) in CAPTURES {
        let capture = load(text);
        let reports = replay(&capture, &[Address([1, 2, 3, 4, 5, 6])], |_| false);
        assert_eq!(turns(&reports), [], "{name}");
        assert!(reports.contains(&Report::Unreadable), "{name}");
    }
}

#[test]
fn lost_packets_leave_no_gap_where_the_cube_repeats_its_turns() {
    for (name, text) in &CAPTURES[..2] {
        let capture = load(text);
        let cipher = Cipher::new(capture.address);
        let tells = |packet: &[u8]| {
            let said = capture.generation.read(&cipher.decrypt(packet).unwrap()).unwrap();
            matches!(said.first(), Some(Said::Recent { .. }))
        };
        let telling: Vec<usize> =
            (0..capture.packets.len()).filter(|i| tells(&capture.packets[*i].1)).collect();
        // Two out of three, but not the last one, since nothing comes after it here.
        let lost: Vec<usize> = telling
            .iter()
            .enumerate()
            .filter(|(n, i)| n % 3 != 0 && telling.last() != Some(i))
            .map(|(_, i)| *i)
            .collect();
        assert!(lost.len() > 10, "{name}");
        let whole = turns(&replay(&capture, &[capture.address], |_| false));
        let mended = turns(&replay(&capture, &[capture.address], |i| lost.contains(&i)));
        assert_eq!(mended.len(), whole.len(), "{name}");
        for (a, b) in whole.iter().zip(&mended) {
            assert_eq!((a.turn, a.cube), (b.turn, b.cube), "{name}");
        }
        let spans = |t: &[Turned]| t.last().unwrap().clock - t[1].clock;
        assert!(spans(&whole).abs_diff(spans(&mended)) <= 1, "{name}");
    }
}
