//! Library parts built ahead of the pipelines linked from them. Compiling a stage is what can take a driver seconds, and that
//! is in the stage's part: a link of parts that are there takes it a tenth of a millisecond, whatever targets it is for. So
//! the first pipeline of a stage has a worker (`jobs`) build its parts and is told [`Refusal::NotYet`] until they are filed
//! (`library`); it is linked on the game thread then, as every later one is at once.
//!
//! A whole pipeline built by a worker leaves no part behind, and has the stage compiled again for the next set of targets.
//! That is what a device without libraries gets, a mesh stage, and a pipeline one of whose parts the driver refused.

use core::fmt;

use ash::vk;

use crate::Refusal;
use crate::backend::{Backend, FxMap, Shared, fx_map};
use crate::error::Outcome;
use crate::pipeline::jobs::PartJob;
use crate::pipeline::library::{self, PartKey, PipeKey};
use crate::pipeline::pipeline::{BuildInput, PART_FS, PART_PR};
use crate::resources::retire::{self, Dead};

/// A part a worker was asked for that is not filed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// With a worker, or queued for one.
    Building,
    /// The driver refused it: what needs it is built whole, and the refusal of that says what comes next.
    Refused,
}

/// How a part that is not filed comes to be there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Need {
    /// The caller has a worker build it: told to one ask until that is back.
    Queue,
    Wait,
    /// It does not: the pipeline is built whole.
    Whole,
}

/// The parts asked for and not filed, by key. Game thread.
pub(crate) struct PartsAhead {
    asked: FxMap<PartKey, Asked>,
}

impl PartsAhead {
    pub(crate) const fn new() -> Self {
        Self { asked: fx_map() }
    }

    fn ask(&mut self, key: PartKey) -> Need {
        match self.asked.get(&key) {
            Some(Asked::Building) => Need::Wait,
            Some(Asked::Refused) => Need::Whole,
            None => {
                self.asked.insert(key, Asked::Building);
                Need::Queue
            }
        }
    }

    /// A worker is done with `key`: is it still waited for? Not when its stage went meanwhile, nor when it was built at a
    /// specialization no longer set (`stale`), whose successor may be with a worker now.
    fn back(&mut self, key: &PartKey, made: bool, stale: bool) -> bool {
        if stale || self.asked.get(key) != Some(&Asked::Building) {
            return false;
        }
        if made {
            self.asked.remove(key);
        } else {
            self.asked.insert(*key, Asked::Refused);
        }
        true
    }

    /// Shader `id` was destroyed: nothing is linked from its parts any more.
    pub(crate) fn drop_shader(&mut self, id: u32) {
        self.asked.retain(|k, _| !k.stages().contains(&id));
    }

    /// Nothing asked for so far is wanted (the specialization changed, or the device closes).
    pub(crate) fn clear(&mut self) {
        *self = Self::new();
    }
}

/// Are the parts of `base`, whose key is `key`, that a stage is compiled for filed, so that it can be linked now?
/// [`Refusal::NotYet`] while a worker builds one; false when it is to be built whole.
pub(crate) fn ready(sh: &Shared, b: &mut Backend, base: &BuildInput, key: &PipeKey, what: &str) -> Outcome<bool> {
    let mut wait = false;
    for bit in [PART_FS, PART_PR] {
        let part = key.part(bit);
        if b.pipe.library.parts.contains_key(&part) {
            continue;
        }
        match b.pipe.parts_ahead.ask(part) {
            Need::Queue => library::queue_part(sh, b, part, bit, base, what),
            Need::Wait => {}
            Need::Whole => return Ok(false),
        }
        wait = true;
    }
    if wait { Err(Refusal::NotYet) } else { Ok(true) }
}

/// A worker's build of `job` taken in: filed for the pipelines that wait for it, or its refusal kept.
pub(crate) fn take(sh: &Shared, b: &mut Backend, job: &PartJob, built: vk::Pipeline, why: fmt::Arguments<'_>, kind: Refusal) {
    let made = built != vk::Pipeline::null();
    let wanted = b.pipe.parts_ahead.back(&job.key, made, job.generation != b.pipe.options.spec_gen);
    if !made {
        if wanted {
            b.faults.note(kind, format_args!("{why} -- what needs it is built whole"));
        }
        return;
    }
    library::note_worker_build(b);
    // a build that could not wait has filed one of its own
    if wanted && !b.pipe.library.parts.contains_key(&job.key) {
        library::file_part(sh, b, job.key, job.input.parts, built, &job.what);
    } else {
        // no pipeline was linked from it
        retire::free(sh, Dead::Pipeline(built));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: PartKey = PartKey::Fs { fs: 7, samples: 1, a2c: 0 };
    const COVER: PartKey = PartKey::Fs { fs: 7, samples: 4, a2c: 1 };
    const PR: PartKey = PartKey::Pr { vs: 3, gs: 0, ts: 0, ms: 0, clamp: 0 };

    #[test]
    fn one_ask_queues_a_part_and_the_rest_wait_for_it() {
        let mut p = PartsAhead::new();
        assert_eq!([p.ask(FS), p.ask(FS), p.ask(PR), p.ask(COVER)], [Need::Queue, Need::Wait, Need::Queue, Need::Queue]);
        assert!(p.back(&FS, true, false), "waited for");
        assert_eq!([p.ask(PR), p.ask(COVER)], [Need::Wait, Need::Wait], "the others are still to come");
        assert!(!p.back(&FS, true, false), "once");
    }

    #[test]
    fn what_needs_a_refused_part_is_built_whole_until_the_stage_is_another() {
        let mut p = PartsAhead::new();
        assert_eq!([p.ask(FS), p.ask(PR)], [Need::Queue, Need::Queue]);
        assert!(p.back(&FS, false, false));
        assert_eq!([p.ask(FS), p.ask(FS), p.ask(PR)], [Need::Whole, Need::Whole, Need::Wait]);
        p.drop_shader(7);
        assert_eq!([p.ask(FS), p.ask(PR)], [Need::Queue, Need::Wait], "a reload hands over the stage anew");
    }

    #[test]
    fn a_part_of_a_stage_that_went_is_nobodys_when_it_comes() {
        let mut p = PartsAhead::new();
        for key in [FS, COVER, PR] {
            p.ask(key);
        }
        p.drop_shader(7);
        assert_eq!([FS, COVER, PR].map(|k| p.back(&k, true, false)), [false, false, true]);
    }

    /// A shader view is switched while a worker builds: its part carries the old specialization, and the one asked for since
    /// is still with a worker.
    #[test]
    fn a_part_of_another_specialization_does_not_pass_for_the_one_asked_for_since() {
        let mut p = PartsAhead::new();
        assert_eq!(p.ask(FS), Need::Queue);
        p.clear();
        assert_eq!(p.ask(FS), Need::Queue);
        assert!(!p.back(&FS, true, true));
        assert_eq!(p.ask(FS), Need::Wait);
        assert!(p.back(&FS, true, false));
    }
}
