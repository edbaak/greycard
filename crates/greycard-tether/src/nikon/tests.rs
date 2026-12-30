use super::events::fixtures::{extended, plain};
use super::*;
use crate::data::fixtures::{device_info, object_info};
use crate::mock::{Liar, Mock, Step, try_everything};
use crate::props::fixtures::{description, listed};
use crate::session::PART;
use crate::wire::build::{u16s, u32s};

/// What a Z body may list.
const Z: &[u16] = &[
    standard::GET_PARTIAL_OBJECT,
    op::CHANGE_CAMERA_MODE,
    op::DELETE_FROM_MEMORY,
    op::DEVICE_READY,
    op::GET_EVENT,
    op::GET_EVENT_EXTENDED,
    op::GET_VENDOR_PROPERTIES,
    op::GET_VENDOR_CODES,
    op::CAPTURE,
];

const NEF: u16 = 0x3000;
/// 1/60, 1/125, and 1/250.
const SPEEDS: [i64; 3] = [0x1_003C, 0x1_007D, 0x1_00FA];

fn described(code: u16, kind: u16, now: i64, values: &[i64]) -> Step {
    Step::data(
        standard::GET_DEVICE_PROP_DESC,
        &[u32::from(code)],
        description(code, kind, 1, now, &listed(kind, values)),
    )
}

fn iso(now: i64) -> Step {
    described(common::ISO, 4, now, &[100, 200, 400])
}

fn shutter(now: i64) -> Step {
    described(property::SHUTTER_SPEED, 6, now, &SPEEDS)
}

fn opened(number: u32, maker: &str, operations: &[u16]) -> Session<Mock> {
    Session::open(Mock::new([
        Step::ok(standard::OPEN_SESSION, &[1]),
        Step::data(
            standard::GET_DEVICE_INFO,
            &[],
            device_info(number, "", maker, "Z 8", operations),
        ),
    ]))
    .unwrap()
}

/// A body with these operations, started, with `extra` asked after its
/// ISO and shutter speed.
fn started(operations: &[u16], more: &[u32], extra: Vec<Step>) -> Nikon<Mock> {
    let mut session = opened(6, "Nikon Corporation", operations);
    let mock = session.transport_mut();
    if operations.contains(&op::GET_VENDOR_PROPERTIES) {
        let codes = [common::ISO, property::SHUTTER_SPEED];
        mock.push([
            Step::data(op::GET_VENDOR_PROPERTIES, &[], u16s(&codes)),
            Step::data(op::GET_VENDOR_CODES, &[13], u32s(more)),
            iso(400),
            shutter(SPEEDS[1]),
        ]);
    }
    mock.push(extra);
    let mut nikon = Nikon::start(session).unwrap();
    nikon.session.transport().finished();
    nikon.waits = Waits {
        retry: Duration::from_millis(60),
        exposure: Duration::from_millis(60),
    };
    nikon
}

fn z() -> Nikon<Mock> {
    started(Z, &[0x1D04C], vec![])
}

fn then(nikon: &mut Nikon<Mock>, steps: impl IntoIterator<Item = Step>) {
    nikon.session.transport_mut().push(steps);
}

fn done(nikon: &Nikon<Mock>) {
    nikon.session.transport().finished();
}

fn events(list: &[(u16, &[u32])]) -> Step {
    Step::data(op::GET_EVENT_EXTENDED, &[], extended(list))
}

fn quiet() -> Step {
    events(&[])
}

fn ready() -> Step {
    Step::ok(op::DEVICE_READY, &[])
}

fn info(handle: u32, size: u32, name: &str) -> Step {
    Step::data(
        standard::GET_OBJECT_INFO,
        &[handle],
        object_info(NEF, size, name),
    )
}

/// What comes before a first release.
fn before() -> [Step; 3] {
    [Step::ok(op::CHANGE_CAMERA_MODE, &[1]), quiet(), ready()]
}

