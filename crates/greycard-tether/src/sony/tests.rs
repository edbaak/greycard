use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::properties::fixtures::{answer, sony};
use super::*;
use crate::codes::op as standard;
use crate::data::fixtures::{device_info, object_info};
use crate::mock::{Liar, try_everything};
use crate::props::fixtures::listed;
use crate::transport::{Command, Data, Response};
use crate::wire::Params;
use crate::wire::build::u16s;

/// A camera that does what the source says one does. It panics where a
/// real one would crash.
struct Body {
    version: u16,
    properties: BTreeMap<u16, One>,
    memory: VecDeque<Vec<u8>>,
    /// The count it tells, where that is behind the memory.
    stale_count: Option<i64>,
    /// What it was sent: the operation, the property, and the bytes.
    sent: Vec<(u16, u32, Vec<u8>)>,
    /// How many empty answers its extended information starts with.
    empty: usize,
    /// Operations it answers with this instead, so many times.
    refuse: Vec<(u16, u32, u16, usize)>,
    /// Settings it says OK to and keeps.
    stubborn: bool,
    /// How much of a frame comes before the transfer ends.
    cut: Option<usize>,
    events: VecDeque<Event>,
    phases: Vec<u32>,
    closed: Rc<Cell<bool>>,
    /// What it was sent, to be read after it is gone.
    log: Rc<RefCell<Vec<Vec<u8>>>>,
    /// Refuse to tell its properties once the priority is ours.
    break_after_priority: bool,
}

struct One {
    kind: u16,
    enabled: u8,
    now: i64,
    scale: Vec<i64>,
}

impl Body {
    fn new(version: u16) -> Body {
        let mut body = Body {
            version,
            properties: BTreeMap::new(),
            memory: VecDeque::new(),
            stale_count: None,
            sent: Vec::new(),
            empty: 0,
            refuse: Vec::new(),
            stubborn: false,
            cut: None,
            events: VecDeque::new(),
            phases: Vec::new(),
            closed: Rc::default(),
            log: Rc::default(),
            break_after_priority: false,
        };
        let auto = 0xFF_FFFF;
        // 1/60, 1/125, 1/250, and 0.5 as tenths.
        let speeds = [0x5_000A, 0x1_003C, 0x1_007D, 0x1_00FA];
        for (code, kind, now, scale) in [
            (property::ISO, 6, 400, &[auto, 100, 200, 400, 800][..]),
            (common::APERTURE, 4, 560, &[280, 400, 560, 800]),
            (property::SHUTTER_SPEED, 6, 0x1_007D, &speeds),
            (property::DESTINATION, 4, 0x10, &[1, 0x11, 0x10]),
            (property::PRIORITY, 2, 0, &[0, 1]),
            (common::FOCUS_MODE, 4, 2, &[]),
            (property::FOCUS_FOUND, 2, 1, &[]),
        ] {
            let scale = scale.to_vec();
            let one = One {
                kind,
                enabled: 1,
                now,
                scale,
            };
            body.properties.insert(code, one);
        }
        body
    }

    fn one(&mut self, code: u16) -> &mut One {
        self.properties.get_mut(&code).unwrap()
    }

    fn count(&self) -> i64 {
        self.stale_count
            .unwrap_or(NONE_WAITING + self.memory.len() as i64)
    }

    fn all(&self) -> Vec<u8> {
        let mut out: Vec<Vec<u8>> = self
            .properties
            .iter()
            .map(|(&code, p)| sony(code, p.kind, 1, p.enabled, p.now, &listed(p.kind, &p.scale)))
            .collect();
        out.push(sony(property::IN_MEMORY, 4, 0, 2, self.count(), &[0]));
        answer(&out)
    }

    /// The buttons and values it was sent, without the numbers of the
    /// operations.
    fn told(&self) -> Vec<(u32, i64)> {
        self.sent
            .iter()
            .map(|(_, code, data)| (*code, number(data)))
            .collect()
    }
}

