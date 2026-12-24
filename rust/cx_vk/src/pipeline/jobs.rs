//! Work that threads from outside this crate run: the shim's workers its pipeline links and the pipeline cache writer, the
//! warm-up's (`cx_alloy::programs::warm`) its compute pipelines. The job book is the one place game thread and
//! workers meet, behind `Shared::jobs`'s lock, held only to take or put a job (never across a Vulkan call). Every
//! worker entry point is called inside `Shared::enter_worker` (api.rs `worker`) and reads only the job it took and
//! `Shared`.
//!
//! Link jobs: the game thread queues an optimised link or a whole build (`library::queue_*`), a worker builds it
//! ([`run_one`]) and files the result, the game thread swaps it in (`library::swap_optimised`).
//!
//! Warm compute: [`warm_compute_begin`] on the game thread snapshots everything a worker reads (the code, the
//! specialization, the layout), so no worker reads live game-thread state, and makes the batch's cache, checking the
//! result; [`warm_compute_run`] builds one pipeline per call on any number of workers; [`warm_compute_merge`] merges
//! the batch's cache and files its pipelines on the game thread.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use ash::vk;

use crate::backend::{Backend, FxMap, Shared, fx_map};
use crate::device::tally;
use crate::error::{Outcome, TextOut};
use crate::pipeline::pipeline::{self as pipe, BuildInput, BuildRefusal, PART_WHOLE};
use crate::pipeline::{refused, shaders};
use crate::resources::retire::{self, Dead};
use crate::Refusal;

/// A worker build: an optimised link (`input.libs` set, its parts pinned) or a whole pipeline.
#[derive(Clone, Debug)]
pub struct LinkJob {
    /// The `library::Libraries::objs` key of the object the result is for.
    pub(crate) obj: u64,
    /// The specialization turn it was queued at (`Options::spec_gen`).
    pub(crate) generation: u32,
    pub(crate) input: BuildInput,
    pub(crate) what: String,
}

/// A finished worker build: the pipeline, or null, the refusal text and what it means.
#[derive(Debug)]
pub struct LinkDone {
    pub(crate) job: LinkJob,
    pub(crate) result: vk::Pipeline,
    pub(crate) error: String,
    pub(crate) kind: Refusal,
}

/// A warm-compute batch.
#[derive(Debug)]
pub struct WarmBatch {
    /// Warm key and code; a taken blob's code is moved out.
    pub(crate) blobs: Vec<(u64, Vec<u32>)>,
    /// The next blob to build.
    pub(crate) next: usize,
    /// Builds on workers now.
    pub(crate) running: u32,
    /// Built pipelines by warm key (capacity reserved at begin: a worker never allocates under the lock).
    pub(crate) results: Vec<(u64, vk::Pipeline)>,
    /// Blobs the driver refused.
    pub(crate) failed: u32,
    /// The batch's own cache, merged into the main one at the end.
    pub(crate) cache: vk::PipelineCache,
    pub(crate) layout: vk::PipelineLayout,
    pub(crate) spec: [u32; 2],
}

/// A pipeline-cache save handed to a worker.
#[derive(Debug)]
pub struct SaveJob {
    pub(crate) cache: vk::PipelineCache,
    pub(crate) path: String,
}

/// The book.
#[derive(Debug)]
pub struct JobBook {
    pub(crate) link: VecDeque<LinkJob>,
    /// Link jobs a worker took and has not filed yet.
    pub(crate) running: u32,
    pub(crate) done: Vec<LinkDone>,
    pub(crate) warm: Option<WarmBatch>,
    /// A save queued for a worker.
    pub(crate) save: Option<SaveJob>,
    /// A worker is reading the main cache to save it (Vulkan forbids merging into it meanwhile).
    pub(crate) save_running: bool,
    /// The last save did not land: the game thread marks the cache dirty again.
    pub(crate) save_failed: bool,
    /// The bindless seat count the specialization carries, for the LIVE line (`device::open::say_live`).
    pub(crate) bindless_cap: u32,
}

