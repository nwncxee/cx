//! Graphics pipeline libraries and the shared pipeline objects (invariant 4).
//!
//! A first-use pipeline is linked fast from four library parts (vertex input, pre-raster, fragment, output),
//! each shared by every pipeline whose state it bakes alike ([`PartKey`]). The parts a stage is compiled for are a
//! worker's to build where the pipeline can wait (`parts_ahead`). A worker then builds the optimised
//! link (`jobs::run_one`) and the game thread swaps it in ([`swap_optimised`]). A part's lifetime is
//! `cx_core`'s verified [`PartCount`]: filed in the cache, held by linked pipelines, pinned by queued jobs.
//!
//! Every id of a desc names one [`PipeObj`]; equal descs share it ([`PipeKey`]).

use alloc::string::String;
use alloc::vec::Vec;
use ash::vk;
use ash::vk::Handle;
use core::fmt::Write;
use cx_core::graphics::vk::library::{
    PART_DESTROY, PartCount, part_hold, part_new, part_orphan, part_pass_pin, part_pin, part_release, part_unpin,
    part_users,
};
use cx_host::runtime::log::global_always;

use crate::backend::{Backend, FxMap, Shared, fx_map};
use crate::device::sync::{Lane, free_stamp};
use crate::device::{labels, tally};
use crate::error::{LineBuf, Outcome};
use crate::pipeline::jobs::{self, Compiles, ComputeJob, Job, LinkDone, LinkJob, PartJob, SeedJob};
use crate::pipeline::pipeline::{
    self as pipe, BuildInput, PART_FO, PART_FS, PART_NONE, PART_PR, PART_VI, PART_WHOLE, PartsName, build_graphics,
};
use crate::pipeline::{compute_ahead, parts_ahead};
use crate::resources::retire::{self, Dead};
use crate::types::{AttachmentBlend, MAX_COLORS, PipelineDescFfi, PipelineId};
use crate::Refusal;

/// The state one library part bakes: parts with equal keys are one part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKey {
    /// Vertex input: the vertex layout and topology.
    Vi { layout: u32, topo: u8 },
    /// Pre-raster: the vertex-side stages and depth clamp (cull, winding and bias are dynamic).
    Pr { vs: u32, gs: u32, ts: u32, ms: u32, clamp: u8 },
    /// Fragment: the fragment stage and the sample state (depth is dynamic).
    Fs { fs: u32, samples: i32, a2c: u8 },
    /// Output: the targets, the sample state, and the blend unless blend is dynamic.
    Fo { colors: [u8; MAX_COLORS], count: i32, depth: u8, samples: i32, a2c: u8, dyn_blend: bool, blend: [AttachmentBlend; MAX_COLORS] },
}

impl PartKey {
    /// The shaders it is compiled from, 0 for a stage it has not: none for the two parts that are state alone.
    pub(crate) const fn stages(&self) -> [u32; 4] {
        match *self {
            Self::Pr { vs, gs, ts, ms, .. } => [vs, gs, ts, ms],
            Self::Fs { fs, .. } => [fs, 0, 0, 0],
            Self::Vi { .. } | Self::Fo { .. } => [0; 4],
        }
    }
}

/// A desc's four part keys; equal for two descs exactly when one pipeline serves both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PipeKey {
    pub vi: PartKey,
    pub pr: PartKey,
    pub fs: PartKey,
    pub fo: PartKey,
}

impl PipeKey {
    /// The key of part `bit` (one `PART_*` bit).
    pub const fn part(&self, bit: u8) -> PartKey {
        match bit {
            PART_VI => self.vi,
            PART_PR => self.pr,
            PART_FS => self.fs,
            _ => self.fo,
        }
    }
}