fn number(data: &[u8]) -> i64 {
    let mut whole = [0; 8];
    whole[..data.len()].copy_from_slice(data);
    i64::from_le_bytes(whole)
}

impl Transport for Body {
    fn transact(&mut self, command: &Command, data: Data<'_>) -> Result<Response> {
        let first = command.params.get(0);
        let answer = |code| {
            Ok(Response {
                code,
                params: Params::default(),
            })
        };
        if let Data::Out(data) = &data {
            self.sent.push((command.operation, first, data.to_vec()));
            self.log.borrow_mut().push(data.to_vec());
        }
        if let Some(refusal) = self
            .refuse
            .iter_mut()
            .find(|r| (r.0, r.1) == (command.operation, first) && r.3 > 0)
        {
            refusal.3 -= 1;
            return answer(refusal.2);
        }
        let give = |bytes: &[u8]| match data {
            Data::In { limit, .. } if bytes.len() as u64 > limit => Err(Error::TooLarge(limit)),
            Data::In { sink, .. } => sink.write_all(bytes).map_err(Error::Write),
            _ => panic!("{command:x?} wants data"),
        };
        match command.operation {
            standard::OPEN_SESSION => {}
            standard::CLOSE_SESSION => self.closed.set(true),
            standard::GET_DEVICE_INFO => {
                let operations = [op::CONNECT, op::GET_EXTENDED_INFO, op::GET_ALL_PROPERTIES];
                give(&device_info(0x11, "", "Sony Corporation", "A", &operations))?;
            }
            op::CONNECT => {
                give(&[0; 8])?;
                self.phases.push(first);
            }
            op::GET_EXTENDED_INFO => {
                assert_eq!(command.params.as_slice(), [0x12C, 1]);
                assert_eq!(self.phases, [1, 2]);
                if self.empty > 0 {
                    self.empty -= 1;
                } else {
                    let mut out = self.version.to_le_bytes().to_vec();
                    out.extend(u16s(&[0xD21E]));
                    out.extend(u16s(&[op::SET_PROPERTY, op::CONTROL]));
                    give(&out)?;
                }
            }
            op::GET_ALL_PROPERTIES => {
                assert_eq!(self.phases, [1, 2, 3]);
                if self.break_after_priority && self.one(property::PRIORITY).now == 1 {
                    return Err(Error::Timeout);
                }
                give(&self.all())?;
            }
            op::SET_PROPERTY => {
                let value = number(&self.sent.last().unwrap().2);
                if !self.stubborn {
                    self.one(first as u16).now = value;
                }
            }
            op::CONTROL => {
                let value = number(&self.sent.last().unwrap().2);
                match first as u16 {
                    property::HALF_PRESS => {}
                    property::FULL_PRESS if value == PRESSED => {
                        self.one(property::FOCUS_FOUND).now = 2;
                        if self.one(property::DESTINATION).now & 1 != 0 {
                            self.memory.push_back(vec![7; 5]);
                        }
                    }
                    property::FULL_PRESS => {}
                    code if !self.stubborn => {
                        let one = self.one(code);
                        let at = one.scale.iter().position(|&v| v == one.now).unwrap();
                        let to = if value == FASTER {
                            at + 1
                        } else {
                            at.max(1) - 1
                        };
                        one.now = one.scale[to.min(one.scale.len() - 1)];
                    }
                    _ => {}
                }
            }
            standard::GET_OBJECT_INFO => {
                assert_eq!(first, IN_MEMORY);
                let frame = self.memory.front().expect("asked with none there: a crash");
                give(&object_info(ARW, frame.len() as u32, "DSC1.ARW"))?;
            }
            standard::GET_OBJECT => {
                assert_eq!(first, IN_MEMORY);
                let frame = self.memory.front().expect("asked with none there: a crash");
                let end = self.cut.unwrap_or(frame.len());
                give(&frame[..end])?;
                if self.cut.is_some() {
                    return Err(Error::Timeout);
                }
                self.memory.pop_front();
            }
            other => panic!("{other:#06x} is not known here"),
        }
        answer(response::OK)
    }

