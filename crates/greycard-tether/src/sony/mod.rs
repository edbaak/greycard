//! Sony's operations: an Alpha whose USB connection is set to "PC
//! Remote". **Nothing here has met a camera.**
//!
//! The operation codes, the order of the calls, and what each number
//! means follow libgphoto2: `ptp.h` for the codes, `ptp.c`
//! (`ptp_sony_sdioconnect`, `ptp_sony_get_vendorpropcodes`, and
//! `ptp_sony_setdevicecontrolvaluea` and `b`), `library.c`
//! (`camera_sony_capture`, `camera_wait_for_event`, and the start in
//! `fixup_cached_deviceinfo`), and `config.c` for the settings
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2005 Mariusz Woloszyn,
//! 2003-2026 Marcus Meissner, 2005 Hubert Figuiere, 2006-2008 Linus
//! Walleij, 2007 Tero Saarni, and 2009-2024 Axel Waggershauser. The
//! code is ours.
//!
//! What is said there:
//!
//! - There are two versions of the protocol. The third (bodies of 2020
//!   and later) takes a value as it is; the second is walked to it, a
//!   step at a time.
//! - A release is two buttons pressed and let go again. Some bodies do
//!   not shoot for three seconds after the start.
//! - A frame for the computer waits in the camera's memory under one
//!   handle, 0xFFFFC001, and property 0xD215 counts them, from 0x8000.
//!   Asked for the handle with none there, the camera crashes. So it is
//!   never asked unless the last count said there is one.
//! - A frame leaves the memory as it is read, and is read whole.
//!   **So a transfer that breaks off may lose it.** A copy on the card
//!   ([`Destination::Both`]) is the safety there is.
//! - The objects on the card are not to be listed: the second version
//!   hangs.
//!
//! Where we differ from it:
//!
//! - It throws away a frame left in the memory before it shoots. We
//!   offer it as any other.
//! - It sets the camera to the computer's priority and leaves it so. We
//!   put back what was there.

pub(crate) mod properties;

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::codes::{event, property as common, response};
use crate::exposure::{Ratio, aperture_name, aperture_value, shutter_name};
use crate::maker::Maker;
use crate::props::{Form, Property, pack};
use crate::session::Session;
use crate::tether::{Destination, Focus, Frame, News, Reading, Setting, Tether, no_such};
use crate::transport::{Event, Transport};
use crate::wire::Reader;
use crate::{Error, Result};

/// Sony's operations.
pub mod op {
    /// Three phases of it make the connection.
    pub const CONNECT: u16 = 0x9201;
    /// The protocol's version, and the codes the device information
    /// leaves out.
    pub const GET_EXTENDED_INFO: u16 = 0x9202;
    /// A property's value, as it is ("control device A").
    pub const SET_PROPERTY: u16 = 0x9205;
    /// A button, or a step ("control device B").
    pub const CONTROL: u16 = 0x9207;
    pub const GET_ALL_PROPERTIES: u16 = 0x9209;
}

/// Sony's properties, beside the standard's.
pub mod property {
    pub const SHUTTER_SPEED: u16 = 0xD20D;
    /// How far the focus is: 1 none asked, 2 and 6 found, 3 not found.
    pub const FOCUS_FOUND: u16 = 0xD213;
    /// How many frames wait in the memory, from 0x8000.
    pub const IN_MEMORY: u16 = 0xD215;
    pub const BATTERY: u16 = 0xD218;
    pub const ISO: u16 = 0xD21E;
    /// 1 the computer, 0x10 the card, 0x11 both.
    pub const DESTINATION: u16 = 0xD222;
    /// The ISO again, on bodies of 2020 and later.
    pub const ISO_2: u16 = 0xD226;
    /// In the second version, a shutter speed that takes a value as it
    /// is. In the third, something else.
    pub const SHUTTER_SPEED_2: u16 = 0xD229;
    pub const JPEG_QUALITY: u16 = 0xD252;
    /// 1 raw, 2 raw and JPEG, 3 JPEG.
    pub const FILE_FORMAT: u16 = 0xD253;
    /// 1 for the computer's, by the source's name for it.
    pub const PRIORITY: u16 = 0xD25A;
    /// 1 the frame's own size, 2 a small one.
    pub const COMPUTER_SIZE: u16 = 0xD268;
    /// 0 off, 1 raw and JPEG, 2 JPEG, 3 raw, 4 raw and HEIF, 5 HEIF.
    pub const COMPUTER_FORMAT: u16 = 0xD269;
    pub const HALF_PRESS: u16 = 0xD2C1;
    pub const FULL_PRESS: u16 = 0xD2C2;
}