/// The key of `d` built with blend dynamic or not. Bytes past the colour count, and the blend when it is dynamic,
/// are zeroed: they reach no build, so they must not split the cache.
pub fn pipe_key(d: &PipelineDescFfi, dyn_blend: bool) -> PipeKey {
    let n = d.targets.color_count.clamp(0, MAX_COLORS as i32) as usize;
    let samples = d.targets.samples.max(1);
    let mut colors = [0u8; MAX_COLORS];
    colors[..n].copy_from_slice(&d.targets.colors[..n]);
    let mut blend = [AttachmentBlend::default(); MAX_COLORS];
    if !dyn_blend {
        blend[..n].copy_from_slice(&d.blend[..n]);
    }
    PipeKey {
        vi: PartKey::Vi { layout: d.layout.0, topo: d.topo },
        pr: PartKey::Pr { vs: d.vs.0, gs: d.gs.0, ts: d.ts.0, ms: d.ms.0, clamp: d.raster.depth_clamp },
        fs: PartKey::Fs { fs: d.fs.0, samples, a2c: d.alpha_to_coverage },
        fo: PartKey::Fo {
            colors,
            count: n as i32,
            depth: d.targets.depth,
            samples,
            a2c: d.alpha_to_coverage,
            dyn_blend,
            blend,
        },
    }
}

/// One shared pipeline: the handle every id naming it binds.
#[derive(Clone, Debug)]
pub struct PipeObj {
    /// Null while its whole build is on a worker.
    pub(crate) handle: vk::Pipeline,
    /// The shared-map key (none for compute).
    pub(crate) key: Option<PipeKey>,
    /// Pipeline ids naming it.
    pub(crate) refs: u32,
    /// Built whole or optimised: no worker result replaces it.
    pub(crate) optimised: bool,
    /// A stage it was to be built from was destroyed while its build was queued.
    pub(crate) dead: bool,
    pub(crate) desc: PipelineDescFfi,
    pub(crate) dyn_blend: bool,
    /// The label it was created under.
    pub(crate) what: String,
    pub(crate) compute: bool,
    pub(crate) write_mask: u32,
}

/// The library books and the shared pipelines.
pub struct Libraries {
    /// The device can link libraries (GPL on and asked for).
    pub(crate) capable: bool,
    /// Filed parts by key.
    pub(crate) parts: FxMap<PartKey, vk::Pipeline>,
    /// Every live part's holders, by raw handle.
    pub(crate) counts: FxMap<u64, PartCount>,
    /// The part keys filed under each shader id.
    pub(crate) by_shader: FxMap<u32, Vec<PartKey>>,
    /// The four parts each linked pipeline holds, by its raw handle.
    pub(crate) linked_from: FxMap<u64, [vk::Pipeline; 4]>,
    /// Modules of destroyed shaders a queued job may still read.
    pub(crate) grave: Vec<vk::ShaderModule>,
    /// Jobs queued or running whose result has not been swapped yet.
    pub(crate) in_flight: u32,
    /// The cache worker builds write.
    pub(crate) worker_cache: vk::PipelineCache,
    /// It holds builds no save has merged into the main one.
    pub(crate) worker_dirty: bool,
    /// The shared pipeline objects by number.
    pub(crate) objs: FxMap<u64, PipeObj>,
    pub(crate) next_obj: u64,
    /// The graphics object each key names.
    pub(crate) shared: FxMap<PipeKey, u64>,
    /// Compute pipelines a warm batch or a worker built, by warm key, for the create that asks for them.
    pub(crate) warm_compute: FxMap<u64, vk::Pipeline>,
    /// The finished-jobs list swapped with the job book's, so the swap at every submit allocates nothing.
    pub(crate) done_scratch: Vec<LinkDone>,
}

impl Libraries {
    /// None; the device's ability is set at open.
    pub const fn new() -> Self {
        Self {
            capable: false,
            parts: fx_map(),
            counts: fx_map(),
            by_shader: fx_map(),
            linked_from: fx_map(),
            grave: Vec::new(),
            in_flight: 0,
            worker_cache: vk::PipelineCache::null(),
            worker_dirty: false,
            objs: fx_map(),
            next_obj: 1,
            shared: fx_map(),
            warm_compute: fx_map(),
            done_scratch: Vec::new(),
        }
    }
}

impl Default for Libraries {
    fn default() -> Self {
        Self::new()
    }
}

/// Files a new shared object; its number.
pub(crate) fn add_obj(b: &mut Backend, o: PipeObj) -> u64 {
    let l = &mut b.pipe.library;
    let oid = l.next_obj;
    l.next_obj = l.next_obj.wrapping_add(1).max(1);
    l.objs.insert(oid, o);
    oid
}

