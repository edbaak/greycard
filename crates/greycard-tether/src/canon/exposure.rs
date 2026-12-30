//! Canon's exposure numbers.
//!
//! ISO, aperture, and shutter speed are each a byte that counts eighths
//! of a stop: a full stop is 8 and the thirds between fall at 3 and 5.
//! ISO 100 is 0x48, f/1.0 is 0x08, and one second is 0x38. The names
//! below are the usual thirds, from each scale's first full stop; half
//! stops are shown as numbers.
//!
//! The zero points follow libgphoto2's `config.c`
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2003-2024 Marcus Meissner.
//! The arithmetic is ours.

/// Where the body picks the shutter speed itself, an R6 Mark II lists
/// this and no speed: seen with the aperture free and 1/125 told as the
/// value. It is on no scale, and we found no source that names it.
pub const SHUTTER_NOT_OURS: u32 = 0x1500;

/// ISO, from 50.
const ISO: (u32, &[&str]) = (
    0x40,
    &[
        "50", "64", "80", "100", "125", "160", "200", "250", "320", "400", "500", "640", "800",
        "1000", "1250", "1600", "2000", "2500", "3200", "4000", "5000", "6400", "8000", "10000",
        "12800", "16000", "20000", "25600", "32000", "40000", "51200", "64000", "80000", "102400",
        "128000", "160000", "204800",
    ],
);

/// Aperture, from f/1.0.
const APERTURE: (u32, &[&str]) = (
    0x08,
    &[
        "1.0", "1.1", "1.2", "1.4", "1.6", "1.8", "2.0", "2.2", "2.5", "2.8", "3.2", "3.5", "4.0",
        "4.5", "5.0", "5.6", "6.3", "7.1", "8.0", "9.0", "10", "11", "13", "14", "16", "18", "20",
        "22", "25", "29", "32", "36", "40", "45", "51", "57", "64",
    ],
);

/// Shutter speed in seconds, from 30.
const SHUTTER: (u32, &[&str]) = (
    0x10,
    &[
        "30", "25", "20", "15", "13", "10", "8", "6", "5", "4", "3.2", "2.5", "2", "1.6", "1.3",
        "1", "0.8", "0.6", "0.5", "0.4", "0.3", "1/4", "1/5", "1/6", "1/8", "1/10", "1/13", "1/15",
        "1/20", "1/25", "1/30", "1/40", "1/50", "1/60", "1/80", "1/100", "1/125", "1/160", "1/200",
        "1/250", "1/320", "1/400", "1/500", "1/640", "1/800", "1/1000", "1/1250", "1/1600",
        "1/2000", "1/2500", "1/3200", "1/4000", "1/5000", "1/6400", "1/8000", "1/10000", "1/12800",
        "1/16000",
    ],
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Iso,
    Aperture,
    Shutter,
}

impl Scale {
    fn table(self) -> (u32, &'static [&'static str]) {
        match self {
            Scale::Iso => ISO,
            Scale::Aperture => APERTURE,
            Scale::Shutter => SHUTTER,
        }
    }

    /// The camera's number for a name such as `400`, `5.6`, or `1/250`.
    pub fn value(self, name: &str) -> Option<u32> {
        if self == Scale::Iso && name.eq_ignore_ascii_case("auto") {
            return Some(0);
        }
        let (first, names) = self.table();
        let at = names
            .iter()
            .position(|n| *n == name || n.strip_suffix(".0").is_some_and(|whole| whole == name))?
            as u32;
        Some(first + at / 3 * 8 + [0, 3, 5][at as usize % 3])
    }

    /// The name of the camera's number, where it is a third stop we
    /// list.
    pub fn name(self, value: u32) -> Option<&'static str> {
        if self == Scale::Iso && value == 0 {
            return Some("auto");
        }
        let (first, names) = self.table();
        let steps = value.checked_sub(first)?;
        let third = [0, 3, 5].iter().position(|&t| t == steps % 8)?;
        names.get(steps as usize / 8 * 3 + third).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_numbers_have_their_names() {
        for (scale, name, value) in [
            (Scale::Iso, "auto", 0),
            (Scale::Iso, "100", 0x48),
            (Scale::Iso, "125", 0x4B),
            (Scale::Iso, "160", 0x4D),
            (Scale::Iso, "6400", 0x78),
            (Scale::Iso, "102400", 0x98),
            (Scale::Aperture, "2.8", 0x20),
            (Scale::Aperture, "5.6", 0x30),
            (Scale::Aperture, "22", 0x50),
            (Scale::Aperture, "64", 0x68),
            (Scale::Shutter, "30", 0x10),
            (Scale::Shutter, "1", 0x38),
            (Scale::Shutter, "1/60", 0x68),
            (Scale::Shutter, "1/125", 0x70),
            (Scale::Shutter, "1/200", 0x75),
            (Scale::Shutter, "1/8000", 0xA0),
            (Scale::Shutter, "1/16000", 0xA8),
        ] {
            assert_eq!(scale.value(name), Some(value), "{scale:?} {name}");
            assert_eq!(scale.name(value), Some(name), "{scale:?} {value:#x}");
        }
        assert_eq!(Scale::Aperture.value("4"), Some(0x28));
        assert_eq!(Scale::Aperture.value("3"), None);
        // A half stop, and what is off either end.
        assert_eq!(Scale::Shutter.name(0x6C), None);
        assert_eq!(Scale::Shutter.name(0x04), None);
        assert_eq!(Scale::Iso.name(u32::MAX), None);
    }
}
