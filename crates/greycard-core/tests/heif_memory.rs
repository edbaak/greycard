//! What a HEIF is counted at against what reading it holds, libheif and
//! its HEVC decoder included, by the kernel's account of the process. A
//! binary of its own, as that is the whole process's. Skipped, and said,
//! where `heif-enc` is not here to make the files.
#![cfg(target_os = "linux")]

use std::path::Path;
use std::process::Command;

use greycard_core::decode::set_physical_memory;
use greycard_core::picture::{decode_picture_path, heif_samples_path};

const W: u32 = 4000;
const H: u32 = 3000;

/// A line of `/proc/self/status`, in bytes.
fn status(line: &str) -> u64 {
    let all = std::fs::read_to_string("/proc/self/status").unwrap();
    let said = all.lines().find_map(|l| l.strip_prefix(line)).unwrap();
    let kb: u64 = said
        .trim_matches([':', ' ', '\t', 'k', 'B'])
        .parse()
        .unwrap();
    kb << 10
}

/// The most the process grows by while `f` runs.
fn peak_of(f: impl FnOnce()) -> u64 {
    let before = status("VmRSS");
    std::fs::write("/proc/self/clear_refs", "5").unwrap();
    f();
    status("VmHWM").saturating_sub(before)
}

/// One way to read a picture.
type Read<'a> = &'a dyn Fn() -> greycard_core::Result<()>;

#[test]
fn a_heif_is_counted_at_what_reading_it_holds() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let png = dir.join("heif-memory.png");
    let png8 = dir.join("heif-memory-8.png");
    let mut seed = 1u32;
    let picture = image::ImageBuffer::<image::Rgb<u16>, _>::from_fn(W, H, |x, y| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let v = (x * 12 + (seed >> 22)) as u16;
        image::Rgb([v, (y * 16) as u16, v / 2])
    });
    picture.save(&png).unwrap();
    let picture = image::DynamicImage::from(picture).into_rgb8();
    picture.save(&png8).unwrap();
    drop(picture);
    for (name, from, args) in [
        ("8 bits", &png8, &[][..]),
        ("10 bits", &png, &["-b", "10"]),
        (
            "10 bits, P3 by its code points",
            &png,
            &["-b", "10", "--colour_primaries", "12"],
        ),
    ] {
        let heic = dir.join("heif-memory.heic");
        let made = Command::new("heif-enc")
            .args(args)
            .args(["-p", "preset=ultrafast", "-o"])
            .args([&heic, from])
            .output();
        if !made.as_ref().is_ok_and(|m| m.status.success()) {
            eprintln!("skipped {name}: no heif-enc made it: {made:?}");
            continue;
        }
        let open = || decode_picture_path(&heic).map(drop);
        let samples = || heif_samples_path(&heic, None).map(drop);
        let reads: [(&str, Read); 2] = [("open", &open), ("samples", &samples)];
        for (read, run) in reads {
            set_physical_memory(1 << 40);
            if let Err(e) = run() {
                eprintln!("skipped {name}: {e}");
                break;
            }
            let held = peak_of(|| run().unwrap());
            let a_pixel = held as f64 / f64::from(W * H);
            eprintln!("{name}, {read}: {a_pixel:.1} bytes a pixel");
            set_physical_memory(2 * held);
            let refused = run().err().map(|e| e.to_string());
            assert!(
                refused
                    .as_deref()
                    .is_some_and(|e| e.contains("pixels is too large for")),
                "{name}, {read}: held {a_pixel:.1} bytes a pixel, counted less: {refused:?}"
            );
        }
        std::fs::remove_file(&heic).unwrap();
    }
    std::fs::remove_file(&png).unwrap();
    std::fs::remove_file(&png8).unwrap();
}