/// `p` destroyed once the GPU's last use of it is done.
fn retire_later(b: &mut Backend, p: vk::Pipeline) {
    if p == vk::Pipeline::null() {
        return;
    }
    let stamp = free_stamp(b);
    b.res.retire.push(Lane::Graphics, stamp, Dead::Pipeline(p));
}

/// Applies a part step's answer: a destroyed part leaves the books and goes behind the GPU.
fn settle(b: &mut Backend, lib: vk::Pipeline, step: u8) {
    if step == PART_DESTROY {
        b.pipe.library.counts.remove(&lib.as_raw());
        retire_later(b, lib);
    }
}

/// Drops the part from the library cache: destroyed now if nothing holds it.
fn orphan(b: &mut Backend, lib: vk::Pipeline) {
    let Some(c) = b.pipe.library.counts.get_mut(&lib.as_raw()) else { return };
    let step = part_orphan(c);
    settle(b, lib, step);
}

fn unpin_libs(b: &mut Backend, libs: &[vk::Pipeline; 4]) {
    for &lib in libs {
        if let Some(c) = b.pipe.library.counts.get_mut(&lib.as_raw()) {
            let step = part_unpin(c);
            settle(b, lib, step);
        }
    }
}

/// Files part `bit`, built as `lib` for `what`, under its key and every stage it holds, task and mesh stages included.
pub(crate) fn file_part(sh: &Shared, b: &mut Backend, key: PartKey, bit: u8, lib: vk::Pipeline, what: &str) {
    let mut name = LineBuf::new();
    let _ = write!(name, "{what} ({} library)", PartsName(bit));
    labels::name_object(sh, lib, name.as_str());
    let l = &mut b.pipe.library;
    l.parts.insert(key, lib);
    l.counts.insert(lib.as_raw(), part_new());
    for s in key.stages().into_iter().filter(|s| *s != 0) {
        l.by_shader.entry(s).or_default().push(key);
    }
}

/// The four parts of `base`'s desc, each from the cache or built now into the main cache and filed.
fn libraries_of(sh: &Shared, b: &mut Backend, base: &BuildInput, what: &str) -> Outcome<[vk::Pipeline; 4]> {
    let key = pipe_key(&base.desc, base.dyn_blend);
    let mut libs = [vk::Pipeline::null(); 4];
    for (i, bit) in [PART_VI, PART_PR, PART_FS, PART_FO].into_iter().enumerate() {
        let pk = key.part(bit);
        if let Some(&lib) = b.pipe.library.parts.get(&pk) {
            libs[i] = lib;
            continue;
        }
        let mut inp = base.clone();
        inp.parts = bit;
        inp.libs = None;
        inp.cache = pipe::main_cache(sh, b);
        let lib = build_graphics(&sh.gpu.device, &inp).map_err(|_| {
            b.faults.note(Refusal::Driver, format_args!("{what}: vkCreateGraphicsPipelines refused ({})", PartsName(bit)))
        })?;
        file_part(sh, b, pk, bit, lib, what);
        libs[i] = lib;
    }
    Ok(libs)
}

/// A pipeline linked fast from `base`'s parts, holding each.
pub(crate) fn linked(sh: &Shared, b: &mut Backend, base: &BuildInput, what: &str) -> Outcome<vk::Pipeline> {
    let libs = libraries_of(sh, b, base, what)?;
    let mut inp = base.clone();
    inp.parts = PART_NONE;
    inp.libs = Some(libs);
    inp.cache = pipe::main_cache(sh, b);
    let p = build_graphics(&sh.gpu.device, &inp).map_err(|_| {
        b.faults.note(
            Refusal::Driver,
            format_args!("{what}: vkCreateGraphicsPipelines refused ({})", pipe::BuildRefusal { linked: true, parts: PART_NONE }),
        )
    })?;
    for lib in libs {
        if let Some(c) = b.pipe.library.counts.get_mut(&lib.as_raw()) {
            let _ = part_hold(c);
        }
    }
    b.pipe.library.linked_from.insert(p.as_raw(), libs);
    Ok(p)
}

