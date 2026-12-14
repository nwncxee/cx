//! Pure-Rust `CExoResMan`, `CExoKeyTable`, NWSync manifest, and encapsulated archive fast paths.
//!
//! Subsystems (independently toggleable via `Knob<bool>`):
//! - `perf.resman_override`: O(1) empty-map fast path for `CExoResMan::GetOverride` (platform-split `sret`).
//! - `perf.resman_index`: unified open-addressed `ResManFlatIndex` for `CExoResMan::GetKeyEntry`
//!   plus locale-free `CExoKeyTable::FindKey`, with generation + fingerprint invalidation.
//! - `perf.resman_nwsync`: cached SQLite prepared statements per shard + reusable `ZSTD_DCtx`
//!   for `CExoResMan::ServiceFromManifest` (chained below Alloy's `NwSyncReader` CachePack).
//! - `perf.resman_encap`: direct range reads via `fs_os::read_file_range` with overflow-checked
//!   bounds for uncompressed `CExoEncapsulatedFile::ReadResource` entries (platform-split `RESID`).

use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicPtr, AtomicU64, Ordering};

use cx_core::perf::resman_index::{
    MAX_DECOMPRESSED_BYTES, MAX_INDEX_CAPACITY, MIN_INDEX_CAPACITY, NSYC_MAGIC, NwCompressedAlgo,
    RESREF_MAX_LEN, RESREF_WIRE_LEN, ResIndexEntry, ResManFlatIndex, SHA1_HEX_LEN,
    copy_resref_wire, fold_ascii_lower, format_resref_lower, is_valid_sha1_hex,
    keytable_crc32_hash, pack_resref, parse_nw_compressed_header, resref_is_pure_ascii,
    validate_encap_read,
};

use crate::engine::builds;
use crate::engine::engine_gen::views::{
    CExoBase, CExoEncapsulatedFile, CExoKeyTable, CKeyTableEntry, CRes, ErfResListEntry,
};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::platform::fs_os;
use crate::runtime::knobs::KnobRef;
use crate::platform::native;
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_slot, read_trampoline, store_trampoline};
use crate::engine::symbols;
use crate::platform::sync::{LazyGlobal, SpinMutex};

// ---------------------------------------------------------------------------
// Priorities, constants, and live knobs
// ---------------------------------------------------------------------------

/// Hook chain priority for shared ResMan symbols (`NwSyncReader` / `workshop` sit at priority 100).
const CHAIN_PRIORITY: i32 = 50;

/// Manifest table kind discriminant (`CExoKeyTable::m_nTableType == 5`).
const KEY_TABLE_KIND_MANIFEST: i32 = 5;

/// `CExoFileInternal` disk-backed mode (`1` = disk `FILE*`, `2` = memory buffer).
const EXO_FILE_MODE_DISK: i32 = 1;

/// Maximum NWSync data shards probed (`nwsyncdata_0.sqlite3` .. `nwsyncdata_63.sqlite3`).
const MAX_NWSYNC_SHARDS: usize = 64;

/// SQLite status and open constants (`SQLITE_OPEN_READONLY | SQLITE_OPEN_NOMUTEX`).
const SQLITE_OK: i32 = 0;
const SQLITE_ROW: i32 = 100;
const SQLITE_OPEN_READONLY_NOMUTEX: i32 = 0x0000_0001 | 0x0000_8000;
/// `SQLITE_TRANSIENT` (`(void(*)(void*))-1`): forces SQLite to copy stack-bound text parameters
/// so cached prepared statements never retain dangling pointers after return.
const SQLITE_TRANSIENT: isize = -1;

/// Minimum sane user-space pointer threshold to filter sentinel error values.
const MIN_VALID_PTR: usize = 0x1000;

static K_MASTER: KnobRef = KnobRef::new(b"perf.resman");
static K_OVERRIDE: KnobRef = KnobRef::new(b"perf.resman_override");
static K_INDEX: KnobRef = KnobRef::new(b"perf.resman_index");
static K_NWSYNC: KnobRef = KnobRef::new(b"perf.resman_nwsync");
static K_ENCAP: KnobRef = KnobRef::new(b"perf.resman_encap");

#[inline]
fn master_on() -> bool {
    K_MASTER.bool_or(true)
}

#[inline]
fn override_on() -> bool {
    master_on() && K_OVERRIDE.bool_or(true)
}

#[inline]
fn index_on() -> bool {
    master_on() && K_INDEX.bool_or(true)
}

#[inline]
fn nwsync_on() -> bool {
    master_on() && K_NWSYNC.bool_or(true)
}

#[inline]
fn encap_on() -> bool {
    master_on() && K_ENCAP.bool_or(true)
}

// ---------------------------------------------------------------------------
// Telemetry snapshot (FFI-friendly #[repr(C)])
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PerfResManStats {
    pub override_fast_hits: u64,
    pub override_fallbacks: u64,
    pub key_entry_hits: u64,
    pub key_entry_fast_misses: u64,
    pub key_entry_rebuilds: u64,
    pub key_entry_fallbacks: u64,
    pub find_key_fast_calls: u64,
    pub find_key_fallbacks: u64,
    pub manifest_fast_hits: u64,
    pub manifest_fallbacks: u64,
    pub encap_fast_hits: u64,
    pub encap_fallbacks: u64,
    pub index_generation: u64,
    pub index_entries: u64,
}

static STAT_OVERRIDE_FAST: AtomicU64 = AtomicU64::new(0);
static STAT_OVERRIDE_FALLBACK: AtomicU64 = AtomicU64::new(0);
static STAT_KEY_ENTRY_HITS: AtomicU64 = AtomicU64::new(0);
static STAT_KEY_ENTRY_FAST_MISSES: AtomicU64 = AtomicU64::new(0);
static STAT_KEY_ENTRY_REBUILDS: AtomicU64 = AtomicU64::new(0);
static STAT_KEY_ENTRY_FALLBACKS: AtomicU64 = AtomicU64::new(0);
static STAT_FIND_KEY_FAST: AtomicU64 = AtomicU64::new(0);
static STAT_FIND_KEY_FALLBACK: AtomicU64 = AtomicU64::new(0);
static STAT_MANIFEST_FAST: AtomicU64 = AtomicU64::new(0);
static STAT_MANIFEST_FALLBACK: AtomicU64 = AtomicU64::new(0);
static STAT_ENCAP_FAST: AtomicU64 = AtomicU64::new(0);
static STAT_ENCAP_FALLBACK: AtomicU64 = AtomicU64::new(0);

/// Return a point-in-time snapshot of all `PerfResMan` counters.
pub fn stats_snapshot() -> PerfResManStats {
    let entries = INDEX_CACHE
        .get()
        .and_then(|lock| lock.try_lock().map(|c| c.index.len() as u64))
        .unwrap_or(0);
    PerfResManStats {
        override_fast_hits: STAT_OVERRIDE_FAST.load(Ordering::Relaxed),
        override_fallbacks: STAT_OVERRIDE_FALLBACK.load(Ordering::Relaxed),
        key_entry_hits: STAT_KEY_ENTRY_HITS.load(Ordering::Relaxed),
        key_entry_fast_misses: STAT_KEY_ENTRY_FAST_MISSES.load(Ordering::Relaxed),
        key_entry_rebuilds: STAT_KEY_ENTRY_REBUILDS.load(Ordering::Relaxed),
        key_entry_fallbacks: STAT_KEY_ENTRY_FALLBACKS.load(Ordering::Relaxed),
        find_key_fast_calls: STAT_FIND_KEY_FAST.load(Ordering::Relaxed),
        find_key_fallbacks: STAT_FIND_KEY_FALLBACK.load(Ordering::Relaxed),
        manifest_fast_hits: STAT_MANIFEST_FAST.load(Ordering::Relaxed),
        manifest_fallbacks: STAT_MANIFEST_FALLBACK.load(Ordering::Relaxed),
        encap_fast_hits: STAT_ENCAP_FAST.load(Ordering::Relaxed),
        encap_fallbacks: STAT_ENCAP_FALLBACK.load(Ordering::Relaxed),
        index_generation: RESMAN_GEN.load(Ordering::Acquire),
        index_entries: entries,
    }
}