/// Sony's events.
mod code {
    pub const OBJECT_ADDED: u16 = 0xC201;
    pub const PROPERTY_CHANGED: u16 = 0xC203;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Second,
    Third,
}

/// The object format of a Sony raw.
pub const ARW: u16 = 0xB101;

/// The third version's number, which we ask for.
const THIRD: u16 = 0x012C;

/// The one handle of the frames in the memory.
const IN_MEMORY: u32 = 0xFFFF_C001;
const NONE_WAITING: i64 = 0x8000;

const PRESSED: i64 = 2;
const RELEASED: i64 = 1;
/// The standard's types for what we send.
const I8: u16 = 1;
const U8: u16 = 2;
const U16: u16 = 4;
const U32: u16 = 6;

const FASTER: i64 = 0x01;
const SLOWER: i64 = 0xFF;
/// More than there are thirds of a stop on any scale.
const STEPS: usize = 64;

/// The most the answer with every property may be.
const ANSWER: u64 = 1 << 20;
/// The most the extended information may be.
const INFO: u64 = 64 << 10;
/// How often the extended information is asked for while it is empty.
const TRIES: usize = 20;
/// How many events are read at one poll, and how many are held.
const EVENTS: usize = 256;
/// How often a frame that failed is offered again.
const OFFERS: u8 = 3;

#[derive(Clone, Copy)]
struct Waits {
    /// Between one question and the next.
    pause: Duration,
    /// Before the first release.
    settle: Duration,
    /// How long the button is held for the focus.
    focus: Duration,
    /// For a setting to show, or a busy camera to come free.
    retry: Duration,
    /// After a frame is read, how long the same count is taken for the
    /// one from before.
    count: Duration,
}

const WAITS: Waits = Waits {
    pause: Duration::from_millis(50),
    settle: Duration::from_secs(3),
    focus: Duration::from_secs(1),
    retry: Duration::from_secs(3),
    count: Duration::from_secs(2),
};

/// The product ids in "PC Remote" we have facts for (libgphoto2's
/// `library.c`). The ZV-E1 is not there.
pub fn known_body(product: u16) -> Option<&'static str> {
    Some(match product {
        0x0D18 => "a7S III",
        0x0D1C => "a1",
        0x0D2B => "a7C",
        0x0DA3 => "FX3",
        0x0DA7 => "a7 IV",
        0x0E0C => "a7R V",
        0x0E78 => "a6700",
        0x0E80 => "a9 III",
        0x0E8C => "a7C II",
        0x0EED => "a1 II",
        0x0F56 => "a7 V",
        _ => return None,
    })
}

/// The frame at the head of the camera's memory, and us.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    /// Not told of.
    New,
    Told,
    /// Read at this time, when the count stood so. The count may take a
    /// while to follow.
    Read(Instant, i64),
}

/// A Sony under remote control.
pub struct Sony<T> {
    session: Session<T>,
    protocol: Protocol,
    known: BTreeMap<u16, Property>,
    /// The settings' values when the caller last heard.
    heard: [Option<i64>; 3],
    held: VecDeque<Event>,
    head: Head,
    /// How often the head's transfer failed.
    failed: u8,
    /// The count when the caller last heard.
    waiting: i64,
    /// Buttons that are down, or may be.
    down: Vec<u16>,
    /// What to put back, noted before it is changed.
    before: Vec<(u16, u16, i64)>,
    began: Instant,
    waits: Waits,
}