/// The worker's cache, made on first use; a worker fills it from the main one before it takes the first link, unless a
/// save is writing that. Left null when the driver refuses it: worker builds then use no cache.
fn ensure_worker_cache(sh: &Shared, b: &mut Backend) {
    if b.pipe.library.worker_cache != vk::PipelineCache::null() {
        return;
    }
    // SAFETY: a default create info; the device is live while `sh` is.
    let Ok(wc) = (unsafe { sh.gpu.device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None) }) else {
        return;
    };
    b.pipe.library.worker_cache = wc;
    let main = b.pipe.cache.cache;
    if main != vk::PipelineCache::null() {
        let mut book = sh.jobs.lock();
        if !book.cache_busy() {
            book.seed = Some(SeedJob { into: wc, main });
        }
    }
}

/// Queues the optimised link of object `oid`'s fast link, pinning its parts.
pub(crate) fn queue_optimised(sh: &Shared, b: &mut Backend, oid: u64, base: &BuildInput, what: &str) {
    let Some(handle) = b.pipe.library.objs.get(&oid).map(|o| o.handle) else { return };
    let Some(&libs) = b.pipe.library.linked_from.get(&handle.as_raw()) else { return };
    for lib in libs {
        if let Some(c) = b.pipe.library.counts.get_mut(&lib.as_raw()) {
            let _ = part_pin(c);
        }
    }
    ensure_worker_cache(sh, b);
    let mut input = base.clone();
    input.parts = PART_WHOLE;
    input.libs = Some(libs);
    input.cache = b.pipe.library.worker_cache;
    let job = LinkJob { obj: oid, generation: b.pipe.options.spec_gen, input, compiles: None, what: String::from(what) };
    jobs::queue_link(sh, Job::Link(job));
    b.pipe.library.in_flight += 1;
}

/// Queues object `oid`'s whole build for a worker.
pub(crate) fn queue_whole(sh: &Shared, b: &mut Backend, oid: u64, base: BuildInput, what: &str) {
    ensure_worker_cache(sh, b);
    let compiles = Some(Compiles { fs: base.desc.fs.0, into: Some(pipe_key(&base.desc, base.dyn_blend).fo) });
    let mut input = base;
    input.parts = PART_WHOLE;
    input.libs = None;
    input.cache = b.pipe.library.worker_cache;
    let job = LinkJob { obj: oid, generation: b.pipe.options.spec_gen, input, compiles, what: String::from(what) };
    jobs::queue_link(sh, Job::Link(job));
    b.pipe.library.in_flight += 1;
}

/// Queues part `bit` of `base`, to be filed under `key`, for a worker.
pub(crate) fn queue_part(sh: &Shared, b: &mut Backend, key: PartKey, bit: u8, base: &BuildInput, what: &str) {
    ensure_worker_cache(sh, b);
    let mut input = base.clone();
    input.parts = bit;
    input.libs = None;
    input.cache = b.pipe.library.worker_cache;
    let compiles = (bit == PART_FS).then_some(Compiles { fs: base.desc.fs.0, into: None });
    let job = PartJob { key, generation: b.pipe.options.spec_gen, input, compiles, what: String::from(what) };
    jobs::queue_link(sh, Job::Part(job));
    b.pipe.library.in_flight += 1;
}

/// Queues the compute pipeline of code `words` for a worker, to be filed under `key`.
pub(crate) fn queue_compute(sh: &Shared, b: &mut Backend, key: u64, words: Vec<u32>, what: &str) {
    ensure_worker_cache(sh, b);
    let (spec, layout, cache) = (pipe::spec(b), b.pipe.layouts.compute, b.pipe.library.worker_cache);
    jobs::queue_link(sh, Job::Compute(ComputeJob { key, words, spec, layout, cache, what: String::from(what) }));
    b.pipe.library.in_flight += 1;
}

/// A worker made a pipeline: the caches hold what no save has written.
pub(crate) fn note_worker_build(b: &mut Backend) {
    if b.pipe.library.worker_cache != vk::PipelineCache::null() {
        b.pipe.library.worker_dirty = true;
    }
    b.pipe.cache.dirty = true;
}

/// Retires pipeline `p` behind the GPU, releasing its parts when it was a link.
pub(crate) fn retire_pipeline(sh: &Shared, b: &mut Backend, p: vk::Pipeline) {
    let _ = sh;
    if p == vk::Pipeline::null() {
        return;
    }
    retire_later(b, p);
    if let Some(libs) = b.pipe.library.linked_from.remove(&p.as_raw()) {
        for lib in libs {
            if let Some(c) = b.pipe.library.counts.get_mut(&lib.as_raw()) {
                let step = part_release(c);
                settle(b, lib, step);
            }
        }
    }
}

