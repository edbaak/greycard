//! The learned pair kept while the denoiser is off, and what a walk
//! starts from it: always the picture a walk from nothing makes, to the
//! bit.

use greycard_edit::Learned;

use super::*;

/// A network whose answer is its own, a tenth over the plain demosaic,
/// and what it says it runs by; how many times it ran.
struct Tenth {
    ran: usize,
    by: DenoisedBy,
}

impl Tenth {
    fn new() -> Self {
        Self {
            ran: 0,
            by: by(1024, false),
        }
    }
}

fn by(tile: usize, fp16: bool) -> DenoisedBy {
    Some((
        greycard_ai::denoise::Tiling {
            tile,
            ..Default::default()
        },
        greycard_ai::denoise::Runs::new(fp16),
    ))
}

impl Models for Tenth {
    fn can_denoise(&mut self, _: &'static greycard_ai::Model) -> Result<(), NoLearned> {
        Ok(())
    }

    fn denoise(
        &mut self,
        _: &'static greycard_ai::Model,
        _: &RawFrame,
        prepared: &Prepared,
    ) -> Result<Vec<f32>, NoLearned> {
        self.ran += 1;
        let settings = DevelopSettings {
            demosaic: prepared.demosaic,
            ..DevelopSettings::default()
        };
        let (rgb, _, _) =
            demosaic_prepared(prepared, &settings).map_err(|e| NoLearned::Failed(e.to_string()))?;
        Ok(rgb.into_iter().map(|v| v * 1.1).collect())
    }

    fn denoises_by(&mut self, _: &'static greycard_ai::Model) -> DenoisedBy {
        self.by
    }

    fn fill(&mut self, _: &Patch, _: &Region, _: &WorkingImage) -> Option<crate::ai::FillValues> {
        None
    }

    fn could_fill_more(&mut self, _: &Retouch, _: &WorkingImage) -> bool {
        false
    }

    fn rasters(
        &mut self,
        _: Masks,
        _: &Arc<WorkingImage>,
        _: Option<Patched<'_>>,
        _: &Meta,
    ) -> Rasters {
        Rasters::new()
    }
}

/// An edit under the learned denoiser at part of its strength, with
/// stages after the base on.
fn denoised() -> Edit {
    let mut edit = edit();
    edit.noise.learned = Learned::Fast;
    edit.noise.learned_strength = 0.6;
    edit
}

fn off(edit: &Edit) -> Edit {
    let mut edit = edit.clone();
    edit.noise.enabled = false;
    edit
}

/// A walk of `edit`'s viewport list on `gpu`, and the base and the
/// developed picture as they are kept (the picture only with no device,
/// where the walk ends in memory).
fn go(
    edit: &Edit,
    (input, turn): (&Input, u8),
    kept: &mut Kept,
    models: &mut Tenth,
    gpu: &mut Option<greycard_gpu::Context>,
) -> Walked {
    let steps = stages::stages(edit, &Purpose::Viewport, &input.facts(turn), None);
    let plan = plan(&steps, &Purpose::Viewport, gpu.is_some());
    walk(&steps, &plan, input, kept, models, gpu, &NoHold).expect("walks")
}

/// `walked`, what `kept` keeps after it, and its measures are what a
/// walk of `edit` from nothing makes.
fn as_fresh(
    what: &str,
    edit: &Edit,
    at: (&Input, u8),
    (walked, kept): (&Walked, &Kept),
    gpu: &mut Option<greycard_gpu::Context>,
) {
    let mut fresh_kept = Kept::new();
    let fresh = go(edit, at, &mut fresh_kept, &mut Tenth::new(), gpu);
    let base = |k: &Kept| k.picture(Keep::Base).cloned().expect("a base");
    assert!(
        same_bits(&base(kept).data, &base(&fresh_kept).data),
        "{what}: the base"
    );
    if gpu.is_none() {
        assert!(
            same_bits(&picture(walked).data, &picture(&fresh).data),
            "{what}: the picture"
        );
    }
    assert_eq!(walked.meta.clip_level, fresh.meta.clip_level, "{what}");
    assert_eq!(walked.meta.radius, fresh.meta.radius, "{what}");
    assert_eq!(walked.meta.full, fresh.meta.full, "{what}");
    assert_eq!(walked.meta.gave_way, fresh.meta.gave_way, "{what}");
    assert_eq!(walked.ca, fresh.ca, "{what}");
    assert_eq!(walked.places, fresh.places, "{what}");
}

