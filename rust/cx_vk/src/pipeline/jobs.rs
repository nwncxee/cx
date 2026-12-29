//! Work that threads from outside this crate run: the shim's workers its pipeline links and the pipeline cache writer, the
//! warm-up's (`cx_alloy::programs::warm`) its compute pipelines. The job book is the one place game thread and
//! workers meet, behind `Shared::jobs`'s lock, held only to take or put a job (never across a Vulkan call). Every
//! worker entry point is called inside `Shared::enter_worker` (api.rs `worker`) and reads only the job it took and
//! `Shared`.
//!
//! Link jobs: the game thread queues an optimised link or a whole build (`library::queue_*`), or a compute pipeline asked
//! for ahead (`compute_ahead`); a worker builds it ([`run_one`], which any number of them may run) and files the result, the
//! game thread takes it in (`library::swap_optimised`).
//!
//! Warm compute: [`warm_compute_begin`] on the game thread snapshots everything a worker reads (the code, the
//! specialization, the layout), so no worker reads live game-thread state, and makes the batch's cache, checking the
//! result; [`warm_compute_run`] builds one pipeline per call on any number of workers; [`warm_compute_merge`] files its
//! pipelines on the game thread and leaves its cache for the next save.
//!
//! Cache merges: a merge of a full cache can hold its thread for seconds, so the game thread makes none while the device
//! runs. The worker cache is filled from the main one by a [`SeedJob`], ahead of the links that read it; what workers
//! built goes into the main one with the [`SaveJob`] that writes it out. The two are never in flight together, since
//! each merges into the cache the other reads.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use ash::vk;
use cx_host::platform::clock::monotonic_secs_f64;
use cx_host::services::alloy::load_builds;

use crate::backend::{Backend, FxMap, Shared, fx_map};
use crate::device::tally;
use crate::error::{Outcome, TextOut};
use crate::pipeline::pipeline::{self as pipe, BuildInput, BuildRefusal, PART_WHOLE};
use crate::pipeline::{cache, refused, shaders};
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

/// A compute pipeline to build. Its code is here, so no shader of the game thread's has to outlive the build.
#[derive(Clone, Debug)]
pub struct ComputeJob {
    /// The warm key of the code, which the pipeline is filed under.
    pub(crate) key: u64,
    pub(crate) words: Vec<u32>,
    pub(crate) spec: [u32; 2],
    pub(crate) layout: vk::PipelineLayout,
    pub(crate) cache: vk::PipelineCache,
    pub(crate) what: String,
}

/// What a worker takes from the queue.
#[derive(Clone, Debug)]
pub enum Job {
    Link(LinkJob),
    Compute(ComputeJob),
}

/// A finished worker build: the pipeline, or null, the refusal text and what it means.
#[derive(Debug)]
pub struct LinkDone {
    pub(crate) job: Job,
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
    /// The batch's own cache, merged into the main one by the save after it.
    pub(crate) cache: vk::PipelineCache,
    pub(crate) layout: vk::PipelineLayout,
    pub(crate) spec: [u32; 2],
}

/// A pipeline-cache save handed to a worker: the caches merged into `cache` first, then the file written.
#[derive(Debug)]
pub struct SaveJob {
    pub(crate) cache: vk::PipelineCache,
    pub(crate) path: String,
    /// The link workers' cache, null when it holds nothing new; it stays theirs.
    pub(crate) workers: vk::PipelineCache,
    /// Finished warm batches' caches, destroyed once merged.
    pub(crate) batches: Vec<vk::PipelineCache>,
}

/// The new worker cache `into` to fill from the main one.
#[derive(Debug)]
pub struct SeedJob {
    pub(crate) into: vk::PipelineCache,
    pub(crate) main: vk::PipelineCache,
}