/// One id of object `oid` gone: with the last, the object leaves the shared map and its handle retires.
pub(crate) fn release_obj(sh: &Shared, b: &mut Backend, oid: u64) {
    let Some(o) = b.pipe.library.objs.get_mut(&oid) else { return };
    o.refs = o.refs.saturating_sub(1);
    if o.refs == 0 {
        reap(sh, b, oid);
    }
}

/// Object `oid` gone when no id names it: out of the shared map, its handle retired.
pub(crate) fn reap(sh: &Shared, b: &mut Backend, oid: u64) {
    let Some(o) = b.pipe.library.objs.get(&oid) else { return };
    if o.refs != 0 {
        return;
    }
    let Some(o) = b.pipe.library.objs.remove(&oid) else { return };
    if let Some(k) = o.key {
        if b.pipe.library.shared.get(&k) == Some(&oid) {
            b.pipe.library.shared.remove(&k);
        }
    }
    retire_pipeline(sh, b, o.handle);
}

/// Takes object `oid` out of the shared map (a refused or dead build); it goes now when no id
/// names it.
pub(crate) fn forget(sh: &Shared, b: &mut Backend, oid: u64) {
    let Some(o) = b.pipe.library.objs.get_mut(&oid) else { return };
    if let Some(k) = o.key.take() {
        if b.pipe.library.shared.get(&k) == Some(&oid) {
            b.pipe.library.shared.remove(&k);
        }
    }
    reap(sh, b, oid);
}

/// The parts filed under shader `shader`, orphaned: a link in flight may still hold them.
pub(crate) fn drop_libraries(sh: &Shared, b: &mut Backend, shader: u32) {
    let _ = sh;
    let Some(keys) = b.pipe.library.by_shader.remove(&shader) else { return };
    for k in keys {
        if let Some(lib) = b.pipe.library.parts.remove(&k) {
            orphan(b, lib);
        }
    }
}

/// Every part orphaned: the specialization each bakes changed.
pub(crate) fn orphan_all(sh: &Shared, b: &mut Backend) {
    let _ = sh;
    b.pipe.library.by_shader.clear();
    let libs: Vec<vk::Pipeline> = b.pipe.library.parts.drain().map(|(_, lib)| lib).collect();
    for lib in libs {
        orphan(b, lib);
    }
}

/// A destroyed shader's module: kept while a queued job may read it, and every pending whole build naming the
/// shader is cancelled.
pub(crate) fn retire_module(sh: &Shared, b: &mut Backend, shader: u32, module: vk::ShaderModule) {
    if b.pipe.library.in_flight == 0 {
        retire::free(sh, Dead::Module(module));
        return;
    }
    let l = &mut b.pipe.library;
    let mut gone: Vec<u64> = Vec::new();
    for (oid, o) in l.objs.iter_mut() {
        let d = &o.desc;
        if o.handle != vk::Pipeline::null() || o.compute {
            continue;
        }
        if [d.vs.0, d.fs.0, d.gs.0, d.ts.0, d.ms.0].contains(&shader) {
            o.dead = true;
            gone.push(*oid);
        }
    }
    for oid in gone {
        forget(sh, b, oid);
    }
    b.pipe.library.grave.push(module);
}

/// Swaps every finished worker build in, at the head of every graphics submit: a whole build becomes its object's
/// handle, an optimised link replaces its fast link (whose parts' holds pass to it), and a part or a compute pipeline is
/// filed for the create that asked for it ahead. A result for a dead or
/// replaced object, or one built at an older specialization, is destroyed. Then the module grave is emptied when no
/// job remains. The count swapped in.
pub(crate) fn swap_optimised(sh: &Shared, b: &mut Backend) -> Outcome<u32> {
    pipe::sync_viz(sh, b);
    if b.pipe.library.done_scratch.is_empty() && !jobs::take_done(&sh.jobs, &mut b.pipe.library.done_scratch) {
        return Ok(finish_swap(sh, b, 0));
    }
    let mut done = core::mem::take(&mut b.pipe.library.done_scratch);
    let mut swapped = 0u32;
    for d in done.drain(..) {
        b.pipe.library.in_flight = b.pipe.library.in_flight.saturating_sub(1);
        swapped += u32::from(take_one(sh, b, d));
    }
    b.pipe.library.done_scratch = done;
    Ok(finish_swap(sh, b, swapped))
}

