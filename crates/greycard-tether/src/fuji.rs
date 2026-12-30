//! Fujifilm's tethering, as far as we could learn it. **Nothing here
//! has been tried on any body, and the sources disagree in places.**
//!
//! The property codes, the event list's layout, and the order of the
//! calls follow libgphoto2: `ptp.h`, `ptp.c` (`ptp_fuji_getevents`), and
//! `library.c` (`camera_fuji_capture`)
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2005 Mariusz Woloszyn,
//! 2003-2026 Marcus Meissner, 2005 Hubert Figuiere, 2006-2008 Linus
//! Walleij, 2007 Tero Saarni, and 2009-2024 Axel Waggershauser. The code
//! is ours. Its authors worked on X bodies and a GFX 50R and 100. For
//! the GFX 100S II it has a product id and nothing of its own.
//!
//! What is known there:
//!
//! - The camera must be in one of its USB tether modes. In its card
//!   reader mode it is a disk.
//! - Property 0xD207 says who has the camera: 1 its own controls, 2 the
//!   computer.
//! - Property 0xD208 says what the standard InitiateCapture will do:
//!   0x0200 focus, 0x0304 shoot and let go, 0x0004 let go.
//! - Property 0xD209 is the focus: 1 working, 2 done, 3 failed.
//! - Property 0xD212 is a list of what changed, a count and then a
//!   property and a value each.
//! - A new frame is not reliably announced, so the object list is
//!   compared with the one from before.
//! - A partial read upsets it: an object is read whole.
//!
//! What is not known, for any body:
//!
//! - Whether a fetched frame has to be deleted to free the camera's
//!   memory. libgphoto2's command line deletes after a download, and an
//!   X-T3 refuses a second read of one. We delete nothing.
//! - Whether a frame is on the card as well, and which property says.
//! - Whether 0xD38C ("PC mode") must be set first. libgphoto2 sets it
//!   to 1 and ignores the answer; we do not set it.

use std::collections::BTreeSet;
use std::io::Write;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::codes::{self, op, response};
use crate::data::ObjectInfo;
use crate::session::Session;
use crate::transport::Transport;
use crate::wire::Reader;
use crate::{Error, Result};

pub mod property {
    pub const PRIORITY: u32 = 0xD207;
    pub const RELEASE: u32 = 0xD208;
    pub const FOCUS: u32 = 0xD209;
    pub const CHANGES: u32 = 0xD212;
}

/// Fujifilm's raw file, as an object's format code.
pub const RAF: u16 = 0xB103;

const CAMERA: u16 = 1;
const COMPUTER: u16 = 2;

const FOCUS: u16 = 0x0200;
const SHOOT: u16 = 0x0304;
const LET_GO: u16 = 0x0004;

const PAUSE: Duration = Duration::from_millis(50);
const FOCUS_WAIT: Duration = Duration::from_secs(10);

/// How many new objects one call asks about. The rest wait for the next.
const AT_ONCE: usize = 1024;

/// The product id we have a fact for (libgphoto2's `library.c`, which
/// warns that Fujifilm gives one id to several bodies).
pub fn known_body(product: u16) -> Option<&'static str> {
    (product == 0x0301).then_some("GFX100S II")
}

/// One entry of the camera's list of changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub property: u16,
    pub value: u32,
}

/// The list in property 0xD212.
pub fn read_changes(data: &[u8]) -> Result<Vec<Change>> {
    let mut r = Reader::new(data, "list of changes");
    let count = r.u16()?;
    (0..count)
        .map(|_| {
            Ok(Change {
                property: r.u16()?,
                value: r.u32()?,
            })
        })
        .collect()
}

/// A Fujifilm in a USB tether mode.
pub struct Fujifilm<T> {
    session: Session<T>,
    known: BTreeSet<u32>,
    controls: bool,
}

impl<T: Transport> Fujifilm<T> {
    /// Look at the camera. Nothing is changed.
    pub fn start(mut session: Session<T>) -> Result<Fujifilm<T>> {
        // The vendor's own number, or the sentence newer bodies use.
        let info = session.info();
        if info.vendor_extension != 0x0E && !info.vendor_extension_desc.contains("fujifilm.co.jp") {
            session.abandon();
            return Err(Error::Unsupported("Fujifilm's operations".into()));
        }
        let known = match session.object_handles() {
            Ok(handles) => handles.into_iter().collect(),
            Err(e) => {
                session.abandon();
                return Err(e);
            }
        };
        Ok(Fujifilm {
            session,
            known,
            controls: false,
        })
    }

    /// Give the camera back its controls.
    pub fn finish(mut self) -> Result<Session<T>> {
        if self.controls {
            self.set(property::PRIORITY, CAMERA)?;
        }
        Ok(self.session)
    }

