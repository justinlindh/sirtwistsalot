//! Pictures as JPEG, for the web page and for the history.

use jpeg_encoder::{ColorType, Encoder, EncodingError};
use twist_vision::{Picture, Shots};

#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Short,
    Long,
    /// Both exposures in one picture that's neither too dark nor too bright.
    Merged,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Short => "short",
            Kind::Long => "long",
            Kind::Merged => "merged",
        }
    }
}

const QUALITY: u8 = 85;
/// Above this a channel is probably clipped.
const CLIPPED: u8 = 250;

pub fn jpeg(shots: &Shots, kind: Kind) -> Result<Vec<u8>, EncodingError> {
    match kind {
        Kind::Short => encode(&shots.short),
        Kind::Long => encode(&shots.long),
        Kind::Merged => encode(&merge(shots)),
    }
}

fn encode(picture: &Picture) -> Result<Vec<u8>, EncodingError> {
    let mut out = Vec::new();
    let (width, height) = (picture.width as u16, picture.height as u16);
    Encoder::new(&mut out, QUALITY).encode(&picture.rgb, width, height, ColorType::Rgb)?;
    Ok(out)
}

/// Takes each pixel from the long exposure, and moves to the short one where the long one is
/// close to clipping.
fn merge(shots: &Shots) -> Picture {
    let (short, long) = (&shots.short.rgb, &shots.long.rgb);
    let start = CLIPPED - 70;
    let rgb: Vec<u8> = long
        .as_chunks::<3>()
        .0
        .iter()
        .zip(short.as_chunks::<3>().0)
        .flat_map(|(l, s)| {
            let brightest = l.iter().copied().max().unwrap_or(0);
            let part = u16::from(brightest.clamp(start, CLIPPED) - start);
            let range = u16::from(CLIPPED - start);
            [0, 1, 2].map(|i| ((u16::from(l[i]) * (range - part) + u16::from(s[i]) * part) / range) as u8)
        })
        .collect();
    Picture { width: shots.long.width, height: shots.long.height, rgb: rgb.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merging_avoids_clipped_pixels() {
        let picture = |rgb: [u8; 6]| Picture { width: 2, height: 1, rgb: rgb.into() };
        let shots =
            Shots { short: picture([5, 5, 5, 120, 90, 60]), long: picture([40, 50, 60, 255, 255, 200]) };
        assert_eq!(*merge(&shots).rgb, [40, 50, 60, 120, 90, 60]);
        assert!(jpeg(&shots, Kind::Merged).unwrap().starts_with(&[0xFF, 0xD8]));
    }
}
