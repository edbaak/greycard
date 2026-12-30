//! A property as the camera describes it: its type, whether it can be
//! set, its value, and what it may be.
//!
//! The standard has one layout and Sony another, with one byte more.
//! What only Sony does is told in [`crate::sony`].
//!
//! The layouts, and the care for a list whose count is false, follow
//! libgphoto2's `ptp-pack.c` (`ptp_unpack_DPV`, `ptp_unpack_DPD`, and
//! `ptp_unpack_Sony_DPD`)
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2004 Mariusz Woloszyn,
//! 2003-2019 Marcus Meissner, 2006-2008 Linus Walleij, 2007 Tero
//! Saarni, and 2009-2024 Axel Waggershauser. The code is ours.

use std::ops::Range;

use crate::wire::Reader;
use crate::{Error, Result};

/// The most one description may be, in bytes.
pub const DESCRIPTION: u64 = 256 << 10;

/// The longest list of values kept.
const LIST: usize = 1024;

/// What a property may be set to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Form {
    /// The camera does not say.
    #[default]
    Unsaid,
    Range {
        least: i64,
        most: i64,
        step: i64,
    },
    List(Vec<i64>),
    /// A list longer than we keep, or of something other than numbers.
    Unkept,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Property {
    pub code: u16,
    /// The standard's data type.
    pub kind: u16,
    pub writable: bool,
    /// Its value, where it is a number of 64 bits at most. Text is not
    /// kept: the owner's name is among it.
    pub now: Option<i64>,
    pub form: Form,
}

impl Property {
    /// The standard's description.
    pub fn read(data: &[u8]) -> Result<Property> {
        Ok(Property::read_with_hidden(data)?.0)
    }

    /// The standard's description, and where in it the values are that
    /// are not numbers.
    pub(crate) fn read_with_hidden(data: &[u8]) -> Result<(Property, Vec<Range<usize>>)> {
        let mut spans = Spans::new(data.len());
        let property = read(&mut Reader::new(data, "property description"), &mut spans)?;
        Ok((property, spans.found))
    }

    /// Whether the camera lets this value be set.
    pub fn takes(&self, value: i64) -> bool {
        self.writable
            && match &self.form {
                Form::Unsaid => true,
                Form::Unkept => false,
                Form::List(list) => list.contains(&value),
                Form::Range { least, most, step } => {
                    let from = i128::from(value) - i128::from(*least);
                    (least..=most).contains(&&value)
                        && (*step <= 0 || from % i128::from(*step) == 0)
                }
            }
    }

    pub fn list(&self) -> &[i64] {
        match &self.form {
            Form::List(list) => list,
            _ => &[],
        }
    }
}

/// Text: a count and UTF-16.
pub(crate) const TEXT: u16 = 0xFFFF;
/// Added to a type for a list of it.
const ARRAY: u16 = 0x4000;

/// How many bytes a number of a type takes.
fn width(kind: u16) -> Option<usize> {
    Some(match kind {
        1 | 2 => 1,
        3 | 4 => 2,
        5 | 6 => 4,
        7 | 8 => 8,
        9 | 10 => 16,
        _ => return None,
    })
}

/// A number as the bytes of a type, where it fits.
pub fn pack(kind: u16, value: i64) -> Result<Vec<u8>> {
    let packed = match kind {
        1 => i8::try_from(value).ok().map(|v| v.to_le_bytes().to_vec()),
        2 => u8::try_from(value).ok().map(|v| v.to_le_bytes().to_vec()),
        3 => i16::try_from(value).ok().map(|v| v.to_le_bytes().to_vec()),
        4 => u16::try_from(value).ok().map(|v| v.to_le_bytes().to_vec()),
        5 => i32::try_from(value).ok().map(|v| v.to_le_bytes().to_vec()),
        6 => u32::try_from(value).ok().map(|v| v.to_le_bytes().to_vec()),
        7 => Some(value.to_le_bytes().to_vec()),
        8 => u64::try_from(value).ok().map(|v| v.to_le_bytes().to_vec()),
        _ => None,
    };
    packed.ok_or_else(|| Error::Unsupported(format!("{value:#x} for a value of type {kind:#06x}")))
}

/// Where in a dataset the values are that are not numbers: the owner's
/// name, a serial number, a network's.
pub(crate) struct Spans {
    total: usize,
    pub found: Vec<Range<usize>>,
}

impl Spans {
    pub fn new(total: usize) -> Spans {
        Spans {
            total,
            found: Vec::new(),
        }
    }

