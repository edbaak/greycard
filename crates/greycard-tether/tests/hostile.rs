//! Bytes from a camera that lies, fed to every public parser and to the
//! framing: nothing may panic, run on, or reserve more than came.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use greycard_tether::canon::events;
use greycard_tether::canon::exposure::Scale;
use greycard_tether::canon::format::ImageFormat;
use greycard_tether::data::{DeviceInfo, ObjectInfo};
use greycard_tether::fuji::read_changes;
use greycard_tether::nikon;
use greycard_tether::props::Property;
use greycard_tether::session::Session;
use greycard_tether::transport::{Command, Data, Transport};
use greycard_tether::usb::framing::{Framed, Pipe};
use greycard_tether::wire::{HEADER, Header, Params, Reader, kind, params_container};
use greycard_tether::{Error, Result};

/// Counts this thread's live bytes and their peak.
struct Counting;

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

fn count(by: isize) {
    let _ = LIVE.try_with(|live| {
        live.set(live.get() + by);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(live.get())));
    });
}

// SAFETY: every call is passed to the system's allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The most `f` held at once beyond what was held before it.
fn peak<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let before = LIVE.with(Cell::get);
    PEAK.with(|p| p.set(before));
    let out = f();
    (out, (PEAK.with(Cell::get) - before) as usize)
}

struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        // splitmix64.
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
    /// A word that tends to break a length.
    fn word(&mut self) -> u32 {
        match self.below(8) {
            0 => 0,
            1 => u32::MAX,
            2 => u32::MAX - self.below(16) as u32,
            3 => 0x8000_0000,
            4 => 0x4000_0000,
            5 => self.next() as u32,
            _ => self.below(40) as u32,
        }
    }
    fn spoil(&mut self, good: &[u8]) -> Vec<u8> {
        let mut out = good.to_vec();
        for _ in 0..=self.below(4) {
            match self.below(5) {
                0 if out.len() >= 4 => {
                    let at = self.below(out.len() - 3);
                    out[at..at + 4].copy_from_slice(&self.word().to_le_bytes());
                }
                1 => out.truncate(self.below(out.len() + 1)),
                2 => {
                    let more = self.below(40);
                    out.extend(self.bytes(more));
                }
                3 if !out.is_empty() => {
                    let (a, b) = (self.below(out.len()), self.below(out.len()));
                    let piece = out[a.min(b)..a.max(b)].to_vec();
                    let at = self.below(out.len());
                    out.splice(at..at, piece);
                }
                _ if !out.is_empty() => {
                    let at = self.below(out.len());
                    out[at] = self.next() as u8;
                }
                _ => {}
            }
        }
        out
    }
}

fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn record(code: u32, body: &[u8]) -> Vec<u8> {
    let mut out = words(&[8 + body.len() as u32, code]);
    out.extend_from_slice(body);
    out
}

const CODES: [u32; 14] = [
    0xC181, 0xC182, 0xC186, 0xC187, 0xC189, 0xC18A, 0xC18B, 0xC18D, 0xC1A7, 0xC1A9, 0xC1B6, 0xC1B8,
    0xC1F6, 0,
];

/// Records with true lengths and false insides.
fn made_up_answer(noise: &mut Noise) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..noise.below(8) {
        let code = CODES[noise.below(CODES.len())];
        let mut body = Vec::new();
        if code == 0xC18A {
            let property = [0xD103, 0xD120, 0xD123, 0xD17D][noise.below(4)];
            body.extend(words(&[property, [1, 3, 3, 3, 7][noise.below(5)]]));
        }
        for _ in 0..noise.below(14) {
            body.extend(noise.word().to_le_bytes());
        }
        let odd = noise.below(4);
        body.extend(noise.bytes(odd));
        out.extend(record(code, &body));
    }
    out.extend(words(&[8, 0]));
    out
}

/// Every parser over one run of bytes.
fn parse_all(bytes: &[u8]) {
    let (_, most) = peak(|| {
        let _ = DeviceInfo::read(bytes);
        let _ = ObjectInfo::read(bytes);
        let _ = Header::read(bytes);
        let _ = read_changes(bytes);
        assert!(Params::read(bytes).as_slice().len() <= 5);
        let _ = Reader::new(bytes, "test").string();
        let _ = Reader::new(bytes, "test").u16s();
        let _ = Reader::new(bytes, "test").u32s();
        if let Ok(format) = ImageFormat::read(&mut Reader::new(bytes, "test")) {
            let _ = format.to_string();
        }
        for event in events::read(bytes) {
            if let events::Event::Property { value, .. } = event
                && let Some(n) = value.first_chunk()
            {
                let n = u32::from_le_bytes(*n);
                for scale in [Scale::Iso, Scale::Aperture, Scale::Shutter] {
                    let _ = scale.name(n);
                }
            }
        }
    });
    // Counts are never believed: at worst a small multiple of the bytes.
    assert!(
        most <= 40 * bytes.len() + 4096,
        "{most} for {}",
        bytes.len()
    );
}

