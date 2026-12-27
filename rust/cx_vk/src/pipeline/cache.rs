//! The Vulkan pipeline cache and its file.
//!
//! Opened from CX's shader cache folder under a name carrying the driver's own cache identity, so another GPU or
//! driver never hands this one its data; the file is `cx_core`'s cache header over the driver's blob, and both
//! headers are checked before the driver sees it. Saved on
//! a cadence by a worker ([`save_begin`] on the game thread, [`save_run`] on the worker, one at a time) and at
//! close on the calling thread. The save first merges in what the workers built into caches of their own.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use ash::vk;
use cx_core::graphics::infra::{
    CACHE_HEADER_BYTES, CacheVerdict, PIPELINE_PREFIX, check_file, content_hash, encode_header, is_superseded_pipeline,
};
use cx_core::graphics::vk::backend::{
    CACHE_SAVE_PROCEED, vk_pipeline_cache_can_start_save, vk_pipeline_cache_header_valid, vk_pipeline_cache_size_valid,
    vk_ticks_to_ms,
};
use cx_host::platform::clock::{monotonic_ticks, tick_frequency};
use cx_host::platform::fs_os;
use cx_host::runtime::log::{global_always, global_info};

use crate::backend::{Backend, Shared};
use crate::error::Outcome;
use crate::pipeline::jobs::SaveJob;
use crate::toolchain::Toolchain;
use crate::toolchain::shaderc::{self, join_path};
use crate::Refusal;

/// The largest saved cache read back (1 GiB): a driver cache is a few hundred MiB at most.
const MAX_SEED_BYTES: usize = 1 << 30;

/// A merge that took this many milliseconds or more is logged.
const MERGE_SAID_MS: f64 = 100.0;

/// Cache state.
pub struct Cache {
    pub(crate) cache: vk::PipelineCache,
    /// The file it is seeded from and saved to; empty when there is no cache folder.
    pub(crate) path: String,
    /// Opened with data from disk.
    pub(crate) seeded: bool,
    /// A pipeline was made since the last save.
    pub(crate) dirty: bool,
    /// Finished warm batches' caches, for the next save to merge in and destroy.
    pub(crate) batches: Vec<vk::PipelineCache>,
}

impl Cache {
    /// None.
    pub const fn new() -> Self {
        Self { cache: vk::PipelineCache::null(), path: String::new(), seeded: false, dirty: false, batches: Vec::new() }
    }
}

impl Default for Cache {
    fn default() -> Self {
        Self::new()
    }
}

/// The cache file's leaf name for this driver.
pub fn file_name(vendor: u32, device: u32, uuid: &[u8; 16]) -> String {
    let mut s = format!("vk-pipelines-{vendor:x}-{device:x}-");
    for b in uuid {
        let _ = core::fmt::Write::write_fmt(&mut s, format_args!("{b:02X}"));
    }
    s.push_str(".bin");
    s
}

/// The driver blob a saved file at `bytes` holds, when both headers say it is whole and this driver's.
pub fn seed_of<'a>(bytes: &'a [u8], vendor: u32, device: u32, uuid: &[u8; 16]) -> Option<&'a [u8]> {
    if check_file(bytes) != CacheVerdict::Whole {
        return None;
    }
    let payload = &bytes[CACHE_HEADER_BYTES..];
    vk_pipeline_cache_header_valid(payload, vendor, device, uuid).then_some(payload)
}

