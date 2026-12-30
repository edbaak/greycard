//! Try the tethering layer on a real camera, and print what it says.
//!
//!     cargo run -p greycard-tether --example tether_probe -- --help
//!
//! With no flags it lists the cameras on the bus and opens none. It has
//! no way to delete from a card or format one, and writes only new
//! files, only in the empty folder it is given. It changes a camera
//! setting only under the flags that say so, but for what remote
//! control is made of: a Canon's remote mode, a Nikon's camera mode as
//! it shoots, and a Sony's priority. All are put back at the end, and
//! so are the ISO, the aperture, the shutter speed, and the
//! destination, but not a Canon's image format. Enter ends a run early
//! and by the same way out; Ctrl-C puts nothing back.
//!
//! What it prints and traces is meant to be sent to us. The camera's
//! serial number, the names in it, and the frames' own file names are
//! left out of both, unless `--keep-private` asks for them.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use clap::{Args as Flags, Parser, ValueEnum};
use greycard_tether::canon::format::Raw;
use greycard_tether::canon::{self, Eos};
use greycard_tether::codes::format;
use greycard_tether::fuji::{self, Fujifilm};
use greycard_tether::maker::Maker;
use greycard_tether::nikon::Nikon;
use greycard_tether::session::Session;
use greycard_tether::sony::Sony;
use greycard_tether::tether::{
    Before, Destination, Focus, Frame, News, PutBack, Setting, Tether, plain_file_name,
};
use greycard_tether::trace::{Redact, Traced, is_known, masked};
use greycard_tether::transport::Transport;
use greycard_tether::{Error, usb};

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

/// A frame larger than this is taken for a mistake.
const LARGEST: u64 = 1 << 30;
/// How long a run that is told to stop waits for a photo that is
/// nowhere but in the camera's memory.
const LAST_PHOTO: Duration = Duration::from_secs(10);
/// A key heard this soon was pressed before the run, and waited.
const TYPED_AHEAD: Duration = Duration::from_millis(500);

#[derive(Parser)]
#[command(about = "Try the tethering layer on a camera")]
struct Args {
    /// Which camera, by its number in the list
    #[arg(long, default_value_t = 1)]
    device: usize,
    /// Open the camera and print what it can do
    #[arg(long)]
    info: bool,
    /// Take a Canon, a Nikon, or a Sony under control and print what it
    /// tells
    #[arg(long, visible_alias = "canon")]
    follow: bool,
    /// How long to listen
    #[arg(
        long,
        default_value_t = 20,
        value_name = "SECONDS",
        requires = "follow"
    )]
    seconds: u64,
    #[command(flatten)]
    shot: Shot,
    #[command(flatten)]
    changes: Changes,
    /// Read a Fujifilm's tether state. Changes nothing
    #[arg(long, conflicts_with = "follow")]
    fuji: bool,
    /// Write every exchange with the camera to this new file
    #[arg(long, value_name = "FILE")]
    trace: Option<PathBuf>,
    /// Leave the serial number, the names, and the file names in what
    /// is printed and traced
    #[arg(long)]
    keep_private: bool,
}

#[derive(Flags)]
struct Shot {
    /// Shoot one frame
    #[arg(long, requires = "follow")]
    capture: bool,
    /// Shoot without focusing. A Sony must be in manual focus for it
    #[arg(long, requires = "capture")]
    no_focus: bool,
    /// Save new frames in this folder, which must exist and be empty
    #[arg(long, value_name = "FOLDER", requires = "follow")]
    download: Option<PathBuf>,
}

