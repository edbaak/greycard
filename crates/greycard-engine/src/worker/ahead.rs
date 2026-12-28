//! The learned denoiser for a frame nobody has opened yet.
//!
//! A prefetch makes a neighbor's base ([`super::prefetch`]). Where the
//! neighbor's edit asks for the learned denoiser, that base starts from
//! the network's answer: read from the disk cache when it is there, for
//! any neighbor. When it is not, the network runs for the next frame of
//! the walk alone ([`is_next`]), after every other neighbor, and only
//! while the editor is at rest ([`at_rest`]); every other neighbor has its decode kept and
//! nothing else.
//!
//! The run is the worker's own job in its idle slot, on its thread, with
//! its models: so there is never a second, and nothing the worker is
//! asked for runs beside it. It asks before the model's load and before
//! each tile whether anything has been asked for, by the prefetch's own
//! rule, and stops there. The open of the very frame stops it too, but
//! near its end ([`Nearness`]). The answer goes in the disk cache whole, once
//! the last tile is done, or not at all.

use std::cell::Cell;
use std::time::{Duration, Instant};

use greycard_core::develop::Prepared;
use greycard_core::raw::RawFrame;

use super::base::WorkerModels;
use super::prefetch::{Heading, Neighbor};
use crate::walk::{NoLearned, StepTimes};

/// The learned denoiser as a prefetch asks for it.
pub(super) trait Denoises {
    /// Whether `model` is to be had at all, asked before anything is
    /// decoded or walked for it.
    fn there(&mut self, model: &'static greycard_ai::Model) -> Result<(), NoLearned>;

    /// Its answer for `prepared`: from the disk cache, or from a run
    /// where one is allowed now, which says in `near` how near its end it
    /// is. An error is no answer ahead of the open, which asks for
    /// itself.
    fn answer(
        &mut self,
        model: &'static greycard_ai::Model,
        frame: &RawFrame,
        prepared: &Prepared,
        stop: &dyn Fn() -> bool,
        near: &Nearness,
    ) -> Result<Vec<f32>, NoLearned>;

    /// The steps of the last answer, for the log.
    fn steps(&mut self) -> StepTimes {
        Vec::new()
    }

    /// What `model` would run by now ([`crate::walk::Models::denoises_by`]).
    fn by(&mut self, _model: &'static greycard_ai::Model) -> crate::walk::DenoisedBy {
        None
    }
}

/// No learned denoiser: a frame that asks for one is skipped.
#[cfg(test)]
pub(super) struct NotHere;

#[cfg(test)]
impl Denoises for NotHere {
    fn there(&mut self, model: &'static greycard_ai::Model) -> Result<(), NoLearned> {
        Err(NoLearned::Missing(model))
    }

    fn answer(
        &mut self,
        model: &'static greycard_ai::Model,
        _: &RawFrame,
        _: &Prepared,
        _: &dyn Fn() -> bool,
        _: &Nearness,
    ) -> Result<Vec<f32>, NoLearned> {
        Err(NoLearned::Missing(model))
    }
}

/// The worker's own, through its models and its disk cache.
pub(super) struct Own<'a> {
    pub models: WorkerModels<'a>,
    /// The network may run where the disk cache has no answer.
    pub run: bool,
    pub clock: &'a StageClock,
}

impl Denoises for Own<'_> {
    fn there(&mut self, model: &'static greycard_ai::Model) -> Result<(), NoLearned> {
        use crate::walk::Models;
        self.models.can_denoise(model)
    }

    fn answer(
        &mut self,
        model: &'static greycard_ai::Model,
        frame: &RawFrame,
        prepared: &Prepared,
        stop: &dyn Fn() -> bool,
        near: &Nearness,
    ) -> Result<Vec<f32>, NoLearned> {
        let kept = match self.models.on_disk(model, prepared) {
            Ok(rgb) => return Ok(rgb),
            Err(kept) => kept,
        };
        if !self.run {
            return Err(NoLearned::Failed("not run ahead now".into()));
        }
        let models = &mut self.models;
        let held = &greycard_ai::runtime::HELD;
        self.clock
            .apart(|| models.denoise_ahead(model, frame, prepared, kept, stop, near, held))
    }

    fn steps(&mut self) -> StepTimes {
        use crate::walk::Models;
        self.models.denoise_steps()
    }

    fn by(&mut self, model: &'static greycard_ai::Model) -> crate::walk::DenoisedBy {
        self.models.looked_by(model)
    }
}

