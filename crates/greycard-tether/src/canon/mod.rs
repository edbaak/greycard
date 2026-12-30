//! Canon's EOS operations: the remote session, its events, the release,
//! and a frame fetched as it is shot.
//!
//! An EOS keeps no standard property calls. It is put in remote mode,
//! and from then on it queues what changes; the queue is read by asking
//! for it, again and again. A queue nobody reads makes the body answer
//! "busy" to the rest.
//!
//! The operation codes and the order of the calls follow libgphoto2:
//! `ptp.h` for the codes, `config.c`
//! (`camera_prepare_canon_eos_capture` and its undoing) for the session,
//! and `library.c` (`camera_trigger_canon_eos_capture`,
//! `camera_canon_eos_capture`) for the release and the transfer
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2005 Mariusz Woloszyn,
//! 2003-2026 Marcus Meissner, 2005 Hubert Figuiere, 2006-2008 Linus
//! Walleij, and 2009-2024 Axel Waggershauser. The code is ours.
//!
//! That a busy body wants its queue read, and that a frame not yet
//! acknowledged blocks property writes, is FC.SDK's report
//! (<https://github.com/SharpAstro/FC.SDK>).
//!
//! Live view is not built. The facts for it: set
//! [`property::VIEWFINDER_OUTPUT`] to 2 (the computer), then ask
//! operation 0x9153 with 0x00200000, 0, 0 for each frame, a run of
//! `length, kind` blocks with a JPEG among them; "not ready" (0xA102)
//! is the answer until the first. The old output must be put back at
//! the end, for the body keeps it.

mod common;
pub mod events;
pub mod exposure;
pub mod format;

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::codes::{self, op as standard, response};
use crate::session::Session;
use crate::transport::Transport;
use crate::wire::Reader;
use crate::{Error, Result};
use events::{Event, Object, Options};
use format::{ImageFormat, Raw};

pub use crate::tether::{Destination, Focus};

/// Canon's operations.
pub mod op {
    /// The standard's partial read under Canon's number.
    pub const GET_PARTIAL_OBJECT: u16 = 0x9107;
    pub const SET_PROPERTY: u16 = 0x9110;
    pub const SET_REMOTE_MODE: u16 = 0x9114;
    pub const SET_EVENT_MODE: u16 = 0x9115;
    pub const GET_EVENT: u16 = 0x9116;
    pub const TRANSFER_COMPLETE: u16 = 0x9117;
    pub const HOST_CAPACITY: u16 = 0x911A;
    pub const KEEP_DEVICE_ON: u16 = 0x911D;
    pub const RELEASE_ON: u16 = 0x9128;
    pub const RELEASE_OFF: u16 = 0x9129;
}

/// Canon's properties.
pub mod property {
    pub const APERTURE: u32 = 0xD101;
    pub const SHUTTER_SPEED: u32 = 0xD102;
    pub const ISO: u32 = 0xD103;
    /// The mode dial: a number, whose list is empty where only the dial
    /// can turn it.
    pub const EXPOSURE_MODE: u32 = 0xD105;
    pub const AVAILABLE_SHOTS: u32 = 0xD11B;
    pub const DESTINATION: u32 = 0xD11C;
    pub const IMAGE_FORMAT: u32 = 0xD120;
    pub const IMAGE_FORMAT_CARD_1: u32 = 0xD121;
    pub const IMAGE_FORMAT_CARD_2: u32 = 0xD122;
    /// What the computer is sent. An R6 Mark II never tells of it: no
    /// value and no list, even with frames going to the computer. They
    /// come as [`IMAGE_FORMAT`] says.
    pub const IMAGE_FORMAT_HOST: u32 = 0xD123;
    pub const VIEWFINDER_OUTPUT: u32 = 0xD1B0;
    pub const FOCUS_INFO: u32 = 0xD1D3;

    pub fn is_image_format(property: u32) -> bool {
        (IMAGE_FORMAT..=IMAGE_FORMAT_HOST).contains(&property)
    }
}

/// Canon's raw file formats, as an object's format code.
pub mod object_format {
    pub const CR2: u16 = 0xB103;
    pub const CR3: u16 = 0xB108;
}

/// The value of [`property::DESTINATION`] for the computer alone, and
/// its bit where a card has a frame too. That is our reading: an R6
/// Mark II lists 1, 5, 2, 6, and 4, which fits it, with 1 and 2 each a
/// card. What sets those two apart is not known. A sum is set only on a
/// body that lists it, and not yet tried.
const HOST: u32 = 4;
/// What a body reports for its card where it lists no choices.
const CARD: u32 = 2;

/// How often a body is told to stay awake.
const KEEP_AWAKE: Duration = Duration::from_secs(10);

/// The most answers taken before the queue is called endless.
const ROUNDS: usize = 64;

const PAUSE: Duration = Duration::from_millis(50);

/// The most one answer of events may be. The lists in an R6 Mark II's
/// first come to 18 KB.
const ANSWER: u64 = 1 << 20;
/// How many bytes of events wait for the next [`Eos::poll`] before we
/// stop asking for more. The rest stay in the body's queue. A record is
/// eight bytes at least, so this is a limit on their number too.
const HELD: usize = 1 << 20;
/// The most properties whose values, and whose lists, are kept.
const PROPERTIES: usize = 2048;
/// The largest value kept, in bytes. Those we read are a few numbers.
const VALUE: usize = 4096;
/// The longest list kept.
const LIST: usize = 1024;

/// How many frames are remembered for the other card's copy to be known
/// by. The copy came within half a second of the first on an R6 Mark II;
/// this is a long burst's worth.
const REMEMBERED: usize = 256;

