//! What an EOS says when it is asked for its events (GetEvent, 0x9116).
//!
//! The answer is a run of records, each `length, code, body`, ended by
//! one of length 8 and code 0. The codes follow
//! libgphoto2's `ptp.h` and the layouts its `ptp-pack.c` (the
//! `PTP_cee_*` offsets)
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2004 Mariusz Woloszyn,
//! 2003-2020 Marcus Meissner, 2006-2008 Linus Walleij, 2007 Tero
//! Saarni, and 2009-2024 Axel Waggershauser. The reading code is ours.
//! Offsets here are into the body, which is 8 less than theirs.
//!
//! Which of the three "object added" records a body sends depends on
//! its age: an R6 Mark II sends 0xC1A7, an R5 Mark II 0xC1B6.
//!
//! Records an R6 Mark II sends that we leave unread, since none tells
//! of a frame: 0xC185, a card's free space changed, one for each card
//! as a shot begins; 0xC1A4, a card's catalog is checked, and 0xC19D,
//! the power zoom, once at the start; and 0xC1F6, at the start and
//! not known to libgphoto2 either.

use super::format::ImageFormat;
use crate::Result;
use crate::wire::Reader;

pub mod code {
    pub const OBJECT_ADDED: u32 = 0xC181;
    pub const OBJECT_REMOVED: u32 = 0xC182;
    pub const TRANSFER: u32 = 0xC186;
    pub const OBJECT_CHANGED: u32 = 0xC187;
    pub const PROPERTY: u32 = 0xC189;
    pub const OPTIONS: u32 = 0xC18A;
    pub const CAMERA_STATUS: u32 = 0xC18B;
    pub const WILL_SHUT_DOWN: u32 = 0xC18D;
    pub const OBJECT_ADDED_64: u32 = 0xC1A7;
    pub const TRANSFER_64: u32 = 0xC1A9;
    pub const OBJECT_ADDED_64_LONG: u32 = 0xC1B6;
    pub const TRANSFER_64_LONG: u32 = 0xC1B8;
}

/// An object as an event tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub handle: u32,
    /// The card it is on, or none for a frame in the camera's memory.
    pub storage: Option<u32>,
    pub format: u16,
    pub size: u64,
    /// The camera's own text: not a path until it is checked. Empty
    /// where the record's name is not known to us.
    pub name: String,
    /// When it was made, in seconds by the camera's clock and in steps
    /// of two, where the record says.
    pub taken: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A property's value, as bytes: most are one 32-bit number.
    Property {
        property: u32,
        value: Vec<u8>,
    },
    /// The values a property may now be set to.
    Options {
        property: u32,
        options: Options,
    },
    /// A new object on a card.
    Added(Object),
    /// The other card's copy of a frame already told of. Only
    /// [`super::Eos`] can tell, for the record is the same as the first.
    Copy(Object),
    Changed(Object),
    Removed(u32),
    /// A frame in the camera's memory, waiting to be fetched and then
    /// acknowledged.
    Transfer(Object),
    /// 1 while the camera is busy with a capture.
    Status(u32),
    WillShutDown,
    /// A record we do not read, or one shorter than we know it.
    Other {
        code: u32,
        body: Vec<u8>,
    },
}

/// A property's allowed values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Options {
    Values(Vec<u32>),
    Formats(Vec<ImageFormat>),
}