impl<T: Transport> Sony<T> {
    /// Connect as a remote control does, and read every property.
    ///
    /// The camera's priority is changed to the computer's, as the source
    /// does; [`Tether::finish`] puts it back.
    pub fn start(session: Session<T>) -> Result<Sony<T>> {
        Sony::start_with(session, WAITS)
    }

    fn start_with(mut session: Session<T>, waits: Waits) -> Result<Sony<T>> {
        let protocol = match connect(&mut session, waits.pause) {
            Ok(protocol) => protocol,
            Err(e) => {
                session.abandon();
                return Err(e);
            }
        };
        let mut sony = Sony {
            session,
            protocol,
            known: BTreeMap::new(),
            heard: [None; 3],
            held: VecDeque::new(),
            head: Head::New,
            failed: 0,
            waiting: NONE_WAITING,
            down: Vec::new(),
            before: Vec::new(),
            began: Instant::now(),
            waits,
        };
        if let Err(e) = sony.begin() {
            sony.put_back();
            sony.session.abandon();
            return Err(e);
        }
        sony.heard = sony.settings();
        Ok(sony)
    }

    fn begin(&mut self) -> Result<()> {
        self.refresh()?;
        self.take_priority()?;
        self.refresh()
    }

    pub fn session(&self) -> &Session<T> {
        &self.session
    }

    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    fn take_priority(&mut self) -> Result<()> {
        // A body that does not tell it is taken to have been its own
        // master.
        let old = self.number(property::PRIORITY).unwrap_or(0);
        if old != 1 {
            self.before.push((property::PRIORITY, I8, old));
        }
        match self.send(op::SET_PROPERTY, property::PRIORITY, I8, 1) {
            Err(e) if e.response().is_some() => {
                log::info!("the computer's priority: {e}");
                self.before.clear();
                Ok(())
            }
            other => other,
        }
    }

    /// Put back what was changed, the last first. Each is tried.
    fn put_back(&mut self) {
        while let Some((code, kind, value)) = self.before.pop() {
            if let Err(e) = self.send(op::SET_PROPERTY, code, kind, value) {
                log::warn!("property {code:#06x} was not put back: {e}");
            }
        }
    }

    /// Let go of every button that is down. Each is tried, and one that
    /// fails stays noted.
    fn let_go(&mut self) -> Result<()> {
        let mut done = Ok(());
        let mut still = Vec::new();
        while let Some(button) = self.down.pop() {
            let released = self.send(op::CONTROL, button, U16, RELEASED);
            if released.is_err() {
                still.insert(0, button);
            }
            done = done.and(released);
        }
        self.down = still;
        done
    }

    fn press(&mut self, button: u16) -> Result<()> {
        // Noted first: it may be down though the answer is lost.
        self.down.push(button);
        self.send(op::CONTROL, button, U16, PRESSED)
    }

    /// Send a number to a property, asking again while the camera is
    /// busy.
    fn send(&mut self, operation: u16, code: u16, kind: u16, value: i64) -> Result<()> {
        let data = pack(kind, value)?;
        let began = Instant::now();
        loop {
            match self.session.send(operation, [u32::from(code)], &data) {
                Err(e)
                    if e.response() == Some(response::DEVICE_BUSY)
                        && began.elapsed() < self.waits.retry =>
                {
                    sleep(self.waits.pause);
                }
                other => return other.map(drop),
            }
        }
    }

