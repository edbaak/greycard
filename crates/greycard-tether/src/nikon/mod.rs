//! Nikon's operations: the release, the events, and a frame fetched as
//! it is shot. **Nothing here has met a camera.**
//!
//! Written for the Z bodies, and for the DSLRs that do the same. What a
//! body can do is asked of its own list of operations and never taken
//! from its name.
//!
//! The operation codes, the order of the calls, and which answers mean
//! "ask again" follow libgphoto2: `ptp.h` for the codes, `ptp.c`
//! (`ptp_check_event`, `ptp_nikon_get_vendorpropcodes`,
//! `ptp_nikon_get_vendorcodes`, and `ptp_nikon_getobjectsize`),
//! `library.c` (`camera_nikon_capture`, `camera_trigger_capture`,
//! `nikon_wait_busy`, and `camera_exit`), and `config.c` for the
//! settings
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2005 Mariusz Woloszyn,
//! 2003-2026 Marcus Meissner, 2005 Hubert Figuiere, 2006-2008 Linus
//! Walleij, 2007 Tero Saarni, and 2009-2024 Axel Waggershauser. The
//! code is ours.
//!
//! What is said there:
//!
//! - Where a frame goes is a parameter of the release (0x9207), the card
//!   or the memory and not both. No setting is changed for it. A frame
//!   shot by the camera's own button goes where the camera likes.
//! - The camera answers "busy" to DeviceReady for as long as it exposes.
//! - A release in live view must not ask for focus.
//! - Every frame in the memory may have one and the same handle,
//!   0xFFFF0001: one takes the other's place as each is let go, on a
//!   D90 as each is read. So the next is not asked about before the
//!   caller is done with the first.
//! - A frame in the memory is read whole, and one on a card in parts.
//! - A Z body has an "application mode", which movies want. While it is
//!   on, the card cannot be read.
//!
//! Where we differ from it:
//!
//! - It frees the memory with the standard's delete, and Nikon's own if
//!   that fails. We send Nikon's own alone, for the standard's could
//!   take a file off a card, and only while the handle still answers
//!   with the frame we have.
//! - A one-parameter release, for a D3x, cannot say where the frame
//!   goes or whether to focus. We use it only for a frame to the card.
//! - It leaves live view at the end whoever began it. We begin none and
//!   leave it as it is.

pub mod events;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::codes::{self, event, op as standard, property as common, response};
use crate::data::ObjectInfo;
use crate::exposure::{Ratio, aperture_name, aperture_value, shutter_name};
use crate::maker::Maker;
use crate::props::{Property, pack};
use crate::session::Session;
use crate::tether::{Destination, Focus, Frame, News, Reading, Setting, Tether, no_such};
use crate::transport::{Event, Transport};
use crate::wire::{Params, Reader};
use crate::{Error, Result};
use events::{Layout, code};

/// Nikon's operations.
pub mod op {
    pub const CAPTURE_TO_MEMORY: u16 = 0x90C0;
    /// 1 for the computer, 0 for the camera's own controls.
    pub const CHANGE_CAMERA_MODE: u16 = 0x90C2;
    /// Lets one frame in the memory go; 0 is all of them.
    pub const DELETE_FROM_MEMORY: u16 = 0x90C3;
    pub const GET_EVENT: u16 = 0x90C7;
    pub const DEVICE_READY: u16 = 0x90C8;
    /// The properties the device information leaves out.
    pub const GET_VENDOR_PROPERTIES: u16 = 0x90CA;
    pub const FOCUS_AND_CAPTURE_TO_MEMORY: u16 = 0x90CB;
    /// Whether to focus, and where to.
    pub const CAPTURE: u16 = 0x9207;
    pub const GET_EVENT_EXTENDED: u16 = 0x941C;
    /// An object's size in 64 bits.
    pub const GET_OBJECT_SIZE: u16 = 0x9421;
    /// A partial read whose offset and length have 64 bits each.
    pub const GET_PARTIAL_OBJECT: u16 = 0x9431;
    /// More properties, some with numbers past 16 bits.
    pub const GET_VENDOR_CODES: u16 = 0x9439;
}