    fn next_event(&mut self, _wait: Duration) -> Result<Option<Event>> {
        Ok(self.events.pop_front())
    }

    fn reset(&mut self) -> Result<()> {
        Ok(())
    }
}

const QUICK: Waits = Waits {
    pause: Duration::ZERO,
    settle: Duration::ZERO,
    focus: Duration::from_millis(5),
    retry: Duration::from_millis(5),
    count: Duration::from_secs(60),
};

fn started(body: Body) -> Sony<Body> {
    let mut sony = Sony::start_with(Session::open(body).unwrap(), QUICK).unwrap();
    camera(&mut sony).sent.clear();
    sony
}

fn third() -> Sony<Body> {
    started(Body::new(0x12C))
}

fn second() -> Sony<Body> {
    started(Body::new(0xC8))
}

fn camera(sony: &mut Sony<Body>) -> &mut Body {
    sony.session.transport_mut()
}

fn frames(news: Vec<News>) -> Vec<Frame> {
    news.into_iter()
        .filter_map(|n| match n {
            News::Frame(frame) => Some(frame),
            _ => None,
        })
        .collect()
}

const PRESSES: [(u32, i64); 4] = [(0xD2C1, 2), (0xD2C2, 2), (0xD2C2, 1), (0xD2C1, 1)];

#[test]
fn the_start_connects_in_its_order_and_the_end_gives_the_priority_back() {
    let mut body = Body::new(0x12C);
    body.empty = 3;
    let session = Session::open(body).unwrap();
    let sony = Sony::start_with(session, QUICK).unwrap();
    assert_eq!(sony.protocol(), Protocol::Third);
    let session = sony.finish().unwrap();
    let priority = (op::SET_PROPERTY, u32::from(property::PRIORITY));
    assert_eq!(
        session.transport().sent,
        [
            (priority.0, priority.1, vec![1]),
            (priority.0, priority.1, vec![0])
        ]
    );
}

#[test]
fn a_priority_already_ours_or_refused_is_not_put_back() {
    let mut body = Body::new(0x12C);
    body.one(property::PRIORITY).now = 1;
    let end = started(body).finish().unwrap();
    assert!(end.transport().sent.is_empty());

    let mut body = Body::new(0xC8);
    body.refuse = vec![(op::SET_PROPERTY, 0xD25A, 0x2005, 1)];
    let sony = started(body);
    assert_eq!(sony.protocol(), Protocol::Second);
    assert!(sony.finish().unwrap().transport().sent.is_empty());
}

#[test]
fn an_answer_never_filled_ends_the_start() {
    let mut body = Body::new(0x12C);
    body.empty = usize::MAX;
    let closed = body.closed.clone();
    let session = Session::open(body).unwrap();
    assert!(matches!(
        Sony::start_with(session, QUICK),
        Err(Error::Malformed(_))
    ));
    assert!(closed.get());
}

#[test]
fn a_start_that_fails_late_puts_the_priority_back_and_closes() {
    let mut body = Body::new(0x12C);
    let closed = body.closed.clone();
    let sent = body.log.clone();
    body.break_after_priority = true;
    let session = Session::open(body).unwrap();
    assert!(Sony::start_with(session, QUICK).is_err());
    assert_eq!(*sent.borrow(), [vec![1], vec![0]]);
    assert!(closed.get());
}

#[test]
fn a_camera_not_in_pc_remote_is_told_so() {
    use crate::mock::{Mock, Step};
    let info = device_info(6, "", "Sony Corporation", "A", &[standard::GET_OBJECT]);
    let session = Session::open(Mock::new([
        Step::ok(standard::OPEN_SESSION, &[1]),
        Step::data(standard::GET_DEVICE_INFO, &[], info),
        Step::ok(standard::CLOSE_SESSION, &[]),
    ]))
    .unwrap();
    let e = Sony::start(session).err().unwrap();
    assert!(e.to_string().contains("PC Remote"), "{e}");
}