#[derive(Flags)]
struct Changes {
    /// CHANGES A SETTING: where frames go. Put back at the end
    #[arg(long, value_enum, requires = "download")]
    destination: Option<Place>,
    /// CHANGES A SETTING: the ISO, such as 400 or auto. Put back at the end
    #[arg(long, requires = "follow")]
    iso: Option<String>,
    /// CHANGES A SETTING: the aperture, such as 5.6. Put back at the end
    #[arg(long, requires = "follow")]
    aperture: Option<String>,
    /// CHANGES A SETTING: the shutter speed, such as 1/125. Put back at
    /// the end
    #[arg(long, requires = "follow")]
    shutter: Option<String>,
    /// CHANGES A SETTING, on a Canon: record this raw and nothing
    /// beside it. NOT put back
    #[arg(long, value_enum, requires = "follow")]
    format: Option<Format>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Place {
    Card,
    #[value(alias = "host")]
    Computer,
    Both,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Raw,
    Craw,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Stopped: {e}.");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Outcome<()> {
    let args = Args::parse();
    tracing_subscriber::fmt()
        .with_env_filter("warn")
        .with_writer(io::stderr)
        .init();

    // Neither path is printed: they may hold the user's name.
    if let Some(folder) = &args.shot.download
        && fs::read_dir(folder)
            .map_err(|e| format!("the download folder: {}", e.kind()))?
            .next()
            .is_some()
    {
        return Err("the download folder is not empty".into());
    }

    let devices = usb::devices()?;
    if devices.is_empty() {
        println!("No still-image device on the bus.");
        return Ok(());
    }
    for (i, d) in devices.iter().enumerate() {
        let (vendor, product) = (d.vendor_id(), d.product_id());
        let known = Maker::of_usb(vendor).and_then(|maker| maker.known_body(product));
        println!(
            "{}. {vendor:04x}:{product:04x} at {}: {} {} ({})",
            i + 1,
            d.place(),
            d.maker().escape_debug(),
            d.name().escape_debug(),
            known.unwrap_or("no facts for this id"),
        );
    }
    if !(args.info || args.follow || args.fuji) {
        return Ok(());
    }

    let device = args
        .device
        .checked_sub(1)
        .and_then(|i| devices.get(i))
        .ok_or("there is no camera with that number")?;
    let vendor = device.vendor_id();
    // Made before the camera is touched, and never over a file.
    let path = args.trace.as_deref();
    let (transport, trace) = with_trace(path, || device.open())?;
    match trace {
        Some(file) => {
            let redact = if args.keep_private {
                Redact::No
            } else {
                Redact::Yes
            };
            let maker = Maker::of_usb(vendor);
            let traced = Traced::new(transport, maker, redact, io::BufWriter::new(file));
            with_camera(Session::open(traced)?, vendor, &args)
        }
        None => with_camera(Session::open(transport)?, vendor, &args),
    }
}

/// Open the camera with the trace file made before it. A camera that
/// does not open leaves no file: the same command must work again.
fn with_trace<T>(
    path: Option<&Path>,
    open: impl FnOnce() -> Result<T, Error>,
) -> Outcome<(T, Option<File>)> {
    let made = path.map(|path| {
        create(path.into())
            .map(|(_, file)| file)
            .map_err(|e| format!("the trace file: {}", e.kind()))
    });
    let file = made.transpose()?;
    match open() {
        Ok(camera) => Ok((camera, file)),
        Err(e) => {
            // Ours, made above, and empty.
            drop(file);
            if let Some(path) = path {
                let _ = fs::remove_file(path);
            }
            Err(match e {
                Error::Busy => "another program is using the camera; see the run sheet".into(),
                e => e.into(),
            })
        }
    }
}

fn with_camera<T: Transport>(session: Session<T>, vendor: u16, args: &Args) -> Outcome<()> {
    if args.info {
        print_info(&session, args.keep_private);
    }
    let session = if args.follow {
        let stop = Arc::new(AtomicBool::new(false));
        let heard = stop.clone();
        // It waits for a key for as long as the program runs.
        std::thread::spawn(move || heed_enter(io::stdin().lock(), TYPED_AHEAD, &heard));
        match Maker::of(vendor, session.info()) {
            Some(Maker::Canon) => follow(Eos::start(session)?, args, &stop, set_canon_format)?,
            Some(Maker::Nikon) => follow(Nikon::start(session)?, args, &stop, no_format)?,
            Some(Maker::Sony) => follow(Sony::start(session)?, args, &stop, no_format)?,
            other => {
                session.abandon();
                return Err(match other {
                    Some(_) => "for a Fujifilm there is only --fuji".into(),
                    None => "this is no Canon, Nikon, or Sony, or says it is another's".into(),
                });
            }
        }
    } else if args.fuji {
        fuji_state(session, args.keep_private)?
    } else {
        session
    };
    session.close()?;
    println!("Session closed.");
    Ok(())
}

/// Text of the owner's: itself where that was asked for, or a mark.
fn private(text: &str, keep: bool) -> String {
    if keep {
        text.escape_debug().to_string()
    } else {
        masked(text)
    }
}

fn print_info<T: Transport>(session: &Session<T>, keep_private: bool) {
    let info = session.info();
    println!("Maker: {}", info.manufacturer.escape_debug());
    println!("Model: {}", info.model.escape_debug());
    println!("Firmware: {}", info.version.escape_debug());
    println!("Serial number: {}", private(&info.serial, keep_private));
    println!(
        "Vendor extension: {:#x}, version {}, {:?}",
        info.vendor_extension, info.vendor_extension_version, info.vendor_extension_desc
    );
    for (name, codes) in [
        ("Operations", &info.operations),
        ("Events", &info.events),
        ("Properties", &info.properties),
        ("Capture formats", &info.capture_formats),
        ("Image formats", &info.image_formats),
    ] {
        let codes: Vec<String> = codes.iter().map(|c| format!("{c:04x}")).collect();
        println!("{name}: {}", codes.join(" "));
    }
}

fn set_canon_format<T: Transport>(eos: &mut Eos<T>, format: Format) -> Result<(), Error> {
    eos.set_raw(match format {
        Format::Raw => Raw::Plain,
        Format::Craw => Raw::Compact,
    })
}

fn no_format<C>(_: &mut C, _: Format) -> Result<(), Error> {
    Err(Error::Unsupported("--format, which is for a Canon".into()))
}

/// The part with the camera under control. It is given its own ways back
/// whatever goes wrong in it.
fn follow<C: Tether>(
    mut camera: C,
    args: &Args,
    stop: &AtomicBool,
    set_format: impl Fn(&mut C, Format) -> Result<(), Error>,
) -> Outcome<Session<C::Wire>> {
    let mut before = Before::read(&camera);
    let done = trial(&mut camera, args, stop, &mut before, set_format);
    let back = before.put_back(&mut camera);
    println!("{}", describe_back(&back, args.changes.format.is_some()));
    match (camera.finish(), done) {
        (Ok(session), Ok(())) => Ok(session),
        (Ok(session), Err(e)) => {
            session.abandon();
            Err(e)
        }
        (Err(e), Ok(())) => Err(e.into()),
        (Err(end), Err(e)) => {
            println!("The camera was not left as it should be: {end}.");
            Err(e)
        }
    }
}

/// What became of the settings, in one line.
fn describe_back(back: &PutBack, format: bool) -> String {
    let mut parts = Vec::new();
    if !back.done.is_empty() {
        parts.push(format!("Put back: {}.", back.done.join(", ")));
    }
    if !back.failed.is_empty() {
        let failed = back.failed.join("; ");
        parts.push(format!(
            "NOT put back: {failed}. Please set it on the camera."
        ));
    }
    if format {
        parts.push("The image format was asked to change and is NOT put back.".into());
    }
    if parts.is_empty() {
        return "No setting to put back.".into();
    }
    parts.join(" ")
}

/// Note when Enter is pressed. An input that is closed is no key, and
/// what comes within `ahead` was typed before the run.
fn heed_enter(mut input: impl BufRead, ahead: Duration, stop: &AtomicBool) {
    let began = Instant::now();
    let mut line = Vec::new();
    while let Ok(1..) = input.read_until(b'\n', &mut line)
        && line.ends_with(b"\n")
    {
        if began.elapsed() >= ahead {
            stop.store(true, Ordering::Relaxed);
            println!("Stopping. Wait for the program to end.");
            return;
        }
        line.clear();
    }
}

const SETTINGS: [Setting; 3] = [Setting::Iso, Setting::Aperture, Setting::Shutter];

fn trial<C: Tether>(
    camera: &mut C,
    args: &Args,
    stop: &AtomicBool,
    before: &mut Before,
    set_format: impl Fn(&mut C, Format) -> Result<(), Error>,
) -> Outcome<()> {
    println!("Under control.");
    for which in SETTINGS {
        println!("{which:?}: {}", describe_setting(camera, which));
    }
    println!("Destination: {:?}", camera.destination());
    for line in camera.report() {
        println!("{line}");
    }

    let changes = &args.changes;
    let wanted = [&changes.iso, &changes.aperture, &changes.shutter];
    for (which, name) in SETTINGS.into_iter().zip(wanted) {
        if let Some(name) = name {
            before.set(camera, which, name)?;
            println!("Set {which:?} to {name}.");
        }
    }
    if let Some(format) = changes.format {
        set_format(camera, format)?;
        println!("Set the image format.");
    }
    if let Some(place) = changes.destination {
        camera.set_destination(match place {
            Place::Card => Destination::Card,
            Place::Computer => Destination::Host,
            Place::Both => Destination::Both,
        })?;
        println!("Set the destination.");
    }

    if only_here(camera.destination(), changes.destination) {
        if args.shot.capture {
            return Err(
                "the camera is set to send photos to the computer alone, so nothing was \
                        shot; add --destination and --download"
                    .into(),
            );
        }
        println!("NOTE: the camera is set to send photos to the computer alone.");
    }

    let began = Instant::now();
    let mut frames = Frames {
        folder: args.shot.download.as_deref(),
        keep_private: args.keep_private,
        count: 0,
        began,
    };
    // What the start and the settings brought is not news, but a frame
    // that waited in the camera's memory is.
    let old = camera.poll()?;
    println!("{} things told at the start.", old.len());
    for news in old.iter().filter(|news| matches!(news, News::Frame(_))) {
        frames.tell(camera, news);
    }
    let stopped = || stop.load(Ordering::Relaxed);
    // A photo that would be lost if we left before it came.
    let mut owed = None;
    if args.shot.capture && !stopped() {
        let focus = if args.shot.no_focus {
            Focus::Leave
        } else {
            Focus::Auto
        };
        println!("{} shooting", frames.now());
        camera.shoot(focus)?;
        println!("{} released", frames.now());
        if camera.destination() == Some(Destination::Host) {
            owed = Some(frames.count);
        }
    }
    println!("Listening for {} s. Enter ends it.", args.seconds);
    let listening = Instant::now();
    let mut told_to = None;
    while listening.elapsed() < Duration::from_secs(args.seconds) {
        if stopped() {
            let since = told_to.get_or_insert_with(Instant::now).elapsed();
            if owed != Some(frames.count) || since >= LAST_PHOTO {
                break;
            }
        }
        for news in camera.poll()? {
            frames.tell(camera, &news);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("{} frames.", frames.count);
    Ok(())
}

/// Whether a photo would be on no card though nobody asked for that: a
/// camera may be set so by its owner, or by a run that was stopped.
fn only_here(to: Option<Destination>, asked: Option<Place>) -> bool {
    to == Some(Destination::Host) && asked.is_none()
}

fn describe_setting<C: Tether>(camera: &C, which: Setting) -> String {
    let reading = camera.setting(which);
    format!(
        "{} of [{}]{}",
        reading.now.as_deref().unwrap_or("not told"),
        reading.choices.join(", "),
        if reading.free {
            ""
        } else {
            ", not to be set in this mode"
        }
    )
}

/// The frames of a run, numbered in the order they are told of.
struct Frames<'a> {
    folder: Option<&'a Path>,
    keep_private: bool,
    count: u32,
    began: Instant,
}

impl Frames<'_> {
    fn now(&self) -> String {
        format!("{:7.3} s ", self.began.elapsed().as_secs_f32())
    }

    fn tell<C: Tether>(&mut self, camera: &mut C, news: &News) {
        let now = self.now();
        match news {
            News::Changed(which) => {
                let value = camera.setting(*which).now;
                println!("{now} {which:?} {}", value.as_deref().unwrap_or("not told"));
            }
            News::Other(text) => println!("{now} {text}"),
            News::Copy(frame) => println!("{now} the other card's copy, {}", describe(frame)),
            News::Frame(frame) => {
                self.count += 1;
                let shown = self.shown(frame, &frame.name);
                println!("{now} FRAME {shown}, {}", describe(frame));
                if let Some(folder) = self.folder {
                    match self.save(camera, frame, folder) {
                        Ok(told) => println!("           {told}"),
                        Err(e) => println!("           not saved: {e}"),
                    }
                }
            }
        }
    }

    /// What a frame is called in what is printed.
    fn shown(&self, frame: &Frame, name: &str) -> String {
        if self.keep_private && !name.is_empty() {
            return name.escape_debug().to_string();
        }
        format!("frame-{}.{}", self.count, extension(frame, name))
    }

    /// Fetch a frame into a new file. The camera is told a frame from
    /// its memory is safe only once the file is on the disk.
    fn save<C: Tether>(&self, camera: &mut C, frame: &Frame, folder: &Path) -> Outcome<String> {
        let name = camera.name(frame)?.unwrap_or_default();
        let own = format!("frame-{}.{}", self.count, extension(frame, &name));
        // The camera does not choose where we write, and two frames can
        // share a name: a raw on one card and a C-RAW on the other.
        let first = plain_file_name(&name).unwrap_or(&own);
        let (path, mut file) = match create(folder.join(first)) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => create(folder.join(&own))?,
            made => made?,
        };
        let began = Instant::now();
        if let Err(e) = write_frame(camera, frame, &mut file) {
            // The file is ours, made above, and not whole.
            drop(file);
            fs::remove_file(&path)?;
            return Err(e.into());
        }
        let took = began.elapsed().as_secs_f32();
        let size = file.metadata()?.len();
        let rate = size as f32 / 1e6 / took;
        let mut told = format!(
            "saved {}, {size} bytes in {took:.2} s ({rate:.0} MB/s)",
            self.shown(frame, &name)
        );
        if frame.size != 0 && frame.size != size {
            told += &format!(", though the camera said {} bytes", frame.size);
        }
        // The file is whole whatever the camera makes of this.
        if let Err(e) = camera.acknowledge(frame) {
            told += &format!(", but the camera was not told so: {e}");
        }
        Ok(told)
    }
}