/// The product ids of the bodies we have facts for (libgphoto2's
/// `library.c`).
pub fn known_body(product: u16) -> Option<&'static str> {
    Some(match product {
        0x330B => "EOS R6 Mark II",
        0x3314 => "EOS R5 Mark II",
        0x3323 => "EOS R6 Mark III",
        _ => return None,
    })
}

/// How far the button is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Half = 1,
    Full = 2,
}

/// A Canon EOS in remote mode.
pub struct Eos<T> {
    session: Session<T>,
    values: BTreeMap<u32, Vec<u8>>,
    options: BTreeMap<u32, Options>,
    /// Events that came while we asked for something else, for the next
    /// [`Eos::poll`]: the camera's own shutter can fire at any time.
    held: Vec<Event>,
    /// The bytes they came in.
    held_bytes: usize,
    /// The last frames added to a card.
    told: VecDeque<Object>,
    /// The destination to put back at the end, once we changed it.
    destination_before: Option<u32>,
    awake: Instant,
}

impl<T: Transport> Eos<T> {
    /// Put the body in remote mode and read all it has to say. No
    /// setting is changed.
    pub fn start(session: Session<T>) -> Result<Eos<T>> {
        for needed in [
            op::SET_REMOTE_MODE,
            op::SET_EVENT_MODE,
            op::GET_EVENT,
            op::RELEASE_ON,
        ] {
            if !session.info().does(needed) {
                session.abandon();
                return Err(Error::Unsupported(format!(
                    "Canon's remote operation {needed:#06x}"
                )));
            }
        }
        let mut eos = Eos {
            session,
            values: BTreeMap::new(),
            options: BTreeMap::new(),
            held: Vec::new(),
            held_bytes: 0,
            told: VecDeque::new(),
            destination_before: None,
            awake: Instant::now(),
        };
        if let Err(e) = eos.begin() {
            // Its controls would stay half dead.
            if let Err(e) = eos.session.command(op::SET_REMOTE_MODE, [0]) {
                log::warn!("remote mode was not left: {e}");
            }
            eos.session.abandon();
            return Err(e);
        }
        Ok(eos)
    }

    fn begin(&mut self) -> Result<()> {
        self.session.command(op::SET_REMOTE_MODE, [1])?;
        self.session.command(op::SET_EVENT_MODE, [1])?;
        // The first answers can be empty when we ask too soon.
        for _ in 0..10 {
            self.drain()?;
            if !self.values.is_empty() {
                break;
            }
            sleep(PAUSE);
        }
        Ok(())
    }

    /// Put back what we changed and leave remote mode.
    pub fn finish(mut self) -> Result<Session<T>> {
        if let Err(e) = self.put_back_destination() {
            log::warn!("the capture destination was not put back: {e}");
        }
        // Each step is tried though the one before failed: a body left in
        // remote mode has its controls half dead. Off and on again:
        // libgphoto2 found that this wakes the body's screen.
        let mut done = self.drain();
        for (operation, mode) in [
            (op::SET_REMOTE_MODE, 0),
            (op::SET_REMOTE_MODE, 1),
            (op::SET_EVENT_MODE, 0),
        ] {
            done = done.and(self.session.command(operation, [mode]).map(drop));
        }
        done.map(|()| self.session)
    }

    /// Put the destination back now. Whether it had been changed. One
    /// that fails stays noted for [`Eos::finish`].
    pub fn put_back_destination(&mut self) -> Result<bool> {
        let Some(before) = self.destination_before else {
            return Ok(false);
        };
        // Its own value goes back whether or not it lists it.
        let value = before.to_le_bytes();
        self.write(property::DESTINATION, &value)?;
        self.values.insert(property::DESTINATION, value.to_vec());
        self.destination_before = None;
        Ok(true)
    }

    /// Ask once for what is new, and hold it. Whether there was any.
    /// Nothing is asked while too much is held.
    fn listen(&mut self) -> Result<bool> {
        if self.held_bytes >= HELD {
            log::warn!("{} events wait to be polled", self.held.len());
            return Ok(false);
        }
        if self.awake.elapsed() > KEEP_AWAKE {
            self.keep_awake()?;
        }
        let data = self.session.dataset_within(op::GET_EVENT, [], ANSWER)?;
        let mut events = events::read(&data);
        for event in &mut events {
            match event {
                Event::Property { property, value } => {
                    keep(&mut self.values, *property, value, value.len() <= VALUE);
                }
                Event::Options { property, options } => {
                    keep(&mut self.options, *property, options, options.len() <= LIST);
                }
                Event::Added(object) if is_frame(object) => {
                    if self.is_copy(object) {
                        log::info!(
                            "{:08x} is the other card's copy of a frame already told of",
                            object.handle
                        );
                        *event = Event::Copy(object.clone());
                    } else {
                        if self.told.len() == REMEMBERED {
                            self.told.pop_front();
                        }
                        self.told.push_back(object.clone());
                    }
                }
                _ => {}
            }
        }
        let any = !events.is_empty();
        self.held.extend(events);
        self.held_bytes += data.len();
        Ok(any)
    }

    /// Whether a frame is on one card what a frame just told of is on
    /// the other: a body that records to both announces it twice.
    ///
    /// The same name, format, and size on another card make it one, made
    /// at the same time where the records say. The body counts names up,
    /// so among the last few hundred frames a name comes again only as a
    /// copy, and the size keeps apart a raw and a C-RAW of one shot,
    /// which are two files worth having. A size of zero is none told.
    /// The times were the same in every pair we saw, but they go in
    /// steps of two seconds and may be the writing's, so one step apart
    /// will do: a frame kept twice is a nuisance, no more. The handles
    /// agree too, but for the top two bits, which are the card; but they
    /// hold the folder's number, and we do not know that both cards
    /// always count alike. How soon it came is not asked.
    fn is_copy(&self, object: &Object) -> bool {
        !object.name.is_empty()
            && object.size != 0
            && self.told.iter().any(|first| {
                first.storage != object.storage
                    && first.name == object.name
                    && first.format == object.format
                    && first.size == object.size
                    && match (first.taken, object.taken) {
                        (Some(a), Some(b)) => a.abs_diff(b) <= 2,
                        _ => true,
                    }
            })
    }