    /// A 16-bit property.
    pub fn get(&mut self, property: u32) -> Result<u16> {
        let data = self
            .session
            .dataset(op::GET_DEVICE_PROP_VALUE, [property])?;
        Reader::new(&data, "property").u16()
    }

    pub fn changes(&mut self) -> Result<Vec<Change>> {
        let data = self
            .session
            .dataset(op::GET_DEVICE_PROP_VALUE, [property::CHANGES])?;
        read_changes(&data)
    }

    fn set(&mut self, property: u32, value: u16) -> Result<()> {
        self.session
            .send(op::SET_DEVICE_PROP_VALUE, [property], &value.to_le_bytes())
            .map(drop)
    }

    fn act(&mut self, action: u16) -> Result<()> {
        self.set(property::RELEASE, action)?;
        self.session.command(op::INITIATE_CAPTURE, [0, 0]).map(drop)
    }

    /// Focus and shoot one frame. It shows up in
    /// [`Fujifilm::new_objects`] later.
    pub fn shoot(&mut self) -> Result<()> {
        if !self.controls {
            self.set(property::PRIORITY, COMPUTER)?;
            self.controls = true;
        }
        self.act(FOCUS)?;
        let began = Instant::now();
        loop {
            match self.get(property::FOCUS)? {
                1 if began.elapsed() < FOCUS_WAIT => sleep(PAUSE),
                2 => break,
                _ => {
                    self.act(LET_GO)?;
                    return Err(Error::NoFocus);
                }
            }
        }
        self.act(SHOOT)
    }

    /// The frames that were not there at the start or the last call.
    pub fn new_objects(&mut self) -> Result<Vec<(u32, ObjectInfo)>> {
        let now: BTreeSet<u32> = self.session.object_handles()?.into_iter().collect();
        let mut known: BTreeSet<u32> = self.known.intersection(&now).copied().collect();
        let mut new = Vec::new();
        for &handle in now.difference(&self.known).take(AT_ONCE) {
            let info = match self.session.object_info(handle) {
                // Asked again at the next call.
                Err(e) if e.response() == Some(response::DEVICE_BUSY) => continue,
                other => {
                    known.insert(handle);
                    other
                }
            };
            // An X-T3 denies what it already gave (libgphoto2).
            let info = match info {
                Err(e) if e.response().is_some() => {
                    log::warn!("object {handle:#010x}: {e}");
                    continue;
                }
                other => other?,
            };
            if info.format != codes::format::ASSOCIATION {
                new.push((handle, info));
            }
        }
        self.known = known;
        Ok(new)
    }

