//! A slider's drag, timed on the device: an ignored measurement of what
//! the window's frames, the slider's handle among them, wait for while
//! the drag's develops run on the queue they share.
//!
//! A thread stands in for the window: every 60th of a second it sends a
//! small copy of its own to the worker's queue and waits for that copy
//! alone, as a present waits behind whatever the queue holds ahead of
//! it. A drag sends its next move as the last one's develop lands, once
//! as the develops of a control let go (`Job::Develop`) and once as a
//! held slider's (`Job::DevelopHeld`), in turns, so both meet the same
//! load.
//!
//! `GREYCARD_DRAG_SIZE` (`WxH`, default 6000x4000), `GREYCARD_DRAG_MOVES`
//! (a drag's, default 12), `GREYCARD_DRAG_TURNS` (default 3), and
//! `GREYCARD_DRAG_LOAD` (copies of 32 MB in each of the window's frames,
//! for a window slow to draw; default none).

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_micros(16_667);

fn env_or<T: std::str::FromStr>(name: &str, or: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(or)
}

/// The median, the 95th percentile, and the worst of `of`.
fn stats(mut of: Vec<f64>) -> String {
    of.sort_by(f64::total_cmp);
    let at = |q: f64| of[((of.len() - 1) as f64 * q).round() as usize];
    format!("p50 {:.1} p95 {:.1} max {:.1}", at(0.5), at(0.95), at(1.0))
}

/// The slider dragged.
#[derive(Debug, Clone, Copy)]
enum Dragged {
    Sharpen,
    Clarity,
}

impl Dragged {
    /// The edit with it `at` along its drag.
    fn edit(self, at: f32) -> Edit {
        let mut edit = Edit::default();
        edit.sharpen.auto_radius = false;
        match self {
            Dragged::Sharpen => edit.sharpen.radius = 0.6 + 0.6 * at,
            Dragged::Clarity => edit.detail.clarity = 0.1 + 0.6 * at,
        }
        edit
    }
}