#[test]
fn a_shot_to_the_computer_is_told_of_once_and_read_once() {
    let mut sony = third();
    sony.set_destination(Destination::Both).unwrap();
    sony.shoot(Focus::Auto).unwrap();
    assert_eq!(camera(&mut sony).told()[1..], PRESSES);
    let told = frames(sony.poll().unwrap());
    let [frame] = &told[..] else {
        panic!("{told:?}")
    };
    assert_eq!((frame.size, frame.name.as_str()), (5, "DSC1.ARW"));
    assert!(frames(sony.poll().unwrap()).is_empty());
    let mut got = Vec::new();
    sony.fetch(frame, 100, &mut got).unwrap();
    assert_eq!(got, [7; 5]);
    sony.acknowledge(frame).unwrap();
    // It is gone, and asking for it again would crash the camera.
    assert!(sony.fetch(frame, 100, &mut got).is_err());
    assert!(frames(sony.poll().unwrap()).is_empty());
}

#[test]
fn a_count_behind_the_memory_is_not_believed_after_a_read() {
    let mut sony = third();
    camera(&mut sony).memory.push_back(vec![1; 3]);
    let first = frames(sony.poll().unwrap()).remove(0);
    camera(&mut sony).stale_count = Some(0x8001);
    sony.fetch(&first, 100, &mut Vec::new()).unwrap();
    // One is told of, and none is there.
    assert!(frames(sony.poll().unwrap()).is_empty());
    camera(&mut sony).stale_count = None;
    assert!(frames(sony.poll().unwrap()).is_empty());
    // The next has the same count again.
    camera(&mut sony).memory.push_back(vec![1; 4]);
    assert_eq!(frames(sony.poll().unwrap())[0].size, 4);
}

#[test]
fn frames_that_wait_are_told_one_after_the_other() {
    let mut sony = third();
    let memory = &mut camera(&mut sony).memory;
    memory.extend([vec![1; 3], vec![2; 4]]);
    for size in [3, 4] {
        let told = frames(sony.poll().unwrap());
        assert_eq!((told.len(), told[0].size), (1, size));
        sony.fetch(&told[0], 100, &mut Vec::new()).unwrap();
    }
    assert!(frames(sony.poll().unwrap()).is_empty());
}

#[test]
fn a_count_of_one_without_the_high_bit_is_not_a_frame() {
    let mut sony = third();
    for count in [0, 1, 0x7FFF, 0x8000] {
        camera(&mut sony).stale_count = Some(count);
        assert!(frames(sony.poll().unwrap()).is_empty(), "{count:x}");
    }
}

#[test]
fn a_transfer_that_breaks_off_is_offered_again_and_not_forever() {
    let mut sony = third();
    camera(&mut sony).memory.push_back(vec![1; 9]);
    camera(&mut sony).cut = Some(4);
    sony.waits.count = Duration::ZERO;
    for _ in 0..OFFERS {
        let told = frames(sony.poll().unwrap());
        let e = sony.fetch(&told[0], 100, &mut Vec::new()).unwrap_err();
        assert!(matches!(e, Error::Timeout));
    }
    assert!(frames(sony.poll().unwrap()).is_empty());
}

#[test]
fn a_count_from_before_is_not_believed_after_a_failed_read() {
    let mut sony = third();
    camera(&mut sony).memory.push_back(vec![1; 9]);
    let told = frames(sony.poll().unwrap()).remove(0);
    // It broke off, and the camera let it go all the same.
    camera(&mut sony).cut = Some(8);
    let e = sony.fetch(&told, 100, &mut Vec::new()).unwrap_err();
    assert!(matches!(e, Error::Timeout));
    camera(&mut sony).memory.clear();
    camera(&mut sony).stale_count = Some(0x8001);
    assert!(frames(sony.poll().unwrap()).is_empty());
}

