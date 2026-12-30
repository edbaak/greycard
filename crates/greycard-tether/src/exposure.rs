//! Exposure numbers as Nikon and Sony write them, and their names.
//!
//! Both pack a shutter speed as a fraction, the numerator in the high
//! 16 bits, and an aperture in hundredths. That, and that Sony writes
//! whole seconds as tenths, follows libgphoto2's `config.c`
//! (`_get_Nikon_ShutterSpeed`, `_get_Sony_ShutterSpeed`, and
//! `_get_FNumber`)
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2003-2024 Marcus Meissner. The
//! code is ours.

use std::cmp::Ordering;

/// A positive fraction.
#[derive(Clone, Copy, Debug)]
pub struct Ratio {
    pub over: u64,
    pub under: u64,
}

impl Ratio {
    /// A camera's packed shutter speed. None where either half is zero.
    pub fn packed(value: i64) -> Option<Ratio> {
        let value = u32::try_from(value).ok()?;
        let (over, under) = (u64::from(value >> 16), u64::from(value & 0xFFFF));
        (over != 0 && under != 0).then_some(Ratio { over, under })
    }

    /// `1/250`, `30`, `0.5`, or `1/1.3`.
    pub fn parse(text: &str) -> Option<Ratio> {
        let (over, under) = text.split_once('/').unwrap_or((text, "1"));
        let (a, b) = (decimal(over)?, decimal(under)?);
        let ratio = Ratio {
            over: a.over * b.under,
            under: a.under * b.over,
        };
        (ratio.over != 0 && ratio.under != 0).then_some(ratio)
    }

    pub fn compare(self, other: Ratio) -> Ordering {
        // Six digits and three decimals at most on each side, so this
        // does not overflow 128 bits.
        let cross = |a: Ratio, b: Ratio| u128::from(a.over) * u128::from(b.under);
        cross(self, other).cmp(&cross(other, self))
    }
}

/// A plain decimal of six digits and three decimals at most.
fn decimal(text: &str) -> Option<Ratio> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || whole.len() > 6 || part.len() > 3 || !digits(whole) || !digits(part) {
        return None;
    }
    Some(Ratio {
        over: format!("{whole}{part}").parse().ok()?,
        under: 10u64.pow(part.len() as u32),
    })
}

/// A packed shutter speed's name.
pub fn shutter_name(value: i64) -> String {
    let Some(Ratio { over, under }) = Ratio::packed(value) else {
        return format!("{value:#x}");
    };
    let tenths = |n: u64| {
        if n.is_multiple_of(10) {
            (n / 10).to_string()
        } else {
            format!("{}.{}", n / 10, n % 10)
        }
    };
    match (over, under) {
        (n, 1) => n.to_string(),
        (n, 10) => tenths(n),
        (10, d) => format!("1/{}", tenths(d)),
        (n, d) => format!("{n}/{d}"),
    }
}

/// An aperture's name, from hundredths.
pub fn aperture_name(value: i64) -> String {
    let text = format!("{}.{:02}", value / 100, (value % 100).abs());
    text.trim_end_matches('0').trim_end_matches('.').into()
}

/// An aperture in hundredths, from its name.
pub fn aperture_value(name: &str) -> Option<i64> {
    let ratio = decimal(name.strip_prefix("f/").unwrap_or(name))?;
    let hundredths = ratio.over * 100;
    hundredths
        .is_multiple_of(ratio.under)
        .then(|| (hundredths / ratio.under) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shutter_speed_has_its_usual_name() {
        for (over, under, name) in [
            (30, 1, "30"),
            (300, 10, "30"),
            (25, 10, "2.5"),
            (5, 10, "0.5"),
            (10, 13, "1/1.3"),
            (1, 250, "1/250"),
            (1, 32000, "1/32000"),
        ] {
            let value = over << 16 | under;
            assert_eq!(shutter_name(value), name);
            let (asked, told) = (Ratio::parse(name).unwrap(), Ratio::packed(value).unwrap());
            assert_eq!(asked.compare(told), Ordering::Equal, "{name}");
        }
        assert_eq!(shutter_name(0), "0x0");
        assert_eq!(shutter_name(0xFFFF_FFFF_FFFF), "0xffffffffffff");
        let slower = Ratio::parse("1/30").unwrap();
        let faster = Ratio::parse("1/60").unwrap();
        assert_eq!(slower.compare(faster), Ordering::Greater);
        for bad in [
            "", "/", "1/", "1/0", "0", "-1", "1/2/3", "bulb", "1234567", "1.2345",
        ] {
            assert!(Ratio::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn an_aperture_has_its_usual_name() {
        for (value, name) in [(560, "5.6"), (1100, "11"), (95, "0.95"), (400, "4")] {
            assert_eq!(aperture_name(value), name);
            assert_eq!(aperture_value(name), Some(value));
        }
        assert_eq!(aperture_value("f/4.0"), Some(400));
        assert_eq!(aperture_value("5.625"), None);
        assert_eq!(aperture_value("wide"), None);
        // Whatever number comes, there is a name and no panic.
        aperture_name(i64::MIN);
    }
}
