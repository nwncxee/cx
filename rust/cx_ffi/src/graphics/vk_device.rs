//! C ABI of the Rust Vulkan backend (`cx_vk`): every `cxrs_vk_*` export the C# shim calls. Each export checks
//! its pointers and lengths and forwards to the `cx_vk::api` function of the same name (without the prefix);
//! no logic lives here.
//!
//! # Conventions
//!
//! - **Device**: an opaque `*mut Device` from [`cxrs_vk_dev_create`], freed only by [`cxrs_vk_dev_destroy`].
//!   A null device refuses ([`Refusal::BadArg`] / the default answer).
//! - **Status** (`u8`): 0 ok, else a [`Refusal`] code (1 off-thread, 2 re-entered, 3 closing, 4 device lost,
//!   5 stale id, 6 bad argument, 7 unsupported, 8 no room, 9 driver, 10 not yet).
//! - **Creates** return the new id as `u32`, 0 when refused; the reason is `cxrs_vk_dev_last_fault`.
//! - **Queries** return the value, or 0/false when refused (the refusal is recorded as the last refusal).
//!   Multi-field answers go through out-pointers (Win64 ABI) and return a status.
//! - **Bytes in**: `(ptr, len)`; `len` 0 accepts a null `ptr`. Typed arrays must be aligned.
//! - **Strings in**: UTF-8 `(ptr, len)`, no NUL needed; invalid UTF-8 refuses with `BadArg`.
//! - **Strings out**: `(buf, cap)`; copies what fits (cut at a char boundary, no NUL) and returns (or writes to
//!   `out_len`) the full length, so the caller retries with a bigger buffer when it was cut. A cut text fills
//!   the buffer, padding the bytes a whole char did not fit into with spaces, so `min(length, cap)` bytes are
//!   always valid UTF-8. `cap` 0 with a null `buf` asks for the length.
//! - **Bools** are `u8` (0 false, anything else true).
//!
//! # Thread contract (per export, in its doc as **Thread:**)
//!
//! - **game**: only the thread that created the device; another thread is refused (status 1) and counted;
//!   calling back in from inside a call (re-entry) is refused (status 2). After
//!   `cxrs_vk_dev_close` these refuse with status 3.
//! - **game, closed ok**: as game, but also answers after close (drains, fault queries).
//! - **any**: any thread at any time between create and destroy; reads immutable device state.
//! - **worker**: any thread; registers itself so close waits for it, and refuses with status 3 once close
//!   began. The shim must not start a worker call after `cxrs_vk_dev_destroy` began (the pointer is freed);
//!   calls already inside finish before destroy frees anything.
//! - **static**: no device; any thread.
//!
//! # WhenDone tokens
//!
//! `cxrs_vk_exec_submit`, `cxrs_vk_exec_hold_for_present`, `cxrs_vk_exec_hold_or_append` and
//! `cxrs_vk_exec_when_passed` write `*out_taken`. 1: Rust owns every token passed and hands each back
//! exactly once through `cxrs_vk_exec_when_done_drain` (`ran` 1 when the GPU finished the submit, 0 when it
//! was refused, the device was lost, or the device closed first), whatever the status. 0 (a bad pointer, an
//! off-thread or re-entered call): no token was taken, the shim completes them itself as never-ran. After
//! `cxrs_vk_dev_close`, one more drain delivers every token still owed; `cxrs_vk_dev_destroy` reports any the
//! shim never drained.
//!
//! # No-room protocol
//!
//! `cxrs_vk_buf_create`/`cxrs_vk_img_create` refuse with `NoRoom` (status 8 via last refusal) and record the
//! bytes wanted (`cxrs_vk_res_evict_wanted`). The shim evicts with `cxrs_vk_img_destroy_now` and retries;
//! when nothing more can be evicted it retries once with `last_try` 1, which may place the resource in
//! system RAM. Rust never calls back to evict.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::mem::size_of;

use cx_vk::api;
use cx_vk::error::{LineBuf, Outcome, Refusal, TextOut};
use cx_vk::toolchain::shaderc::CompileResult;
use cx_vk::toolchain::vma::VirtualBlock;
use cx_vk::types::{
    BindlessHandle, BufferDescFfi, BufferId, DeviceCaps, DeviceFeatures, DeviceLocalFfi, Format, ImageDescFfi,
    ImageId, ImageUse, LargestHeapFfi, LatencyTake, NamedEntry, NativeWindow, OpCostFfi, OpenParams,
    PipelineDescFfi, PipelineId, SamplerDescFfi, SamplerId, ShaderId, ShaderKind, SpirvBlob, StageSource,
    SubmitList, SubmitPhaseTicks, TranslateMs, UploadTotals, VertexAttribFfi, WaitMs, WhenDoneDone,
};
use cx_vk::Device;

use crate::ranges_disjoint;

const OK: u8 = 0;
const BAD: u8 = Refusal::BadArg.code();

// ---- argument helpers ----

/// The device behind `p`, or `None` for null or misaligned.
///
/// # Safety
/// A non-null `p` came from `cxrs_vk_dev_create` and was not destroyed.
#[inline]
unsafe fn dev_ref<'a>(p: *const Device) -> Option<&'a Device> {
    if p.is_null() || !p.is_aligned() { None } else { Some(unsafe { &*p }) }
}

/// A typed array in: `len` 0 accepts null; else non-null, aligned, and no size overflow.
///
/// # Safety
/// When accepted, `ptr` is valid for reads of `len` elements for `'a`.
#[inline]
unsafe fn slice_in<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

/// A typed array out, as [`slice_in`].
///
/// # Safety
/// When accepted, `ptr` is valid for writes of `len` elements for `'a` and aliases nothing else passed.
#[inline]
unsafe fn slice_out<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

/// UTF-8 in; `None` for a bad pointer or invalid UTF-8.
///
/// # Safety
/// As [`slice_in`].
#[inline]
unsafe fn str_in<'a>(ptr: *const u8, len: usize) -> Option<&'a str> {
    core::str::from_utf8(unsafe { slice_in(ptr, len) }?).ok()
}

/// A single value out: non-null and aligned.
#[inline]
fn out_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

/// Writes `v` through a checked out-pointer.
///
/// # Safety
/// `out` passed [`out_ok`] and is valid for a write.
#[inline]
unsafe fn give<T>(out: *mut T, r: Outcome<T>) -> u8 {
    match r {
        Ok(v) => {
            unsafe { out.write(v) };
            OK
        }
        Err(k) => k.code(),
    }
}

/// The status of an action.
#[inline]
fn status(r: Outcome<()>) -> u8 {
    match r {
        Ok(()) => OK,
        Err(k) => k.code(),
    }
}

/// Runs `f` with a text sink over `(buf, cap)`; `None` when `buf` is null with `cap` non-zero. Writes the
/// full length to `out_len` when it is non-null.
///
/// # Safety
/// `buf` is valid for writes of `cap` bytes; `out_len` is null or valid for a write.
#[inline]
unsafe fn text<R>(buf: *mut u8, cap: usize, out_len: *mut usize, f: impl FnOnce(&mut TextOut<'_>) -> R) -> Option<R> {
    let bytes = unsafe { slice_out(buf, cap) }?;
    let mut t = TextOut::new(bytes);
    let r = f(&mut t);
    if out_len.is_aligned() && !out_len.is_null() {
        unsafe { out_len.write(t.total()) };
    }
    Some(r)
}

/// As [`text`], answering the full length (0 for a bad buffer).
///
/// # Safety
/// As [`text`].
#[inline]
unsafe fn text_total(buf: *mut u8, cap: usize, f: impl FnOnce(&mut TextOut<'_>)) -> usize {
    let mut n = 0usize;
    let _ = unsafe { text(buf, cap, &mut n, f) };
    n
}

/// An id or 0.
#[inline]
fn id_or_zero<T>(r: Outcome<T>, raw: impl FnOnce(T) -> u32) -> u32 {
    r.map_or(0, raw)
}

macro_rules! dev_or {
    ($p:expr, $ret:expr) => {
        match unsafe { dev_ref($p) } {
            Some(d) => d,
            None => return $ret,
        }
    };
}

// ====================================================================================================
// Toolchain
// ====================================================================================================

/// Loads the toolchain from the install folder (UTF-8). Returns 1 when the Vulkan loader, shaderc and VMA all
/// loaded; `cxrs_vk_tc_refusal` says why not. **Thread:** game, once, before any device.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_init(folder: *const u8, folder_len: usize) -> u8 {
    let Some(folder) = (unsafe { str_in(folder, folder_len) }) else { return 0 };
    api::tc_init(folder) as u8
}

/// Is the Vulkan loader loaded? **Thread:** static.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_tc_has_loader() -> u8 {
    api::tc_has_loader() as u8
}