impl JobBook {
    /// Is there room to queue one more link job with nothing allocated: a seat in the queue, and a seat in
    /// `done` for it and for every job queued or running, so a worker filing a result never allocates either?
    fn has_room(&self) -> bool {
        let owed = self.done.len() + self.link.len() + self.running as usize + 1;
        self.link.len() < self.link.capacity() && self.done.capacity() >= owed
    }

    /// Moves the queue and the results into `link` and `done` when those are the larger, leaving the smaller
    /// ones in their place for the caller to drop. Nothing is allocated: the caller made the room.
    fn grow_into(&mut self, link: &mut VecDeque<LinkJob>, done: &mut Vec<LinkDone>) {
        if link.capacity() > self.link.capacity() && link.capacity() >= self.link.len() {
            link.extend(self.link.drain(..));
            core::mem::swap(&mut self.link, link);
        }
        if done.capacity() > self.done.capacity() && done.capacity() >= self.done.len() {
            done.append(&mut self.done);
            core::mem::swap(&mut self.done, done);
        }
    }

    /// Empty.
    pub const fn new() -> Self {
        Self {
            link: VecDeque::new(),
            running: 0,
            done: Vec::new(),
            warm: None,
            save: None,
            save_running: false,
            save_failed: false,
            bindless_cap: 0,
        }
    }
}

impl Default for JobBook {
    fn default() -> Self {
        Self::new()
    }
}

/// Is a pipeline-cache save queued or running? Any thread.
pub(crate) fn save_in_flight(sh: &Shared) -> bool {
    let book = sh.jobs.lock();
    book.save.is_some() || book.save_running
}

/// Queues a link job for a worker (game thread). The book's lock is a spin lock a worker also takes, so the
/// queue and the results grow here, outside it, and are only swapped in under it.
pub(crate) fn queue_link(sh: &Shared, job: LinkJob) {
    let mut job = Some(job);
    loop {
        let (queued, owed) = {
            let mut book = sh.jobs.lock();
            if book.has_room() {
                if let Some(job) = job.take() {
                    book.link.push_back(job);
                }
                return;
            }
            (book.link.len(), book.done.len() + book.link.len() + book.running as usize)
        };
        let mut link = VecDeque::with_capacity((queued + 1) * 2);
        let mut done = Vec::with_capacity((owed + 1) * 2);
        sh.jobs.lock().grow_into(&mut link, &mut done);
    }
}

/// Takes every finished build into `out`, which is empty (game thread); false when there is none. `out` is
/// swapped for the book's list, so it is first given as much room as that list has, outside the lock: the list
/// the workers file into never gets smaller.
pub(crate) fn take_done(sh: &Shared, out: &mut Vec<LinkDone>) -> bool {
    loop {
        let want = {
            let mut book = sh.jobs.lock();
            if book.done.is_empty() {
                return false;
            }
            if out.capacity() >= book.done.capacity() {
                core::mem::swap(&mut book.done, out);
                return true;
            }
            book.done.capacity()
        };
        out.reserve(want.saturating_sub(out.len()));
    }
}

/// Runs one queued link job (worker): false when none was queued.
pub(crate) fn run_one(sh: &Shared) -> Outcome<bool> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let job = {
        let mut book = sh.jobs.lock();
        let Some(job) = book.link.pop_front() else { return Ok(false) };
        book.running += 1;
        job
    };
    let (result, error, kind) = match pipe::build_graphics(&sh.gpu.device, &job.input) {
        Ok(p) => (p, String::new(), Refusal::Driver),
        Err(r) => {
            let why = BuildRefusal { linked: job.input.libs.is_some(), parts: PART_WHOLE };
            let text = format!("{}: vkCreateGraphicsPipelines refused ({why}): {r:?}", job.what);
            (vk::Pipeline::null(), text, refused::kind_of(r))
        }
    };
    let filed = LinkDone { job, result, error, kind };
    let mut book = sh.jobs.lock();
    book.running = book.running.saturating_sub(1);
    // `queue_link` kept a seat for this result, so the push does not allocate under the lock
    book.done.push(filed);
    Ok(true)
}