/// Opens the cache from `dir` (the shim's shader cache folder, passed in `OpenParams`): seeded from the saved file
/// when it is whole and this driver's, else empty. A file the cache header refuses is deleted (damage counted for the
/// shader cache's damage report); after the read, files this GPU wrote under a driver identity it no longer reports
/// are deleted ([`retire`]). Without a folder it is never saved. A driver that refuses even an empty cache leaves it
/// null: pipelines are then built without one.
pub(crate) fn open(sh: &Shared, b: &mut Backend, dir: &str) {
    // SAFETY: `phys` is the physical device `sh.gpu.instance` enumerated; a pure query.
    let props = unsafe { sh.gpu.instance.get_physical_device_properties(sh.gpu.phys) };
    let (vendor, device, uuid) = (props.vendor_id, props.device_id, props.pipeline_cache_uuid);
    let leaf = file_name(vendor, device, &uuid);
    let mut path = String::new();
    if !dir.is_empty() {
        join_path(&mut path, dir, &leaf);
    }
    let mut file = if path.is_empty() { None } else { fs_os::read_file_bytes(&path, MAX_SEED_BYTES) };
    if let Some(bytes) = file.as_deref() {
        let verdict = check_file(bytes);
        if verdict != CacheVerdict::Whole {
            if let Some(tc) = Toolchain::get() {
                shaderc::discard(tc, &path, verdict);
            }
            file = None;
        }
    }
    // after the read, never before it: the file this driver answers for outlives any sweep
    if !dir.is_empty() {
        retire(dir, &leaf);
    }
    let seed = file.as_deref().and_then(|f| seed_of(f, vendor, device, &uuid)).unwrap_or(&[]);
    let ci = vk::PipelineCacheCreateInfo::default().initial_data(seed);
    // SAFETY: `ci` points at `seed`, live for the call; the device is live while `sh` is.
    match unsafe { sh.gpu.device.create_pipeline_cache(&ci, None) } {
        Ok(c) => {
            b.pipe.cache.cache = c;
            b.pipe.cache.seeded = !seed.is_empty();
            let line = if seed.is_empty() {
                format!("VkBackend: pipeline cache empty, saved to {path}")
            } else {
                format!("VkBackend: pipeline cache seeded with {} bytes from {path}", seed.len())
            };
            global_info(&line);
        }
        Err(_) => {
            // SAFETY: a default create info; the device is live while `sh` is.
            if let Ok(c) = unsafe { sh.gpu.device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None) } {
                b.pipe.cache.cache = c;
            }
            b.pipe.cache.seeded = false;
            global_info("VkBackend: the driver refused the saved pipeline cache -- starting empty");
        }
    }
    b.pipe.cache.path = path;
    b.pipe.cache.dirty = false;
}

/// Deletes the pipeline cache files in `dir` that this GPU wrote under a driver identity it no longer reports
/// (`cx_core` `is_superseded_pipeline` beside `mine`): no driver here can read them again, and each is a hundred
/// megabytes or so. Another GPU's file is left to the age sweep; one written inside the seven-day window stays. Every
/// deletion and every refusal is logged. Game thread, at open.
fn retire(dir: &str, mine: &str) {
    if !fs_os::is_dir(dir) {
        return;
    }
    let Some(entries) = fs_os::read_dir(dir) else {
        global_always(&format!("ShaderCache: the retired pipeline caches in {dir} were NOT swept -- the folder could not be listed"));
        return;
    };
    let now_ns = shaderc::now_unix_ns();
    let mut path = String::new();
    for entry in entries.iter().filter(|e| !e.is_dir && e.name.as_bytes().starts_with(PIPELINE_PREFIX)) {
        let age_secs = now_ns.saturating_sub(entry.mtime_ns) / 1_000_000_000;
        if !is_superseded_pipeline(entry.name.as_bytes(), mine.as_bytes(), age_secs) {
            continue;
        }
        path.clear();
        join_path(&mut path, dir, &entry.name);
        if let Err(code) = fs_os::remove_file(&path) {
            global_always(&format!("ShaderCache: the retired pipeline cache {} was NOT deleted -- OS error {code}", entry.name));
            continue;
        }
        global_always(&format!(
            "ShaderCache: dropped {} ({} MB) -- this GPU under a driver identity it no longer reports, so no driver here could read it again",
            entry.name,
            entry.size / (1024 * 1024)
        ));
    }
}

/// Merges `from` into `into`, saying so when it was slow or refused. Any thread. `into` is the caller's
/// alone for the call. Vulkan asks that of the destination only: builds may go on in `from`.
pub(crate) fn merge(sh: &Shared, into: vk::PipelineCache, from: &[vk::PipelineCache], what: &str) {
    let since = monotonic_ticks();
    // SAFETY: every cache is live while its owner holds it, and nothing else uses `into` (this function's contract).
    let r = unsafe { sh.gpu.device.merge_pipeline_caches(into, from) };
    let ms = vk_ticks_to_ms(monotonic_ticks().saturating_sub(since), tick_frequency());
    if let Err(e) = r {
        global_always(&format!("VkBackend: the driver refused to merge {what} ({e:?}) -- those pipelines are built again when next asked for"));
    } else if ms >= MERGE_SAID_MS {
        global_always(&format!("VkBackend: merged {what} in {ms:.0} ms"));
    }
}

