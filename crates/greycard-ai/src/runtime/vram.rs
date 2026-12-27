//! A card's own memory as the Linux kernel counts it, for the log and
//! for where a model's weights go (`weights`). Not for the checks before
//! a run: wgpu leaves RADV's budget out, so they have no free figure on
//! an AMD card, and this one is not given to them. Without Resizable BAR
//! what they ask for lies partly in system RAM, and they would refuse
//! runs that do well.
//!
//! Files of the card's device folder under `/sys/class/drm` say what the
//! card has, what every program has of it, and how much the CPU sees
//! (`mem_info_*`; amdgpu makes them, and any driver that does is read
//! alike). The kernel's per-client counts in `/proc/self/fdinfo` say how
//! much is this process's. Every file is world-readable, or our own. One
//! missing or not as expected leaves the figure not known.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Where the kernel lists the cards.
const CARDS: &str = "/sys/class/drm";

/// This process, for its open device files and the kernel's counts on
/// them.
const PROCESS: &str = "/proc/self";

/// One card's device folder, found once: a card keeps its place in the
/// tree while it is plugged in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Card {
    /// The device's own folder, links followed.
    device: PathBuf,
    /// Its PCI address, `0000:03:00.0`.
    slot: String,
}

/// What the kernel counts of a card's memory, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Reading {
    /// What the card has.
    pub total: u64,
    /// What every program has of it, this one with them.
    pub used: u64,
    /// This process's part of `used`, where the kernel says it.
    pub own: Option<u64>,
    /// The system memory the card uses (GTT), every program's, for the
    /// log: what a model has there is read over the bus.
    pub system: Option<u64>,
    /// The part of the card the processor can write to, and what is
    /// used of it: 256 MiB with Resizable BAR off, else
    /// the whole card.
    pub visible: Option<(u64, u64)>,
}

impl Reading {
    /// The figures in words, for the log.
    pub(super) fn said(&self) -> String {
        let gib = |b: u64| format!("{:.2} GiB", b as f64 / (1u64 << 30) as f64);
        let known = |b: Option<u64>| b.map_or("an unknown part".to_string(), gib);
        let visible = self
            .visible
            .map_or("not known".to_string(), |(total, used)| {
                format!("{} of {} in use", gib(used), gib(total))
            });
        format!(
            "{} of {} in use by the kernel's count, {} of it greycard's; {} of system memory in the card's use (GTT); visible to the processor: {visible}",
            gib(self.used),
            gib(self.total),
            known(self.own),
            known(self.system)
        )
    }
}

impl Card {
    /// The card's render node, for a test that opens it.
    #[cfg(test)]
    pub(super) fn render_node(&self) -> Option<PathBuf> {
        std::fs::read_dir(self.device.join("drm"))
            .ok()?
            .flatten()
            .map(|e| e.file_name())
            .find(|n| n.to_string_lossy().starts_with("renderD"))
            .map(|n| Path::new("/dev/dri").join(n))
    }

    /// A card whose device folder is `device`, for a test that writes
    /// the kernel's files itself.
    #[cfg(test)]
    pub(super) fn at(device: &Path) -> Self {
        Card {
            device: device.into(),
            slot: "0000:03:00.0".into(),
        }
    }

    /// The card at the PCI address `bus` as wgpu names it, or where it
    /// names none the only card of that PCI vendor and device. None
    /// where no card, or more than one, answers: never a guess.
    pub(super) fn find(bus: &str, id: (u32, u32)) -> Option<Self> {
        Self::find_in(Path::new(CARDS), bus, id)
    }

    fn find_in(cards: &Path, bus: &str, id: (u32, u32)) -> Option<Self> {
        let mut found = std::fs::read_dir(cards)
            .ok()?
            .flatten()
            .filter(|e| is_card(&e.file_name().to_string_lossy()))
            .filter_map(|e| {
                let device = std::fs::canonicalize(e.path().join("device")).ok()?;
                let slot = device.file_name()?.to_str()?.to_string();
                Some(Card { device, slot })
            })
            .filter(|card| {
                if bus.is_empty() {
                    card.id() == Some(id)
                } else {
                    card.slot.eq_ignore_ascii_case(bus)
                }
            });
        let card = found.next()?;
        found.next().is_none().then_some(card)
    }

    /// The PCI vendor and device in the card's folder.
    fn id(&self) -> Option<(u32, u32)> {
        let read = |name: &str| {
            let text = std::fs::read_to_string(self.device.join(name)).ok()?;
            u32::from_str_radix(text.trim().strip_prefix("0x")?, 16).ok()
        };
        Some((read("vendor")?, read("device")?))
    }