fn create(path: PathBuf) -> io::Result<(PathBuf, File)> {
    let made = OpenOptions::new().write(true).create_new(true).open(&path);
    made.map(|file| (path, file))
}

fn write_frame<C: Tether>(camera: &mut C, frame: &Frame, file: &mut File) -> Result<(), Error> {
    camera.fetch(frame, LARGEST, file)?;
    file.flush().map_err(Error::Write)?;
    file.sync_all().map_err(Error::Write)
}

/// A frame's numbers. Its name is told apart, or not at all.
fn describe(frame: &Frame) -> String {
    format!(
        "{:08x}, {}, format {:04x}, {} bytes",
        frame.handle,
        match frame.storage {
            Some(card) => format!("card {card:08x}"),
            None => "in the camera's memory".into(),
        },
        frame.format,
        frame.size,
    )
}

/// The extension of the camera's name where it is a short plain one, or
/// one by the frame's format.
fn extension(frame: &Frame, name: &str) -> String {
    if let Some((_, extension)) = plain_file_name(name).and_then(|n| n.split_once('.'))
        && extension.len() <= 4
    {
        return extension.to_ascii_lowercase();
    }
    match frame.format {
        canon::object_format::CR3 => "cr3",
        canon::object_format::CR2 => "cr2",
        greycard_tether::sony::ARW => "arw",
        format::EXIF_JPEG => "jpg",
        _ => "bin",
    }
    .into()
}

