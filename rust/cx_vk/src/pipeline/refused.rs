//! The pipelines the driver refused, and when each is asked for again.
//!
//! A refusal that may pass (no memory, a driver failure that names no cause) is built again by a worker, never by the
//! frame: after [`FIRST_WAIT`] frames, then twice as long after each further refusal, up to [`LONGEST_WAIT`]. Until
//! then the caller is told [`Refusal::Later`], and [`Refusal::NotYet`] while the worker builds, as at a first build. A
//! refusal for want of memory is tried for as long as it is asked for, since memory may come back at any time; one that
//! names no cause may be the shader's own, so after [`DRIVER_TRIES`] builds it stands. One that cannot pass stands at
//! once. What stands goes with the shaders it was made of, so a shader reload asks anew.
//!
//! Empty while nothing is refused: a create then costs one length test here.

use ash::vk;
use core::hash::Hash;

use crate::Refusal;
use crate::backend::{FxMap, fx_map};
use crate::pipeline::library::{PartKey, PipeKey};

/// Frames from the first refusal to the next build.
pub const FIRST_WAIT: i64 = 30;

/// The longest wait between two builds, in frames.
pub const LONGEST_WAIT: i64 = 1920;

/// Refused builds after which a refusal that names no cause stands.
pub const DRIVER_TRIES: u32 = 6;

/// What a refused pipeline create means: [`Refusal::NoRoom`] and [`Refusal::Driver`] may pass, the rest stand.
pub fn kind_of(r: vk::Result) -> Refusal {
    use vk::Result as R;
    match r {
        R::ERROR_OUT_OF_HOST_MEMORY
        | R::ERROR_OUT_OF_DEVICE_MEMORY
        | R::ERROR_OUT_OF_POOL_MEMORY
        | R::ERROR_FRAGMENTED_POOL
        | R::ERROR_FRAGMENTATION
        | R::ERROR_TOO_MANY_OBJECTS => Refusal::NoRoom,
        R::ERROR_DEVICE_LOST => Refusal::DeviceLost,
        R::ERROR_INVALID_SHADER_NV | R::ERROR_VALIDATION_FAILED_EXT => Refusal::BadArg,
        R::ERROR_FEATURE_NOT_PRESENT
        | R::ERROR_EXTENSION_NOT_PRESENT
        | R::ERROR_LAYER_NOT_PRESENT
        | R::ERROR_FORMAT_NOT_SUPPORTED
        | R::ERROR_INCOMPATIBLE_DRIVER => Refusal::Unsupported,
        // no cause named: ERROR_UNKNOWN, ERROR_INITIALIZATION_FAILED, a success without a pipeline
        _ => Refusal::Driver,
    }
}

/// One refused pipeline.
#[derive(Clone, Copy, Debug)]
struct Entry {
    kind: Refusal,
    /// Builds refused.
    tries: u32,
    /// The frame it may be built again from; `None` when the refusal stands.
    at: Option<i64>,
}

/// What to do for a pipeline that is asked for and not there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Have a worker build it.
    Build,
    /// Refused lately: later.
    Wait,
    Stands(Refusal),
}

/// What a refused build came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Noted {
    /// It is tried again.
    pub waits: bool,
    pub tries: u32,
}

/// The graphics pipelines refused, by the state they are made of.
pub type RefusedPipes = Refused<PipeKey>;

/// Refused pipelines by key, on the game thread.
pub struct Refused<K> {
    by_key: FxMap<K, Entry>,
    /// Entries that are tried again, and how many of this run's were made since one first waited.
    waiting: u32,
    made: u32,
    /// A build was queued that no caller outside knows to wake the worker for.
    queued: bool,
}

impl<K: Copy + Eq + Hash> Refused<K> {
    pub const fn new() -> Self {
        Self { by_key: fx_map(), waiting: 0, made: 0, queued: false }
    }

    /// Was `key` refused and not made since?
    pub fn holds(&self, key: &K) -> bool {
        !self.by_key.is_empty() && self.by_key.contains_key(key)
    }

    /// `key` is asked for in frame `now`.
    pub fn ask(&mut self, key: &K, now: i64) -> Ask {
        match self.by_key.get(key) {
            None => Ask::Build,
            Some(Entry { at: Some(at), .. }) if now < *at => Ask::Wait,
            Some(Entry { at: Some(_), .. }) => {
                self.queued = true;
                Ask::Build
            }
            Some(e) => Ask::Stands(e.kind),
        }
    }