#[test]
fn a_busy_camera_does_not_leave_an_old_count() {
    let mut sony = third();
    sony.waits.count = Duration::ZERO;
    camera(&mut sony).memory.push_back(vec![1; 9]);
    let told = frames(sony.poll().unwrap()).remove(0);
    sony.fetch(&told, 100, &mut Vec::new()).unwrap();
    camera(&mut sony).refuse = vec![(op::GET_ALL_PROPERTIES, 0, response::DEVICE_BUSY, 1)];
    // The memory is empty, and asking would crash the camera.
    assert!(sony.poll().unwrap().is_empty());
    assert_eq!(sony.setting(Setting::Iso).now.as_deref(), Some("400"));
}

#[test]
fn a_frame_too_large_or_of_no_size_is_an_error_and_is_not_read() {
    let mut sony = third();
    camera(&mut sony).memory.push_back(vec![1; 9]);
    let told = frames(sony.poll().unwrap());
    let e = sony.fetch(&told[0], 8, &mut Vec::new()).unwrap_err();
    assert!(matches!(e, Error::TooLarge(8)));
    camera(&mut sony).memory[0].clear();
    let told = frames(sony.poll().unwrap());
    let e = sony.fetch(&told[0], 8, &mut Vec::new()).unwrap_err();
    assert!(matches!(e, Error::NoSize));
    assert_eq!(camera(&mut sony).memory.len(), 1);
}

#[test]
fn a_press_that_fails_leaves_no_button_down() {
    let mut sony = third();
    camera(&mut sony).refuse = vec![(op::CONTROL, 0xD2C2, 0x2002, 1)];
    assert!(sony.shoot(Focus::Auto).is_err());
    assert_eq!(camera(&mut sony).told(), PRESSES);
}

#[test]
fn a_release_that_fails_is_tried_again_at_the_end() {
    let mut sony = third();
    // The press, and then the letting go.
    camera(&mut sony).one(common::FOCUS_MODE).now = 1;
    sony.press(property::HALF_PRESS).unwrap();
    camera(&mut sony).refuse = vec![(op::CONTROL, 0xD2C1, 0x2002, 1)];
    assert!(sony.let_go().is_err());
    let end = sony.finish().unwrap();
    let told = end.transport().told();
    assert_eq!(told[..3], [(0xD2C1, 2), (0xD2C1, 1), (0xD2C1, 1)]);
}

#[test]
fn a_busy_camera_is_asked_again() {
    let mut sony = third();
    sony.waits.retry = Duration::from_secs(5);
    camera(&mut sony).refuse = vec![(op::CONTROL, 0xD2C1, response::DEVICE_BUSY, 2)];
    sony.shoot(Focus::Auto).unwrap();
    assert_eq!(camera(&mut sony).told()[2..], PRESSES);
}

#[test]
fn a_shot_without_focus_wants_the_camera_in_manual() {
    let mut sony = third();
    assert!(matches!(
        sony.shoot(Focus::Leave),
        Err(Error::Unsupported(_))
    ));
    assert!(camera(&mut sony).sent.is_empty());
    camera(&mut sony).one(common::FOCUS_MODE).now = 1;
    sony.shoot(Focus::Leave).unwrap();
    assert_eq!(camera(&mut sony).told(), PRESSES);
}

#[test]
fn a_bulb_exposure_is_not_begun() {
    let mut sony = third();
    camera(&mut sony).one(property::SHUTTER_SPEED).now = 0;
    assert!(sony.shoot(Focus::Auto).is_err());
    assert!(camera(&mut sony).sent.is_empty());
}

#[test]
fn the_first_release_waits_for_the_camera_to_settle() {
    let mut sony = third();
    sony.waits.settle = Duration::from_millis(80);
    sony.began = Instant::now();
    sony.shoot(Focus::Auto).unwrap();
    assert!(sony.began.elapsed() >= Duration::from_millis(80));
}