/// Zero all telemetry counters (does not invalidate cached index or handles).
pub fn stats_reset() {
    STAT_OVERRIDE_FAST.store(0, Ordering::Relaxed);
    STAT_OVERRIDE_FALLBACK.store(0, Ordering::Relaxed);
    STAT_KEY_ENTRY_HITS.store(0, Ordering::Relaxed);
    STAT_KEY_ENTRY_FAST_MISSES.store(0, Ordering::Relaxed);
    STAT_KEY_ENTRY_REBUILDS.store(0, Ordering::Relaxed);
    STAT_KEY_ENTRY_FALLBACKS.store(0, Ordering::Relaxed);
    STAT_FIND_KEY_FAST.store(0, Ordering::Relaxed);
    STAT_FIND_KEY_FALLBACK.store(0, Ordering::Relaxed);
    STAT_MANIFEST_FAST.store(0, Ordering::Relaxed);
    STAT_MANIFEST_FALLBACK.store(0, Ordering::Relaxed);
    STAT_ENCAP_FAST.store(0, Ordering::Relaxed);
    STAT_ENCAP_FALLBACK.store(0, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------
// Engine ABI function pointer types
// ---------------------------------------------------------------------------

#[cfg(not(target_os = "windows"))]
type GetOverrideFn =
    unsafe extern "C" fn(sret: *mut u8, resman: isize, resref: *const u8, res_type: u16) -> *mut u8;

#[cfg(target_os = "windows")]
type GetOverrideFn =
    unsafe extern "C" fn(resman: isize, sret: *mut u8, resref: *const u8, res_type: u16) -> *mut u8;

type AddOverrideFn =
    unsafe extern "C" fn(resman: isize, orig: *const u8, over: *const u8, res_type: u16);
type RemoveOverrideFn = unsafe extern "C" fn(resman: isize, orig: *const u8, res_type: u16);
type ClearOverridesFn = unsafe extern "C" fn(resman: isize);

type GetKeyEntryFn = unsafe extern "C" fn(
    resman: isize,
    resref: *const u8,
    res_type: u16,
    out_table: *mut isize,
    out_entry: *mut isize,
    log_missing: u8,
) -> i32;

type AddKeyTableFn = unsafe extern "C" fn(
    resman: isize,
    priority: u32,
    alias: isize,
    table_kind: u32,
    allow_dynamic_reload: i32,
    filter_fn: isize,
) -> i32;

type AddManifestFn = unsafe extern "C" fn(resman: isize, sha1: isize, priority: u32) -> i32;
type RemoveManifestFn = unsafe extern "C" fn(resman: isize, sha1: isize) -> i32;
type ServiceFromManifestFn = unsafe extern "C" fn(resman: isize, res: isize) -> i32;

type KeyTableFindKeyFn =
    unsafe extern "C" fn(table: isize, resref: *const u8, res_type: u16) -> isize;
type KeyTableRebuildFn = unsafe extern "C" fn(table: isize);
type KeyTableBuildNewFn = unsafe extern "C" fn(
    table: isize,
    table_kind: u32,
    name: isize,
    table_id: u32,
    check_dups: i32,
    filter_fn: isize,
) -> i32;
type KeyTableDestroyFn = unsafe extern "C" fn(table: isize);

#[cfg(not(target_os = "windows"))]
type KeyTableAddKeyFn = unsafe extern "C" fn(
    table: isize,
    resref: *const u8,
    res_type: u16,
    resid_lo: u64,
    resid_hi: u64,
    check_dups: i32,
) -> isize;

#[cfg(target_os = "windows")]
type KeyTableAddKeyFn = unsafe extern "C" fn(
    table: isize,
    resref: *const u8,
    res_type: u16,
    resid_ptr: *const u32,
    check_dups: i32,
) -> isize;

#[cfg(not(target_os = "windows"))]
type EncapReadResourceFn = unsafe extern "C" fn(
    encap: isize,
    resid_lo: u64,
    resid_hi: u64,
    buf: *mut u8,
    size: u32,
    offset_arg: u32,
) -> u32;

#[cfg(target_os = "windows")]
type EncapReadResourceFn = unsafe extern "C" fn(
    encap: isize,
    resid_ptr: *const u32,
    buf: *mut u8,
    size: u32,
    offset_arg: u32,
) -> u32;

type Sqlite3ColumnInt64Fn = unsafe extern "C" fn(stmt: isize, col: i32) -> i64;

// ---------------------------------------------------------------------------
// Hook trampolines, chain slots, and global coordination state
// ---------------------------------------------------------------------------

static INIT_DONE: AtomicBool = AtomicBool::new(false);
static ARMED: AtomicBool = AtomicBool::new(false);

/// Whether at least one `PerfResMan` hook is currently armed.
#[inline]
pub fn is_armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

static GET_OVERRIDE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ADD_OVERRIDE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static REMOVE_OVERRIDE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CLEAR_OVERRIDES_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static GET_KEY_ENTRY_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ADD_KEY_TABLE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ADD_MANIFEST_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static REMOVE_MANIFEST_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SERVICE_MANIFEST_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static KT_FIND_KEY_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static KT_REBUILD_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static KT_BUILD_NEW_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static KT_DESTROY_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static KT_ADD_KEY_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ENCAP_READ_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// Tracks whether override mutation hooks (`AddOverride` + `ClearOverrides`) are armed.
static OVERRIDE_MUTATION_HOOKS_OK: AtomicBool = AtomicBool::new(false);
/// Conservative atomic flag used on platforms without a direct map element-count offset.
static OVERRIDES_MAY_EXIST: AtomicBool = AtomicBool::new(false);
/// Tracks whether all in-place `CExoKeyTable` mutation hooks are armed so the flat index
/// can never observe unnotified table changes.
static INDEX_MUTATION_HOOKS_OK: AtomicBool = AtomicBool::new(false);

/// Monotonic generation bumped before and after every key-table mutation.
static RESMAN_GEN: AtomicU64 = AtomicU64::new(1);
/// Monotonic generation bumped when manifests are added or removed (re-scans NWSync shards).
static NWSYNC_EPOCH: AtomicU64 = AtomicU64::new(1);

/// Re-entrancy guard for `ServiceFromManifest` and `GetKeyEntry`.
static MANIFEST_DEPTH: AtomicI32 = AtomicI32::new(0);
static KEY_ENTRY_DEPTH: AtomicI32 = AtomicI32::new(0);

/// Process-lifetime reusable `ZSTD_DCtx` handle (`ZSTD_freeDCtx` is not exported on Windows),
/// checked out exclusively via `ZSTD_DCTX_BUSY` so concurrent calls never race on the context.
static GLOBAL_ZSTD_DCTX: AtomicIsize = AtomicIsize::new(0);
static ZSTD_DCTX_BUSY: AtomicBool = AtomicBool::new(false);

/// Force-invalidate the unified `ResManFlatIndex` (next lookup will rebuild lazily).
#[inline]
pub fn invalidate_index() {
    RESMAN_GEN.fetch_add(1, Ordering::AcqRel);
}

#[inline]
fn invalidate_nwsync_store() {
    NWSYNC_EPOCH.fetch_add(1, Ordering::AcqRel);
}

struct DepthGuard<'a>(&'a AtomicI32);

impl<'a> DepthGuard<'a> {
    #[inline]
    fn enter(counter: &'a AtomicI32) -> Option<Self> {
        if counter.fetch_add(1, Ordering::AcqRel) == 0 {
            Some(Self(counter))
        } else {
            counter.fetch_sub(1, Ordering::AcqRel);
            None
        }
    }
}

impl Drop for DepthGuard<'_> {
    #[inline]
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

// ---------------------------------------------------------------------------
// Safe engine memory helpers (using exposed provenance + unaligned reads)
// ---------------------------------------------------------------------------

#[inline]
fn is_plausible_ptr(addr: isize) -> bool {
    let u = addr as usize;
    u >= MIN_VALID_PTR && u <= usize::MAX - MIN_VALID_PTR
}

#[inline]
unsafe fn read_field<T: Copy>(base: isize, id: LayoutId) -> Option<T> {
    if !is_plausible_ptr(base) {
        return None;
    }
    let reg = builds::global();
    if !reg.has_offset(id) {
        return None;
    }
    let off = reg.offset(id);
    if off < 0 {
        return None;
    }
    let addr = (base as usize).checked_add(off as usize)?;
    let p = core::ptr::with_exposed_provenance::<T>(addr);
    // SAFETY: Caller guarantees `base` points to a live engine instance of the class owning `id`.
    Some(unsafe { core::ptr::read_unaligned(p) })
}

#[inline]
fn field_addr(base: isize, id: LayoutId) -> Option<usize> {
    if !is_plausible_ptr(base) {
        return None;
    }
    let reg = builds::global();
    if !reg.has_offset(id) {
        return None;
    }
    let off = reg.offset(id);
    if off < 0 {
        return None;
    }
    (base as usize).checked_add(off as usize)
}

#[inline]
unsafe fn read_at_offset<T: Copy>(base: usize, off: usize) -> Option<T> {
    if !is_plausible_ptr(base as isize) {
        return None;
    }
    let addr = base.checked_add(off)?;
    if !is_plausible_ptr(addr as isize) {
        return None;
    }
    let p = core::ptr::with_exposed_provenance::<T>(addr);
    // SAFETY: Caller guarantees `base + off` is valid for `size_of::<T>()` readable bytes.
    Some(unsafe { core::ptr::read_unaligned(p) })
}

#[inline]
fn read_c_resref_16(ptr: *const u8) -> Option<[u8; RESREF_MAX_LEN]> {
    if ptr.is_null() || !is_plausible_ptr(ptr as usize as isize) {
        return None;
    }
    let mut out = [0u8; RESREF_MAX_LEN];
    // SAFETY: NWN `CResRef` is always a 17-byte struct (`char m_resRef[16]` + NUL).
    let src = unsafe { core::slice::from_raw_parts(ptr, RESREF_MAX_LEN) };
    out.copy_from_slice(src);
    Some(out)
}

// ---------------------------------------------------------------------------
// 1. Override empty-map fast path (platform-split sret)
// ---------------------------------------------------------------------------

/// Determine in O(1) whether `resman`'s override map is definitely empty.
///
/// - When both `ResManOverrides` and `ResManOverridesElemCount` are configured for the active
///   build (Linux libstdc++ `std::unordered_map`), inspects `*(m_pOverrides + elem_count_off) == 0`
///   directly so even post-`RemoveOverride` empty states take the fast path.
/// - Otherwise (Windows MSVC where `std::unordered_map` internals differ), falls back to the
///   conservative `OVERRIDES_MAY_EXIST` latch maintained by the `AddOverride`/`ClearOverrides`
///   hooks, returning `false` unless both hooks are armed and no override has been added since
///   boot or the last `ClearOverrides`.
#[inline]
unsafe fn overrides_definitely_empty(resman: isize) -> bool {
    let reg = builds::global();
    if reg.has_offset(LayoutId::ResManOverrides)
        && reg.has_offset(LayoutId::ResManOverridesElemCount)
    {
        let Some(map_ptr) = (unsafe { read_field::<isize>(resman, LayoutId::ResManOverrides) })
        else {
            return false;
        };
        if map_ptr == 0 {
            return true;
        }
        if !is_plausible_ptr(map_ptr) {
            return false;
        }
        let count_off = reg.offset(LayoutId::ResManOverridesElemCount);
        if count_off < 0 {
            return false;
        }
        if let Some(count) =
            unsafe { read_at_offset::<usize>(map_ptr as usize, count_off as usize) }
        {
            return count == 0;
        }
        return false;
    }
    OVERRIDE_MUTATION_HOOKS_OK.load(Ordering::Acquire)
        && !OVERRIDES_MAY_EXIST.load(Ordering::Acquire)
}

#[inline]
unsafe fn copy_override_wire_safe(sret: *mut u8, resref: *const u8) {
    // Stage through a stack buffer before creating `&mut [u8]` on `sret` so aliasing or
    // overlapping caller buffers never violate Rust aliasing rules.
    let mut tmp = [0u8; RESREF_WIRE_LEN];
    unsafe { core::ptr::copy_nonoverlapping(resref, tmp.as_mut_ptr(), RESREF_WIRE_LEN) };
    let dst = unsafe { core::slice::from_raw_parts_mut(sret, RESREF_WIRE_LEN) };
    let _ = copy_resref_wire(&tmp, dst);
}

#[inline]
unsafe fn try_get_override_fast(sret: *mut u8, resman: isize, resref: *const u8) -> bool {
    if !override_on() || sret.is_null() || resref.is_null() || !is_plausible_ptr(resman) {
        return false;
    }
    if !(unsafe { overrides_definitely_empty(resman) }) {
        return false;
    }
    // SAFETY: Caller supplies valid 17-byte `sret` and `resref` `CResRef` buffers.
    unsafe { copy_override_wire_safe(sret, resref) };
    STAT_OVERRIDE_FAST.fetch_add(1, Ordering::Relaxed);
    true
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_get_override_itanium(
    sret: *mut u8,
    resman: isize,
    resref: *const u8,
    res_type: u16,
) -> *mut u8 {
    if unsafe { try_get_override_fast(sret, resman, resref) } {
        return sret;
    }
    STAT_OVERRIDE_FALLBACK.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) = unsafe { read_trampoline::<GetOverrideFn>(&GET_OVERRIDE_ORIG) } {
        unsafe { orig(sret, resman, resref, res_type) }
    } else {
        sret
    }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_get_override_win64(
    resman: isize,
    sret: *mut u8,
    resref: *const u8,
    res_type: u16,
) -> *mut u8 {
    if unsafe { try_get_override_fast(sret, resman, resref) } {
        return sret;
    }
    STAT_OVERRIDE_FALLBACK.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) = unsafe { read_trampoline::<GetOverrideFn>(&GET_OVERRIDE_ORIG) } {
        unsafe { orig(resman, sret, resref, res_type) }
    } else {
        sret
    }
}

unsafe extern "C" fn on_add_override(
    resman: isize,
    orig_ref: *const u8,
    over_ref: *const u8,
    res_type: u16,
) {
    OVERRIDES_MAY_EXIST.store(true, Ordering::Release);
    if let Some(orig) = unsafe { read_trampoline::<AddOverrideFn>(&ADD_OVERRIDE_ORIG) } {
        unsafe { orig(resman, orig_ref, over_ref, res_type) };
    }
}

unsafe extern "C" fn on_remove_override(resman: isize, orig_ref: *const u8, res_type: u16) {
    if let Some(orig) = unsafe { read_trampoline::<RemoveOverrideFn>(&REMOVE_OVERRIDE_ORIG) } {
        unsafe { orig(resman, orig_ref, res_type) };
    }
}

unsafe extern "C" fn on_clear_overrides(resman: isize) {
    if let Some(orig) = unsafe { read_trampoline::<ClearOverridesFn>(&CLEAR_OVERRIDES_ORIG) } {
        unsafe { orig(resman) };
    }
    OVERRIDES_MAY_EXIST.store(false, Ordering::Release);
}

// ---------------------------------------------------------------------------
// 2. Unified ResManFlatIndex for CExoResMan::GetKeyEntry
// ---------------------------------------------------------------------------

struct ResManIndexCache {
    resman: isize,
    epoch: u64,
    fingerprint: u64,
    valid: bool,
    attached_tables: Vec<isize>,
    index: ResManFlatIndex,
}

impl ResManIndexCache {
    fn new() -> Self {
        Self {
            resman: 0,
            epoch: 0,
            fingerprint: 0,
            valid: false,
            attached_tables: Vec::new(),
            index: ResManFlatIndex::with_capacity_and_epoch(MIN_INDEX_CAPACITY, 0),
        }
    }
}

/// Invalidate the unified flat index only when `table` is currently tracked as an attached
/// `CExoKeyTable` in `m_pKeyTables`.
///
/// During `CExoResMan::AddKeyTable`, `CExoKeyTable::BuildNewTable` calls `AddKey` for every
/// resource on a brand-new `CExoKeyTable` before inserting it into `m_pKeyTables`, and each
/// `AddKey(..., check_dups=1)` calls `CExoResMan::GetKeyEntry`. Ignoring unattached tables
/// prevents quadratic full rebuilds during boot while staying linearizable with
/// `rebuild_flat_index` (both run under `index_cache().lock()`).
#[inline]
fn invalidate_if_attached(table: isize) {
    if table == 0 {
        return;
    }
    let mut cache = index_cache().lock();
    if cache.valid
        && cache.epoch == RESMAN_GEN.load(Ordering::Acquire)
        && cache.attached_tables.contains(&table)
    {
        cache.valid = false;
        RESMAN_GEN.fetch_add(1, Ordering::AcqRel);
    }
}

static INDEX_CACHE: LazyGlobal<SpinMutex<ResManIndexCache>> = LazyGlobal::new();

#[inline]
fn index_cache() -> &'static SpinMutex<ResManIndexCache> {
    INDEX_CACHE.get_or_init(|| SpinMutex::new(ResManIndexCache::new()))
}

#[derive(Copy, Clone)]
struct TableScanMeta {
    tables_ptr: usize,
    table_count: usize,
    fingerprint: u64,
    total_slots: usize,
}

#[inline]
fn mix_fp(acc: u64, val: u64) -> u64 {
    acc.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(val ^ (val >> 30))
}

#[derive(Copy, Clone, Debug)]
struct KeyTableOffsets {
    disabled: usize,
    entry_count: usize,
    entries: usize,
    entry_stride: usize,
    entry_res_ref: usize,
    entry_res_type: usize,
}

impl KeyTableOffsets {
    #[inline]
    fn from_builds_for_find() -> Option<Self> {
        let reg = builds::global();
        let get = |id: LayoutId| -> Option<usize> {
            if !reg.has_offset(id) {
                return None;
            }
            let off = reg.offset(id);
            if off < 0 { None } else { Some(off as usize) }
        };
        let entry_stride = get(LayoutId::KeyEntryStride)?;
        if entry_stride == 0 {
            return None;
        }
        Some(Self {
            disabled: 0,
            entry_count: get(LayoutId::KeyTableEntryCount)?,
            entries: get(LayoutId::KeyTableEntries)?,
            entry_stride,
            entry_res_ref: get(LayoutId::KeyEntryResRef)?,
            entry_res_type: get(LayoutId::KeyEntryResType)?,
        })
    }
}

#[derive(Copy, Clone, Debug)]
struct ResManTableOffsets {
    key_tables: usize,
    key_table_count: usize,
    kt: KeyTableOffsets,
}

impl ResManTableOffsets {
    #[inline]
    fn from_builds() -> Option<Self> {
        let reg = builds::global();
        let get = |id: LayoutId| -> Option<usize> {
            if !reg.has_offset(id) {
                return None;
            }
            let off = reg.offset(id);
            if off < 0 { None } else { Some(off as usize) }
        };
        let mut kt = KeyTableOffsets::from_builds_for_find()?;
        kt.disabled = get(LayoutId::KeyTableDisabled)?;
        Some(Self {
            key_tables: get(LayoutId::ResManKeyTables)?,
            key_table_count: get(LayoutId::ResManKeyTableCount)?,
            kt,
        })
    }
}

/// Inspect `CExoResMan::m_pKeyTables` in O(T) (T ~ 10..40 tables) using explicit field offsets.
///
/// Returns `None` if the list is malformed or ANY table currently has its disabled/rebuild flag
/// set (e.g. recursive `GetKeyEntry` inside `RebuildTable` or `DestroyTable`, which must observe
/// that single disabled table skipped by vanilla).
unsafe fn scan_key_table_meta_at(resman: isize, off: &ResManTableOffsets) -> Option<TableScanMeta> {
    if !is_plausible_ptr(resman) {
        return None;
    }
    let resman_u = resman as usize;
    let tables_ptr = unsafe { read_at_offset::<isize>(resman_u, off.key_tables) }?;
    let count_i32 = unsafe { read_at_offset::<i32>(resman_u, off.key_table_count) }?;
    if count_i32 < 0 || count_i32 > 4096 {
        return None;
    }
    let table_count = count_i32 as usize;
    if table_count > 0 && !is_plausible_ptr(tables_ptr) {
        return None;
    }

    let mut fp = mix_fp(0xCBF2_9CE4_8422_2325, table_count as u64);
    let mut total_slots: usize = 0;

    for i in 0..table_count {
        let ptr_off = i.checked_mul(core::mem::size_of::<isize>())?;
        let table_ptr = unsafe { read_at_offset::<isize>(tables_ptr as usize, ptr_off) }?;
        if !is_plausible_ptr(table_ptr) {
            return None;
        }
        let table_u = table_ptr as usize;
        let disabled = unsafe { read_at_offset::<i32>(table_u, off.kt.disabled) }?;
        if disabled != 0 {
            return None;
        }
        let entry_count = unsafe { read_at_offset::<u32>(table_u, off.kt.entry_count) }?;
        let entries_ptr = unsafe { read_at_offset::<isize>(table_u, off.kt.entries) }?;
        if entry_count > 0 && !is_plausible_ptr(entries_ptr) {
            return None;
        }
        total_slots = total_slots.saturating_add(entry_count as usize);
        fp = mix_fp(fp, table_u as u64);
        fp = mix_fp(fp, entries_ptr as usize as u64);
        fp = mix_fp(fp, entry_count as u64);
    }

    Some(TableScanMeta {
        tables_ptr: tables_ptr as usize,
        table_count,
        fingerprint: fp,
        total_slots,
    })
}