/// How near its end a run of the network is, by its own tiles: whether
/// the open of the very frame it is making waits for it. A step onto
/// that frame has its info, its as-shot white, and its picture to show,
/// and an open that waited out a whole run would have none of them for
/// seconds.
#[derive(Default)]
pub(super) struct Nearness {
    running: Cell<bool>,
    began: Cell<Option<Instant>>,
    tiles: Cell<usize>,
    asked: Cell<usize>,
}

/// The most a step onto the frame being denoised waits for its last
/// tiles: a run with more to go is stopped, and the open runs its own.
const NEAR: Duration = Duration::from_millis(500);

impl Nearness {
    /// The run is begun, its load first: far from its end.
    pub(super) fn begun(&self) {
        self.running.set(true);
        self.began.set(None);
        self.tiles.set(0);
        self.asked.set(0);
    }

    /// The model is loaded and the first of `tiles` is next.
    pub(super) fn tiles(&self, tiles: usize) {
        self.began.set(Some(Instant::now()));
        self.tiles.set(tiles);
    }

    /// Asked before the next tile.
    pub(super) fn tile(&self) {
        self.asked.set(self.asked.get() + 1);
    }

    /// The answer is made. A run stopped is not told of: asked after it
    /// why it stopped, the prefetch reads the same of it.
    pub(super) fn made(&self) {
        self.running.set(false);
    }

    #[cfg(test)]
    pub(super) fn running(&self) -> bool {
        self.running.get()
    }

    /// Whether a run is in hand with more than [`NEAR`] to go, as its
    /// tiles so far went.
    pub(super) fn far(&self) -> bool {
        let done = self.asked.get().saturating_sub(1);
        let left = self.tiles.get().saturating_sub(done);
        self.running.get()
            && self
                .began
                .get()
                .filter(|_| done > 0)
                .is_none_or(|began| began.elapsed().mul_f64(left as f64 / done as f64) > NEAR)
    }
}

/// The longest a prefetch runs between two asks whether to give way,
/// the network's run apart: that is only ever begun after the whole
/// quiet, so it says nothing of the stages the short wait after a step
/// may meet ([`super::prefetch::LongestStage`]).
pub(super) struct StageClock {
    asked: Cell<Instant>,
    longest: Cell<Duration>,
}

impl StageClock {
    pub(super) fn new() -> Self {
        Self {
            asked: Cell::new(Instant::now()),
            longest: Cell::new(Duration::ZERO),
        }
    }

    /// Asked now: what ran since the last ask counted.
    pub(super) fn tick(&self) {
        let since = self.asked.replace(Instant::now()).elapsed();
        self.longest.set(self.longest.get().max(since));
    }

    /// `run`, and the asks inside it, not counted.
    pub(super) fn apart<T>(&self, run: impl FnOnce() -> T) -> T {
        self.tick();
        let longest = self.longest.get();
        let out = run();
        self.asked.set(Instant::now());
        self.longest.set(longest);
        out
    }

    pub(super) fn longest(&self) -> Duration {
        self.longest.get()
    }
}

/// Whether `n` is the frame the next step reaches, the way the strip is
/// walked: the one neighbor the network may run for.
pub(super) fn is_next(n: &Neighbor, heading: Heading) -> bool {
    n.side == heading.ahead && n.steps <= 1
}

/// Whether the open frame and the worker's other models leave room for
/// a run of seconds nobody asked for. The prefetch begins only with the
/// open frame's develop landed, nothing queued, no save waiting, and the
/// window quiet ([`super::prefetch::due`]); this is what a run asks
/// beyond that.
///
/// `unfinished`: the open frame has masks, fills, or its whole sharpen to
/// come, so it is not yet the picture its edit asks for. `others`: the
/// models of a set being exported, a person looked for across frames, or
/// the masks of frames not open, held while any of those is under way.
pub(super) fn at_rest(unfinished: [bool; 3], others: [&Option<crate::ai::Ai>; 3]) -> bool {
    !unfinished.contains(&true) && others.iter().all(|o| o.is_none()) && !crate::ai::merge_running()
}