#[test]
fn the_cameras_own_destination_goes_back_after_an_error() {
    let mut sony = third();
    sony.set_destination(Destination::Host).unwrap();
    sony.set_destination(Destination::Both).unwrap();
    assert_eq!(sony.destination(), Some(Destination::Both));
    camera(&mut sony).refuse = vec![(op::CONTROL, 0xD2C1, 0x2002, 9)];
    assert!(sony.shoot(Focus::Auto).is_err());
    let mut end = sony.finish().unwrap();
    // Straight back, though it was changed twice.
    let sent = end.transport().told();
    assert_eq!(sent.iter().filter(|s| s.0 == 0xD222).count(), 3);
    assert_eq!(end.transport_mut().one(property::DESTINATION).now, 0x10);
    assert_eq!(end.transport_mut().one(property::PRIORITY).now, 0);
}

#[test]
fn a_destination_whose_answer_was_lost_goes_back_too() {
    let mut sony = third();
    camera(&mut sony).refuse = vec![(op::SET_PROPERTY, 0xD222, 0x2002, 1)];
    assert!(sony.set_destination(Destination::Host).is_err());
    let end = sony.finish().unwrap();
    assert_eq!(end.transport().told()[1], (0xD222, 0x10));
}

#[test]
fn a_destination_not_listed_or_not_to_be_set_is_not_sent() {
    let mut sony = third();
    camera(&mut sony).one(property::DESTINATION).scale = vec![0x10, 0x11];
    assert!(sony.set_destination(Destination::Host).is_err());
    camera(&mut sony).one(property::DESTINATION).enabled = 0;
    assert!(sony.set_destination(Destination::Both).is_err());
    // What it is already needs nothing.
    sony.set_destination(Destination::Card).unwrap();
    assert!(camera(&mut sony).sent.is_empty());
}

#[test]
fn the_third_version_takes_a_value_as_it_is() {
    let mut sony = third();
    sony.set(Setting::Iso, "800").unwrap();
    sony.set(Setting::Iso, "auto").unwrap();
    sony.set(Setting::Aperture, "2.8").unwrap();
    sony.set(Setting::Shutter, "1/250").unwrap();
    // Listed as 5/10.
    sony.set(Setting::Shutter, "0.5").unwrap();
    let sent = |code, value: u32| (op::SET_PROPERTY, code, value.to_le_bytes().to_vec());
    assert_eq!(
        camera(&mut sony).sent,
        [
            sent(0xD21E, 800),
            sent(0xD21E, 0xFF_FFFF),
            // Told in 16 bits and sent in 32.
            sent(0x5007, 280),
            sent(0xD20D, 0x1_00FA),
            sent(0xD20D, 0x5_000A),
        ]
    );
    assert_eq!(sony.setting(Setting::Shutter).now.as_deref(), Some("0.5"));
    for (which, name) in [
        (Setting::Iso, "300"),
        (Setting::Aperture, "wide"),
        (Setting::Shutter, "1/33"),
    ] {
        assert!(sony.set(which, name).is_err(), "{name}");
    }
    assert_eq!(camera(&mut sony).sent.len(), 5);
}

#[test]
fn the_second_version_is_walked_to_a_value() {
    let mut sony = second();
    // Auto is the first in the list and the largest of the numbers.
    sony.set(Setting::Iso, "auto").unwrap();
    sony.set(Setting::Iso, "200").unwrap();
    sony.set(Setting::Shutter, "0.5").unwrap();
    sony.set(Setting::Aperture, "8").unwrap();
    let steps = |code, step, times| vec![(op::CONTROL, code, vec![step]); times];
    assert_eq!(
        camera(&mut sony).sent,
        [
            steps(0xD21E, 0xFF, 3),
            steps(0xD21E, 1, 2),
            steps(0xD20D, 0xFF, 2),
            steps(0x5007, 1, 1),
        ]
        .concat()
    );
}

#[test]
fn a_walk_past_the_value_or_nowhere_ends() {
    let mut sony = second();
    // To f/6.3, which is between two it has.
    let e = sony.walk(common::APERTURE, |p| {
        Some(if p.now? < 630 { FASTER } else { SLOWER })
    });
    assert!(matches!(e, Err(Error::Ignored)));
    assert_eq!(camera(&mut sony).sent.len(), 1);

    camera(&mut sony).stubborn = true;
    assert!(matches!(sony.set(Setting::Iso, "800"), Err(Error::Ignored)));
}