/// Why a toolchain library was refused. **Thread:** static.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_refusal(buf: *mut u8, cap: usize) -> usize {
    unsafe { text_total(buf, cap, api::tc_refusal) }
}

/// Compiles one GLSL stage (`kind`: `ShaderKind`); `notify` 0 is the background variant. With `notify` 1 a
/// stage no cache holds comes back uncompiled with `cxrs_vk_tc_result_notice` 1: the shim puts its "compiling
/// shaders" notice up and calls again with `notify` 0. Returns a result the caller frees with
/// `cxrs_vk_tc_result_free`, or null for a bad argument. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_compile(
    source: *const u8,
    source_len: usize,
    name: *const u8,
    name_len: usize,
    kind: u8,
    notify: u8,
) -> *mut CompileResult {
    let (Some(source), Some(name), Some(kind)) =
        (unsafe { str_in(source, source_len) }, unsafe { str_in(name, name_len) }, ShaderKind::from_u8(kind))
    else {
        return core::ptr::null_mut();
    };
    Box::into_raw(api::tc_compile(source, name, kind, notify != 0))
}

/// The cached module for this source and kind without compiling, or null on a miss or bad argument; freed
/// with `cxrs_vk_tc_result_free`. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_try_cached(source: *const u8, source_len: usize, kind: u8) -> *mut CompileResult {
    let (Some(source), Some(kind)) = (unsafe { str_in(source, source_len) }, ShaderKind::from_u8(kind)) else {
        return core::ptr::null_mut();
    };
    api::tc_try_cached(source, kind).map_or(core::ptr::null_mut(), Box::into_raw)
}

/// The result's SPIR-V (borrowed until `cxrs_vk_tc_result_free`); length to `out_len`, 0 when refused.
/// **Thread:** any (one thread per result).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_result_spirv(r: *const CompileResult, out_len: *mut usize) -> *const u8 {
    if r.is_null() || !r.is_aligned() || !out_ok(out_len) {
        return core::ptr::null();
    }
    let r = unsafe { &*r };
    unsafe { out_len.write(r.spirv.len()) };
    r.spirv.as_ptr()
}

/// The result's error text (empty on success). **Thread:** any (one thread per result).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_result_error(r: *const CompileResult, buf: *mut u8, cap: usize) -> usize {
    if r.is_null() || !r.is_aligned() {
        return 0;
    }
    let r = unsafe { &*r };
    unsafe {
        text_total(buf, cap, |t| {
            let _ = core::fmt::Write::write_str(t, &r.error);
        })
    }
}

/// 1 when the compile stopped short so the shim could put its notice up first (see `cxrs_vk_tc_compile`).
/// **Thread:** any (one thread per result).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_result_notice(r: *const CompileResult) -> u8 {
    if r.is_null() || !r.is_aligned() {
        return 0;
    }
    u8::from(unsafe { &*r }.notice_owed)
}

/// Frees a compile result (null is ignored). **Thread:** any (once per result).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_result_free(r: *mut CompileResult) {
    if !r.is_null() && r.is_aligned() {
        drop(unsafe { Box::from_raw(r) });
    }
}

/// Precompiles a batch of stages into the resident cache; entries with a bad pointer, invalid UTF-8 or an
/// unknown kind are skipped. Returns how many were compiled fresh. **Thread:** any (the shim's worker).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_precompile(stages: *const StageSource, n: usize) -> u32 {
    let Some(stages) = (unsafe { slice_in(stages, n) }) else { return 0 };
    let mut batch = Vec::with_capacity(stages.len());
    for s in stages {
        if let (Some(src), Some(name), Some(kind)) =
            (unsafe { str_in(s.source, s.source_len) }, unsafe { str_in(s.name, s.name_len) }, ShaderKind::from_u8(s.kind))
        {
            batch.push((src, name, kind));
        }
    }
    api::tc_precompile(&batch)
}

/// Marks in `out_missed` (`n` bytes, 1 = will compile) which stages `cxrs_vk_tc_precompile` would compile,
/// making disk hits resident; returns how many. Entries with a bad pointer, invalid UTF-8 or an unknown kind are
/// marked 0. Returns 0 and writes nothing for a bad array. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_precompile_misses(stages: *const StageSource, n: usize, out_missed: *mut u8) -> u32 {
    let (Some(stages), Some(out)) = (unsafe { slice_in(stages, n) }, unsafe { slice_out(out_missed, n) }) else {
        return 0;
    };
    let mut batch = Vec::with_capacity(stages.len());
    for s in stages {
        match (unsafe { str_in(s.source, s.source_len) }, unsafe { str_in(s.name, s.name_len) }, ShaderKind::from_u8(s.kind)) {
            (Some(src), Some(name), Some(kind)) => batch.push((src, name, kind)),
            // An empty source is never marked: it keeps the flags lined up with the shim's array.
            _ => batch.push(("", "", ShaderKind::Compute)),
        }
    }
    let mut missed = alloc::vec![false; batch.len()];
    let count = api::tc_precompile_misses(&batch, &mut missed);
    for (o, m) in out.iter_mut().zip(missed) {
        *o = u8::from(m);
    }
    count
}

/// Names the SPIR-V cache folder (UTF-8; the shim's `ShaderCache.Dir`) and sweeps it of stale modules once when it
/// changes. Returns 1 when set; 0 before `cxrs_vk_tc_init` or for a bad argument. **Thread:** any; the shim
/// calls it after `cxrs_vk_tc_init`, before the first compile.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_set_cache_dir(dir: *const u8, dir_len: usize) -> u8 {
    let Some(dir) = (unsafe { str_in(dir, dir_len) }) else { return 0 };
    u8::from(api::tc_set_cache_dir(dir))
}

/// Moves the damaged-cache-file names not yet reported into `(buf, cap)`, one per line; returns the bytes
/// written, 0 when none is left (the shim asks until 0). **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_take_cache_damage(buf: *mut u8, cap: usize) -> usize {
    unsafe { slice_out(buf, cap) }.map_or(0, api::tc_take_cache_damage)
}

/// Notices owed by compiles inside Rust that ran shaderc without asking first, cleared by the read; the shim
/// shows its notice when non-zero. **Thread:** any.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_tc_take_notices() -> u32 {
    api::tc_take_notices()
}

/// The on-disk path of this stage's cached module (empty when no folder is set or for a bad argument); returns
/// the full length. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_cache_path(source: *const u8, source_len: usize, kind: u8, buf: *mut u8, cap: usize) -> usize {
    let (Some(source), Some(kind)) = (unsafe { str_in(source, source_len) }, ShaderKind::from_u8(kind)) else {
        return 0;
    };
    unsafe { text_total(buf, cap, |t| api::tc_cache_path(source, kind, t)) }
}

/// Stages shaderc compiled fresh since start. **Thread:** static.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_tc_fresh_compiles() -> u32 {
    api::tc_fresh_compiles()
}

/// A VMA virtual block over `size` units, or null. Needs only `cxrs_vk_tc_init`, no device. **Thread:** any;
/// one thread at a time per block.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_tc_vblock_create(size: u64) -> *mut VirtualBlock {
    api::tc_vblock_create(size).map_or(core::ptr::null_mut(), Box::into_raw)
}

/// Places `size` units at `align`; writes the handle (non-zero) and offset. Returns 1 when placed.
/// **Thread:** the block's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_vblock_alloc(
    block: *mut VirtualBlock,
    size: u64,
    align: u64,
    min_memory: u8,
    out_handle: *mut u64,
    out_offset: *mut u64,
) -> u8 {
    if block.is_null() || !block.is_aligned() || !out_ok(out_handle) || !out_ok(out_offset) {
        return 0;
    }
    match api::tc_vblock_alloc(unsafe { &mut *block }, size, align, min_memory != 0) {
        Some((h, off)) => {
            unsafe {
                out_handle.write(h);
                out_offset.write(off);
            }
            1
        }
        None => 0,
    }
}

/// Gives a placement back (handle 0 is ignored). **Thread:** the block's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_vblock_free(block: *mut VirtualBlock, handle: u64) {
    if !block.is_null() && block.is_aligned() {
        api::tc_vblock_free(unsafe { &mut *block }, handle);
    }
}

/// Units the live placements occupy. **Thread:** the block's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_vblock_used(block: *const VirtualBlock) -> u64 {
    if block.is_null() || !block.is_aligned() {
        return 0;
    }
    api::tc_vblock_used(unsafe { &*block })
}

/// Destroys a block (null is ignored). **Thread:** the block's, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_tc_vblock_destroy(block: *mut VirtualBlock) {
    if !block.is_null() && block.is_aligned() {
        api::tc_vblock_destroy(unsafe { Box::from_raw(block) });
    }
}