unsafe fn scan_key_table_meta(resman: isize) -> Option<TableScanMeta> {
    let off = ResManTableOffsets::from_builds()?;
    unsafe { scan_key_table_meta_at(resman, &off) }
}

/// Populate `cache.index` from `m_pKeyTables[0..meta.table_count]` in exact priority order
/// (ascending table index = higher NWN priority) using explicit field offsets.
unsafe fn rebuild_flat_index_at(
    cache: &mut ResManIndexCache,
    resman: isize,
    epoch: u64,
    meta: TableScanMeta,
    off: &ResManTableOffsets,
) -> bool {
    let stride = off.kt.entry_stride;
    if stride == 0 {
        cache.valid = false;
        return false;
    }

    // Conservative capacity estimate: engine key tables have ~50-80% load factor, so 1x total_slots
    // is usually comfortably below 75% load; cap cleanly against `MAX_INDEX_CAPACITY`.
    if meta.total_slots > MAX_INDEX_CAPACITY {
        cache.valid = false;
        return false;
    }

    let desired_cap = meta
        .total_slots
        .saturating_add(meta.total_slots / 2)
        .max(MIN_INDEX_CAPACITY)
        .min(MAX_INDEX_CAPACITY);

    if cache.index.capacity() < desired_cap {
        cache.index = ResManFlatIndex::with_capacity_and_epoch(desired_cap, epoch);
    } else {
        cache.index.clear_with_epoch(epoch);
    }
    cache.attached_tables.clear();
    cache.attached_tables.reserve(meta.table_count);

    for t_idx in 0..meta.table_count {
        let Some(t_off) = t_idx.checked_mul(core::mem::size_of::<isize>()) else {
            cache.valid = false;
            return false;
        };
        let Some(table_ptr) = (unsafe { read_at_offset::<isize>(meta.tables_ptr, t_off) }) else {
            cache.valid = false;
            return false;
        };
        let table_u = table_ptr as usize;
        cache.attached_tables.push(table_ptr);
        let Some(entry_count) = (unsafe { read_at_offset::<u32>(table_u, off.kt.entry_count) })
        else {
            cache.valid = false;
            return false;
        };
        let Some(entries_ptr) = (unsafe { read_at_offset::<isize>(table_u, off.kt.entries) })
        else {
            cache.valid = false;
            return false;
        };
        if entry_count == 0 || !is_plausible_ptr(entries_ptr) {
            continue;
        }

        let rank = t_idx as u32;
        for s_idx in 0..(entry_count as usize) {
            let Some(byte_off) = s_idx.checked_mul(stride) else {
                cache.valid = false;
                return false;
            };
            let Some(slot_addr) = (entries_ptr as usize).checked_add(byte_off) else {
                cache.valid = false;
                return false;
            };
            let Some(rr_addr) = slot_addr.checked_add(off.kt.entry_res_ref) else {
                cache.valid = false;
                return false;
            };
            if !is_plausible_ptr(rr_addr as isize) {
                continue;
            }
            let rr_ptr = core::ptr::with_exposed_provenance::<u8>(rr_addr);
            // SAFETY: `s_idx < entry_count` within a live `CExoKeyTable::m_pResTable` array.
            let first_byte = unsafe { core::ptr::read_unaligned(rr_ptr) };
            if first_byte == 0 {
                continue;
            }
            let Some(raw_ref) = read_c_resref_16(rr_ptr) else {
                continue;
            };
            let Some(res_type) = (unsafe { read_at_offset::<u16>(slot_addr, off.kt.entry_res_type) })
            else {
                cache.valid = false;
                return false;
            };
            let key = pack_resref(&raw_ref, res_type);
            let entry = ResIndexEntry {
                table_ptr: table_u,
                entry_ptr: slot_addr,
                priority_rank: rank,
            };
            let _ = cache.index.insert(key, entry);
            // If the table filled up to `MAX_INDEX_CAPACITY - 1`, abort and delegate to vanilla.
            if cache.index.len() + 1 >= MAX_INDEX_CAPACITY {
                cache.valid = false;
                return false;
            }
        }
    }

    // Reject stale snapshot if a key-table mutation occurred while rebuilding.
    if RESMAN_GEN.load(Ordering::Acquire) != epoch {
        cache.valid = false;
        return false;
    }

    cache.resman = resman;
    cache.epoch = epoch;
    cache.fingerprint = meta.fingerprint;
    cache.valid = true;
    STAT_KEY_ENTRY_REBUILDS.fetch_add(1, Ordering::Relaxed);
    true
}

unsafe fn rebuild_flat_index(
    cache: &mut ResManIndexCache,
    resman: isize,
    epoch: u64,
    meta: TableScanMeta,
) -> bool {
    let Some(off) = ResManTableOffsets::from_builds() else {
        cache.valid = false;
        return false;
    };
    unsafe { rebuild_flat_index_at(cache, resman, epoch, meta, &off) }
}

#[inline]
unsafe fn should_delegate_miss_logging(resman: isize, log_missing: u8) -> bool {
    if log_missing == 0 {
        return false;
    }
    match unsafe { read_field::<u8>(resman, LayoutId::ResManLogMissing) } {
        Some(flag) => flag != 0,
        None => true,
    }
}