/// One finished job applied; true when its result was swapped in.
fn take_one(sh: &Shared, b: &mut Backend, d: LinkDone) -> bool {
    let LinkDone { job, result, error, kind } = d;
    let job = match job {
        Job::Link(job) => job,
        Job::Part(job) => {
            parts_ahead::take(sh, b, &job, result, format_args!("{error}"), kind);
            return false;
        }
        Job::Compute(job) => {
            compute_ahead::take(sh, b, &job, result, format_args!("{error}"), kind);
            return false;
        }
    };
    let libs = job.input.libs;
    let oid = job.obj;
    if result == vk::Pipeline::null() {
        if let Some(libs) = &libs {
            unpin_libs(b, libs);
        }
        let state = b.pipe.library.objs.get(&oid).map(|o| o.handle == vk::Pipeline::null());
        match state {
            Some(true) => {
                // the object goes; the refusal is kept by key, unless the specialization it was built at is gone
                let key = b.pipe.library.objs.get(&oid).and_then(|o| o.key);
                forget(sh, b, oid);
                if let Some(key) = key.filter(|_| job.generation == b.pipe.options.spec_gen) {
                    let _ = pipe::refuse(b, key, kind, format_args!("{error}"));
                }
            }
            Some(false) => {
                let mut line = LineBuf::new();
                let why = if error.is_empty() { job.what.as_str() } else { error.as_str() };
                let _ = write!(line, "VkBackend: REFUSED {why} -- the linked pipeline stays");
                global_always(line.as_str());
            }
            None => {}
        }
        return false;
    }
    let generation = b.pipe.options.spec_gen;
    let stale = match b.pipe.library.objs.get(&oid) {
        None => true,
        Some(o) => o.dead || job.generation != generation || o.optimised,
    };
    if stale {
        let pending =
            b.pipe.library.objs.get(&oid).is_some_and(|o| o.handle == vk::Pipeline::null() && !o.optimised && o.key.is_some());
        if pending {
            if let Some(o) = b.pipe.library.objs.get_mut(&oid) {
                o.dead = true;
            }
            forget(sh, b, oid);
        }
        retire_later(b, result);
        if let Some(libs) = &libs {
            unpin_libs(b, libs);
        }
        return false;
    }
    // the job's pin on its parts passes to the pipeline it made
    if let Some(libs) = libs {
        for lib in libs {
            if let Some(c) = b.pipe.library.counts.get_mut(&lib.as_raw()) {
                let _ = part_pass_pin(c);
            }
        }
        b.pipe.library.linked_from.insert(result.as_raw(), libs);
    }
    let Some(o) = b.pipe.library.objs.get_mut(&oid) else { return false };
    let old = o.handle;
    o.handle = result;
    o.optimised = true;
    note_worker_build(b);
    if old == vk::Pipeline::null() {
        labels::name_object(sh, result, &job.what);
        tally::taken_in(b, &job.what);
    } else {
        let mut name = LineBuf::new();
        let _ = write!(name, "{} (optimised)", job.what);
        labels::name_object(sh, result, name.as_str());
    }
    retire_pipeline(sh, b, old);
    true
}

/// The grave emptied once no job remains; passes `swapped` through.
fn finish_swap(sh: &Shared, b: &mut Backend, swapped: u32) -> u32 {
    let l = &mut b.pipe.library;
    if l.in_flight == 0 && !l.grave.is_empty() {
        for m in l.grave.drain(..) {
            retire::free(sh, Dead::Module(m));
        }
    }
    swapped
}

/// Is `id`'s pipeline the optimised (or whole) one?
pub(crate) fn optimised(b: &Backend, id: PipelineId) -> bool {
    b.pipe.pipelines.get(id.0).and_then(|p| b.pipe.library.objs.get(&p.obj)).is_some_and(|o| o.optimised)
}