/// The denoiser switched off, on, off, and on (an undo and a redo walk
/// the same lists): both ways start from the pair, the network runs
/// once, and every picture is the one made from nothing. On Bayer and
/// X-Trans, at the ends of the strength and between, with lens stages
/// after the pair and without.
#[test]
fn a_denoise_switch_starts_from_the_pair_and_makes_the_fresh_picture() {
    for pattern in [CfaPattern::rggb(), CfaPattern::xtrans().shifted(2, 1)] {
        let input = Input::Raw(frame_on(pattern.clone(), 160, 120, [1.002, 0.998]));
        for (strength, defringe) in [(0.6, true), (0.6, false), (1.0, false), (0.0, false)] {
            let mut on = denoised();
            on.noise.learned_strength = strength;
            on.lens.defringe = defringe;
            let off = off(&on);
            let what = format!("{pattern} at {strength}, defringe {defringe}");
            let (mut kept, mut models) = (Kept::new(), Tenth::new());
            let first = go(&on, (&input, 0), &mut kept, &mut models, &mut None);
            assert_eq!(first.from, None);
            assert_eq!(kept.rested_pair_bytes(), 0, "in use");
            for round in 0..2 {
                let walked = go(&off, (&input, 0), &mut kept, &mut models, &mut None);
                assert_eq!(walked.from, Some(Keep::Pair), "{what}: off, {round}");
                as_fresh(&what, &off, (&input, 0), (&walked, &kept), &mut None);
                assert!(kept.rested_pair_bytes() > 0, "{what}: the pair rests");
                let walked = go(&on, (&input, 0), &mut kept, &mut models, &mut None);
                assert_eq!(walked.from, Some(Keep::Pair), "{what}: on, {round}");
                as_fresh(&what, &on, (&input, 0), (&walked, &kept), &mut None);
                assert_eq!(kept.rested_pair_bytes(), 0, "{what}: in use again");
            }
            assert_eq!(models.ran, 1, "{what}");
        }
    }
}

/// The same with a device lent: the plain half is the device's demosaic,
/// and so is the denoiser-off picture's.
#[test]
fn a_denoise_switch_on_a_device_makes_the_fresh_base() {
    let Some(mut gpu) = device() else {
        return;
    };
    for pattern in [CfaPattern::rggb(), CfaPattern::xtrans().shifted(2, 1)] {
        let input = Input::Raw(frame_on(pattern.clone(), 300, 220, [1.002, 0.998]));
        let on = denoised();
        let off = off(&on);
        let (mut kept, mut models) = (Kept::new(), Tenth::new());
        go(&on, (&input, 0), &mut kept, &mut models, &mut gpu);
        for _ in 0..2 {
            for (edit, what) in [(&off, "off"), (&on, "on")] {
                let walked = go(edit, (&input, 0), &mut kept, &mut models, &mut gpu);
                assert_eq!(walked.from, Some(Keep::Pair), "{pattern}, {what}");
                as_fresh(what, edit, (&input, 0), (&walked, &kept), &mut gpu);
            }
        }
        assert_eq!(models.ran, 1, "{pattern}");
        // With the device gone its pictures serve neither way.
        let walked = go(&off, (&input, 0), &mut kept, &mut models, &mut None);
        assert_ne!(walked.from, Some(Keep::Pair));
        as_fresh(
            "off, no device",
            &off,
            (&input, 0),
            (&walked, &kept),
            &mut None,
        );
        let walked = go(&on, (&input, 0), &mut kept, &mut models, &mut None);
        assert_eq!(walked.from, None);
        as_fresh(
            "on, no device",
            &on,
            (&input, 0),
            (&walked, &kept),
            &mut None,
        );
        assert_eq!(models.ran, 2);
    }
}