#[test]
fn a_setting_kept_as_it_was_or_not_to_be_set_is_an_error() {
    let mut sony = third();
    camera(&mut sony).stubborn = true;
    assert!(matches!(sony.set(Setting::Iso, "800"), Err(Error::Ignored)));
    camera(&mut sony).one(property::ISO).enabled = 0;
    camera(&mut sony).sent.clear();
    assert!(sony.set(Setting::Iso, "800").is_err());
    assert!(!sony.setting(Setting::Iso).free);
    assert!(camera(&mut sony).sent.is_empty());
}

#[test]
fn a_change_and_an_event_are_told() {
    let mut sony = third();
    camera(&mut sony).one(property::ISO).now = 100;
    let event = |code| Event {
        code,
        transaction: 0,
        params: Params::from([9]),
    };
    camera(&mut sony).events = [event(0xC203), event(0xC206)].into();
    assert_eq!(
        sony.poll().unwrap(),
        [
            News::Other("event c206 [9]".into()),
            News::Changed(Setting::Iso)
        ]
    );
    assert!(sony.poll().unwrap().is_empty());
}

#[test]
fn events_without_end_do_not_hold_a_poll() {
    let mut sony = third();
    let event = Event {
        code: 0xC203,
        transaction: 0,
        params: Params::default(),
    };
    camera(&mut sony).events = vec![event; EVENTS + 5].into();
    sony.poll().unwrap();
    assert_eq!(camera(&mut sony).events.len(), 5);
}

#[test]
fn a_shutter_speed_is_written_as_the_camera_does() {
    for (name, over, under) in [
        ("30", 300, 10),
        ("2.5", 25, 10),
        ("1/250", 1, 250),
        ("1/1.3", 10, 13),
        ("1/32000", 1, 32000),
    ] {
        assert_eq!(shutter_value(name), Some(over << 16 | under), "{name}");
    }
    assert_eq!(shutter_value("9999"), None);
    assert_eq!(iso_name(0x01FF_FFFF), "auto, noise reduction 1");
    assert_eq!(iso_value("16777215"), None);
}

#[test]
fn a_liar_ends_in_answers_and_errors() {
    let mut body = Body::new(0x12C);
    body.memory.push_back(vec![1; 9]);
    let mut extended = 0x012Cu16.to_le_bytes().to_vec();
    extended.extend(u16s(&[0xD21E]));
    extended.extend(u16s(&[op::CONTROL]));
    let operations = [op::CONNECT, op::GET_EXTENDED_INFO];
    let info = device_info(0x11, "", "Sony Corporation", "A", &operations);
    let good = vec![
        (standard::GET_DEVICE_INFO, info),
        (op::GET_EXTENDED_INFO, extended),
        (op::GET_ALL_PROPERTIES, body.all()),
        (standard::GET_OBJECT_INFO, object_info(ARW, 9, "F.ARW")),
        (standard::GET_OBJECT, vec![1; 9]),
    ];
    let none = Waits {
        focus: Duration::ZERO,
        retry: Duration::ZERO,
        count: Duration::ZERO,
        ..QUICK
    };
    let mut began = 0;
    for seed in 0..20_000 {
        let Ok(session) = Session::open(Liar::new(seed, good.clone())) else {
            continue;
        };
        let Ok(mut sony) = Sony::start_with(session, none) else {
            continue;
        };
        began += 1;
        try_everything(&mut sony);
        let _ = sony.finish();
    }
    assert!(began > 500, "{began}");
}

#[test]
fn a_whole_frame_of_another_size_is_kept() {
    for size in [4, 6] {
        let mut sony = third();
        camera(&mut sony).memory.push_back(vec![1; 5]);
        let told = frames(sony.poll().unwrap()).remove(0);
        camera(&mut sony).memory[0].resize(size, 1);
        let mut got = Vec::new();
        sony.fetch(&told, 6, &mut got).unwrap();
        assert_eq!(got.len(), size);
        assert!(frames(sony.poll().unwrap()).is_empty());
    }
}