    /// Ask for every property. A busy camera leaves what we know, but
    /// for the count of waiting frames.
    fn refresh(&mut self) -> Result<()> {
        let data = match self
            .session
            .dataset_within(op::GET_ALL_PROPERTIES, [], ANSWER)
        {
            Err(e) if e.response() == Some(response::DEVICE_BUSY) => {
                self.known.remove(&property::IN_MEMORY);
                return Ok(());
            }
            other => other?,
        };
        let mut known = BTreeMap::new();
        let read = properties::each(&data, self.protocol, |d| {
            known.insert(d.property.code, d.property);
        });
        if let Err((at, e)) = read {
            log::warn!("{e} at {at}, after {} properties", known.len());
        }
        // What is missing now is not taken from before: a count of
        // waiting frames that is out of date crashes the camera.
        self.known = known;
        Ok(())
    }

    fn number(&self, code: u16) -> Option<i64> {
        self.known.get(&code)?.now
    }

    fn settings(&self) -> [Option<i64>; 3] {
        SETTINGS.map(|which| self.property_of(which)?.now)
    }

    /// The property behind a setting: the first that this body has and
    /// lets be set, or else the first it has.
    fn property_of(&self, which: Setting) -> Option<&Property> {
        let codes: &[u16] = match (which, self.protocol) {
            (Setting::Iso, _) => &[property::ISO_2, property::ISO],
            (Setting::Aperture, _) => &[common::APERTURE],
            (Setting::Shutter, Protocol::Second) => {
                &[property::SHUTTER_SPEED_2, property::SHUTTER_SPEED]
            }
            (Setting::Shutter, Protocol::Third) => &[property::SHUTTER_SPEED],
        };
        let mut has = codes.iter().filter_map(|code| self.known.get(code));
        let first = has.clone().next();
        has.find(|p| p.writable).or(first)
    }

    fn settable(&self, which: Setting) -> Result<&Property> {
        self.property_of(which)
            .filter(|p| p.writable)
            .ok_or_else(|| Error::Unsupported(format!("{which:?} to be set in the mode it is in")))
    }

    /// Whether a frame waits in the memory that is not the one just
    /// read.
    fn is_waiting(&self) -> bool {
        let count = self.number(property::IN_MEMORY).unwrap_or(0);
        count > NONE_WAITING
            && match self.head {
                Head::Read(at, then) => count != then || at.elapsed() >= self.waits.count,
                Head::New | Head::Told => true,
            }
    }

    /// What the camera said unasked.
    fn listen(&mut self) -> Result<()> {
        while self.held.len() < EVENTS {
            match self.session.next_event(Duration::ZERO)? {
                Some(event) => self.held.push_back(event),
                None => break,
            }
        }
        Ok(())
    }