fn fuji_state<T: Transport>(session: Session<T>, keep_private: bool) -> Outcome<Session<T>> {
    let mut camera = Fujifilm::start(session)?;
    for (name, code) in [
        ("Priority", fuji::property::PRIORITY),
        ("Release", fuji::property::RELEASE),
        ("Focus", fuji::property::FOCUS),
    ] {
        match camera.get(code) {
            Ok(value) => println!("{name} ({code:04x}): {value:#06x}"),
            Err(e) => println!("{name} ({code:04x}): {e}"),
        }
    }
    match camera.changes() {
        Ok(changes) => {
            for c in changes {
                // What we do not know the meaning of may be private.
                if keep_private || is_known(Some(Maker::Fujifilm), c.property.into()) {
                    println!("Changed: {:04x} = {:#x}", c.property, c.value);
                } else {
                    println!("Changed: {:04x}", c.property);
                }
            }
        }
        Err(e) => println!("Changes: {e}"),
    }
    Ok(camera.finish()?)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use greycard_tether::codes::{op, response};
    use greycard_tether::tether::Reading;
    use greycard_tether::transport::{Command, Data, Event, Response};
    use greycard_tether::wire::Params;

    use super::*;

    /// What was asked of a camera, in order.
    type Log = Rc<RefCell<Vec<String>>>;

    /// A wire that says OK, and to who it is as little as it can.
    struct Wire(Log);

    impl Transport for Wire {
        fn transact(&mut self, command: &Command, data: Data<'_>) -> Result<Response, Error> {
            if let Data::In { sink, .. } = data {
                sink.write_all(&[0; 40]).map_err(Error::Write)?;
            }
            if command.operation == op::CLOSE_SESSION {
                self.0.borrow_mut().push("closed".into());
            }
            Ok(Response {
                code: response::OK,
                params: Params::default(),
            })
        }
        fn next_event(&mut self, _: Duration) -> Result<Option<Event>, Error> {
            Ok(None)
        }
        fn reset(&mut self) -> Result<(), Error> {
            Ok(())
        }
    }

    /// A camera with one ISO, and a destination.
    struct Fake {
        log: Log,
        iso: Option<i64>,
        to: Destination,
        moved: bool,
        /// A release fails.
        jammed: bool,
        /// Polls before the photo of a release comes.
        slow: Option<u32>,
        deaf: bool,
    }

    impl Fake {
        fn new() -> (Fake, Log) {
            let log = Log::default();
            let fake = Fake {
                log: log.clone(),
                iso: Some(100),
                to: Destination::Card,
                moved: false,
                jammed: false,
                slow: None,
                deaf: false,
            };
            (fake, log)
        }

        fn did(&self, what: impl Into<String>) {
            self.log.borrow_mut().push(what.into());
        }
    }

    impl Tether for Fake {
        type Wire = Wire;

        fn finish(self) -> Result<Session<Wire>, Error> {
            self.did("finished");
            Session::open(Wire(self.log))
        }
        fn poll(&mut self) -> Result<Vec<News>, Error> {
            self.slow = self.slow.map(|n| n.saturating_sub(1));
            Ok(match self.slow.take_if(|n| *n == 0) {
                Some(_) => vec![News::Frame(Frame {
                    size: 9,
                    ..Frame::default()
                })],
                None => vec![],
            })
        }
        fn shoot(&mut self, _: Focus) -> Result<(), Error> {
            self.did("shot");
            if self.jammed {
                return Err(Error::NoFocus);
            }
            self.slow = Some(3);
            Ok(())
        }
        fn destination(&self) -> Option<Destination> {
            Some(self.to)
        }
        fn set_destination(&mut self, to: Destination) -> Result<(), Error> {
            (self.to, self.moved) = (to, true);
            Ok(())
        }
        fn put_back_destination(&mut self) -> Result<bool, Error> {
            if self.moved {
                self.did("destination back");
            }
            Ok(self.moved)
        }
        fn setting(&self, which: Setting) -> Reading {
            Reading {
                now: self.value(which).map(|v| v.to_string()),
                ..Reading::default()
            }
        }
        fn set(&mut self, which: Setting, name: &str) -> Result<(), Error> {
            self.set_value(which, name.parse().unwrap())
        }
        fn value(&self, which: Setting) -> Option<i64> {
            self.iso.filter(|_| which == Setting::Iso)
        }
        fn set_value(&mut self, _: Setting, value: i64) -> Result<(), Error> {
            self.did(format!("iso {value}"));
            self.iso = Some(value);
            Ok(())
        }
        fn name(&mut self, _: &Frame) -> Result<Option<String>, Error> {
            Ok(None)
        }
        fn fetch(&mut self, _: &Frame, _: u64, sink: &mut dyn Write) -> Result<(), Error> {
            self.did("fetched");
            sink.write_all(&[7; 5]).map_err(Error::Write)
        }
        fn acknowledge(&mut self, _: &Frame) -> Result<(), Error> {
            if self.deaf {
                Err(Error::Timeout)
            } else {
                Ok(())
            }
        }
        fn report(&self) -> Vec<String> {
            vec![]
        }
    }

    fn ran(fake: Fake, flags: &[&str], stop: bool) -> Outcome<()> {
        let args = Args::try_parse_from([&["probe", "--follow"], flags].concat())?;
        follow(fake, &args, &AtomicBool::new(stop), no_format)?.close()?;
        Ok(())
    }

    /// A new folder for one test, and only what we put in it is taken
    /// away.
    fn folder(name: &str) -> PathBuf {
        let id = std::process::id();
        let path = std::env::temp_dir().join(format!("tether-probe-{name}-{id}"));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn enter_ends_a_run_by_the_normal_way_out() {
        let (fake, log) = Fake::new();
        let began = Instant::now();
        let flags = ["--iso", "400", "--capture", "--seconds", "30"];
        ran(fake, &flags, true).unwrap();
        assert!(began.elapsed() < Duration::from_secs(5));
        // And nothing was shot after it.
        assert_eq!(*log.borrow(), ["iso 400", "iso 100", "finished", "closed"]);
    }

    #[test]
    fn enter_is_heard_and_a_closed_input_is_not_enter() {
        for (typed, is) in [("\n", true), ("q\n", true), ("", false), ("q", false)] {
            let stop = AtomicBool::new(false);
            heed_enter(typed.as_bytes(), Duration::ZERO, &stop);
            assert_eq!(stop.load(Ordering::Relaxed), is, "{typed:?}");
        }
    }

    /// An Enter that waited in the terminal, and one pressed later.
    struct Keys(Vec<Duration>);

    impl io::Read for Keys {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            let Some(wait) = self.0.pop() else {
                return Ok(0);
            };
            std::thread::sleep(wait);
            to[0] = b'\n';
            Ok(1)
        }
    }

    #[test]
    fn enter_pressed_before_the_run_does_not_end_it() {
        let ahead = Duration::from_millis(200);
        for (keys, is) in [
            (vec![Duration::ZERO, Duration::ZERO], false),
            (vec![ahead, Duration::ZERO], true),
        ] {
            let stop = AtomicBool::new(false);
            heed_enter(io::BufReader::new(Keys(keys)), ahead, &stop);
            assert_eq!(stop.load(Ordering::Relaxed), is);
        }
    }

    #[test]
    fn a_photo_in_the_memory_alone_is_waited_for() {
        let folder = folder("owed");
        let (mut fake, log) = Fake::new();
        // Already shot, as Enter is pressed.
        fake.to = Destination::Host;
        let args = [
            "probe",
            "--follow",
            "--capture",
            "--seconds",
            "30",
            "--destination",
            "computer",
            "--download",
            folder.to_str().unwrap(),
        ];
        let args = Args::try_parse_from(args).unwrap();
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                stop.store(true, Ordering::Relaxed);
            });
            follow(fake, &args, &stop, no_format).unwrap();
        });
        assert_eq!(
            *log.borrow(),
            ["shot", "fetched", "destination back", "finished"]
        );
        fs::remove_file(folder.join("frame-1.bin")).unwrap();
        fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn an_error_puts_the_settings_back_and_closes() {
        let (mut fake, log) = Fake::new();
        fake.jammed = true;
        assert!(ran(fake, &["--iso", "400", "--capture"], false).is_err());
        assert_eq!(
            *log.borrow(),
            ["iso 400", "shot", "iso 100", "finished", "closed"]
        );
    }

    #[test]
    fn a_setting_not_told_is_not_changed() {
        let (mut fake, log) = Fake::new();
        fake.iso = None;
        assert!(ran(fake, &["--iso", "400"], false).is_err());
        assert_eq!(*log.borrow(), ["finished", "closed"]);
    }

    #[test]
    fn what_went_back_is_one_line() {
        let mut back = PutBack::default();
        assert_eq!(describe_back(&back, false), "No setting to put back.");
        back.done = vec!["Iso 100".into(), "where photos go".into()];
        assert_eq!(
            describe_back(&back, false),
            "Put back: Iso 100, where photos go."
        );
        back.failed = vec!["Shutter, which was 1/125 (camera busy)".into()];
        let both = describe_back(&back, true);
        assert!(both.contains("NOT put back: Shutter, which was 1/125") && !both.contains('\n'));
        assert!(both.contains("format"));
    }

    #[test]
    fn a_whole_file_is_saved_whatever_the_camera_makes_of_it() {
        let folder = folder("saved");
        let (mut fake, _) = Fake::new();
        fake.deaf = true;
        let frames = Frames {
            folder: None,
            keep_private: false,
            count: 1,
            began: Instant::now(),
        };
        let frame = Frame {
            size: 9,
            ..Frame::default()
        };
        let told = frames.save(&mut fake, &frame, &folder).unwrap();
        assert!(told.starts_with("saved frame-1.bin, 5 bytes"), "{told}");
        assert!(told.contains("the camera said 9 bytes"), "{told}");
        assert!(told.contains("was not told"), "{told}");
        fs::remove_file(folder.join("frame-1.bin")).unwrap();
        fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn a_camera_that_does_not_open_leaves_no_trace_file() {
        let folder = folder("trace");
        let path = folder.join("t.txt");
        for _ in 0..2 {
            let e = with_trace(Some(&path), || Err::<(), _>(Error::Busy)).unwrap_err();
            assert!(e.to_string().contains("another program"), "{e}");
            assert!(!path.exists());
        }
        // One that opens keeps it, and it is never written over.
        assert!(with_trace(Some(&path), || Ok(())).unwrap().1.is_some());
        assert!(with_trace(Some(&path), || Ok(())).is_err());
        assert!(path.exists());
        fs::remove_file(path).unwrap();
        fs::remove_dir(folder).unwrap();
    }

    const SERIAL: &str = "6041234";

    #[test]
    fn a_name_is_printed_only_when_asked_for() {
        assert_eq!(private(SERIAL, false), "[removed, 7 characters]");
        assert_eq!(private(SERIAL, true), SERIAL);
        let frame = Frame {
            handle: 7,
            name: "OWNER_01.NEF".into(),
            ..Frame::default()
        };
        let mut frames = Frames {
            folder: None,
            keep_private: false,
            count: 3,
            began: Instant::now(),
        };
        assert_eq!(frames.shown(&frame, &frame.name), "frame-3.nef");
        assert!(!describe(&frame).contains("OWNER"));
        // An extension could be a name too.
        assert_eq!(frames.shown(&frame, "A.OWNER"), "frame-3.bin");
        frames.keep_private = true;
        assert_eq!(frames.shown(&frame, &frame.name), "OWNER_01.NEF");
    }

    #[test]
    fn a_photo_on_no_card_has_to_be_asked_for() {
        assert!(only_here(Some(Destination::Host), None));
        assert!(!only_here(Some(Destination::Host), Some(Place::Computer)));
        assert!(!only_here(Some(Destination::Both), None));
        assert!(!only_here(None, None));
    }

    #[test]
    fn the_flags_agree_with_each_other() {
        use clap::CommandFactory;
        Args::command().debug_assert();
        let good = Args::try_parse_from(["probe", "--canon", "--capture"]).unwrap();
        assert!(good.follow && good.shot.capture);
        assert!(Args::try_parse_from(["probe", "--capture"]).is_err());
    }
}
