//! The image format property: what the camera records, one file or two.
//!
//! A count of one or two, then for each file its own length (always
//! 16), its kind, its size, and its compression.
//!
//! The layout follows `ptp_unpack_EOS_ImageFormat` in libgphoto2's
//! `ptp-pack.c`
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2004 Mariusz Woloszyn,
//! 2003-2019 Marcus Meissner, 2006-2008 Linus Walleij, 2007 Tero
//! Saarni, and 2009-2024 Axel Waggershauser. The reading code is ours.

use std::fmt;

use crate::Result;
use crate::wire::Reader;

const JPEG: u32 = 1;
const RAW: u32 = 6;
const LENGTH: u32 = 16;

/// Compression 3 on a raw file: Canon's C-RAW.
const COMPACT: u32 = 3;
/// Compression 4: the plain raw.
const LOSSLESS: u32 = 4;

/// One file of a shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct File {
    pub kind: u32,
    pub size: u32,
    pub compression: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageFormat(pub Vec<File>);

/// The raw a shot should carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raw {
    Plain,
    Compact,
}

impl ImageFormat {
    pub fn read(r: &mut Reader<'_>) -> Result<ImageFormat> {
        let count = r.u32()?;
        if !(1..=2).contains(&count) {
            return Err(r.malformed());
        }
        let files = (0..count).map(|_| {
            if r.u32()? != LENGTH {
                return Err(r.malformed());
            }
            Ok(File {
                kind: r.u32()?,
                size: r.u32()?,
                compression: r.u32()?,
            })
        });
        Ok(ImageFormat(files.collect::<Result<_>>()?))
    }

    pub fn write(&self) -> Vec<u8> {
        let mut words = vec![self.0.len() as u32];
        for f in &self.0 {
            words.extend([LENGTH, f.kind, f.size, f.compression]);
        }
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    pub fn has_raw(&self) -> bool {
        self.0.iter().any(|f| f.kind == RAW)
    }

    /// Whether this is that raw at full size and nothing beside it.
    pub fn is_only(&self, raw: Raw) -> bool {
        let compression = match raw {
            Raw::Plain => LOSSLESS,
            Raw::Compact => COMPACT,
        };
        self.0
            == [File {
                kind: RAW,
                size: 0,
                compression,
            }]
    }
}

impl fmt::Display for ImageFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, file) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(" + ")?;
            }
            match (file.kind, file.size, file.compression) {
                (RAW, 0, LOSSLESS) => f.write_str("RAW")?,
                (RAW, 0, COMPACT) => f.write_str("C-RAW")?,
                (RAW, size, c) => write!(f, "raw (size {size}, compression {c})")?,
                (JPEG, size, c) => write!(f, "JPEG (size {size}, compression {c})")?,
                (kind, size, c) => write!(f, "kind {kind} (size {size}, compression {c})")?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::build::words;

    #[test]
    fn a_format_is_read_and_written_back() {
        let two = words(&[2, 16, 6, 0, 3, 16, 1, 0xE, 2]);
        let format = ImageFormat::read(&mut Reader::new(&two, "test")).unwrap();
        assert_eq!(format.to_string(), "C-RAW + JPEG (size 14, compression 2)");
        assert!(format.has_raw() && !format.is_only(Raw::Compact));
        assert_eq!(format.write(), two);

        let one = words(&[1, 16, 6, 0, 4]);
        let format = ImageFormat::read(&mut Reader::new(&one, "test")).unwrap();
        assert!(format.is_only(Raw::Plain));
    }

    #[test]
    fn a_count_or_length_out_of_range_is_refused() {
        for bad in [
            words(&[0]),
            words(&[3, 16, 6, 0, 4]),
            words(&[1, 12, 6, 0]),
            words(&[2, 16, 6, 0, 4]),
        ] {
            assert!(ImageFormat::read(&mut Reader::new(&bad, "test")).is_err());
        }
    }
}
