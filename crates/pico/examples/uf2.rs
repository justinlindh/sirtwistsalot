//! Turns a program for the Pico 2 into the file that is dropped onto the Pico's own USB drive.
//!
//! `cargo run -p twist-pico --example uf2 -- program.elf program.uf2`

use std::error::Error;

const FLASH: std::ops::Range<u32> = 0x1000_0000..0x1100_0000;
/// Arm programs for the RP2350.
const FAMILY: u32 = 0xe48b_ff59;
const HAS_FAMILY: u32 = 0x2000;
const PAGE: usize = 256;

fn main() -> Result<(), Box<dyn Error>> {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = &paths[..] else { return Err("Give the program and the file to write.".into()) };
    let pages = pages(&std::fs::read(from)?).ok_or("That isn't a 32-bit ELF file for the Pico.")?;
    std::fs::write(to, uf2(&pages))?;
    println!("{to}: {} KB of flash", pages.len() * PAGE / 1024);
    Ok(())
}

/// All of flash that the program uses, page by page.
fn pages(elf: &[u8]) -> Option<Vec<(u32, [u8; PAGE])>> {
    let half = |at: usize| Some(u16::from_le_bytes(elf.get(at..at + 2)?.try_into().ok()?));
    let word = |at: usize| Some(u32::from_le_bytes(elf.get(at..at + 4)?.try_into().ok()?));
    if elf.get(..6)? != b"\x7fELF\x01\x01" {
        return None;
    }
    let (table, size, count) = (word(28)? as usize, usize::from(half(42)?), usize::from(half(44)?));
    let mut pages = std::collections::BTreeMap::new();
    for part in (0..count).map(|i| table + i * size) {
        let (kind, from, address, length) =
            (word(part)?, word(part + 4)?, word(part + 12)?, word(part + 16)?);
        if kind != 1 || length == 0 {
            continue;
        }
        if !FLASH.contains(&address) {
            return None;
        }
        for i in 0..length {
            let at = address + i;
            let page = pages.entry(at & !(PAGE as u32 - 1)).or_insert([0xff; PAGE]);
            page[at as usize % PAGE] = *elf.get((from + i) as usize)?;
        }
    }
    (!pages.is_empty()).then(|| pages.into_iter().collect())
}

fn uf2(pages: &[(u32, [u8; PAGE])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, (address, page)) in pages.iter().enumerate() {
        let head = [
            0x0a32_4655,
            0x9e5d_5157,
            HAS_FAMILY,
            *address,
            PAGE as u32,
            i as u32,
            pages.len() as u32,
            FAMILY,
        ];
        head.iter().for_each(|w| out.extend(w.to_le_bytes()));
        out.extend(page);
        out.resize(i * 512 + 508, 0);
        out.extend(0x0ab1_6f30u32.to_le_bytes());
    }
    out
}
