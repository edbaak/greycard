//! Sony's descriptions of its properties: all of them in one answer.
//!
//! Each is the standard's with one byte more, whether it can be set at
//! the moment. The newest bodies put a second list after the first, and
//! nothing says so but the number that follows: a count is below 0x200
//! and a property's code is not.
//!
//! The layout, the second list, and which of the flags to believe
//! follow libgphoto2's `ptp-pack.c` (`ptp_unpack_Sony_DPD`) and
//! `ptp.c` (`ptp_sony_getalldevicepropdesc`)
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2004 Mariusz Woloszyn,
//! 2003-2024 Marcus Meissner, 2006-2008 Linus Walleij, 2007 Tero
//! Saarni, and 2009-2024 Axel Waggershauser. The code is ours.

use std::ops::Range;

use super::Protocol;
use crate::Result;
use crate::codes::property as common;
use crate::props::{self, Form, Property, Spans};
use crate::wire::Reader;

/// The most properties read from one answer.
const MOST: usize = 2048;

/// The codes the older protocol lets be set though it says "for show".
const SET_THOUGH_SHOWN: [u16; 2] = [common::FOCUS_MODE, 0x500B];
/// And the flash mode, whatever it says.
const SET_ALWAYS: u16 = 0x500C;

/// Below this a number is a count and not a property's code.
const COUNTS: u16 = 0x200;

/// One description, and where it lies in the answer.
pub(crate) struct Described {
    pub at: Range<usize>,
    /// Where in the answer its values are not numbers.
    pub hidden: Vec<Range<usize>>,
    pub property: Property,
}

/// Every description of an answer, in turn. An error is of the one at
/// the offset with it, and ends the reading.
pub(crate) fn each(
    data: &[u8],
    protocol: Protocol,
    mut found: impl FnMut(Described),
) -> std::result::Result<(), (usize, crate::Error)> {
    let mut r = Reader::new(data, "list of properties");
    // The count, and four bytes that are zero. The count is not needed:
    // the descriptions end with the data.
    r.bytes(8).map_err(|e| (0, e))?;
    for _ in 0..MOST {
        if r.left() == 0 {
            break;
        }
        let from = data.len() - r.left();
        let mut spans = Spans::new(data.len());
        let property = read(&mut r, protocol, &mut spans).map_err(|e| (from, e))?;
        found(Described {
            at: from..data.len() - r.left(),
            hidden: spans.found,
            property,
        });
    }
    Ok(())
}

fn read(r: &mut Reader<'_>, protocol: Protocol, spans: &mut Spans) -> Result<Property> {
    let (code, kind) = (r.u16()?, r.u16()?);
    let (set, enabled) = (r.u8()?, r.u8()?);
    let mut property = Property {
        code,
        kind,
        writable: writable(protocol, code, set, enabled),
        ..Property::default()
    };
    let _default = props::value(r, kind, spans)?;
    // Some cameras end a text here.
    if kind == props::TEXT && r.left() == 0 {
        return Ok(property);
    }
    property.now = props::value(r, kind, spans)?;
    property.form = props::form(r, kind, spans)?;
    if r.clone().u16().is_ok_and(|next| next < COUNTS) {
        // What it is after a range is not known, so it is only read past.
        let second = props::list(r, kind, spans)?;
        if matches!(property.form, Form::List(_) | Form::Unkept) {
            property.form = second;
        }
    }
    Ok(property)
}

