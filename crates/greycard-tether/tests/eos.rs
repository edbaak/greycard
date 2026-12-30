//! What an EOS is asked for its destination, and what becomes of a
//! frame without a size.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use greycard_tether::canon::events::Event;
use greycard_tether::canon::{Destination, Eos, op, property};
use greycard_tether::session::Session;
use greycard_tether::transport::{Command, Data, Event as BusEvent, Response, Transport};
use greycard_tether::wire::Params;
use greycard_tether::{Error, Result};

fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn record(code: u32, body: &[u8]) -> Vec<u8> {
    let mut out = words(&[8 + body.len() as u32, code]);
    out.extend_from_slice(body);
    out
}

#[derive(Default)]
struct State {
    /// Answers to GetEvent; empty after that.
    events: VecDeque<Vec<u8>>,
    /// The size GetObjectInfo gives.
    info_size: u32,
    /// Each operation asked, with its first parameter.
    asked: Vec<(u16, u32)>,
    /// An operation to refuse.
    refuse: Option<u16>,
    /// Each property set.
    set: Vec<(u32, u32)>,
}

#[derive(Clone, Default)]
struct Body(Rc<RefCell<State>>);

fn device_info() -> Vec<u8> {
    let ops = [
        0x101Bu16,
        op::SET_PROPERTY,
        op::SET_REMOTE_MODE,
        op::SET_EVENT_MODE,
        op::GET_EVENT,
        op::RELEASE_ON,
    ];
    let mut out = vec![100, 0, 6, 0, 0, 0, 100, 0, 0, 0, 0];
    out.extend(words(&[ops.len() as u32]));
    out.extend(ops.iter().flat_map(|o| o.to_le_bytes()));
    out.extend(words(&[0, 0, 0, 0]));
    out
}

impl Transport for Body {
    fn transact(&mut self, command: &Command, data: Data<'_>) -> Result<Response> {
        let mut state = self.0.borrow_mut();
        state.asked.push((command.operation, command.params.get(0)));
        match data {
            Data::In { sink, .. } => {
                let bytes = match command.operation {
                    0x1001 => device_info(),
                    op::GET_EVENT => state.events.pop_front().unwrap_or(words(&[8, 0])),
                    0x1008 => {
                        let mut info = words(&[0, 0xB108, state.info_size]);
                        info.resize(54, 0);
                        info
                    }
                    0x101B => vec![7; command.params.get(2) as usize],
                    _ => Vec::new(),
                };
                sink.write_all(&bytes).map_err(Error::Write)?;
            }
            Data::Out(sent) if command.operation == op::SET_PROPERTY => {
                let word = |at: usize| u32::from_le_bytes(sent[at..at + 4].try_into().unwrap());
                state.set.push((word(4), word(8)));
            }
            _ => {}
        }
        Ok(Response {
            code: if state.refuse == Some(command.operation) {
                0x2002
            } else {
                0x2001
            },
            params: Params::default(),
        })
    }
    fn next_event(&mut self, _: Duration) -> Result<Option<BusEvent>> {
        Ok(None)
    }
    fn reset(&mut self) -> Result<()> {
        Ok(())
    }
}

fn started(destination: u32) -> (Eos<Body>, Body) {
    let body = Body::default();
    let mut told = record(0xC189, &words(&[property::DESTINATION, destination]));
    told.extend(record(
        0xC18A,
        &words(&[property::DESTINATION, 3, 5, 1, 5, 2, 6, 4]),
    ));
    body.0.borrow_mut().events.push_back(told);
    let mut eos = Eos::start(Session::open(body.clone()).unwrap()).unwrap();
    eos.poll().unwrap();
    (eos, body)
}

/// A start that fails does not leave the body in remote mode.
#[test]
fn a_failed_start_leaves_remote_mode() {
    let body = Body::default();
    body.0.borrow_mut().refuse = Some(op::GET_EVENT);
    assert!(Eos::start(Session::open(body.clone()).unwrap()).is_err());
    let asked = &body.0.borrow().asked;
    // And then the session is closed.
    let end = &asked[asked.len() - 2..];
    assert_eq!(end, [(op::SET_REMOTE_MODE, 0), (0x1003, 0)]);
}

/// To the computer and back leaves the body on the card it was on.
#[test]
fn the_card_after_the_computer_is_the_one_from_before() {
    let (mut eos, body) = started(1);
    eos.set_destination(Destination::Host).unwrap();
    eos.set_destination(Destination::Card).unwrap();
    assert_eq!(
        body.0.borrow().set,
        [(property::DESTINATION, 4), (property::DESTINATION, 1)]
    );
}

/// From "card 1's number and the computer", the card is still that one.
#[test]
fn dropping_the_computer_keeps_the_card() {
    let (mut eos, body) = started(5);
    eos.set_destination(Destination::Card).unwrap();
    assert_eq!(body.0.borrow().set, [(property::DESTINATION, 1)]);
}

/// Adding the computer keeps the card too.
#[test]
fn adding_the_computer_keeps_the_card() {
    let (mut eos, body) = started(1);
    eos.set_destination(Destination::Both).unwrap();
    assert_eq!(body.0.borrow().set, [(property::DESTINATION, 5)]);
}

/// On 1, Card sends nothing.
#[test]
fn the_card_it_is_on_is_left_alone() {
    let (mut eos, body) = started(1);
    eos.set_destination(Destination::Card).unwrap();
    assert_eq!(body.0.borrow().set, []);
}

fn added(card: u32, handle: u32, size: u64, name: &str) -> Vec<u8> {
    let mut body = words(&[handle, card, 0xB108, 0, 0x20]);
    body.extend(size.to_le_bytes());
    body.extend(words(&[0, 0]));
    let mut field = [0; 16];
    field[..name.len()].copy_from_slice(name.as_bytes());
    body.extend(field);
    body.extend(words(&[handle]));
    record(0xC1A7, &body)
}

/// A size of zero is "not told", so it can match nothing.
#[test]
fn two_frames_of_no_size_are_not_one() {
    let (mut eos, body) = started(2);
    let mut told = added(0x1_0001, 0x5190_0011, 0, "A_0001.CR3");
    told.extend(added(0x2_0001, 0x9190_0011, 0, "A_0001.CR3"));
    body.0.borrow_mut().events.push_back(told);
    let new = eos.poll().unwrap();
    assert!(new.iter().all(|e| matches!(e, Event::Added(_))), "{new:?}");
}

/// A frame nobody knows the size of is not fetched as nothing: the
/// caller would acknowledge it, and the body would drop the only copy.
#[test]
fn a_frame_of_no_size_is_an_error() {
    let (mut eos, body) = started(2);
    let mut transfer = words(&[0x20, 0xB108, 0, 0, 0, 0x20]);
    transfer.extend([0; 20]);
    body.0
        .borrow_mut()
        .events
        .push_back(record(0xC1A9, &transfer));
    let new = eos.poll().unwrap();
    let [Event::Transfer(object)] = &new[..] else {
        panic!("{new:?}")
    };
    let mut got = Vec::new();
    assert!(
        eos.fetch(object, u64::MAX, &mut got).is_err(),
        "{} bytes",
        got.len()
    );
}