/// [`merge`] of the caches a save takes in, then the finished batches' own destroyed.
fn fold(sh: &Shared, into: vk::PipelineCache, workers: vk::PipelineCache, batches: Vec<vk::PipelineCache>) {
    let mut from = batches.clone();
    if workers != vk::PipelineCache::null() {
        from.push(workers);
    }
    if !from.is_empty() {
        merge(sh, into, &from, "the workers' pipelines into the saved cache");
    }
    for c in batches {
        // SAFETY: a finished batch's cache is the save's alone, and its merge has returned.
        unsafe { sh.gpu.device.destroy_pipeline_cache(c, None) };
    }
}

/// Hands a save to a worker when a pipeline was made since the last one and no save or fill of the worker cache is in
/// flight; false when nothing is to be saved. Game thread, on the frame cadence.
pub(crate) fn save_begin(sh: &Shared, b: &mut Backend) -> Outcome<bool> {
    let (busy, failed) = {
        let mut book = sh.jobs.lock();
        (book.cache_busy(), core::mem::take(&mut book.save_failed))
    };
    let c = &mut b.pipe.cache;
    c.dirty |= failed;
    let go = vk_pipeline_cache_can_start_save(c.dirty, c.cache != vk::PipelineCache::null(), false, busy);
    if go != CACHE_SAVE_PROCEED || c.path.is_empty() {
        return Ok(false);
    }
    c.dirty = false;
    let l = &mut b.pipe.library;
    let workers = if core::mem::take(&mut l.worker_dirty) { l.worker_cache } else { vk::PipelineCache::null() };
    let job = SaveJob { cache: c.cache, path: c.path.clone(), workers, batches: core::mem::take(&mut c.batches) };
    // only the game thread queues a save or a fill, so the book is as idle as it was read
    sh.jobs.lock().save = Some(job);
    Ok(true)
}

/// Merges the workers' caches in and writes the handed-off save (worker): false when none was handed off. A save that
/// did not land says so and is retried at the next cadence.
pub(crate) fn save_run(sh: &Shared) -> Outcome<bool> {
    let job = {
        let mut book = sh.jobs.lock();
        let Some(job) = book.save.take() else { return Ok(false) };
        book.save_running = true;
        job
    };
    // the game thread builds without the main cache until `save_running` falls (`pipeline::main_cache`)
    fold(sh, job.cache, job.workers, job.batches);
    let ok = dump(sh, job.cache, &job.path);
    let mut book = sh.jobs.lock();
    book.save_running = false;
    if ok {
        Ok(true)
    } else {
        book.save_failed = true;
        Err(Refusal::Driver)
    }
}

/// Reads `cache` and writes it to `path` behind `cx_core`'s cache header, through a temporary beside it. True when
/// written, or when there is nothing to write (an empty or oversized cache: nothing to retry until another pipeline
/// lands). Any thread, while nothing merges into or destroys `cache`.
fn dump(sh: &Shared, cache: vk::PipelineCache, path: &str) -> bool {
    let device = &sh.gpu.device;
    let get = device.fp_v1_0().get_pipeline_cache_data;
    let mut n: usize = 0;
    // SAFETY: a size query (null data); `cache` is live and nothing else writes it meanwhile.
    let r = unsafe { get(device.handle(), cache, &mut n, core::ptr::null_mut()) };
    if r != vk::Result::SUCCESS || !vk_pipeline_cache_size_valid(n) {
        return true;
    }
    let mut buf: Vec<u8> = Vec::new();
    if buf.try_reserve_exact(CACHE_HEADER_BYTES + n).is_err() {
        return false;
    }
    buf.resize(CACHE_HEADER_BYTES + n, 0);
    // SAFETY: `buf` holds `n` bytes past the header for the driver to fill; `n` is updated to what it wrote.
    let r = unsafe { get(device.handle(), cache, &mut n, buf[CACHE_HEADER_BYTES..].as_mut_ptr().cast()) };
    if r != vk::Result::SUCCESS {
        return false;
    }
    buf.truncate(CACHE_HEADER_BYTES + n.min(buf.len() - CACHE_HEADER_BYTES));
    let header = encode_header((buf.len() - CACHE_HEADER_BYTES) as u64, content_hash(&buf[CACHE_HEADER_BYTES..]));
    buf[..CACHE_HEADER_BYTES].copy_from_slice(&header);
    let dir = parent_of(path);
    if (dir.is_empty() || fs_os::create_dir_all(dir)) && fs_os::write_file_atomic(path, &buf) {
        return true;
    }
    global_always(&format!(
        "VkBackend: the pipeline cache was NOT saved to {path}; the next session rebuilds its pipelines"
    ));
    false
}