/// Nikon's properties, beside the standard's.
pub mod property {
    pub const ISO_AUTO: u16 = 0xD054;
    /// An ISO of 32 bits, by its name alone: what sets it apart from
    /// the standard's is not said.
    pub const ISO_WIDE: u16 = 0xD0B4;
    /// The shutter speed as a fraction.
    pub const SHUTTER_SPEED: u16 = 0xD100;
    /// The card (0) or the memory (1). The source sets it for live view
    /// alone.
    pub const RECORDING_MEDIA: u16 = 0xD10B;
    /// Another "auto ISO", of other bodies.
    pub const ISO_AUTO_2: u16 = 0xD16A;
    pub const LIVE_VIEW: u16 = 0xD1A2;
    pub const APPLICATION_MODE: u16 = 0xD1F0;
}

/// Nikon's answers.
mod answer {
    pub const OUT_OF_FOCUS: u16 = 0xA002;
    pub const MODE_NOT_CHANGED: u16 = 0xA003;
    pub const INVALID_STATUS: u16 = 0xA004;
    pub const BULB_BUSY: u16 = 0xA200;
    pub const SILENT_BUSY: u16 = 0xA201;
    /// Seen on a D850.
    pub const SECOND_RELEASE: u16 = 0xA207;
}

/// The handle of a frame in the memory where the event gives none.
const IN_MEMORY: u32 = 0xFFFF_0001;

/// The shutter speeds that hold the shutter open until told otherwise.
const HELD_OPEN: [i64; 2] = [0xFFFF_FFFF, 0xFFFF_FFFD];

/// What 0x9207 is asked for.
const FOCUS_FIRST: u32 = 0xFFFF_FFFE;
const AS_IT_STANDS: u32 = 0xFFFF_FFFF;
const TO_CARD: u32 = 0;
const TO_MEMORY: u32 = 1;

const PAUSE: Duration = Duration::from_millis(50);

/// How long a release or a setting is asked again while the camera is
/// busy.
const RETRY: Duration = Duration::from_secs(2);
/// How long a release waits for the exposure to end. A longer one is
/// no error: its frame comes when it comes.
const EXPOSURE: Duration = Duration::from_secs(40);

/// The most one answer of events may be: over ten thousand of them.
const ANSWER: u64 = 128 << 10;
/// How many events wait before we stop asking for more. The rest stay
/// with the camera.
const HELD: usize = 4096;
/// How many frames one poll asks about. The rest wait for the next.
const AT_ONCE: usize = 64;
/// How often a frame in the memory that failed is offered.
const OFFERS: u8 = 3;
/// The most a list of properties may be, in bytes.
const CODES: u64 = 64 << 10;

/// The product ids we have facts for (libgphoto2's `library.c`). The
/// Z 5 II is not there yet.
pub fn known_body(product: u16) -> Option<&'static str> {
    Some(match product {
        0x0436 => "D810",
        0x0437 => "D750",
        0x043A => "D5",
        0x043C => "D500",
        0x0440 => "D7500",
        0x0441 => "D850",
        0x0442 => "Z 7",
        0x0443 => "Z 6",
        0x0444 => "Z 50",
        0x0446 => "D780",
        0x0447 => "D6",
        0x0448 => "Z 5",
        0x044B => "Z 7 II",
        0x044C => "Z 6 II",
        0x044F => "Z fc",
        0x0450 => "Z 9",
        0x0451 => "Z 8",
        0x0452 => "Z 30",
        0x0453 => "Z f",
        0x0454 => "Z 6 III",
        0x0455 => "Z 50 II",
        _ => return None,
    })
}

/// A frame told of whose information is still to be asked.
struct Told {
    handle: u32,
    in_memory: bool,
    /// How often the camera would not describe it.
    asked: u8,
}

impl Told {
    fn new(handle: u32, in_memory: bool) -> Told {
        Told {
            handle,
            in_memory,
            asked: 0,
        }
    }
}

/// A Nikon on the cable.
pub struct Nikon<T> {
    session: Session<T>,
    /// Every property it says it has.
    has: BTreeSet<u32>,
    /// Those we show and set.
    known: BTreeMap<u16, Property>,
    /// Which of them changed since we asked.
    stale: BTreeSet<u16>,
    held: Vec<Event>,
    told: VecDeque<Told>,
    /// The frame in the memory the caller has been told of and is not
    /// done with.
    in_hand: Option<u32>,
    /// What the camera said of it, if it did.
    described: Option<ObjectInfo>,
    /// The frame we stopped offering. It is still in the one place, and
    /// is not the next.
    given_up: Option<ObjectInfo>,
    /// How often its transfer failed.
    failed: u8,
    news: Vec<News>,
    /// Where a release from here sends its frame.
    to: Destination,
    /// Whether we asked for the computer's mode.
    control: bool,
    /// Whether its queue of events ever gave one, or can be trusted to.
    queue_works: bool,
    waits: Waits,
}