    /// Tell of the frame at the head of the memory, once.
    fn offer(&mut self, news: &mut Vec<News>) -> Result<()> {
        if self
            .number(property::IN_MEMORY)
            .is_some_and(|count| count <= NONE_WAITING)
        {
            // Empty, so the next is a new one.
            self.head = Head::New;
            self.failed = 0;
        }
        if self.head == Head::Told || !self.is_waiting() {
            return Ok(());
        }
        let info = match self.session.object_info(IN_MEMORY) {
            Ok(info) => info,
            // Asked again at the next poll.
            Err(e) if e.response().is_some() || matches!(e, Error::Malformed(_)) => {
                log::warn!("the frame in the memory: {e}");
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        self.head = Head::Told;
        news.push(News::Frame(Frame {
            handle: IN_MEMORY,
            storage: None,
            format: info.format,
            size: info.known_size().unwrap_or(0),
            name: info.name,
        }));
        Ok(())
    }

    /// Ask until `is` holds of what the camera says, or `within` is
    /// over. Whether it holds.
    fn until(&mut self, within: Duration, is: impl Fn(&Self) -> bool) -> Result<bool> {
        let began = Instant::now();
        loop {
            self.refresh()?;
            if is(self) {
                return Ok(true);
            }
            if began.elapsed() >= within {
                return Ok(false);
            }
            sleep(self.waits.pause);
        }
    }

    /// Walk a property to a value, a step at a time: `ahead` says which
    /// way it is from here, or none on arrival.
    fn walk(&mut self, code: u16, ahead: impl Fn(&Property) -> Option<i64>) -> Result<()> {
        let mut way = None;
        for _ in 0..STEPS {
            let Some(property) = self.known.get(&code) else {
                return Err(Error::Ignored);
            };
            let Some(from) = property.now else {
                return Err(Error::Ignored);
            };
            let Some(step) = ahead(property) else {
                return Ok(());
            };
            // Past it: the value is not one the camera has.
            if way.is_some_and(|way| way != step) {
                return Err(Error::Ignored);
            }
            way = Some(step);
            self.send(op::CONTROL, code, U8, step)?;
            if !self.until(self.waits.retry, |s| s.number(code) != Some(from))? {
                return Err(Error::Ignored);
            }
        }
        Err(Error::Ignored)
    }
}

/// The three phases of the connection.
fn connect<T: Transport>(session: &mut Session<T>, pause: Duration) -> Result<Protocol> {
    let info = session.info();
    if !Maker::Sony.fits(info) {
        return Err(Error::Unsupported("Sony's operations".into()));
    }
    if !info.does(op::CONNECT) || !info.does(op::GET_EXTENDED_INFO) {
        return Err(Error::Unsupported(
            "remote control while its USB connection is not set to PC Remote".into(),
        ));
    }
    session.dataset_within(op::CONNECT, [1, 0, 0], INFO)?;
    session.dataset_within(op::CONNECT, [2, 0, 0], INFO)?;
    let (protocol, codes) = extended_info(session, pause)?;
    for operation in [op::SET_PROPERTY, op::CONTROL, op::GET_ALL_PROPERTIES] {
        if !codes.contains(&operation) && !session.info().does(operation) {
            log::warn!("this camera does not list {operation:#06x}; it is tried all the same");
        }
    }
    session.dataset_within(op::CONNECT, [3, 0, 0], INFO)?;
    Ok(protocol)
}

/// The version and the codes, asked again while the answer is empty.
fn extended_info<T: Transport>(
    session: &mut Session<T>,
    pause: Duration,
) -> Result<(Protocol, Vec<u16>)> {
    for _ in 0..TRIES {
        let params = [u32::from(THIRD), 1];
        let data = session.dataset_within(op::GET_EXTENDED_INFO, params, INFO)?;
        let mut r = Reader::new(&data, "extended information");
        if let Ok(version) = r.u16() {
            let mut codes = r.u16s()?;
            // The controls. Some answers may end before them.
            codes.extend(r.u16s().unwrap_or_default());
            if !codes.is_empty() {
                log::info!("protocol {version}, {} codes", codes.len());
                let protocol = if version == THIRD {
                    Protocol::Third
                } else {
                    Protocol::Second
                };
                return Ok((protocol, codes));
            }
        }
        sleep(pause);
    }
    Err(Error::Malformed("extended information"))
}

const SETTINGS: [Setting; 3] = [Setting::Iso, Setting::Aperture, Setting::Shutter];

/// The ISO is the low 24 bits, and all of them set is auto. Above is
/// the noise reduction over several frames.
fn iso_name(value: i64) -> String {
    let (iso, several) = (value & 0xFF_FFFF, value >> 24);
    let iso = match iso {
        0xFF_FFFF => "auto".into(),
        iso => iso.to_string(),
    };
    match several {
        0 => iso,
        n => format!("{iso}, noise reduction {n}"),
    }
}

fn iso_value(name: &str) -> Option<i64> {
    match name {
        "auto" => Some(0xFF_FFFF),
        name => name.parse().ok().filter(|v| (1..0xFF_FFFF).contains(v)),
    }
}

/// A shutter speed as the third version writes it: whole seconds and
/// their parts in tenths, and fractions as they are.
fn shutter_value(name: &str) -> Option<i64> {
    let ratio = Ratio::parse(name)?;
    let (over, under) = match (ratio.over, ratio.under) {
        (1, under) => (1, under),
        // 1/1.3 is 10/13.
        (over @ 10, under) if name.contains('/') => (over, under),
        (over, under) => (
            (over * 10)
                .is_multiple_of(under)
                .then(|| over * 10 / under)?,
            10,
        ),
    };
    let (over, under) = (u16::try_from(over).ok()?, u16::try_from(under).ok()?);
    Some(i64::from(over) << 16 | i64::from(under))
}

fn same_speed(a: i64, b: i64) -> bool {
    matches!(
        (Ratio::packed(a), Ratio::packed(b)),
        (Some(a), Some(b)) if a.compare(b).is_eq()
    )
}

fn named(which: Setting, value: i64) -> String {
    match which {
        Setting::Iso => iso_name(value),
        Setting::Aperture => aperture_name(value),
        Setting::Shutter if value == 0 => "bulb".into(),
        Setting::Shutter => shutter_name(value),
    }
}

/// The value of a name: the property's own where it lists them.
fn valued(which: Setting, property: &Property, name: &str) -> Option<i64> {
    let asked = match which {
        Setting::Iso => iso_value(name),
        Setting::Aperture => aperture_value(name),
        Setting::Shutter => shutter_value(name),
    }?;
    match &property.form {
        Form::List(list) if !list.is_empty() => list
            .iter()
            .copied()
            .find(|&v| v == asked || (which == Setting::Shutter && same_speed(v, asked))),
        Form::Range { least, most, .. } => (least..=most).contains(&&asked).then_some(asked),
        Form::List(_) | Form::Unsaid | Form::Unkept => Some(asked),
    }
}

/// The exposure modes the source names, in the low 16 bits.
fn mode_name(value: i64) -> &'static str {
    match value & 0xFFFF {
        1 => "M",
        2 => "P",
        3 => "A",
        4 => "S",
        0x8000 => "auto",
        _ => "another",
    }
}

fn place(value: i64) -> Option<Destination> {
    Some(match value {
        0x01 => Destination::Host,
        0x10 => Destination::Card,
        0x11 => Destination::Both,
        _ => return None,
    })
}

impl<T: Transport> Tether for Sony<T> {
    type Wire = T;