fn frame(news: &[News]) -> &Frame {
    match news {
        [News::Frame(frame)] => frame,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_start_asks_and_changes_nothing() {
    let nikon = z();
    assert!(nikon.has.contains(&0x1D04C));
    let iso = nikon.setting(Setting::Iso);
    assert_eq!(iso.now.as_deref(), Some("400"));
    assert_eq!(iso.choices, ["100", "200", "400"]);
    assert_eq!(
        nikon.setting(Setting::Shutter).choices,
        ["1/60", "1/125", "1/250"]
    );
    assert_eq!(nikon.setting(Setting::Aperture), Reading::default());
    // No mode was taken, so none is given back.
    nikon.finish().unwrap().transport().finished();
}

#[test]
fn another_makers_camera_is_refused() {
    for (number, maker) in [(0x11, "Sony Corporation"), (6, "Canon.Inc")] {
        let mut session = opened(number, maker, Z);
        session
            .transport_mut()
            .push([Step::ok(standard::CLOSE_SESSION, &[])]);
        let left = session.transport().left.clone();
        assert!(matches!(Nikon::start(session), Err(Error::Unsupported(_))));
        assert_eq!(left.get(), 0);
    }
}

#[test]
fn a_refused_list_or_property_is_done_without() {
    let mut session = opened(0xA, "Nikon Corporation", Z);
    session.transport_mut().push([
        Step::data(op::GET_VENDOR_PROPERTIES, &[], u16s(&[common::ISO])),
        Step::refused(op::GET_VENDOR_CODES, &[13], 0x2005),
        Step::refused(
            standard::GET_DEVICE_PROP_DESC,
            &[u32::from(common::ISO)],
            0x200A,
        ),
    ]);
    let nikon = Nikon::start(session).unwrap();
    assert_eq!(nikon.setting(Setting::Iso), Reading::default());
}

#[test]
fn a_shot_to_the_card_is_focused_told_of_and_fetched_in_parts() {
    let mut nikon = z();
    let size = PART + 9;
    let raw: Vec<u8> = (0..size).map(|i| (i % 249) as u8).collect();
    then(&mut nikon, before());
    then(
        &mut nikon,
        [
            Step::ok(op::CAPTURE, &[0xFFFF_FFFE, 0]),
            // Exposing.
            Step::refused(op::DEVICE_READY, &[], response::DEVICE_BUSY),
            ready(),
            events(&[(0x4002, &[0x91]), (0x400D, &[])]),
            info(0x91, size, "DSC_0001.NEF"),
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
            ready(),
            Step::ok(op::CHANGE_CAMERA_MODE, &[0]),
        ],
    );
    nikon.shoot(Focus::Auto).unwrap();
    let news = nikon.poll().unwrap();
    assert!(matches!(news[0], News::Other(_)));
    let frame = frame(&news[1..]).clone();
    assert_eq!(frame.name, "DSC_0001.NEF");
    assert!(frame.storage.is_some());
    let mut got = Vec::new();
    nikon.fetch(&frame, u64::MAX, &mut got).unwrap();
    assert!(got == raw);
    // Nothing is sent for a frame on the card.
    nikon.acknowledge(&frame).unwrap();
    nikon.finish().unwrap().transport().finished();
}

#[test]
fn a_shot_to_the_memory_is_read_whole_and_let_go() {
    let mut nikon = z();
    nikon.set_destination(Destination::Host).unwrap();
    then(&mut nikon, before());
    then(
        &mut nikon,
        [
            Step::ok(op::CAPTURE, &[0xFFFF_FFFF, 1]),
            ready(),
            // No handle: it is the one place in the memory.
            events(&[(0xC101, &[0])]),
            info(IN_MEMORY, 4, "A.NEF"),
            Step::data(standard::GET_OBJECT, &[IN_MEMORY], vec![1, 2, 3, 4]),
            info(IN_MEMORY, 4, "A.NEF"),
            Step::ok(op::DELETE_FROM_MEMORY, &[IN_MEMORY]),
        ],
    );
    nikon.shoot(Focus::Leave).unwrap();
    let news = nikon.poll().unwrap();
    let frame = frame(&news).clone();
    assert_eq!((frame.handle, frame.storage), (IN_MEMORY, None));
    let mut got = Vec::new();
    nikon.fetch(&frame, 100, &mut got).unwrap();
    assert_eq!(got, [1, 2, 3, 4]);
    nikon.acknowledge(&frame).unwrap();
    done(&nikon);
}

#[test]
fn a_second_frame_in_the_one_place_waits_for_the_first() {
    let mut nikon = z();
    then(
        &mut nikon,
        [
            events(&[(0xC101, &[0]), (0xC101, &[0])]),
            info(IN_MEMORY, 4, "A.NEF"),
            quiet(),
            // The first made place as it was read: what is there now is
            // the second, and must not be dropped.
            info(IN_MEMORY, 3, "A.JPG"),
            quiet(),
            info(IN_MEMORY, 3, "A.JPG"),
        ],
    );
    let first = nikon.poll().unwrap();
    let first = frame(&first).clone();
    assert!(nikon.poll().unwrap().is_empty());
    nikon.acknowledge(&first).unwrap();
    let second = nikon.poll().unwrap();
    assert_eq!(frame(&second).size, 3);
    done(&nikon);
}

#[test]
fn a_failed_read_from_the_memory_is_offered_again_and_then_the_next() {
    let mut nikon = z();
    then(&mut nikon, [events(&[(0xC101, &[0]), (0xC101, &[0])])]);
    for again in 0..OFFERS {
        if again != 0 {
            then(&mut nikon, [quiet()]);
        }
        then(
            &mut nikon,
            [
                info(IN_MEMORY, 4, "A.NEF"),
                Step::broken(standard::GET_OBJECT, &[IN_MEMORY], vec![1, 2, 3]),
            ],
        );
        let told = nikon.poll().unwrap();
        let got = nikon.fetch(frame(&told), 100, &mut Vec::new());
        assert!(matches!(got, Err(Error::Timeout)));
    }
    // The one given up is still in the one place, and is not the next.
    then(&mut nikon, [quiet(), info(IN_MEMORY, 4, "A.NEF")]);
    assert!(nikon.poll().unwrap().is_empty());
    // One of no size holds up nothing either.
    then(&mut nikon, [quiet(), info(IN_MEMORY, 0, "A.JPG")]);
    let next = nikon.poll().unwrap();
    then(&mut nikon, [info(IN_MEMORY, 0, "A.JPG")]);
    let got = nikon.fetch(frame(&next), 100, &mut Vec::new());
    assert!(matches!(got, Err(Error::NoSize)));
    assert_eq!((nikon.in_hand, nikon.told.len()), (None, 1));
    done(&nikon);
}

#[test]
fn a_busy_camera_is_asked_again_and_not_forever() {
    let mut nikon = z();
    then(&mut nikon, before());
    then(
        &mut nikon,
        [
            Step::refused(op::CAPTURE, &[0xFFFF_FFFE, 0], response::DEVICE_BUSY),
            Step::refused(op::CAPTURE, &[0xFFFF_FFFE, 0], answer::SECOND_RELEASE),
            Step::ok(op::CAPTURE, &[0xFFFF_FFFE, 0]),
            // Said forever by some; nothing to wait for.
            Step::refused(op::DEVICE_READY, &[], answer::SILENT_BUSY),
        ],
    );
    // Two refusals want two pauses.
    nikon.waits.retry = Duration::from_secs(1);
    nikon.shoot(Focus::Auto).unwrap();
    done(&nikon);

    nikon.waits.retry = Duration::ZERO;
    then(
        &mut nikon,
        [
            quiet(),
            ready(),
            Step::refused(op::CAPTURE, &[0xFFFF_FFFE, 0], response::DEVICE_BUSY),
        ],
    );
    let e = nikon.shoot(Focus::Auto).unwrap_err();
    assert_eq!(e.response(), Some(response::DEVICE_BUSY));
    done(&nikon);
}

#[test]
fn an_exposure_longer_than_we_wait_is_no_error() {
    let mut nikon = z();
    nikon.waits.exposure = Duration::ZERO;
    then(&mut nikon, before());
    then(
        &mut nikon,
        [
            Step::ok(op::CAPTURE, &[0xFFFF_FFFE, 0]),
            Step::refused(op::DEVICE_READY, &[], answer::BULB_BUSY),
        ],
    );
    nikon.shoot(Focus::Auto).unwrap();
    done(&nikon);
}

#[test]
fn a_failed_focus_is_told_and_the_mode_is_still_given_back() {
    let mut nikon = z();
    then(&mut nikon, before());
    then(
        &mut nikon,
        [
            Step::ok(op::CAPTURE, &[0xFFFF_FFFE, 0]),
            Step::refused(op::DEVICE_READY, &[], answer::OUT_OF_FOCUS),
            Step::refused(op::DEVICE_READY, &[], answer::OUT_OF_FOCUS),
            Step::ok(op::CHANGE_CAMERA_MODE, &[0]),
        ],
    );
    assert!(matches!(nikon.shoot(Focus::Auto), Err(Error::NoFocus)));
    nikon.finish().unwrap().transport().finished();
}

#[test]
fn a_mode_asked_for_is_given_back_though_the_answer_was_an_error() {
    let mut nikon = z();
    then(
        &mut nikon,
        [
            Step::refused(op::CHANGE_CAMERA_MODE, &[1], 0x2002),
            ready(),
            Step::ok(op::CHANGE_CAMERA_MODE, &[0]),
        ],
    );
    assert!(nikon.shoot(Focus::Auto).is_err());
    nikon.finish().unwrap().transport().finished();
}

#[test]
fn a_mode_not_changed_does_not_stop_a_release() {
    let mut nikon = z();
    then(
        &mut nikon,
        [
            Step::refused(op::CHANGE_CAMERA_MODE, &[1], answer::MODE_NOT_CHANGED),
            quiet(),
            ready(),
            Step::ok(op::CAPTURE, &[0xFFFF_FFFF, 0]),
            ready(),
        ],
    );
    nikon.shoot(Focus::Leave).unwrap();
    done(&nikon);
}

#[test]
fn in_live_view_no_focus_is_asked() {
    let live = u32::from(property::LIVE_VIEW);
    let view = Step::data(
        standard::GET_DEVICE_PROP_DESC,
        &[live],
        description(property::LIVE_VIEW, 2, 0, 0, &[0]),
    );
    let mut nikon = started(Z, &[live], vec![view]);
    then(&mut nikon, before());
    then(
        &mut nikon,
        [
            Step::data(standard::GET_DEVICE_PROP_VALUE, &[live], vec![1]),
            Step::ok(op::CAPTURE, &[0xFFFF_FFFF, 0]),
            ready(),
        ],
    );
    nikon.shoot(Focus::Auto).unwrap();
    done(&nikon);
}

#[test]
fn a_bulb_exposure_is_not_begun() {
    let mut nikon = z();
    then(
        &mut nikon,
        [
            events(&[(0x4006, &[u32::from(property::SHUTTER_SPEED)])]),
            shutter(0xFFFF_FFFF),
        ],
    );
    let news = nikon.poll().unwrap();
    assert_eq!(news, [News::Changed(Setting::Shutter)]);
    assert_eq!(nikon.setting(Setting::Shutter).now.as_deref(), Some("bulb"));
    assert!(matches!(
        nikon.shoot(Focus::Leave),
        Err(Error::Unsupported(_))
    ));
    done(&nikon);
}

#[test]
fn a_release_of_one_parameter_is_for_the_card_alone() {
    let mut nikon = z();
    then(&mut nikon, before());
    then(
        &mut nikon,
        [
            Step::refused(op::CAPTURE, &[0xFFFF_FFFE, 0], 0x2006),
            Step::ok(op::CAPTURE, &[0xFFFF_FFFF]),
            ready(),
            // And to the memory it is an error, not a frame elsewhere.
            quiet(),
            ready(),
            Step::refused(op::CAPTURE, &[0xFFFF_FFFE, 1], 0x2006),
        ],
    );
    nikon.shoot(Focus::Auto).unwrap();
    nikon.set_destination(Destination::Host).unwrap();
    assert!(nikon.shoot(Focus::Auto).is_err());
    done(&nikon);
}

#[test]
fn an_older_body_is_asked_for_what_it_lists() {
    let older = [
        op::CAPTURE_TO_MEMORY,
        op::FOCUS_AND_CAPTURE_TO_MEMORY,
        op::GET_EVENT,
        standard::INITIATE_CAPTURE,
    ];
    let quiet = || Step::data(op::GET_EVENT, &[], plain(&[]));
    let mut nikon = started(&older, &[], vec![]);
    then(
        &mut nikon,
        [
            quiet(),
            Step::ok(op::FOCUS_AND_CAPTURE_TO_MEMORY, &[]),
            quiet(),
            Step::ok(op::CAPTURE_TO_MEMORY, &[0xFFFF_FFFF]),
            quiet(),
            Step::ok(standard::INITIATE_CAPTURE, &[0, 0]),
            Step::data(op::GET_EVENT, &[], plain(&[(0x4002, 5)])),
            info(5, 2, "B.NEF"),
            // No partial read listed.
            Step::data(standard::GET_OBJECT, &[5], vec![1, 2]),
        ],
    );
    nikon.set_destination(Destination::Host).unwrap();
    nikon.shoot(Focus::Auto).unwrap();
    nikon.shoot(Focus::Leave).unwrap();
    nikon.set_destination(Destination::Card).unwrap();
    nikon.shoot(Focus::Auto).unwrap();
    let news = nikon.poll().unwrap();
    nikon.fetch(frame(&news), 10, &mut Vec::new()).unwrap();
    done(&nikon);
}

#[test]
fn a_body_without_a_release_or_for_both_places_is_refused() {
    let mut nikon = started(&[op::GET_EVENT], &[], vec![]);
    for to in [Destination::Card, Destination::Host, Destination::Both] {
        assert!(nikon.set_destination(to).is_err(), "{to:?}");
    }
    assert!(z().set_destination(Destination::Both).is_err());
    assert_eq!(z().destination(), Some(Destination::Card));
}

#[test]
fn the_older_queue_stands_in_for_a_newer_one_refused() {
    let mut nikon = z();
    then(
        &mut nikon,
        [
            Step::refused(op::GET_EVENT_EXTENDED, &[], 0x2005),
            Step::data(op::GET_EVENT, &[], plain(&[(0x4003, 5)])),
        ],
    );
    assert_eq!(
        nikon.poll().unwrap(),
        [News::Other("removed 00000005".into())]
    );
    done(&nikon);
}

#[test]
fn a_body_without_a_queue_is_heard_by_its_plain_events() {
    let mut nikon = started(&[standard::INITIATE_CAPTURE], &[], vec![]);
    nikon.session.transport_mut().events.push_back(Event {
        code: event::OBJECT_REMOVED,
        transaction: 0,
        params: Params::from([5]),
    });
    assert_eq!(
        nikon.poll().unwrap(),
        [News::Other("removed 00000005".into())]
    );
}

#[test]
fn a_folder_is_no_frame_and_one_undescribed_is_still_told() {
    let mut nikon = z();
    let folder = object_info(codes::format::ASSOCIATION, 0, "101NIKON");
    then(
        &mut nikon,
        [
            events(&[(0x4002, &[1]), (0x4002, &[2]), (0x4002, &[3])]),
            Step::data(standard::GET_OBJECT_INFO, &[1], folder),
            Step::refused(standard::GET_OBJECT_INFO, &[2], response::DEVICE_BUSY),
            Step::refused(standard::GET_OBJECT_INFO, &[3], 0x200F),
            quiet(),
            info(2, 9, "C.NEF"),
        ],
    );
    let news = nikon.poll().unwrap();
    assert!(matches!(news[0], News::Other(_)));
    let bare = frame(&news[1..]);
    assert_eq!((bare.handle, bare.size, bare.storage), (3, 0, Some(0)));
    // The busy one is asked about again.
    assert_eq!(frame(&nikon.poll().unwrap()).handle, 2);
    done(&nikon);
}

#[test]
fn many_frames_are_asked_about_a_part_at_a_time() {
    let mut nikon = z();
    let many = AT_ONCE as u32 + 3;
    let told: Vec<(u16, u32)> = (1..=many).map(|h| (0x4002, h)).collect();
    then(
        &mut nikon,
        [
            Step::refused(op::GET_EVENT_EXTENDED, &[], 0x2005),
            Step::data(op::GET_EVENT, &[], plain(&told)),
        ],
    );
    then(
        &mut nikon,
        (1..=AT_ONCE as u32).map(|h| info(h, 9, "D.NEF")),
    );
    assert_eq!(nikon.poll().unwrap().len(), AT_ONCE);
    then(&mut nikon, [quiet()]);
    then(
        &mut nikon,
        (AT_ONCE as u32 + 1..=many).map(|h| info(h, 9, "D.NEF")),
    );
    assert_eq!(nikon.poll().unwrap().len(), 3);
    done(&nikon);
}

#[test]
fn events_nobody_can_take_stay_with_the_camera() {
    let mut nikon = z();
    let many: Vec<(u16, u32)> = (0..HELD as u32).map(|h| (0x4002, h)).collect();
    nikon.held = events::read(&plain(&many), Layout::Plain);
    // Nothing is asked: the script is empty.
    nikon.listen().unwrap();
    assert_eq!(nikon.held.len(), HELD);
}

#[test]
fn news_nobody_could_be_told_stops_the_asking() {
    let mut nikon = z();
    nikon.news = vec![News::Other(String::new()); HELD];
    // Nothing is asked of the camera.
    assert_eq!(nikon.poll().unwrap().len(), HELD);
    then(&mut nikon, [quiet()]);
    assert!(nikon.poll().unwrap().is_empty());
    done(&nikon);
}

#[test]
fn a_frame_of_no_size_or_too_large_is_an_error() {
    let mut nikon = z();
    let unsized_frame = Frame {
        handle: 7,
        storage: Some(1),
        ..Frame::default()
    };
    for size in [0, u32::MAX] {
        then(&mut nikon, [info(7, size, "E.NEF")]);
        let e = nikon
            .fetch(&unsized_frame, u64::MAX, &mut Vec::new())
            .unwrap_err();
        assert!(matches!(e, Error::NoSize));
    }
    let frame = Frame {
        size: 9,
        ..unsized_frame
    };
    let e = nikon.fetch(&frame, 8, &mut Vec::new()).unwrap_err();
    assert!(matches!(e, Error::TooLarge(8)));
    done(&nikon);
}

#[test]
fn a_size_past_32_bits_is_asked_for_and_held_to_the_limit() {
    let operations = [op::GET_OBJECT_SIZE, op::GET_PARTIAL_OBJECT];
    let mut nikon = started(&operations, &[], vec![]);
    let frame = Frame {
        handle: 7,
        storage: Some(1),
        ..Frame::default()
    };
    let size = |n: u64| Step::data(op::GET_OBJECT_SIZE, &[7], n.to_le_bytes().to_vec());
    then(
        &mut nikon,
        [
            size(0),
            size(5 << 30),
            size(3),
            Step::data(op::GET_PARTIAL_OBJECT, &[7, 0, 0, 3, 0], vec![1, 2, 3]),
        ],
    );
    let mut fetch = |limit| nikon.fetch(&frame, limit, &mut Vec::new());
    assert!(matches!(fetch(1 << 30), Err(Error::NoSize)));
    assert!(matches!(fetch(1 << 30), Err(Error::TooLarge(_))));
    fetch(1 << 30).unwrap();
    done(&nikon);
}

#[test]
fn a_setting_is_sent_as_its_own_type_and_read_back() {
    let mut nikon = z();
    let set = |code: u16, data: Vec<u8>| {
        Step::sent(standard::SET_DEVICE_PROP_VALUE, &[u32::from(code)], data)
    };
    then(
        &mut nikon,
        [
            set(common::ISO, vec![200, 0]).answered(response::DEVICE_BUSY),
            set(common::ISO, vec![200, 0]),
            // Not yet, and then done.
            iso(400),
            iso(200),
            set(property::SHUTTER_SPEED, vec![0xFA, 0, 1, 0]),
            shutter(SPEEDS[2]),
        ],
    );
    nikon.waits.retry = Duration::from_secs(1);
    nikon.set(Setting::Iso, "200").unwrap();
    nikon.set(Setting::Shutter, "1/250").unwrap();
    assert_eq!(nikon.setting(Setting::Iso).now.as_deref(), Some("200"));
    // Not in its list, not a number, and not had: nothing is sent.
    assert!(nikon.set(Setting::Iso, "300").is_err());
    assert!(nikon.set(Setting::Shutter, "soon").is_err());
    assert!(nikon.set(Setting::Aperture, "4").is_err());
    done(&nikon);
}

#[test]
fn a_setting_kept_as_it_was_is_an_error() {
    let mut nikon = z();
    nikon.waits.retry = Duration::ZERO;
    then(
        &mut nikon,
        [
            Step::sent(
                standard::SET_DEVICE_PROP_VALUE,
                &[u32::from(common::ISO)],
                vec![100, 0],
            ),
            iso(400),
        ],
    );
    assert!(matches!(
        nikon.set(Setting::Iso, "100"),
        Err(Error::Ignored)
    ));
}

#[test]
fn a_liar_ends_in_answers_and_errors() {
    let shutter = description(
        property::SHUTTER_SPEED,
        6,
        1,
        SPEEDS[1],
        &listed(6, &SPEEDS),
    );
    let info = device_info(10, "", "Nikon Corporation", "Z 8", Z);
    let codes = [common::ISO, property::SHUTTER_SPEED, property::LIVE_VIEW];
    let good = vec![
        (standard::GET_DEVICE_INFO, info),
        (standard::GET_DEVICE_PROP_DESC, shutter),
        (standard::GET_OBJECT_INFO, object_info(NEF, 9, "F.NEF")),
        (standard::GET_OBJECT, vec![1; 9]),
        (standard::GET_PARTIAL_OBJECT, vec![1; 9]),
        (op::GET_VENDOR_PROPERTIES, u16s(&codes)),
        (
            op::GET_EVENT_EXTENDED,
            extended(&[(0x4002, &[1]), (0xC101, &[0]), (0x4006, &[0xD100])]),
        ),
    ];
    let mut began = 0;
    for seed in 0..20_000 {
        let Ok(session) = Session::open(Liar::new(seed, good.clone())) else {
            continue;
        };
        let Ok(mut nikon) = Nikon::start(session) else {
            continue;
        };
        began += 1;
        nikon.waits = Waits {
            retry: Duration::ZERO,
            exposure: Duration::ZERO,
        };
        try_everything(&mut nikon);
        assert!(nikon.held.len() + nikon.told.len() < HELD + ANSWER as usize / 4);
        let _ = nikon.finish();
    }
    // Enough of them came past the start to have tried the rest.
    assert!(began > 500, "{began}");
}

#[test]
fn one_from_the_memory_at_another_size_is_kept() {
    for came in [vec![1, 2, 3], vec![1, 2, 3, 4, 5]] {
        let mut nikon = z();
        then(
            &mut nikon,
            [
                events(&[(0xC101, &[0])]),
                info(IN_MEMORY, 4, "A.NEF"),
                Step::data(standard::GET_OBJECT, &[IN_MEMORY], came.clone()),
            ],
        );
        let told = nikon.poll().unwrap();
        let mut got = Vec::new();
        nikon.fetch(frame(&told), 5, &mut got).unwrap();
        assert_eq!(got, came);
        done(&nikon);
    }
}

#[test]
fn one_the_memory_does_not_have_is_no_frame_and_one_undescribed_is_told_once() {
    for (code, frames) in [(response::INVALID_OBJECT, 0), (0x2002, 1)] {
        let mut nikon = z();
        then(&mut nikon, [events(&[(0xC101, &[0])])]);
        let refused = || Step::refused(standard::GET_OBJECT_INFO, &[IN_MEMORY], code);
        then(&mut nikon, [refused()]);
        // It may not be there yet.
        for _ in 1..OFFERS {
            assert!(nikon.poll().unwrap().is_empty());
            then(&mut nikon, [quiet(), refused()]);
        }
        let told = nikon.poll().unwrap();
        let count = told.iter().filter(|n| matches!(n, News::Frame(_))).count();
        assert_eq!((told.len(), count), (1, frames), "{code:x}");
        if frames == 1 {
            then(&mut nikon, [refused()]);
            assert!(nikon.fetch(frame(&told), 9, &mut Vec::new()).is_err());
        }
        then(&mut nikon, [quiet()]);
        assert!(nikon.poll().unwrap().is_empty());
        done(&nikon);
    }
}

#[test]
fn a_bulb_exposure_is_not_begun_by_the_standard_property_either() {
    for held in HELD_OPEN {
        let mut nikon = z();
        nikon.known.clear();
        nikon.known.insert(
            common::EXPOSURE_TIME,
            Property {
                code: common::EXPOSURE_TIME,
                now: Some(held),
                ..Property::default()
            },
        );
        assert!(nikon.shoot(Focus::Leave).is_err());
        done(&nikon);
    }
}

#[test]
fn a_start_that_fails_closes_the_session() {
    let mut session = opened(0xA, "Nikon Corporation", Z);
    session.transport_mut().push([
        Step::broken(op::GET_VENDOR_PROPERTIES, &[], vec![]),
        Step::ok(standard::CLOSE_SESSION, &[]),
    ]);
    let left = session.transport().left.clone();
    assert!(matches!(Nikon::start(session), Err(Error::Timeout)));
    assert_eq!(left.get(), 0);
}

#[test]
fn a_shutter_speed_goes_back_to_the_property_it_was_read_from() {
    let standard_speed = |now| described(common::EXPOSURE_TIME, 6, now, &[80, 166]);
    let mut nikon = started(
        Z,
        &[u32::from(common::EXPOSURE_TIME)],
        vec![standard_speed(80)],
    );
    let was = nikon.value(Setting::Shutter).unwrap();
    assert_eq!(was, SPEEDS[1]);
    // The camera says it changed and will not say to what.
    let code = u32::from(property::SHUTTER_SPEED);
    then(
        &mut nikon,
        [
            events(&[(0x4006, &[code])]),
            Step::refused(standard::GET_DEVICE_PROP_DESC, &[code], 0x2002),
        ],
    );
    nikon.poll().unwrap();
    assert_eq!(nikon.value(Setting::Shutter), None);
    // The other property counts in another unit.
    then(
        &mut nikon,
        [
            Step::sent(
                standard::SET_DEVICE_PROP_VALUE,
                &[code],
                (was as u32).to_le_bytes().to_vec(),
            ),
            shutter(was),
        ],
    );
    nikon.set_value(Setting::Shutter, was).unwrap();
    done(&nikon);
}

#[test]
fn a_setting_waits_for_the_exposure_to_end() {
    let mut nikon = z();
    nikon.control = true;
    let code = u32::from(common::ISO);
    then(
        &mut nikon,
        [
            Step::refused(op::DEVICE_READY, &[], response::DEVICE_BUSY),
            ready(),
            Step::sent(standard::SET_DEVICE_PROP_VALUE, &[code], vec![200, 0]),
            iso(200),
        ],
    );
    nikon.set_value(Setting::Iso, 200).unwrap();
    done(&nikon);
}
