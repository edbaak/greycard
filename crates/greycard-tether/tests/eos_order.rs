//! What an EOS is sent at the end, and that no frame is lost from its
//! queue.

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

fn started_with(now: u32, list: &[u32]) -> (Eos<Body>, Body) {
    let body = Body::default();
    let mut told = record(0xC189, &words(&[property::DESTINATION, now]));
    let mut entries = vec![property::DESTINATION, 3, list.len() as u32];
    entries.extend(list);
    told.extend(record(0xC18A, &words(&entries)));
    body.0.borrow_mut().events.push_back(told);
    let mut eos = Eos::start(Session::open(body.clone()).unwrap()).unwrap();
    eos.poll().unwrap();
    (eos, body)
}

/// What the body was on at the start is put back though its list leaves
/// it out.
#[test]
fn the_first_destination_is_put_back_though_not_listed() {
    let (mut eos, body) = started_with(1, &[2, 6, 4]);
    eos.set_destination(Destination::Host).unwrap();
    eos.finish().unwrap();
    assert_eq!(
        body.0.borrow().set,
        [(property::DESTINATION, 4), (property::DESTINATION, 1)]
    );
}

/// A refusal sends nothing, and the way out still works.
#[test]
fn after_a_refused_destination_remote_mode_is_left() {
    let (mut eos, body) = started_with(1, &[2, 6, 4]);
    assert!(eos.set_destination(Destination::Both).is_err());
    assert_eq!(body.0.borrow().set, []);
    eos.finish().unwrap();
    let state = body.0.borrow();
    let n = state.asked.len();
    assert_eq!(
        state.asked[n - 3..],
        [
            (op::SET_REMOTE_MODE, 0),
            (op::SET_REMOTE_MODE, 1),
            (op::SET_EVENT_MODE, 0)
        ]
    );
}

fn added_at(taken: u32, card: u32, handle: u32, size: u64, name: &str) -> Vec<u8> {
    let mut body = words(&[handle, card, 0xB108, 0, 0x20]);
    body.extend(size.to_le_bytes());
    body.extend(words(&[0, 0]));
    let mut field = [0; 16];
    field[..name.len()].copy_from_slice(name.as_bytes());
    body.extend(field);
    body.extend(words(&[taken]));
    record(0xC1A7, &body)
}

/// A burst in one second, every file of one size, on two cards: each
/// frame once, each copy once, in either order.
#[test]
fn a_burst_of_equal_sizes_keeps_every_frame() {
    let (mut eos, body) = started_with(2, &[2, 4]);
    let mut told = Vec::new();
    for n in 0..200u32 {
        let name = format!("A_{n:04}.CR3");
        let (a, b) = if n % 3 == 0 { (2, 1) } else { (1, 2) };
        told.extend(added_at(1000 + n / 40, a << 16 | 1, n << 4, 7, &name));
        told.extend(added_at(1000 + n / 40, b << 16 | 1, n << 4 | 1, 7, &name));
    }
    body.0.borrow_mut().events.push_back(told);
    let new = eos.poll().unwrap();
    let frames = new.iter().filter(|e| matches!(e, Event::Added(_))).count();
    let copies = new.iter().filter(|e| matches!(e, Event::Copy(_))).count();
    assert_eq!((frames, copies), (200, 200));
}

/// A camera that is never quiet and holds 1 MB an answer: every
/// announcement still reaches the caller, once, in order.
#[test]
fn a_noisy_queue_loses_no_frame() {
    let (mut eos, body) = started_with(2, &[2, 4]);
    let noise = vec![record(0xC1FF, &[0; 1016]); 1000].concat();
    for n in 0..150u32 {
        let mut answer = noise.clone();
        answer.extend(added_at(1000, 0x1_0001, n, 7, &format!("A_{n:04}.CR3")));
        body.0.borrow_mut().events.push_back(answer);
    }
    let mut seen = Vec::new();
    for round in 0..200 {
        if round % 10 == 0 {
            // Drains to the cap before the caller polls.
            eos.shoot(greycard_tether::canon::Focus::Leave).unwrap();
        }
        for event in eos.poll().unwrap() {
            if let Event::Added(o) = event {
                seen.push(o.handle);
            }
        }
    }
    assert_eq!(seen, (0..150).collect::<Vec<_>>());
}