    fn finish(mut self) -> Result<Session<T>> {
        if let Err(e) = self.let_go() {
            log::warn!("a button may still be down: {e}");
        }
        self.put_back();
        Ok(self.session)
    }

    fn poll(&mut self) -> Result<Vec<News>> {
        self.listen()?;
        self.refresh()?;
        let mut news = Vec::new();
        for Event { code, params, .. } in std::mem::take(&mut self.held) {
            match code {
                // Every property is read again anyway.
                code::PROPERTY_CHANGED | event::PROPERTY_CHANGED => {}
                code::OBJECT_ADDED => {
                    news.push(News::Other(format!("object {:08x} added", params.get(0))));
                }
                _ => news.push(News::Other(format!(
                    "event {code:04x} {:x?}",
                    params.as_slice()
                ))),
            }
        }
        let now = self.settings();
        for (i, which) in SETTINGS.into_iter().enumerate() {
            if now[i] != self.heard[i] {
                news.push(News::Changed(which));
            }
        }
        self.heard = now;
        if let Some(waiting) = self.number(property::IN_MEMORY)
            && waiting != self.waiting
        {
            self.waiting = waiting;
            news.push(News::Other(format!("frames in the memory: {waiting:#06x}")));
        }
        self.offer(&mut news)?;
        Ok(news)
    }