/// The folder part of `path` (no trailing separator), empty for a bare leaf.
fn parent_of(path: &str) -> &str {
    let cut = path.rfind(|c: char| c == '/' || (cfg!(windows) && c == '\\'));
    cut.map_or("", |i| &path[..i])
}

/// Takes back what a save still queued was to merge, and drops it and a queued fill: [`close`] saves instead. Workers have
/// stopped; before the worker cache goes (`library::close`).
pub(crate) fn reclaim(sh: &Shared, b: &mut Backend) {
    let (job, failed) = {
        let mut book = sh.jobs.lock();
        book.seed = None;
        book.seeding = false;
        book.save_running = false;
        (book.save.take(), core::mem::take(&mut book.save_failed))
    };
    b.pipe.cache.dirty |= failed || job.is_some();
    if let Some(job) = job {
        b.pipe.library.worker_dirty |= job.workers != vk::PipelineCache::null();
        b.pipe.cache.batches.extend(job.batches);
    }
}

/// Saves the cache when changed, on this thread, and destroys it. Workers have stopped and [`reclaim`] has run.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let c = &mut b.pipe.cache;
    let has = c.cache != vk::PipelineCache::null();
    // a batch is only kept beside a main cache
    fold(sh, c.cache, vk::PipelineCache::null(), core::mem::take(&mut c.batches));
    if vk_pipeline_cache_can_start_save(c.dirty, has, true, false) == CACHE_SAVE_PROCEED && !c.path.is_empty() {
        c.dirty = false;
        if !dump(sh, c.cache, &c.path) {
            c.dirty = true;
        }
    }
    if has {
        // SAFETY: the cache is live and no worker runs; every pipeline built through it no longer needs it.
        unsafe { sh.gpu.device.destroy_pipeline_cache(c.cache, None) };
    }
    *c = Cache::new();
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: [u8; 16] = [0xAB, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0xFF];

    fn vk_blob(vendor: u32, device: u32, uuid: &[u8; 16]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&32u32.to_le_bytes());
        v.extend_from_slice(&1u32.to_le_bytes());
        v.extend_from_slice(&vendor.to_le_bytes());
        v.extend_from_slice(&device.to_le_bytes());
        v.extend_from_slice(uuid);
        v.extend_from_slice(&[7u8; 40]);
        v
    }

    fn framed(payload: &[u8]) -> Vec<u8> {
        let mut f = encode_header(payload.len() as u64, content_hash(payload)).to_vec();
        f.extend_from_slice(payload);
        f
    }

    #[test]
    fn the_file_name_carries_the_driver_identity() {
        assert_eq!(file_name(0x10de, 0x2684, &UUID), "vk-pipelines-10de-2684-AB0102030405060708090A0B0C0D0EFF.bin");
    }

    #[test]
    fn only_a_whole_file_for_this_driver_seeds() {
        let blob = vk_blob(0x10de, 0x2684, &UUID);
        let file = framed(&blob);
        assert_eq!(seed_of(&file, 0x10de, 0x2684, &UUID), Some(&blob[..]));
        assert_eq!(seed_of(&file, 0x1002, 0x2684, &UUID), None);
        let mut other = UUID;
        other[3] ^= 1;
        assert_eq!(seed_of(&file, 0x10de, 0x2684, &other), None);
        let mut torn = file.clone();
        torn.truncate(torn.len() - 1);
        assert_eq!(seed_of(&torn, 0x10de, 0x2684, &UUID), None);
        let mut flipped = file;
        let last = flipped.len() - 1;
        flipped[last] ^= 0x55;
        assert_eq!(seed_of(&flipped, 0x10de, 0x2684, &UUID), None);
        assert_eq!(seed_of(&[], 0x10de, 0x2684, &UUID), None);
    }

    #[test]
    fn the_parent_is_the_folder_part() {
        assert_eq!(parent_of("a/b/c.bin"), "a/b");
        assert_eq!(parent_of("c.bin"), "");
    }
}