    /// Fetch a frame, whole, of `limit` bytes at most. It is not
    /// deleted.
    pub fn fetch(
        &mut self,
        handle: u32,
        info: &ObjectInfo,
        limit: u64,
        sink: &mut dyn Write,
    ) -> Result<()> {
        let size = info.known_size()?;
        if size > limit {
            return Err(Error::TooLarge(limit));
        }
        self.session.object(handle, size, sink)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixtures::{device_info, object_info};
    use crate::mock::{Mock, Step};
    use crate::wire::build::u32s;
    use crate::wire::noise::feed;

    fn set(property: u32, value: u16) -> Step {
        Step::sent(
            op::SET_DEVICE_PROP_VALUE,
            &[property],
            value.to_le_bytes().to_vec(),
        )
    }

    fn told(property: u32, value: u16) -> Step {
        Step::data(
            op::GET_DEVICE_PROP_VALUE,
            &[property],
            value.to_le_bytes().to_vec(),
        )
    }

    fn act(action: u16) -> [Step; 2] {
        [
            set(property::RELEASE, action),
            Step::ok(op::INITIATE_CAPTURE, &[0, 0]),
        ]
    }

    fn handles(list: &[u32]) -> Step {
        Step::data(op::GET_OBJECT_HANDLES, &[codes::ALL, 0, 0], u32s(list))
    }

    fn started(vendor: u32, desc: &str) -> Result<Fujifilm<Mock>> {
        let session = Session::open(Mock::new([
            Step::ok(op::OPEN_SESSION, &[1]),
            Step::data(
                op::GET_DEVICE_INFO,
                &[],
                device_info(vendor, desc, "FUJIFILM", "GFX100S II", &[]),
            ),
            handles(&[1]),
        ]))?;
        Fujifilm::start(session)
    }

    #[test]
    fn a_shot_is_focused_taken_and_fetched_whole() {
        let mut fuji = started(6, "fujifilm.co.jp: 1.0; ").unwrap();
        let mock = fuji.session.transport_mut();
        mock.push([set(property::PRIORITY, COMPUTER)]);
        mock.push(act(FOCUS));
        mock.push([told(property::FOCUS, 1), told(property::FOCUS, 2)]);
        mock.push(act(SHOOT));
        mock.push([
            handles(&[1]),
            handles(&[1, 2]),
            Step::data(op::GET_OBJECT_INFO, &[2], object_info(RAF, 3, "A.RAF")),
            Step::data(op::GET_OBJECT, &[2], vec![7, 8, 9]),
            set(property::PRIORITY, CAMERA),
        ]);
        fuji.shoot().unwrap();
        assert!(fuji.new_objects().unwrap().is_empty());
        let new = fuji.new_objects().unwrap();
        let (handle, info) = &new[0];
        assert_eq!((*handle, info.name.as_str()), (2, "A.RAF"));
        let mut got = Vec::new();
        fuji.fetch(*handle, info, 3, &mut got).unwrap();
        assert_eq!(got, [7, 8, 9]);
        fuji.finish().unwrap().transport().finished();
    }

    #[test]
    fn a_failed_focus_lets_go_and_takes_nothing() {
        let mut fuji = started(0x0E, "").unwrap();
        let mock = fuji.session.transport_mut();
        mock.push([set(property::PRIORITY, COMPUTER)]);
        mock.push(act(FOCUS));
        mock.push([told(property::FOCUS, 3)]);
        mock.push(act(LET_GO));
        assert!(matches!(fuji.shoot(), Err(Error::NoFocus)));
        fuji.session.transport().finished();
    }

    #[test]
    fn a_frame_of_no_size_or_too_large_is_not_asked_for() {
        let mut fuji = started(0x0E, "").unwrap();
        for size in [0, u32::MAX] {
            let info = ObjectInfo::read(&object_info(RAF, size, "A.RAF")).unwrap();
            let e = fuji.fetch(2, &info, u64::MAX, &mut Vec::new()).unwrap_err();
            assert!(matches!(e, Error::NoSize));
        }
        let info = ObjectInfo::read(&object_info(RAF, 4, "A.RAF")).unwrap();
        let e = fuji.fetch(2, &info, 3, &mut Vec::new()).unwrap_err();
        assert!(matches!(e, Error::TooLarge(3)));
        fuji.session.transport().finished();
    }

    #[test]
    fn many_new_objects_are_asked_about_a_part_at_a_time() {
        let mut fuji = started(0x0E, "").unwrap();
        let many = AT_ONCE as u32 + 2;
        let all: Vec<u32> = (1..=many).collect();
        let asked = |handle| {
            let info = object_info(RAF, 3, "A.RAF");
            Step::data(op::GET_OBJECT_INFO, &[handle], info)
        };
        let mock = fuji.session.transport_mut();
        // One is busy, and is asked about again.
        mock.push([
            handles(&all),
            Step::refused(op::GET_OBJECT_INFO, &[2], response::DEVICE_BUSY),
        ]);
        mock.push((3..many).map(asked));
        mock.push([handles(&all), asked(2), asked(many), handles(&all)]);
        assert_eq!(fuji.new_objects().unwrap().len(), AT_ONCE - 1);
        assert_eq!(fuji.new_objects().unwrap().len(), 2);
        assert!(fuji.new_objects().unwrap().is_empty());
        fuji.session.transport().finished();
    }

    #[test]
    fn another_makers_camera_is_refused() {
        let e = failed(0xB, vec![]);
        assert!(matches!(e, Error::Unsupported(_)));
    }

    #[test]
    fn a_start_that_fails_closes_the_session() {
        let asked = [codes::ALL, 0, 0];
        let broken = Step::broken(op::GET_OBJECT_HANDLES, &asked, vec![]);
        assert!(matches!(failed(6, vec![broken]), Error::Timeout));
    }

    /// The error of a start, after which the session was closed.
    fn failed(vendor: u32, steps: Vec<Step>) -> Error {
        let desc = if vendor == 6 {
            "fujifilm.co.jp: 1.0; "
        } else {
            ""
        };
        let info = device_info(vendor, desc, "FUJIFILM", "GFX100S II", &[]);
        let mut mock = Mock::new([
            Step::ok(op::OPEN_SESSION, &[1]),
            Step::data(op::GET_DEVICE_INFO, &[], info),
        ]);
        mock.push(steps);
        mock.push([Step::ok(op::CLOSE_SESSION, &[])]);
        let left = mock.left.clone();
        let e = Fujifilm::start(Session::open(mock).unwrap()).err().unwrap();
        assert_eq!(left.get(), 0);
        e
    }

    #[test]
    fn the_list_of_changes_is_read_and_a_false_one_refused() {
        let good = [2, 0, 0x09, 0xD2, 2, 0, 0, 0, 0x07, 0xD2, 1, 0, 0, 0];
        let changes = read_changes(&good).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!((changes[1].property, changes[1].value), (0xD207, 1));
        assert!(read_changes(&good[..13]).is_err());
        feed(&good, |bytes| {
            if let Ok(changes) = read_changes(bytes) {
                assert!(changes.len() * 6 <= bytes.len());
            }
        });
    }
}