fn writable(protocol: Protocol, code: u16, set: u8, enabled: u8) -> bool {
    match protocol {
        Protocol::Third => enabled == 1 && set == 1,
        // The older says "read only" of what can be set, and marks its
        // buttons with the high bit.
        Protocol::Second => {
            set & 0x80 != 0
                || enabled == 1
                || (enabled != 0 && (set == 1 || SET_THOUGH_SHOWN.contains(&code)))
                || code == SET_ALWAYS
        }
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use crate::props::pack;

    /// One of Sony's descriptions, by its fields.
    pub fn sony(code: u16, kind: u16, set: u8, enabled: u8, now: i64, form: &[u8]) -> Vec<u8> {
        let mut out = code.to_le_bytes().to_vec();
        out.extend(kind.to_le_bytes());
        out.extend([set, enabled]);
        out.extend(pack(kind, 0).unwrap());
        out.extend(pack(kind, now).unwrap());
        out.extend(form);
        out
    }

    pub fn answer(all: &[Vec<u8>]) -> Vec<u8> {
        let mut out = (all.len() as u32).to_le_bytes().to_vec();
        out.extend([0; 4]);
        out.extend(all.concat());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::props::fixtures::{counted, listed, ranged};
    use crate::wire::build;
    use crate::wire::noise::feed;

    fn all(data: &[u8], protocol: Protocol) -> Vec<Property> {
        let mut out = Vec::new();
        each(data, protocol, |d| out.push(d.property)).unwrap();
        out
    }

    fn text(code: u16, now: &str) -> Vec<u8> {
        let mut out = code.to_le_bytes().to_vec();
        out.extend([0xFF, 0xFF, 0, 1]);
        out.extend(build::string(""));
        out.extend(build::string(now));
        out.push(0);
        out
    }

    #[test]
    fn an_answer_is_read_one_after_the_other() {
        // The first by hand, byte for byte: 0xD222, 16 bits, can be set
        // and is, default 1, now 0x11, and a list of three.
        let mut data = vec![3, 0, 0, 0, 0, 0, 0, 0];
        data.extend([0x22, 0xD2, 4, 0, 1, 1, 1, 0, 0x11, 0, 2, 3, 0]);
        data.extend([1, 0, 0x11, 0, 0x10, 0]);
        data.extend(text(0xD300, "A Name"));
        data.extend(sony(0x5007, 4, 1, 1, 560, &ranged(4, [280, 2200, 1])));
        let all = all(&data, Protocol::Third);
        assert_eq!(all.len(), 3);
        assert_eq!((all[0].code, all[0].now), (0xD222, Some(0x11)));
        assert_eq!(all[0].list(), [1, 0x11, 0x10]);
        assert_eq!(all[1].now, None);
        assert_eq!((all[2].code, all[2].now), (0x5007, Some(560)));
    }

    #[test]
    fn a_second_list_takes_the_place_of_the_first() {
        let mut iso = sony(0xD21E, 6, 1, 1, 100, &listed(6, &[100, 200]));
        iso.extend(counted(6, &[100, 200, 400]));
        // And one after a range is read past.
        let mut aperture = sony(0x5007, 4, 1, 1, 560, &ranged(4, [280, 2200, 1]));
        aperture.extend(counted(4, &[]));
        let last = sony(0xD218, 1, 0, 2, 90, &[0]);
        let all = all(&answer(&[iso, aperture, last]), Protocol::Third);
        assert_eq!(all[0].list(), [100, 200, 400]);
        assert!(matches!(all[1].form, Form::Range { most: 2200, .. }));
        assert_eq!(all[2].now, Some(90));
    }

    #[test]
    fn each_protocol_has_its_own_word_for_what_can_be_set() {
        use Protocol::{Second, Third};
        for (protocol, code, set, enabled, can) in [
            (Third, 0xD21E, 1, 1, true),
            (Third, 0xD21E, 0, 1, false),
            (Third, 0xD21E, 1, 0, false),
            (Third, 0xD21E, 1, 2, false),
            (Second, 0xD21E, 0, 1, true),
            (Second, 0xD21E, 1, 0, false),
            (Second, 0xD21E, 0, 2, false),
            (Second, 0xD2C1, 0x81, 0, true),
            (Second, 0x500A, 0, 2, true),
            (Second, 0x500C, 0, 0, true),
        ] {
            assert_eq!(
                writable(protocol, code, set, enabled),
                can,
                "{code:x} {set} {enabled}"
            );
        }
    }

    #[test]
    fn what_came_whole_stands_and_the_break_is_placed() {
        let first = sony(0xD218, 1, 0, 2, 90, &[0]);
        let mut data = answer(&[first.clone(), sony(0xD21E, 6, 1, 1, 100, &[0])]);
        data.truncate(data.len() - 5);
        let mut found = 0;
        let (at, _) = each(&data, Protocol::Third, |_| found += 1).unwrap_err();
        assert_eq!((found, at), (1, 8 + first.len()));
    }

    #[test]
    fn spoiled_answers_are_errors_and_not_panics() {
        let good = answer(&[
            sony(0xD222, 4, 1, 1, 0x11, &listed(4, &[1, 0x11, 0x10])),
            text(0xD300, "A Name"),
            sony(0x5007, 4, 1, 1, 560, &ranged(4, [280, 2200, 1])),
        ]);
        for protocol in [Protocol::Second, Protocol::Third] {
            feed(&good, |bytes| {
                let mut end = 8;
                let _ = each(bytes, protocol, |d| {
                    // In turn, forward, and inside.
                    assert!(d.at.start == end && d.at.end > end && d.at.end <= bytes.len());
                    assert!(
                        d.hidden
                            .iter()
                            .all(|h| h.start >= d.at.start && h.end <= d.at.end)
                    );
                    end = d.at.end;
                });
            });
        }
    }
}