#[test]
fn no_parser_panics_or_believes_a_count() {
    let mut noise = Noise(1);
    let mut device = vec![100, 0, 6, 0, 0, 0, 100, 0, 0, 0, 0];
    for list in 0..5u32 {
        device.extend(words(&[2]));
        device.extend([list as u8, 0x10, 1, 0x90]);
    }
    device.extend([2, b'M', 0, 0, 0, 2, b'N', 0, 0, 0, 0, 0]);
    let mut object = vec![0; 52];
    object.extend([3, b'A', 0, b'B', 0, 0, 0, 0]);
    let changes = [2, 0, 9, 0xD2, 1, 0, 0, 0, 7, 0xD2, 1, 0, 0, 0].to_vec();
    let format = words(&[2, 16, 6, 0, 3, 16, 1, 0, 3]);
    let good = [device, object, changes, format];
    for _ in 0..300_000 {
        let base = match noise.below(3) {
            0 => made_up_answer(&mut noise),
            1 => good[noise.below(good.len())].clone(),
            _ => {
                let n = noise.below(200);
                noise.bytes(n)
            }
        };
        parse_all(&base);
        parse_all(&noise.spoil(&base));
    }
}

/// A device that answers reads from a list, then with silence.
struct Liar {
    reads: VecDeque<Vec<u8>>,
    events: VecDeque<Vec<u8>>,
    status: Vec<u8>,
    calls: usize,
}

impl Pipe for Liar {
    fn max_packet(&self) -> usize {
        512
    }
    fn read(&mut self, len: usize, _: Duration) -> Result<Vec<u8>> {
        self.calls += 1;
        let mut next = self.reads.pop_front().ok_or(Error::Timeout)?;
        if next.len() > len {
            self.reads.push_front(next.split_off(len));
        }
        Ok(next)
    }
    fn write(&mut self, _: Vec<u8>, _: Duration) -> Result<()> {
        Ok(())
    }
    fn interrupt(&mut self, _: Duration) -> Result<Option<Vec<u8>>> {
        self.calls += 1;
        Ok(self.events.pop_front())
    }
    fn class_out(&mut self, _: u8, _: &[u8]) -> Result<()> {
        Ok(())
    }
    fn class_in(&mut self, _: u8, _: u16) -> Result<Vec<u8>> {
        Ok(self.status.clone())
    }
    fn clear_halt(&mut self) -> Result<()> {
        Ok(())
    }
}

/// A sink that counts, and can fail.
struct Sink {
    got: u64,
    fail_at: u64,
}