    pub fn at(&self, r: &Reader<'_>) -> usize {
        self.total - r.left()
    }

    /// Neighbors become one, so many small ones cost no more than one.
    pub fn add(&mut self, span: Range<usize>) {
        match self.found.last_mut() {
            Some(last) if last.end >= span.start => last.end = last.end.max(span.end),
            _ if span.is_empty() => {}
            _ => self.found.push(span),
        }
    }
}

/// One value. None for what is not a number, which is read past.
pub(crate) fn value(r: &mut Reader<'_>, kind: u16, spans: &mut Spans) -> Result<Option<i64>> {
    let number = match kind {
        1 => i64::from(r.u8()?.cast_signed()),
        2 => i64::from(r.u8()?),
        3 => i64::from(r.u16()?.cast_signed()),
        4 => i64::from(r.u16()?),
        5 => i64::from(r.u32()?.cast_signed()),
        6 => i64::from(r.u32()?),
        7 => r.u64()?.cast_signed(),
        8 => return Ok(i64::try_from(r.u64()?).ok()),
        _ => {
            let from = spans.at(r);
            if kind == TEXT {
                let units = usize::from(r.u8()?);
                r.bytes(units * 2)?;
            } else if kind & ARRAY != 0 {
                let each = width(kind & !ARRAY).ok_or_else(|| r.malformed())?;
                let count = r.u32()? as usize;
                let bytes = count.checked_mul(each).ok_or_else(|| r.malformed())?;
                r.bytes(bytes)?;
            } else {
                // 128 bits, or a type we cannot read past.
                r.bytes(width(kind).ok_or_else(|| r.malformed())?)?;
            }
            spans.add(from..spans.at(r));
            return Ok(None);
        }
    };
    Ok(Some(number))
}

fn read(r: &mut Reader<'_>, spans: &mut Spans) -> Result<Property> {
    let (code, kind, set) = (r.u16()?, r.u16()?, r.u8()?);
    let mut property = Property {
        code,
        kind,
        writable: set == 1,
        ..Property::default()
    };
    let _default = value(r, kind, spans)?;
    // Some cameras end a text here.
    if kind == TEXT && r.left() == 0 {
        return Ok(property);
    }
    property.now = value(r, kind, spans)?;
    property.form = form(r, kind, spans)?;
    Ok(property)
}

/// The form: a flag, and what follows it.
pub(crate) fn form(r: &mut Reader<'_>, kind: u16, spans: &mut Spans) -> Result<Form> {
    if r.left() == 0 {
        return Ok(Form::Unsaid);
    }
    match r.u8()? {
        1 => {
            let ends = [
                value(r, kind, spans)?,
                value(r, kind, spans)?,
                value(r, kind, spans)?,
            ];
            Ok(match ends {
                [Some(least), Some(most), Some(step)] => Form::Range { least, most, step },
                _ => Form::Unkept,
            })
        }
        2 => list(r, kind, spans),
        _ => Ok(Form::Unsaid),
    }
}