/// The book.
#[derive(Debug)]
pub struct JobBook {
    pub(crate) link: VecDeque<Job>,
    /// Jobs of `link` a worker took and has not filed yet.
    pub(crate) running: u32,
    pub(crate) done: Vec<LinkDone>,
    pub(crate) warm: Option<WarmBatch>,
    /// A save queued for a worker.
    pub(crate) save: Option<SaveJob>,
    /// A worker is merging into the main cache and reading it to save it: nothing else may use it meanwhile.
    pub(crate) save_running: bool,
    /// A fill of the worker cache queued, and one running: no link job is taken until it is done.
    pub(crate) seed: Option<SeedJob>,
    pub(crate) seeding: bool,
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
    fn grow_into(&mut self, link: &mut VecDeque<Job>, done: &mut Vec<LinkDone>) {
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
            seed: None,
            seeding: false,
            save_failed: false,
            bindless_cap: 0,
        }
    }

    /// Is a save or a fill of the worker cache queued or running?
    pub(crate) const fn cache_busy(&self) -> bool {
        self.save.is_some() || self.save_running || self.seed.is_some() || self.seeding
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

/// Queues a job for a worker (game thread). The book's lock is a spin lock a worker also takes, so the
/// queue and the results grow here, outside it, and are only swapped in under it.
pub(crate) fn queue_link(sh: &Shared, job: Job) {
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

/// Runs one queued job (worker), the worker cache's fill before any link: false when none was queued, or while another
/// worker makes that fill.
pub(crate) fn run_one(sh: &Shared) -> Outcome<bool> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let seed = {
        let mut book = sh.jobs.lock();
        if book.seeding {
            return Ok(false);
        }
        let seed = book.seed.take();
        book.seeding = seed.is_some();
        seed
    };
    if let Some(s) = seed {
        // no link job is taken before `seeding` falls and no save starts, so the worker cache is this call's alone
        cache::merge(sh, s.into, &[s.main], "the saved cache into the workers'");
        sh.jobs.lock().seeding = false;
        return Ok(true);
    }
    let mut job = {
        let mut book = sh.jobs.lock();
        let Some(job) = book.link.pop_front() else { return Ok(false) };
        book.running += 1;
        job
    };
    let from = monotonic_secs_f64();
    let (result, error, kind) = match build(sh, &job) {
        Ok(p) => (p, String::new(), Refusal::Driver),
        Err((r, text)) => (vk::Pipeline::null(), text, refused::kind_of(r)),
    };
    let what = match &job {
        Job::Link(j) => &j.what,
        Job::Compute(j) => &j.what,
    };
    load_builds::built_off_frame((monotonic_secs_f64() - from) * 1000.0, format_args!("pipeline {what}"));
    if let Job::Compute(c) = &mut job {
        // freed here, not by the game thread that takes the result
        c.words = Vec::new();
    }
    let filed = LinkDone { job, result, error, kind };
    let mut book = sh.jobs.lock();
    book.running = book.running.saturating_sub(1);
    // `queue_link` kept a seat for this result, so the push does not allocate under the lock
    book.done.push(filed);
    Ok(true)
}

/// `job`'s pipeline (worker), or what the driver answered and the text that says so.
fn build(sh: &Shared, job: &Job) -> Result<vk::Pipeline, (vk::Result, String)> {
    match job {
        Job::Link(j) => pipe::build_graphics(&sh.gpu.device, &j.input).map_err(|r| {
            let why = BuildRefusal { linked: j.input.libs.is_some(), parts: PART_WHOLE };
            (r, format!("{}: vkCreateGraphicsPipelines refused ({why}): {r:?}", j.what))
        }),
        Job::Compute(j) => build_words(sh, &j.words, j.spec, j.layout, j.cache)
            .map_err(|r| (r, format!("{}: vkCreateComputePipelines refused: {r:?}", j.what))),
    }
}

/// The compute pipeline of code `words` (worker), through a module that is this build's alone.
fn build_words(
    sh: &Shared,
    words: &[u32],
    spec: [u32; 2],
    layout: vk::PipelineLayout,
    cache: vk::PipelineCache,
) -> Result<vk::Pipeline, vk::Result> {
    let module = shaders::make_module(sh, words)?;
    let p = pipe::build_compute(&sh.gpu.device, module, spec, layout, cache);
    // SAFETY: the module was made above for this build alone, which has returned.
    unsafe { sh.gpu.device.destroy_shader_module(module, None) };
    p
}

/// Jobs of the link queue waiting or running. Any thread.
pub(crate) fn pending(sh: &Shared) -> u32 {
    let book = sh.jobs.lock();
    u32::try_from(book.link.len()).unwrap_or(u32::MAX).saturating_add(book.running)
}

/// Starts a warm-compute batch (game thread): nothing when every blob is warm already or none is SPIR-V; `NotYet` while
/// a batch is still building. Which code the driver may already have is the caller's to judge.
pub(crate) fn warm_compute_begin(sh: &Shared, b: &mut Backend, spirvs: &[&[u8]]) -> Outcome<()> {
    if spirvs.is_empty() {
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
    let built = build_words(sh, &words, spec, layout, cache).ok();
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

/// Takes a finished batch in (game thread): its pipelines filed for the creates that ask for them, its cache left for the
/// next save to merge into the main one. False while none has finished.
pub(crate) fn warm_compute_merge(sh: &Shared, b: &mut Backend) -> Outcome<bool> {
    let batch = {
        let mut book = sh.jobs.lock();
        match &book.warm {
            Some(w) if w.next >= w.blobs.len() && w.running == 0 => {}
            _ => return Ok(false),
        }
        book.warm.take()
    };
    let Some(w) = batch else { return Ok(false) };
    if b.pipe.cache.cache == vk::PipelineCache::null() {
        // SAFETY: the batch is done, so its cache is ours alone, and there is no main one to merge it into.
        unsafe { sh.gpu.device.destroy_pipeline_cache(w.cache, None) };
    } else {
        b.pipe.cache.batches.push(w.cache);
        b.pipe.cache.dirty = true;
    }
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
        assert!(!book.save_running && !book.save_failed && !book.cache_busy());
    }

    /// A save merges into the cache a fill reads, so each of the two, queued or running, keeps the other out.
    #[test]
    fn a_save_and_a_fill_each_make_the_caches_busy() {
        let null = vk::PipelineCache::null();
        let mut book = JobBook::new();
        book.seed = Some(SeedJob { into: null, main: null });
        assert!(book.cache_busy());
        book.seeding = book.seed.take().is_some();
        assert!(book.cache_busy());
        book.seeding = false;
        assert!(!book.cache_busy());
        book.save = Some(SaveJob { cache: null, path: String::new(), workers: null, batches: Vec::new() });
        assert!(book.cache_busy());
        book.save_running = book.save.take().is_some();
        assert!(book.cache_busy());
    }

    fn job(obj: u64) -> Job {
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
        Job::Link(LinkJob { obj, generation: 0, input, what: String::new() })
    }

    fn obj(j: &Job) -> u64 {
        match j {
            Job::Link(l) => l.obj,
            Job::Compute(c) => c.key,
        }
    }

    /// What `queue_link` does under the lock and around it, on a book of its own.
    fn queue(book: &mut JobBook, j: Job) {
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
        assert_eq!(book.link.iter().map(obj).collect::<Vec<_>>(), (0..9u64).collect::<Vec<_>>());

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
        assert_eq!(book.done.iter().map(|d| obj(&d.job)).collect::<Vec<_>>(), (0..9u64).collect::<Vec<_>>());
    }
}