// ====================================================================================================
// Device
// ====================================================================================================

/// Opens the device. On success writes the device to `*out_dev` and returns 0; otherwise writes the reason
/// into `(why, why_cap)` (full length to `why_len`, nullable) and returns the refusal. The calling thread
/// becomes the device's game thread. **Thread:** game (by definition).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_create(
    params: *const OpenParams,
    out_dev: *mut *mut Device,
    why: *mut u8,
    why_cap: usize,
    why_len: *mut usize,
) -> u8 {
    if params.is_null() || !params.is_aligned() || !out_ok(out_dev) {
        return BAD;
    }
    let params = unsafe { &*params };
    // The pipeline-cache folder is read again inside the open (`OpenParams::pipeline_dir`); checked here.
    if unsafe { str_in(params.pipeline_dir, params.pipeline_dir_len) }.is_none() {
        return BAD;
    }
    let mut reason = LineBuf::new();
    match api::dev_create(params, &mut reason) {
        Ok(dev) => {
            unsafe { out_dev.write(Box::into_raw(dev)) };
            OK
        }
        Err(k) => {
            let _ = unsafe {
                text(why, why_cap, why_len, |t| {
                    let _ = core::fmt::Write::write_str(t, reason.as_str());
                })
            };
            k.code()
        }
    }
}

/// Probes for a device that can run the backend, without making one: 0 when one can, else the refusal with its
/// reason in `(why, why_cap)` (full length to `why_len`, nullable). Records the probed vendor, device and driver
/// that `cxrs_vk_dev_probed_*` read. **Thread:** game, before `cxrs_vk_dev_create` (it runs a throwaway
/// instance).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_probe(why: *mut u8, why_cap: usize, why_len: *mut usize) -> u8 {
    let mut reason = LineBuf::new();
    match api::dev_probe(&mut reason) {
        Ok(()) => {
            if out_ok(why_len) {
                unsafe { why_len.write(0) };
            }
            OK
        }
        Err(k) => {
            let _ = unsafe {
                text(why, why_cap, why_len, |t| {
                    let _ = core::fmt::Write::write_str(t, reason.as_str());
                })
            };
            k.code()
        }
    }
}

/// Stops the device: refuses new worker calls and waits for running ones, waits for the GPU, completes every
/// WhenDone token, tears the slices down. Idempotent. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_close(dev: *const Device) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::dev_close(d))
}

/// Frees the device (closing it first if needed) and writes how many WhenDone tokens were never drained
/// (nullable). On a refusal (another thread) the device is NOT freed and stays valid. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_destroy(dev: *mut Device, out_undrained: *mut u32) -> u8 {
    let d = dev_or!(dev, BAD);
    // Closing through the shared reference first is what refuses another thread or a re-entered call: only a
    // call that may free the device takes it back as a `Box`, so no `Box` exists while others may hold `&Device`.
    if let Err(k) = api::dev_close(d) {
        return k.code();
    }
    cx_alloy::leave_device();
    match api::dev_destroy(unsafe { Box::from_raw(dev) }) {
        Ok(n) => {
            // The passes hold ids on the device just freed, keyed by its address, which a later device may reuse.
            cx_alloy::forget_device(dev as usize);
            if out_ok(out_undrained) {
                unsafe { out_undrained.write(n) };
            }
            OK
        }
        Err((still, k)) => {
            // Ownership stays with the shim: the same pointer, not freed.
            let _ = Box::into_raw(still);
            k.code()
        }
    }
}

/// The probed GPU vendor's name. **Thread:** static.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_probed_vendor(buf: *mut u8, cap: usize) -> usize {
    unsafe { text_total(buf, cap, api::dev_probed_vendor) }
}

/// The probed GPU's name. **Thread:** static.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_probed_device(buf: *mut u8, cap: usize) -> usize {
    unsafe { text_total(buf, cap, api::dev_probed_device) }
}

/// The probed driver summary. **Thread:** static.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_probed_driver(buf: *mut u8, cap: usize) -> usize {
    unsafe { text_total(buf, cap, api::dev_probed_driver) }
}

/// The device limits. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_caps(dev: *const Device, out: *mut DeviceCaps) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out) {
        return BAD;
    }
    unsafe { give(out, Ok(api::dev_caps(d))) }
}

/// The device features. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_features(dev: *const Device, out: *mut DeviceFeatures) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out) {
        return BAD;
    }
    unsafe { give(out, Ok(api::dev_features(d))) }
}

/// The bindless texture array's seat count (0: no device). **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_bindless_cap(dev: *const Device) -> u32 {
    let d = dev_or!(dev, 0);
    api::dev_bindless_cap(d)
}

/// Does the physical device offer extension `name` (bytes, no NUL)? **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_offers(dev: *const Device, name: *const u8, name_len: usize) -> u8 {
    let d = dev_or!(dev, 0);
    let Some(name) = (unsafe { slice_in(name, name_len) }) else { return 0 };
    api::dev_offers(d, name) as u8
}

/// Why mesh shaders are off: returns 1 and writes the reason when they are off. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_mesh_refusal(dev: *const Device, buf: *mut u8, cap: usize, out_len: *mut usize) -> u8 {
    let d = dev_or!(dev, 0);
    unsafe { text(buf, cap, out_len, |t| api::dev_mesh_refusal(d, t)) }.and_then(Result::ok).unwrap_or(false) as u8
}

/// Refusals so far. **Thread:** game, closed ok.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_faults(dev: *const Device) -> u64 {
    let d = dev_or!(dev, 0);
    api::dev_faults(d).unwrap_or(0)
}

/// The last logged refusal's text. **Thread:** game, closed ok.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_last_fault(dev: *const Device, buf: *mut u8, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    unsafe {
        text_total(buf, cap, |t| {
            let _ = api::dev_last_fault(d, t);
        })
    }
}

/// Was the last refusal for want of memory? **Thread:** game, closed ok.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_last_refusal_was_room(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::dev_last_refusal_was_room(d).unwrap_or(false) as u8
}

/// The last GPU breadcrumb's name ("(none)" once close began). **Thread:** worker.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_last_gpu_crumb(dev: *const Device, buf: *mut u8, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    unsafe { text_total(buf, cap, |t| api::dev_last_gpu_crumb(d, t)) }
}

/// The feature line. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_feature_line(dev: *const Device, buf: *mut u8, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    unsafe {
        text_total(buf, cap, |t| {
            let _ = api::dev_feature_line(d, t);
        })
    }
}

/// Raises (1) or lifts (0) the load hold: under it, passes that would build a pipeline mid-frame draw without
/// it. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_set_under_hold(dev: *const Device, on: u8) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::dev_set_under_hold(d, on != 0))
}

/// The paths this device runs, for the GPU info line (dynamic blend, pipeline libraries, device fault, queues,
/// fp16), each on, off or unavailable as the knobs it was opened with left it; returns the full length.
/// **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_active_path(dev: *const Device, buf: *mut u8, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    unsafe {
        text_total(buf, cap, |t| {
            let _ = api::dev_active_path(d, t);
        })
    }
}

/// Is a frame held? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_under_hold(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::dev_under_hold(d).unwrap_or(false) as u8
}

/// The pipeline period line (links since the last call). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_pipeline_period(dev: *const Device, buf: *mut u8, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    unsafe {
        text_total(buf, cap, |t| {
            let _ = api::dev_pipeline_period(d, t);
        })
    }
}

/// Ends the alias frame. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_dev_end_alias_frame(dev: *const Device) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::dev_end_alias_frame(d))
}

// ====================================================================================================
// Buffers
// ====================================================================================================

/// Creates a buffer; 0 when refused (`NoRoom`: see the no-room protocol). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_buf_create(
    dev: *const Device,
    desc: *const BufferDescFfi,
    label: *const u8,
    label_len: usize,
    last_try: u8,
) -> u32 {
    let d = dev_or!(dev, 0);
    let (Some(desc), Some(label)) = (unsafe { slice_in(desc, 1) }, unsafe { str_in(label, label_len) }) else {
        return 0;
    };
    id_or_zero(api::buf_create(d, &desc[0], label, last_try != 0), |id| id.0)
}

/// Destroys a buffer. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_buf_destroy(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::buf_destroy(d, BufferId(id)))
}

/// The buffer's Vulkan handle as an opaque key, for `cxrs_vk_buf_alive` after the id is gone; 0 for a stale id
/// or a refused call. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_buf_key(dev: *const Device, id: u32) -> u64 {
    let d = dev_or!(dev, 0);
    api::buf_key(d, BufferId(id)).unwrap_or(0)
}