impl Options {
    pub fn len(&self) -> usize {
        match self {
            Options::Values(v) => v.len(),
            Options::Formats(f) => f.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn values(&self) -> &[u32] {
        match self {
            Options::Values(v) => v,
            Options::Formats(_) => &[],
        }
    }

    pub fn formats(&self) -> &[ImageFormat] {
        match self {
            Options::Formats(f) => f,
            Options::Values(_) => &[],
        }
    }
}

/// The most of a plain name that is read.
const NAME: usize = 255;
/// The name's field in the wide records.
const NAME_FIELD: usize = 16;

/// The records in one answer. One that runs past the end stops the
/// reading, and what came before it stands.
pub fn read(data: &[u8]) -> Vec<Event> {
    let mut events = Vec::new();
    let mut r = Reader::new(data, "event record");
    while r.left() >= 8 {
        match record(&mut r) {
            Ok(Some((code, body))) => {
                // No contents in the log: the owner's name, the serial
                // number, and file names are among them.
                log::trace!("record {code:#06x}, {} bytes", body.len());
                events.push(event(code, body).unwrap_or_else(|_| Event::Other {
                    code,
                    body: body.to_vec(),
                }));
            }
            Ok(None) => break,
            Err(e) => {
                log::warn!("{e}, after {} records", events.len());
                break;
            }
        }
    }
    events
}

/// The next record's code and body, or none at the end marker.
fn record<'a>(r: &mut Reader<'a>) -> Result<Option<(u32, &'a [u8])>> {
    let length = r.u32()? as usize;
    let code = r.u32()?;
    let body = length.checked_sub(8).ok_or_else(|| r.malformed())?;
    if body == 0 && code == 0 {
        return Ok(None);
    }
    Ok(Some((code, r.bytes(body)?)))
}

fn event(code: u32, body: &[u8]) -> Result<Event> {
    let mut r = Reader::new(body, "event record");
    Ok(match code {
        code::PROPERTY => Event::Property {
            property: r.u32()?,
            value: r.bytes(r.left())?.to_vec(),
        },
        code::OPTIONS => options(&mut r)?,
        code::OBJECT_ADDED => Event::Added(object(&mut r, Layout::Short)?),
        code::OBJECT_CHANGED => Event::Changed(object(&mut r, Layout::Short)?),
        code::OBJECT_ADDED_64 => Event::Added(object(&mut r, Layout::Wide)?),
        code::OBJECT_ADDED_64_LONG => Event::Added(object(&mut r, Layout::WideLong)?),
        code::TRANSFER | code::TRANSFER_64 | code::TRANSFER_64_LONG => {
            Event::Transfer(transfer(code, &mut r)?)
        }
        code::OBJECT_REMOVED => Event::Removed(r.u32()?),
        code::CAMERA_STATUS => Event::Status(r.u32()?),
        code::WILL_SHUT_DOWN => Event::WillShutDown,
        _ => return Err(r.malformed()),
    })
}

fn options(r: &mut Reader<'_>) -> Result<Event> {
    let property = r.u32()?;
    let kind = r.u32()?;
    let count = r.u32()?;
    // 3 is a list of values, whatever their own width. The others'
    // layouts are not known; an R6 Mark II sends 1 and 7, both empty.
    if kind != 3 && count != 0 {
        return Err(r.malformed());
    }
    // Collected as they are read, so a false count reserves nothing.
    let options = if super::property::is_image_format(property) {
        let formats: Result<_> = (0..count).map(|_| ImageFormat::read(r)).collect();
        Options::Formats(formats?)
    } else {
        let values: Result<_> = (0..count).map(|_| r.u32()).collect();
        Options::Values(values?)
    };
    // Some lists have entries of several numbers, each with its own
    // length first (0xD17D, 0xD20D): read as plain ones they are noise.
    if r.left() != 0 {
        return Err(r.malformed());
    }
    Ok(Event::Options { property, options })
}

/// The three "object added" records.
#[derive(Clone, Copy)]
enum Layout {
    /// A 32-bit size and a plain name.
    Short,
    /// A 64-bit size and a plain name, in 16 bytes, with the time after
    /// it. libgphoto2 reads 32 bits of the size here and wonders; the
    /// fields after it moved by the four bytes a wider one takes, and
    /// 0xC1B6 is known to be 64.
    Wide,
    /// A 64-bit size, a date, and the name as a PTP string.
    WideLong,
}

fn object(r: &mut Reader<'_>, layout: Layout) -> Result<Object> {
    let handle = r.u32()?;
    let storage = r.u32()?;
    let format = r.u32()? as u16;
    r.bytes(8)?;
    let size = match layout {
        Layout::Short => u64::from(r.u32()?),
        Layout::Wide | Layout::WideLong => r.u64()?,
    };
    let _parent = r.u32()?;
    let _again = r.u32()?;
    let (name, taken) = match layout {
        Layout::Short => (plain_name(r, NAME)?, None),
        Layout::Wide => (plain_name(r, NAME_FIELD)?, r.u32().ok()),
        Layout::WideLong => {
            let taken = r.u32()?;
            (r.string()?, Some(taken))
        }
    };
    Ok(Object {
        handle,
        storage: Some(storage),
        format,
        size,
        name,
        taken,
    })
}

fn transfer(code: u32, r: &mut Reader<'_>) -> Result<Object> {
    let handle = r.u32()?;
    let format = r.u32()? as u16;
    r.bytes(4)?;
    // As on a card, the size is followed by the shot's group (the
    // handle with its last digit 0), then the name. libgphoto2 has the
    // name of both records four bytes sooner, which on the wide one is
    // the group. An R6 Mark II leaves the name there all zeros.
    let size = match code {
        code::TRANSFER => u64::from(r.u32()?),
        _ => r.u64()?,
    };
    let name = match code {
        // Where this one keeps its name is not known.
        code::TRANSFER_64_LONG => String::new(),
        _ => {
            let _group = r.u32()?;
            let most = if code == code::TRANSFER {
                NAME
            } else {
                NAME_FIELD
            };
            plain_name(r, most)?
        }
    };
    Ok(Object {
        handle,
        storage: None,
        format,
        size,
        name,
        taken: None,
    })
}

/// A name of single bytes, ended by a zero, by its field of `most`
/// bytes, or by the record. It may be empty: a frame without a name is
/// still a frame.
fn plain_name(r: &mut Reader<'_>, most: usize) -> Result<String> {
    let bytes = r.bytes(r.left().min(most))?;
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    Ok(String::from_utf8_lossy(&bytes[..end]).into_owned())
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! Records written by hand from the layouts above. The wide ones
    //! follow an R6 Mark II's own, byte for byte but for the numbers.

    use super::code;
    use crate::wire::build::{string, words};

    pub fn record(code: u32, body: &[u8]) -> Vec<u8> {
        let mut out = words(&[8 + body.len() as u32, code]);
        out.extend_from_slice(body);
        out
    }

    pub fn answer(records: &[Vec<u8>]) -> Vec<u8> {
        let mut out = records.concat();
        out.extend(words(&[8, 0]));
        out
    }

    pub fn property(property: u32, value: u32) -> Vec<u8> {
        record(code::PROPERTY, &words(&[property, value]))
    }

    pub fn options(property: u32, values: &[u32]) -> Vec<u8> {
        let mut body = words(&[property, 3, values.len() as u32]);
        body.extend(words(values));
        record(code::OPTIONS, &body)
    }

    pub fn added(handle: u32, format: u16, size: u32, name: &str) -> Vec<u8> {
        let format = u32::from(format);
        let mut body = words(&[handle, 0x0002_0001, format, 0, 0x20, size, 0x9000_0000, 0]);
        body.extend(name.bytes().chain([0]));
        record(code::OBJECT_ADDED, &body)
    }

    pub const CARD_1: u32 = 0x0001_0001;
    pub const CARD_2: u32 = 0x0002_0001;

    /// When the fixtures' frames were made.
    pub const TAKEN: u32 = 0x6B31_0000;

    pub fn added_64(card: u32, handle: u32, size: u64, name: &str) -> Vec<u8> {
        added_64_at(TAKEN, card, handle, size, name)
    }

    pub fn added_64_at(taken: u32, card: u32, handle: u32, size: u64, name: &str) -> Vec<u8> {
        let mut body = wide(card, handle, 0xB108, size);
        body.extend(name_field(name));
        body.extend(words(&[taken]));
        record(code::OBJECT_ADDED_64, &body)
    }

    fn name_field(name: &str) -> [u8; 16] {
        let mut field = [0; 16];
        field[..name.len()].copy_from_slice(name.as_bytes());
        field
    }

    pub fn added_64_long(handle: u32, format: u16, size: u64, name: &str) -> Vec<u8> {
        let mut body = wide(CARD_2, handle, format, size);
        body.extend(words(&[TAKEN]));
        body.extend(string(name));
        record(code::OBJECT_ADDED_64_LONG, &body)
    }

    fn wide(card: u32, handle: u32, format: u16, size: u64) -> Vec<u8> {
        let mut body = words(&[handle, card, u32::from(format), 0, 0x20]);
        body.extend(size.to_le_bytes());
        body.extend(words(&[handle & 0xFFFF_0000, handle & !0xF]));
        body
    }

    pub fn transfer(handle: u32, format: u16, size: u32, name: &str) -> Vec<u8> {
        let mut body = words(&[handle, u32::from(format), 0, size, handle & !0xF]);
        body.extend(name.bytes().chain([0]));
        record(code::TRANSFER, &body)
    }

    pub fn transfer_64(handle: u32, size: u64, name: &str) -> Vec<u8> {
        let mut body = words(&[handle, 0xB108, 0]);
        body.extend(size.to_le_bytes());
        body.extend(words(&[handle & !0xF]));
        body.extend(name_field(name));
        body.extend(words(&[6]));
        record(code::TRANSFER_64, &body)
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::{Event, Object, Options, code, read};
    use crate::wire::build::words;
    use crate::wire::noise::feed;

    const CR3: u16 = 0xB108;

    fn frame(storage: Option<u32>, size: u64) -> Object {
        Object {
            handle: 0x91,
            storage,
            format: CR3,
            size,
            name: "A_0001.CR3".into(),
            taken: None,
        }
    }

    #[test]
    fn every_object_added_record_is_read() {
        let card = Some(0x0002_0001);
        let big = (5u64 << 32) + 7;
        let data = answer(&[
            added(0x91, CR3, 7, "A_0001.CR3"),
            added_64(CARD_2, 0x91, big, "A_0001.CR3"),
            added_64_long(0x91, CR3, big, "A_0001.CR3"),
        ]);
        let wide = Object {
            taken: Some(TAKEN),
            ..frame(card, big)
        };
        assert_eq!(
            read(&data),
            [
                Event::Added(frame(card, 7)),
                Event::Added(wide.clone()),
                Event::Added(wide),
            ]
        );
    }

    #[test]
    fn a_name_is_read_no_further_than_its_field() {
        let long = "A".repeat(3000);
        let [Event::Added(object)] = &read(&answer(&[added(1, CR3, 7, &long)]))[..] else {
            panic!("no frame")
        };
        assert_eq!(object.name.len(), super::NAME);
        // Sixteen letters fill the field, and the time follows them.
        let name = "ABCDEFGHIJKL.CR3";
        let [Event::Added(object)] = &read(&answer(&[added_64(CARD_1, 1, 7, name)]))[..] else {
            panic!("no frame")
        };
        assert_eq!((object.name.as_str(), object.taken), (name, Some(TAKEN)));
    }

    #[test]
    fn a_frame_in_the_cameras_memory_has_no_card() {
        let big = (5u64 << 32) + 7;
        let data = answer(&[
            transfer(0x91, CR3, 7, "A_0001.CR3"),
            transfer_64(0x91, big, "A_0001.CR3"),
        ]);
        assert_eq!(
            read(&data),
            [
                Event::Transfer(frame(None, 7)),
                Event::Transfer(frame(None, big)),
            ]
        );
    }

    #[test]
    fn a_frame_told_of_without_a_name_is_still_a_frame() {
        // An R6 Mark II's record: the group where libgphoto2 looks for
        // the name, whose bytes are text enough to pass for one.
        let mut body = words(&[0x3007_1871, 0xB108, 0, 0x0040_0092, 0]);
        body.extend(words(&[0x3007_1870, 0, 0, 0, 0, 6]));
        let events = read(&answer(&[record(code::TRANSFER_64, &body)]));
        let [Event::Transfer(object)] = &events[..] else {
            panic!("{events:?}")
        };
        assert_eq!(object.name, "");
        assert_eq!((object.handle, object.size), (0x3007_1871, 0x0040_0092));
    }

    #[test]
    fn an_empty_list_is_read_and_one_of_records_is_not() {
        let empty = |kind| record(code::OPTIONS, &words(&[0xD105, kind, 0]));
        for event in read(&answer(&[empty(1), empty(3), empty(7)])) {
            let Event::Options { property, options } = event else {
                panic!("{event:?}")
            };
            assert_eq!((property, options.values()), (0xD105, &[][..]));
        }
        // Two entries of three numbers, each entry's length first.
        let body = words(&[0xD17D, 3, 2, 12, 0x21, 0x30C, 12, 1, 0x2FD]);
        let events = read(&answer(&[record(code::OPTIONS, &body)]));
        assert!(matches!(events[..], [Event::Other { .. }]), "{events:?}");
    }

    #[test]
    fn properties_and_their_options_are_read() {
        let data = answer(&[property(0xD103, 0x48), options(0xD103, &[0, 0x48, 0x4B])]);
        assert_eq!(
            read(&data),
            [
                Event::Property {
                    property: 0xD103,
                    value: vec![0x48, 0, 0, 0],
                },
                Event::Options {
                    property: 0xD103,
                    options: Options::Values(vec![0, 0x48, 0x4B]),
                },
            ]
        );
    }

    #[test]
    fn a_record_we_do_not_know_is_kept_and_passed() {
        let data = answer(&[record(0xC1FF, &[1, 2, 3]), property(0xD101, 0x20)]);
        let events = read(&data);
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0],
            Event::Other {
                code: 0xC1FF,
                body: vec![1, 2, 3],
            }
        );
        // One shorter than its layout is kept the same way.
        let short = read(&answer(&[record(code::OBJECT_ADDED, &[1, 0, 0, 0])]));
        assert!(matches!(short[0], Event::Other { code: 0xC181, .. }));
    }