    /// A build of `key` was refused with `kind` in frame `now`.
    pub fn refuse(&mut self, key: K, kind: Refusal, now: i64) -> Noted {
        let e = self.by_key.entry(key).or_insert(Entry { kind, tries: 0, at: None });
        let waited = e.at.is_some();
        e.kind = kind;
        e.tries = e.tries.saturating_add(1);
        let again = match kind {
            Refusal::NoRoom => true,
            Refusal::Driver => e.tries < DRIVER_TRIES,
            _ => false,
        };
        // past six doublings the longest wait holds
        let wait = (FIRST_WAIT << (e.tries - 1).min(6)).min(LONGEST_WAIT);
        e.at = again.then(|| now.saturating_add(wait));
        self.waiting = (self.waiting + u32::from(again)).saturating_sub(u32::from(waited));
        Noted { waits: again, tries: e.tries }
    }

    /// `key` was made. How many a run of refusals got back, when this was the last one waiting.
    pub fn made(&mut self, key: &K) -> Option<u32> {
        if self.by_key.is_empty() {
            return None;
        }
        let e = self.by_key.remove(key)?;
        if e.at.is_some() {
            self.waiting -= 1;
            self.made += 1;
        }
        if self.waiting == 0 { Some(core::mem::take(&mut self.made)).filter(|n| *n > 0) } else { None }
    }

    /// `key`'s refusal is dropped: asked for again, it is built again.
    pub fn forget(&mut self, key: &K) {
        if self.by_key.remove(key).is_some_and(|e| e.at.is_some()) {
            self.waiting -= 1;
        }
    }

    /// Everything may be asked for anew (the specialization changed, or the device closes).
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    /// Was a build queued since the last call? The present asks, to wake the worker.
    pub fn take_queued(&mut self) -> bool {
        core::mem::take(&mut self.queued)
    }
}

impl RefusedPipes {
    /// Shader `id` was destroyed: what was refused with it cannot be asked for again.
    pub fn drop_shader(&mut self, id: u32) {
        if self.by_key.is_empty() {
            return;
        }
        self.by_key.retain(|k, _| !names(k, id));
        self.waiting = self.by_key.values().filter(|e| e.at.is_some()).count() as u32;
        if self.waiting == 0 {
            self.made = 0;
        }
    }
}

impl<K: Copy + Eq + Hash> Default for Refused<K> {
    fn default() -> Self {
        Self::new()
    }
}