/// Link jobs queued or running. Any thread.
pub(crate) fn pending(sh: &Shared) -> u32 {
    let book = sh.jobs.lock();
    u32::try_from(book.link.len()).unwrap_or(u32::MAX).saturating_add(book.running)
}

/// Starts a warm-compute batch (game thread): nothing when the cache was seeded from disk (the driver has them), when
/// every blob is warm already, or none is SPIR-V; `NotYet` while a batch is still building.
pub(crate) fn warm_compute_begin(sh: &Shared, b: &mut Backend, spirvs: &[&[u8]]) -> Outcome<()> {
    if b.pipe.cache.seeded || spirvs.is_empty() {
        return Ok(());
    }
    if sh.jobs.lock().warm.is_some() {
        return Err(Refusal::NotYet);
    }
    pipe::sync_viz(sh, b);
    let spec = pipe::spec(b);
    let mut seen: FxMap<u64, ()> = fx_map();
    let mut blobs = Vec::new();
    for spirv in spirvs.iter().filter(|s| !s.is_empty()) {
        let key = pipe::warm_key(spirv, spec);
        if b.pipe.library.warm_compute.contains_key(&key) || seen.insert(key, ()).is_some() {
            continue;
        }
        // a blob that is not SPIR-V is skipped
        if let Some(words) = shaders::words_of(spirv) {
            blobs.push((key, words));
        }
    }
    if blobs.is_empty() {
        return Ok(());
    }
    // SAFETY: a default create info; the device is live while `sh` is.
    let cache = unsafe { sh.gpu.device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None) }
        .map_err(|_| b.faults.note(Refusal::Driver, format_args!("warm compute: vkCreatePipelineCache refused")))?;
    let results = Vec::with_capacity(blobs.len());
    let batch = WarmBatch { blobs, next: 0, running: 0, results, failed: 0, cache, layout: b.pipe.layouts.compute, spec };
    sh.jobs.lock().warm = Some(batch);
    Ok(())
}

/// Builds the batch's next pipeline (worker); false when none is left to take.
pub(crate) fn warm_compute_run(sh: &Shared) -> Outcome<bool> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let (key, words, cache, layout, spec) = {
        let mut book = sh.jobs.lock();
        let Some(w) = book.warm.as_mut() else { return Ok(false) };
        if w.next >= w.blobs.len() {
            return Ok(false);
        }
        let i = w.next;
        w.next += 1;
        w.running += 1;
        let (key, words) = &mut w.blobs[i];
        (*key, core::mem::take(words), w.cache, w.layout, w.spec)
    };
    let built = shaders::make_module(sh, &words).ok().and_then(|module| {
        let p = pipe::build_compute(&sh.gpu.device, module, spec, layout, cache).ok();
        // SAFETY: the module was made above for this build alone, which has returned.
        unsafe { sh.gpu.device.destroy_shader_module(module, None) };
        p
    });
    let mut book = sh.jobs.lock();
    if let Some(w) = book.warm.as_mut() {
        w.running = w.running.saturating_sub(1);
        match built {
            Some(p) => w.results.push((key, p)),
            None => w.failed += 1,
        }
    } else if let Some(p) = built {
        drop(book);
        retire::free(sh, Dead::Pipeline(p));
    }
    Ok(true)
}