    #[test]
    fn a_false_length_or_count_ends_the_reading() {
        let mut data = property(0xD101, 1);
        data.extend(words(&[u32::MAX, 0xC189, 5]));
        assert_eq!(read(&data).len(), 1);
        let mut data = property(0xD101, 1);
        data.extend(words(&[0, 0xC189]));
        assert_eq!(read(&data).len(), 1);

        let body = words(&[0xD103, 3, u32::MAX, 1]);
        let events = read(&answer(&[record(code::OPTIONS, &body)]));
        assert!(matches!(events[0], Event::Other { .. }));
    }

    #[test]
    fn spoiled_answers_do_not_panic() {
        let good = answer(&[
            property(0xD103, 0x48),
            options(0xD103, &[0, 0x48]),
            record(code::OPTIONS, &words(&[0xD120, 3, 1, 1, 16, 6, 0, 4])),
            added(1, CR3, 7, "A.CR3"),
            added_64_long(1, CR3, 7, "A.CR3"),
            transfer(2, CR3, 7, "B.CR3"),
            added_64(CARD_1, 1, 7, "A.CR3"),
            transfer_64(2, 7, ""),
        ]);
        feed(&good, |bytes| {
            // Each record takes eight bytes at least.
            assert!(read(bytes).len() <= bytes.len() / 8);
        });
    }
}