/// How many of the parts `id`'s pipeline was linked from are still held.
pub(crate) fn held_by(b: &Backend, id: PipelineId) -> i32 {
    let l = &b.pipe.library;
    let Some(o) = b.pipe.pipelines.get(id.0).and_then(|p| l.objs.get(&p.obj)) else { return 0 };
    let Some(libs) = l.linked_from.get(&o.handle.as_raw()) else { return 0 };
    libs.iter().filter(|lib| l.counts.get(&lib.as_raw()).is_some_and(|c| part_users(c) > 0)).count() as i32
}

/// Library parts alive.
pub(crate) fn alive(b: &Backend) -> i32 {
    i32::try_from(b.pipe.library.counts.len()).unwrap_or(i32::MAX)
}

/// Frees everything the books hold (the workers have stopped; the device is idle): every shared pipeline and
/// part, the grave, the warm-compute pipelines; the worker cache merged into the main one first, then destroyed.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let main = b.pipe.cache.cache;
    let l = &mut b.pipe.library;
    for (_, o) in l.objs.drain() {
        if o.handle != vk::Pipeline::null() {
            retire::free(sh, Dead::Pipeline(o.handle));
        }
    }
    for (raw, c) in l.counts.drain() {
        if c.alive {
            retire::free(sh, Dead::Pipeline(vk::Pipeline::from_raw(raw)));
        }
    }
    for (_, p) in l.warm_compute.drain() {
        retire::free(sh, Dead::Pipeline(p));
    }
    for m in l.grave.drain(..) {
        retire::free(sh, Dead::Module(m));
    }
    for d in l.done_scratch.drain(..) {
        if d.result != vk::Pipeline::null() {
            retire::free(sh, Dead::Pipeline(d.result));
        }
    }
    l.parts.clear();
    l.by_shader.clear();
    l.linked_from.clear();
    l.shared.clear();
    l.in_flight = 0;
    let wc = core::mem::replace(&mut l.worker_cache, vk::PipelineCache::null());
    let merge = l.worker_dirty;
    l.worker_dirty = false;
    if wc != vk::PipelineCache::null() {
        if merge && main != vk::PipelineCache::null() {
            // SAFETY: both caches are live; workers have stopped, so nothing else uses either.
            if unsafe { sh.gpu.device.merge_pipeline_caches(main, &[wc]) }.is_ok() {
                b.pipe.cache.dirty = true;
            }
        }
        // SAFETY: the worker cache is ours alone and no worker runs.
        unsafe { sh.gpu.device.destroy_pipeline_cache(wc, None) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Format, ShaderId, VertexLayoutId};

    fn desc() -> PipelineDescFfi {
        let mut d = PipelineDescFfi::default();
        d.vs = ShaderId(1);
        d.fs = ShaderId(2);
        d.layout = VertexLayoutId(3);
        d.targets.color_count = 1;
        d.targets.colors[0] = Format::Rgba8 as u8;
        d.targets.samples = 0;
        d
    }

    #[test]
    fn bytes_no_build_reads_do_not_split_the_key() {
        let a = desc();
        let mut b = a;
        b.targets.colors[3] = Format::Rgba16F as u8;
        b.blend[2].enable = 1;
        b.targets.samples = 1;
        // depth test, write and compare are dynamic state, so they share the pipeline
        b.depth.test = 1;
        b.depth.compare = 2;
        assert_eq!(pipe_key(&a, false), pipe_key(&b, false));
        let mut c = a;
        c.blend[0].enable = 1;
        assert_ne!(pipe_key(&a, false), pipe_key(&c, false));
        assert_eq!(pipe_key(&a, true), pipe_key(&c, true));
        assert_ne!(pipe_key(&a, true), pipe_key(&a, false));
    }

    #[test]
    fn a_part_key_names_only_its_own_state() {
        let a = desc();
        let mut b = a;
        b.fs = ShaderId(9);
        let (ka, kb) = (pipe_key(&a, false), pipe_key(&b, false));
        assert_eq!(ka.part(PART_VI), kb.part(PART_VI));
        assert_eq!(ka.part(PART_PR), kb.part(PART_PR));
        assert_eq!(ka.part(PART_FO), kb.part(PART_FO));
        assert_ne!(ka.part(PART_FS), kb.part(PART_FS));
        // a corrupt colour count is clamped, never read past the arrays
        let mut c = a;
        c.targets.color_count = -4;
        assert!(matches!(pipe_key(&c, false).fo, PartKey::Fo { count: 0, .. }));
    }
}