unsafe extern "C" fn on_get_key_entry(
    resman: isize,
    resref: *const u8,
    res_type: u16,
    out_table: *mut isize,
    out_entry: *mut isize,
    log_missing: u8,
) -> i32 {
    if index_on()
        && INDEX_MUTATION_HOOKS_OK.load(Ordering::Acquire)
        && is_plausible_ptr(resman)
        && !resref.is_null()
    {
        if let Some(_guard) = DepthGuard::enter(&KEY_ENTRY_DEPTH) {
            if unsafe { overrides_definitely_empty(resman) } {
                if let Some(raw_ref) = read_c_resref_16(resref) {
                    if raw_ref[0] != 0 && resref_is_pure_ascii(&raw_ref) {
                        // Snapshot generation BEFORE scanning live key tables to prevent TOCTOU.
                        let epoch = RESMAN_GEN.load(Ordering::Acquire);
                        if let Some(meta) = unsafe { scan_key_table_meta(resman) } {
                            let lookup_res = {
                                let mut cache = index_cache().lock();
                                let ready = if cache.valid
                                    && cache.resman == resman
                                    && cache.epoch == epoch
                                    && cache.fingerprint == meta.fingerprint
                                {
                                    true
                                } else {
                                    unsafe { rebuild_flat_index(&mut cache, resman, epoch, meta) }
                                };
                                if ready {
                                    let key = pack_resref(&raw_ref, res_type);
                                    Some(cache.index.lookup(key))
                                } else {
                                    None
                                }
                            };
                            // Lock is released before writing caller out-params or delegating.
                            if let Some(found) = lookup_res {
                                match found {
                                    Some(hit) => {
                                        if !out_table.is_null() {
                                            unsafe {
                                                core::ptr::write_unaligned(
                                                    out_table,
                                                    hit.table_ptr as isize,
                                                )
                                            };
                                        }
                                        if !out_entry.is_null() {
                                            unsafe {
                                                core::ptr::write_unaligned(
                                                    out_entry,
                                                    hit.entry_ptr as isize,
                                                )
                                            };
                                        }
                                        STAT_KEY_ENTRY_HITS.fetch_add(1, Ordering::Relaxed);
                                        return 1;
                                    }
                                    None => {
                                        if !(unsafe {
                                            should_delegate_miss_logging(resman, log_missing)
                                        }) {
                                            if !out_table.is_null() {
                                                unsafe { core::ptr::write_unaligned(out_table, 0) };
                                            }
                                            if !out_entry.is_null() {
                                                unsafe { core::ptr::write_unaligned(out_entry, 0) };
                                            }
                                            STAT_KEY_ENTRY_FAST_MISSES
                                                .fetch_add(1, Ordering::Relaxed);
                                            return 0;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    STAT_KEY_ENTRY_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) = unsafe { read_trampoline::<GetKeyEntryFn>(&GET_KEY_ENTRY_ORIG) } {
        unsafe { orig(resman, resref, res_type, out_table, out_entry, log_missing) }
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// 3. Key-table mutation hooks (generation invalidation, zero locks held)
// ---------------------------------------------------------------------------

unsafe extern "C" fn on_add_key_table(
    resman: isize,
    priority: u32,
    alias: isize,
    table_kind: u32,
    allow_dynamic_reload: i32,
    filter_fn: isize,
) -> i32 {
    invalidate_index();
    let res = if let Some(next) = unsafe { read_slot::<AddKeyTableFn>(&ADD_KEY_TABLE_SLOT) } {
        unsafe { next(resman, priority, alias, table_kind, allow_dynamic_reload, filter_fn) }
    } else {
        0
    };
    invalidate_index();
    res
}

unsafe extern "C" fn on_add_manifest(resman: isize, sha1: isize, priority: u32) -> i32 {
    invalidate_index();
    invalidate_nwsync_store();
    let res = if let Some(next) = unsafe { read_slot::<AddManifestFn>(&ADD_MANIFEST_SLOT) } {
        unsafe { next(resman, sha1, priority) }
    } else {
        0
    };
    invalidate_index();
    invalidate_nwsync_store();
    res
}

unsafe extern "C" fn on_remove_manifest(resman: isize, sha1: isize) -> i32 {
    invalidate_index();
    invalidate_nwsync_store();
    let res = if let Some(next) = unsafe { read_slot::<RemoveManifestFn>(&REMOVE_MANIFEST_SLOT) } {
        unsafe { next(resman, sha1) }
    } else {
        0
    };
    invalidate_index();
    invalidate_nwsync_store();
    res
}

unsafe extern "C" fn on_keytable_rebuild(table: isize) {
    invalidate_index();
    if let Some(orig) = unsafe { read_trampoline::<KeyTableRebuildFn>(&KT_REBUILD_ORIG) } {
        unsafe { orig(table) };
    }
    invalidate_index();
}

unsafe extern "C" fn on_keytable_build_new(
    table: isize,
    table_kind: u32,
    name: isize,
    table_id: u32,
    check_dups: i32,
    filter_fn: isize,
) -> i32 {
    invalidate_if_attached(table);
    let res = if let Some(orig) = unsafe { read_trampoline::<KeyTableBuildNewFn>(&KT_BUILD_NEW_ORIG) }
    {
        unsafe { orig(table, table_kind, name, table_id, check_dups, filter_fn) }
    } else {
        0
    };
    invalidate_if_attached(table);
    res
}

unsafe extern "C" fn on_keytable_destroy(table: isize) {
    invalidate_index();
    if let Some(orig) = unsafe { read_trampoline::<KeyTableDestroyFn>(&KT_DESTROY_ORIG) } {
        unsafe { orig(table) };
    }
    invalidate_index();
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_keytable_add_key_sysv(
    table: isize,
    resref: *const u8,
    res_type: u16,
    resid_lo: u64,
    resid_hi: u64,
    check_dups: i32,
) -> isize {
    invalidate_if_attached(table);
    let res = if let Some(orig) = unsafe { read_trampoline::<KeyTableAddKeyFn>(&KT_ADD_KEY_ORIG) } {
        unsafe { orig(table, resref, res_type, resid_lo, resid_hi, check_dups) }
    } else {
        0
    };
    invalidate_if_attached(table);
    res
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_keytable_add_key_win64(
    table: isize,
    resref: *const u8,
    res_type: u16,
    resid_ptr: *const u32,
    check_dups: i32,
) -> isize {
    invalidate_if_attached(table);
    let res = if let Some(orig) = unsafe { read_trampoline::<KeyTableAddKeyFn>(&KT_ADD_KEY_ORIG) } {
        unsafe { orig(table, resref, res_type, resid_ptr, check_dups) }
    } else {
        0
    };
    invalidate_if_attached(table);
    res
}

// ---------------------------------------------------------------------------
// 4. CExoKeyTable::FindKey locale-free fast path
// ---------------------------------------------------------------------------

unsafe fn find_key_fast_with_offsets(
    table: isize,
    resref: *const u8,
    res_type: u16,
    off: &KeyTableOffsets,
) -> Option<isize> {
    if !index_on() || !is_plausible_ptr(table) || resref.is_null() {
        return None;
    }
    let stride = off.entry_stride;
    if stride == 0 {
        return None;
    }

    let raw_ref = read_c_resref_16(resref)?;
    if raw_ref[0] == 0 {
        return Some(0);
    }
    if !resref_is_pure_ascii(&raw_ref) {
        return None;
    }

    let table_u = table as usize;
    let cap = unsafe { read_at_offset::<u32>(table_u, off.entry_count) }?;
    let entries_ptr = unsafe { read_at_offset::<isize>(table_u, off.entries) }?;
    // Reject empty, oversized/corrupt capacities, or implausible pointers (fall back to `orig`).
    if cap == 0 || (cap as usize) > MAX_INDEX_CAPACITY || !is_plausible_ptr(entries_ptr) {
        return None;
    }

    let mut idx = keytable_crc32_hash(&raw_ref, res_type, cap)?;
    let target = pack_resref(&raw_ref, res_type);

    for _ in 0..cap {
        let byte_off = (idx as usize).checked_mul(stride)?;
        let slot_addr = (entries_ptr as usize).checked_add(byte_off)?;
        let rr_addr = slot_addr.checked_add(off.entry_res_ref)?;
        if !is_plausible_ptr(rr_addr as isize) {
            return None;
        }
        let slot_rr = core::ptr::with_exposed_provenance::<u8>(rr_addr);
        // SAFETY: `idx < cap` within live `CExoKeyTable::m_pResTable`.
        if unsafe { core::ptr::read_unaligned(slot_rr) } == 0 {
            return Some(0);
        }
        let slot_type = unsafe { read_at_offset::<u16>(slot_addr, off.entry_res_type) }?;
        if slot_type == res_type {
            if let Some(slot_bytes) = read_c_resref_16(slot_rr) {
                if pack_resref(&slot_bytes, res_type) == target {
                    return Some(slot_addr as isize);
                }
            }
        }
        idx = if idx + 1 == cap { 0 } else { idx + 1 };
    }

    Some(0)
}

unsafe fn find_key_fast(table: isize, resref: *const u8, res_type: u16) -> Option<isize> {
    let off = KeyTableOffsets::from_builds_for_find()?;
    unsafe { find_key_fast_with_offsets(table, resref, res_type, &off) }
}

unsafe extern "C" fn on_keytable_find_key(
    table: isize,
    resref: *const u8,
    res_type: u16,
) -> isize {
    if let Some(found) = unsafe { find_key_fast(table, resref, res_type) } {
        STAT_FIND_KEY_FAST.fetch_add(1, Ordering::Relaxed);
        return found;
    }
    STAT_FIND_KEY_FALLBACK.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) = unsafe { read_trampoline::<KeyTableFindKeyFn>(&KT_FIND_KEY_ORIG) } {
        unsafe { orig(table, resref, res_type) }
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// 5. CExoResMan::ServiceFromManifest prepared-statement + ZSTD_DCtx fast path
// ---------------------------------------------------------------------------

struct ShardConn {
    db: isize,
    stmt: isize,
}

struct NwsyncFastStore {
    epoch: u64,
    meta_db: isize,
    meta_stmt: isize,
    shards: Vec<ShardConn>,
    last_shard: usize,
}

static NWSYNC_STORE: LazyGlobal<SpinMutex<Option<NwsyncFastStore>>> = LazyGlobal::new();

#[inline]
fn nwsync_store() -> &'static SpinMutex<Option<NwsyncFastStore>> {
    NWSYNC_STORE.get_or_init(|| SpinMutex::new(None))
}

#[derive(Copy, Clone)]
struct SqliteZstdFns {
    open_v2: fns::Sqlite3OpenV2Fn,
    close_v2: fns::Sqlite3CloseV2Fn,
    prepare_v2: fns::Sqlite3PrepareV2Fn,
    exec: Option<fns::Sqlite3ExecFn>,
    busy_timeout: Option<fns::Sqlite3BusyTimeoutFn>,
    bind_text: fns::Sqlite3BindTextFn,
    bind_int: fns::Sqlite3BindIntFn,
    step: fns::Sqlite3StepFn,
    reset: fns::Sqlite3ResetFn,
    finalize: fns::Sqlite3FinalizeFn,
    column_text: fns::Sqlite3ColumnTextFn,
    column_blob: fns::Sqlite3ColumnBlobFn,
    column_bytes: fns::Sqlite3ColumnBytesFn,
    column_int64: Option<Sqlite3ColumnInt64Fn>,
    zstd_create: fns::ZstdCreateDCtxFn,
    zstd_decompress: fns::ZstdDecompressDCtxFn,
    resman_malloc: fns::ResManMallocFn,
}

fn resolve_sqlite_zstd_fns() -> Option<SqliteZstdFns> {
    let col_i64_addr = symbols::resolve_sym(SymId::Sqlite3ColumnInt64);
    let column_int64 = if col_i64_addr > 0 {
        Some(unsafe {
            core::mem::transmute::<*const (), Sqlite3ColumnInt64Fn>(
                core::ptr::with_exposed_provenance::<()>(col_i64_addr as usize),
            )
        })
    } else {
        None
    };
    Some(SqliteZstdFns {
        open_v2: fns::sqlite3_open_v2()?,
        close_v2: fns::sqlite3_close_v2()?,
        prepare_v2: fns::sqlite3_prepare_v2()?,
        exec: fns::sqlite3_exec(),
        busy_timeout: fns::sqlite3_busy_timeout(),
        bind_text: fns::sqlite3_bind_text()?,
        bind_int: fns::sqlite3_bind_int()?,
        step: fns::sqlite3_step()?,
        reset: fns::sqlite3_reset()?,
        finalize: fns::sqlite3_finalize()?,
        column_text: fns::sqlite3_column_text()?,
        column_blob: fns::sqlite3_column_blob()?,
        column_bytes: fns::sqlite3_column_bytes()?,
        column_int64,
        zstd_create: fns::zstd_create_d_ctx()?,
        zstd_decompress: fns::zstd_decompress_d_ctx()?,
        resman_malloc: fns::res_man_malloc()?,
    })
}

struct ZstdDctxLease {
    dctx: isize,
}

impl ZstdDctxLease {
    /// Non-blocking exclusive checkout of the shared `ZSTD_DCtx` handle.
    ///
    /// Returns `None` if another call is currently using the context or creation fails,
    /// allowing callers to fall back to the engine path without blocking or racing.
    fn try_acquire(create_fn: fns::ZstdCreateDCtxFn) -> Option<Self> {
        if ZSTD_DCTX_BUSY
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return None;
        }
        let mut dctx = GLOBAL_ZSTD_DCTX.load(Ordering::Acquire);
        if dctx == 0 {
            dctx = unsafe { create_fn() };
            if dctx == 0 {
                ZSTD_DCTX_BUSY.store(false, Ordering::Release);
                return None;
            }
            GLOBAL_ZSTD_DCTX.store(dctx, Ordering::Release);
        }
        Some(Self { dctx })
    }
}

impl Drop for ZstdDctxLease {
    #[inline]
    fn drop(&mut self) {
        ZSTD_DCTX_BUSY.store(false, Ordering::Release);
    }
}

unsafe fn close_nwsync_store(store: NwsyncFastStore, api: &SqliteZstdFns) {
    if store.meta_stmt != 0 {
        let _ = unsafe { (api.finalize)(store.meta_stmt) };
    }
    if store.meta_db != 0 {
        let _ = unsafe { (api.close_v2)(store.meta_db) };
    }
    for shard in store.shards {
        if shard.stmt != 0 {
            let _ = unsafe { (api.finalize)(shard.stmt) };
        }
        if shard.db != 0 {
            let _ = unsafe { (api.close_v2)(shard.db) };
        }
    }
}

/// Resolve the live NWSync directory path via `g_pExoBase->aliasList->GetAliasPath("NWSYNC")`
/// with fallback to `<userDir>/nwsync`.
unsafe fn resolve_nwsync_dir() -> Option<String> {
    let base_sym = symbols::resolve_sym(SymId::ExoBase);
    if base_sym <= 0 {
        return None;
    }
    let exo_base_ptr = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(
            base_sym as usize,
        ))
    };
    if !is_plausible_ptr(exo_base_ptr) {
        return None;
    }
    let exo_base = CExoBase::new(exo_base_ptr);

    // 1. Try `CExoAliasList::GetAliasPath("NWSYNC", 0)`.
    let alias_list = unsafe { exo_base.alias_list() };
    if !alias_list.is_null() {
        if let Some(get_alias) = fns::alias_get_path() {
            const NWSYNC_ALIAS: &[u8] = b"NWSYNC\0";
            #[repr(C)]
            struct BorrowedExoStr {
                buf: *const u8,
                len: u32,
                cap: u32,
            }
            let query = BorrowedExoStr {
                buf: NWSYNC_ALIAS.as_ptr(),
                len: 6,
                cap: 7,
            };
            let ret = unsafe { get_alias(alias_list.ptr, &query as *const _ as isize, 0) };
            if is_plausible_ptr(ret) {
                let (bytes, was_cut) = unsafe {
                    native::read_exo_bytes(
                        core::ptr::with_exposed_provenance::<u8>(ret as usize),
                        4096,
                    )
                };
                if !was_cut {
                    if let Ok(s) = core::str::from_utf8(bytes) {
                        let trimmed = s.trim_end_matches(['/', '\\']);
                        if !trimmed.is_empty() && fs_os::is_dir(trimmed) {
                            return Some(String::from(trimmed));
                        }
                    }
                }
            }
        }
    }

    // 2. Fallback: `<CExoBase::userDir>/nwsync`.
    let user_dir_ptr = exo_base.user_dir_ptr();
    if !user_dir_ptr.is_null() {
        let (bytes, was_cut) = unsafe { native::read_exo_bytes(user_dir_ptr.cast::<u8>(), 4096) };
        if !was_cut {
            if let Ok(s) = core::str::from_utf8(bytes) {
                let trimmed = s.trim_end_matches(['/', '\\']);
                if !trimmed.is_empty() {
                    let sep = if cfg!(target_os = "windows") {
                        "\\"
                    } else {
                        "/"
                    };
                    let mut p = String::with_capacity(trimmed.len() + 7);
                    p.push_str(trimmed);
                    p.push_str(sep);
                    p.push_str("nwsync");
                    if fs_os::is_dir(&p) {
                        return Some(p);
                    }
                }
            }
        }
    }

    None
}

unsafe fn open_ro_sqlite(path: &str, is_shard: bool, api: &SqliteZstdFns) -> Option<isize> {
    let mut nul_path = Vec::with_capacity(path.len() + 1);
    nul_path.extend_from_slice(path.as_bytes());
    nul_path.push(0);

    let mut db: isize = 0;
    let rc = unsafe {
        (api.open_v2)(
            nul_path.as_mut_ptr(),
            &mut db,
            SQLITE_OPEN_READONLY_NOMUTEX,
            core::ptr::null_mut(),
        )
    };
    if rc != SQLITE_OK || db == 0 {
        if db != 0 {
            let _ = unsafe { (api.close_v2)(db) };
        }
        return None;
    }

    if let Some(busy) = api.busy_timeout {
        let _ = unsafe { busy(db, 0) };
    }
    if let Some(exec) = api.exec {
        if is_shard {
            let mut pragmas = *b"PRAGMA query_only=ON;PRAGMA temp_store=MEMORY;PRAGMA cache_size=-16384;PRAGMA mmap_size=0;\0";
            let _ = unsafe {
                exec(
                    db,
                    pragmas.as_mut_ptr(),
                    0,
                    0,
                    core::ptr::null_mut(),
                )
            };
        } else {
            let mut pragmas = *b"PRAGMA query_only=ON;PRAGMA temp_store=MEMORY;PRAGMA cache_size=-16384;PRAGMA mmap_size=268435456;\0";
            let _ = unsafe {
                exec(
                    db,
                    pragmas.as_mut_ptr(),
                    0,
                    0,
                    core::ptr::null_mut(),
                )
            };
        }
    }
    Some(db)
}

unsafe fn prepare_sql(db: isize, sql_nul: &[u8], api: &SqliteZstdFns) -> Option<isize> {
    let mut stmt: isize = 0;
    let rc = unsafe {
        (api.prepare_v2)(
            db,
            sql_nul.as_ptr().cast_mut(),
            (sql_nul.len().saturating_sub(1)) as i32,
            &mut stmt,
            core::ptr::null_mut(),
        )
    };
    if rc != SQLITE_OK || stmt == 0 {
        if stmt != 0 {
            let _ = unsafe { (api.finalize)(stmt) };
        }
        return None;
    }
    Some(stmt)
}

fn join_nwsync_file(dir: &str, filename: &str) -> String {
    let sep = if cfg!(target_os = "windows") {
        '\\'
    } else {
        '/'
    };
    let mut out = String::with_capacity(dir.len() + 1 + filename.len());
    out.push_str(dir);
    if !dir.is_empty() && !dir.ends_with('/') && !dir.ends_with('\\') {
        out.push(sep);
    }
    out.push_str(filename);
    out
}

fn format_shard_filename(idx: usize) -> String {
    let mut s = String::from("nwsyncdata_");
    let mut tmp = [0u8; 20];
    let mut n = idx;
    let mut pos = tmp.len();
    if n == 0 {
        pos -= 1;
        tmp[pos] = b'0';
    } else {
        while n > 0 {
            pos -= 1;
            tmp[pos] = b'0' + ((n % 10) as u8);
            n /= 10;
        }
    }
    if let Ok(digits) = core::str::from_utf8(&tmp[pos..]) {
        s.push_str(digits);
    }
    s.push_str(".sqlite3");
    s
}

/// Open read-only SQLite connections and prepare lookup statements once per store epoch.
unsafe fn open_nwsync_store(epoch: u64, api: &SqliteZstdFns) -> Option<NwsyncFastStore> {
    let dir = unsafe { resolve_nwsync_dir() }?;
    let meta_path = join_nwsync_file(&dir, "nwsyncmeta.sqlite3");
    if !fs_os::path_exists(&meta_path) {
        return None;
    }

    let meta_db = unsafe { open_ro_sqlite(&meta_path, false, api) }?;
    const META_SQL: &[u8] =
        b"select resref_sha1 from manifest_resrefs where manifest_sha1 = ? and resref = ? and restype = ? limit 1\0";
    let Some(meta_stmt) = (unsafe { prepare_sql(meta_db, META_SQL, api) }) else {
        let _ = unsafe { (api.close_v2)(meta_db) };
        return None;
    };

    const SHARD_SQL: &[u8] = b"select size, data from resrefs where sha1 = ?\0";
    let mut shards = Vec::new();
    for idx in 0..MAX_NWSYNC_SHARDS {
        let shard_name = format_shard_filename(idx);
        let shard_path = join_nwsync_file(&dir, &shard_name);
        if !fs_os::path_exists(&shard_path) {
            continue;
        }
        if let Some(db) = unsafe { open_ro_sqlite(&shard_path, true, api) } {
            if let Some(stmt) = unsafe { prepare_sql(db, SHARD_SQL, api) } {
                shards.push(ShardConn { db, stmt });
            } else {
                let _ = unsafe { (api.close_v2)(db) };
            }
        }
    }

    if shards.is_empty() {
        let _ = unsafe { (api.finalize)(meta_stmt) };
        let _ = unsafe { (api.close_v2)(meta_db) };
        return None;
    }

    Some(NwsyncFastStore {
        epoch,
        meta_db,
        meta_stmt,
        shards,
        last_shard: 0,
    })
}

/// Locate the 40-byte lowercase manifest SHA-1 owning `table_id` inside `resman`'s key tables.
unsafe fn find_manifest_sha1(resman: isize, table_id: u32) -> Option<[u8; SHA1_HEX_LEN + 1]> {
    let reg = builds::global();
    if !reg.has_offset(LayoutId::ResManKeyTables)
        || !reg.has_offset(LayoutId::ResManKeyTableCount)
        || !reg.has_offset(LayoutId::KeyTableId)
    {
        return None;
    }
    let tables_ptr = unsafe { read_field::<isize>(resman, LayoutId::ResManKeyTables) }?;
    let count_i32 = unsafe { read_field::<i32>(resman, LayoutId::ResManKeyTableCount) }?;
    if count_i32 <= 0 || count_i32 > 4096 || !is_plausible_ptr(tables_ptr) {
        return None;
    }

    for i in 0..(count_i32 as usize) {
        let off = i.checked_mul(core::mem::size_of::<isize>())?;
        let table_ptr = unsafe { read_at_offset::<isize>(tables_ptr as usize, off) }?;
        if !is_plausible_ptr(table_ptr) {
            continue;
        }
        let kt = CExoKeyTable::new(table_ptr);
        if unsafe { kt.kind() } != KEY_TABLE_KIND_MANIFEST {
            continue;
        }
        let id = unsafe { read_field::<u32>(table_ptr, LayoutId::KeyTableId) }?;
        if id != table_id {
            continue;
        }
        let (name_bytes, was_cut) =
            unsafe { native::read_exo_bytes(kt.name_ptr().cast::<u8>(), 64) };
        if was_cut || !is_valid_sha1_hex(name_bytes) {
            return None;
        }
        let mut out = [0u8; SHA1_HEX_LEN + 1];
        for j in 0..SHA1_HEX_LEN {
            out[j] = fold_ascii_lower(name_bytes[j]);
        }
        out[SHA1_HEX_LEN] = 0;
        return Some(out);
    }

    None
}

/// Attempt to service a manifest `CRes*` using cached SQLite prepared statements + reusable `ZSTD_DCtx`.
///
/// Returns `Some(ok)` when fully handled (including `OnResourceServiced` + `CRes::status` update),
/// or `None` to fall back cleanly to the next hook chain slot.
unsafe fn try_service_from_manifest_fast(resman: isize, res_ptr: isize) -> Option<i32> {
    if !nwsync_on() || !is_plausible_ptr(resman) || !is_plausible_ptr(res_ptr) {
        return None;
    }
    let api = resolve_sqlite_zstd_fns()?;

    let cres = CRes::new(res_ptr);
    if (unsafe { cres.status() } & 4) != 0 {
        return None;
    }
    let key_entry_ptr = unsafe { cres.key_entry() };
    if !is_plausible_ptr(key_entry_ptr) {
        return None;
    }

    let entry = CKeyTableEntry::new(key_entry_ptr);
    let res_type = unsafe { entry.res_type() };
    let raw_ref = read_c_resref_16(entry.res_ref_ptr())?;
    let mut resref_lo = [0u8; RESREF_WIRE_LEN];
    let resref_len = format_resref_lower(&raw_ref, &mut resref_lo);
    if resref_len == 0 {
        return None;
    }

    let res_id_ptr = entry.res_id_ptr();
    if res_id_ptr.is_null() {
        return None;
    }
    // `RESID` layout: `[0]=sourceKind, [1]=fileIndex, [2]=tableID, [3]=itemID`.
    let table_id = unsafe { core::ptr::read_unaligned(res_id_ptr.add(2)) };
    let manifest_sha1 = unsafe { find_manifest_sha1(resman, table_id) }?;

    // Check out the cached store without holding the mutex across SQLite/Zstd/engine calls.
    let epoch = NWSYNC_EPOCH.load(Ordering::Acquire);
    let existing = nwsync_store().lock().take();
    let mut store = match existing {
        Some(s) if s.epoch == epoch => s,
        Some(stale) => {
            unsafe { close_nwsync_store(stale, &api) };
            unsafe { open_nwsync_store(epoch, &api) }?
        }
        None => unsafe { open_nwsync_store(epoch, &api) }?,
    };

    // Step 1: resolve `(manifest_sha1, resref, restype) -> resref_sha1` via cached `meta_stmt`.
    let mut resref_sha1 = [0u8; SHA1_HEX_LEN + 1];
    let mut got_sha1 = false;
    unsafe {
        let _ = (api.reset)(store.meta_stmt);
        let b1 = (api.bind_text)(
            store.meta_stmt,
            1,
            manifest_sha1.as_ptr().cast_mut(),
            SHA1_HEX_LEN as i32,
            SQLITE_TRANSIENT,
        );
        let b2 = (api.bind_text)(
            store.meta_stmt,
            2,
            resref_lo.as_ptr().cast_mut(),
            resref_len as i32,
            SQLITE_TRANSIENT,
        );
        let b3 = (api.bind_int)(store.meta_stmt, 3, res_type as i32);
        if b1 == SQLITE_OK && b2 == SQLITE_OK && b3 == SQLITE_OK {
            if (api.step)(store.meta_stmt) == SQLITE_ROW {
                let col_ptr = (api.column_text)(store.meta_stmt, 0);
                let col_len = (api.column_bytes)(store.meta_stmt, 0);
                if !col_ptr.is_null() && col_len == SHA1_HEX_LEN as i32 {
                    let slice = core::slice::from_raw_parts(col_ptr, SHA1_HEX_LEN);
                    if is_valid_sha1_hex(slice) {
                        for j in 0..SHA1_HEX_LEN {
                            resref_sha1[j] = fold_ascii_lower(slice[j]);
                        }
                        resref_sha1[SHA1_HEX_LEN] = 0;
                        got_sha1 = true;
                    }
                }
            }
        }
        let _ = (api.reset)(store.meta_stmt);
    }

    let put_back_or_close = |store: NwsyncFastStore| {
        if NWSYNC_EPOCH.load(Ordering::Acquire) == store.epoch {
            let mut slot = nwsync_store().lock();
            if slot.is_none() && NWSYNC_EPOCH.load(Ordering::Acquire) == store.epoch {
                *slot = Some(store);
                return;
            }
        }
        unsafe { close_nwsync_store(store, &api) };
    };

    if !got_sha1 {
        put_back_or_close(store);
        return None;
    }

    // Step 2: probe data shards starting from `last_shard` and decompress directly into `CRes::data`.
    let shard_count = store.shards.len();
    let start_shard = if store.last_shard < shard_count {
        store.last_shard
    } else {
        0
    };
    let mut loaded_into_cres = false;

    for step_idx in 0..shard_count {
        let shard_idx = (start_shard + step_idx) % shard_count;
        let stmt = store.shards[shard_idx].stmt;
        unsafe {
            let _ = (api.reset)(stmt);
            let bind_rc = (api.bind_text)(
                stmt,
                1,
                resref_sha1.as_ptr().cast_mut(),
                SHA1_HEX_LEN as i32,
                SQLITE_TRANSIENT,
            );
            if bind_rc != SQLITE_OK {
                let _ = (api.reset)(stmt);
                continue;
            }
            if (api.step)(stmt) != SQLITE_ROW {
                let _ = (api.reset)(stmt);
                continue;
            }

            let blob_ptr = (api.column_blob)(stmt, 1);
            let blob_len_i32 = (api.column_bytes)(stmt, 1);

            // Column 0 records the stored blob byte count; verify it matches `sqlite3_column_bytes`
            // when `sqlite3_column_int64` is resolved.
            let mut size_col_ok = blob_len_i32 > 0;
            if size_col_ok {
                if let Some(col_i64) = api.column_int64 {
                    let declared = col_i64(stmt, 0);
                    if declared <= 0 || declared != blob_len_i32 as i64 {
                        size_col_ok = false;
                    }
                }
            }

            if size_col_ok && !blob_ptr.is_null() {
                let blob_slice =
                    core::slice::from_raw_parts(blob_ptr.cast::<u8>(), blob_len_i32 as usize);
                if let Ok(hdr) =
                    parse_nw_compressed_header(blob_slice, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES)
                {
                    let plain_size = hdr.uncompressed_size;
                    let supported = matches!(
                        hdr.algo,
                        NwCompressedAlgo::Zstd | NwCompressedAlgo::None
                    );
                    if supported && plain_size <= i32::MAX as u32 {
                        let payload =
                            &blob_slice[hdr.payload_offset..hdr.payload_offset + hdr.payload_len];
                        let plain_len = plain_size as usize;
                        match hdr.algo {
                            NwCompressedAlgo::None => {
                                // Allocate through `CExoResMan::Malloc` (no mutex held) and
                                // restore `CRes::size` if allocation fails.
                                let prev_size = cres.size();
                                cres.set_size(plain_size as i32);
                                let malloc_ok = (api.resman_malloc)(resman, res_ptr);
                                let dst_ptr = cres.data();
                                if malloc_ok != 0 && is_plausible_ptr(dst_ptr) {
                                    let dst = core::ptr::with_exposed_provenance_mut::<u8>(
                                        dst_ptr as usize,
                                    );
                                    core::ptr::copy_nonoverlapping(payload.as_ptr(), dst, plain_len);
                                    loaded_into_cres = true;
                                } else {
                                    cres.set_size(prev_size);
                                }
                            }
                            NwCompressedAlgo::Zstd => {
                                // Decompress into a temporary buffer before calling `CExoResMan::Malloc`
                                // so a corrupt or truncated frame never leaks an engine allocation or
                                // decrements `m_nAvailableMemory`.
                                let mut decoded_ok = None;
                                if let Some(lease) = ZstdDctxLease::try_acquire(api.zstd_create) {
                                    // The declared size comes from the blob header: allocate fallibly
                                    // so a hostile size falls back to stock instead of aborting.
                                    let mut tmp: Vec<u8> = Vec::new();
                                    if tmp.try_reserve_exact(plain_len).is_ok() {
                                        tmp.resize(plain_len, 0u8);
                                        let written = (api.zstd_decompress)(
                                            lease.dctx,
                                            tmp.as_mut_ptr().cast::<c_void>(),
                                            plain_len,
                                            payload.as_ptr().cast_mut().cast::<c_void>(),
                                            payload.len(),
                                        );
                                        if written == plain_len {
                                            decoded_ok = Some(tmp);
                                        }
                                    }
                                    drop(lease);
                                }
                                if let Some(tmp) = decoded_ok {
                                    let prev_size = cres.size();
                                    cres.set_size(plain_size as i32);
                                    let malloc_ok = (api.resman_malloc)(resman, res_ptr);
                                    let dst_ptr = cres.data();
                                    if malloc_ok != 0 && is_plausible_ptr(dst_ptr) {
                                        let dst = core::ptr::with_exposed_provenance_mut::<u8>(
                                            dst_ptr as usize,
                                        );
                                        core::ptr::copy_nonoverlapping(
                                            tmp.as_ptr(),
                                            dst,
                                            plain_len,
                                        );
                                        loaded_into_cres = true;
                                    } else {
                                        cres.set_size(prev_size);
                                    }
                                }
                            }
                            NwCompressedAlgo::Zlib => {}
                        }
                    }
                }
            }

            let _ = (api.reset)(stmt);
        }
        store.last_shard = shard_idx;
        break;
    }

    // Return `store` before invoking `CRes::OnResourceServiced` (closing it if epoch moved).
    put_back_or_close(store);

    if !loaded_into_cres {
        return None;
    }

    let ok = unsafe { cres.on_resource_serviced() };
    let cur_status = unsafe { cres.status() };
    let next_status = if ok != 0 {
        cur_status | 4
    } else {
        cur_status & !4
    };
    unsafe { cres.set_status(next_status) };
    STAT_MANIFEST_FAST.fetch_add(1, Ordering::Relaxed);
    Some(ok)
}

unsafe extern "C" fn on_service_from_manifest(resman: isize, res_ptr: isize) -> i32 {
    if let Some(_guard) = DepthGuard::enter(&MANIFEST_DEPTH) {
        if let Some(ok) = unsafe { try_service_from_manifest_fast(resman, res_ptr) } {
            return ok;
        }
    }
    STAT_MANIFEST_FALLBACK.fetch_add(1, Ordering::Relaxed);
    if let Some(next) = unsafe { read_slot::<ServiceFromManifestFn>(&SERVICE_MANIFEST_SLOT) } {
        unsafe { next(resman, res_ptr) }
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// 6. CExoEncapsulatedFile::ReadResource direct range-read fast path
// ---------------------------------------------------------------------------

unsafe fn try_encap_read_resource_fast(
    encap: isize,
    item_id: u32,
    buf: *mut u8,
    req_size: u32,
    offset_arg: u32,
) -> Option<u32> {
    if offset_arg != 0 || !encap_on() || !is_plausible_ptr(encap) || buf.is_null() {
        return None;
    }
    let reg = builds::global();
    if !reg.has_offset(LayoutId::EncapFileLoaded)
        || !reg.has_offset(LayoutId::EncapHeaderLoaded)
        || !reg.has_offset(LayoutId::EncapHeader)
        || !reg.has_offset(LayoutId::EncapHeaderEntryCount)
        || !reg.has_offset(LayoutId::EncapFileSize)
        || !reg.has_offset(LayoutId::EncapFileObj)
        || !reg.has_offset(LayoutId::EncapFileEntries)
        || !reg.has_offset(LayoutId::ExoFileInternal)
        || !reg.has_offset(LayoutId::ExoFileInternalMode)
        || !reg.has_offset(LayoutId::ExoFileInternalResolvedName)
    {
        return None;
    }

    let loaded = unsafe { read_field::<i32>(encap, LayoutId::EncapFileLoaded) }?;
    let hdr_loaded = unsafe { read_field::<i32>(encap, LayoutId::EncapHeaderLoaded) }?;
    if loaded == 0 || hdr_loaded == 0 {
        return Some(0);
    }

    let hdr_ptr = unsafe { read_field::<isize>(encap, LayoutId::EncapHeader) }?;
    let entries_ptr = unsafe { CExoEncapsulatedFile::new(encap).entries() };
    if !is_plausible_ptr(hdr_ptr) || !is_plausible_ptr(entries_ptr) {
        return None;
    }

    let entry_count = unsafe { read_field::<u32>(hdr_ptr, LayoutId::EncapHeaderEntryCount) }?;
    if item_id >= entry_count {
        return Some(0);
    }

    let entry = ErfResListEntry::new(entries_ptr).at(item_id as isize);
    if unsafe { entry.compressed() } != 0 {
        return None;
    }
    let entry_offset = unsafe { entry.offset() } as u32;
    let entry_size = unsafe { entry.stored_size() } as u32;

    let file_obj = unsafe { read_field::<isize>(encap, LayoutId::EncapFileObj) }?;
    let internal = unsafe { read_field::<isize>(file_obj, LayoutId::ExoFileInternal) }?;
    let mode = unsafe { read_field::<i32>(internal, LayoutId::ExoFileInternalMode) }?;
    if mode != EXO_FILE_MODE_DISK {
        return None;
    }

    let path_field_addr = field_addr(internal, LayoutId::ExoFileInternalResolvedName)?;
    let (path_bytes, was_cut) = unsafe {
        native::read_exo_bytes(
            core::ptr::with_exposed_provenance::<u8>(path_field_addr),
            4096,
        )
    };
    if was_cut {
        return None;
    }
    let path_str = core::str::from_utf8(path_bytes).ok()?;
    if path_str.is_empty() {
        return None;
    }

    let raw_file_size = unsafe { read_field::<u32>(encap, LayoutId::EncapFileSize) }? as u64;
    let file_size = if raw_file_size > 0 {
        raw_file_size
    } else {
        fs_os::file_stat(path_str)?.1
    };

    let (offset, len) = validate_encap_read(file_size, entry_offset, entry_size, req_size)?;
    if len == 0 {
        return Some(0);
    }

    let bytes = fs_os::read_file_range(path_str, offset, len)?;
    if bytes.len() != len {
        return None;
    }
    // SAFETY: Caller supplies writable `buf` of at least `req_size >= len` bytes.
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, len) };
    STAT_ENCAP_FAST.fetch_add(1, Ordering::Relaxed);
    Some(len as u32)
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_encap_read_resource_sysv(
    encap: isize,
    resid_lo: u64,
    resid_hi: u64,
    buf: *mut u8,
    size: u32,
    offset_arg: u32,
) -> u32 {
    let item_id = (resid_hi >> 32) as u32;
    if let Some(n) =
        unsafe { try_encap_read_resource_fast(encap, item_id, buf, size, offset_arg) }
    {
        return n;
    }
    STAT_ENCAP_FALLBACK.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) = unsafe { read_trampoline::<EncapReadResourceFn>(&ENCAP_READ_ORIG) } {
        unsafe { orig(encap, resid_lo, resid_hi, buf, size, offset_arg) }
    } else {
        0
    }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_encap_read_resource_win64(
    encap: isize,
    resid_ptr: *const u32,
    buf: *mut u8,
    size: u32,
    offset_arg: u32,
) -> u32 {
    if !resid_ptr.is_null() {
        let item_id = unsafe { core::ptr::read_unaligned(resid_ptr.add(3)) };
        if let Some(n) =
            unsafe { try_encap_read_resource_fast(encap, item_id, buf, size, offset_arg) }
        {
            return n;
        }
    }
    STAT_ENCAP_FALLBACK.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) = unsafe { read_trampoline::<EncapReadResourceFn>(&ENCAP_READ_ORIG) } {
        unsafe { orig(encap, resid_ptr, buf, size, offset_arg) }
    } else {
        0
    }
}

/// Reset all global hook/cache/counter state for isolated unit/Miri tests.
pub fn reset_for_test() {
    INIT_DONE.store(false, Ordering::Release);
    ARMED.store(false, Ordering::Release);
    GET_OVERRIDE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    ADD_OVERRIDE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    REMOVE_OVERRIDE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    CLEAR_OVERRIDES_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    GET_KEY_ENTRY_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    ADD_KEY_TABLE_SLOT.store(core::ptr::null_mut(), Ordering::Release);
    ADD_MANIFEST_SLOT.store(core::ptr::null_mut(), Ordering::Release);
    REMOVE_MANIFEST_SLOT.store(core::ptr::null_mut(), Ordering::Release);
    SERVICE_MANIFEST_SLOT.store(core::ptr::null_mut(), Ordering::Release);
    KT_FIND_KEY_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    KT_REBUILD_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    KT_BUILD_NEW_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    KT_DESTROY_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    KT_ADD_KEY_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    ENCAP_READ_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    OVERRIDE_MUTATION_HOOKS_OK.store(false, Ordering::Release);
    OVERRIDES_MAY_EXIST.store(false, Ordering::Release);
    INDEX_MUTATION_HOOKS_OK.store(false, Ordering::Release);
    MANIFEST_DEPTH.store(0, Ordering::Release);
    KEY_ENTRY_DEPTH.store(0, Ordering::Release);
    if let Some(lock) = INDEX_CACHE.get() {
        let mut c = lock.lock();
        c.valid = false;
        c.resman = 0;
        c.attached_tables.clear();
    }
    stats_reset();
}

// ---------------------------------------------------------------------------
// Service registration and initialization
// ---------------------------------------------------------------------------

/// Install all available `PerfResMan` hooks on `ctx`.
///
/// Each subsystem activates independently when its required symbols resolve, so an unavailable
/// hook on a given build degrades gracefully without disabling the remaining fast paths.
pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if INIT_DONE.load(Ordering::Acquire) {
        return ARMED.load(Ordering::Acquire);
    }

    let _ = index_cache();
    let _ = nwsync_store();

    // 1. GetOverride + override mutation hooks.
    let add_ov = ctx.hooks.install_sym(
        SymId::ResManAddOverride,
        on_add_override as *const () as usize as isize,
    );
    let rem_ov = ctx.hooks.install_sym(
        SymId::ResManRemoveOverride,
        on_remove_override as *const () as usize as isize,
    );
    let clr_ov = ctx.hooks.install_sym(
        SymId::ResManClearOverrides,
        on_clear_overrides as *const () as usize as isize,
    );
    let ok_add_ov = store_trampoline(&ADD_OVERRIDE_ORIG, add_ov);
    let _ = store_trampoline(&REMOVE_OVERRIDE_ORIG, rem_ov);
    let ok_clr_ov = store_trampoline(&CLEAR_OVERRIDES_ORIG, clr_ov);
    OVERRIDE_MUTATION_HOOKS_OK.store(ok_add_ov && ok_clr_ov, Ordering::Release);

    #[cfg(target_os = "windows")]
    let get_ov_handler = on_get_override_win64 as *const () as usize as isize;
    #[cfg(not(target_os = "windows"))]
    let get_ov_handler = on_get_override_itanium as *const () as usize as isize;
    let get_ov = ctx
        .hooks
        .install_sym(SymId::ResManGetOverride, get_ov_handler);
    let ok_get_ov = store_trampoline(&GET_OVERRIDE_ORIG, get_ov);

    // 2. GetKeyEntry unified flat index + mutation hooks.
    let get_ke = ctx.hooks.install_sym(
        SymId::ResManGetKeyEntry,
        on_get_key_entry as *const () as usize as isize,
    );
    let ok_get_ke = store_trampoline(&GET_KEY_ENTRY_ORIG, get_ke);

    let add_kt_slot = ctx.hooks.chain_sym(
        SymId::ResManAddKeyTable,
        on_add_key_table as *const () as usize as isize,
        CHAIN_PRIORITY,
    );
    ADD_KEY_TABLE_SLOT.store(add_kt_slot.cast::<c_void>(), Ordering::Release);

    let add_mf_slot = ctx.hooks.chain_sym(
        SymId::ResManAddManifest,
        on_add_manifest as *const () as usize as isize,
        CHAIN_PRIORITY,
    );
    ADD_MANIFEST_SLOT.store(add_mf_slot.cast::<c_void>(), Ordering::Release);

    let rem_mf_slot = ctx.hooks.chain_sym(
        SymId::ResManRemoveManifest,
        on_remove_manifest as *const () as usize as isize,
        CHAIN_PRIORITY,
    );
    REMOVE_MANIFEST_SLOT.store(rem_mf_slot.cast::<c_void>(), Ordering::Release);

    let kt_reb = ctx.hooks.install_sym(
        SymId::KeyTableRebuildTable,
        on_keytable_rebuild as *const () as usize as isize,
    );
    let ok_kt_reb = store_trampoline(&KT_REBUILD_ORIG, kt_reb);

    let kt_build = ctx.hooks.install_sym(
        SymId::KeyTableBuildNewTable,
        on_keytable_build_new as *const () as usize as isize,
    );
    let ok_kt_build = store_trampoline(&KT_BUILD_NEW_ORIG, kt_build);

    let kt_dest = ctx.hooks.install_sym(
        SymId::KeyTableDestroyTable,
        on_keytable_destroy as *const () as usize as isize,
    );
    let ok_kt_dest = store_trampoline(&KT_DESTROY_ORIG, kt_dest);

    #[cfg(target_os = "windows")]
    let add_key_handler = on_keytable_add_key_win64 as *const () as usize as isize;
    #[cfg(not(target_os = "windows"))]
    let add_key_handler = on_keytable_add_key_sysv as *const () as usize as isize;
    let kt_add = ctx
        .hooks
        .install_sym(SymId::KeyTableAddKey, add_key_handler);
    let ok_kt_add = store_trampoline(&KT_ADD_KEY_ORIG, kt_add);

    INDEX_MUTATION_HOOKS_OK.store(
        !add_kt_slot.is_null() && ok_kt_reb && ok_kt_build && ok_kt_dest && ok_kt_add,
        Ordering::Release,
    );

    // 3. CExoKeyTable::FindKey fast path.
    let kt_find = ctx.hooks.install_sym(
        SymId::KeyTableFindKey,
        on_keytable_find_key as *const () as usize as isize,
    );
    let ok_find = store_trampoline(&KT_FIND_KEY_ORIG, kt_find);

    // 4. CExoResMan::ServiceFromManifest fast path (chained below Alloy's NwSyncReader).
    let mf_slot = ctx.hooks.chain_sym(
        SymId::ResManServiceFromManifest,
        on_service_from_manifest as *const () as usize as isize,
        CHAIN_PRIORITY,
    );
    SERVICE_MANIFEST_SLOT.store(mf_slot.cast::<c_void>(), Ordering::Release);
    let ok_mf = !mf_slot.is_null();

    // 5. CExoEncapsulatedFile::ReadResource fast path (platform-split RESID).
    #[cfg(target_os = "windows")]
    let encap_handler = on_encap_read_resource_win64 as *const () as usize as isize;
    #[cfg(not(target_os = "windows"))]
    let encap_handler = on_encap_read_resource_sysv as *const () as usize as isize;
    let encap_orig = ctx
        .hooks
        .install_sym(SymId::EncapReadResource, encap_handler);
    let ok_encap = store_trampoline(&ENCAP_READ_ORIG, encap_orig);

    let armed = ok_get_ov || ok_get_ke || ok_find || ok_mf || ok_encap;
    ARMED.store(armed, Ordering::Release);
    if armed {
        INIT_DONE.store(true, Ordering::Release);
        ctx.log.info("PerfResMan: active");
    }

    armed
}

/// Pure-Rust `RustService` wrapper for `PerfResMan`.
pub struct PerfResManService;

impl RustService for PerfResManService {
    fn name(&self) -> &'static str {
        "PerfResMan"
    }

    fn init_order(&self) -> i32 {
        50
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let _ = init(ctx);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes tests that mutate process-global stats or Zstd lease state.
    static TEST_SERIAL: SpinMutex<()> = SpinMutex::new(());

    #[test]
    fn format_shard_filename_produces_expected_names() {
        assert_eq!(format_shard_filename(0), "nwsyncdata_0.sqlite3");
        assert_eq!(format_shard_filename(7), "nwsyncdata_7.sqlite3");
        assert_eq!(format_shard_filename(10), "nwsyncdata_10.sqlite3");
        assert_eq!(format_shard_filename(63), "nwsyncdata_63.sqlite3");
    }

    #[test]
    fn join_nwsync_file_handles_empty_and_trailing_separators() {
        let joined = join_nwsync_file("/tmp/nwsync/", "nwsyncmeta.sqlite3");
        assert!(joined.ends_with("nwsyncmeta.sqlite3"));
        assert!(!joined.contains("//"));

        let joined2 = join_nwsync_file("/tmp/nwsync", "nwsyncmeta.sqlite3");
        assert!(joined2.ends_with("nwsyncmeta.sqlite3"));

        let joined3 = join_nwsync_file("C:\\nwsync\\", "nwsyncdata_0.sqlite3");
        assert_eq!(joined3, "C:\\nwsync\\nwsyncdata_0.sqlite3");

        let empty_dir = join_nwsync_file("", "nwsyncmeta.sqlite3");
        assert_eq!(empty_dir, "nwsyncmeta.sqlite3");
    }

    #[test]
    fn depth_guard_blocks_reentrancy_and_restores_on_drop() {
        static TEST_DEPTH: AtomicI32 = AtomicI32::new(0);
        {
            let g1 = DepthGuard::enter(&TEST_DEPTH);
            assert!(g1.is_some());
            assert!(DepthGuard::enter(&TEST_DEPTH).is_none());
            assert_eq!(TEST_DEPTH.load(Ordering::Acquire), 1);
        }
        assert_eq!(TEST_DEPTH.load(Ordering::Acquire), 0);
        assert!(DepthGuard::enter(&TEST_DEPTH).is_some());
        assert_eq!(TEST_DEPTH.load(Ordering::Acquire), 0);
    }

    #[test]
    fn invalidate_index_advances_generation() {
        let _guard = TEST_SERIAL.lock();
        let before = RESMAN_GEN.load(Ordering::Acquire);
        invalidate_index();
        assert_eq!(RESMAN_GEN.load(Ordering::Acquire), before + 1);
    }

    #[test]
    fn stats_snapshot_and_reset_roundtrip() {
        let _guard = TEST_SERIAL.lock();
        stats_reset();
        STAT_OVERRIDE_FAST.fetch_add(3, Ordering::Relaxed);
        STAT_KEY_ENTRY_HITS.fetch_add(5, Ordering::Relaxed);
        let snap = stats_snapshot();
        assert_eq!(snap.override_fast_hits, 3);
        assert_eq!(snap.key_entry_hits, 5);
        stats_reset();
        let after = stats_snapshot();
        assert_eq!(after.override_fast_hits, 0);
        assert_eq!(after.key_entry_hits, 0);
    }

    #[test]
    fn copy_override_wire_safe_handles_identical_and_overlapping_buffers() {
        // Identical pointer (`sret == resref`) with NUL + dirty tail bytes.
        let mut same = [0xAAu8; RESREF_WIRE_LEN];
        same[..6].copy_from_slice(b"AbC_01");
        same[6] = 0;
        let ptr = same.as_mut_ptr();
        unsafe { copy_override_wire_safe(ptr, ptr as *const u8) };
        assert_eq!(&same[..6], b"AbC_01");
        assert!(same[6..RESREF_WIRE_LEN].iter().all(|&b| b == 0));

        // Forward overlap (`sret == resref + 1`).
        let mut fwd = [0xFFu8; RESREF_WIRE_LEN + 2];
        fwd[..16].copy_from_slice(b"0123456789ABCDEF");
        fwd[16] = 0;
        let base = fwd.as_mut_ptr();
        unsafe { copy_override_wire_safe(base.add(1), base as *const u8) };
        assert_eq!(&fwd[1..17], b"0123456789ABCDEF");
        assert_eq!(fwd[17], 0);

        // Backward overlap (`sret == resref - 1`).
        let mut bwd = [0xEEu8; RESREF_WIRE_LEN + 2];
        bwd[1..9].copy_from_slice(b"hero_mdl");
        bwd[9] = 0;
        let base2 = bwd.as_mut_ptr();
        unsafe { copy_override_wire_safe(base2, base2.add(1) as *const u8) };
        assert_eq!(&bwd[..8], b"hero_mdl");
        assert!(bwd[8..RESREF_WIRE_LEN].iter().all(|&b| b == 0));
    }

    #[test]
    fn zstd_dctx_lease_enforces_exclusivity_and_handles_failed_init() {
        let _guard = TEST_SERIAL.lock();
        let saved_ctx = GLOBAL_ZSTD_DCTX.swap(0, Ordering::AcqRel);
        ZSTD_DCTX_BUSY.store(false, Ordering::Release);

        unsafe extern "C" fn fail_create() -> isize {
            0
        }
        unsafe extern "C" fn ok_create() -> isize {
            0x1234_5678
        }

        // Failed creation releases the busy flag immediately.
        assert!(ZstdDctxLease::try_acquire(fail_create).is_none());
        assert!(!ZSTD_DCTX_BUSY.load(Ordering::Acquire));

        // Successful creation caches the handle and blocks concurrent checkout until drop.
        {
            let lease = ZstdDctxLease::try_acquire(ok_create).expect("initial acquire");
            assert_eq!(lease.dctx, 0x1234_5678);
            assert!(ZstdDctxLease::try_acquire(ok_create).is_none());
        }
        // Subsequent acquire reuses cached handle without re-calling create.
        {
            let lease2 = ZstdDctxLease::try_acquire(fail_create).expect("reused acquire");
            assert_eq!(lease2.dctx, 0x1234_5678);
        }

        GLOBAL_ZSTD_DCTX.store(saved_ctx, Ordering::Release);
    }

    #[test]
    fn ptr_resref_fingerprint_and_null_guards() {
        assert!(!is_plausible_ptr(0));
        assert!(!is_plausible_ptr((MIN_VALID_PTR - 1) as isize));
        assert!(is_plausible_ptr(MIN_VALID_PTR as isize));
        assert!(is_plausible_ptr(isize::MAX));
        assert!(!is_plausible_ptr(-1isize)); // sentinel `-1` near usize::MAX must be rejected
        assert!(!is_plausible_ptr(-(MIN_VALID_PTR as isize) + 1));

        assert_eq!(read_c_resref_16(core::ptr::null()), None);
        assert_eq!(
            read_c_resref_16(core::ptr::without_provenance::<u8>(MIN_VALID_PTR - 1)),
            None
        );

        let raw = *b"nw_default01\0\0\0\0";
        assert_eq!(read_c_resref_16(raw.as_ptr()), Some(raw));

        // `mix_fp` distinguishes order and single-bit differences.
        let f1 = mix_fp(mix_fp(0xCBF2_9CE4_8422_2325, 1), 2);
        let f2 = mix_fp(mix_fp(0xCBF2_9CE4_8422_2325, 2), 1);
        let f3 = mix_fp(mix_fp(0xCBF2_9CE4_8422_2325, 1), 3);
        assert_ne!(f1, f2);
        assert_ne!(f1, f3);

        // Null / sentinel guards on fast-path entrypoints never dereference invalid memory.
        assert!(!unsafe { try_get_override_fast(core::ptr::null_mut(), 0, core::ptr::null()) });
        assert_eq!(unsafe { find_key_fast(0, core::ptr::null(), 2002) }, None);
        assert_eq!(unsafe { try_service_from_manifest_fast(0, 0) }, None);
        assert_eq!(
            unsafe { try_encap_read_resource_fast(0, 0, core::ptr::null_mut(), 64, 0) },
            None
        );
    }

    #[test]
    fn unattached_table_add_key_does_not_invalidate_attached_index() {
        let _guard = TEST_SERIAL.lock();

        // Simulate a built index tracking one attached key table (`0x10000`).
        // During `CExoResMan::AddKeyTable`, `BuildNewTable` calls `AddKey` thousands of times on
        // a brand-new `CExoKeyTable` (`0x20000`) that is NOT yet in `m_pKeyTables`, and each
        // `AddKey(..., check_dups=1)` calls back into `GetKeyEntry`. Invalidating `RESMAN_GEN`
        // for that unattached table causes O(N^2) full index rebuilds during boot.
        let attached_table: isize = 0x10_0000;
        let unattached_table: isize = 0x20_0000;
        let saved_build_orig = KT_BUILD_NEW_ORIG.swap(core::ptr::null_mut(), Ordering::AcqRel);
        let saved_add_orig = KT_ADD_KEY_ORIG.swap(core::ptr::null_mut(), Ordering::AcqRel);

        let gen_before = RESMAN_GEN.load(Ordering::Acquire);
        {
            let mut cache = index_cache().lock();
            cache.resman = 0x30_0000;
            cache.epoch = gen_before;
            cache.fingerprint = 0xABCD_1234;
            cache.attached_tables.clear();
            cache.attached_tables.push(attached_table);
            cache.valid = true;
        }

        // Calling `BuildNewTable` and 256 `AddKey`s on an unattached table must not bump
        // `RESMAN_GEN` or invalidate the attached index.
        unsafe {
            let _ = on_keytable_build_new(unattached_table, 0, 0, 1, 1, 0);
            for _ in 0..256 {
                #[cfg(not(target_os = "windows"))]
                let _ = on_keytable_add_key_sysv(unattached_table, core::ptr::null(), 2002, 0, 0, 1);
                #[cfg(target_os = "windows")]
                let _ = on_keytable_add_key_win64(
                    unattached_table,
                    core::ptr::null(),
                    2002,
                    core::ptr::null(),
                    1,
                );
            }
        }
        let gen_after_unattached = RESMAN_GEN.load(Ordering::Acquire);
        let valid_after_unattached = index_cache().lock().valid;

        // Mutating an attached table via `AddKey` MUST invalidate the index and bump `RESMAN_GEN`.
        unsafe {
            #[cfg(not(target_os = "windows"))]
            let _ = on_keytable_add_key_sysv(attached_table, core::ptr::null(), 2002, 0, 0, 1);
            #[cfg(target_os = "windows")]
            let _ = on_keytable_add_key_win64(
                attached_table,
                core::ptr::null(),
                2002,
                core::ptr::null(),
                1,
            );
        }
        let gen_after_attached_add = RESMAN_GEN.load(Ordering::Acquire);
        let valid_after_attached_add = index_cache().lock().valid;

        // Re-arm and verify `BuildNewTable` on an attached table ALSO invalidates.
        {
            let mut cache = index_cache().lock();
            cache.epoch = gen_after_attached_add;
            cache.valid = true;
        }
        unsafe {
            let _ = on_keytable_build_new(attached_table, 0, 0, 1, 1, 0);
        }
        let gen_after_attached_build = RESMAN_GEN.load(Ordering::Acquire);
        let valid_after_attached_build = index_cache().lock().valid;

        // Clean up globals before asserting so a failing assertion never poisons other tests.
        KT_BUILD_NEW_ORIG.store(saved_build_orig, Ordering::Release);
        KT_ADD_KEY_ORIG.store(saved_add_orig, Ordering::Release);
        {
            let mut cache = index_cache().lock();
            cache.valid = false;
            cache.attached_tables.clear();
        }

        assert_eq!(
            gen_after_unattached, gen_before,
            "unattached table AddKey/BuildNewTable must not bump RESMAN_GEN (causes O(N^2) rebuilds)"
        );
        assert!(
            valid_after_unattached,
            "unattached table AddKey/BuildNewTable must not invalidate attached flat index"
        );
        assert!(gen_after_attached_add > gen_before);
        assert!(!valid_after_attached_add);
        assert!(gen_after_attached_build > gen_after_attached_add);
        assert!(!valid_after_attached_build);
    }

    struct ResManTestGuard {
        bool_knobs: Vec<u16>,
    }

    impl ResManTestGuard {
        fn new() -> Self {
            reset_for_test();
            Self {
                bool_knobs: Vec::new(),
            }
        }

        fn bind_bool_knob(&mut self, key: &[u8], val: bool) -> u16 {
            let slot = crate::runtime::knobs::bind_bool(key, val, true).expect("bind bool knob");
            self.bool_knobs.push(slot);
            slot
        }
    }

    impl Drop for ResManTestGuard {
        fn drop(&mut self) {
            for &slot in &self.bool_knobs {
                let _ = crate::runtime::knobs::set_live(slot, cx_core::framework::knob_store::encode_bool(true));
            }
            K_MASTER.clear_cache();
            K_OVERRIDE.clear_cache();
            K_INDEX.clear_cache();
            K_NWSYNC.clear_cache();
            K_ENCAP.clear_cache();
            reset_for_test();
        }
    }

    static MOCK_ENCAP_ORIG_CALLS: AtomicU64 = AtomicU64::new(0);
    static MOCK_ENCAP_LAST_OFF: core::sync::atomic::AtomicU32 =
        core::sync::atomic::AtomicU32::new(0);

    #[cfg(not(target_os = "windows"))]
    unsafe extern "C" fn mock_encap_orig_sysv(
        _encap: isize,
        _resid_lo: u64,
        _resid_hi: u64,
        _buf: *mut u8,
        _size: u32,
        offset_arg: u32,
    ) -> u32 {
        MOCK_ENCAP_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        MOCK_ENCAP_LAST_OFF.store(offset_arg, Ordering::Release);
        0xBEEF
    }

    #[cfg(target_os = "windows")]
    unsafe extern "C" fn mock_encap_orig_win64(
        _encap: isize,
        _resid_ptr: *const u32,
        _buf: *mut u8,
        _size: u32,
        offset_arg: u32,
    ) -> u32 {
        MOCK_ENCAP_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        MOCK_ENCAP_LAST_OFF.store(offset_arg, Ordering::Release);
        0xBEEF
    }

    #[test]
    fn encap_read_nonzero_offset_arg_falls_back_to_orig() {
        let _serial = TEST_SERIAL.lock();
        let _guard = ResManTestGuard::new();
        MOCK_ENCAP_ORIG_CALLS.store(0, Ordering::Relaxed);
        MOCK_ENCAP_LAST_OFF.store(0, Ordering::Release);

        #[cfg(not(target_os = "windows"))]
        let orig_fn = (mock_encap_orig_sysv as *const ()).expose_provenance() as isize;
        #[cfg(target_os = "windows")]
        let orig_fn = (mock_encap_orig_win64 as *const ()).expose_provenance() as isize;
        assert!(store_trampoline(&ENCAP_READ_ORIG, orig_fn));

        let encap_dummy_obj = 0u64;
        let encap_dummy = (&raw const encap_dummy_obj).expose_provenance() as isize;
        let mut buf = [0u8; 64];

        // Direct fast-path helper MUST reject non-zero `offset_arg`.
        assert_eq!(
            unsafe { try_encap_read_resource_fast(encap_dummy, 0, buf.as_mut_ptr(), 32, 16) },
            None
        );

        // Full hook entrypoint MUST forward non-zero `offset_arg = 16` to `ENCAP_READ_ORIG`.
        #[cfg(not(target_os = "windows"))]
        let got = unsafe {
            on_encap_read_resource_sysv(encap_dummy, 0, 0, buf.as_mut_ptr(), 32, 16)
        };
        #[cfg(target_os = "windows")]
        let got = {
            let resid = [0u32; 4];
            unsafe {
                on_encap_read_resource_win64(encap_dummy, resid.as_ptr(), buf.as_mut_ptr(), 32, 16)
            }
        };

        assert_eq!(got, 0xBEEF);
        assert_eq!(MOCK_ENCAP_ORIG_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(MOCK_ENCAP_LAST_OFF.load(Ordering::Acquire), 16);
        assert_eq!(stats_snapshot().encap_fallbacks, 1);
    }

    #[repr(C, align(8))]
    #[derive(Copy, Clone)]
    struct MockKeyEntry {
        res_ref: [u8; 17],
        _pad0: [u8; 33],
        res_type: u16,
        _pad1: [u8; 4],
    }

    impl MockKeyEntry {
        const fn empty() -> Self {
            Self {
                res_ref: [0; 17],
                _pad0: [0; 33],
                res_type: 0,
                _pad1: [0; 4],
            }
        }

        fn with_name(name: &[u8], res_type: u16) -> Self {
            let mut e = Self::empty();
            let n = name.len().min(RESREF_MAX_LEN);
            e.res_ref[..n].copy_from_slice(&name[..n]);
            e.res_type = res_type;
            e
        }
    }

    #[repr(C, align(8))]
    struct MockKeyTable {
        disabled: i32,
        entry_count: u32,
        entries: isize,
    }

    #[repr(C, align(8))]
    struct MockResMan {
        key_tables: isize,
        key_table_count: i32,
        _pad: i32,
    }

    fn mock_kt_offsets() -> KeyTableOffsets {
        KeyTableOffsets {
            disabled: core::mem::offset_of!(MockKeyTable, disabled),
            entry_count: core::mem::offset_of!(MockKeyTable, entry_count),
            entries: core::mem::offset_of!(MockKeyTable, entries),
            entry_stride: core::mem::size_of::<MockKeyEntry>(),
            entry_res_ref: core::mem::offset_of!(MockKeyEntry, res_ref),
            entry_res_type: core::mem::offset_of!(MockKeyEntry, res_type),
        }
    }

    fn mock_resman_offsets() -> ResManTableOffsets {
        ResManTableOffsets {
            key_tables: core::mem::offset_of!(MockResMan, key_tables),
            key_table_count: core::mem::offset_of!(MockResMan, key_table_count),
            kt: mock_kt_offsets(),
        }
    }

    fn make_resref17(name: &[u8]) -> [u8; RESREF_WIRE_LEN] {
        let mut out = [0u8; RESREF_WIRE_LEN];
        let n = name.len().min(RESREF_MAX_LEN);
        out[..n].copy_from_slice(&name[..n]);
        out
    }

    #[test]
    fn find_key_fast_synthetic_hash_table_and_corrupt_cap() {
        let _serial = TEST_SERIAL.lock();
        let _guard = ResManTestGuard::new();
        let off = mock_kt_offsets();

        const CAP: u32 = 8;
        let mut entries = [MockKeyEntry::empty(); CAP as usize];

        // Find an ASCII resref whose hash lands at slot `CAP - 1` (7) so we can test collision wrap to slot 0,
        // and another distinct resref landing at slot 2 for direct hit.
        let mut wrap_name = *b"w000\0\0\0\0\0\0\0\0\0\0\0\0\0";
        let mut found_wrap = false;
        for i in 0u16..512 {
            wrap_name[1] = b'0' + ((i / 100) % 10) as u8;
            wrap_name[2] = b'0' + ((i / 10) % 10) as u8;
            wrap_name[3] = b'0' + (i % 10) as u8;
            if keytable_crc32_hash(&wrap_name[..16], 2002, CAP) == Some(CAP - 1) {
                found_wrap = true;
                break;
            }
        }
        assert!(found_wrap);

        let mut direct_name = *b"d000\0\0\0\0\0\0\0\0\0\0\0\0\0";
        let mut found_direct = false;
        for i in 0u16..512 {
            direct_name[1] = b'0' + ((i / 100) % 10) as u8;
            direct_name[2] = b'0' + ((i / 10) % 10) as u8;
            direct_name[3] = b'0' + (i % 10) as u8;
            if keytable_crc32_hash(&direct_name[..16], 2002, CAP) == Some(2) {
                found_direct = true;
                break;
            }
        }
        assert!(found_direct);

        // Place blocker at slot 7, wrapped target at slot 0, direct target at slot 2; leave slot 3 empty.
        entries[7] = MockKeyEntry::with_name(b"blocker_slot7", 2002);
        entries[0] = MockKeyEntry::with_name(&wrap_name[..4], 2002);
        entries[2] = MockKeyEntry::with_name(&direct_name[..4], 2002);

        let kt = MockKeyTable {
            disabled: 0,
            entry_count: CAP,
            entries: entries.as_ptr().expose_provenance() as isize,
        };
        let kt_ptr = (&raw const kt).expose_provenance() as isize;

        // 1. Direct hit (case-insensitive query).
        let mut upper_direct = direct_name;
        upper_direct[0] = b'D';
        let got_direct =
            unsafe { find_key_fast_with_offsets(kt_ptr, upper_direct.as_ptr(), 2002, &off) };
        assert_eq!(
            got_direct,
            Some((&raw const entries[2]).expose_provenance() as isize)
        );

        // 2. Collision wrap-around hit from slot 7 -> slot 0.
        let got_wrap =
            unsafe { find_key_fast_with_offsets(kt_ptr, wrap_name.as_ptr(), 2002, &off) };
        assert_eq!(
            got_wrap,
            Some((&raw const entries[0]).expose_provenance() as isize)
        );

        // 3. Empty-slot miss (wrong res_type for direct_name stops at empty slot 3 -> Some(0)).
        let miss_name = make_resref17(&direct_name[..4]);
        let got_miss =
            unsafe { find_key_fast_with_offsets(kt_ptr, miss_name.as_ptr(), 2025, &off) };
        assert_eq!(got_miss, Some(0));

        // 4. Non-ASCII resref falls back (`None`).
        let mut non_ascii = make_resref17(b"bad_name");
        non_ascii[2] = 0xE9;
        assert_eq!(
            unsafe { find_key_fast_with_offsets(kt_ptr, non_ascii.as_ptr(), 2002, &off) },
            None
        );

        // 5. Sentinel `-1` pointer rejected cleanly without dereferencing.
        assert_eq!(
            unsafe { find_key_fast_with_offsets(-1isize, direct_name.as_ptr(), 2002, &off) },
            None
        );
        let kt_bad_entries = MockKeyTable {
            disabled: 0,
            entry_count: CAP,
            entries: -1isize,
        };
        assert_eq!(
            unsafe {
                find_key_fast_with_offsets(
                    (&raw const kt_bad_entries).expose_provenance() as isize,
                    direct_name.as_ptr(),
                    2002,
                    &off,
                )
            },
            None
        );

        // 6. Corrupt `cap = u32::MAX` and `cap = 0` rejected immediately (`None` -> fallback to orig).
        let kt_corrupt_cap = MockKeyTable {
            disabled: 0,
            entry_count: u32::MAX,
            entries: entries.as_ptr().expose_provenance() as isize,
        };
        assert_eq!(
            unsafe {
                find_key_fast_with_offsets(
                    (&raw const kt_corrupt_cap).expose_provenance() as isize,
                    direct_name.as_ptr(),
                    2002,
                    &off,
                )
            },
            None
        );
        let kt_zero_cap = MockKeyTable {
            disabled: 0,
            entry_count: 0,
            entries: entries.as_ptr().expose_provenance() as isize,
        };
        assert_eq!(
            unsafe {
                find_key_fast_with_offsets(
                    (&raw const kt_zero_cap).expose_provenance() as isize,
                    direct_name.as_ptr(),
                    2002,
                    &off,
                )
            },
            None
        );
    }

    #[test]
    fn flat_index_rebuild_invalidation_and_aba_fingerprint() {
        let _serial = TEST_SERIAL.lock();
        let _guard = ResManTestGuard::new();
        let off = mock_resman_offsets();

        let entries_hi = [
            MockKeyEntry::with_name(b"shared_res", 2002),
            MockKeyEntry::with_name(b"hi_only", 2002),
        ];
        let entries_lo = [
            MockKeyEntry::with_name(b"shared_res", 2002),
            MockKeyEntry::with_name(b"lo_only", 2002),
        ];
        let mut kt_hi = MockKeyTable {
            disabled: 0,
            entry_count: entries_hi.len() as u32,
            entries: entries_hi.as_ptr().expose_provenance() as isize,
        };
        let kt_lo = MockKeyTable {
            disabled: 0,
            entry_count: entries_lo.len() as u32,
            entries: entries_lo.as_ptr().expose_provenance() as isize,
        };

        let kt_hi_ptr = (&raw mut kt_hi).expose_provenance() as isize;
        let kt_lo_ptr = (&raw const kt_lo).expose_provenance() as isize;
        let table_ptrs: [isize; 2] = [kt_hi_ptr, kt_lo_ptr];
        let rm = MockResMan {
            key_tables: table_ptrs.as_ptr().expose_provenance() as isize,
            key_table_count: 2,
            _pad: 0,
        };
        let rm_ptr = (&raw const rm).expose_provenance() as isize;

        // 1. Scan & rebuild: table 0 wins for shadowed `shared_res`; table 1 resolves `lo_only`.
        let epoch1 = RESMAN_GEN.load(Ordering::Acquire);
        let meta1 = unsafe { scan_key_table_meta_at(rm_ptr, &off) }.expect("valid scan");
        {
            let mut cache = index_cache().lock();
            assert!(unsafe { rebuild_flat_index_at(&mut cache, rm_ptr, epoch1, meta1, &off) });
            let k_shared = pack_resref(&make_resref17(b"SHARED_RES")[..16], 2002);
            let k_lo = pack_resref(&make_resref17(b"lo_only")[..16], 2002);
            let k_missing = pack_resref(&make_resref17(b"absent")[..16], 2002);
            let hit_shared = cache.index.lookup(k_shared).expect("shared hit");
            assert_eq!(hit_shared.table_ptr, kt_hi_ptr as usize);
            assert_eq!(hit_shared.priority_rank, 0);
            let hit_lo = cache.index.lookup(k_lo).expect("lo hit");
            assert_eq!(hit_lo.table_ptr, kt_lo_ptr as usize);
            assert_eq!(hit_lo.priority_rank, 1);
            assert!(cache.index.lookup(k_missing).is_none());
        }

        // 2. `on_keytable_destroy` bumps `RESMAN_GEN`, invalidating epoch1.
        unsafe { on_keytable_destroy(kt_hi_ptr) };
        let epoch2 = RESMAN_GEN.load(Ordering::Acquire);
        assert!(epoch2 > epoch1);

        // 3. ABA replacement: swap `kt_hi`'s entries buffer in place (same table_ptr & rm_ptr)
        // -> fingerprint changes and rebuild picks up the replaced resource set.
        let entries_hi_v2 = [MockKeyEntry::with_name(b"aba_new_res", 2002)];
        unsafe {
            let p = core::ptr::with_exposed_provenance_mut::<MockKeyTable>(kt_hi_ptr as usize);
            (*p).entries = entries_hi_v2.as_ptr().expose_provenance() as isize;
            (*p).entry_count = entries_hi_v2.len() as u32;
        }
        let meta2 = unsafe { scan_key_table_meta_at(rm_ptr, &off) }.expect("aba scan");
        assert_ne!(meta2.fingerprint, meta1.fingerprint);
        {
            let mut cache = index_cache().lock();
            assert!(unsafe { rebuild_flat_index_at(&mut cache, rm_ptr, epoch2, meta2, &off) });
            let k_new = pack_resref(&make_resref17(b"aba_new_res")[..16], 2002);
            let k_shared = pack_resref(&make_resref17(b"shared_res")[..16], 2002);
            assert_eq!(
                cache.index.lookup(k_new).expect("new hit").table_ptr,
                kt_hi_ptr as usize
            );
            // `shared_res` now resolves to lower-priority `kt_lo`!
            assert_eq!(
                cache.index.lookup(k_shared).expect("lo fallback").table_ptr,
                kt_lo_ptr as usize
            );
        }

        // 4. Disabled table causes `scan_key_table_meta_at` to return `None` (clean fallback).
        unsafe {
            let p = core::ptr::with_exposed_provenance_mut::<MockKeyTable>(kt_hi_ptr as usize);
            (*p).disabled = 1;
        }
        assert!(unsafe { scan_key_table_meta_at(rm_ptr, &off) }.is_none());
    }

    static MOCK_GET_OV_CALLS: AtomicU64 = AtomicU64::new(0);
    static MOCK_ADD_OV_CALLS: AtomicU64 = AtomicU64::new(0);
    static MOCK_CLR_OV_CALLS: AtomicU64 = AtomicU64::new(0);

    #[cfg(not(target_os = "windows"))]
    unsafe extern "C" fn mock_get_override_orig(
        sret: *mut u8,
        _resman: isize,
        _resref: *const u8,
        _res_type: u16,
    ) -> *mut u8 {
        MOCK_GET_OV_CALLS.fetch_add(1, Ordering::Relaxed);
        if !sret.is_null() {
            let tag = make_resref17(b"from_orig_ov");
            unsafe { core::ptr::copy_nonoverlapping(tag.as_ptr(), sret, RESREF_WIRE_LEN) };
        }
        sret
    }

    #[cfg(target_os = "windows")]
    unsafe extern "C" fn mock_get_override_orig(
        _resman: isize,
        sret: *mut u8,
        _resref: *const u8,
        _res_type: u16,
    ) -> *mut u8 {
        MOCK_GET_OV_CALLS.fetch_add(1, Ordering::Relaxed);
        if !sret.is_null() {
            let tag = make_resref17(b"from_orig_ov");
            unsafe { core::ptr::copy_nonoverlapping(tag.as_ptr(), sret, RESREF_WIRE_LEN) };
        }
        sret
    }

    unsafe extern "C" fn mock_add_override_orig(
        _resman: isize,
        _orig: *const u8,
        _over: *const u8,
        _res_type: u16,
    ) {
        MOCK_ADD_OV_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    unsafe extern "C" fn mock_clear_overrides_orig(_resman: isize) {
        MOCK_CLR_OV_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn override_fast_miss_mutation_hooks_and_live_knobs() {
        let _serial = TEST_SERIAL.lock();
        let mut guard = ResManTestGuard::new();
        let k_master = guard.bind_bool_knob(b"perf.resman", true);
        let _k_ov = guard.bind_bool_knob(b"perf.resman_override", true);
        K_MASTER.clear_cache();
        K_OVERRIDE.clear_cache();

        MOCK_GET_OV_CALLS.store(0, Ordering::Relaxed);
        MOCK_ADD_OV_CALLS.store(0, Ordering::Relaxed);
        MOCK_CLR_OV_CALLS.store(0, Ordering::Relaxed);

        assert!(store_trampoline(
            &GET_OVERRIDE_ORIG,
            (mock_get_override_orig as *const ()).expose_provenance() as isize
        ));
        assert!(store_trampoline(
            &ADD_OVERRIDE_ORIG,
            (mock_add_override_orig as *const ()).expose_provenance() as isize
        ));
        assert!(store_trampoline(
            &CLEAR_OVERRIDES_ORIG,
            (mock_clear_overrides_orig as *const ()).expose_provenance() as isize
        ));
        OVERRIDE_MUTATION_HOOKS_OK.store(true, Ordering::Release);
        OVERRIDES_MAY_EXIST.store(false, Ordering::Release);

        let dummy_rm_backing = 0u64;
        let rm_ptr = (&raw const dummy_rm_backing).expose_provenance() as isize;
        let call_get_ov = |sret: *mut u8, src: *const u8| -> *mut u8 {
            #[cfg(not(target_os = "windows"))]
            unsafe {
                on_get_override_itanium(sret, rm_ptr, src, 2002)
            }
            #[cfg(target_os = "windows")]
            unsafe {
                on_get_override_win64(rm_ptr, sret, src, 2002)
            }
        };

        // 1. Empty override map -> O(1) fast miss including aliased `resref == sret`!
        let mut aliased = [0xAAu8; RESREF_WIRE_LEN];
        aliased[..7].copy_from_slice(b"nw_hero");
        aliased[7] = 0;
        let aliased_ptr = aliased.as_mut_ptr();
        let ret = call_get_ov(aliased_ptr, aliased_ptr as *const u8);
        assert_eq!(ret, aliased_ptr);
        assert_eq!(&aliased[..7], b"nw_hero");
        assert!(aliased[7..].iter().all(|&b| b == 0));
        assert_eq!(MOCK_GET_OV_CALLS.load(Ordering::Relaxed), 0);
        assert_eq!(stats_snapshot().override_fast_hits, 1);

        // 2. `on_add_override` delegates to orig AND latches `OVERRIDES_MAY_EXIST`, forcing fallback.
        let src = make_resref17(b"nw_hero");
        let dst = make_resref17(b"nw_custom");
        unsafe { on_add_override(rm_ptr, src.as_ptr(), dst.as_ptr(), 2002) };
        assert_eq!(MOCK_ADD_OV_CALLS.load(Ordering::Relaxed), 1);

        let mut out = [0u8; RESREF_WIRE_LEN];
        let _ = call_get_ov(out.as_mut_ptr(), src.as_ptr());
        assert_eq!(MOCK_GET_OV_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(&out[..12], b"from_orig_ov");

        // 3. `on_clear_overrides` delegates to orig AND restores fast miss.
        unsafe { on_clear_overrides(rm_ptr) };
        assert_eq!(MOCK_CLR_OV_CALLS.load(Ordering::Relaxed), 1);
        out.fill(0);
        let _ = call_get_ov(out.as_mut_ptr(), src.as_ptr());
        assert_eq!(MOCK_GET_OV_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(&out[..7], b"nw_hero");
        assert_eq!(stats_snapshot().override_fast_hits, 2);

        // 4. Live `perf.resman = false` forces fallback; restoring `true` resumes fast miss.
        assert!(crate::runtime::knobs::set_live(
            k_master,
            cx_core::framework::knob_store::encode_bool(false)
        ));
        out.fill(0);
        let _ = call_get_ov(out.as_mut_ptr(), src.as_ptr());
        assert_eq!(MOCK_GET_OV_CALLS.load(Ordering::Relaxed), 2);
        assert_eq!(&out[..12], b"from_orig_ov");

        assert!(crate::runtime::knobs::set_live(
            k_master,
            cx_core::framework::knob_store::encode_bool(true)
        ));
        out.fill(0);
        let _ = call_get_ov(out.as_mut_ptr(), src.as_ptr());
        assert_eq!(MOCK_GET_OV_CALLS.load(Ordering::Relaxed), 2);
        assert_eq!(&out[..7], b"nw_hero");
    }
}