/// A count and that many values. A camera is known that writes the
/// count wrong, so a list may also end where the data does. What was
/// read for it may then be something else, so none of it is shown.
pub(crate) fn list(r: &mut Reader<'_>, kind: u16, spans: &mut Spans) -> Result<Form> {
    let count = usize::from(r.u16()?);
    let from = spans.at(r);
    let mut kept = Some(Vec::new());
    for at in 0..count {
        match value(r, kind, spans) {
            Ok(Some(number)) if at < LIST => {
                if let Some(list) = &mut kept {
                    list.push(number);
                }
            }
            Ok(_) => kept = None,
            Err(e) if at == 0 => return Err(e),
            Err(_) => {
                r.bytes(r.left())?;
                spans.add(from..spans.at(r));
                break;
            }
        }
    }
    Ok(kept.map_or(Form::Unkept, Form::List))
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::{TEXT, pack};
    use crate::wire::build;

    /// A standard description, field by field.
    pub fn description(code: u16, kind: u16, set: u8, now: i64, form: &[u8]) -> Vec<u8> {
        let mut out = code.to_le_bytes().to_vec();
        out.extend(kind.to_le_bytes());
        out.push(set);
        out.extend(pack(kind, 0).unwrap());
        out.extend(pack(kind, now).unwrap());
        out.extend(form);
        out
    }

    pub fn listed(kind: u16, values: &[i64]) -> Vec<u8> {
        let mut out = vec![2];
        out.extend(counted(kind, values));
        out
    }

    pub fn counted(kind: u16, values: &[i64]) -> Vec<u8> {
        let mut out = (values.len() as u16).to_le_bytes().to_vec();
        out.extend(values.iter().flat_map(|&v| pack(kind, v).unwrap()));
        out
    }

    pub fn ranged(kind: u16, ends: [i64; 3]) -> Vec<u8> {
        let mut out = vec![1];
        out.extend(ends.iter().flat_map(|&v| pack(kind, v).unwrap()));
        out
    }

    pub fn text(code: u16, now: &str) -> Vec<u8> {
        let mut out = code.to_le_bytes().to_vec();
        out.extend(TEXT.to_le_bytes());
        out.push(1);
        out.extend(build::string(""));
        out.extend(build::string(now));
        out.push(0);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::wire::noise::feed;

    #[test]
    fn a_description_is_read_with_its_list_or_its_range() {
        let iso = description(0x500F, 4, 1, 400, &listed(4, &[100, 200, 400]));
        let iso = Property::read(&iso).unwrap();
        assert_eq!((iso.code, iso.kind, iso.now), (0x500F, 4, Some(400)));
        assert_eq!(iso.list(), [100, 200, 400]);
        assert!(iso.takes(200) && !iso.takes(300));

        let ranged = description(0x5010, 3, 1, -300, &ranged(3, [-3000, 3000, 100]));
        let ranged = Property::read(&ranged).unwrap();
        assert_eq!(ranged.now, Some(-300));
        assert!(ranged.takes(-3000) && ranged.takes(100));
        assert!(!ranged.takes(50) && !ranged.takes(3100));

        let fixed = description(0x500E, 4, 0, 1, &listed(4, &[1, 2]));
        assert!(!Property::read(&fixed).unwrap().takes(2));
    }

    #[test]
    fn text_is_read_past_and_not_kept() {
        let bytes = text(0xD072, "A Name");
        let property = Property::read(&bytes).unwrap();
        assert_eq!((property.now, property.form), (None, Form::Unsaid));
        // Ended after the first of its two texts.
        assert!(Property::read(&bytes[..6]).is_ok());
        let mut spans = Spans::new(bytes.len());
        super::read(&mut Reader::new(&bytes, "test"), &mut spans).unwrap();
        // All but the code, the type, the flag, and the form.
        assert_eq!(spans.found.len(), 1);
        assert_eq!(spans.found[0], 5..bytes.len() - 1);
    }

    #[test]
    fn a_false_count_ends_with_the_data_and_a_long_list_is_not_kept() {
        let mut bytes = description(0x500F, 4, 1, 400, &listed(4, &[100, 200]));
        let count = bytes.len() - 6;
        bytes[count..count + 2].copy_from_slice(&[0xFF, 0xFF]);
        assert_eq!(Property::read(&bytes).unwrap().list(), [100, 200]);

        let many = vec![7; LIST + 1];
        let long = Property::read(&description(1, 4, 1, 7, &listed(4, &many))).unwrap();
        assert_eq!(long.form, Form::Unkept);
        assert!(!long.takes(7));
    }

    #[test]
    fn a_number_is_packed_only_where_it_fits() {
        assert_eq!(pack(4, 400).unwrap(), [0x90, 1]);
        assert_eq!(pack(1, -1).unwrap(), [0xFF]);
        for (kind, value) in [(2, 256), (4, -1), (6, 1 << 32), (TEXT, 1), (0x4002, 1)] {
            assert!(pack(kind, value).is_err(), "{kind:x}");
        }
    }

    #[test]
    fn spoiled_descriptions_are_errors_and_not_panics() {
        let goods = [
            description(0x500F, 4, 1, 400, &listed(4, &[100, 200, 400])),
            description(0x5010, 3, 1, -300, &ranged(3, [-3000, 3000, 100])),
            text(0xD072, "A Name"),
            [
                &[0, 0xD2, 2, 0x40, 0, 2, 0, 0, 0, 1, 2, 0, 0, 0, 0][..],
                &[2, 0, 0],
            ]
            .concat(),
        ];
        for good in goods {
            feed(&good, |bytes| {
                if let Ok(property) = Property::read(bytes) {
                    assert!(property.list().len() <= bytes.len());
                    property.takes(i64::MIN);
                    property.takes(i64::MAX);
                }
            });
        }
    }
}