    /// The button is held until the focus is found, a second at most, so
    /// a camera set to shoot on and on will.
    fn shoot(&mut self, focus: Focus) -> Result<()> {
        while self.began.elapsed() < self.waits.settle {
            self.refresh()?;
            sleep(self.waits.pause);
        }
        self.refresh()?;
        if self.number(property::SHUTTER_SPEED) == Some(0) {
            return Err(Error::Unsupported("a bulb exposure from here".into()));
        }
        let manual = self.number(common::FOCUS_MODE) == Some(1);
        if focus == Focus::Leave && !manual {
            return Err(Error::Unsupported(
                "a release without focusing unless its focus mode is MF".into(),
            ));
        }
        let shot = self.press(property::HALF_PRESS).and_then(|()| {
            self.press(property::FULL_PRESS)?;
            if !manual {
                let found = |s: &Self| matches!(s.number(property::FOCUS_FOUND), Some(2 | 3));
                self.until(self.waits.focus, found)?;
            }
            Ok(())
        });
        // Whatever went wrong, no button stays down.
        let shot = shot.and(self.let_go());
        // Some bodies say this and shoot, so it is no error.
        if self.number(property::FOCUS_FOUND) == Some(3) {
            log::warn!("the camera says it did not focus");
        }
        shot
    }

    fn destination(&self) -> Option<Destination> {
        self.number(property::DESTINATION).and_then(place)
    }

    fn set_destination(&mut self, to: Destination) -> Result<()> {
        let value = match to {
            Destination::Host => 0x01,
            Destination::Card => 0x10,
            Destination::Both => 0x11,
        };
        let code = property::DESTINATION;
        self.refresh()?;
        let (kind, old) = match self.known.get(&code) {
            Some(Property { now, .. }) if *now == Some(value) => return Ok(()),
            Some(p) if p.takes(value) => (p.kind, p.now),
            _ => return Err(Error::Unsupported("that destination".into())),
        };
        let old = old.ok_or(Error::Malformed("destination"))?;
        // Only the first is the camera's own.
        if self.before.iter().all(|&(noted, ..)| noted != code) {
            self.before.push((code, kind, old));
        }
        self.send(op::SET_PROPERTY, code, kind, value)?;
        if self.until(self.waits.retry, |s| s.number(code) == Some(value))? {
            Ok(())
        } else {
            Err(Error::Ignored)
        }
    }

    fn put_back_destination(&mut self) -> Result<bool> {
        let code = property::DESTINATION;
        let Some(at) = self.before.iter().position(|b| b.0 == code) else {
            return Ok(false);
        };
        let (_, kind, old) = self.before[at];
        self.send(op::SET_PROPERTY, code, kind, old)?;
        if self.until(self.waits.retry, |s| s.number(code) == Some(old))? {
            self.before.remove(at);
            Ok(true)
        } else {
            Err(Error::Ignored)
        }
    }

    fn setting(&self, which: Setting) -> Reading {
        let Some(property) = self.property_of(which) else {
            return Reading::default();
        };
        Reading {
            now: property.now.map(|v| named(which, v)),
            choices: property.list().iter().map(|&v| named(which, v)).collect(),
            free: property.writable,
        }
    }

    fn set(&mut self, which: Setting, name: &str) -> Result<()> {
        self.refresh()?;
        let value = valued(which, self.settable(which)?, name);
        self.set_value(which, value.ok_or_else(|| no_such(name, which))?)
    }

    fn value(&self, which: Setting) -> Option<i64> {
        self.property_of(which)?.now
    }

    fn set_value(&mut self, which: Setting, value: i64) -> Result<()> {
        self.refresh()?;
        let property = self.settable(which)?;
        let (code, kind) = (property.code, property.kind);
        let is =
            move |now: i64| now == value || (which == Setting::Shutter && same_speed(now, value));
        let direct = self.protocol == Protocol::Third
            || matches!(code, property::ISO_2 | property::SHUTTER_SPEED_2);
        if !direct {
            return self.walk(code, |p| {
                let now = p.now?;
                if is(now) {
                    return None;
                }
                let at = |v| p.list().iter().position(|&listed| listed == v);
                let up = match (which, at(value), at(now)) {
                    // Up is a shorter time.
                    (Setting::Shutter, ..) => match (Ratio::packed(value), Ratio::packed(now)) {
                        (Some(to), Some(from)) => to.compare(from).is_lt(),
                        // To bulb, which is past the longest.
                        (None, _) => false,
                        // From bulb.
                        _ => true,
                    },
                    // Along the list: auto is its first and largest.
                    (_, Some(to), Some(from)) => to > from,
                    _ => value > now,
                };
                Some(if up { FASTER } else { SLOWER })
            });
        }
        // The source sends an aperture in 32 bits, though it is told in
        // 16.
        let kind = if which == Setting::Aperture {
            U32
        } else {
            kind
        };
        self.send(op::SET_PROPERTY, code, kind, value)?;
        if self.until(self.waits.retry, |s| s.number(code).is_some_and(is))? {
            Ok(())
        } else {
            Err(Error::Ignored)
        }
    }