/// Does the buffer with key `key` still hold memory: live, or destroyed but waiting on the GPU to retire it?
/// 0 also on a refused call. A self-check oracle: a key's handle can be reused by a buffer made after the old one
/// retired. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_buf_alive(dev: *const Device, key: u64) -> u8 {
    let d = dev_or!(dev, 0);
    u8::from(api::buf_alive(d, key).unwrap_or(false))
}

/// Uploads bytes into a buffer at `offset`. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_buf_upload(dev: *const Device, id: u32, offset: i64, bytes: *const u8, len: usize) -> u8 {
    let d = dev_or!(dev, BAD);
    let Some(bytes) = (unsafe { slice_in(bytes, len) }) else { return BAD };
    status(api::buf_upload(d, BufferId(id), offset, bytes))
}

/// Reads a host-visible buffer from `offset` into `dst`. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_buf_read_mapped(dev: *const Device, id: u32, offset: i64, dst: *mut u8, len: usize) -> u8 {
    let d = dev_or!(dev, BAD);
    let Some(dst) = (unsafe { slice_out(dst, len) }) else { return BAD };
    status(api::buf_read_mapped(d, BufferId(id), offset, dst))
}

/// Is the buffer in system RAM? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_buf_in_system_ram(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, 0);
    api::buf_in_system_ram(d, BufferId(id)).unwrap_or(false) as u8
}

// ====================================================================================================
// Images
// ====================================================================================================

/// Creates an image, in alias group `alias` when non-empty; 0 when refused (`NoRoom`: see the no-room
/// protocol). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_create(
    dev: *const Device,
    desc: *const ImageDescFfi,
    label: *const u8,
    label_len: usize,
    alias: *const u8,
    alias_len: usize,
    last_try: u8,
) -> u32 {
    let d = dev_or!(dev, 0);
    let (Some(desc), Some(label), Some(alias)) =
        (unsafe { slice_in(desc, 1) }, unsafe { str_in(label, label_len) }, unsafe { str_in(alias, alias_len) })
    else {
        return 0;
    };
    id_or_zero(api::img_create(d, &desc[0], label, alias, last_try != 0), |id| id.0)
}

/// Destroys an image behind its last use. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_destroy(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::img_destroy(d, ImageId(id)))
}

/// Destroys an image and frees bindless slot `handle` now (eviction; waits for its last use). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_destroy_now(dev: *const Device, id: u32, handle: u64) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::img_destroy_now(d, ImageId(id), BindlessHandle(handle)))
}

/// The image's descriptor, its label into `(label, label_cap)` and its alias group's name into
/// `(alias, alias_cap)` (empty for an image with its own memory), each full length to its `*_len` (nullable),
/// and 1 to `out_aliased` for an alias-group member. The four outputs must not overlap. **Thread:** game.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_desc(
    dev: *const Device,
    id: u32,
    out: *mut ImageDescFfi,
    label: *mut u8,
    label_cap: usize,
    label_len: *mut usize,
    alias: *mut u8,
    alias_cap: usize,
    alias_len: *mut usize,
    out_aliased: *mut u8,
) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out)
        || !out_ok(out_aliased)
        || !ranges_disjoint(label, label_cap, alias, alias_cap)
        || !ranges_disjoint(out, 1, label, label_cap)
        || !ranges_disjoint(out, 1, alias, alias_cap)
    {
        return BAD;
    }
    let (Some(lb), Some(ab)) = (unsafe { slice_out(label, label_cap) }, unsafe { slice_out(alias, alias_cap) }) else {
        return BAD;
    };
    let (mut lt, mut at) = (TextOut::new(lb), TextOut::new(ab));
    let r = api::img_desc(d, ImageId(id), &mut lt, &mut at);
    for (p, n) in [(label_len, lt.total()), (alias_len, at.total())] {
        if out_ok(p) {
            unsafe { p.write(n) };
        }
    }
    match r {
        Ok((desc, aliased)) => {
            unsafe {
                out.write(desc);
                out_aliased.write(u8::from(aliased));
            }
            OK
        }
        Err(k) => k.code(),
    }
}

/// Uploads one whole mip of one layer. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_upload(
    dev: *const Device,
    id: u32,
    mip: i32,
    layer: i32,
    bytes: *const u8,
    len: usize,
) -> u8 {
    let d = dev_or!(dev, BAD);
    let Some(bytes) = (unsafe { slice_in(bytes, len) }) else { return BAD };
    status(api::img_upload(d, ImageId(id), mip, layer, bytes))
}

/// Uploads a rectangle (`x, y, w, h`) of mip 0 with rows `row_texels` long. **Thread:** game.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_upload_region(
    dev: *const Device,
    id: u32,
    layer: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    row_texels: i32,
    bytes: *const u8,
    len: usize,
) -> u8 {
    let d = dev_or!(dev, BAD);
    let Some(bytes) = (unsafe { slice_in(bytes, len) }) else { return BAD };
    status(api::img_upload_region(d, ImageId(id), layer, [x, y, w, h], row_texels, bytes))
}

/// Generates mips 1.. from mip 0. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_generate_mips(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::img_generate_mips(d, ImageId(id)))
}

/// Can format `fmt` NOT serve use bits `usage` on this device? `unneeded` is the `VkFormatFeatureFlags` the
/// image asks of no format though its use stands for them. Returns 1 and writes why when it cannot.
/// **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_format_missing(
    dev: *const Device,
    fmt: u8,
    usage: u16,
    unneeded: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> u8 {
    let d = dev_or!(dev, 1);
    let (Some(fmt), Some(usage)) = (Format::from_u8(fmt), ImageUse::from_bits(usage)) else { return 1 };
    unsafe { text(buf, cap, out_len, |t| api::img_format_missing(d, fmt, usage, unneeded, t)) }.unwrap_or(true) as u8
}

/// Is the image in system RAM? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_in_system_ram(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, 0);
    api::img_in_system_ram(d, ImageId(id)).unwrap_or(false) as u8
}

/// How often the image moved between VRAM and system RAM. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_moves(dev: *const Device, id: u32) -> i32 {
    let d = dev_or!(dev, 0);
    api::img_moves(d, ImageId(id)).unwrap_or(0)
}

/// The height to flip rows at (0: no flip). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_flip_height(dev: *const Device, id: u32) -> i32 {
    let d = dev_or!(dev, 0);
    api::img_flip_height(d, ImageId(id)).unwrap_or(0)
}

/// A bindless slot for image + sampler; 0 when refused. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_bindless(dev: *const Device, image: u32, sampler: u32) -> u64 {
    let d = dev_or!(dev, 0);
    api::img_bindless(d, ImageId(image), SamplerId(sampler)).map_or(0, |h| h.0)
}

/// Frees a bindless slot behind its last use. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_img_unbind(dev: *const Device, handle: u64) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::img_unbind(d, BindlessHandle(handle)))
}

// ====================================================================================================
// Samplers, shaders, vertex layouts
// ====================================================================================================

/// Creates a sampler; 0 when refused. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_smp_create(dev: *const Device, desc: *const SamplerDescFfi) -> u32 {
    let d = dev_or!(dev, 0);
    let Some(desc) = (unsafe { slice_in(desc, 1) }) else { return 0 };
    id_or_zero(api::smp_create(d, &desc[0]), |id| id.0)
}

/// Destroys a sampler. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_smp_destroy(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::smp_destroy(d, SamplerId(id)))
}

/// Creates a shader from SPIR-V; 0 when refused. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_shd_create_spirv(
    dev: *const Device,
    spirv: *const u8,
    spirv_len: usize,
    kind: u8,
    label: *const u8,
    label_len: usize,
) -> u32 {
    let d = dev_or!(dev, 0);
    let (Some(spirv), Some(kind), Some(label)) =
        (unsafe { slice_in(spirv, spirv_len) }, ShaderKind::from_u8(kind), unsafe { str_in(label, label_len) })
    else {
        return 0;
    };
    id_or_zero(api::shd_create_spirv(d, spirv, kind, label), |id| id.0)
}

/// Destroys a shader. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_shd_destroy(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::shd_destroy(d, ShaderId(id)))
}

/// Shaders alive. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_shd_live(dev: *const Device) -> usize {
    let d = dev_or!(dev, 0);
    api::shd_live(d).unwrap_or(0)
}

/// Creates a vertex layout: one per-vertex stream of `stride` bytes. 0 when refused (0 is also the
/// attribute-less layout, so check the last refusal when `n` > 0). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_vtx_create(dev: *const Device, stride: i32, attribs: *const VertexAttribFfi, n: usize) -> u32 {
    let d = dev_or!(dev, 0);
    let Some(attribs) = (unsafe { slice_in(attribs, n) }) else { return 0 };
    id_or_zero(api::vtx_create(d, stride, attribs), |id| id.0)
}

// ====================================================================================================
// Pipelines
// ====================================================================================================

