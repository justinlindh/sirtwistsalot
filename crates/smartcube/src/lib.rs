//! Smart cubes: finding them, and understanding what they say.
//!
//! The way up from the air: a [`radio::Radio`] finds cubes and carries packets. [`packet`] knows what is in
//! them. A [`session::Session`] turns the packets of one connection into turns without gaps, and
//! [`belief::Difference`] corrects a cube that is wrong about where it started. [`keeper`] looks after the
//! connections, and [`events`] is what the rest of the program hears.
//!
//! The packets of GAN's cubes follow gan-web-bluetooth, smartcube-web-bluetooth and gan-sdk-ts. Their
//! notices are in the folder `licenses`.

pub mod belief;
#[cfg(all(feature = "bluez", target_os = "linux"))]
pub mod bluez;
mod cipher;
pub mod events;
pub mod keeper;
pub mod packet;
mod pieces;
pub mod pretend;
pub mod radio;
pub mod session;

use std::fmt;
use std::str::FromStr;

pub use cipher::Cipher;
use serde::{Deserialize, Serialize};

/// A cube's Bluetooth address, which is also part of its key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Address(pub [u8; 6]);

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{g:02X}")
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("a Bluetooth address looks like 01:23:45:67:89:AB")]
pub struct BadAddress;

impl FromStr for Address {
    type Err = BadAddress;

    fn from_str(s: &str) -> Result<Self, BadAddress> {
        let mut out = [0; 6];
        let mut parts = s.split(':');
        for byte in &mut out {
            let part = parts.next().filter(|p| p.len() == 2).ok_or(BadAddress)?;
            *byte = u8::from_str_radix(part, 16).map_err(|_| BadAddress)?;
        }
        if parts.next().is_some() { Err(BadAddress) } else { Ok(Address(out)) }
    }
}

impl TryFrom<String> for Address {
    type Error = BadAddress;

    fn try_from(s: String) -> Result<Self, BadAddress> {
        s.parse()
    }
}

impl From<Address> for String {
    fn from(a: Address) -> String {
        a.to_string()
    }
}

/// What people call the cube that has this Bluetooth name.
pub fn model(name: &str) -> &'static str {
    // The longer names come first, since some begin like others.
    const MODELS: [(&str, &str); 12] = [
        ("GANic4", "GAN i Carry 4"),
        ("GANic2", "GAN i Carry 2"),
        ("GANicE", "GAN i Carry E"),
        ("GANicS", "GAN i Carry S"),
        ("GANic", "GAN i Carry"),
        ("GANi3", "GAN i3"),
        ("GANi4", "GAN i4"),
        ("GAN12", "GAN12 ui"),
        ("GAN13", "GAN13 ui"),
        ("GAN14", "GAN14 ui"),
        ("GAN16", "GAN16 ui"),
        ("GAN", "GAN smart cube"),
    ];
    MODELS.iter().find(|(start, _)| name.starts_with(start)).map_or("Smart cube", |(_, model)| model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_round_trip_as_text() {
        let a: Address = "AB:12:34:00:DE:EF".parse().unwrap();
        assert_eq!(a, Address([0xAB, 0x12, 0x34, 0x00, 0xDE, 0xEF]));
        assert_eq!(a.to_string(), "AB:12:34:00:DE:EF");
        for bad in ["", "AB:12:34:00:DE", "AB:12:34:00:DE:EF:01", "AB:12:34:00:DE:G0", "AB1:2:34:00:DE:EF"] {
            assert_eq!(bad.parse::<Address>(), Err(BadAddress), "{bad}");
        }
    }

    #[test]
    fn names_tell_the_model() {
        assert_eq!(model("GANi3XXX"), "GAN i3");
        assert_eq!(model("GANic4_1A2B"), "GAN i Carry 4");
        assert_eq!(model("GANicXXX"), "GAN i Carry");
        assert_eq!(model("GAN-1234"), "GAN smart cube");
    }
}