struct Waits {
    retry: Duration,
    exposure: Duration,
}

impl<T: Transport> Nikon<T> {
    /// Ask the camera what it has and how it is set. Nothing is
    /// changed, and its own controls go on working.
    pub fn start(session: Session<T>) -> Result<Nikon<T>> {
        if !Maker::Nikon.fits(session.info()) {
            session.abandon();
            return Err(Error::Unsupported("Nikon's operations".into()));
        }
        let info = session.info();
        for (operation, what) in [
            (op::CAPTURE, "a release to the card or the memory"),
            (op::DEVICE_READY, "to say when it is ready"),
            (op::CHANGE_CAMERA_MODE, "the computer's mode"),
            (standard::GET_PARTIAL_OBJECT, "a partial read"),
        ] {
            if !info.does(operation) {
                log::warn!("this camera does not list {operation:#06x}, {what}");
            }
        }
        if !info.does(op::GET_EVENT) && !info.does(op::GET_EVENT_EXTENDED) {
            log::warn!("this camera lists no queue of events; its plain ones are used");
        }
        let mut nikon = Nikon {
            has: info.properties.iter().map(|&p| u32::from(p)).collect(),
            // The source trusts the queue of any body with this release.
            queue_works: info.does(op::CAPTURE),
            session,
            known: BTreeMap::new(),
            stale: BTreeSet::new(),
            held: Vec::new(),
            told: VecDeque::new(),
            in_hand: None,
            described: None,
            given_up: None,
            failed: 0,
            news: Vec::new(),
            to: Destination::Card,
            control: false,
            waits: Waits {
                retry: RETRY,
                exposure: EXPOSURE,
            },
        };
        if let Err(e) = nikon.begin() {
            nikon.session.abandon();
            return Err(e);
        }
        if nikon.number(property::APPLICATION_MODE) == Some(1) {
            log::warn!("the camera is in application mode: its card may not be read");
        }
        Ok(nikon)
    }

    fn begin(&mut self) -> Result<()> {
        self.ask_what_it_has()?;
        for code in SHOWN {
            if self.has.contains(&u32::from(code)) {
                self.refresh(code)?;
            }
        }
        Ok(())
    }

    pub fn session(&self) -> &Session<T> {
        &self.session
    }

    fn does(&self, operation: u16) -> bool {
        self.session.info().does(operation)
    }

    /// The properties the device information leaves out. One list has
    /// codes of 16 bits and the other of 32.
    fn ask_what_it_has(&mut self) -> Result<()> {
        if self.does(op::GET_VENDOR_PROPERTIES) {
            let read = |r: &mut Reader<'_>| Ok(r.u16s()?.into_iter().map(u32::from).collect());
            self.add_codes(op::GET_VENDOR_PROPERTIES, Params::default(), read)?;
        }
        if self.does(op::GET_VENDOR_CODES) {
            // 13 asks for properties.
            self.add_codes(op::GET_VENDOR_CODES, Params::from([13]), |r| r.u32s())?;
        }
        Ok(())
    }

