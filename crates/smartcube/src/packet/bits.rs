//! Numbers that don't begin or end with a byte. The highest bit comes first.

pub struct Bits<'a>(pub &'a [u8]);

impl Bits<'_> {
    /// `None` beyond the end.
    pub fn get(&self, at: usize, count: usize) -> Option<u32> {
        (at..at + count).try_fold(0, |out, i| {
            let byte = self.0.get(i / 8)?;
            Some(out << 1 | u32::from(byte >> (7 - i % 8) & 1))
        })
    }

    pub fn small(&self, at: usize, count: usize) -> Option<u8> {
        self.get(at, count).map(|v| v as u8)
    }

    /// The highest bit is the sign, and the rest a fraction.
    pub fn fraction(&self, at: usize) -> Option<f32> {
        let raw = self.get(at, 16)?;
        let size = (raw & 0x7FFF) as f32 / 32767.0;
        Some(if raw & 0x8000 == 0 { size } else { -size })
    }
}

/// Does nothing beyond the end.
pub fn put(packet: &mut [u8], at: usize, count: usize, value: u32) {
    for i in 0..count {
        let (place, bit) = (at + i, value >> (count - 1 - i) & 1);
        if let Some(byte) = packet.get_mut(place / 8) {
            let mask = 1 << (7 - place % 8);
            *byte = if bit == 1 { *byte | mask } else { *byte & !mask };
        }
    }
}

pub fn put_fraction(packet: &mut [u8], at: usize, value: f32) {
    let size = (value.abs().min(1.0) * 32767.0).round() as u32;
    put(packet, at, 16, size | u32::from(value < 0.0) << 15);
}