    /// What is new since the last call. Ask several times a second.
    pub fn poll(&mut self) -> Result<Vec<Event>> {
        self.listen()?;
        self.held_bytes = 0;
        Ok(std::mem::take(&mut self.held))
    }

    /// Listen until the queue is empty.
    fn drain(&mut self) -> Result<()> {
        for _ in 0..ROUNDS {
            if !self.listen()? {
                return Ok(());
            }
        }
        log::warn!("the camera's queue did not run dry");
        Ok(())
    }

    /// Hold off the body's own power off.
    pub fn keep_awake(&mut self) -> Result<()> {
        self.awake = Instant::now();
        if self.session.info().does(op::KEEP_DEVICE_ON) {
            self.session.command(op::KEEP_DEVICE_ON, [])?;
        }
        Ok(())
    }

    pub fn session(&self) -> &Session<T> {
        &self.session
    }

    /// A property's value, as last told, where it is a number.
    pub fn number(&self, property: u32) -> Option<u32> {
        let value = self.values.get(&property)?;
        Reader::new(value, "property").u32().ok()
    }

    pub fn image_format(&self, property: u32) -> Option<ImageFormat> {
        let value = self.values.get(&property)?;
        ImageFormat::read(&mut Reader::new(value, "image format")).ok()
    }

    /// What a property may be set to, as last told.
    pub fn options(&self, property: u32) -> Option<&Options> {
        self.options.get(&property)
    }

    /// Whether the body picks this property's value itself, by its mode:
    /// it lists nothing to choose, or a list the value it has is not in.
    pub fn picks(&self, property: u32) -> bool {
        match (self.options(property), self.number(property)) {
            (Some(Options::Values(list)), Some(now)) => !list.contains(&now),
            _ => false,
        }
    }

    /// Set a property that is a number. Refused here unless the body
    /// lists the value.
    pub fn set_number(&mut self, property: u32, value: u32) -> Result<()> {
        let listed = self
            .options(property)
            .is_none_or(|o| o.values().contains(&value));
        if !listed {
            return Err(Error::Unsupported(format!(
                "{value:#x} for property {property:#06x}"
            )));
        }
        self.write(property, &value.to_le_bytes())?;
        self.values.insert(property, value.to_le_bytes().to_vec());
        Ok(())
    }

    /// Record a raw file alone, where the body lists it.
    pub fn set_raw(&mut self, raw: Raw) -> Result<()> {
        let property = property::IMAGE_FORMAT;
        let format = self
            .options(property)
            .and_then(|o| o.formats().iter().find(|f| f.is_only(raw)))
            .cloned()
            .ok_or_else(|| Error::Unsupported(format!("{raw:?} raw files")))?;
        let value = format.write();
        self.write(property, &value)?;
        self.values.insert(property, value);
        Ok(())
    }

    /// A property's record: its length, its code, and its value. A body
    /// that says it is busy has its queue read and is asked again.
    fn write(&mut self, property: u32, value: &[u8]) -> Result<()> {
        let length = 8 + value.len() as u32;
        let mut data = length.to_le_bytes().to_vec();
        data.extend(property.to_le_bytes());
        data.extend_from_slice(value);
        let mut tries = 20;
        loop {
            match self.session.send(op::SET_PROPERTY, [], &data) {
                Err(e) if e.response() == Some(response::DEVICE_BUSY) && tries > 0 => {
                    tries -= 1;
                    sleep(PAUSE);
                    self.listen()?;
                }
                other => return other.map(drop),
            }
        }
    }

    pub fn destination(&self) -> Option<Destination> {
        match self.number(property::DESTINATION)? {
            HOST => Some(Destination::Host),
            both if both & HOST != 0 => Some(Destination::Both),
            _ => Some(Destination::Card),
        }
    }

    /// Send frames elsewhere. [`Eos::finish`] puts the old value back.
    /// The computer is added or taken away, and the card stays the one
    /// it was: where the body does not list that, this is refused.
    pub fn set_destination(&mut self, to: Destination) -> Result<()> {
        let before = self
            .number(property::DESTINATION)
            .ok_or_else(|| Error::Unsupported("a capture destination".into()))?;
        let listed = self.options(property::DESTINATION).map(Options::values);
        // The card in use now, or before we sent frames to the computer
        // alone.
        let card = [Some(before), self.destination_before]
            .into_iter()
            .flatten()
            .map(|value| value & !HOST)
            .find(|&card| card != 0);
        let value = match to {
            Destination::Host => HOST,
            Destination::Both => Some(card.unwrap_or(CARD) | HOST)
                .filter(|both| listed.is_some_and(|l| l.contains(both)))
                .ok_or_else(|| Error::Unsupported("the card and the computer at once".into()))?,
            Destination::Card => match (card, listed) {
                (Some(card), Some(l)) => {
                    Some(card).filter(|card| *card == before || l.contains(card))
                }
                (Some(card), None) => Some(card),
                (None, Some(l)) if l.contains(&CARD) => Some(CARD),
                // An older body's card may have another number.
                (None, Some(l)) => l.iter().copied().find(|&v| v & HOST == 0),
                (None, None) => Some(CARD),
            }
            .ok_or_else(|| Error::Unsupported("a card to record to".into()))?,
        };
        if value != before {
            // Noted first: the body may take it and the answer be lost.
            self.destination_before.get_or_insert(before);
            self.set_number(property::DESTINATION, value)?;
        }
        if to != Destination::Card {
            self.make_room()?;
        }
        Ok(())
    }

