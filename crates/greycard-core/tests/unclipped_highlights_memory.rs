//! What the highlight reconstruction holds on a frame with nothing
//! clipped: no copy of the frame, counted by the allocator. A binary of
//! its own, since the count is the whole process's.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use greycard_core::develop::{DevelopSettings, HighlightMode, prepare};
use greycard_core::raw::{
    Calibration, CfaPattern, LevelPattern, Levels, Orientation, RawFrame, Samples, SensorLayout,
};

/// The size of the test's frame as the develop holds it.
const WIDTH: usize = 1536;
const HEIGHT: usize = 1024;
const FRAME_BYTES: usize = WIDTH * HEIGHT * size_of::<f32>();

/// Counts the allocations a whole frame fits in.
struct Counting;

static FRAMES: AtomicUsize = AtomicUsize::new(0);

fn count(bytes: usize) {
    if bytes >= FRAME_BYTES {
        FRAMES.fetch_add(1, Ordering::SeqCst);
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: the caller's contract, passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract, passed on.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: the caller's contract, passed on.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size);
        // SAFETY: the caller's contract, passed on.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// A gradient a stop and more under its white after the gains.
fn unclipped(width: usize, height: usize) -> RawFrame {
    let samples = (0..width * height)
        .map(|i| 200 + (i % width * 200 / width) as u16)
        .collect();
    RawFrame {
        make: "Test".into(),
        model: "Cam".into(),
        other_names: Vec::new(),
        width,
        height,
        channels: 1,
        layout: SensorLayout::Cfa(CfaPattern::rggb()),
        samples: Samples::U16(samples),
        levels: Levels {
            black: LevelPattern::uniform(100.0, 1),
            white: LevelPattern::uniform(1100.0, 1),
            black_deltas: None,
            saturation: None,
        },
        as_shot_coefficients: Some([2.0, 1.0, 1.5]),
        calibrations: vec![Calibration {
            illuminant: 21,
            // XYZ to linear sRGB.
            color_matrix: vec![
                3.2406, -1.5372, -0.4986, -0.9689, 1.8758, 0.0415, 0.0557, -0.2040, 1.0570,
            ],
            forward_matrix: None,
        }],
        crop: None,
        orientation: Orientation::Normal,
        shot: Default::default(),
        dng: Default::default(),
    }
}

/// Reconstructing highlights a frame does not have makes no frame of
/// its own: the prepare allocates as many as with them only clipped.
#[test]
fn an_unclipped_frame_is_not_copied() {
    let frame = unclipped(WIDTH, HEIGHT);
    let prepared = |highlights| {
        let settings = DevelopSettings {
            highlights,
            ..Default::default()
        };
        let before = FRAMES.load(Ordering::SeqCst);
        let prepared = prepare(&frame, &settings, false).unwrap();
        (prepared, FRAMES.load(Ordering::SeqCst) - before)
    };
    let (plain, base) = prepared(HighlightMode::Clip);
    assert!(base > 0, "the samples themselves are counted");
    for mode in [HighlightMode::InpaintOpposed, HighlightMode::Segments] {
        let (prepared, frames) = prepared(mode);
        assert_eq!(prepared.highlights.unwrap().clipped, 0, "{mode:?}");
        assert_eq!(prepared.segments.is_some(), mode == HighlightMode::Segments);
        assert!(prepared.samples == plain.samples, "{mode:?}");
        assert_eq!(frames, base, "{mode:?}: frames allocated");
    }
}