    /// The card's memory now.
    pub(super) fn read(&self) -> Option<Reading> {
        self.read_as(Path::new(PROCESS))
    }

    fn read_as(&self, process: &Path) -> Option<Reading> {
        let bytes = |name: &str| bytes_of(&std::fs::read_to_string(self.device.join(name)).ok()?);
        let (total, used) = (bytes("mem_info_vram_total")?, bytes("mem_info_vram_used")?);
        if total == 0 || used > total {
            return None;
        }
        Some(Reading {
            total,
            used,
            own: own_use(process, &self.slot),
            system: bytes("mem_info_gtt_used"),
            visible: bytes("mem_info_vis_vram_total").zip(bytes("mem_info_vis_vram_used")),
        })
    }
}

/// Whether `name` is a card's under `/sys/class/drm`, not one of its
/// outputs' (`card0-DP-1`) or a render node's.
fn is_card(name: &str) -> bool {
    name.strip_prefix("card")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A sysfs file's one number.
fn bytes_of(text: &str) -> Option<u64> {
    text.trim().parse().ok()
}

/// What the process at `process` has of the memory of the card at the
/// PCI address `slot`: the sum over its clients of the card, each
/// counted once however many files it has open. Nothing where it has no
/// card open: RADV opens one only once a device is made on it. A file's
/// card is the one the kernel names in it, not its node's, which a
/// container may have under another name. None where an open one names no
/// card, or ours without its figure (before Linux 5.19).
fn own_use(process: &Path, slot: &str) -> Option<u64> {
    let mut clients = BTreeMap::new();
    for file in std::fs::read_dir(process.join("fd")).ok()?.flatten() {
        // Only the cards' files are read, not everything that is open.
        if !std::fs::read_link(file.path()).is_ok_and(|to| to.starts_with("/dev/dri")) {
            continue;
        }
        // One closed since the folder was listed holds nothing.
        let info = process.join("fdinfo").join(file.file_name());
        let Ok(text) = std::fs::read_to_string(info) else {
            continue;
        };
        if !value_of(&text, "drm-pdev")?.eq_ignore_ascii_case(slot) {
            continue;
        }
        let (client, bytes) = client_of(&text)?;
        clients.insert(client, bytes);
    }
    clients
        .values()
        .try_fold(0u64, |sum, b| sum.checked_add(*b))
}

/// What an `fdinfo` has under `key`.
fn value_of<'a>(fdinfo: &'a str, key: &str) -> Option<&'a str> {
    fdinfo.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        (name == key).then(|| value.trim())
    })
}

/// The client an open card file's `fdinfo` names and what it has of the
/// card's memory; none where the kernel does not say it, or not as
/// documented.
fn client_of(fdinfo: &str) -> Option<(u64, u64)> {
    let value = |key| value_of(fdinfo, key);
    let client = value("drm-client-id")?.parse().ok()?;
    // The older name of the same figure, which newer kernels keep.
    let held = value("drm-resident-vram").or_else(|| value("drm-memory-vram"))?;
    Some((client, sized(held)?))
}