    /// Tell the body the computer has room, or it will not shoot to it,
    /// and wait until it counts shots again.
    fn make_room(&mut self) -> Result<()> {
        // Free clusters, bytes in each, and a flag: libgphoto2's
        // numbers, a terabyte.
        match self
            .session
            .command(op::HOST_CAPACITY, [0x0FFF_FFFF, 0x1000, 1])
        {
            Err(e) if e.response() != Some(response::DEVICE_BUSY) => return Err(e),
            _ => {}
        }
        for _ in 0..40 {
            self.drain()?;
            if self.number(property::AVAILABLE_SHOTS) != Some(0) {
                return Ok(());
            }
            sleep(PAUSE);
        }
        Err(Error::Timeout)
    }

    /// Press the button this far and hold it. [`Eos::release`] lets go.
    pub fn press(&mut self, press: Press, focus: Focus) -> Result<()> {
        let leave = u32::from(focus == Focus::Leave);
        let answer = self
            .session
            .command(op::RELEASE_ON, [press as u32, leave])?;
        log::debug!("{press:?} press: {:x?}", answer.params.as_slice());
        Ok(())
    }

    pub fn release(&mut self, press: Press) -> Result<()> {
        self.session
            .command(op::RELEASE_OFF, [press as u32])
            .map(drop)
    }

    /// Shoot one frame. It comes later, from [`Eos::poll`].
    ///
    /// The button is let go whatever goes wrong.
    pub fn shoot(&mut self, focus: Focus) -> Result<()> {
        self.drain()?;
        // Let go after a half press that failed too: some bodies stay
        // busy after one until their power is cut.
        let shot = self
            .press(Press::Half, focus)
            .and_then(|()| self.settle(focus))
            .and_then(|()| self.press(Press::Full, focus))
            .and_then(|()| self.release(Press::Full));
        let let_go = self.release(Press::Half);
        shot.and(let_go)
    }

    /// After a half press, give the body half a second to tell of its
    /// focus. The press itself waits for the lens, so this is only for
    /// the news; a body that says none is left to decide on its own.
    fn settle(&mut self, focus: Focus) -> Result<()> {
        let rounds = if focus == Focus::Auto { 10 } else { 2 };
        for _ in 0..rounds {
            let from = self.held.len();
            self.listen()?;
            let focused = self.held[from..].iter().any(|e| {
                matches!(e, Event::Property { property, .. } if *property == property::FOCUS_INFO)
            });
            if focused {
                break;
            }
            sleep(PAUSE);
        }
        Ok(())
    }