impl io::Write for Sink {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.got >= self.fail_at {
            return Err(io::Error::other("full"));
        }
        self.got += data.len() as u64;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_framing_keeps_to_its_limit_whatever_comes() {
    let mut noise = Noise(2);
    for _ in 0..60_000 {
        let command = Command {
            operation: 0x1009,
            transaction: 3,
            params: Params::from([1]),
        };
        let mut reads = VecDeque::new();
        for _ in 0..noise.below(6) {
            let mut bytes = match noise.below(4) {
                0 => params_container(kind::RESPONSE, 0x2001, 3, &Params::default()),
                1 => {
                    let mut data = Header {
                        length: noise.word().max(12),
                        kind: kind::DATA,
                        code: 0x1009,
                        transaction: 3,
                    }
                    .write()
                    .to_vec();
                    let n = noise.below(1500);
                    data.extend(noise.bytes(n));
                    data
                }
                2 => Vec::new(),
                _ => {
                    let n = noise.below(1500);
                    noise.bytes(n)
                }
            };
            if noise.below(3) == 0 {
                bytes = noise.spoil(&bytes);
            }
            reads.push_back(bytes);
        }
        let n = noise.below(8);
        let status = noise.bytes(n);
        // "Busy" sleeps; it is bounded at 20 rounds and not tried here.
        let status = if status.get(2..4) == Some(&[0x19, 0x20]) {
            Vec::new()
        } else {
            status
        };
        let limit = noise.below(3000) as u64;
        let mut sink = Sink {
            got: 0,
            fail_at: if noise.below(4) == 0 {
                noise.below(600) as u64
            } else {
                u64::MAX
            },
        };
        let events = (0..noise.below(5))
            .map(|_| {
                let good = params_container(kind::EVENT, 0x4002, 1, &Params::from([7]));
                noise.spoil(&good)
            })
            .collect();
        let mut framed = Framed::new(Liar {
            reads,
            events,
            status,
            calls: 0,
        });
        let ((), most) = peak(|| {
            let data = Data::In {
                sink: &mut sink,
                limit,
            };
            let _ = framed.transact(&command, data);
            let _ = framed.transact(&command, Data::None);
            let _ = framed.transact(&command, Data::Out(&[1; 500]));
            for _ in 0..8 {
                let _ = framed.next_event(Duration::ZERO);
            }
            let _ = framed.reset();
        });
        assert!(sink.got <= limit, "{} past {limit}", sink.got);
        assert!(most < 64 << 10, "{most}");
    }
}

/// A transport whose data is whatever `answer` makes.
struct Script<F>(F);

impl<F: FnMut(&Command) -> (u16, Vec<u8>)> Transport for Script<F> {
    fn transact(
        &mut self,
        command: &Command,
        data: Data<'_>,
    ) -> Result<greycard_tether::transport::Response> {
        let (code, bytes) = (self.0)(command);
        if let Data::In { sink, limit } = data {
            if bytes.len() as u64 > limit {
                return Err(Error::TooLarge(limit));
            }
            sink.write_all(&bytes).map_err(Error::Write)?;
        }
        Ok(greycard_tether::transport::Response {
            code,
            params: Params::default(),
        })
    }
    fn next_event(&mut self, _: Duration) -> Result<Option<greycard_tether::transport::Event>> {
        Ok(None)
    }
    fn reset(&mut self) -> Result<()> {
        Ok(())
    }
}

#[test]
fn a_session_with_a_liar_ends_in_an_answer_or_an_error() {
    let mut noise = Noise(3);
    for _ in 0..40_000 {
        let mut inner = Noise(noise.next());
        let script = Script(move |command: &Command| {
            let n = inner.below(120);
            let data = match command.operation {
                0x1001 if inner.below(4) != 0 => {
                    let mut d = vec![0; 11];
                    d.extend(words(&[0, 0, 0, 0, 0]));
                    d.extend([0; 4]);
                    d
                }
                // A part is never larger than was asked for.
                0x101B => {
                    let want = command.params.get(2) as usize;
                    let some = inner.below(want + 1);
                    inner.bytes(some.min(64))
                }
                _ => inner.bytes(n),
            };
            let code = if inner.below(5) == 0 {
                inner.next() as u16
            } else {
                0x2001
            };
            (code, data)
        });
        let Ok(mut session) = Session::open(script) else {
            continue;
        };
        let _ = session.storage_ids();
        let _ = session.object_handles();
        let _ = session.object_info(1);
        let mut out = Vec::new();
        let size = noise.below(5000) as u64;
        if session.object_in_parts(0x101B, 1, size, &mut out).is_ok() {
            assert_eq!(out.len() as u64, size);
        }
        assert!(out.len() as u64 <= size);
        let _ = session.object(1, 80, &mut io::sink());
        let _ = session.close();
    }
}

/// The largest answer of each kind reserves no more than a small
/// multiple of itself.
#[test]
fn the_new_parsers_reserve_no_more_than_came() {
    use nikon::events::{Layout, read};
    let mut noise = Noise(4);
    for _ in 0..20_000 {
        let mut data = vec![0x0F, 0x50, 6, 0, 1];
        data.extend(words(&[noise.word(), noise.word()]));
        data.push(noise.below(4) as u8);
        data.extend(noise.word().to_le_bytes());
        let some = noise.below(60);
        data.extend(noise.bytes(some));
        let data = noise.spoil(&data);
        let (_, most) = peak(|| Property::read(&data).map(drop));
        assert!(most <= 64 + 32 * data.len(), "{most} for {}", data.len());
        for layout in [Layout::Plain, Layout::Extended] {
            let (_, most) = peak(|| drop(read(&data, layout)));
            assert!(most <= 256 + 32 * data.len(), "{most} for {}", data.len());
        }
    }
    // A long list is counted and not kept.
    let mut long = vec![0x0F, 0x50, 2, 0, 1, 0, 0, 2, 0xFF, 0xFF];
    long.resize(10 + 0xFFFF, 7);
    let (property, most) = peak(|| Property::read(&long).unwrap());
    assert!(property.list().is_empty());
    assert!(most <= 32 << 10, "{most}");
}

#[test]
fn a_length_of_eleven_is_no_header() {
    let mut short = params_container(kind::RESPONSE, 0x2001, 1, &Params::default());
    short[0] = HEADER as u8 - 1;
    assert!(Header::read(&short).is_err());
}