/// Merges a finished batch (game thread): its cache into the main one, its pipelines filed for the creates that ask
/// for them. False while none has finished, or while a save reads the main cache.
pub(crate) fn warm_compute_merge(sh: &Shared, b: &mut Backend) -> Outcome<bool> {
    let batch = {
        let mut book = sh.jobs.lock();
        let busy_save = book.save.is_some() || book.save_running;
        match &book.warm {
            Some(w) if w.next >= w.blobs.len() && w.running == 0 && !busy_save => {}
            _ => return Ok(false),
        }
        book.warm.take()
    };
    let Some(w) = batch else { return Ok(false) };
    let main = b.pipe.cache.cache;
    if main != vk::PipelineCache::null() {
        // SAFETY: both caches are live; the batch is done (no worker writes its cache) and no save reads the main one.
        if unsafe { sh.gpu.device.merge_pipeline_caches(main, &[w.cache]) }.is_ok() {
            b.pipe.cache.dirty = true;
        }
    }
    // SAFETY: the batch's cache is ours alone now.
    unsafe { sh.gpu.device.destroy_pipeline_cache(w.cache, None) };
    for (key, p) in w.results {
        if let Some(old) = b.pipe.library.warm_compute.insert(key, p) {
            // never handed out: no command buffer holds it
            retire::free(sh, Dead::Pipeline(old));
        }
    }
    Ok(true)
}

/// The pipeline period line: links and their time since the last call.
pub(crate) fn period_line(sh: &Shared, b: &mut Backend, out: &mut TextOut<'_>) {
    let _ = sh;
    tally::pipeline_period(b, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_book_is_empty_and_const() {
        static BOOK: cx_host::platform::sync::SpinMutex<JobBook> = cx_host::platform::sync::SpinMutex::new(JobBook::new());
        let book = BOOK.lock();
        assert!(book.link.is_empty() && book.done.is_empty() && book.warm.is_none() && book.save.is_none());
        assert_eq!(book.running, 0);
        assert!(!book.save_running && !book.save_failed);
    }

    fn job(obj: u64) -> LinkJob {
        let input = BuildInput {
            desc: crate::types::PipelineDescFfi::default(),
            dyn_blend: false,
            parts: PART_WHOLE,
            stages: arrayvec::ArrayVec::new(),
            vertex: None,
            spec: [0; 2],
            layout: vk::PipelineLayout::null(),
            libs: None,
            cache: vk::PipelineCache::null(),
        };
        LinkJob { obj, generation: 0, input, what: String::new() }
    }

    /// What `queue_link` does under the lock and around it, on a book of its own.
    fn queue(book: &mut JobBook, j: LinkJob) {
        if !book.has_room() {
            let owed = book.done.len() + book.link.len() + book.running as usize;
            let mut link = VecDeque::with_capacity((book.link.len() + 1) * 2);
            let mut done = Vec::with_capacity((owed + 1) * 2);
            book.grow_into(&mut link, &mut done);
        }
        assert!(book.has_room());
        book.link.push_back(j);
    }

    #[test]
    fn a_queued_job_has_its_seat_in_the_results_before_a_worker_takes_it() {
        let mut book = JobBook::new();
        assert!(!book.has_room());
        for obj in 0..9u64 {
            queue(&mut book, job(obj));
            // every job queued or running can be filed without the results growing
            assert!(book.done.capacity() >= book.done.len() + book.link.len() + book.running as usize);
        }
        assert_eq!(book.link.iter().map(|j| j.obj).collect::<Vec<_>>(), (0..9u64).collect::<Vec<_>>());

        // workers take and file all nine: neither list moves
        let (seats, at) = (book.done.capacity(), book.done.as_ptr());
        while let Some(j) = book.link.pop_front() {
            book.running += 1;
            book.running -= 1;
            book.done.push(LinkDone { job: j, result: vk::Pipeline::null(), error: String::new(), kind: Refusal::Driver });
        }
        assert_eq!((book.done.len(), book.done.capacity(), book.done.as_ptr()), (9, seats, at));

        // results waiting to be taken still count against the room for the next job
        queue(&mut book, job(9));
        assert!(book.done.capacity() >= book.done.len() + book.link.len());
        assert_eq!(book.done.iter().map(|d| d.job.obj).collect::<Vec<_>>(), (0..9u64).collect::<Vec<_>>());
    }
}