#[test]
fn settings_and_destination_go_back_as_they_were() {
    use crate::tether::{Before, PutBack};
    for version in [0xC8, 0x12C] {
        let mut sony = started(Body::new(version));
        let mut before = Before::read(&sony);
        before.set(&mut sony, Setting::Iso, "800").unwrap();
        before.set(&mut sony, Setting::Iso, "auto").unwrap();
        before.set(&mut sony, Setting::Shutter, "0.5").unwrap();
        // One that failed is put back too: the camera may have taken it.
        let aperture = u32::from(common::APERTURE);
        camera(&mut sony).refuse = [op::SET_PROPERTY, op::CONTROL]
            .map(|o| (o, aperture, 0x2002, 1))
            .into();
        assert!(before.set(&mut sony, Setting::Aperture, "4").is_err());
        camera(&mut sony).refuse.clear();
        sony.set_destination(Destination::Both).unwrap();
        let back = before.put_back(&mut sony);
        assert_eq!(
            back,
            PutBack {
                done: [
                    "Aperture 5.6",
                    "Shutter 1/125",
                    "Iso 400",
                    "where photos go"
                ]
                .map(String::from)
                .into(),
                failed: vec![],
            }
        );
        assert_eq!(sony.destination(), Some(Destination::Card));
        assert_eq!(sony.value(Setting::Iso), Some(400));
        // Once is enough.
        assert!(!sony.put_back_destination().unwrap());
    }
}

#[test]
fn what_does_not_go_back_is_told() {
    use crate::tether::Before;
    let mut sony = third();
    let mut before = Before::read(&sony);
    before.set(&mut sony, Setting::Iso, "800").unwrap();
    sony.set_destination(Destination::Both).unwrap();
    camera(&mut sony).stubborn = true;
    let back = before.put_back(&mut sony);
    assert!(back.done.is_empty());
    assert!(back.failed[0].starts_with("Iso, which was 400"), "{back:?}");
    assert!(back.failed[1].starts_with("where photos go"), "{back:?}");
    // The end tries once more.
    camera(&mut sony).stubborn = false;
    let mut end = sony.finish().unwrap();
    assert_eq!(end.transport_mut().one(property::DESTINATION).now, 0x10);
}

#[test]
fn a_setting_that_cannot_be_read_is_not_changed() {
    use crate::tether::Before;
    let mut body = Body::new(0x12C);
    body.properties.remove(&property::ISO);
    let mut sony = started(body);
    let mut before = Before::read(&sony);
    assert!(before.set(&mut sony, Setting::Iso, "800").is_err());
    assert_eq!(
        before.put_back(&mut sony),
        crate::tether::PutBack::default()
    );
    assert!(camera(&mut sony).sent.is_empty());
}

#[test]
fn an_older_body_is_walked_back_to_bulb() {
    let mut body = Body::new(0xC8);
    // Bulb is below the slowest.
    body.one(property::SHUTTER_SPEED).scale.insert(0, 0);
    body.one(property::SHUTTER_SPEED).now = 0;
    let mut sony = started(body);
    sony.set(Setting::Shutter, "1/125").unwrap();
    sony.set_value(Setting::Shutter, 0).unwrap();
    assert_eq!(camera(&mut sony).one(property::SHUTTER_SPEED).now, 0);
}

#[test]
fn a_setting_that_was_never_sent_is_not_put_back() {
    use crate::tether::{Before, PutBack};
    let mut body = Body::new(0x12C);
    body.one(property::SHUTTER_SPEED).enabled = 0;
    let mut sony = started(body);
    let mut before = Before::read(&sony);
    camera(&mut sony).sent.clear();
    // One not to be set in this mode, and one it does not list.
    assert!(before.set(&mut sony, Setting::Shutter, "1/60").is_err());
    assert!(before.set(&mut sony, Setting::Iso, "123").is_err());
    assert_eq!(before.put_back(&mut sony), PutBack::default());
    assert!(camera(&mut sony).sent.is_empty());
}
