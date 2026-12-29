//! How GAN's cubes encrypt their packets.

use aes::Aes128;
use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};

use crate::Address;

/// The same in every cube, and known to everybody.
const KEY: [u8; 16] =
    [0x01, 0x02, 0x42, 0x28, 0x31, 0x91, 0x16, 0x07, 0x20, 0x05, 0x18, 0x54, 0x42, 0x11, 0x12, 0x53];
const START: [u8; 16] =
    [0x11, 0x03, 0x32, 0x28, 0x21, 0x01, 0x76, 0x27, 0x20, 0x95, 0x78, 0x14, 0x32, 0x12, 0x02, 0x43];

const BLOCK: usize = 16;

/// Encrypts and decrypts the packets of one cube.
pub struct Cipher {
    aes: Aes128,
    start: [u8; BLOCK],
}

impl Cipher {
    pub fn new(address: Address) -> Self {
        let mut salt = address.0;
        salt.reverse();
        // 255 and not 256, as the cubes do it.
        let add = |base: [u8; BLOCK]| {
            let mut out = base;
            for (byte, s) in out.iter_mut().zip(salt) {
                *byte = ((u16::from(*byte) + u16::from(s)) % 255) as u8;
            }
            out
        };
        Cipher { aes: Aes128::new(&Array::from(add(KEY))), start: add(START) }
    }

    /// The first 16 bytes and the last 16 are encrypted one after the other, even where they overlap. `None`
    /// if the packet is too short.
    pub fn encrypt(&self, packet: &[u8]) -> Option<Vec<u8>> {
        let mut out = packet.to_vec();
        let last = out.len().checked_sub(BLOCK)?;
        self.block(&mut out, 0, true);
        if last > 0 {
            self.block(&mut out, last, true);
        }
        Some(out)
    }

    pub fn decrypt(&self, packet: &[u8]) -> Option<Vec<u8>> {
        let mut out = packet.to_vec();
        let last = out.len().checked_sub(BLOCK)?;
        if last > 0 {
            self.block(&mut out, last, false);
        }
        self.block(&mut out, 0, false);
        Some(out)
    }

    fn block(&self, packet: &mut [u8], at: usize, encrypt: bool) {
        let bytes = &mut packet[at..at + BLOCK];
        let mut block = Array::from(std::array::from_fn::<u8, BLOCK, _>(|i| bytes[i]));
        let mix = |block: &mut Array<u8, _>| block.iter_mut().zip(self.start).for_each(|(b, s)| *b ^= s);
        if encrypt {
            mix(&mut block);
            self.aes.encrypt_block(&mut block);
        } else {
            self.aes.decrypt_block(&mut block);
            mix(&mut block);
        }
        bytes.copy_from_slice(&block);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_in_comes_out() {
        let cipher = Cipher::new(Address([0xAB, 0x12, 0x34, 0x00, 0xDE, 0xEF]));
        for length in 16..=24u8 {
            let packet: Vec<u8> = (0..length).collect();
            let sent = cipher.encrypt(&packet).unwrap();
            assert_ne!(sent, packet);
            assert_eq!(cipher.decrypt(&sent).unwrap(), packet);
        }
    }

    #[test]
    fn another_address_makes_another_key() {
        let packet = [7; 20];
        let sent = Cipher::new(Address([1, 2, 3, 4, 5, 6])).encrypt(&packet).unwrap();
        assert_ne!(Cipher::new(Address([1, 2, 3, 4, 5, 7])).decrypt(&sent).unwrap(), packet);
    }

    #[test]
    fn short_packets_are_refused() {
        let cipher = Cipher::new(Address([0; 6]));
        assert!(cipher.decrypt(&[0; 15]).is_none());
        assert!(cipher.encrypt(&[]).is_none());
    }
}