/// Creates a graphics pipeline now; 0 when refused. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_create(
    dev: *const Device,
    desc: *const PipelineDescFfi,
    label: *const u8,
    label_len: usize,
) -> u32 {
    let d = dev_or!(dev, 0);
    let (Some(desc), Some(label)) = (unsafe { slice_in(desc, 1) }, unsafe { str_in(label, label_len) }) else {
        return 0;
    };
    id_or_zero(api::pipe_create(d, &desc[0], label), |id| id.0)
}

/// Creates a pipeline when its libraries are ready (status 0, id to `out_id`), else queues its link (status
/// 10, not yet: call again after `cxrs_vk_pipe_job_run` ran). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_create_async(
    dev: *const Device,
    desc: *const PipelineDescFfi,
    label: *const u8,
    label_len: usize,
    out_id: *mut u32,
) -> u8 {
    let d = dev_or!(dev, BAD);
    let (Some(desc), Some(label)) = (unsafe { slice_in(desc, 1) }, unsafe { str_in(label, label_len) }) else {
        return BAD;
    };
    if !out_ok(out_id) {
        return BAD;
    }
    unsafe { give(out_id, api::pipe_create_async(d, &desc[0], label).map(|id| id.0)) }
}

/// Destroys a pipeline behind its last use. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_destroy(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::pipe_destroy(d, PipelineId(id)))
}

/// Creates a compute pipeline from SPIR-V; 0 when refused. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_create_compute_spirv(
    dev: *const Device,
    spirv: *const u8,
    spirv_len: usize,
    label: *const u8,
    label_len: usize,
) -> u32 {
    let d = dev_or!(dev, 0);
    let (Some(spirv), Some(label)) = (unsafe { slice_in(spirv, spirv_len) }, unsafe { str_in(label, label_len) }) else {
        return 0;
    };
    id_or_zero(api::pipe_create_compute_spirv(d, spirv, label), |id| id.0)
}

/// Is the pipeline an optimised link? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_optimised(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, 0);
    api::pipe_optimised(d, PipelineId(id)).unwrap_or(false) as u8
}

/// Library parts the pipeline holds. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_libraries_held_by(dev: *const Device, id: u32) -> i32 {
    let d = dev_or!(dev, 0);
    api::pipe_libraries_held_by(d, PipelineId(id)).unwrap_or(0)
}

/// Library parts alive. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_libraries_alive(dev: *const Device) -> i32 {
    let d = dev_or!(dev, 0);
    api::pipe_libraries_alive(d).unwrap_or(0)
}

/// Switches pipeline libraries for pipelines made from now. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_set_libraries(dev: *const Device, on: u8) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::pipe_set_libraries(d, on != 0))
}

/// Are libraries on and usable? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_libraries(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::pipe_libraries(d).unwrap_or(false) as u8
}

/// Swaps finished optimised links in; returns how many. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_swap_optimised(dev: *const Device) -> u32 {
    let d = dev_or!(dev, 0);
    api::pipe_swap_optimised(d).unwrap_or(0)
}

/// Switches dynamic blend. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_set_dynamic_blend(dev: *const Device, on: u8) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::pipe_set_dynamic_blend(d, on != 0))
}

/// Is dynamic blend on and usable? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_dynamic_blend(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::pipe_dynamic_blend(d).unwrap_or(false) as u8
}

/// Switches the shader-viz specialization for pipelines made from now. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_set_shader_viz(dev: *const Device, on: u8) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::pipe_set_shader_viz(d, on != 0))
}

/// The pipeline path line. **Thread:** static.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_path_line(libraries: u8, buf: *mut u8, cap: usize) -> usize {
    unsafe { text_total(buf, cap, |t| api::pipe_path_line(libraries != 0, t)) }
}

/// Was the pipeline cache seeded from disk? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_cache_seeded(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::pipe_cache_seeded(d).unwrap_or(false) as u8
}

/// Snapshots the pipeline cache for a save; 1 when there is something to write (then schedule
/// `cxrs_vk_pipe_cache_save_run`). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_cache_save_begin(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::pipe_cache_save_begin(d).unwrap_or(false) as u8
}

/// Writes the snapshot to disk; 1 when written. **Thread:** worker.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_cache_save_run(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::pipe_cache_save_run(d).unwrap_or(false) as u8
}

/// Runs one queued link job; status 0 with `*out_ran` 0 when none was queued. **Thread:** worker.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_job_run(dev: *const Device, out_ran: *mut u8) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_ran) {
        return BAD;
    }
    unsafe { give(out_ran, api::pipe_job_run(d).map(u8::from)) }
}

/// Link jobs queued or running. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_jobs_pending(dev: *const Device) -> u32 {
    let d = dev_or!(dev, 0);
    api::pipe_jobs_pending(d)
}

/// Starts a warm-compute batch over SPIR-V blobs (copied); status 10 while one runs. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_warm_compute_begin(dev: *const Device, blobs: *const SpirvBlob, n: usize) -> u8 {
    let d = dev_or!(dev, BAD);
    let Some(blobs) = (unsafe { slice_in(blobs, n) }) else { return BAD };
    let mut spirvs: Vec<&[u8]> = Vec::with_capacity(blobs.len());
    for b in blobs {
        let Some(s) = (unsafe { slice_in(b.ptr, b.len) }) else { return BAD };
        spirvs.push(s);
    }
    status(api::pipe_warm_compute_begin(d, &spirvs))
}

/// Builds the warm-compute batch; 1 when it built one. **Thread:** worker.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_warm_compute_run(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::pipe_warm_compute_run(d).unwrap_or(false) as u8
}

/// Merges a finished warm-compute batch; 1 when one was merged. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pipe_warm_compute_merge(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::pipe_warm_compute_merge(d).unwrap_or(false) as u8
}

// ====================================================================================================
// Execution and sync
// ====================================================================================================

/// Writes `taken` when the pointer is usable.
#[inline]
unsafe fn put_taken(out_taken: *mut u8, taken: bool) {
    unsafe { out_taken.write(taken as u8) };
}

/// Records and submits one list (`SubmitList`: bytes 8-aligned, name, WhenDone tokens, `SubmitFlags`);
/// writes the stamp it signals and whether the tokens were taken (module docs). **Thread:** game (runs after
/// close too, only to take and refuse the tokens).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_submit(
    dev: *const Device,
    list: *const SubmitList,
    out_stamp: *mut u64,
    out_taken: *mut u8,
) -> u8 {
    if !out_ok(out_taken) {
        return BAD;
    }
    unsafe { put_taken(out_taken, false) };
    let d = dev_or!(dev, BAD);
    let Some(list) = (unsafe { slice_in(list, 1) }) else { return BAD };
    let list = &list[0];
    let Some(tokens) = (unsafe { slice_in(list.tokens, list.tokens_len) }) else { return BAD };
    if !out_ok(out_stamp) {
        return BAD;
    }
    let bytes = unsafe { slice_in(list.bytes, list.len) };
    let name = unsafe { str_in(list.name, list.name_len) }.unwrap_or("");
    let (r, taken) = api::exec_submit(d, bytes, name, tokens, list.flags);
    unsafe { put_taken(out_taken, taken) };
    unsafe { give(out_stamp, r) }
}

/// Holds a list to run in the present's submit; `*out_held` 0 when one is already held. Tokens as
/// `cxrs_vk_exec_submit`. **Thread:** game (closed ok, to take and refuse the tokens).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_hold_for_present(
    dev: *const Device,
    bytes: *const u8,
    len: usize,
    tokens: *const u32,
    tokens_len: usize,
    out_held: *mut u8,
    out_taken: *mut u8,
) -> u8 {
    if !out_ok(out_taken) {
        return BAD;
    }
    unsafe { put_taken(out_taken, false) };
    let d = dev_or!(dev, BAD);
    let Some(tokens) = (unsafe { slice_in(tokens, tokens_len) }) else { return BAD };
    if !out_ok(out_held) {
        return BAD;
    }
    let (r, taken) = api::exec_hold_for_present(d, unsafe { slice_in(bytes, len) }, tokens);
    unsafe { put_taken(out_taken, taken) };
    unsafe { give(out_held, r.map(u8::from)) }
}

/// Appends to the held list, or submits when none is held. Tokens as `cxrs_vk_exec_submit`. **Thread:** game
/// (closed ok, to take and refuse the tokens).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_hold_or_append(
    dev: *const Device,
    bytes: *const u8,
    len: usize,
    tokens: *const u32,
    tokens_len: usize,
    out_taken: *mut u8,
) -> u8 {
    if !out_ok(out_taken) {
        return BAD;
    }
    unsafe { put_taken(out_taken, false) };
    let d = dev_or!(dev, BAD);
    let Some(tokens) = (unsafe { slice_in(tokens, tokens_len) }) else { return BAD };
    let (r, taken) = api::exec_hold_or_append(d, unsafe { slice_in(bytes, len) }, tokens);
    unsafe { put_taken(out_taken, taken) };
    status(r)
}