/// Changes made while the denoiser is off to what follows the pair leave
/// it: the switch back on starts from it, with the change in.
#[test]
fn a_change_past_the_pair_keeps_it_while_the_denoiser_is_off() {
    let input = Input::Raw(frame());
    let on = denoised();
    type Change = (&'static str, fn(&mut Edit));
    let changes: [Change; 4] = [
        ("the sharpen", |e| e.sharpen.enabled = false),
        ("the defringe", |e| e.lens.defringe = false),
        ("the clarity", |e| e.detail.clarity = 0.1),
        ("the strength", |e| e.noise.learned_strength = 0.2),
    ];
    for (what, change) in changes {
        let (mut kept, mut models) = (Kept::new(), Tenth::new());
        go(&on, (&input, 0), &mut kept, &mut models, &mut None);
        go(&off(&on), (&input, 0), &mut kept, &mut models, &mut None);
        let mut changed = on.clone();
        change(&mut changed);
        let edit = off(&changed);
        let walked = go(&edit, (&input, 0), &mut kept, &mut models, &mut None);
        as_fresh(what, &edit, (&input, 0), (&walked, &kept), &mut None);
        let walked = go(&changed, (&input, 0), &mut kept, &mut models, &mut None);
        assert_eq!(walked.from, Some(Keep::Pair), "{what}");
        as_fresh(what, &changed, (&input, 0), (&walked, &kept), &mut None);
        assert_eq!(models.ran, 1, "{what}");
    }
}

/// Anything before the pair changed, the pair is not used again, and is
/// let go at the first walk that sees the change: the raw's settings,
/// the white, the turn, the profiled denoise in the learned one's place,
/// the tier, what the network runs by, and the frame.
#[test]
fn a_pair_never_serves_past_a_change_before_it() {
    let input = Input::Raw(frame());
    let on = denoised();
    type Change = (&'static str, fn(&mut Edit));
    let changes: [Change; 4] = [
        ("the hot pixels", |e| {
            e.hot_pixels = greycard_edit::HotPixels::Off;
        }),
        ("the demosaic", |e| {
            e.demosaic = greycard_edit::Demosaic::Amaze
        }),
        ("the aberration", |e| {
            e.lens.ca_mode = Some(greycard_edit::LensMode::Manual);
        }),
        ("the white", |e| {
            e.white_balance = greycard_edit::WhiteBalance::Custom {
                temperature: 4000.0,
                tint: 0.0,
            };
        }),
    ];
    for (what, change) in changes {
        // Changed while off, then switched on.
        let (mut kept, mut models) = (Kept::new(), Tenth::new());
        go(&on, (&input, 0), &mut kept, &mut models, &mut None);
        go(&off(&on), (&input, 0), &mut kept, &mut models, &mut None);
        let mut changed = on.clone();
        change(&mut changed);
        let edit = off(&changed);
        let walked = go(&edit, (&input, 0), &mut kept, &mut models, &mut None);
        assert_eq!(walked.from, None, "{what}: off");
        assert!(!kept.holds(Keep::Pair), "{what}: let go");
        as_fresh(what, &edit, (&input, 0), (&walked, &kept), &mut None);
        let walked = go(&changed, (&input, 0), &mut kept, &mut models, &mut None);
        assert_eq!(walked.from, None, "{what}: on");
        as_fresh(what, &changed, (&input, 0), (&walked, &kept), &mut None);
        assert_eq!(models.ran, 2, "{what}");

        // Changed and switched on in one step, as a paste is.
        let (mut kept, mut models) = (Kept::new(), Tenth::new());
        go(&on, (&input, 0), &mut kept, &mut models, &mut None);
        go(&off(&on), (&input, 0), &mut kept, &mut models, &mut None);
        let walked = go(&changed, (&input, 0), &mut kept, &mut models, &mut None);
        assert_eq!(walked.from, None, "{what}: at once");
        as_fresh(what, &changed, (&input, 0), (&walked, &kept), &mut None);
    }

    let rested = |models: &mut Tenth| {
        let mut kept = Kept::new();
        go(&on, (&input, 0), &mut kept, models, &mut None);
        go(&off(&on), (&input, 0), &mut kept, models, &mut None);
        assert!(kept.rested_pair_bytes() > 0);
        kept
    };

    // Another tier.
    let mut models = Tenth::new();
    let mut kept = rested(&mut models);
    let mut best = on.clone();
    best.noise.learned = Learned::Best;
    let walked = go(&best, (&input, 0), &mut kept, &mut models, &mut None);
    assert_eq!((walked.from, models.ran), (None, 2), "another tier");

    // The profiled denoise in place of the learned one.
    let mut models = Tenth::new();
    let mut kept = rested(&mut models);
    let mut profiled = on.clone();
    profiled.noise.learned = Learned::Off;
    let walked = go(&profiled, (&input, 0), &mut kept, &mut models, &mut None);
    assert_eq!(walked.from, None);
    assert!(!kept.holds(Keep::Pair));
    as_fresh(
        "profiled",
        &profiled,
        (&input, 0),
        (&walked, &kept),
        &mut None,
    );

    // Another tiling, and another precision.
    for now in [by(512, false), by(1024, true), None] {
        let mut models = Tenth::new();
        let mut kept = rested(&mut models);
        models.by = now;
        let walked = go(&on, (&input, 0), &mut kept, &mut models, &mut None);
        assert_eq!((walked.from, models.ran), (None, 2), "{now:?}");
        // The pair made again is by what it runs by now.
        go(&off(&on), (&input, 0), &mut kept, &mut models, &mut None);
        let walked = go(&on, (&input, 0), &mut kept, &mut models, &mut None);
        assert_eq!((walked.from, models.ran), (Some(Keep::Pair), 2), "{now:?}");
    }

    // Another frame of the same steps.
    let mut models = Tenth::new();
    let mut kept = rested(&mut models);
    let other = Input::Raw(frame());
    let walked = go(&on, (&other, 0), &mut kept, &mut models, &mut None);
    assert_eq!((walked.from, models.ran), (None, 2), "another frame");
    let mut kept = rested(&mut models);
    let walked = go(&off(&on), (&other, 0), &mut kept, &mut models, &mut None);
    assert_eq!(walked.from, None);
    assert!(!kept.holds(Keep::Pair), "another frame");

    // The frame turned while the denoiser is off.
    let mut models = Tenth::new();
    let mut kept = rested(&mut models);
    let walked = go(&off(&on), (&input, 1), &mut kept, &mut models, &mut None);
    as_fresh(
        "turned, off",
        &off(&on),
        (&input, 1),
        (&walked, &kept),
        &mut None,
    );
    let walked = go(&on, (&input, 1), &mut kept, &mut models, &mut None);
    as_fresh("turned, on", &on, (&input, 1), (&walked, &kept), &mut None);
}

/// A highlight fill in the edit, made on the network's picture, keeps no
/// pair through the switch.
#[test]
fn a_highlight_fill_rests_no_pair() {
    let input = Input::Raw(frame());
    let mut on = denoised();
    on.highlight_fill = Some("hl-1".into());
    let (mut kept, mut models) = (Kept::new(), Tenth::new());
    go(&on, (&input, 0), &mut kept, &mut models, &mut None);
    let walked = go(&off(&on), (&input, 0), &mut kept, &mut models, &mut None);
    assert_eq!(walked.from, None);
    assert!(!kept.holds(Keep::Pair));
}

/// X-Trans's CA correction reads the noise the prepare measured, which
/// the learned denoiser always has it measure: where the edit with it
/// off would not, the plain half is not that edit's picture, and the
/// walk goes from the decode.
#[test]
fn the_plain_half_serves_only_where_the_noise_is_measured_alike() {
    let pattern = CfaPattern::xtrans().shifted(2, 1);
    let input = Input::Raw(frame_on(pattern, 160, 120, [1.002, 0.998]));
    let mut on = denoised();
    on.hot_pixels = greycard_edit::HotPixels::Off;
    on.demosaic = greycard_edit::Demosaic::Markesteijn3;
    let (mut kept, mut models) = (Kept::new(), Tenth::new());
    go(&on, (&input, 0), &mut kept, &mut models, &mut None);
    let walked = go(&off(&on), (&input, 0), &mut kept, &mut models, &mut None);
    assert_eq!(walked.from, None);
    as_fresh("off", &off(&on), (&input, 0), (&walked, &kept), &mut None);
    let walked = go(&on, (&input, 0), &mut kept, &mut models, &mut None);
    assert_eq!((walked.from, models.ran), (None, 2));
    as_fresh("on", &on, (&input, 0), (&walked, &kept), &mut None);
}

/// A hold that says, before every op, whether a pair's pictures were
/// still held.
struct Watching {
    pair: [std::sync::Weak<WorkingImage>; 2],
    held: std::cell::RefCell<Vec<bool>>,
}

impl Hold for Watching {
    fn give_way(&self, _: &Stage) -> bool {
        let held = self.pair.iter().any(|p| p.strong_count() > 0);
        self.held.borrow_mut().push(held);
        false
    }
}

/// Where the plain half does not serve, the pair is freed before the
/// walk from the decode begins, never held beside it: the noise not
/// measured alike, and a demosaic planned elsewhere than it ran, as
/// where the device has no room for it. Where it serves, the pair is
/// held throughout.
#[test]
fn a_pair_whose_plain_half_does_not_serve_goes_before_the_walk() {
    let mut unmeasured = denoised();
    unmeasured.hot_pixels = greycard_edit::HotPixels::Off;
    unmeasured.demosaic = greycard_edit::Demosaic::Markesteijn3;
    let xtrans = CfaPattern::xtrans().shifted(2, 1);
    let bayer = CfaPattern::rggb();
    for (what, pattern, on, moved, rests) in [
        ("it serves", &bayer, denoised(), false, true),
        ("the noise", &xtrans, unmeasured, false, false),
        ("the place", &bayer, denoised(), true, false),
    ] {
        let input = Input::Raw(frame_on(pattern.clone(), 160, 120, [1.002, 0.998]));
        let (mut kept, mut models) = (Kept::new(), Tenth::new());
        go(&on, (&input, 0), &mut kept, &mut models, &mut None);
        let p = kept.points.iter_mut().find(|p| p.keep == Keep::Pair);
        let p = p.expect("a pair");
        if moved {
            // As a pair made with a device lent, now gone.
            p.places.fill(Place::Gpu);
        }
        let KeptBuf::Pair { model, plain } = &p.buf else {
            panic!("a pair's pictures");
        };
        let hold = Watching {
            pair: [Arc::downgrade(model), Arc::downgrade(plain)],
            held: Default::default(),
        };
        let off = off(&on);
        let steps = stages::stages(&off, &Purpose::Viewport, &input.facts(0), None);
        let plan = plan(&steps, &Purpose::Viewport, false);
        let walked = walk(
            &steps,
            &plan,
            &input,
            &mut kept,
            &mut models,
            &mut None,
            &hold,
        )
        .expect("walks");
        assert_eq!(walked.from, rests.then_some(Keep::Pair), "{what}");
        let held = hold.held.into_inner();
        assert!(!held.is_empty(), "{what}");
        assert!(held.iter().all(|h| *h == rests), "{what}: {held:?}");
        assert_eq!(kept.holds(Keep::Pair), rests, "{what}");
        as_fresh(what, &off, (&input, 0), (&walked, &kept), &mut None);
    }
}

/// What the pair adds while it rests, and that it goes when asked: one
/// picture where the denoiser-off base is its plain half, two where a
/// stage after makes the base its own; none on the shelf.
#[test]
fn a_resting_pair_is_counted_and_let_go() {
    let input = Input::Raw(frame());
    let one = (160 * 120 * 3 * 4) as u64;
    for (defringe, pictures) in [(false, 1), (true, 2)] {
        let mut on = denoised();
        on.lens.defringe = defringe;
        let (mut kept, mut models) = (Kept::new(), Tenth::new());
        go(&on, (&input, 0), &mut kept, &mut models, &mut None);
        assert!(kept.drop_rested_pair().is_none(), "in use");
        go(&off(&on), (&input, 0), &mut kept, &mut models, &mut None);
        assert_eq!(kept.rested_pair_bytes(), pictures * one, "{defringe}");

        let mut shelved = kept.clone();
        shelved.shelve();
        assert!(shelved.holds(Keep::Base) && !shelved.holds(Keep::Pair));

        let before = kept.bytes();
        drop(kept.drop_rested_pair().expect("a pair rests"));
        assert_eq!(before - kept.bytes(), pictures * one);
        assert_eq!(kept.rested_pair_bytes(), 0);
        assert!(kept.holds(Keep::Base), "the base stays");
        let walked = go(&on, (&input, 0), &mut kept, &mut models, &mut None);
        assert_eq!((walked.from, models.ran), (None, 2), "made again");
        as_fresh("let go", &on, (&input, 0), (&walked, &kept), &mut None);
    }
}