#[test]
#[ignore = "a measurement: run it on purpose, --nocapture for its lines"]
fn a_drag_of_a_detail_slider() {
    let (w, h) = std::env::var("GREYCARD_DRAG_SIZE")
        .ok()
        .and_then(|s| {
            let (a, b) = s.split_once('x')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .unwrap_or((6000usize, 4000usize));
    let (moves, turns): (u32, u32) = (
        env_or("GREYCARD_DRAG_MOVES", 12),
        env_or("GREYCARD_DRAG_TURNS", 3),
    );
    let load: u32 = env_or("GREYCARD_DRAG_LOAD", 0);
    let Ok(ctx) = greycard_gpu::Context::own() else {
        super::tests::skipped("the drag's measurement");
        return;
    };
    let dir = crate::testing::scratch_dir("drag");
    let path = dir.join("a.dng");
    crate::testing::linear_dng(&path, w, h, "Test", "Drag");
    let (tx, heard) = std::sync::mpsc::channel::<(u64, bool)>();
    let tx = Mutex::new(tx);
    let worker = Worker::new(move |o| {
        if let Outcome::Developed {
            generation,
            settles,
            ..
        } = o
        {
            let _ = tx.lock().unwrap().send((generation, settles));
        }
    });
    let own = greycard_gpu::Context::from_device(ctx.device(), ctx.queue()).expect("a context");
    worker.set_context(own);
    let long = Duration::from_secs(600);
    let landed = |generation: u64, at_rest: bool| {
        while let (g, settles) = heard.recv_timeout(long).expect("a develop lands")
            && (g != generation || (at_rest && settles))
        {}
    };
    worker.send(Job::Open {
        path: path.clone(),
        version: None,
        edit: Edit::default(),
        generation: 1,
        seed_blend: false,
        turn: 0,
        stance_known: false,
        learned: Vec::new(),
    });
    landed(1, true);
    let zoom = (2560.0 / w as f32).min(1600.0 / h as f32);
    worker.set_seen(Some(Seen {
        rect: [0.0, 0.0, 1.0, 1.0],
        zoom,
    }));

    let stop = Arc::new(AtomicBool::new(false));
    // Each frame, as it was done, and the time since the one before it.
    let frames: Arc<Mutex<Vec<(Instant, f64)>>> = Arc::default();
    let window = {
        let (device, queue) = (ctx.device().clone(), ctx.queue().clone());
        let (stop, frames) = (stop.clone(), frames.clone());
        std::thread::spawn(move || {
            use greycard_gpu::wgpu;
            let buffer = |size, usage| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("the window"),
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            let from = buffer(1 << 16, wgpu::BufferUsages::COPY_SRC);
            let to = buffer(1 << 16, wgpu::BufferUsages::COPY_DST);
            let heavy = (load > 0).then(|| {
                (
                    buffer(32 << 20, wgpu::BufferUsages::COPY_SRC),
                    buffer(32 << 20, wgpu::BufferUsages::COPY_DST),
                )
            });
            let mut last = Instant::now();
            let mut next = last + FRAME;
            while !stop.load(Ordering::Relaxed) {
                let mut encoder = device.create_command_encoder(&Default::default());
                for (from, to) in heavy.iter().cycle().take(load as usize) {
                    encoder.copy_buffer_to_buffer(from, 0, to, 0, 32 << 20);
                }
                encoder.copy_buffer_to_buffer(&from, 0, &to, 0, 1 << 16);
                let index = queue.submit(Some(encoder.finish()));
                let _ = device.poll(wgpu::PollType::Wait {
                    submission_index: Some(index),
                    timeout: None,
                });
                let done = Instant::now();
                (frames.lock().unwrap()).push((done, (done - last).as_secs_f64() * 1e3));
                last = done;
                // On the next beat, as a window's frames are; one late
                // starts the beat over.
                if next > done {
                    std::thread::sleep(next - done);
                    next += FRAME;
                } else {
                    next = done + FRAME;
                }
            }
        })
    };

    let reduced = crate::stages::held_factor(zoom);
    let mut generation = 1;
    let drags = [
        Some((Dragged::Sharpen, None)),
        Some((Dragged::Clarity, None)),
        // Reduced, as at fit; where the view shows too much for it,
        // left out.
        reduced.map(|k| (Dragged::Clarity, Some(k))),
    ];
    for (slider, held) in drags.into_iter().flatten() {
        // As a develop let go, and as a held slider's: the frames' gaps
        // and each develop's time.
        let mut told = [(Vec::new(), Vec::new()), (Vec::new(), Vec::new())];
        for _ in 0..turns {
            for (at, (gaps, times)) in told.iter_mut().enumerate() {
                let began = Instant::now();
                for n in 0..moves {
                    generation += 1;
                    let along = (n % 6) as f32 / 6.0;
                    let edit = slider.edit(along);
                    let sent = Instant::now();
                    worker.send(if at == 0 {
                        Job::Develop {
                            edit,
                            generation,
                            turn: 0,
                            of: None,
                        }
                    } else {
                        Job::DevelopHeld {
                            edit,
                            generation,
                            turn: 0,
                            of: None,
                            factor: held,
                        }
                    });
                    landed(generation, false);
                    times.push(sent.elapsed().as_secs_f64() * 1e3);
                }
                let ended = Instant::now();
                gaps.extend(
                    (frames.lock().unwrap().iter())
                        .filter(|(done, _)| *done > began && *done <= ended)
                        .map(|(_, gap)| *gap),
                );
                // Let go: the picture at rest before the next drag.
                generation += 1;
                worker.send(Job::Develop {
                    edit: slider.edit(1.0),
                    generation,
                    turn: 0,
                    of: None,
                });
                landed(generation, true);
            }
        }
        for ((gaps, times), sent) in told.into_iter().zip(["let go", "held"]) {
            println!(
                "{slider:?} {w}x{h} factor {held:?}, sent as {sent}: frame gap {} ms; a develop \
                 {} ms",
                stats(gaps),
                stats(times)
            );
        }
    }
    stop.store(true, Ordering::Relaxed);
    window.join().unwrap();
    worker.stop_all(Duration::from_secs(60));
    crate::testing::remove_dir_retry(&dir);
}