/// A `fdinfo` size: a number, and `KiB` or `MiB` where it is not bytes.
fn sized(text: &str) -> Option<u64> {
    let mut words = text.split_whitespace();
    let number: u64 = words.next()?.parse().ok()?;
    let unit = match words.next() {
        None => 1,
        Some("KiB") => 1 << 10,
        Some("MiB") => 1 << 20,
        Some(_) => return None,
    };
    if words.next().is_some() {
        return None;
    }
    number.checked_mul(unit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_core::testing::Scratch;
    use std::os::unix::fs::symlink;

    const GIB: u64 = 1 << 30;
    const NAVI: (u32, u32) = (0x1002, 0x73df);

    /// A `/sys/class/drm` and a process's folder made under a scratch
    /// one, the cards linked in as the kernel links them.
    struct Fake(Scratch);

    impl Fake {
        fn new(name: &str) -> Self {
            let fake = Fake(Scratch::new(name));
            for dir in ["class", "devices", "process/fd", "process/fdinfo"] {
                std::fs::create_dir_all(fake.at(dir)).unwrap();
            }
            fake
        }

        fn at(&self, path: &str) -> PathBuf {
            self.0.path().join(path)
        }

        fn card(&self, name: &str, slot: &str, (vendor, device): (u32, u32)) {
            let folder = self.at("devices").join(slot);
            std::fs::create_dir_all(folder.join("drm").join(name)).unwrap();
            symlink(&folder, folder.join("drm").join(name).join("device")).unwrap();
            symlink(folder.join("drm").join(name), self.at("class").join(name)).unwrap();
            self.file(slot, "vendor", &format!("{vendor:#06x}\n"));
            self.file(slot, "device", &format!("{device:#06x}\n"));
        }

        fn file(&self, slot: &str, name: &str, text: &str) {
            std::fs::write(self.at("devices").join(slot).join(name), text).unwrap();
        }

        fn memory(&self, slot: &str, total: u64, used: u64) {
            self.file(slot, "mem_info_vram_total", &format!("{total}\n"));
            self.file(slot, "mem_info_vram_used", &format!("{used}\n"));
        }

        /// The render node the kernel lists in the card's folder.
        fn node(&self, slot: &str, name: &str) {
            std::fs::create_dir_all(self.at("devices").join(slot).join("drm").join(name)).unwrap();
        }

        fn open(&self, fd: u32, to: &str, info: &str) {
            symlink(to, self.at("process/fd").join(fd.to_string())).unwrap();
            std::fs::write(self.at("process/fdinfo").join(fd.to_string()), info).unwrap();
        }

        fn find(&self, bus: &str, id: (u32, u32)) -> Option<Card> {
            Card::find_in(&self.at("class"), bus, id)
        }

        fn read(&self, bus: &str) -> Option<Reading> {
            self.find(bus, NAVI)
                .expect("the card")
                .read_as(&self.at("process"))
        }
    }

    fn info(slot: &str, client: u32, vram: &str) -> String {
        format!(
            "pos:\t0\nflags:\t02100002\nmnt_id:\t27\nino:\t754\ndrm-driver:\tamdgpu\ndrm-client-id:\t{client}\ndrm-pdev:\t{slot}\npasid:\t32771\n{vram}drm-memory-gtt:\t2048 KiB\n"
        )
    }

    /// The card is the adapter's by its PCI address, not the first; its
    /// outputs and render nodes are no cards.
    #[test]
    fn the_card_is_the_adapters() {
        let fake = Fake::new("vram-find");
        fake.card("card0", "0000:79:00.0", (0x1002, 0x13c0));
        fake.card("card1", "0000:03:00.0", NAVI);
        fake.card("card1-DP-1", "0000:04:00.0", NAVI);
        fake.card("renderD128", "0000:05:00.0", NAVI);
        let slot = |bus: &str, id| fake.find(bus, id).map(|c| c.slot);
        assert_eq!(slot("0000:03:00.0", NAVI).as_deref(), Some("0000:03:00.0"));
        assert_eq!(slot("0000:79:00.0", NAVI).as_deref(), Some("0000:79:00.0"));
        // An address no card has is no card's, whatever the ids say.
        assert_eq!(slot("0000:0a:00.0", NAVI), None);
        // No address given: the one card of those ids.
        assert_eq!(slot("", NAVI).as_deref(), Some("0000:03:00.0"));
        assert_eq!(slot("", (0x10de, 0x2c05)), None);
        // Two alike, and no telling which.
        fake.card("card2", "0000:06:00.0", NAVI);
        assert_eq!(slot("", NAVI), None);
        assert_eq!(slot("0000:06:00.0", NAVI).as_deref(), Some("0000:06:00.0"));
        assert_eq!(Card::find_in(&fake.at("missing"), "", NAVI), None);
    }

    /// The whole and the use are the kernel's, and this process's part
    /// is its clients' of this card, one counted once for its two files.
    #[test]
    fn a_reading_is_the_cards_and_ours() {
        let fake = Fake::new("vram-read");
        let slot = "0000:03:00.0";
        fake.card("card1", slot, NAVI);
        fake.node(slot, "renderD128");
        fake.card("card0", "0000:79:00.0", (0x1002, 0x13c0));
        fake.node("0000:79:00.0", "renderD129");
        fake.memory(slot, 12 * GIB, 5 * GIB);
        fake.file(slot, "mem_info_gtt_used", "1073741824\n");
        fake.file(slot, "mem_info_vis_vram_total", "268435456\n");
        fake.file(slot, "mem_info_vis_vram_used", "134217728\n");
        let gib = "drm-memory-vram:\t1048576 KiB\n";
        fake.open(3, "/dev/dri/renderD128", &info(slot, 7, gib));
        fake.open(4, "/dev/dri/renderD128", &info(slot, 7, gib));
        fake.open(
            5,
            "/dev/dri/card1",
            &info(slot, 9, "drm-memory-vram:\t1024 MiB\n"),
        );
        fake.open(6, "/dev/dri/renderD129", &info("0000:79:00.0", 11, gib));
        fake.open(7, "/tmp/a file", &info(slot, 13, gib));
        let reading = fake.read(slot).expect("read");
        assert_eq!(
            reading,
            Reading {
                total: 12 * GIB,
                used: 5 * GIB,
                own: Some(2 * GIB),
                system: Some(GIB),
                visible: Some((GIB / 4, GIB / 8)),
            }
        );
        assert_eq!(
            reading.said(),
            "5.00 GiB of 12.00 GiB in use by the kernel's count, 2.00 GiB of it greycard's; 1.00 GiB of system memory in the card's use (GTT); visible to the processor: 0.12 GiB of 0.25 GiB in use"
        );
    }

    /// Missing and malformed files leave the figures not known.
    #[test]
    fn what_cannot_be_read_is_not_known() {
        let fake = Fake::new("vram-unknown");
        let slot = "0000:03:00.0";
        fake.card("card1", slot, NAVI);
        assert_eq!(fake.read(slot), None, "no files");
        for (total, used) in [
            ("", "1"),
            ("12 GiB", "1"),
            ("0", "0"),
            ("-1", "1"),
            ("100", "101"),
            ("99999999999999999999999", "1"),
        ] {
            fake.file(slot, "mem_info_vram_total", total);
            fake.file(slot, "mem_info_vram_used", used);
            assert_eq!(fake.read(slot), None, "{total:?} and {used:?}");
        }
        // No file of the card open: none of it is ours.
        fake.node(slot, "renderD128");
        fake.memory(slot, 12 * GIB, 5 * GIB);
        let reading = fake.read(slot).expect("the card's own");
        assert_eq!((reading.own, reading.system), (Some(0), None));
        assert_eq!(reading.visible, None);
        assert!(
            reading
                .said()
                .ends_with("visible to the processor: not known")
        );
        // One client with a figure does not stand for one without.
        fake.open(
            3,
            "/dev/dri/renderD128",
            &info(slot, 7, "drm-memory-vram:\t1 KiB\n"),
        );
        assert_eq!(fake.read(slot).unwrap().own, Some(1024));
        fake.open(4, "/dev/dri/renderD128", &info(slot, 8, ""));
        assert_eq!(fake.read(slot).unwrap().own, None);
        // Nor where what is open cannot be listed.
        let card = fake.find(slot, NAVI).unwrap();
        assert_eq!(card.read_as(&fake.at("missing")).unwrap().own, None);
    }

    /// In a container the card's node can have another card's name, or a
    /// name the card's folder has not: our use is found by the address
    /// in the file, and one with none is not taken for no use.
    #[test]
    fn a_node_under_another_name_is_still_ours() {
        let fake = Fake::new("vram-container");
        let slot = "0000:03:00.0";
        fake.card("card1", slot, NAVI);
        fake.node(slot, "renderD129");
        fake.memory(slot, 12 * GIB, 5 * GIB);
        let gib = "drm-memory-vram:\t1048576 KiB\n";
        fake.open(3, "/dev/dri/renderD128", &info(slot, 7, gib));
        assert_eq!(fake.read(slot).unwrap().own, Some(GIB));
        fake.open(4, "/dev/dri/renderD130", "pos:\t0\nflags:\t02100002\n");
        assert_eq!(fake.read(slot).unwrap().own, None);
    }

    #[test]
    fn a_clients_figure_is_read_as_the_kernel_writes_it() {
        let of = |vram: &str| client_of(&info("0000:03:00.0", 7, vram));
        assert_eq!(of("drm-memory-vram:\t10 KiB\n"), Some((7, 10240)));
        assert_eq!(of("drm-memory-vram:\t0\n"), Some((7, 0)));
        assert_eq!(
            of("drm-memory-vram:\t10 KiB\ndrm-resident-vram:\t9 KiB\n"),
            Some((7, 9216))
        );
        for odd in [
            "",
            "ten KiB",
            "10 GiB",
            "10 KiB more",
            "18446744073709551615 KiB",
        ] {
            assert_eq!(of(&format!("drm-memory-vram:\t{odd}\n")), None, "{odd:?}");
        }
        // An older kernel's, or another driver's, that names no client.
        assert_eq!(client_of("pos:\t0\nflags:\t02100002\n"), None);
        assert_eq!(client_of(""), None);
    }
}