    fn add_codes(
        &mut self,
        operation: u16,
        params: Params,
        read: impl Fn(&mut Reader<'_>) -> Result<Vec<u32>>,
    ) -> Result<()> {
        let codes = self
            .session
            .dataset_within(operation, params, CODES)
            .and_then(|data| read(&mut Reader::new(&data, "list of properties")));
        match codes {
            Ok(codes) => self.has.extend(codes),
            Err(e) if is_answer(&e) => log::warn!("the camera's own properties: {e}"),
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// Ask how one property stands.
    fn refresh(&mut self, code: u16) -> Result<()> {
        match self.session.property(code) {
            Ok(property) => {
                self.known.insert(code, property);
            }
            Err(e) if is_answer(&e) => {
                log::warn!("property {code:#06x}: {e}");
                // One we have read stays what stands for its setting: the
                // next in line may count in another unit.
                if let Some(property) = self.known.get_mut(&code) {
                    property.now = None;
                }
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }

    fn number(&self, code: u16) -> Option<i64> {
        self.known.get(&code)?.now
    }

    /// The property behind a setting: the first of those that stand for
    /// it which this body has.
    fn property_of(&self, which: Setting) -> Option<&Property> {
        codes_of(which).iter().find_map(|code| self.known.get(code))
    }

    /// Ask the queue for what is new, and hold it.
    fn listen(&mut self) -> Result<()> {
        if self.held.len() + self.told.len() + self.news.len() >= HELD {
            log::warn!("events wait to be polled");
            return Ok(());
        }
        let mut asked = false;
        for (operation, layout) in [
            (op::GET_EVENT_EXTENDED, Layout::Extended),
            (op::GET_EVENT, Layout::Plain),
        ] {
            if !self.does(operation) {
                continue;
            }
            match self.session.dataset_within(operation, [], ANSWER) {
                Ok(data) => {
                    let events = events::read(&data, layout);
                    self.queue_works |= !events.is_empty();
                    self.held.extend(events);
                    asked = true;
                    break;
                }
                Err(e) if e.response() == Some(response::DEVICE_BUSY) => return Ok(()),
                // Listed and not done: the older one may be.
                Err(e) if e.response().is_some() => log::debug!("{e}"),
                Err(e) => return Err(e),
            }
        }
        if !asked || !self.queue_works {
            while self.held.len() < HELD {
                match self.session.next_event(Duration::ZERO)? {
                    Some(event) => self.held.push(event),
                    None => break,
                }
            }
        }
        Ok(())
    }

    /// Sort what was held: frames to ask about, settings to ask again,
    /// and the rest as it is.
    fn sort(&mut self) {
        for Event { code, params, .. } in std::mem::take(&mut self.held) {
            let first = params.get(0);
            match code {
                event::OBJECT_ADDED => {
                    self.told.push_back(Told::new(first, first == IN_MEMORY));
                }
                code::ADDED_IN_MEMORY => {
                    let handle = if first == 0 { IN_MEMORY } else { first };
                    self.told.push_back(Told::new(handle, true));
                }
                event::PROPERTY_CHANGED => {
                    let shown = u16::try_from(first).ok().filter(|c| SHOWN.contains(c));
                    match shown {
                        Some(code) => {
                            self.stale.insert(code);
                        }
                        None => self.other(format!("property {first:04x} changed")),
                    }
                }
                event::CAPTURE_COMPLETE | code::CAPTURE_COMPLETE_IN_MEMORY => {
                    self.other("capture complete".into());
                }
                event::OBJECT_REMOVED => self.other(format!("removed {first:08x}")),
                _ => self.other(format!("event {code:04x} {:x?}", params.as_slice())),
            }
        }
    }

    fn other(&mut self, text: String) {
        self.news.push(News::Other(text));
    }

    /// Ask about the frames told of.
    fn describe(&mut self) -> Result<()> {
        for _ in 0..self.told.len().min(AT_ONCE) {
            let Some(mut told) = self.told.pop_front() else {
                break;
            };
            if told.in_memory && self.in_hand == Some(told.handle) {
                self.told.push_back(told);
                continue;
            }
            let info = match self.session.object_info(told.handle) {
                Ok(info) => info,
                // Asked again at the next poll.
                Err(e) if e.response() == Some(response::DEVICE_BUSY) => {
                    self.told.push_back(told);
                    continue;
                }
                // It may not be there yet.
                Err(e) if is_answer(&e) && told.in_memory && told.asked + 1 < OFFERS => {
                    told.asked += 1;
                    self.told.push_back(told);
                    continue;
                }
                // Two events for one frame, which was let go since.
                Err(e) if e.response() == Some(response::INVALID_OBJECT) && told.in_memory => {
                    self.other(format!("nothing in the memory at {:08x}", told.handle));
                    continue;
                }
                // Told of all the same: a frame must not vanish because
                // the camera would not describe it.
                Err(e) if is_answer(&e) => {
                    log::warn!("object {:#010x}: {e}", told.handle);
                    if told.in_memory {
                        self.in_hand = Some(told.handle);
                        self.described = None;
                    }
                    self.news.push(News::Frame(Frame {
                        handle: told.handle,
                        storage: (!told.in_memory).then_some(0),
                        ..Frame::default()
                    }));
                    continue;
                }
                Err(e) => {
                    self.told.push_front(told);
                    return Err(e);
                }
            };
            // A new folder on an empty card.
            if info.format == codes::format::ASSOCIATION {
                self.other(format!("a new folder {:08x}", told.handle));
                continue;
            }
            if told.in_memory {
                if self.given_up.as_ref() == Some(&info) {
                    self.told.push_back(told);
                    continue;
                }
                self.in_hand = Some(told.handle);
                self.described = Some(info.clone());
                self.given_up = None;
            }
            self.news.push(News::Frame(Frame {
                handle: told.handle,
                storage: (!told.in_memory).then_some(info.storage),
                format: info.format,
                size: info.known_size().unwrap_or(0),
                name: info.name,
            }));
        }
        Ok(())
    }

    /// Ask DeviceReady until the camera is, or `within` is over. Whether
    /// it is.
    fn ready(&mut self, within: Duration) -> Result<bool> {
        if !self.does(op::DEVICE_READY) {
            return Ok(true);
        }
        let began = Instant::now();
        loop {
            match self.session.command(op::DEVICE_READY, []) {
                Ok(_) => return Ok(true),
                Err(e) => match e.response() {
                    Some(response::DEVICE_BUSY | answer::BULB_BUSY) => {
                        if began.elapsed() >= within {
                            return Ok(false);
                        }
                        sleep(PAUSE);
                    }
                    // Repeated forever, and nothing to wait for.
                    Some(answer::SILENT_BUSY) => return Ok(true),
                    Some(answer::OUT_OF_FOCUS) => return Err(Error::NoFocus),
                    _ => return Err(e),
                },
            }
        }
    }

    /// Give the computer control, as the source does before a release.
    fn take_control(&mut self) -> Result<()> {
        if self.control || !self.does(op::CHANGE_CAMERA_MODE) {
            return Ok(());
        }
        // Noted first: the camera may do it and the answer be lost.
        self.control = true;
        match self.session.command(op::CHANGE_CAMERA_MODE, [1]) {
            // Not seen to matter.
            Err(e) if e.response() == Some(answer::MODE_NOT_CHANGED) => {
                log::info!("{e}");
                Ok(())
            }
            other => other.map(drop),
        }
    }

    fn in_live_view(&mut self) -> Result<bool> {
        let code = u32::from(property::LIVE_VIEW);
        if !self.has.contains(&code) {
            return Ok(false);
        }
        let status = self
            .session
            .dataset_within(standard::GET_DEVICE_PROP_VALUE, [code], CODES)
            .and_then(|data| Reader::new(&data, "live view's state").u8());
        match status {
            Ok(status) => Ok(status != 0),
            Err(e) if is_answer(&e) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Ask for an operation again while the camera is busy.
    fn insist(&mut self, operation: u16, params: Params, data: Option<&[u8]>) -> Result<()> {
        let began = Instant::now();
        loop {
            let done = match data {
                Some(data) => self.session.send(operation, params, data),
                None => self.session.command(operation, params),
            };
            match done {
                Err(e) if is_busy(&e) && began.elapsed() < self.waits.retry => sleep(PAUSE),
                other => return other.map(drop),
            }
        }
    }

    /// The release this body has for where the frame is to go.
    fn release(&mut self, focus: Focus) -> Result<()> {
        let to_memory = self.to == Destination::Host;
        if self.does(op::CAPTURE) {
            let focus = match focus {
                Focus::Auto => FOCUS_FIRST,
                Focus::Leave => AS_IT_STANDS,
            };
            let to = if to_memory { TO_MEMORY } else { TO_CARD };
            return match self.insist(op::CAPTURE, Params::from([focus, to]), None) {
                Err(e) if e.response() == Some(response::PARAMETER_NOT_SUPPORTED) && !to_memory => {
                    log::info!("the release takes one parameter: focusing is the camera's choice");
                    self.insist(op::CAPTURE, Params::from([AS_IT_STANDS]), None)
                }
                other => other,
            };
        }
        if to_memory {
            if focus == Focus::Auto && self.does(op::FOCUS_AND_CAPTURE_TO_MEMORY) {
                return self.insist(op::FOCUS_AND_CAPTURE_TO_MEMORY, Params::default(), None);
            }
            if self.does(op::CAPTURE_TO_MEMORY) {
                return self.insist(op::CAPTURE_TO_MEMORY, Params::from([AS_IT_STANDS]), None);
            }
        } else if self.does(standard::INITIATE_CAPTURE) {
            log::info!("the standard release: focusing is the camera's choice");
            return self.insist(standard::INITIATE_CAPTURE, Params::from([0, 0]), None);
        }
        Err(Error::Unsupported("a release for that destination".into()))
    }

    /// A frame's size, asked for where its information had none.
    fn size(&mut self, frame: &Frame) -> Result<u64> {
        if frame.size != 0 {
            return Ok(frame.size);
        }
        if self.does(op::GET_OBJECT_SIZE) {
            let data = self
                .session
                .dataset_within(op::GET_OBJECT_SIZE, [frame.handle], CODES)?;
            let size = Reader::new(&data, "object size").u64()?;
            return if size == 0 {
                Err(Error::NoSize)
            } else {
                Ok(size)
            };
        }
        self.session.object_info(frame.handle)?.known_size()
    }
}

/// The properties a setting may be, best first.
fn codes_of(which: Setting) -> &'static [u16] {
    match which {
        Setting::Iso => &[common::ISO, property::ISO_WIDE],
        Setting::Aperture => &[common::APERTURE],
        Setting::Shutter => &[property::SHUTTER_SPEED, common::EXPOSURE_TIME],
    }
}

fn setting_of(code: u16) -> Option<Setting> {
    [Setting::Iso, Setting::Aperture, Setting::Shutter]
        .into_iter()
        .find(|&which| codes_of(which).contains(&code))
}

/// The properties read at the start and again when they change.
const SHOWN: [u16; 11] = [
    common::ISO,
    property::ISO_WIDE,
    common::APERTURE,
    property::SHUTTER_SPEED,
    common::EXPOSURE_TIME,
    common::EXPOSURE_MODE,
    property::ISO_AUTO,
    property::ISO_AUTO_2,
    property::RECORDING_MEDIA,
    property::LIVE_VIEW,
    property::APPLICATION_MODE,
];

/// A property's value in words, by which property it is.
fn named(code: u16, value: i64) -> String {
    match code {
        common::APERTURE => aperture_name(value),
        property::SHUTTER_SPEED => match value {
            0xFFFF_FFFF => "bulb".into(),
            0xFFFF_FFFE => "flash sync".into(),
            0xFFFF_FFFD => "time".into(),
            _ => shutter_name(value),
        },
        common::EXPOSURE_TIME => match value {
            0xFFFF_FFFF => "bulb".into(),
            0xFFFF_FFFD => "time".into(),
            _ => format!("{} s", value as f64 / 1e4),
        },
        _ => value.to_string(),
    }
}

/// The value of a name for this property: one of those it lists, where
/// it lists them.
fn valued(property: &Property, name: &str) -> Option<i64> {
    match property.code {
        common::APERTURE => aperture_value(name),
        property::SHUTTER_SPEED => {
            let asked = Ratio::parse(name)?;
            property.list().iter().copied().find(|&v| {
                !matches!(v, 0xFFFF_FFFD..=0xFFFF_FFFF)
                    && Ratio::packed(v).is_some_and(|told| told.compare(asked).is_eq())
            })
        }
        common::EXPOSURE_TIME => {
            // Rounded by the camera, so the nearest it lists, within a
            // twentieth.
            let asked = Ratio::parse(name)?;
            let asked = asked.over as f64 / asked.under as f64 * 1e4;
            let far = |v: i64| (v as f64 - asked).abs();
            let near = property.list().iter().copied();
            near.min_by(|&a, &b| far(a).total_cmp(&far(b)))
                .filter(|&v| far(v) <= asked / 20.0)
        }
        _ => name.parse().ok(),
    }
}

/// The exposure modes the source names.
fn mode_name(value: i64) -> &'static str {
    match value {
        1 => "M",
        2 => "P",
        3 => "A",
        4 => "S",
        0x8010 => "auto",
        0x8050 => "U1",
        0x8051 => "U2",
        0x8052 => "U3",
        _ => "another",
    }
}

/// Whether the camera answered, if badly, and can be asked the next
/// thing.
fn is_answer(e: &Error) -> bool {
    e.response().is_some() || matches!(e, Error::Malformed(_))
}

/// The answers to a release or a setting that pass by themselves.
fn is_busy(e: &Error) -> bool {
    matches!(
        e.response(),
        Some(response::DEVICE_BUSY | answer::INVALID_STATUS | answer::SECOND_RELEASE)
    )
}

impl<T: Transport> Tether for Nikon<T> {
    type Wire = T;

    fn finish(mut self) -> Result<Session<T>> {
        if self.control {
            // A camera that still exposes would refuse.
            if let Err(e) = self.ready(self.waits.exposure) {
                log::debug!("before the end: {e}");
            }
            if let Err(e) = self.session.command(op::CHANGE_CAMERA_MODE, [0]) {
                log::warn!("the camera was not given its controls back: {e}");
            }
        }
        Ok(self.session)
    }

    fn poll(&mut self) -> Result<Vec<News>> {
        self.listen()?;
        self.sort();
        self.describe()?;
        while let Some(code) = self.stale.pop_first() {
            self.refresh(code)?;
            let news = match setting_of(code) {
                Some(which) => News::Changed(which),
                None => News::Other(format!("property {code:04x} = {:?}", self.number(code))),
            };
            self.news.push(news);
        }
        Ok(std::mem::take(&mut self.news))
    }

    /// Asked for focus in live view, it shoots without: the source found
    /// that the camera refuses otherwise.
    fn shoot(&mut self, mut focus: Focus) -> Result<()> {
        let speeds = codes_of(Setting::Shutter).iter();
        if speeds
            .filter_map(|&code| self.number(code))
            .any(|speed| HELD_OPEN.contains(&speed))
        {
            return Err(Error::Unsupported(
                "a bulb or time exposure from here".into(),
            ));
        }
        self.take_control()?;
        // What is in the queue is held for the next poll.
        self.listen()?;
        match self.ready(self.waits.retry) {
            // The last release's, not this one's.
            Ok(_) | Err(Error::NoFocus) => {}
            Err(e) => return Err(e),
        }
        if focus == Focus::Auto && self.in_live_view()? {
            log::warn!("the camera is in live view, so it is not asked to focus");
            focus = Focus::Leave;
        }
        match self.release(focus) {
            Err(e) if e.response() == Some(answer::OUT_OF_FOCUS) => return Err(Error::NoFocus),
            other => other?,
        }
        if !self.ready(self.waits.exposure)? {
            log::info!("still exposing; the frame comes later");
        }
        Ok(())
    }

    fn destination(&self) -> Option<Destination> {
        Some(self.to)
    }

    /// Only releases from here follow it, and the camera's setting stays
    /// what it was.
    fn set_destination(&mut self, to: Destination) -> Result<()> {
        let info = self.session.info();
        let able = match to {
            Destination::Card => info.does(op::CAPTURE) || info.does(standard::INITIATE_CAPTURE),
            Destination::Host => {
                info.does(op::CAPTURE)
                    || info.does(op::CAPTURE_TO_MEMORY)
                    || info.does(op::FOCUS_AND_CAPTURE_TO_MEMORY)
            }
            Destination::Both => false,
        };
        if !able {
            return Err(Error::Unsupported(
                match to {
                    Destination::Both => "the card and the computer at once",
                    _ => "a release to that destination",
                }
                .into(),
            ));
        }
        self.to = to;
        Ok(())
    }

    fn setting(&self, which: Setting) -> Reading {
        let Some(property) = self.property_of(which) else {
            return Reading::default();
        };
        let name = |value| named(property.code, value);
        Reading {
            now: property.now.map(name),
            choices: property.list().iter().map(|&v| name(v)).collect(),
            free: property.writable,
        }
    }

    /// Nothing is changed for it, so there is nothing to put back.
    fn put_back_destination(&mut self) -> Result<bool> {
        Ok(false)
    }

    fn set(&mut self, which: Setting, name: &str) -> Result<()> {
        let property = self
            .property_of(which)
            .ok_or_else(|| Error::Unsupported(format!("{which:?}")))?;
        let value = valued(property, name)
            .filter(|&value| property.takes(value))
            .ok_or_else(|| no_such(name, which))?;
        self.set_value(which, value)
    }

    fn value(&self, which: Setting) -> Option<i64> {
        self.property_of(which)?.now
    }

    fn set_value(&mut self, which: Setting, value: i64) -> Result<()> {
        if self.control
            && let Err(e) = self.ready(self.waits.exposure)
        {
            // It may still expose, and would refuse.
            log::debug!("before a setting: {e}");
        }
        let property = self
            .property_of(which)
            .ok_or_else(|| Error::Unsupported(format!("{which:?}")))?;
        let (code, data) = (property.code, pack(property.kind, value)?);
        self.insist(
            standard::SET_DEVICE_PROP_VALUE,
            Params::from([u32::from(code)]),
            Some(&data),
        )?;
        let began = Instant::now();
        loop {
            self.refresh(code)?;
            if self.number(code) == Some(value) {
                return Ok(());
            }
            if began.elapsed() >= self.waits.retry {
                return Err(Error::Ignored);
            }
            sleep(PAUSE);
        }
    }

    fn name(&mut self, frame: &Frame) -> Result<Option<String>> {
        // It was asked for with the frame's information.
        Ok(Some(frame.name.clone()).filter(|name| !name.is_empty()))
    }

    /// One from the memory that broke off is told of again, a few times.
    fn fetch(&mut self, frame: &Frame, limit: u64, sink: &mut dyn Write) -> Result<()> {
        let size = self.size(frame).and_then(|size| match size {
            size if size > limit => Err(Error::TooLarge(limit)),
            size => Ok(size),
        });
        let handle = frame.handle;
        if frame.storage.is_none() {
            let done = size.and_then(|size| self.session.object_once(handle, size, limit, sink));
            if done.is_err() {
                self.in_hand = None;
                self.failed += 1;
                // One the camera would not describe has nothing to gain.
                if self.failed < OFFERS && self.described.is_some() {
                    self.told.push_front(Told::new(handle, true));
                } else {
                    log::warn!("the frame in the memory is not offered again");
                    self.failed = 0;
                    self.given_up = self.described.take();
                }
            }
            return done;
        }
        let size = size?;
        if self.does(standard::GET_PARTIAL_OBJECT) {
            let part = standard::GET_PARTIAL_OBJECT;
            self.session.object_in_parts(part, handle, size, sink)
        } else if self.does(op::GET_PARTIAL_OBJECT) {
            // The offset and then the length, low halves first.
            let part = op::GET_PARTIAL_OBJECT;
            self.session.in_parts(part, size, sink, |from, want| {
                Params::from([handle, from, 0, want, 0])
            })
        } else {
            self.session.object(handle, size, sink)
        }
    }

    fn acknowledge(&mut self, frame: &Frame) -> Result<()> {
        if frame.storage.is_some() {
            return Ok(());
        }
        self.in_hand = None;
        self.failed = 0;
        // Handle 0 would be every frame in the memory.
        if frame.handle == 0 || !self.does(op::DELETE_FROM_MEMORY) {
            log::warn!("the camera has no way to let the frame go");
            return Ok(());
        }
        // One read may already have made place for the next, which is not
        // ours to drop.
        match self.session.object_info(frame.handle) {
            Ok(info)
                if (info.format, &info.name) == (frame.format, &frame.name)
                    && info.known_size().ok() == Some(frame.size) => {}
            Ok(_) => return Ok(()),
            Err(e) if is_answer(&e) => return Ok(()),
            Err(e) => return Err(e),
        }
        match self.session.command(op::DELETE_FROM_MEMORY, [frame.handle]) {
            Err(e) if e.response() == Some(response::INVALID_OBJECT) => Ok(()),
            other => other.map(drop),
        }
    }

    fn report(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(mode) = self.number(common::EXPOSURE_MODE) {
            lines.push(format!("Exposure mode: {} ({mode:#x})", mode_name(mode)));
        }
        for (what, code) in [
            ("Auto ISO", property::ISO_AUTO),
            ("Auto ISO", property::ISO_AUTO_2),
            ("Live view", property::LIVE_VIEW),
            (
                "Recording media, 0 the card and 1 the memory",
                property::RECORDING_MEDIA,
            ),
            ("Application mode", property::APPLICATION_MODE),
        ] {
            if let Some(value) = self.number(code) {
                lines.push(format!("{what} ({code:04x}): {value}"));
            }
        }
        let queue = [op::GET_EVENT_EXTENDED, op::GET_EVENT];
        lines.push(format!(
            "Releases: {}",
            listed(
                self,
                &[
                    op::CAPTURE,
                    op::FOCUS_AND_CAPTURE_TO_MEMORY,
                    op::CAPTURE_TO_MEMORY,
                    standard::INITIATE_CAPTURE,
                ]
            )
        ));
        lines.push(format!("Event queues: {}", listed(self, &queue)));
        lines.push(format!("Properties: {}", self.has.len()));
        lines
    }
}

fn listed<T: Transport>(nikon: &Nikon<T>, operations: &[u16]) -> String {
    let has: Vec<String> = operations
        .iter()
        .filter(|&&o| nikon.does(o))
        .map(|o| format!("{o:04x}"))
        .collect();
    if has.is_empty() {
        "none".into()
    } else {
        has.join(" ")
    }
}

#[cfg(test)]
mod tests;