/// Completes `token` once the graphics timeline passes `stamp`. Taken as
/// `cxrs_vk_exec_submit`. **Thread:** game (closed ok, to take and refuse the token).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_when_passed(dev: *const Device, stamp: u64, token: u32, out_taken: *mut u8) -> u8 {
    if !out_ok(out_taken) {
        return BAD;
    }
    unsafe { put_taken(out_taken, false) };
    let d = dev_or!(dev, BAD);
    let (r, taken) = api::exec_when_passed(d, stamp, token);
    unsafe { put_taken(out_taken, taken) };
    status(r)
}

/// Moves up to `cap` completed WhenDone tokens into `out`; returns how many. Call until it returns less than
/// `cap`. **Thread:** game, closed ok.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_when_done_drain(dev: *const Device, out: *mut WhenDoneDone, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    let Some(out) = (unsafe { slice_out(out, cap) }) else { return 0 };
    api::exec_when_done_drain(d, out).unwrap_or(0)
}

/// Reads a buffer the GPU wrote into `dst` (waits for that write). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_read_back(dev: *const Device, id: u32, dst: *mut u8, len: usize) -> u8 {
    let d = dev_or!(dev, BAD);
    let Some(dst) = (unsafe { slice_out(dst, len) }) else { return BAD };
    status(api::exec_read_back(d, BufferId(id), dst))
}

/// Waits for everything submitted. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_wait_submitted(dev: *const Device) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::exec_wait_submitted(d))
}

/// Waits until the graphics timeline reaches `value`, queueing the held submit list first when `value` is past
/// what was submitted. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_wait_for(dev: *const Device, value: u64) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::exec_wait_for(d, value))
}

/// Graphics submits so far (the timeline value the last one signals); 0 on a refused call. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_submits(dev: *const Device) -> u64 {
    let d = dev_or!(dev, 0);
    api::exec_submits(d).unwrap_or(0)
}

/// Waits for the frames in flight. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_finish_in_flight(dev: *const Device) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::exec_finish_in_flight(d))
}

/// The stamp at or below which every GPU use has finished. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_free_stamp(dev: *const Device) -> u64 {
    let d = dev_or!(dev, 0);
    api::exec_free_stamp(d).unwrap_or(0)
}

/// Begins a frame. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_frame_begin(dev: *const Device) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::exec_frame_begin(d))
}

/// Ends a frame (`submitted`: the frame submitted work). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_exec_frame_end(dev: *const Device, submitted: u8) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::exec_frame_end(d, submitted != 0))
}

// ====================================================================================================
// Swapchain
// ====================================================================================================

/// Presents to `window` (`interval` 0 immediate/mailbox, 1+ FIFO). A zero `window` is no window: the frame
/// ends with nothing shown and the status is ok. `unpresentable` non-zero with a zero `window` says the game
/// has a window whose handles the shim could not get: a frame that drew is then refused (status 7), not
/// withheld. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_present(
    dev: *const Device,
    interval: i32,
    low_latency: u8,
    window: *const NativeWindow,
    unpresentable: u8,
) -> u8 {
    let d = dev_or!(dev, BAD);
    let Some(window) = (unsafe { slice_in(window, 1) }) else { return BAD };
    status(api::swap_present(d, interval, low_latency != 0, &window[0], unpresentable != 0))
}

/// Why a surface whose images allow `VkImageUsageFlags` `usage` cannot be presented to: returns 1 and writes why
/// when it cannot, 0 when it can. **Thread:** static.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_surface_refusal(usage: u32, buf: *mut u8, cap: usize, out_len: *mut usize) -> u8 {
    unsafe { text(buf, cap, out_len, |t| api::swap_surface_refusal(usage, t)) }.unwrap_or(true) as u8
}

/// Marks the swapchain for a new size. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_resize(dev: *const Device, w: i32, h: i32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::swap_resize(d, w, h))
}

/// Releases the swapchain and surface so the window can go. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_release_window(dev: *const Device) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::swap_release_window(d))
}

/// Presents so far. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_presents(dev: *const Device) -> u64 {
    let d = dev_or!(dev, 0);
    api::swap_presents(d).unwrap_or(0)
}

/// The screen image for this frame (acquires on first call); 0 without one. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_screen(dev: *const Device) -> u32 {
    let d = dev_or!(dev, 0);
    id_or_zero(api::swap_screen(d), |id| id.0)
}

/// The screen image already acquired (0: none). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_screen_now(dev: *const Device) -> u32 {
    let d = dev_or!(dev, 0);
    id_or_zero(api::swap_screen_now(d), |id| id.0)
}

/// The screen format (`Format`; 0 unknown). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_screen_format(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::swap_screen_format(d).map_or(0, |f| f as u8)
}

/// The drawable size. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_frame_size(dev: *const Device, out_w: *mut i32, out_h: *mut i32) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_w) || !out_ok(out_h) {
        return BAD;
    }
    match api::swap_frame_size(d) {
        Ok((w, h)) => {
            unsafe {
                out_w.write(w);
                out_h.write(h);
            }
            OK
        }
        Err(k) => k.code(),
    }
}

/// Is there a screen to draw to? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_swap_has_screen(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::swap_has_screen(d).unwrap_or(false) as u8
}

// ====================================================================================================
// Latency
// ====================================================================================================

/// Marks the start of the render submit; `low_latency` is the knob as it stands this frame. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_lat_begin_render_submit(dev: *const Device, low_latency: u8) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::lat_begin_render_submit(d, low_latency != 0))
}

/// The latency sleep (none when `low_latency` is 0); ms slept to `out_ms`. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_lat_sleep(dev: *const Device, low_latency: u8, out_ms: *mut f64) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_ms) {
        return BAD;
    }
    unsafe { give(out_ms, api::lat_sleep(d, low_latency != 0)) }
}

/// Latency timings since the last take. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_lat_take(dev: *const Device, out: *mut LatencyTake) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out) {
        return BAD;
    }
    unsafe { give(out, api::lat_take(d)) }
}

/// The latency mechanism (0 off, 1 Reflex, 2 Anti-Lag). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_lat_kind(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::lat_kind(d).map_or(0, |k| k as u8)
}

/// 1 when the latency sleep timeline semaphore exists, 0 when not, -1 on a refused call. A self-check
/// oracle. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_lat_has_sleep_sem(dev: *const Device) -> i32 {
    let d = dev_or!(dev, -1);
    api::lat_has_sleep_sem(d).map_or(-1, i32::from)
}

/// The latency status line. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_lat_status(dev: *const Device, buf: *mut u8, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    unsafe {
        text_total(buf, cap, |t| {
            let _ = api::lat_status(d, t);
        })
    }
}

// ====================================================================================================
// Timing
// ====================================================================================================

/// Turns frame timing and per-op timing on or off. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_set(dev: *const Device, frame: u8, ops: u8) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::time_set(d, frame != 0, ops != 0))
}

/// Wait times since the last take. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_take_wait(dev: *const Device, out: *mut WaitMs) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out) {
        return BAD;
    }
    unsafe { give(out, api::time_take_wait(d)) }
}

/// Translate times since the last take. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_take_translate(dev: *const Device, out: *mut TranslateMs) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out) {
        return BAD;
    }
    unsafe { give(out, api::time_take_translate(d)) }
}

/// Requests GPU timestamps for the next frame. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_frame_timed(dev: *const Device) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::time_frame_timed(d))
}

/// GPU ms and frames since the last take. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_take_gpu(dev: *const Device, out_ms: *mut f64, out_frames: *mut i32) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_ms) || !out_ok(out_frames) {
        return BAD;
    }
    match api::time_take_gpu(d) {
        Ok((ms, n)) => {
            unsafe {
                out_ms.write(ms);
                out_frames.write(n);
            }
            OK
        }
        Err(k) => k.code(),
    }
}

/// The last submit's CPU ticks. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_last_submit_ticks(dev: *const Device) -> i64 {
    let d = dev_or!(dev, 0);
    api::time_last_submit_ticks(d).unwrap_or(0)
}

/// The last graphics submit's phase ticks. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_phases(dev: *const Device, out: *mut SubmitPhaseTicks) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out) {
        return BAD;
    }
    unsafe { give(out, api::time_phases(d)) }
}

/// Pass timings since the last take: entries to `out`, their names into `names`; returns how many.
/// **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_take_passes(
    dev: *const Device,
    out: *mut NamedEntry,
    cap: usize,
    names: *mut u8,
    names_cap: usize,
) -> usize {
    let d = dev_or!(dev, 0);
    if !ranges_disjoint(out, cap, names, names_cap) {
        return 0;
    }
    let (Some(out), Some(names)) = (unsafe { slice_out(out, cap) }, unsafe { slice_out(names, names_cap) }) else {
        return 0;
    };
    api::time_take_passes(d, out, names).unwrap_or(0)
}