    fn name(&mut self, frame: &Frame) -> Result<Option<String>> {
        // It was asked for with the frame's information.
        Ok(Some(frame.name.clone()).filter(|name| !name.is_empty()))
    }

    /// The camera drops the frame as it is read. One that broke off is
    /// told of again while the camera still counts it, a few times.
    fn fetch(&mut self, frame: &Frame, limit: u64, sink: &mut dyn Write) -> Result<()> {
        if self.head != Head::Told || frame.handle != IN_MEMORY || !self.is_waiting() {
            return Err(Error::Unsupported("a frame that does not wait".into()));
        }
        let count = self.number(property::IN_MEMORY).unwrap_or(0);
        let asked = (1..=limit).contains(&frame.size);
        let done = match frame.size {
            0 => Err(Error::NoSize),
            size if size > limit => Err(Error::TooLarge(limit)),
            size => self.session.object_once(IN_MEMORY, size, limit, sink),
        };
        if done.is_ok() {
            self.head = Head::Read(Instant::now(), count);
            self.failed = 0;
            return Ok(());
        }
        self.failed = self.failed.saturating_add(1);
        if self.failed < OFFERS {
            // It may be gone all the same, and the count behind.
            self.head = if asked {
                Head::Read(Instant::now(), count)
            } else {
                Head::New
            };
        } else {
            log::warn!("the frame in the memory is not offered again; those behind it wait");
        }
        done
    }

    /// Nothing to tell: the camera let it go as it was read.
    fn acknowledge(&mut self, _frame: &Frame) -> Result<()> {
        Ok(())
    }

    fn report(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "Protocol: {:?}, {} properties",
            self.protocol,
            self.known.len()
        )];
        if let Some(mode) = self.number(common::EXPOSURE_MODE) {
            lines.push(format!("Exposure mode: {} ({mode:#x})", mode_name(mode)));
        }
        for (what, code) in [
            ("Focus mode, 1 is manual", common::FOCUS_MODE),
            ("Drive mode, 1 is single", 0x5013),
            (
                "Destination, 1 computer, 10 card, 11 both",
                property::DESTINATION,
            ),
            (
                "File format, 1 raw, 2 raw and JPEG, 3 JPEG",
                property::FILE_FORMAT,
            ),
            ("JPEG quality", property::JPEG_QUALITY),
            (
                "Size sent to the computer, 1 is full",
                property::COMPUTER_SIZE,
            ),
            (
                "Sent to the computer, 1 raw and JPEG, 2 JPEG, 3 raw",
                property::COMPUTER_FORMAT,
            ),
            ("Frames in the memory", property::IN_MEMORY),
            ("Priority, 1 the computer", property::PRIORITY),
            ("Battery", property::BATTERY),
        ] {
            if let Some(p) = self.known.get(&code) {
                let list: Vec<String> = p.list().iter().map(|v| format!("{v:x}")).collect();
                lines.push(format!(
                    "{what} ({code:04x}): {} of [{}]{}",
                    p.now.map_or("not told".into(), |v| format!("{v:x}")),
                    list.join(" "),
                    if p.writable { "" } else { ", not to be set" }
                ));
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests;