/// Is shader `id` one of `k`'s stages?
fn names(k: &PipeKey, id: u32) -> bool {
    let pr = matches!(k.pr, PartKey::Pr { vs, gs, ts, ms, .. } if [vs, gs, ts, ms].contains(&id));
    pr || matches!(k.fs, PartKey::Fs { fs, .. } if fs == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::library::pipe_key;
    use crate::types::{PipelineDescFfi, ShaderId};

    fn key(vs: u32, fs: u32) -> PipeKey {
        pipe_key(&PipelineDescFfi { vs: ShaderId(vs), fs: ShaderId(fs), ..PipelineDescFfi::default() }, false)
    }

    /// How long the tests ask. Miri takes minutes over the whole of it, and sees every try of a refusal without a cause in this.
    const FRAMES: i64 = if cfg!(miri) { 1000 } else { 9000 };

    /// The frames `kind` is built in when it is asked for every frame of `0..frames` and refused each time.
    fn builds(kind: Refusal, frames: i64) -> (alloc::vec::Vec<i64>, Ask) {
        let (mut r, k) = (RefusedPipes::new(), key(1, 2));
        let mut at = alloc::vec::Vec::new();
        for now in 0..frames {
            if r.ask(&k, now) == Ask::Build {
                at.push(now);
                r.refuse(k, kind, now);
            }
        }
        (at, r.ask(&k, frames))
    }

    #[test]
    fn only_a_result_that_may_pass_is_tried_again() {
        use vk::Result as R;
        for (r, kind, again) in [
            (R::ERROR_OUT_OF_HOST_MEMORY, Refusal::NoRoom, true),
            (R::ERROR_OUT_OF_DEVICE_MEMORY, Refusal::NoRoom, true),
            (R::ERROR_UNKNOWN, Refusal::Driver, true),
            (R::ERROR_INITIALIZATION_FAILED, Refusal::Driver, true),
            (R::SUCCESS, Refusal::Driver, true),
            (R::ERROR_INVALID_SHADER_NV, Refusal::BadArg, false),
            (R::ERROR_FEATURE_NOT_PRESENT, Refusal::Unsupported, false),
            (R::ERROR_FORMAT_NOT_SUPPORTED, Refusal::Unsupported, false),
            (R::ERROR_DEVICE_LOST, Refusal::DeviceLost, false),
        ] {
            assert_eq!(kind_of(r), kind, "{r:?}");
            let mut p = RefusedPipes::new();
            assert_eq!(p.refuse(key(1, 2), kind, 0), Noted { waits: again, tries: 1 }, "{r:?}");
            let then = if again { Ask::Build } else { Ask::Stands(kind) };
            assert_eq!(p.ask(&key(1, 2), 1_000_000), then, "{r:?}");
        }
    }

    #[test]
    fn a_build_waits_twice_as_long_after_each_refusal() {
        let (at, _) = builds(Refusal::NoRoom, FRAMES);
        let all = [0, 30, 90, 210, 450, 930, 1890, 3810, 5730, 7650];
        let due: alloc::vec::Vec<i64> = all.into_iter().filter(|&t| t < FRAMES).collect();
        assert_eq!(at, due, "30 frames doubling to 1920, and no end to it");
    }

    #[test]
    fn a_refusal_without_a_cause_stands_after_its_tries() {
        assert_eq!(builds(Refusal::Driver, FRAMES), (alloc::vec![0, 30, 90, 210, 450, 930], Ask::Stands(Refusal::Driver)));
        assert_eq!(builds(Refusal::BadArg, FRAMES), (alloc::vec![0], Ask::Stands(Refusal::BadArg)));
    }

    #[test]
    fn many_refusals_overflow_nothing() {
        let (mut r, k) = (RefusedPipes::new(), key(1, 2));
        for _ in 0..200 {
            assert!(r.refuse(k, Refusal::NoRoom, i64::MAX - 1).waits);
        }
        assert_eq!(r.ask(&k, i64::MAX - 1), Ask::Wait);
        assert_eq!(r.waiting, 1);
    }

    #[test]
    fn a_made_pipeline_is_forgotten_and_the_last_one_says_so() {
        let mut r = RefusedPipes::new();
        assert_eq!(r.made(&key(1, 2)), None, "nothing was refused");
        r.refuse(key(1, 2), Refusal::NoRoom, 0);
        r.refuse(key(3, 4), Refusal::NoRoom, 0);
        r.refuse(key(5, 6), Refusal::BadArg, 0);
        assert_eq!(r.made(&key(1, 2)), None, "one still waits");
        assert!(!r.holds(&key(1, 2)));
        assert_eq!(r.made(&key(3, 4)), Some(2), "both are back; the one that stands is not waited for");
        r.refuse(key(1, 2), Refusal::NoRoom, 0);
        assert_eq!(r.ask(&key(1, 2), FIRST_WAIT), Ask::Build, "the waits begin anew");
        assert_eq!(r.made(&key(1, 2)), Some(1));
    }

    #[test]
    fn a_reload_asks_anew() {
        let mut r = RefusedPipes::new();
        for k in [key(1, 2), key(3, 2), key(3, 4)] {
            r.refuse(k, Refusal::BadArg, 0);
        }
        r.refuse(key(7, 8), Refusal::NoRoom, 0);
        r.drop_shader(2);
        assert_eq!([key(1, 2), key(3, 2), key(3, 4)].map(|k| r.holds(&k)), [false, false, true], "a fragment stage's");
        r.drop_shader(3);
        assert_eq!(r.ask(&key(3, 4), 0), Ask::Build, "a vertex stage's");
        r.drop_shader(7);
        assert_eq!((r.by_key.len(), r.waiting), (0, 0));
        r.refuse(key(1, 2), Refusal::Driver, 0);
        r.clear();
        assert_eq!(r.ask(&key(1, 2), 0), Ask::Build);
    }

    #[test]
    fn only_a_retry_wakes_the_worker_at_the_frame_s_end() {
        let (mut r, k) = (RefusedPipes::new(), key(1, 2));
        assert_eq!(r.ask(&k, 0), Ask::Build);
        assert!(!r.take_queued(), "a first build's caller wakes it");
        r.refuse(k, Refusal::NoRoom, 0);
        assert_eq!(r.ask(&k, 1), Ask::Wait);
        assert!(!r.take_queued());
        assert_eq!(r.ask(&k, FIRST_WAIT), Ask::Build);
        assert!(r.take_queued() && !r.take_queued(), "once");
    }
}