/// Upload tops and totals since the last take; returns how many entries. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_take_uploads(
    dev: *const Device,
    out: *mut NamedEntry,
    cap: usize,
    names: *mut u8,
    names_cap: usize,
    totals: *mut UploadTotals,
) -> usize {
    let d = dev_or!(dev, 0);
    if !out_ok(totals)
        || !ranges_disjoint(out, cap, names, names_cap)
        || !ranges_disjoint(out, cap, totals, 1)
        || !ranges_disjoint(names, names_cap, totals, 1)
    {
        return 0;
    }
    let (Some(out), Some(names)) = (unsafe { slice_out(out, cap) }, unsafe { slice_out(names, names_cap) }) else {
        return 0;
    };
    api::time_take_uploads(d, out, names, unsafe { &mut *totals }).unwrap_or(0)
}

/// Opcode costs since the last take: entries to `out`, frames and peak ms to the out-pointers; returns
/// how many entries. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_time_take_ops(
    dev: *const Device,
    out: *mut OpCostFfi,
    cap: usize,
    out_frames: *mut i32,
    out_peak_ms: *mut f64,
) -> usize {
    let d = dev_or!(dev, 0);
    if !out_ok(out_frames) || !out_ok(out_peak_ms) {
        return 0;
    }
    let Some(out) = (unsafe { slice_out(out, cap) }) else { return 0 };
    match api::time_take_ops(d, out) {
        Ok((n, frames, peak)) => {
            unsafe {
                out_frames.write(frames);
                out_peak_ms.write(peak);
            }
            n
        }
        Err(_) => 0,
    }
}

// ====================================================================================================
// Memory
// ====================================================================================================

/// Live allocations: count and bytes. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_allocations(dev: *const Device, out_count: *mut i64, out_bytes: *mut i64) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_count) || !out_ok(out_bytes) {
        return BAD;
    }
    match api::mem_allocations(d) {
        Ok((n, bytes)) => {
            unsafe {
                out_count.write(n);
                out_bytes.write(bytes);
            }
            OK
        }
        Err(k) => k.code(),
    }
}

/// Device-local usage, budget, heap size and held bytes. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_device_local(dev: *const Device, out: *mut DeviceLocalFfi) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out) {
        return BAD;
    }
    unsafe { give(out, api::mem_device_local(d)) }
}

/// Device-local heap sizes into `out`; returns how many heaps. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_heap_sizes(dev: *const Device, out: *mut i64, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    let Some(out) = (unsafe { slice_out(out, cap) }) else { return 0 };
    api::mem_heap_sizes(d, out)
}

/// The largest device-local heap. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_largest_heap(dev: *const Device, out: *mut LargestHeapFfi) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out) {
        return BAD;
    }
    unsafe { give(out, api::mem_largest_heap(d)) }
}

/// Host-visible bytes VMA holds. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_host_held(dev: *const Device) -> i64 {
    let d = dev_or!(dev, 0);
    api::mem_host_held(d)
}

/// Device-local block bytes. **Thread:** any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_device_blocks(dev: *const Device) -> i64 {
    let d = dev_or!(dev, 0);
    api::mem_device_blocks(d)
}

/// The top `n` owners line. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_owners(dev: *const Device, n: i32, buf: *mut u8, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    unsafe {
        text_total(buf, cap, |t| {
            let _ = api::mem_owners(d, n, t);
        })
    }
}

/// The largest allocations: entries to `out`, names into `names`; returns how many. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_largest(
    dev: *const Device,
    out: *mut NamedEntry,
    cap: usize,
    names: *mut u8,
    names_cap: usize,
) -> usize {
    let d = dev_or!(dev, 0);
    if !ranges_disjoint(out, cap, names, names_cap) {
        return 0;
    }
    let (Some(out), Some(names)) = (unsafe { slice_out(out, cap) }, unsafe { slice_out(names, names_cap) }) else {
        return 0;
    };
    api::mem_largest(d, out, names).unwrap_or(0)
}

/// Bytes placed in system RAM. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_system_ram_bytes(dev: *const Device) -> i64 {
    let d = dev_or!(dev, 0);
    api::mem_system_ram_bytes(d).unwrap_or(0)
}

/// Staging blocks, capacity and in-flight bytes (graphics and transfer rings together). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_staging(
    dev: *const Device,
    out_blocks: *mut i32,
    out_capacity: *mut i64,
    out_in_flight: *mut i64,
) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_blocks) || !out_ok(out_capacity) || !out_ok(out_in_flight) {
        return BAD;
    }
    match api::mem_staging(d) {
        Ok((n, c, f)) => {
            unsafe {
                out_blocks.write(n);
                out_capacity.write(c);
                out_in_flight.write(f);
            }
            OK
        }
        Err(k) => k.code(),
    }
}

/// Device-local usage, budget and heap-size bytes, from VMA's budgets alone (the per-frame pressure read).
/// **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mem_device_local_budget(
    dev: *const Device,
    out_usage: *mut i64,
    out_budget: *mut i64,
    out_size: *mut i64,
) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_usage) || !out_ok(out_budget) || !out_ok(out_size) {
        return BAD;
    }
    match api::mem_device_local_budget(d) {
        Ok((u, b, s)) => {
            unsafe {
                out_usage.write(u);
                out_budget.write(b);
                out_size.write(s);
            }
            OK
        }
        Err(k) => k.code(),
    }
}

// ====================================================================================================
// Residency
// ====================================================================================================

/// Tries to move system-RAM images back into VRAM. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_res_move_back_check(dev: *const Device) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::res_move_back_check(d))
}

/// Did any of `ids` move back since `*seen` (updated in place)? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_res_moved_back(dev: *const Device, seen: *mut i32, ids: *const u32, n: usize) -> u8 {
    let d = dev_or!(dev, 0);
    if !out_ok(seen) {
        return 0;
    }
    // ImageId is repr(transparent) over u32.
    let Some(ids) = (unsafe { slice_in(ids.cast::<ImageId>(), n) }) else { return 0 };
    api::res_moved_back(d, unsafe { &mut *seen }, ids).unwrap_or(false) as u8
}

/// Move-back checks so far. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_res_move_back_checks(dev: *const Device) -> i64 {
    let d = dev_or!(dev, 0);
    api::res_move_back_checks(d).unwrap_or(0)
}

/// Move-back tries so far. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_res_move_back_tries(dev: *const Device) -> i32 {
    let d = dev_or!(dev, 0);
    api::res_move_back_tries(d).unwrap_or(0)
}

/// Bytes the last `NoRoom` refusal wanted (the no-room protocol). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_res_evict_wanted(dev: *const Device) -> i64 {
    let d = dev_or!(dev, 0);
    api::res_evict_wanted(d).unwrap_or(0)
}

// ====================================================================================================
// Async transfer
// ====================================================================================================

/// Is there staging room for `bytes`? **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_xfer_has_room(dev: *const Device, bytes: i64) -> u8 {
    let d = dev_or!(dev, 0);
    api::xfer_has_room(d, bytes).unwrap_or(false) as u8
}

/// Records an async upload of one mip of one layer. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_xfer_upload(
    dev: *const Device,
    id: u32,
    mip: i32,
    layer: i32,
    bytes: *const u8,
    len: usize,
) -> u8 {
    let d = dev_or!(dev, BAD);
    let Some(bytes) = (unsafe { slice_in(bytes, len) }) else { return BAD };
    status(api::xfer_upload(d, ImageId(id), mip, layer, bytes))
}

/// Tags the uploads recorded since the last tag. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_xfer_tag(dev: *const Device, tag: u32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::xfer_tag(d, tag))
}

/// Cancels an image's pending async uploads. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_xfer_cancel_image(dev: *const Device, id: u32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::xfer_cancel_image(d, ImageId(id)))
}

/// Submits the recorded uploads; tags that failed go to `failed` (never past `cap`; the rest wait for the next
/// call) and their count to `out_failed`, which is written whatever the status: 0 when the call itself was
/// refused (bad argument, off-thread, re-entered, closing), so the shim never reads a stale count. A batch the
/// GPU refused is not a refused call: its tags come back here with status 0. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_xfer_submit(dev: *const Device, failed: *mut u32, cap: usize, out_failed: *mut usize) -> u8 {
    if !out_ok(out_failed) || !ranges_disjoint(failed, cap, out_failed, 1) {
        return BAD;
    }
    unsafe { out_failed.write(0) };
    let d = dev_or!(dev, BAD);
    let Some(failed) = (unsafe { slice_out(failed, cap) }) else { return BAD };
    match api::xfer_submit(d, failed) {
        Ok(n) => {
            unsafe { out_failed.write(n.min(cap)) };
            OK
        }
        Err(k) => k.code(),
    }
}