    /// A frame's name: the event's, or where that had none, what the
    /// body says when it is asked. None where it says none either.
    ///
    /// An R6 Mark II's record of a frame in its memory has no name. We
    /// have not yet seen how one answers for such a frame.
    pub fn name(&mut self, object: &Object) -> Result<Option<String>> {
        if !object.name.is_empty() {
            return Ok(Some(object.name.clone()));
        }
        match self.session.object_info(object.handle) {
            Ok(info) => Ok(Some(info.name).filter(|name| !name.is_empty())),
            Err(e) if e.response().is_some() || matches!(e, Error::Malformed(_)) => {
                log::warn!("{:08x} has no name to be had: {e}", object.handle);
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Fetch an object an event told of, of `limit` bytes at most. A
    /// frame in the camera's memory stays there until
    /// [`Eos::acknowledge`]. One whose size the body does not tell is an
    /// error: nothing would tell a whole one from none.
    pub fn fetch(&mut self, object: &Object, limit: u64, sink: &mut dyn Write) -> Result<()> {
        let size = match object.size {
            0 => self.session.object_info(object.handle)?.known_size()?,
            size => size,
        };
        if size > limit {
            return Err(Error::TooLarge(limit));
        }
        let info = self.session.info();
        if info.does(standard::GET_PARTIAL_OBJECT) {
            let part = standard::GET_PARTIAL_OBJECT;
            self.session
                .object_in_parts(part, object.handle, size, sink)
        } else if info.does(op::GET_PARTIAL_OBJECT) {
            let part = op::GET_PARTIAL_OBJECT;
            self.session
                .object_in_parts(part, object.handle, size, sink)
        } else {
            self.session.object(object.handle, size, sink)
        }
    }

    /// Tell the body a frame from its memory is safe here, once it is:
    /// the body then lets it go. A frame on a card needs none, and is
    /// not touched.
    pub fn acknowledge(&mut self, object: &Object) -> Result<()> {
        if object.storage.is_some() {
            return Ok(());
        }
        self.session
            .command(op::TRANSFER_COMPLETE, [object.handle])
            .map(drop)
    }
}

/// Keep what was told of a property, within the limits. What does not
/// fit leaves nothing: the value before it is no longer true.
fn keep<V: Clone>(kept: &mut BTreeMap<u32, V>, property: u32, value: &V, fits: bool) {
    if !fits {
        kept.remove(&property);
    } else if kept.len() < PROPERTIES || kept.contains_key(&property) {
        kept.insert(property, value.clone());
    }
}

/// Whether an object an event told of is a frame, not a folder.
pub fn is_frame(object: &Object) -> bool {
    object.format != codes::format::ASSOCIATION
}

#[cfg(test)]
mod tests {
    use super::events::{code, fixtures::*};
    use super::*;
    use crate::data::fixtures::{device_info, object_info};
    use crate::mock::{Mock, Step};
    use crate::session::PART;
    use crate::wire::build::words;

    const BOTH: u32 = HOST | CARD;

    const OPERATIONS: &[u16] = &[
        standard::GET_PARTIAL_OBJECT,
        op::SET_PROPERTY,
        op::SET_REMOTE_MODE,
        op::SET_EVENT_MODE,
        op::GET_EVENT,
        op::TRANSFER_COMPLETE,
        op::KEEP_DEVICE_ON,
        op::RELEASE_ON,
        op::RELEASE_OFF,
    ];

    fn events(records: &[Vec<u8>]) -> Step {
        Step::data(op::GET_EVENT, &[], answer(records))
    }

    fn quiet() -> Step {
        events(&[])
    }

    fn set(property: u32, value: u32) -> Step {
        Step::sent(op::SET_PROPERTY, &[], words(&[12, property, value]))
    }

    fn opened(operations: &[u16]) -> Session<Mock> {
        let info = device_info(0xB, "", "Canon.Inc", "Canon EOS R6m2", operations);
        Session::open(Mock::new([
            Step::ok(standard::OPEN_SESSION, &[1]),
            Step::data(standard::GET_DEVICE_INFO, &[], info),
        ]))
        .unwrap()
    }

    /// A body in remote mode that told `records` at the start.
    fn started(records: &[Vec<u8>]) -> Eos<Mock> {
        let mut session = opened(OPERATIONS);
        session.transport_mut().push([
            Step::ok(op::SET_REMOTE_MODE, &[1]),
            Step::ok(op::SET_EVENT_MODE, &[1]),
            // Asked too soon, then the news.
            quiet(),
            events(records),
            quiet(),
        ]);
        let mut eos = Eos::start(session).unwrap();
        eos.held.clear();
        eos.session.transport().finished();
        eos
    }

    fn then(eos: &mut Eos<Mock>, steps: impl IntoIterator<Item = Step>) {
        eos.session.transport_mut().push(steps);
    }

    fn on_the_card() -> Vec<Vec<u8>> {
        vec![
            property(property::DESTINATION, CARD),
            options(property::DESTINATION, &[CARD, HOST]),
            property(property::ISO, 0x48),
            options(property::ISO, &[0, 0x48, 0x50]),
        ]
    }

    #[test]
    fn a_remote_session_starts_and_ends() {
        let mut eos = started(&on_the_card());
        assert_eq!(eos.number(property::ISO), Some(0x48));
        assert_eq!(eos.destination(), Some(Destination::Card));
        then(
            &mut eos,
            [
                quiet(),
                Step::ok(op::SET_REMOTE_MODE, &[0]),
                Step::ok(op::SET_REMOTE_MODE, &[1]),
                Step::ok(op::SET_EVENT_MODE, &[0]),
                Step::ok(standard::CLOSE_SESSION, &[]),
            ],
        );
        eos.finish().unwrap().close().unwrap().finished();
    }

    #[test]
    fn remote_mode_is_left_though_a_step_fails() {
        let mut eos = started(&on_the_card());
        then(
            &mut eos,
            [
                Step::refused(op::GET_EVENT, &[], 0x2002),
                Step::refused(op::SET_REMOTE_MODE, &[0], 0x2002),
                Step::ok(op::SET_REMOTE_MODE, &[1]),
                Step::ok(op::SET_EVENT_MODE, &[0]),
            ],
        );
        assert!(eos.finish().is_err());
    }

    #[test]
    fn as_any_camera_each_setting_is_its_own_and_no_text_is_told() {
        use crate::tether::{News, Setting, Tether};
        let mut told = on_the_card();
        told.extend([
            property(property::APERTURE, 0x30),
            options(property::APERTURE, &[0x30, 0x38]),
            property(property::SHUTTER_SPEED, 0x70),
            options(property::SHUTTER_SPEED, &[0x78]),
        ]);
        let mut eos = started(&told);
        for (which, now, free) in [
            (Setting::Iso, "100", true),
            (Setting::Aperture, "5.6", true),
            (Setting::Shutter, "1/125", false),
        ] {
            let reading = Tether::setting(&eos, which);
            assert_eq!((reading.now.as_deref(), reading.free), (Some(now), free));
        }
        then(&mut eos, [set(property::APERTURE, 0x38)]);
        Tether::set(&mut eos, Setting::Aperture, "8").unwrap();

        let mut owner = words(&[0xD115]);
        owner.extend(b"Owner Q");
        let text = record(code::PROPERTY, &owner);
        let folder = added(8, codes::format::ASSOCIATION, 0, "OWNER");
        then(&mut eos, [events(&[text, folder])]);
        for news in Tether::poll(&mut eos).unwrap() {
            assert!(matches!(news, News::Other(_)));
            let shown = format!("{news:?}");
            assert!(
                !shown.contains("79, 119") && !shown.contains("OWNER"),
                "{shown}"
            );
        }
    }

    #[test]
    fn a_value_it_had_goes_back_though_it_is_not_listed() {
        let mut eos = started(&on_the_card());
        let (which, value) = (crate::tether::Setting::Iso, 0x63);
        then(&mut eos, [set(property::ISO, value)]);
        crate::tether::Tether::set_value(&mut eos, which, value.into()).unwrap();
        eos.session.transport().finished();
    }

    #[test]
    fn the_destination_goes_back_when_asked_and_once() {
        let mut eos = started(&on_the_card());
        assert!(!eos.put_back_destination().unwrap());
        eos.destination_before = Some(CARD);
        then(
            &mut eos,
            [
                set(property::DESTINATION, CARD).answered(0x2002),
                set(property::DESTINATION, CARD),
            ],
        );
        assert!(eos.put_back_destination().is_err());
        assert!(eos.put_back_destination().unwrap());
        assert!(!eos.put_back_destination().unwrap());
        eos.session.transport().finished();
    }

    #[test]
    fn a_body_without_the_remote_operations_is_refused_untouched() {
        let mut session = opened(&[standard::GET_OBJECT]);
        session
            .transport_mut()
            .push([Step::ok(standard::CLOSE_SESSION, &[])]);
        let left = session.transport().left.clone();
        assert!(matches!(Eos::start(session), Err(Error::Unsupported(_))));
        assert_eq!(left.get(), 0);
    }

    fn release_steps(focus: u32) -> [Step; 5] {
        [
            Step::ok(op::RELEASE_ON, &[1, focus]),
            events(&[property(property::FOCUS_INFO, 0)]),
            Step::ok(op::RELEASE_ON, &[2, focus]),
            Step::ok(op::RELEASE_OFF, &[2]),
            Step::ok(op::RELEASE_OFF, &[1]),
        ]
    }

    #[test]
    fn a_shot_to_the_card_is_fetched_and_left_there() {
        let mut eos = started(&on_the_card());
        let size = PART + 9;
        let raw: Vec<u8> = (0..size).map(|i| (i % 249) as u8).collect();
        then(&mut eos, [quiet()]);
        then(&mut eos, release_steps(0));
        then(
            &mut eos,
            [
                events(&[]),
                events(&[added_64(CARD_1, 0x91, u64::from(size), "A_0001.CR3")]),
                Step::data(
                    standard::GET_PARTIAL_OBJECT,
                    &[0x91, 0, PART],
                    raw[..PART as usize].to_vec(),
                ),
                Step::data(
                    standard::GET_PARTIAL_OBJECT,
                    &[0x91, PART, 9],
                    raw[PART as usize..].to_vec(),
                ),
            ],
        );
        eos.shoot(Focus::Auto).unwrap();
        // The focus news from the half press was held for us.
        assert!(matches!(eos.poll().unwrap()[..], [Event::Property { .. }]));
        let new = eos.poll().unwrap();
        let [Event::Added(object)] = &new[..] else {
            panic!("{new:?}")
        };
        assert!(is_frame(object));
        let mut got = Vec::new();
        eos.fetch(object, u64::MAX, &mut got).unwrap();
        assert!(got == raw);
        // Nothing is sent for a frame on the card.
        eos.acknowledge(object).unwrap();
        eos.session.transport().finished();
    }

    #[test]
    fn a_frame_on_both_cards_is_told_of_once() {
        // Handles as an R6 Mark II makes them: the card, the folder, the
        // file, and which file of the shot.
        let raw = added_64(CARD_1, 0x5190_0011, 7, "A_0001.CR3");
        let copy = added_64(CARD_2, 0x9190_0011, 7, "A_0001.CR3");
        let mut eos = started(&on_the_card());
        then(
            &mut eos,
            [
                events(&[raw]),
                quiet(),
                events(&[copy]),
                // The next shot's two in one answer, the other card
                // first.
                events(&[
                    added_64(CARD_2, 0x9190_0021, 7, "A_0002.CR3"),
                    added_64_at(TAKEN + 2, CARD_1, 0x5190_0021, 7, "A_0002.CR3"),
                ]),
            ],
        );
        let added = |events: &[Event]| match events {
            [Event::Added(o)] => o.handle,
            other => panic!("{other:?}"),
        };
        assert_eq!(added(&eos.poll().unwrap()), 0x5190_0011);
        assert_eq!(eos.poll().unwrap(), []);
        let new = eos.poll().unwrap();
        assert!(matches!(&new[..], [Event::Copy(o)] if o.handle == 0x9190_0011));
        let new = eos.poll().unwrap();
        assert!(matches!(&new[..], [Event::Added(_), Event::Copy(_)]));
        eos.session.transport().finished();
    }

    #[test]
    fn frames_that_differ_are_not_taken_for_copies() {
        let mut eos = started(&on_the_card());
        then(
            &mut eos,
            [events(&[
                added_64(CARD_1, 0x5190_0011, 7, "A_0001.CR3"),
                // A smaller raw of the same shot, the shot's JPEG, and
                // the next shot.
                added_64(CARD_2, 0x9190_0011, 5, "A_0001.CR3"),
                added_64(CARD_2, 0x9190_0012, 7, "A_0001.JPG"),
                added_64(CARD_2, 0x9190_0021, 7, "A_0002.CR3"),
                // The same name and size in another format, and at
                // another time.
                added_64_long(0x9190_0013, 0xB10B, 7, "A_0001.CR3"),
                added_64_at(TAKEN + 4, CARD_2, 0x9190_0014, 7, "A_0001.CR3"),
                // The same name again on the one card, two of no
                // size, and two of no name.
                added_64(CARD_1, 0x5194_0011, 7, "A_0001.CR3"),
                added_64(CARD_1, 0x5190_0041, 0, "A_0004.CR3"),
                added_64(CARD_2, 0x9190_0041, 0, "A_0004.CR3"),
                added_64(CARD_1, 0x5190_0031, 7, ""),
                added_64(CARD_2, 0x9190_0031, 7, ""),
            ])],
        );
        let new = eos.poll().unwrap();
        assert_eq!(new.len(), 11);
        assert!(new.iter().all(|e| matches!(e, Event::Added(_))), "{new:?}");
    }

    #[test]
    fn a_frame_the_body_will_not_name_goes_without() {
        let mut eos = started(&on_the_card());
        then(
            &mut eos,
            [
                events(&[transfer_64(0x20, 3, "")]),
                Step::refused(standard::GET_OBJECT_INFO, &[0x20], 0x2009),
                Step::data(
                    standard::GET_OBJECT_INFO,
                    &[0x20],
                    object_info(0xB108, 3, ""),
                ),
            ],
        );
        let new = eos.poll().unwrap();
        let [Event::Transfer(object)] = &new[..] else {
            panic!("{new:?}")
        };
        assert_eq!(eos.name(object).unwrap(), None);
        assert_eq!(eos.name(object).unwrap(), None);
        eos.session.transport().finished();
    }

    #[test]
    fn a_shutter_the_body_picks_is_known_from_its_list() {
        let mut records = on_the_card();
        records.extend([
            property(property::SHUTTER_SPEED, 0x70),
            options(property::SHUTTER_SPEED, &[exposure::SHUTTER_NOT_OURS]),
        ]);
        let mut eos = started(&records);
        assert!(eos.picks(property::SHUTTER_SPEED));
        assert!(!eos.picks(property::ISO));
        // Nothing is sent.
        assert!(matches!(
            eos.set_number(property::SHUTTER_SPEED, 0x70),
            Err(Error::Unsupported(_))
        ));
        eos.session.transport().finished();
        then(
            &mut eos,
            [events(&[options(property::SHUTTER_SPEED, &[0x6D, 0x70])])],
        );
        eos.poll().unwrap();
        assert!(!eos.picks(property::SHUTTER_SPEED));
    }

    #[test]
    fn a_shot_to_the_computer_is_fetched_acknowledged_and_the_card_put_back() {
        let mut eos = started(&on_the_card());
        then(
            &mut eos,
            [
                set(property::DESTINATION, HOST),
                Step::ok(op::HOST_CAPACITY, &[0x0FFF_FFFF, 0x1000, 1]),
                events(&[property(property::AVAILABLE_SHOTS, 0)]),
                quiet(),
                events(&[property(property::AVAILABLE_SHOTS, 999)]),
                quiet(),
            ],
        );
        eos.set_destination(Destination::Host).unwrap();
        eos.held.clear();
        let info = object_info(0xB108, 3, "A_0002.CR3");
        then(
            &mut eos,
            [
                events(&[transfer_64(0x20, 3, "")]),
                Step::data(standard::GET_OBJECT_INFO, &[0x20], info),
                Step::data(standard::GET_PARTIAL_OBJECT, &[0x20, 0, 3], vec![1, 2, 3]),
                Step::ok(op::TRANSFER_COMPLETE, &[0x20]),
            ],
        );
        let new = eos.poll().unwrap();
        let [Event::Transfer(object)] = &new[..] else {
            panic!("{new:?}")
        };
        assert_eq!(eos.name(object).unwrap().unwrap(), "A_0002.CR3");
        let mut got = Vec::new();
        eos.fetch(object, u64::MAX, &mut got).unwrap();
        assert_eq!(got, [1, 2, 3]);
        eos.acknowledge(object).unwrap();
        then(
            &mut eos,
            [
                set(property::DESTINATION, CARD),
                quiet(),
                Step::ok(op::SET_REMOTE_MODE, &[0]),
                Step::ok(op::SET_REMOTE_MODE, &[1]),
                Step::ok(op::SET_EVENT_MODE, &[0]),
            ],
        );
        eos.finish().unwrap().transport().finished();
    }

    #[test]
    fn both_places_are_asked_for_only_where_the_body_lists_them() {
        let mut eos = started(&on_the_card());
        assert!(matches!(
            eos.set_destination(Destination::Both),
            Err(Error::Unsupported(_))
        ));
        eos.session.transport().finished();
    }

    #[test]
    fn a_destination_is_read_from_a_list_with_two_cards() {
        // The list of an R6 Mark II.
        let list = options(property::DESTINATION, &[1, 5, CARD, BOTH, HOST]);
        let mut eos = started(&[property(property::DESTINATION, CARD), list]);
        // Already there: nothing is sent.
        eos.set_destination(Destination::Card).unwrap();
        for (value, is) in [
            (1, Destination::Card),
            (5, Destination::Both),
            (BOTH, Destination::Both),
            (HOST, Destination::Host),
        ] {
            then(&mut eos, [set(property::DESTINATION, value)]);
            eos.set_number(property::DESTINATION, value).unwrap();
            assert_eq!(eos.destination(), Some(is));
        }
        then(&mut eos, [set(property::DESTINATION, CARD)]);
        eos.set_destination(Destination::Card).unwrap();
        eos.session.transport().finished();
    }

    #[test]
    fn a_destination_the_body_took_and_did_not_confirm_is_put_back() {
        let mut eos = started(&on_the_card());
        then(
            &mut eos,
            [
                set(property::DESTINATION, HOST).answered(0x2002),
                set(property::DESTINATION, CARD),
                quiet(),
                Step::ok(op::SET_REMOTE_MODE, &[0]),
                Step::ok(op::SET_REMOTE_MODE, &[1]),
                Step::ok(op::SET_EVENT_MODE, &[0]),
            ],
        );
        assert!(eos.set_destination(Destination::Host).is_err());
        eos.finish().unwrap().transport().finished();
    }

    #[test]
    fn a_card_the_list_leaves_out_is_not_traded_for_another() {
        let list = options(property::DESTINATION, &[CARD, BOTH, HOST]);
        for (now, to) in [(1, Destination::Both), (5, Destination::Card)] {
            let mut eos = started(&[property(property::DESTINATION, now), list.clone()]);
            let e = eos.set_destination(to).unwrap_err();
            assert!(matches!(e, Error::Unsupported(_)));
            eos.session.transport().finished();
        }
    }

    #[test]
    fn events_wait_in_the_camera_while_too_many_are_held() {
        let mut eos = started(&on_the_card());
        let many = vec![record(0xC1FF, &[]); HELD / 8 - 1];
        let busy = || set(property::ISO, 0x50).answered(response::DEVICE_BUSY);
        then(
            &mut eos,
            [
                busy(),
                events(&many),
                // Held full: the queue is left alone.
                busy(),
                set(property::ISO, 0x50),
            ],
        );
        eos.set_number(property::ISO, 0x50).unwrap();
        eos.session.transport().finished();
        then(&mut eos, [quiet()]);
        assert_eq!(eos.poll().unwrap().len(), many.len());
        // Room again.
        eos.poll().unwrap();
        eos.session.transport().finished();
        then(&mut eos, [events(&vec![record(0xC1FF, &[]); HELD / 8])]);
        assert!(matches!(eos.poll(), Err(Error::TooLarge(ANSWER))));
    }

    #[test]
    fn what_is_kept_of_properties_has_a_limit() {
        let mut eos = started(&on_the_card());
        let before = eos.values.len();
        let more: Vec<_> = (0..PROPERTIES as u32 + 5)
            .flat_map(|n| [property(0x1_0000 + n, n), options(0x1_0000 + n, &[n])])
            .collect();
        let mut long = property::ISO.to_le_bytes().to_vec();
        long.resize(4 + VALUE + 1, 0);
        then(
            &mut eos,
            [
                events(&more),
                // One already known is still kept up.
                events(&[property(property::ISO, 0x50)]),
                events(&[
                    record(events::code::PROPERTY, &long),
                    options(property::ISO, &vec![0; LIST + 1]),
                ]),
            ],
        );
        assert!(before < PROPERTIES);
        eos.poll().unwrap();
        assert_eq!(eos.values.len(), PROPERTIES);
        assert_eq!(eos.options.len(), PROPERTIES);
        eos.poll().unwrap();
        assert_eq!(eos.number(property::ISO), Some(0x50));
        // Too long to keep, and the old one is not true any more.
        eos.poll().unwrap();
        assert_eq!(eos.number(property::ISO), None);
        assert!(eos.options(property::ISO).is_none());
    }

    #[test]
    fn a_frame_larger_than_the_caller_allows_is_not_asked_for() {
        let mut eos = started(&on_the_card());
        then(
            &mut eos,
            [
                events(&[transfer_64(0x20, 9, ""), transfer_64(0x30, 0, "")]),
                Step::data(
                    standard::GET_OBJECT_INFO,
                    &[0x30],
                    object_info(0xB108, 9, ""),
                ),
                Step::data(
                    standard::GET_OBJECT_INFO,
                    &[0x30],
                    object_info(0xB108, u32::MAX, ""),
                ),
            ],
        );
        let new = eos.poll().unwrap();
        let [Event::Transfer(told), Event::Transfer(untold)] = &new[..] else {
            panic!("{new:?}")
        };
        let mut fetch = |object, limit| eos.fetch(object, limit, &mut Vec::new());
        assert!(matches!(fetch(told, 8), Err(Error::TooLarge(8))));
        assert!(matches!(fetch(untold, 8), Err(Error::TooLarge(8))));
        assert!(matches!(fetch(untold, u64::MAX), Err(Error::NoSize)));
        eos.session.transport().finished();
    }

    #[test]
    fn a_failed_press_lets_the_button_go() {
        let mut eos = started(&on_the_card());
        then(
            &mut eos,
            [
                quiet(),
                Step::ok(op::RELEASE_ON, &[1, 1]),
                quiet(),
                quiet(),
                Step::refused(op::RELEASE_ON, &[2, 1], 0xA005),
                Step::ok(op::RELEASE_OFF, &[1]),
            ],
        );
        let e = eos.shoot(Focus::Leave).unwrap_err();
        assert_eq!(e.response(), Some(0xA005));
        then(
            &mut eos,
            [
                quiet(),
                Step::refused(op::RELEASE_ON, &[1, 0], response::DEVICE_BUSY),
                Step::ok(op::RELEASE_OFF, &[1]),
            ],
        );
        let e = eos.shoot(Focus::Auto).unwrap_err();
        assert_eq!(e.response(), Some(response::DEVICE_BUSY));
        eos.session.transport().finished();
    }

    #[test]
    fn a_setting_is_sent_when_listed_and_again_when_busy() {
        let mut eos = started(&on_the_card());
        let busy = set(property::ISO, 0x50).answered(response::DEVICE_BUSY);
        then(&mut eos, [busy, quiet(), set(property::ISO, 0x50)]);
        eos.set_number(property::ISO, 0x50).unwrap();
        assert_eq!(eos.number(property::ISO), Some(0x50));
        assert!(eos.set_number(property::ISO, 0x51).is_err());
        eos.session.transport().finished();
    }

    #[test]
    fn a_frame_shot_while_a_setting_waits_is_not_lost() {
        let mut eos = started(&on_the_card());
        let busy = set(property::ISO, 0x50).answered(response::DEVICE_BUSY);
        let frame = events(&[added(0x91, 0xB108, 7, "A_0001.CR3")]);
        then(&mut eos, [busy, frame, set(property::ISO, 0x50), quiet()]);
        eos.set_number(property::ISO, 0x50).unwrap();
        assert!(matches!(eos.poll().unwrap()[..], [Event::Added(_)]));
    }

    #[test]
    fn the_raw_format_is_chosen_from_the_bodys_own_list() {
        let jpeg = [1, 16, 1, 0, 3];
        let compact = [1, 16, 6, 0, 3];
        let mut body = words(&[property::IMAGE_FORMAT, 3, 2]);
        body.extend(words(&jpeg));
        body.extend(words(&compact));
        let mut eos = started(&[
            property(property::DESTINATION, CARD),
            record(events::code::OPTIONS, &body),
        ]);
        let mut sent = words(&[28, property::IMAGE_FORMAT]);
        sent.extend(words(&compact));
        then(&mut eos, [Step::sent(op::SET_PROPERTY, &[], sent)]);
        eos.set_raw(Raw::Compact).unwrap();
        assert!(matches!(
            eos.set_raw(Raw::Plain),
            Err(Error::Unsupported(_))
        ));
        let now = eos.image_format(property::IMAGE_FORMAT).unwrap();
        assert_eq!(now.to_string(), "C-RAW");
        eos.session.transport().finished();
    }
}
