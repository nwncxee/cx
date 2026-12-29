//! Compute pipelines built ahead of their use: the first ask hands the code to a worker (`jobs`) and is told
//! [`Refusal::NotYet`], as is every later one until the pipeline is there. It waits by the warm key of its code, where a
//! create finds it as it finds a warm batch's (`pipeline::create_compute_spirv`).
//!
//! One the driver refused is tried again as a graphics pipeline is, and its caller told the same meanwhile
//! ([`refused`](super::refused)). What stands is told once: no shader is kept here whose end would say that the code may be
//! asked for anew, so the next ask is one.

use core::fmt;

use ash::vk;

use crate::Refusal;
use crate::backend::{Backend, FxMap, Shared, fx_map};
use crate::error::Outcome;
use crate::pipeline::jobs::ComputeJob;
use crate::pipeline::pipeline as pipe;
use crate::pipeline::refused::{Ask, Refused};
use crate::pipeline::{library, shaders};
use crate::resources::retire::{self, Dead};
use crate::types::PipelineId;

/// What was asked for ahead and is not there yet, by warm key. Game thread.
pub(crate) struct ComputeAhead {
    /// With a worker, or queued for one, and still wanted.
    asked: FxMap<u64, ()>,
    refused: Refused<u64>,
}

impl ComputeAhead {
    pub(crate) const fn new() -> Self {
        Self { asked: fx_map(), refused: Refused::new() }
    }

    /// `key`, which is not there, is asked for in frame `now`: `Ok`, for the caller to queue its build, to one ask until that
    /// is back.
    fn ask(&mut self, key: u64, now: i64) -> Outcome<()> {
        if self.asked.contains_key(&key) {
            return Err(Refusal::NotYet);
        }
        match self.refused.ask(&key, now) {
            Ask::Build => {
                self.asked.insert(key, ());
                Ok(())
            }
            Ask::Wait => Err(Refusal::Later),
            Ask::Stands(kind) => {
                self.refused.forget(&key);
                Err(kind)
            }
        }
    }

    /// Whoever waited for `key` does no longer, for its build is back or was made at once. False when nobody did: a worker's
    /// build of it is then to be dropped.
    pub(crate) fn unask(&mut self, key: u64) -> bool {
        self.asked.remove(&key).is_some()
    }

    /// Nothing asked for so far is wanted (the specialization changed, or the device closes).
    pub(crate) fn clear(&mut self) {
        *self = Self::new();
    }
}

/// The compute pipeline of `spirv` when a worker has built it; else [`Refusal::NotYet`], its build queued, or
/// [`Refusal::Later`] between two tries of one refused.
pub(crate) fn create(sh: &Shared, b: &mut Backend, spirv: &[u8], label: &str) -> Outcome<PipelineId> {
    library::swap_optimised(sh, b)?;
    let key = pipe::warm_key(spirv, pipe::spec(b));
    if b.pipe.library.warm_compute.contains_key(&key) {
        return pipe::create_compute_spirv(sh, b, spirv, label);
    }
    match b.pipe.ahead.ask(key, b.dev.sync.timeline.frames) {
        Ok(()) => {}
        Err(e) if e.ask_again() => return Err(e),
        Err(kind) => return Err(b.faults.count_only(kind)),
    }
    let what = pipe::what_of(label);
    let Some(words) = shaders::words_of(spirv) else {
        b.pipe.ahead.unask(key);
        let why = format_args!("{what}: {} bytes are not a SPIR-V module", spirv.len());
        return Err(b.faults.note(Refusal::BadArg, why));
    };
    library::queue_compute(sh, b, key, words, what);
    Err(Refusal::NotYet)
}

/// A worker's build of `job` taken in: filed for the create that asks for it, or its refusal kept.
pub(crate) fn take(sh: &Shared, b: &mut Backend, job: &ComputeJob, built: vk::Pipeline, why: fmt::Arguments<'_>, kind: Refusal) {
    let wanted = b.pipe.ahead.unask(job.key);
    if built == vk::Pipeline::null() {
        if wanted {
            let noted = b.pipe.ahead.refused.refuse(job.key, kind, b.dev.sync.timeline.frames);
            pipe::say_refused(b, noted, kind, why);
        }
        return;
    }
    library::note_worker_build(b);
    let spare = if wanted { b.pipe.library.warm_compute.insert(job.key, built) } else { Some(built) };
    if let Some(p) = spare {
        // never handed out: no command buffer holds it
        retire::free(sh, Dead::Pipeline(p));
    }
    if let Some(n) = b.pipe.ahead.refused.made(&job.key) {
        pipe::say_made(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::refused::FIRST_WAIT;

    const BUILD: Outcome<()> = Ok(());
    const BUSY: Outcome<()> = Err(Refusal::NotYet);

    #[test]
    fn one_ask_queues_the_build_and_the_rest_wait_for_it() {
        let mut a = ComputeAhead::new();
        assert_eq!([a.ask(1, 0), a.ask(1, 0), a.ask(2, 0), a.ask(1, 9)], [BUILD, BUSY, BUILD, BUSY]);
        assert!(a.unask(1), "back, and wanted");
        assert_eq!(a.ask(1, 10), BUILD, "taken since: a second pipeline of the same code is another build");
        assert_eq!(a.ask(2, 10), BUSY);
    }

    /// A create that could not wait has made it, or the view changed: the worker's own comes later and is nobody's.
    #[test]
    fn a_build_nobody_waits_for_is_not_wanted_when_it_comes() {
        let mut a = ComputeAhead::new();
        assert_eq!(a.ask(1, 0), BUILD);
        assert!(a.unask(1), "made at once meanwhile");
        assert!(!a.unask(1), "the worker's is back");
        assert_eq!(a.ask(2, 0), BUILD);
        a.clear();
        assert!(!a.unask(2));
        assert_eq!(a.ask(2, 0), BUILD);
        assert_eq!(a.ask(2, 0), BUSY);
        assert!(a.unask(2), "the first of the two serves");
        assert!(!a.unask(2));
    }

    #[test]
    fn a_refusal_that_may_pass_waits_and_one_that_stands_is_told_once() {
        let mut a = ComputeAhead::new();
        assert_eq!(a.ask(1, 0), BUILD);
        a.unask(1);
        assert!(a.refused.refuse(1, Refusal::NoRoom, 0).waits);
        let asks = [a.ask(1, 1), a.ask(1, FIRST_WAIT), a.ask(1, FIRST_WAIT)];
        assert_eq!(asks, [Err(Refusal::Later), BUILD, BUSY], "nothing is built until it is tried again");
        a.unask(1);
        assert_eq!(a.refused.made(&1), Some(1));

        assert_eq!(a.ask(3, 0), BUILD);
        a.unask(3);
        assert!(!a.refused.refuse(3, Refusal::BadArg, 0).waits);
        assert_eq!([a.ask(3, 1), a.ask(3, 2)], [Err(Refusal::BadArg), BUILD]);
    }
}