/// Tags whose uploads completed, into `done`; returns how many. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_xfer_poll(dev: *const Device, done: *mut u32, cap: usize) -> usize {
    let d = dev_or!(dev, 0);
    let Some(done) = (unsafe { slice_out(done, cap) }) else { return 0 };
    api::xfer_poll(d, done).unwrap_or(0)
}

/// Bytes shipped by async transfer. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_xfer_shipped(dev: *const Device) -> i64 {
    let d = dev_or!(dev, 0);
    api::xfer_shipped(d).unwrap_or(0)
}

/// Async transfer batches submitted. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_xfer_batches(dev: *const Device) -> i64 {
    let d = dev_or!(dev, 0);
    api::xfer_batches(d).unwrap_or(0)
}

// ====================================================================================================
// FidelityFX
// ====================================================================================================

/// FSR's jitter phase count for this ratio (0 without the FidelityFX leaf). **Thread:** static.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_fx_fsr_phase_count(render_w: i32, display_w: i32) -> i32 {
    api::fx_fsr_phase_count(render_w, display_w)
}

/// Requests an FSR context for these sizes (then schedule `cxrs_vk_fx_fsr_prewarm_run`). **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_fx_fsr_prewarm_begin(dev: *const Device, max_w: i32, max_h: i32, display_w: i32, display_h: i32) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::fx_fsr_prewarm_begin(d, [max_w, max_h, display_w, display_h]))
}

/// Builds the requested FSR context; 1 when it built one. **Thread:** worker.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_fx_fsr_prewarm_run(dev: *const Device) -> u8 {
    let d = dev_or!(dev, 0);
    api::fx_fsr_prewarm_run(d).unwrap_or(false) as u8
}

/// Is FSR ready for these sizes? Returns 1 when ready, else writes why. **Thread:** game.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_fx_fsr_ready(
    dev: *const Device,
    max_w: i32,
    max_h: i32,
    display_w: i32,
    display_h: i32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> u8 {
    let d = dev_or!(dev, 0);
    let sizes = [max_w, max_h, display_w, display_h];
    unsafe { text(buf, cap, out_len, |t| api::fx_fsr_ready(d, sizes, t)) }.and_then(Result::ok).unwrap_or(false) as u8
}

/// Is DoF ready at this size? Returns 1 when ready, else writes why. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_fx_dof_ready(dev: *const Device, w: i32, h: i32, buf: *mut u8, cap: usize, out_len: *mut usize) -> u8 {
    let d = dev_or!(dev, 0);
    unsafe { text(buf, cap, out_len, |t| api::fx_dof_ready(d, w, h, t)) }.and_then(Result::ok).unwrap_or(false) as u8
}

/// The upscaler's (`fsr` 1) or depth of field's (0) context state: contexts made so far to `out_made`, 1 to
/// `out_ctx` while one is held, 1 to `out_refused` once it was refused for good, and the size it was made for to
/// `out_size` (4 ints: FSR render w, h, display w, h; DoF w, h, 0, 0). A self-check oracle. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_fx_state(
    dev: *const Device,
    fsr: u8,
    out_made: *mut u32,
    out_ctx: *mut u8,
    out_refused: *mut u8,
    out_size: *mut i32,
) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_made) || !out_ok(out_ctx) || !out_ok(out_refused) || !out_ok(out_size) {
        return BAD;
    }
    let Some(size) = (unsafe { slice_out(out_size, 4) }) else { return BAD };
    match api::fx_state(d, fsr != 0) {
        Ok((made, ctx, refused, s)) => {
            size.copy_from_slice(&s);
            unsafe {
                out_made.write(made);
                out_ctx.write(u8::from(ctx));
                out_refused.write(u8::from(refused));
            }
            OK
        }
        Err(k) => k.code(),
    }
}

/// Drops the upscaler and DoF contexts after the GPU goes idle, keeping their counts and refusals, so the next
/// frame that needs one makes it again. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_fx_forget(dev: *const Device) -> u8 {
    let d = dev_or!(dev, BAD);
    status(api::fx_forget(d))
}

/// Why DoF cannot run given wave ops and depth linearity: returns 1 and writes why when it cannot.
/// **Thread:** static.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_fx_dof_refusal_of(waves: u8, linear_depth: u8, buf: *mut u8, cap: usize, out_len: *mut usize) -> u8 {
    unsafe { text(buf, cap, out_len, |t| api::fx_dof_refusal_of(waves != 0, linear_depth != 0, t)) }.unwrap_or(true) as u8
}

// ====================================================================================================
// Self-checks (the C# `SelfCheck` suites drive these)
// ====================================================================================================

/// Runs a check writing failures to `(buf, cap)`; `*out_passed` 1 when every check passed.
#[inline]
unsafe fn run_check(
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
    out_passed: *mut u8,
    f: impl FnOnce(&mut TextOut<'_>) -> Outcome<bool>,
) -> u8 {
    if !out_ok(out_passed) {
        return BAD;
    }
    match unsafe { text(buf, cap, out_len, f) } {
        None => BAD,
        Some(r) => unsafe { give(out_passed, r.map(u8::from)) },
    }
}

/// The copy check. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_chk_copy_device(dev: *const Device, buf: *mut u8, cap: usize, out_len: *mut usize, out_passed: *mut u8) -> u8 {
    let d = dev_or!(dev, BAD);
    unsafe { run_check(buf, cap, out_len, out_passed, |t| api::chk_copy_device(d, t)) }
}

/// The tally check. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_chk_tally_device(dev: *const Device, buf: *mut u8, cap: usize, out_len: *mut usize, out_passed: *mut u8) -> u8 {
    let d = dev_or!(dev, BAD);
    unsafe { run_check(buf, cap, out_len, out_passed, |t| api::chk_tally_device(d, t)) }
}

/// Moves one image back for the residency check; `*out_moved` 1 when it moved. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_chk_move_back(dev: *const Device, id: u32, out_moved: *mut u8) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_moved) {
        return BAD;
    }
    unsafe { give(out_moved, api::chk_move_back(d, ImageId(id)).map(u8::from)) }
}

/// The tracked layout of an image (`VkImageLayout` value) for the residency check. **Thread:** game.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_chk_layout(dev: *const Device, id: u32, out_layout: *mut i32) -> u8 {
    let d = dev_or!(dev, BAD);
    if !out_ok(out_layout) {
        return BAD;
    }
    unsafe { give(out_layout, api::chk_layout(d, ImageId(id))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_device_refuses_without_touching_memory() {
        unsafe {
            assert_eq!(cxrs_vk_dev_close(core::ptr::null()), BAD);
            assert_eq!(cxrs_vk_buf_create(core::ptr::null(), core::ptr::null(), core::ptr::null(), 0, 0), 0);
            assert_eq!(cxrs_vk_exec_when_done_drain(core::ptr::null(), core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_vk_dev_destroy(core::ptr::null_mut(), core::ptr::null_mut()), BAD);
        }
    }

    #[test]
    fn submit_without_device_takes_no_token() {
        let tokens = [7u32, 8];
        let list = SubmitList {
            bytes: core::ptr::null(),
            len: 0,
            name: core::ptr::null(),
            name_len: 0,
            tokens: tokens.as_ptr(),
            tokens_len: tokens.len(),
            flags: 0,
            _pad: [0; 4],
        };
        let mut stamp = 0u64;
        let mut taken = 9u8;
        let s = unsafe { cxrs_vk_exec_submit(core::ptr::null(), &list, &mut stamp, &mut taken) };
        assert_eq!(s, BAD);
        assert_eq!(taken, 0);
    }

    #[test]
    fn submit_without_taken_pointer_refuses() {
        let s = unsafe { cxrs_vk_exec_submit(core::ptr::null(), core::ptr::null(), core::ptr::null_mut(), core::ptr::null_mut()) };
        assert_eq!(s, BAD);
    }

    #[test]
    fn text_out_reports_full_length_when_cut() {
        let mut small = [0u8; 2];
        let mut n = 0usize;
        let r = unsafe {
            text(small.as_mut_ptr(), small.len(), &mut n, |t| {
                let _ = core::fmt::Write::write_str(t, "hello");
            })
        };
        assert!(r.is_some());
        assert_eq!(n, 5);
        assert_eq!(&small, b"he");
    }

    #[test]
    fn null_buffer_with_capacity_is_refused() {
        let r = unsafe { text(core::ptr::null_mut(), 4, core::ptr::null_mut(), |_| ()) };
        assert!(r.is_none());
    }
}
