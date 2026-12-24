//! Pure-Rust `C2DA` lookup acceleration service backed by `cx_core::twoda_cache`.
//!
//! Chains `C2DA` lifecycle methods (`Load2DArray`, `Unload2DArray`, `~C2DA`) to evict
//! stale table snapshots before reload or destruction, and accelerates `GetColumnIndex`,
//! `GetRowIndex`, all four `GetINTEntry` overloads, all four `GetFLOATEntry` overloads,
//! and the three name-based `GetCExoStringEntry` overloads (which resolve row/column
//! indices in O(1) and forward to `C2DA::GetCExoStringEntry(int, int, CExoString*)` so
//! `CExoString` heap ownership stays entirely inside the engine).

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use cx_core::perf::twoda_cache::{
    MAX_2DA_COLS, MAX_2DA_ROWS, MAX_CELL_STR_BYTES, NameHashTable, TwoDaFingerprint,
    TwoDaFloatCell, TwoDaIndex, TwoDaIntCell, TwoDaRegistry, checked_cell_count,
    new_twoda_index, parse_nwn_float_cell, parse_nwn_float_strtod_bits, parse_nwn_int_cell,
    parse_nwn_int_decimal,
};

use crate::engine::engine_gen::fns::{
    C2DADtorFn, C2DAGetCExoStringEntryByIndexFn, C2DAGetCExoStringEntryByLabelFn,
    C2DAGetCExoStringEntryByRowLabelFn, C2DAGetCExoStringEntryFn, C2DAGetColumnIndexFn,
    C2DAGetFLOATEntryByIndexFn, C2DAGetFLOATEntryByLabelFn, C2DAGetFLOATEntryByRowLabelFn,
    C2DAGetFLOATEntryFn, C2DAGetINTEntryByIndexFn, C2DAGetINTEntryByLabelFn,
    C2DAGetINTEntryByRowLabelFn, C2DAGetINTEntryFn, C2DAGetRowIndexFn, C2DALoad2DArrayFn,
    C2DAUnload2DArrayFn,
};
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_slot, read_trampoline, require_classes, require_syms};
use crate::platform::sync::{LazyGlobal, SpinMutex};

const CHAIN_PRIORITY: i32 = 50;

/// Minimum plausible user-space pointer threshold (rejects null, small integer sentinels,
/// and wrap-around sentinel addresses near `usize::MAX`).
const MIN_VALID_PTR: usize = 0x1000;

/// Byte stride of an engine `CExoString` (`{ char* m_sString @ +0x0, u32 len @ +0x8, u32 cap @ +0xc }`).
const EXO_STR_STRIDE: usize = 0x10;
const EXO_STR_LEN_OFF: usize = 0x08;

static K_ENABLED: KnobRef = KnobRef::new(b"perf.twoda");
static ENABLED: AtomicBool = AtomicBool::new(true);
static LIVE: AtomicBool = AtomicBool::new(false);

// Lifecycle hook chain slots.
static SLOT_LOAD_2D_ARRAY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_UNLOAD_2D_ARRAY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_DTOR: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// Query hook chain slots.
static SLOT_GET_COL_INDEX: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GET_ROW_INDEX: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static SLOT_GET_INT_BY_INDEX: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GET_INT_BY_COL_NAME: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GET_INT_BY_LABEL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GET_INT_BY_ROW_NAME: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static SLOT_GET_FLOAT_BY_INDEX: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GET_FLOAT_BY_COL_NAME: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GET_FLOAT_BY_LABEL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GET_FLOAT_BY_ROW_NAME: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static SLOT_GET_STR_BY_COL_NAME: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GET_STR_BY_LABEL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GET_STR_BY_ROW_NAME: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// Unhooked direct target for index-based `C2DA::GetCExoStringEntry(int, int, CExoString*)`.
static FN_GET_STR_BY_INDEX: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// Lock-free observability counters.
static STAT_HITS: AtomicU64 = AtomicU64::new(0);
static STAT_MISSES: AtomicU64 = AtomicU64::new(0);
static STAT_REBUILDS: AtomicU64 = AtomicU64::new(0);
static STAT_EVICTIONS: AtomicU64 = AtomicU64::new(0);
static STAT_FALLBACKS: AtomicU64 = AtomicU64::new(0);

static REGISTRY: LazyGlobal<SpinMutex<TwoDaRegistry>> = LazyGlobal::new();

#[inline]
fn registry_lock() -> &'static SpinMutex<TwoDaRegistry> {
    REGISTRY.get_or_init(|| SpinMutex::new(TwoDaRegistry::new()))
}

const REQUIRED_CLASSES: [&str; 1] = ["C2DA"];

const REQUIRED_SYMS: [SymId; 16] = [
    SymId::C2DALoad2DArray,
    SymId::C2DAUnload2DArray,
    SymId::C2DAGetColumnIndex,
    SymId::C2DAGetRowIndex,
    SymId::C2DAGetINTEntryByIndex,
    SymId::C2DAGetINTEntry,
    SymId::C2DAGetINTEntryByLabel,
    SymId::C2DAGetINTEntryByRowLabel,
    SymId::C2DAGetFLOATEntryByIndex,
    SymId::C2DAGetFLOATEntry,
    SymId::C2DAGetFLOATEntryByLabel,
    SymId::C2DAGetFLOATEntryByRowLabel,
    SymId::C2DAGetCExoStringEntryByIndex,
    SymId::C2DAGetCExoStringEntry,
    SymId::C2DAGetCExoStringEntryByLabel,
    SymId::C2DAGetCExoStringEntryByRowLabel,
];

/// Atomic counter snapshot for telemetry and self-checks.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TwoDaCacheStats {
    pub hits: u64,
    pub misses: u64,
    pub rebuilds: u64,
    pub evictions: u64,
    pub fallbacks: u64,
    pub live_tables: u64,
}

/// Pure-Rust service descriptor for `HostRuntime::init_services`.
pub struct PerfTwoDaService;

impl RustService for PerfTwoDaService {
    fn name(&self) -> &'static str {
        "PerfTwoDa"
    }

    fn init_order(&self) -> i32 {
        -50
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if init(ctx) {
            Ok(())
        } else {
            Err("PerfTwoDa standing down")
        }
    }
}

/// Whether the `C2DA` lifecycle and query hooks are currently armed.
#[inline]
pub fn is_armed() -> bool {
    LIVE.load(Ordering::Acquire)
}

/// Whether fast-path `C2DA` caching is currently active (live-togglable via `perf.twoda` or [`set_enabled`]).
#[inline]
pub fn is_enabled() -> bool {
    LIVE.load(Ordering::Acquire) && ENABLED.load(Ordering::Acquire) && K_ENABLED.bool_or(true)
}

/// Enable or disable the `C2DA` cache fast path at runtime.
pub fn set_enabled(enable: bool) {
    ENABLED.store(enable, Ordering::Release);
    if !enable {
        clear_cache();
    }
}

/// Read the local atomic enable flag.
#[inline]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

/// Snapshot current cache statistics.
pub fn stats_snapshot() -> TwoDaCacheStats {
    let live_tables = REGISTRY
        .get()
        .and_then(|lock| lock.try_lock().map(|r| r.live_count() as u64))
        .unwrap_or(0);
    TwoDaCacheStats {
        hits: STAT_HITS.load(Ordering::Acquire),
        misses: STAT_MISSES.load(Ordering::Acquire),
        rebuilds: STAT_REBUILDS.load(Ordering::Acquire),
        evictions: STAT_EVICTIONS.load(Ordering::Acquire),
        fallbacks: STAT_FALLBACKS.load(Ordering::Acquire),
        live_tables,
    }
}

/// Reset all observability counters to zero.
pub fn stats_reset() {
    STAT_HITS.store(0, Ordering::Release);
    STAT_MISSES.store(0, Ordering::Release);
    STAT_REBUILDS.store(0, Ordering::Release);
    STAT_EVICTIONS.store(0, Ordering::Release);
    STAT_FALLBACKS.store(0, Ordering::Release);
}

/// Evict one `C2DA*` pointer from the cache if present.
pub fn invalidate_ptr(c2da_ptr: usize) {
    if c2da_ptr == 0 {
        return;
    }
    if let Some(lock) = REGISTRY.get() {
        let mut reg = lock.lock();
        if reg.invalidate(c2da_ptr) {
            STAT_EVICTIONS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Drop every cached `C2DA` snapshot.
pub fn clear_cache() {
    if let Some(lock) = REGISTRY.get() {
        let mut reg = lock.lock();
        let prev = reg.live_count() as u64;
        reg.clear();
        if prev > 0 {
            STAT_EVICTIONS.fetch_add(prev, Ordering::Relaxed);
        }
    }
}

/// Initialize the `C2DA` cache service and chain all lifecycle and query hooks.
pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if !require_classes(ctx, &REQUIRED_CLASSES, "PerfTwoDa") {
        return false;
    }
    if !require_syms(ctx, &REQUIRED_SYMS, "PerfTwoDa") {
        return false;
    }

    let str_by_idx = ctx
        .symbols
        .resolve(ctx.builds, SymId::C2DAGetCExoStringEntryByIndex);
    if str_by_idx <= 0 {
        ctx.log
            .always("PerfTwoDa: GetCExoStringEntry(int, int, CExoString*) unresolved -- standing down");
        return false;
    }
    FN_GET_STR_BY_INDEX.store(
        core::ptr::with_exposed_provenance_mut(str_by_idx as usize),
        Ordering::Release,
    );

    let _ = registry_lock();

    let hook_table: &[(SymId, isize, &AtomicPtr<c_void>)] = &[
        (
            SymId::C2DALoad2DArray,
            on_load_2d_array as *const () as usize as isize,
            &SLOT_LOAD_2D_ARRAY,
        ),
        (
            SymId::C2DAUnload2DArray,
            on_unload_2d_array as *const () as usize as isize,
            &SLOT_UNLOAD_2D_ARRAY,
        ),
        (
            SymId::C2DAGetColumnIndex,
            on_get_column_index as *const () as usize as isize,
            &SLOT_GET_COL_INDEX,
        ),
        (
            SymId::C2DAGetRowIndex,
            on_get_row_index as *const () as usize as isize,
            &SLOT_GET_ROW_INDEX,
        ),
        (
            SymId::C2DAGetINTEntryByIndex,
            on_get_int_by_index as *const () as usize as isize,
            &SLOT_GET_INT_BY_INDEX,
        ),
        (
            SymId::C2DAGetINTEntry,
            on_get_int_by_col_name as *const () as usize as isize,
            &SLOT_GET_INT_BY_COL_NAME,
        ),
        (
            SymId::C2DAGetINTEntryByLabel,
            on_get_int_by_label as *const () as usize as isize,
            &SLOT_GET_INT_BY_LABEL,
        ),
        (
            SymId::C2DAGetINTEntryByRowLabel,
            on_get_int_by_row_name as *const () as usize as isize,
            &SLOT_GET_INT_BY_ROW_NAME,
        ),
        (
            SymId::C2DAGetFLOATEntryByIndex,
            on_get_float_by_index as *const () as usize as isize,
            &SLOT_GET_FLOAT_BY_INDEX,
        ),
        (
            SymId::C2DAGetFLOATEntry,
            on_get_float_by_col_name as *const () as usize as isize,
            &SLOT_GET_FLOAT_BY_COL_NAME,
        ),
        (
            SymId::C2DAGetFLOATEntryByLabel,
            on_get_float_by_label as *const () as usize as isize,
            &SLOT_GET_FLOAT_BY_LABEL,
        ),
        (
            SymId::C2DAGetFLOATEntryByRowLabel,
            on_get_float_by_row_name as *const () as usize as isize,
            &SLOT_GET_FLOAT_BY_ROW_NAME,
        ),
        (
            SymId::C2DAGetCExoStringEntry,
            on_get_str_by_col_name as *const () as usize as isize,
            &SLOT_GET_STR_BY_COL_NAME,
        ),
        (
            SymId::C2DAGetCExoStringEntryByLabel,
            on_get_str_by_label as *const () as usize as isize,
            &SLOT_GET_STR_BY_LABEL,
        ),
        (
            SymId::C2DAGetCExoStringEntryByRowLabel,
            on_get_str_by_row_name as *const () as usize as isize,
            &SLOT_GET_STR_BY_ROW_NAME,
        ),
    ];

    for &(sym, handler, slot_cell) in hook_table {
        let slot = ctx.hooks.chain_sym(sym, handler, CHAIN_PRIORITY);
        if slot.is_null() {
            LIVE.store(false, Ordering::Release);
            ctx.log
                .always("PerfTwoDa: hook chain refused -- standing down");
            return false;
        }
        slot_cell.store(slot.cast::<c_void>(), Ordering::Release);
    }

    // Best-effort destructor hook in addition to `Unload2DArray` + live fingerprint validation.
    if ctx.symbols.resolve(ctx.builds, SymId::C2DADtor) > 0 {
        let dtor_slot = ctx.hooks.chain_sym(
            SymId::C2DADtor,
            on_dtor as *const () as usize as isize,
            CHAIN_PRIORITY,
        );
        if !dtor_slot.is_null() {
            SLOT_DTOR.store(dtor_slot.cast::<c_void>(), Ordering::Release);
        }
    }

    LIVE.store(true, Ordering::Release);
    ctx.log.info("PerfTwoDa: active");
    true
}

// ---- Engine memory inspection helpers ----

enum CellSlice<'a> {
    /// Stored string length is 0 (blank / `"****"` cell).
    Blank,
    /// Stored string length is non-zero while backing buffer pointer is null.
    NonBlankEmpty,
    /// Valid bounded byte slice of length `1..=MAX_CELL_STR_BYTES`.
    Bytes(&'a [u8]),
    /// Out-of-range length or null descriptor.
    Invalid,
}

#[inline]
fn is_plausible_ptr(addr: usize) -> bool {
    addr >= MIN_VALID_PTR && addr <= usize::MAX - MIN_VALID_PTR
}

/// Resolved field byte offsets for `C2DA` (injectable for synthetic-memory Miri tests).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct TwoDaOffsets {
    rows: usize,
    columns: usize,
    array_data: usize,
    row_label: usize,
    column_label: usize,
    default_value_ptr: usize,
    default_value_len: usize,
    loaded: usize,
}

impl TwoDaOffsets {
    #[inline]
    fn from_builds() -> Option<Self> {
        let reg = crate::engine::builds::global();
        let get = |id: LayoutId| -> Option<usize> {
            if !reg.has_offset(id) {
                return None;
            }
            let off = reg.offset(id);
            if off < 0 { None } else { Some(off as usize) }
        };
        Some(Self {
            rows: get(LayoutId::TwoDaRows)?,
            columns: get(LayoutId::TwoDaColumns)?,
            array_data: get(LayoutId::TwoDaArrayData)?,
            row_label: get(LayoutId::TwoDaRowLabel)?,
            column_label: get(LayoutId::TwoDaColumnLabel)?,
            default_value_ptr: get(LayoutId::TwoDaDefaultValuePtr)?,
            default_value_len: get(LayoutId::TwoDaDefaultValueLen)?,
            loaded: get(LayoutId::TwoDaLoaded)?,
        })
    }
}

#[inline]
unsafe fn read_field_at<T: Copy>(base: usize, off: usize) -> Option<T> {
    if !is_plausible_ptr(base) {
        return None;
    }
    let addr = base.checked_add(off)?;
    if !is_plausible_ptr(addr) {
        return None;
    }
    Some(unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<T>(addr)) })
}

#[inline]
unsafe fn read_exo_bytes<'a>(exo_ptr: usize) -> Option<&'a [u8]> {
    if !is_plausible_ptr(exo_ptr) {
        return None;
    }
    let len_addr = exo_ptr.checked_add(EXO_STR_LEN_OFF)?;
    if !is_plausible_ptr(len_addr) {
        return None;
    }
    let ptr = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<usize>(exo_ptr))
    };
    let len = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u32>(len_addr))
    } as usize;
    if len == 0 {
        return Some(&[]);
    }
    if !is_plausible_ptr(ptr) || len > MAX_CELL_STR_BYTES || ptr.checked_add(len).is_none() {
        return None;
    }
    let slice = unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(ptr), len)
    };
    // `CExoString::CompareNoCase` checks length equality then `strcasecmp` (stopping at NUL),
    // so reject embedded NUL bytes here to delegate such labels to the engine implementation.
    if slice.contains(&0) {
        return None;
    }
    Some(slice)
}

#[inline]
unsafe fn read_exo_cell<'a>(exo_ptr: usize) -> CellSlice<'a> {
    if !is_plausible_ptr(exo_ptr) {
        return CellSlice::Invalid;
    }
    let Some(len_addr) = exo_ptr.checked_add(EXO_STR_LEN_OFF) else {
        return CellSlice::Invalid;
    };
    if !is_plausible_ptr(len_addr) {
        return CellSlice::Invalid;
    }
    let ptr = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<usize>(exo_ptr))
    };
    let len = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u32>(len_addr))
    } as usize;
    if len == 0 {
        return CellSlice::Blank;
    }
    if len > MAX_CELL_STR_BYTES {
        return CellSlice::Invalid;
    }
    if ptr == 0 {
        return CellSlice::NonBlankEmpty;
    }
    if !is_plausible_ptr(ptr) || ptr.checked_add(len).is_none() {
        return CellSlice::Invalid;
    }
    CellSlice::Bytes(unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(ptr), len)
    })
}

#[inline]
unsafe fn read_fingerprint_at(c2da_ptr: isize, off: &TwoDaOffsets) -> Option<TwoDaFingerprint> {
    let base = c2da_ptr as usize;
    if !is_plausible_ptr(base) {
        return None;
    }
    let raw_rows = unsafe { read_field_at::<i32>(base, off.rows) }?;
    let raw_cols = unsafe { read_field_at::<i32>(base, off.columns) }?;
    if raw_rows < 0 || raw_cols < 0 {
        return None;
    }
    let num_rows = raw_rows as usize;
    let num_cols = raw_cols as usize;
    if num_rows == 0 && num_cols == 0 {
        // Leave unloaded/empty shells uncached to avoid occupying LRU slots.
        return None;
    }
    if num_rows > MAX_2DA_ROWS || num_cols > MAX_2DA_COLS {
        return None;
    }
    let array_data = unsafe { read_field_at::<isize>(base, off.array_data) }? as usize;
    let row_label = unsafe { read_field_at::<isize>(base, off.row_label) }? as usize;
    let col_label = unsafe { read_field_at::<isize>(base, off.column_label) }? as usize;
    if num_rows > 0 && (!is_plausible_ptr(array_data) || !is_plausible_ptr(row_label)) {
        return None;
    }
    if num_cols > 0 && !is_plausible_ptr(col_label) {
        return None;
    }
    if unsafe { read_field_at::<i32>(base, off.loaded) }? == 0 {
        return None;
    }
    let raw_default_ptr = unsafe { read_field_at::<isize>(base, off.default_value_ptr) }? as usize;
    let default_len = unsafe { read_field_at::<u32>(base, off.default_value_len) }?;
    if (default_len as usize) > MAX_CELL_STR_BYTES {
        return None;
    }
    // Never dereference `default_ptr` when `default_len == 0` (backing buffer may be uninitialized
    // or empty capacity); canonicalize empty defaults to `(0, 0)`.
    let default_ptr = if default_len == 0 {
        0
    } else if is_plausible_ptr(raw_default_ptr)
        && raw_default_ptr.checked_add(default_len as usize).is_some()
    {
        raw_default_ptr
    } else {
        return None;
    };
    Some(TwoDaFingerprint {
        array_data,
        row_label,
        col_label,
        num_rows,
        num_cols,
        default_ptr,
        default_len,
    })
}

#[inline]
unsafe fn read_fingerprint(c2da_ptr: isize) -> Option<TwoDaFingerprint> {
    let off = TwoDaOffsets::from_builds()?;
    unsafe { read_fingerprint_at(c2da_ptr, &off) }
}

unsafe fn build_int_cells(fp: &TwoDaFingerprint) -> Option<Vec<TwoDaIntCell>> {
    let total = checked_cell_count(fp.num_rows, fp.num_cols)?;
    if fp.num_cols == 0 || total == 0 {
        return Some(Vec::new());
    }
    let mut cells = Vec::with_capacity(total);
    let ptr_stride = core::mem::size_of::<usize>();
    for r in 0..fp.num_rows {
        let row_off = r.checked_mul(ptr_stride)?;
        let row_slot = fp.array_data.checked_add(row_off)?;
        let row_ptr = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<usize>(row_slot))
        };
        if row_ptr == 0 {
            return None;
        }
        for c in 0..fp.num_cols {
            let cell_off = c.checked_mul(EXO_STR_STRIDE)?;
            let cell_addr = row_ptr.checked_add(cell_off)?;
            let cell = match unsafe { read_exo_cell(cell_addr) } {
                CellSlice::Blank => TwoDaIntCell {
                    valid: false,
                    value: 0,
                },
                CellSlice::NonBlankEmpty => TwoDaIntCell {
                    valid: true,
                    value: 0,
                },
                CellSlice::Bytes(b) if int_text_is_cacheable(b, true) => parse_nwn_int_cell(b),
                CellSlice::Bytes(_) | CellSlice::Invalid => return None,
            };
            cells.push(cell);
        }
    }
    Some(cells)
}

unsafe fn build_float_cells(fp: &TwoDaFingerprint) -> Option<Vec<TwoDaFloatCell>> {
    let total = checked_cell_count(fp.num_rows, fp.num_cols)?;
    if fp.num_cols == 0 || total == 0 {
        return Some(Vec::new());
    }
    let mut cells = Vec::with_capacity(total);
    let ptr_stride = core::mem::size_of::<usize>();
    for r in 0..fp.num_rows {
        let row_off = r.checked_mul(ptr_stride)?;
        let row_slot = fp.array_data.checked_add(row_off)?;
        let row_ptr = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<usize>(row_slot))
        };
        if row_ptr == 0 {
            return None;
        }
        for c in 0..fp.num_cols {
            let cell_off = c.checked_mul(EXO_STR_STRIDE)?;
            let cell_addr = row_ptr.checked_add(cell_off)?;
            let cell = match unsafe { read_exo_cell(cell_addr) } {
                CellSlice::Blank => TwoDaFloatCell {
                    valid: false,
                    bits: 0,
                },
                CellSlice::NonBlankEmpty => TwoDaFloatCell {
                    valid: true,
                    bits: 0,
                },
                CellSlice::Bytes(b) => parse_nwn_float_cell(b),
                CellSlice::Invalid => return None,
            };
            cells.push(cell);
        }
    }
    Some(cells)
}

/// Whether the cache's integer parse of `bytes` is what stock computes on every build.
///
/// `C2DA::GetINTEntry` narrows `strtol(.., 10)` to `int` and reads `0x` cells with `sscanf("%x")`.
/// The Linux build (64-bit `long`) keeps the low 32 bits of an out-of-range value where the cache
/// clamps, so text outside the 32-bit range, or `0x` with no hex digit after it, goes to the engine.
fn int_text_is_cacheable(bytes: &[u8], hex_allowed: bool) -> bool {
    let n = bytes.len();
    if hex_allowed && n >= 3 && bytes[0] == b'0' && (bytes[1] | 0x20) == b'x' {
        let digits = &bytes[2..];
        let lead = digits.iter().take_while(|&&b| b == b'0').count();
        let significant = digits[lead..]
            .iter()
            .take_while(|b| b.is_ascii_hexdigit())
            .count();
        return lead + significant > 0 && significant <= 8;
    }
    let mut i = 0;
    while i < n && matches!(bytes[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let mut limit = 0x7FFF_FFFFu64;
    if i < n && bytes[i] == b'-' {
        limit = 0x8000_0000;
        i += 1;
    } else if i < n && bytes[i] == b'+' {
        i += 1;
    }
    let mut acc = 0u64;
    while i < n && bytes[i].is_ascii_digit() {
        acc = acc * 10 + u64::from(bytes[i] - b'0');
        if acc > limit {
            return false;
        }
        i += 1;
    }
    true
}

// ---- Name-hash seed ----

static NAME_SEED: LazyGlobal<u64> = LazyGlobal::new();

/// Per-process seed for the label hash tables: row and column labels come from the game server,
/// and a seed it cannot know keeps it from choosing labels that share a bucket.
fn name_seed() -> u64 {
    *NAME_SEED.get_or_init(|| {
        let (lo, hi) = crate::platform::os_random::fresh_seed();
        lo ^ hi.rotate_left(32)
    })
}

/// Build the column and row label tables. `None` when a label cannot be read or is over a limit,
/// or when inserting them needs more probing than honest labels do.
unsafe fn build_name_tables(fp: &TwoDaFingerprint) -> Option<(NameHashTable, NameHashTable)> {
    let seed = name_seed();
    let mut cols = NameHashTable::with_expected_seeded(fp.num_cols, seed)?;
    for c in 0..fp.num_cols {
        let addr = fp.col_label.checked_add(c.checked_mul(EXO_STR_STRIDE)?)?;
        let bytes = unsafe { read_exo_bytes(addr) }?;
        if !cols.push_entry(bytes) || cols.probe_budget_exceeded(fp.num_cols) {
            return None;
        }
    }

    let mut rows = NameHashTable::with_expected_seeded(fp.num_rows, seed)?;
    for r in 0..fp.num_rows {
        let addr = fp.row_label.checked_add(r.checked_mul(EXO_STR_STRIDE)?)?;
        let bytes = unsafe { read_exo_bytes(addr) }?;
        if !rows.push_entry(bytes) || rows.probe_budget_exceeded(fp.num_rows) {
            return None;
        }
    }
    Some((cols, rows))
}

/// Registry entry recording that `fp` has no usable name index, so later lookups go to the
/// engine without scanning the table again.
fn failed_index(fp: TwoDaFingerprint) -> Option<TwoDaIndex> {
    let cols = NameHashTable::with_expected(0)?;
    let rows = NameHashTable::with_expected(0)?;
    let mut index = new_twoda_index(fp, 0, 0, cols, rows, 0, 0);
    index.names_failed = true;
    index.int_failed = true;
    index.float_failed = true;
    Some(index)
}

/// Build a `TwoDaIndex` from a live `C2DA` snapshot without holding any lock.
///
/// A part that cannot be built is recorded on the returned index (`names_failed`, `int_failed`,
/// `float_failed`) instead of being retried by every later lookup.
unsafe fn build_index_from_fingerprint(
    fp: TwoDaFingerprint,
    want_ints: bool,
    want_floats: bool,
) -> Option<TwoDaIndex> {
    let Some((cols, rows)) = (unsafe { build_name_tables(&fp) }) else {
        return failed_index(fp);
    };

    let mut int_default_ok = true;
    let (default_int, default_float_bits) = if fp.default_ptr != 0 && fp.default_len > 0 {
        let def_bytes = unsafe {
            core::slice::from_raw_parts(
                core::ptr::with_exposed_provenance::<u8>(fp.default_ptr),
                fp.default_len as usize,
            )
        };
        int_default_ok = int_text_is_cacheable(def_bytes, false);
        (
            parse_nwn_int_decimal(def_bytes),
            parse_nwn_float_strtod_bits(def_bytes),
        )
    } else {
        (0, 0)
    };

    let mut index = new_twoda_index(
        fp,
        fp.num_rows,
        fp.num_cols,
        cols,
        rows,
        default_int,
        default_float_bits,
    );

    // Tables over `MAX_2DA_CELLS` keep no flat cells and parse single cells on demand instead.
    let flat_cells = checked_cell_count(fp.num_rows, fp.num_cols).is_some();
    if !int_default_ok {
        index.int_failed = true;
    } else if want_ints && flat_cells {
        let attached = match unsafe { build_int_cells(&fp) } {
            Some(cells) => index.attach_int_cells(cells),
            None => false,
        };
        index.int_failed = !attached;
    }
    if want_floats && flat_cells {
        let attached = match unsafe { build_float_cells(&fp) } {
            Some(cells) => index.attach_float_cells(cells),
            None => false,
        };
        index.float_failed = !attached;
    }
    Some(index)
}

/// Publish a freshly built index; skipped when the registry is busy (the next lookup rebuilds).
fn store_index(c2da_key: usize, built: TwoDaIndex) {
    if let Some(mut reg) = registry_lock().try_lock() {
        let res = reg.insert(c2da_key, built);
        if res.reused_existing {
            STAT_REBUILDS.fetch_add(1, Ordering::Relaxed);
        }
        if res.evicted {
            STAT_EVICTIONS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Parse one live cell directly when a table exceeds `MAX_2DA_CELLS` so flat cell arrays
/// are skipped while O(1) column/row hash lookups remain active.
unsafe fn parse_single_int_cell(fp: &TwoDaFingerprint, row: usize, col: usize) -> Option<(bool, i32)> {
    let row_slot = fp
        .array_data
        .checked_add(row.checked_mul(core::mem::size_of::<usize>())?)?;
    let row_ptr = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<usize>(row_slot))
    };
    if row_ptr == 0 {
        return None;
    }
    let cell_addr = row_ptr.checked_add(col.checked_mul(EXO_STR_STRIDE)?)?;
    match unsafe { read_exo_cell(cell_addr) } {
        CellSlice::Blank => Some((false, 0)),
        CellSlice::NonBlankEmpty => Some((true, 0)),
        CellSlice::Bytes(b) if int_text_is_cacheable(b, true) => {
            let c = parse_nwn_int_cell(b);
            Some((c.valid, c.value))
        }
        CellSlice::Bytes(_) | CellSlice::Invalid => None,
    }
}

unsafe fn parse_single_float_cell(
    fp: &TwoDaFingerprint,
    row: usize,
    col: usize,
    blank_returns_true: bool,
) -> Option<(bool, f32)> {
    let row_slot = fp
        .array_data
        .checked_add(row.checked_mul(core::mem::size_of::<usize>())?)?;
    let row_ptr = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<usize>(row_slot))
    };
    if row_ptr == 0 {
        return None;
    }
    let cell_addr = row_ptr.checked_add(col.checked_mul(EXO_STR_STRIDE)?)?;
    match unsafe { read_exo_cell(cell_addr) } {
        CellSlice::Blank => Some((blank_returns_true, 0.0)),
        CellSlice::NonBlankEmpty => Some((true, 0.0)),
        CellSlice::Bytes(b) => {
            let c = parse_nwn_float_cell(b);
            Some((if blank_returns_true { true } else { c.valid }, c.value()))
        }
        CellSlice::Invalid => None,
    }
}

// ---- Query dispatchers (never hold SpinMutex across builds or engine calls) ----

#[derive(Copy, Clone)]
enum IntQuery<'a> {
    ByIndices(i32, i32),
    ByRowColName(i32, &'a [u8]),
    ByLabels(&'a [u8], &'a [u8]),
    ByRowNameCol(&'a [u8], i32),
}

#[derive(Copy, Clone)]
enum FloatQuery<'a> {
    ByIndices(i32, i32),
    ByRowColName(i32, &'a [u8]),
    ByLabels(&'a [u8], &'a [u8]),
    ByRowNameCol(&'a [u8], i32),
}

#[inline]
fn eval_int_cached(idx: &TwoDaIndex, q: IntQuery<'_>) -> (bool, i32) {
    match q {
        IntQuery::ByIndices(r, c) => idx.get_int_by_indices(r, c),
        IntQuery::ByRowColName(r, col) => idx.get_int_by_row_col_name(r, col),
        IntQuery::ByLabels(row, col) => idx.get_int_by_labels(row, col),
        IntQuery::ByRowNameCol(row, c) => idx.get_int_by_row_name_col(row, c),
    }
}

#[inline]
fn eval_float_cached(idx: &TwoDaIndex, q: FloatQuery<'_>) -> (bool, f32) {
    match q {
        FloatQuery::ByIndices(r, c) => idx.get_float_by_indices(r, c),
        FloatQuery::ByRowColName(r, col) => idx.get_float_by_row_col_name(r, col),
        FloatQuery::ByLabels(row, col) => idx.get_float_by_labels(row, col),
        FloatQuery::ByRowNameCol(row, c) => idx.get_float_by_row_name_col(row, c),
    }
}

#[inline]
fn resolve_int_coords(idx: &TwoDaIndex, q: IntQuery<'_>) -> (Option<(usize, usize)>, i32) {
    let pair = match q {
        IntQuery::ByIndices(r, c) => {
            if r >= 0 && c >= 0 && (r as usize) < idx.num_rows && (c as usize) < idx.num_cols {
                Some((r as usize, c as usize))
            } else {
                None
            }
        }
        IntQuery::ByRowColName(r, col) => {
            if r >= 0 && (r as usize) < idx.num_rows {
                idx.col_index(col).map(|c| (r as usize, c))
            } else {
                None
            }
        }
        IntQuery::ByLabels(row, col) => idx
            .row_index(row)
            .and_then(|r| idx.col_index(col).map(|c| (r, c))),
        IntQuery::ByRowNameCol(row, c) => {
            if c >= 0 && (c as usize) < idx.num_cols {
                idx.row_index(row).map(|r| (r, c as usize))
            } else {
                None
            }
        }
    };
    (pair, idx.default_int)
}

#[inline]
fn resolve_float_coords(
    idx: &TwoDaIndex,
    q: FloatQuery<'_>,
) -> (Option<(usize, usize)>, f32, bool) {
    let blank_returns_true = matches!(q, FloatQuery::ByRowNameCol(_, _));
    let pair = match q {
        FloatQuery::ByIndices(r, c) => {
            if r >= 0 && c >= 0 && (r as usize) < idx.num_rows && (c as usize) < idx.num_cols {
                Some((r as usize, c as usize))
            } else {
                None
            }
        }
        FloatQuery::ByRowColName(r, col) => {
            if r >= 0 && (r as usize) < idx.num_rows {
                idx.col_index(col).map(|c| (r as usize, c))
            } else {
                None
            }
        }
        FloatQuery::ByLabels(row, col) => idx
            .row_index(row)
            .and_then(|r| idx.col_index(col).map(|c| (r, c))),
        FloatQuery::ByRowNameCol(row, c) => {
            if c >= 0 && (c as usize) < idx.num_cols {
                idx.row_index(row).map(|r| (r, c as usize))
            } else {
                None
            }
        }
    };
    (pair, f32::from_bits(idx.default_float_bits), blank_returns_true)
}

unsafe fn query_col_with_fp(c2da_key: usize, fp: TwoDaFingerprint, col_bytes: &[u8]) -> Option<i32> {
    {
        let mut reg = registry_lock().try_lock()?;
        if let Some(idx) = reg.get_touch(c2da_key) {
            if idx.fingerprint == fp {
                if idx.names_failed {
                    return None;
                }
                STAT_HITS.fetch_add(1, Ordering::Relaxed);
                return Some(idx.col_index(col_bytes).map_or(-1, |c| c as i32));
            }
        }
    }

    STAT_MISSES.fetch_add(1, Ordering::Relaxed);
    let built = unsafe { build_index_from_fingerprint(fp, false, false) }?;
    let ans = if built.names_failed {
        None
    } else {
        Some(built.col_index(col_bytes).map_or(-1, |c| c as i32))
    };
    store_index(c2da_key, built);
    ans
}

unsafe fn query_row_with_fp(c2da_key: usize, fp: TwoDaFingerprint, row_bytes: &[u8]) -> Option<i32> {
    {
        let mut reg = registry_lock().try_lock()?;
        if let Some(idx) = reg.get_touch(c2da_key) {
            if idx.fingerprint == fp {
                if idx.names_failed {
                    return None;
                }
                STAT_HITS.fetch_add(1, Ordering::Relaxed);
                return Some(idx.row_index(row_bytes).map_or(-1, |r| r as i32));
            }
        }
    }

    STAT_MISSES.fetch_add(1, Ordering::Relaxed);
    let built = unsafe { build_index_from_fingerprint(fp, false, false) }?;
    let ans = if built.names_failed {
        None
    } else {
        Some(built.row_index(row_bytes).map_or(-1, |r| r as i32))
    };
    store_index(c2da_key, built);
    ans
}

unsafe fn query_row_and_col_with_fp(
    c2da_key: usize,
    fp: TwoDaFingerprint,
    row_bytes: &[u8],
    col_bytes: &[u8],
) -> Option<(i32, i32)> {
    {
        let mut reg = registry_lock().try_lock()?;
        if let Some(idx) = reg.get_touch(c2da_key) {
            if idx.fingerprint == fp {
                if idx.names_failed {
                    return None;
                }
                STAT_HITS.fetch_add(1, Ordering::Relaxed);
                let r = idx.row_index(row_bytes).map_or(-1, |v| v as i32);
                let c = idx.col_index(col_bytes).map_or(-1, |v| v as i32);
                return Some((r, c));
            }
        }
    }

    STAT_MISSES.fetch_add(1, Ordering::Relaxed);
    let built = unsafe { build_index_from_fingerprint(fp, false, false) }?;
    let ans = if built.names_failed {
        None
    } else {
        let r = built.row_index(row_bytes).map_or(-1, |v| v as i32);
        let c = built.col_index(col_bytes).map_or(-1, |v| v as i32);
        Some((r, c))
    };
    store_index(c2da_key, built);
    ans
}

unsafe fn query_int_with_fp(
    c2da_key: usize,
    fp: TwoDaFingerprint,
    q: IntQuery<'_>,
) -> Option<(bool, i32)> {
    let have_skeleton: bool;
    let mut direct_coords: Option<(Option<(usize, usize)>, i32)> = None;

    {
        let mut reg = registry_lock().try_lock()?;
        match reg.get_touch(c2da_key) {
            Some(idx) if idx.fingerprint == fp => {
                if idx.has_int_cache {
                    STAT_HITS.fetch_add(1, Ordering::Relaxed);
                    return Some(eval_int_cached(idx, q));
                }
                // A recorded failure sends the lookup to the engine without another scan.
                if idx.int_failed {
                    return None;
                }
                if checked_cell_count(fp.num_rows, fp.num_cols).is_none() {
                    STAT_HITS.fetch_add(1, Ordering::Relaxed);
                    direct_coords = Some(resolve_int_coords(idx, q));
                }
                have_skeleton = true;
            }
            _ => have_skeleton = false,
        }
    }

    if let Some((coords, def_int)) = direct_coords {
        return match coords {
            Some((r, c)) => unsafe { parse_single_int_cell(&fp, r, c) },
            None => Some((false, def_int)),
        };
    }

    STAT_MISSES.fetch_add(1, Ordering::Relaxed);
    if have_skeleton {
        let cells = unsafe { build_int_cells(&fp) };
        let mut reg = registry_lock().try_lock()?;
        let idx = reg.get_touch_mut(c2da_key)?;
        if idx.fingerprint != fp {
            return None;
        }
        let attached = match cells {
            Some(cells) => idx.attach_int_cells(cells),
            None => false,
        };
        if !attached {
            idx.int_failed = true;
            return None;
        }
        return Some(eval_int_cached(idx, q));
    }

    let built = unsafe { build_index_from_fingerprint(fp, true, false) }?;
    let ans = if built.has_int_cache {
        Some(eval_int_cached(&built, q))
    } else if built.int_failed {
        None
    } else {
        let (coords, def_int) = resolve_int_coords(&built, q);
        match coords {
            Some((r, c)) => unsafe { parse_single_int_cell(&fp, r, c) },
            None => Some((false, def_int)),
        }
    };
    store_index(c2da_key, built);
    ans
}

unsafe fn query_float_with_fp(
    c2da_key: usize,
    fp: TwoDaFingerprint,
    q: FloatQuery<'_>,
) -> Option<(bool, f32)> {
    let have_skeleton: bool;
    let mut direct_coords: Option<(Option<(usize, usize)>, f32, bool)> = None;

    {
        let mut reg = registry_lock().try_lock()?;
        match reg.get_touch(c2da_key) {
            Some(idx) if idx.fingerprint == fp => {
                if idx.has_float_cache {
                    STAT_HITS.fetch_add(1, Ordering::Relaxed);
                    return Some(eval_float_cached(idx, q));
                }
                // A recorded failure sends the lookup to the engine without another scan.
                if idx.float_failed {
                    return None;
                }
                if checked_cell_count(fp.num_rows, fp.num_cols).is_none() {
                    STAT_HITS.fetch_add(1, Ordering::Relaxed);
                    direct_coords = Some(resolve_float_coords(idx, q));
                }
                have_skeleton = true;
            }
            _ => have_skeleton = false,
        }
    }

    if let Some((coords, def_float, blank_returns_true)) = direct_coords {
        return match coords {
            Some((r, c)) => unsafe { parse_single_float_cell(&fp, r, c, blank_returns_true) },
            None => Some((false, def_float)),
        };
    }

    STAT_MISSES.fetch_add(1, Ordering::Relaxed);
    if have_skeleton {
        let cells = unsafe { build_float_cells(&fp) };
        let mut reg = registry_lock().try_lock()?;
        let idx = reg.get_touch_mut(c2da_key)?;
        if idx.fingerprint != fp {
            return None;
        }
        let attached = match cells {
            Some(cells) => idx.attach_float_cells(cells),
            None => false,
        };
        if !attached {
            idx.float_failed = true;
            return None;
        }
        return Some(eval_float_cached(idx, q));
    }

    let built = unsafe { build_index_from_fingerprint(fp, false, true) }?;
    let ans = if built.has_float_cache {
        Some(eval_float_cached(&built, q))
    } else if built.float_failed {
        None
    } else {
        let (coords, def_float, blank_returns_true) = resolve_float_coords(&built, q);
        match coords {
            Some((r, c)) => unsafe { parse_single_float_cell(&fp, r, c, blank_returns_true) },
            None => Some((false, def_float)),
        }
    };
    store_index(c2da_key, built);
    ans
}

// ---- Lifecycle invalidation hooks ----

unsafe extern "C" fn on_load_2d_array(this_ptr: isize, allow_missing: i32) -> i32 {
    invalidate_ptr(this_ptr as usize);
    let rc = if let Some(next) = unsafe { read_slot::<C2DALoad2DArrayFn>(&SLOT_LOAD_2D_ARRAY) } {
        unsafe { next(this_ptr, allow_missing) }
    } else {
        0
    };
    invalidate_ptr(this_ptr as usize);
    rc
}

unsafe extern "C" fn on_unload_2d_array(this_ptr: isize) {
    invalidate_ptr(this_ptr as usize);
    if let Some(next) = unsafe { read_slot::<C2DAUnload2DArrayFn>(&SLOT_UNLOAD_2D_ARRAY) } {
        unsafe { next(this_ptr) };
    }
    invalidate_ptr(this_ptr as usize);
}

unsafe extern "C" fn on_dtor(this_ptr: isize) {
    invalidate_ptr(this_ptr as usize);
    if let Some(next) = unsafe { read_slot::<C2DADtorFn>(&SLOT_DTOR) } {
        unsafe { next(this_ptr) };
    }
}

// ---- Query hooks ----

unsafe fn get_column_index_dispatch(
    this_ptr: isize,
    col_exo: isize,
    off: Option<&TwoDaOffsets>,
) -> i32 {
    if this_ptr == 0 || col_exo == 0 {
        return -1;
    }
    if is_enabled() {
        if let (Some(o), Some(col_bytes)) = (off, unsafe { read_exo_bytes(col_exo as usize) }) {
            if let Some(fp) = unsafe { read_fingerprint_at(this_ptr, o) } {
                if let Some(col_idx) = unsafe { query_col_with_fp(this_ptr as usize, fp, col_bytes) }
                {
                    return col_idx;
                }
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) = unsafe { read_slot::<C2DAGetColumnIndexFn>(&SLOT_GET_COL_INDEX) } {
        unsafe { next(this_ptr, col_exo) }
    } else {
        -1
    }
}

unsafe extern "C" fn on_get_column_index(this_ptr: isize, col_exo: isize) -> i32 {
    let off = TwoDaOffsets::from_builds();
    unsafe { get_column_index_dispatch(this_ptr, col_exo, off.as_ref()) }
}

unsafe extern "C" fn on_get_row_index(this_ptr: isize, row_exo: isize) -> i32 {
    if this_ptr == 0 || row_exo == 0 {
        return -1;
    }
    if is_enabled() {
        if let (Some(fp), Some(row_bytes)) = (
            unsafe { read_fingerprint(this_ptr) },
            unsafe { read_exo_bytes(row_exo as usize) },
        ) {
            if let Some(row_idx) = unsafe { query_row_with_fp(this_ptr as usize, fp, row_bytes) } {
                return row_idx;
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) = unsafe { read_slot::<C2DAGetRowIndexFn>(&SLOT_GET_ROW_INDEX) } {
        unsafe { next(this_ptr, row_exo) }
    } else {
        -1
    }
}

unsafe extern "C" fn on_get_int_by_index(
    this_ptr: isize,
    row: i32,
    col: i32,
    out_val: *mut i32,
) -> i32 {
    if this_ptr == 0 || out_val.is_null() {
        return 0;
    }
    if is_enabled() {
        if let Some(fp) = unsafe { read_fingerprint(this_ptr) } {
            if let Some((ok, val)) =
                unsafe { query_int_with_fp(this_ptr as usize, fp, IntQuery::ByIndices(row, col)) }
            {
                unsafe { core::ptr::write_unaligned(out_val, val) };
                return i32::from(ok);
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) = unsafe { read_slot::<C2DAGetINTEntryByIndexFn>(&SLOT_GET_INT_BY_INDEX) } {
        unsafe { next(this_ptr, row, col, out_val) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_int_by_col_name(
    this_ptr: isize,
    row: i32,
    col_exo: isize,
    out_val: *mut i32,
) -> i32 {
    if this_ptr == 0 || col_exo == 0 || out_val.is_null() {
        return 0;
    }
    if is_enabled() {
        if let (Some(fp), Some(col_bytes)) = (
            unsafe { read_fingerprint(this_ptr) },
            unsafe { read_exo_bytes(col_exo as usize) },
        ) {
            if let Some((ok, val)) = unsafe {
                query_int_with_fp(this_ptr as usize, fp, IntQuery::ByRowColName(row, col_bytes))
            } {
                unsafe { core::ptr::write_unaligned(out_val, val) };
                return i32::from(ok);
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) = unsafe { read_slot::<C2DAGetINTEntryFn>(&SLOT_GET_INT_BY_COL_NAME) } {
        unsafe { next(this_ptr, row, col_exo, out_val) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_int_by_label(
    this_ptr: isize,
    row_exo: isize,
    col_exo: isize,
    out_val: *mut i32,
) -> i32 {
    if this_ptr == 0 || row_exo == 0 || col_exo == 0 || out_val.is_null() {
        return 0;
    }
    if is_enabled() {
        if let (Some(fp), Some(row_bytes), Some(col_bytes)) = (
            unsafe { read_fingerprint(this_ptr) },
            unsafe { read_exo_bytes(row_exo as usize) },
            unsafe { read_exo_bytes(col_exo as usize) },
        ) {
            if let Some((ok, val)) = unsafe {
                query_int_with_fp(
                    this_ptr as usize,
                    fp,
                    IntQuery::ByLabels(row_bytes, col_bytes),
                )
            } {
                unsafe { core::ptr::write_unaligned(out_val, val) };
                return i32::from(ok);
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) = unsafe { read_slot::<C2DAGetINTEntryByLabelFn>(&SLOT_GET_INT_BY_LABEL) } {
        unsafe { next(this_ptr, row_exo, col_exo, out_val) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_int_by_row_name(
    this_ptr: isize,
    row_exo: isize,
    col: i32,
    out_val: *mut i32,
) -> i32 {
    if this_ptr == 0 || row_exo == 0 || out_val.is_null() {
        return 0;
    }
    if is_enabled() {
        if let (Some(fp), Some(row_bytes)) = (
            unsafe { read_fingerprint(this_ptr) },
            unsafe { read_exo_bytes(row_exo as usize) },
        ) {
            if let Some((ok, val)) = unsafe {
                query_int_with_fp(this_ptr as usize, fp, IntQuery::ByRowNameCol(row_bytes, col))
            } {
                unsafe { core::ptr::write_unaligned(out_val, val) };
                return i32::from(ok);
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) =
        unsafe { read_slot::<C2DAGetINTEntryByRowLabelFn>(&SLOT_GET_INT_BY_ROW_NAME) }
    {
        unsafe { next(this_ptr, row_exo, col, out_val) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_float_by_index(
    this_ptr: isize,
    row: i32,
    col: i32,
    out_val: *mut f32,
) -> i32 {
    if this_ptr == 0 || out_val.is_null() {
        return 0;
    }
    if is_enabled() {
        if let Some(fp) = unsafe { read_fingerprint(this_ptr) } {
            if let Some((ok, val)) = unsafe {
                query_float_with_fp(this_ptr as usize, fp, FloatQuery::ByIndices(row, col))
            } {
                unsafe { core::ptr::write_unaligned(out_val, val) };
                return i32::from(ok);
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) =
        unsafe { read_slot::<C2DAGetFLOATEntryByIndexFn>(&SLOT_GET_FLOAT_BY_INDEX) }
    {
        unsafe { next(this_ptr, row, col, out_val) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_float_by_col_name(
    this_ptr: isize,
    row: i32,
    col_exo: isize,
    out_val: *mut f32,
) -> i32 {
    if this_ptr == 0 || col_exo == 0 || out_val.is_null() {
        return 0;
    }
    if is_enabled() {
        if let (Some(fp), Some(col_bytes)) = (
            unsafe { read_fingerprint(this_ptr) },
            unsafe { read_exo_bytes(col_exo as usize) },
        ) {
            if let Some((ok, val)) = unsafe {
                query_float_with_fp(
                    this_ptr as usize,
                    fp,
                    FloatQuery::ByRowColName(row, col_bytes),
                )
            } {
                unsafe { core::ptr::write_unaligned(out_val, val) };
                return i32::from(ok);
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) = unsafe { read_slot::<C2DAGetFLOATEntryFn>(&SLOT_GET_FLOAT_BY_COL_NAME) } {
        unsafe { next(this_ptr, row, col_exo, out_val) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_float_by_label(
    this_ptr: isize,
    row_exo: isize,
    col_exo: isize,
    out_val: *mut f32,
) -> i32 {
    if this_ptr == 0 || row_exo == 0 || col_exo == 0 || out_val.is_null() {
        return 0;
    }
    if is_enabled() {
        if let (Some(fp), Some(row_bytes), Some(col_bytes)) = (
            unsafe { read_fingerprint(this_ptr) },
            unsafe { read_exo_bytes(row_exo as usize) },
            unsafe { read_exo_bytes(col_exo as usize) },
        ) {
            if let Some((ok, val)) = unsafe {
                query_float_with_fp(
                    this_ptr as usize,
                    fp,
                    FloatQuery::ByLabels(row_bytes, col_bytes),
                )
            } {
                unsafe { core::ptr::write_unaligned(out_val, val) };
                return i32::from(ok);
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) =
        unsafe { read_slot::<C2DAGetFLOATEntryByLabelFn>(&SLOT_GET_FLOAT_BY_LABEL) }
    {
        unsafe { next(this_ptr, row_exo, col_exo, out_val) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_float_by_row_name(
    this_ptr: isize,
    row_exo: isize,
    col: i32,
    out_val: *mut f32,
) -> i32 {
    if this_ptr == 0 || row_exo == 0 || out_val.is_null() {
        return 0;
    }
    if is_enabled() {
        if let (Some(fp), Some(row_bytes)) = (
            unsafe { read_fingerprint(this_ptr) },
            unsafe { read_exo_bytes(row_exo as usize) },
        ) {
            if let Some((ok, val)) = unsafe {
                query_float_with_fp(
                    this_ptr as usize,
                    fp,
                    FloatQuery::ByRowNameCol(row_bytes, col),
                )
            } {
                unsafe { core::ptr::write_unaligned(out_val, val) };
                return i32::from(ok);
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) =
        unsafe { read_slot::<C2DAGetFLOATEntryByRowLabelFn>(&SLOT_GET_FLOAT_BY_ROW_NAME) }
    {
        unsafe { next(this_ptr, row_exo, col, out_val) }
    } else {
        0
    }
}

// A label that was not found arrives as index -1: `C2DA::GetCExoStringEntry(int, int, CExoString*)`
// (0x5438e0, Linux) rejects negative indices and takes its default-value path, as stock does.
#[inline]
unsafe fn call_str_by_index(this_ptr: isize, row: i32, col: i32, out_str: isize) -> Option<i32> {
    let f = unsafe { read_trampoline::<C2DAGetCExoStringEntryByIndexFn>(&FN_GET_STR_BY_INDEX) }?;
    Some(unsafe { f(this_ptr, row, col, out_str) })
}

unsafe fn get_str_by_col_name_dispatch(
    this_ptr: isize,
    row: i32,
    col_exo: isize,
    out_str: isize,
    off: Option<&TwoDaOffsets>,
) -> i32 {
    if this_ptr == 0 || col_exo == 0 || out_str == 0 {
        return 0;
    }
    if is_enabled() {
        if let (Some(o), Some(col_bytes)) = (off, unsafe { read_exo_bytes(col_exo as usize) }) {
            if let Some(fp) = unsafe { read_fingerprint_at(this_ptr, o) } {
                if let Some(col_idx) = unsafe { query_col_with_fp(this_ptr as usize, fp, col_bytes) }
                {
                    if let Some(rc) = unsafe { call_str_by_index(this_ptr, row, col_idx, out_str) }
                    {
                        return i32::from((rc & 0xff) != 0);
                    }
                }
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) =
        unsafe { read_slot::<C2DAGetCExoStringEntryFn>(&SLOT_GET_STR_BY_COL_NAME) }
    {
        unsafe { next(this_ptr, row, col_exo, out_str) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_str_by_col_name(
    this_ptr: isize,
    row: i32,
    col_exo: isize,
    out_str: isize,
) -> i32 {
    let off = TwoDaOffsets::from_builds();
    unsafe { get_str_by_col_name_dispatch(this_ptr, row, col_exo, out_str, off.as_ref()) }
}

unsafe fn get_str_by_label_dispatch(
    this_ptr: isize,
    row_exo: isize,
    col_exo: isize,
    out_str: isize,
    off: Option<&TwoDaOffsets>,
) -> i32 {
    if this_ptr == 0 || row_exo == 0 || col_exo == 0 || out_str == 0 {
        return 0;
    }
    if is_enabled() {
        if let (Some(o), Some(row_bytes), Some(col_bytes)) = (
            off,
            unsafe { read_exo_bytes(row_exo as usize) },
            unsafe { read_exo_bytes(col_exo as usize) },
        ) {
            if let Some(fp) = unsafe { read_fingerprint_at(this_ptr, o) } {
                if let Some((row_idx, col_idx)) = unsafe {
                    query_row_and_col_with_fp(this_ptr as usize, fp, row_bytes, col_bytes)
                } {
                    if let Some(rc) =
                        unsafe { call_str_by_index(this_ptr, row_idx, col_idx, out_str) }
                    {
                        return i32::from((rc & 0xff) != 0);
                    }
                }
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) =
        unsafe { read_slot::<C2DAGetCExoStringEntryByLabelFn>(&SLOT_GET_STR_BY_LABEL) }
    {
        unsafe { next(this_ptr, row_exo, col_exo, out_str) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_str_by_label(
    this_ptr: isize,
    row_exo: isize,
    col_exo: isize,
    out_str: isize,
) -> i32 {
    let off = TwoDaOffsets::from_builds();
    unsafe { get_str_by_label_dispatch(this_ptr, row_exo, col_exo, out_str, off.as_ref()) }
}

unsafe fn get_str_by_row_name_dispatch(
    this_ptr: isize,
    row_exo: isize,
    col: i32,
    out_str: isize,
    off: Option<&TwoDaOffsets>,
) -> i32 {
    if this_ptr == 0 || row_exo == 0 || out_str == 0 {
        return 0;
    }
    if is_enabled() {
        if let (Some(o), Some(row_bytes)) = (off, unsafe { read_exo_bytes(row_exo as usize) }) {
            if let Some(fp) = unsafe { read_fingerprint_at(this_ptr, o) } {
                if let Some(row_idx) = unsafe { query_row_with_fp(this_ptr as usize, fp, row_bytes) }
                {
                    if let Some(rc) = unsafe { call_str_by_index(this_ptr, row_idx, col, out_str) }
                    {
                        return i32::from((rc & 0xff) != 0);
                    }
                }
            }
        }
        STAT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(next) =
        unsafe { read_slot::<C2DAGetCExoStringEntryByRowLabelFn>(&SLOT_GET_STR_BY_ROW_NAME) }
    {
        unsafe { next(this_ptr, row_exo, col, out_str) }
    } else {
        0
    }
}

unsafe extern "C" fn on_get_str_by_row_name(
    this_ptr: isize,
    row_exo: isize,
    col: i32,
    out_str: isize,
) -> i32 {
    let off = TwoDaOffsets::from_builds();
    unsafe { get_str_by_row_name_dispatch(this_ptr, row_exo, col, out_str, off.as_ref()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes tests that touch the process-global `REGISTRY` and `STAT_*` counters.
    static TEST_SERIAL: SpinMutex<()> = SpinMutex::new(());

    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    struct FakeExoString {
        ptr: usize,
        len: u32,
        cap: u32,
    }

    impl FakeExoString {
        fn from_bytes(buf: &[u8]) -> Self {
            if buf.is_empty() {
                Self {
                    ptr: 0,
                    len: 0,
                    cap: 0,
                }
            } else {
                Self {
                    ptr: buf.as_ptr().expose_provenance(),
                    len: buf.len() as u32,
                    cap: (buf.len() + 1) as u32,
                }
            }
        }
    }

    struct FakeTwoDa {
        _backing: Vec<Vec<u8>>,
        default_buf: Vec<u8>,
        col_labels: Vec<FakeExoString>,
        row_labels: Vec<FakeExoString>,
        rows_storage: Vec<Vec<FakeExoString>>,
        row_ptrs: Vec<usize>,
    }

    impl FakeTwoDa {
        fn new(
            default_val: &[u8],
            cols: &[&[u8]],
            rows: &[&[u8]],
            grid: &[&[&[u8]]],
        ) -> Self {
            let mut backing: Vec<Vec<u8>> = Vec::new();
            let push_str = |backing: &mut Vec<Vec<u8>>, s: &[u8]| -> FakeExoString {
                if s.is_empty() {
                    return FakeExoString::from_bytes(&[]);
                }
                let mut owned = Vec::with_capacity(s.len() + 1);
                owned.extend_from_slice(s);
                owned.push(0);
                let ptr = owned.as_ptr().expose_provenance();
                let len = s.len() as u32;
                let cap = owned.len() as u32;
                backing.push(owned);
                FakeExoString { ptr, len, cap }
            };

            let mut default_buf = Vec::with_capacity(default_val.len() + 1);
            default_buf.extend_from_slice(default_val);
            default_buf.push(0);

            let mut col_labels = Vec::with_capacity(cols.len());
            for &c in cols {
                col_labels.push(push_str(&mut backing, c));
            }
            let mut row_labels = Vec::with_capacity(rows.len());
            for &r in rows {
                row_labels.push(push_str(&mut backing, r));
            }
            let mut rows_storage = Vec::with_capacity(grid.len());
            for &row in grid {
                let mut cells = Vec::with_capacity(row.len());
                for &cell in row {
                    cells.push(push_str(&mut backing, cell));
                }
                rows_storage.push(cells);
            }
            let row_ptrs: Vec<usize> = rows_storage
                .iter()
                .map(|r| r.as_ptr().expose_provenance())
                .collect();

            Self {
                _backing: backing,
                default_buf,
                col_labels,
                row_labels,
                rows_storage,
                row_ptrs,
            }
        }

        fn fingerprint(&self) -> TwoDaFingerprint {
            let default_len = self.default_buf.len().saturating_sub(1) as u32;
            TwoDaFingerprint {
                array_data: self.row_ptrs.as_ptr().expose_provenance(),
                row_label: self.row_labels.as_ptr().expose_provenance(),
                col_label: self.col_labels.as_ptr().expose_provenance(),
                num_rows: self.rows_storage.len(),
                num_cols: self.col_labels.len(),
                default_ptr: if default_len > 0 {
                    self.default_buf.as_ptr().expose_provenance()
                } else {
                    0
                },
                default_len,
            }
        }
    }

    #[repr(C, align(8))]
    struct MockC2da {
        rows: i32,
        columns: i32,
        array_data: isize,
        row_label: isize,
        column_label: isize,
        default_value_ptr: isize,
        default_value_len: u32,
        loaded: i32,
    }

    impl MockC2da {
        fn offsets() -> TwoDaOffsets {
            TwoDaOffsets {
                rows: core::mem::offset_of!(MockC2da, rows),
                columns: core::mem::offset_of!(MockC2da, columns),
                array_data: core::mem::offset_of!(MockC2da, array_data),
                row_label: core::mem::offset_of!(MockC2da, row_label),
                column_label: core::mem::offset_of!(MockC2da, column_label),
                default_value_ptr: core::mem::offset_of!(MockC2da, default_value_ptr),
                default_value_len: core::mem::offset_of!(MockC2da, default_value_len),
                loaded: core::mem::offset_of!(MockC2da, loaded),
            }
        }

        fn from_fake(t: &FakeTwoDa) -> Self {
            let fp = t.fingerprint();
            Self {
                rows: fp.num_rows as i32,
                columns: fp.num_cols as i32,
                array_data: fp.array_data as isize,
                row_label: fp.row_label as isize,
                column_label: fp.col_label as isize,
                default_value_ptr: fp.default_ptr as isize,
                default_value_len: fp.default_len,
                loaded: 1,
            }
        }

        fn as_isize(&self) -> isize {
            (&raw const *self).expose_provenance() as isize
        }
    }

    struct TwoDaTestGuard {
        knob_slot: Option<u16>,
    }

    impl TwoDaTestGuard {
        fn new() -> Self {
            clear_cache();
            stats_reset();
            LIVE.store(false, Ordering::Release);
            ENABLED.store(true, Ordering::Release);
            FN_GET_STR_BY_INDEX.store(core::ptr::null_mut(), Ordering::Release);
            SLOT_GET_COL_INDEX.store(core::ptr::null_mut(), Ordering::Release);
            SLOT_GET_STR_BY_COL_NAME.store(core::ptr::null_mut(), Ordering::Release);
            SLOT_GET_STR_BY_LABEL.store(core::ptr::null_mut(), Ordering::Release);
            SLOT_GET_STR_BY_ROW_NAME.store(core::ptr::null_mut(), Ordering::Release);
            Self { knob_slot: None }
        }
    }

    impl Drop for TwoDaTestGuard {
        fn drop(&mut self) {
            if let Some(slot) = self.knob_slot {
                let _ = crate::runtime::knobs::set_live(slot, cx_core::framework::knob_store::encode_bool(true));
            }
            K_ENABLED.clear_cache();
            LIVE.store(false, Ordering::Release);
            ENABLED.store(true, Ordering::Release);
            FN_GET_STR_BY_INDEX.store(core::ptr::null_mut(), Ordering::Release);
            SLOT_GET_COL_INDEX.store(core::ptr::null_mut(), Ordering::Release);
            SLOT_GET_STR_BY_COL_NAME.store(core::ptr::null_mut(), Ordering::Release);
            SLOT_GET_STR_BY_LABEL.store(core::ptr::null_mut(), Ordering::Release);
            SLOT_GET_STR_BY_ROW_NAME.store(core::ptr::null_mut(), Ordering::Release);
            clear_cache();
            stats_reset();
        }
    }

    #[test]
    fn live_memory_query_pipeline_and_invalidation() {
        let _guard = TEST_SERIAL.lock();
        clear_cache();
        stats_reset();

        let table = FakeTwoDa::new(
            b"-99",
            &[b"LABEL", b"FootstepType", b"WalkDist", b"footsteptype"],
            &[b"0", b"1", b"0"],
            &[
                &[b"Human", b"0x10", b"1.75", b"999"],
                &[b"Elf", b"", b"", b"-5"],
                &[b"Dwarf", b"7", b"2.5e-1", b"0"],
            ],
        );
        let fp = table.fingerprint();
        let key = (&raw const table).expose_provenance();

        // First lookup populates skeleton and preserves duplicate first-match order.
        assert_eq!(
            unsafe { query_col_with_fp(key, fp, b"FOOTSTEPTYPE") },
            Some(1)
        );
        assert_eq!(unsafe { query_row_with_fp(key, fp, b"0") }, Some(0));
        assert_eq!(unsafe { query_col_with_fp(key, fp, b"missing") }, Some(-1));

        // Int queries lazily build int cache and match vanilla semantics.
        assert_eq!(
            unsafe { query_int_with_fp(key, fp, IntQuery::ByRowColName(0, b"footsteptype")) },
            Some((true, 16))
        );
        assert_eq!(
            unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(1, 1)) },
            Some((false, 0))
        );
        assert_eq!(
            unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(99, 1)) },
            Some((false, -99))
        );
        assert_eq!(
            unsafe { query_int_with_fp(key, fp, IntQuery::ByRowNameCol(b"1", 3)) },
            Some((true, -5))
        );

        // Float queries lazily build float cache, including the 4th overload blank quirk.
        assert_eq!(
            unsafe { query_float_with_fp(key, fp, FloatQuery::ByLabels(b"0", b"walkdist")) },
            Some((true, 1.75))
        );
        assert_eq!(
            unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(1, 2)) },
            Some((false, 0.0))
        );
        assert_eq!(
            unsafe { query_float_with_fp(key, fp, FloatQuery::ByRowNameCol(b"1", 2)) },
            Some((true, 0.0))
        );
        assert_eq!(
            unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(-1, 0)) },
            Some((false, -99.0))
        );

        let snap = stats_snapshot();
        assert!(snap.hits >= 6);
        assert!(snap.misses >= 1);
        assert_eq!(snap.live_tables, 1);

        // Explicit invalidation evicts entry cleanly.
        invalidate_ptr(key);
        let snap2 = stats_snapshot();
        assert_eq!(snap2.live_tables, 0);
        assert!(snap2.evictions >= 1);

        // Null pointer guards on extern "C" hooks never dereference null.
        assert_eq!(
            unsafe { on_get_int_by_index(0, 0, 0, core::ptr::null_mut()) },
            0
        );
        assert_eq!(
            unsafe { on_get_float_by_index(0, 0, 0, core::ptr::null_mut()) },
            0
        );
        assert_eq!(unsafe { on_get_column_index(0, 0) }, -1);
        assert_eq!(unsafe { on_get_row_index(0, 0) }, -1);

        clear_cache();
    }

    #[test]
    fn read_exo_bytes_handles_null_empty_and_bounded_strings() {
        assert_eq!(core::mem::size_of::<FakeExoString>(), EXO_STR_STRIDE);
        assert_eq!(unsafe { read_exo_bytes(0) }, None);

        let empty = FakeExoString::from_bytes(&[]);
        assert_eq!(
            unsafe { read_exo_bytes((&raw const empty).expose_provenance()) },
            Some(&[][..])
        );

        let raw = b"ModelName\0";
        let valid = FakeExoString {
            ptr: raw.as_ptr().expose_provenance(),
            len: 9,
            cap: 10,
        };
        assert_eq!(
            unsafe { read_exo_bytes((&raw const valid).expose_provenance()) },
            Some(&b"ModelName"[..])
        );

        let malformed = FakeExoString {
            ptr: 0,
            len: 5,
            cap: 6,
        };
        assert_eq!(
            unsafe { read_exo_bytes((&raw const malformed).expose_provenance()) },
            None
        );

        let huge = FakeExoString {
            ptr: raw.as_ptr().expose_provenance(),
            len: (MAX_CELL_STR_BYTES + 1) as u32,
            cap: (MAX_CELL_STR_BYTES + 2) as u32,
        };
        assert_eq!(
            unsafe { read_exo_bytes((&raw const huge).expose_provenance()) },
            None
        );

        // Embedded NUL is rejected by `read_exo_bytes` (label matching parity with `strcasecmp`)
        // while still readable by `read_exo_cell` (numeric parsers stop at first NUL).
        let embedded = b"AB\0CD\0";
        let emb_str = FakeExoString {
            ptr: embedded.as_ptr().expose_provenance(),
            len: 5,
            cap: 6,
        };
        assert_eq!(
            unsafe { read_exo_bytes((&raw const emb_str).expose_provenance()) },
            None
        );
        match unsafe { read_exo_cell((&raw const emb_str).expose_provenance()) } {
            CellSlice::Bytes(b) => assert_eq!(b, b"AB\0CD"),
            _ => panic!("expected CellSlice::Bytes for embedded NUL cell"),
        }

        // Non-zero len with null backing pointer classifies as `NonBlankEmpty` for cells.
        match unsafe { read_exo_cell((&raw const malformed).expose_provenance()) } {
            CellSlice::NonBlankEmpty => {}
            _ => panic!("expected CellSlice::NonBlankEmpty"),
        }
        match unsafe { read_exo_cell(0) } {
            CellSlice::Invalid => {}
            _ => panic!("expected CellSlice::Invalid on null descriptor"),
        }
        // Small sentinel or wrap-around addresses are rejected without dereferencing.
        assert_eq!(unsafe { read_exo_bytes(MIN_VALID_PTR - 1) }, None);
        assert_eq!(unsafe { read_exo_bytes(usize::MAX) }, None);
        assert!(matches!(unsafe { read_exo_cell(usize::MAX) }, CellSlice::Invalid));
    }

    #[test]
    fn aba_fingerprint_replacement_hex_floats_and_set_enabled() {
        let _guard = TEST_SERIAL.lock();
        clear_cache();
        stats_reset();

        let t1 = FakeTwoDa::new(
            b"12",
            &[b"LABEL", b"VAL"],
            &[b"0", b"1"],
            &[
                &[b"First", b"0x1.8p+1"],
                &[b"Second", b"-0x1p-2"],
            ],
        );
        let t2 = FakeTwoDa::new(
            b"-4",
            &[b"LABEL", b"VAL"],
            &[b"0", b"1"],
            &[
                &[b"Reloaded", b"100"],
                &[b"Reloaded2", b"0x20"],
            ],
        );

        // Reuse the exact same cache key to simulate reload / address reuse with a changed fingerprint.
        let shared_key = 0xDEAD_BEE0usize;
        let fp1 = t1.fingerprint();
        let fp2 = t2.fingerprint();
        assert_ne!(fp1, fp2);

        assert_eq!(
            unsafe { query_float_with_fp(shared_key, fp1, FloatQuery::ByLabels(b"0", b"val")) },
            Some((true, 3.0))
        );
        assert_eq!(
            unsafe { query_float_with_fp(shared_key, fp1, FloatQuery::ByIndices(1, 1)) },
            Some((true, -0.25))
        );
        assert_eq!(
            unsafe { query_float_with_fp(shared_key, fp1, FloatQuery::ByRowColName(0, b"VAL")) },
            Some((true, 3.0))
        );

        // Querying same key with `fp2` detects fingerprint change and rebuilds cleanly.
        assert_eq!(
            unsafe { query_int_with_fp(shared_key, fp2, IntQuery::ByLabels(b"0", b"VAL")) },
            Some((true, 100))
        );
        assert_eq!(
            unsafe { query_int_with_fp(shared_key, fp2, IntQuery::ByIndices(1, 1)) },
            Some((true, 32))
        );
        assert_eq!(
            unsafe { query_int_with_fp(shared_key, fp2, IntQuery::ByRowNameCol(b"missing", 1)) },
            Some((false, -4))
        );

        let snap = stats_snapshot();
        assert!(snap.rebuilds >= 1);
        assert_eq!(snap.live_tables, 1);

        // Disabling via `set_enabled(false)` clears live tables; re-enabling restores flag.
        set_enabled(false);
        assert!(!enabled());
        assert_eq!(stats_snapshot().live_tables, 0);
        set_enabled(true);
        assert!(enabled());
    }

    #[test]
    fn direct_single_cell_parse_and_zero_col_table_paths() {
        let _guard = TEST_SERIAL.lock();
        clear_cache();
        stats_reset();

        let mut table = FakeTwoDa::new(
            b"0",
            &[b"A", b"B"],
            &[b"r0"],
            &[&[b"0x7fffffff", b""]],
        );
        // Replace cell (0, 1) with a non-blank null-pointer descriptor (`len > 0, ptr == 0`),
        // then refresh the exposed row pointer after mutating the backing vector.
        table.rows_storage[0][1] = FakeExoString {
            ptr: 0,
            len: 3,
            cap: 4,
        };
        table.row_ptrs[0] = table.rows_storage[0].as_ptr().expose_provenance();
        let fp = table.fingerprint();

        assert_eq!(unsafe { parse_single_int_cell(&fp, 0, 0) }, Some((true, i32::MAX)));
        assert_eq!(unsafe { parse_single_int_cell(&fp, 0, 1) }, Some((true, 0)));
        assert_eq!(unsafe { parse_single_float_cell(&fp, 0, 1, false) }, Some((true, 0.0)));
        assert_eq!(unsafe { parse_single_float_cell(&fp, 0, 1, true) }, Some((true, 0.0)));

        // Zero-column fingerprint returns empty cell vector without dereferencing row pointers.
        let zero_col_fp = TwoDaFingerprint {
            array_data: 0,
            row_label: 0,
            col_label: 0,
            num_rows: 3,
            num_cols: 0,
            default_ptr: 0,
            default_len: 0,
        };
        assert_eq!(unsafe { build_int_cells(&zero_col_fp) }, Some(Vec::new()));
        assert_eq!(unsafe { build_float_cells(&zero_col_fp) }, Some(Vec::new()));

        // `query_row_and_col_with_fp` returns (-1, -1) on missing labels cleanly.
        let key = (&raw const table).expose_provenance();
        assert_eq!(
            unsafe { query_row_and_col_with_fp(key, fp, b"R0", b"a") },
            Some((0, 0))
        );
        assert_eq!(
            unsafe { query_row_and_col_with_fp(key, fp, b"nope", b"nope") },
            Some((-1, -1))
        );

        clear_cache();
    }

    #[test]
    fn read_fingerprint_handles_corrupt_counts_and_default_str() {
        let off = MockC2da::offsets();
        let table = FakeTwoDa::new(
            b"42",
            &[b"LABEL", b"VAL"],
            &[b"0"],
            &[&[b"Row0", b"10"]],
        );
        let valid = MockC2da::from_fake(&table);
        let fp = unsafe { read_fingerprint_at(valid.as_isize(), &off) }.expect("valid C2DA");
        assert_eq!(fp.num_rows, 1);
        assert_eq!(fp.num_cols, 2);
        assert_eq!(fp.default_len, 2);

        // Null / sentinel base addresses rejected safely.
        assert_eq!(unsafe { read_fingerprint_at(0, &off) }, None);
        assert_eq!(unsafe { read_fingerprint_at(-1, &off) }, None);

        // Unloaded table rejected.
        let mut unloaded = MockC2da::from_fake(&table);
        unloaded.loaded = 0;
        assert_eq!(unsafe { read_fingerprint_at(unloaded.as_isize(), &off) }, None);

        // Negative row or column counts rejected.
        let mut neg_rows = MockC2da::from_fake(&table);
        neg_rows.rows = -1;
        assert_eq!(unsafe { read_fingerprint_at(neg_rows.as_isize(), &off) }, None);

        let mut neg_cols = MockC2da::from_fake(&table);
        neg_cols.columns = -7;
        assert_eq!(unsafe { read_fingerprint_at(neg_cols.as_isize(), &off) }, None);

        // Null backing arrays for non-empty dimensions rejected.
        let mut null_data = MockC2da::from_fake(&table);
        null_data.array_data = 0;
        assert_eq!(unsafe { read_fingerprint_at(null_data.as_isize(), &off) }, None);

        let mut null_rows = MockC2da::from_fake(&table);
        null_rows.row_label = 0;
        assert_eq!(unsafe { read_fingerprint_at(null_rows.as_isize(), &off) }, None);

        let mut null_cols = MockC2da::from_fake(&table);
        null_cols.column_label = 0;
        assert_eq!(unsafe { read_fingerprint_at(null_cols.as_isize(), &off) }, None);

        // Non-null UNINITIALIZED buffer with `default_len == 0` MUST NOT be dereferenced!
        // Miri immediately flags any read of `uninit_default`.
        let uninit_default = core::mem::MaybeUninit::<[u8; 8]>::uninit();
        let mut empty_def = MockC2da::from_fake(&table);
        empty_def.default_value_ptr = uninit_default.as_ptr().expose_provenance() as isize;
        empty_def.default_value_len = 0;
        let fp_empty_def =
            unsafe { read_fingerprint_at(empty_def.as_isize(), &off) }.expect("empty default ok");
        assert_eq!(fp_empty_def.default_ptr, 0);
        assert_eq!(fp_empty_def.default_len, 0);

        // Non-zero default_len with null pointer rejected.
        let mut bad_def = MockC2da::from_fake(&table);
        bad_def.default_value_ptr = 0;
        bad_def.default_value_len = 4;
        assert_eq!(unsafe { read_fingerprint_at(bad_def.as_isize(), &off) }, None);
    }

    static MOCK_STR_BY_IDX_CALLS: AtomicU64 = AtomicU64::new(0);
    static MOCK_STR_BY_IDX_RC: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(1);
    static MOCK_STR_LAST_ROW: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-99);
    static MOCK_STR_LAST_COL: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-99);
    static MOCK_STR_ORIG_CALLS: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" fn mock_str_by_index(
        _this: isize,
        row: i32,
        col: i32,
        _out: isize,
    ) -> i32 {
        MOCK_STR_BY_IDX_CALLS.fetch_add(1, Ordering::Relaxed);
        MOCK_STR_LAST_ROW.store(row, Ordering::Release);
        MOCK_STR_LAST_COL.store(col, Ordering::Release);
        MOCK_STR_BY_IDX_RC.load(Ordering::Acquire)
    }

    unsafe extern "C" fn mock_str_col_orig(
        _this: isize,
        _row: i32,
        _col_exo: isize,
        _out: isize,
    ) -> i32 {
        MOCK_STR_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        7
    }

    unsafe extern "C" fn mock_str_label_orig(
        _this: isize,
        _row_exo: isize,
        _col_exo: isize,
        _out: isize,
    ) -> i32 {
        MOCK_STR_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        8
    }

    unsafe extern "C" fn mock_str_row_orig(
        _this: isize,
        _row_exo: isize,
        _col: i32,
        _out: isize,
    ) -> i32 {
        MOCK_STR_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        9
    }

    #[test]
    fn get_str_hooks_forward_to_by_index_and_mask_low_byte() {
        let _serial = TEST_SERIAL.lock();
        let mut guard = TwoDaTestGuard::new();
        MOCK_STR_BY_IDX_CALLS.store(0, Ordering::Relaxed);
        MOCK_STR_ORIG_CALLS.store(0, Ordering::Relaxed);
        MOCK_STR_BY_IDX_RC.store(0x201, Ordering::Release);

        let slot_k = crate::runtime::knobs::bind_bool(b"perf.twoda", true, true).expect("bind knob");
        guard.knob_slot = Some(slot_k);
        K_ENABLED.clear_cache();
        LIVE.store(true, Ordering::Release);
        assert!(is_armed());

        FN_GET_STR_BY_INDEX.store(
            (mock_str_by_index as *const c_void).cast_mut(),
            Ordering::Release,
        );
        let mut orig_col_slot: isize = (mock_str_col_orig as *const ()).expose_provenance() as isize;
        let mut orig_lbl_slot: isize = (mock_str_label_orig as *const ()).expose_provenance() as isize;
        let mut orig_row_slot: isize = (mock_str_row_orig as *const ()).expose_provenance() as isize;
        SLOT_GET_STR_BY_COL_NAME.store((&raw mut orig_col_slot).cast::<c_void>(), Ordering::Release);
        SLOT_GET_STR_BY_LABEL.store((&raw mut orig_lbl_slot).cast::<c_void>(), Ordering::Release);
        SLOT_GET_STR_BY_ROW_NAME.store((&raw mut orig_row_slot).cast::<c_void>(), Ordering::Release);

        let table = FakeTwoDa::new(
            b"0",
            &[b"LABEL", b"ResRef", b"Desc"],
            &[b"r0", b"r1"],
            &[&[b"A", b"res_a", b"1"], &[b"B", b"res_b", b"2"]],
        );
        let c2da = MockC2da::from_fake(&table);
        let off = MockC2da::offsets();
        let col_str = FakeExoString::from_bytes(b"resref");
        let row_str = FakeExoString::from_bytes(b"R1");
        let mut dummy_out = 0u64;
        let out_ptr = (&raw mut dummy_out).expose_provenance() as isize;

        // 1. Hit with low byte non-zero (0x201 -> 1) resolves col "resref" -> 1.
        let rc1 = unsafe {
            get_str_by_col_name_dispatch(
                c2da.as_isize(),
                0,
                (&raw const col_str).expose_provenance() as isize,
                out_ptr,
                Some(&off),
            )
        };
        assert_eq!(rc1, 1);
        assert_eq!(MOCK_STR_LAST_ROW.load(Ordering::Acquire), 0);
        assert_eq!(MOCK_STR_LAST_COL.load(Ordering::Acquire), 1);

        // 2. Miss where engine `GetCExoStringEntry(int, int, CExoString*)` returns `0x100`
        // (garbage upper byte, low byte == 0): MUST mask to `0`!
        MOCK_STR_BY_IDX_RC.store(0x100, Ordering::Release);
        let rc2 = unsafe {
            get_str_by_label_dispatch(
                c2da.as_isize(),
                (&raw const row_str).expose_provenance() as isize,
                (&raw const col_str).expose_provenance() as isize,
                out_ptr,
                Some(&off),
            )
        };
        assert_eq!(rc2, 0);
        assert_eq!(MOCK_STR_LAST_ROW.load(Ordering::Acquire), 1);
        assert_eq!(MOCK_STR_LAST_COL.load(Ordering::Acquire), 1);

        // 3. Row-name overload forwards resolved row index + caller col.
        MOCK_STR_BY_IDX_RC.store(1, Ordering::Release);
        let rc3 = unsafe {
            get_str_by_row_name_dispatch(
                c2da.as_isize(),
                (&raw const row_str).expose_provenance() as isize,
                2,
                out_ptr,
                Some(&off),
            )
        };
        assert_eq!(rc3, 1);
        assert_eq!(MOCK_STR_LAST_ROW.load(Ordering::Acquire), 1);
        assert_eq!(MOCK_STR_LAST_COL.load(Ordering::Acquire), 2);
        assert_eq!(MOCK_STR_BY_IDX_CALLS.load(Ordering::Relaxed), 3);
        assert_eq!(MOCK_STR_ORIG_CALLS.load(Ordering::Relaxed), 0);

        // 4. Disabling `perf.twoda` falls back cleanly to original slots without invoking by_index.
        assert!(crate::runtime::knobs::set_live(
            slot_k,
            cx_core::framework::knob_store::encode_bool(false)
        ));
        assert_eq!(
            unsafe {
                get_str_by_col_name_dispatch(
                    c2da.as_isize(),
                    0,
                    (&raw const col_str).expose_provenance() as isize,
                    out_ptr,
                    Some(&off),
                )
            },
            7
        );
        assert_eq!(
            unsafe {
                get_str_by_label_dispatch(
                    c2da.as_isize(),
                    (&raw const row_str).expose_provenance() as isize,
                    (&raw const col_str).expose_provenance() as isize,
                    out_ptr,
                    Some(&off),
                )
            },
            8
        );
        assert_eq!(
            unsafe {
                get_str_by_row_name_dispatch(
                    c2da.as_isize(),
                    (&raw const row_str).expose_provenance() as isize,
                    2,
                    out_ptr,
                    Some(&off),
                )
            },
            9
        );
        assert_eq!(MOCK_STR_BY_IDX_CALLS.load(Ordering::Relaxed), 3);
        assert_eq!(MOCK_STR_ORIG_CALLS.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn huge_table_direct_parse_and_try_lock_contention_fallback() {
        let _serial = TEST_SERIAL.lock();
        let _guard = TwoDaTestGuard::new();

        // Under Miri, constructing 4,097 `with_exposed_provenance` labels takes minutes;
        // verify `checked_cell_count` overflow + direct single-cell parsing + `try_lock`
        // contention fallback cleanly under Miri, and full 2049x2048 skeleton build natively.
        #[cfg(miri)]
        {
            assert!(checked_cell_count(2049, 2048).is_none());
            let int_val = b"0x2A\0";
            let float_val = b"3.5\0";
            let mut row = alloc::vec![FakeExoString::from_bytes(&[]); 6];
            row[3] = FakeExoString {
                ptr: int_val.as_ptr().expose_provenance(),
                len: 4,
                cap: 5,
            };
            row[4] = FakeExoString {
                ptr: float_val.as_ptr().expose_provenance(),
                len: 3,
                cap: 4,
            };
            let row_ptrs = alloc::vec![row.as_ptr().expose_provenance(); 6];
            let fp = TwoDaFingerprint {
                array_data: row_ptrs.as_ptr().expose_provenance(),
                row_label: 0,
                col_label: 0,
                num_rows: 6,
                num_cols: 6,
                default_ptr: 0,
                default_len: 0,
            };
            assert_eq!(unsafe { parse_single_int_cell(&fp, 5, 3) }, Some((true, 42)));
            assert_eq!(unsafe { parse_single_float_cell(&fp, 5, 4, false) }, Some((true, 3.5)));

            let key = row_ptrs.as_ptr().expose_provenance();
            let _held = registry_lock().lock();
            assert_eq!(unsafe { query_col_with_fp(key, fp, b"targetcol") }, None);
            assert_eq!(unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(5, 3)) }, None);
            assert_eq!(unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(5, 4)) }, None);
            return;
        }

        // 2049 * 2048 = 4_196_352 > MAX_2DA_CELLS (4_194_304): flat cell arrays are skipped,
        // while O(1) label hash lookups + direct single-cell parsing remain active!
        #[cfg(not(miri))]
        {
        const HUGE_ROWS: usize = 2049;
        const HUGE_COLS: usize = 2048;
        assert!(checked_cell_count(HUGE_ROWS, HUGE_COLS).is_none());

        let col_name = b"TargetCol\0";
        let row_name = b"TargetRow\0";
        let int_val = b"0x2A\0";
        let float_val = b"3.5\0";
        let def_val = b"-77\0";

        let mut col_labels = alloc::vec![FakeExoString::from_bytes(&[]); HUGE_COLS];
        col_labels[3] = FakeExoString {
            ptr: col_name.as_ptr().expose_provenance(),
            len: 9,
            cap: 10,
        };
        let mut row_labels = alloc::vec![FakeExoString::from_bytes(&[]); HUGE_ROWS];
        row_labels[5] = FakeExoString {
            ptr: row_name.as_ptr().expose_provenance(),
            len: 9,
            cap: 10,
        };

        let blank_row = alloc::vec![FakeExoString::from_bytes(&[]); HUGE_COLS];
        let mut target_row = alloc::vec![FakeExoString::from_bytes(&[]); HUGE_COLS];
        target_row[3] = FakeExoString {
            ptr: int_val.as_ptr().expose_provenance(),
            len: 4,
            cap: 5,
        };
        target_row[4] = FakeExoString {
            ptr: float_val.as_ptr().expose_provenance(),
            len: 3,
            cap: 4,
        };
        let mut row_ptrs = alloc::vec![blank_row.as_ptr().expose_provenance(); HUGE_ROWS];
        row_ptrs[5] = target_row.as_ptr().expose_provenance();

        let fp = TwoDaFingerprint {
            array_data: row_ptrs.as_ptr().expose_provenance(),
            row_label: row_labels.as_ptr().expose_provenance(),
            col_label: col_labels.as_ptr().expose_provenance(),
            num_rows: HUGE_ROWS,
            num_cols: HUGE_COLS,
            default_ptr: def_val.as_ptr().expose_provenance(),
            default_len: 3,
        };
        let key = row_ptrs.as_ptr().expose_provenance();

        // First query builds skeleton (no flat cell cache) and parses cell (5, 3) directly.
        assert_eq!(
            unsafe { query_int_with_fp(key, fp, IntQuery::ByLabels(b"targetrow", b"targetcol")) },
            Some((true, 42))
        );
        // Second query hits cached skeleton -> direct single-cell parse path (`direct_coords`).
        assert_eq!(
            unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(5, 3)) },
            Some((true, 42))
        );
        assert_eq!(
            unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(5, 4)) },
            Some((true, 3.5))
        );
        // Out-of-range query returns default value without reading cells.
        assert_eq!(
            unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(99_999, 0)) },
            Some((false, -77))
        );
        // Verify cached entry kept `has_int_cache == false` and `has_float_cache == false`.
        {
            let mut reg = registry_lock().lock();
            let idx = reg.get_touch(key).expect("cached skeleton");
            assert!(!idx.has_int_cache);
            assert!(!idx.has_float_cache);
        }

        // Holding `REGISTRY` lock across query must NOT deadlock — cleanly returns `None` (fallback).
        {
            let _held = registry_lock().lock();
            assert_eq!(
                unsafe { query_col_with_fp(key, fp, b"targetcol") },
                None
            );
            assert_eq!(
                unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(5, 3)) },
                None
            );
            assert_eq!(
                unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(5, 4)) },
                None
            );
        }
        }
    }

    static MOCK_COL_ORIG_CALLS: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" fn mock_col_index_orig(_this: isize, _col_exo: isize) -> i32 {
        MOCK_COL_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        999
    }

    #[test]
    fn live_knob_toggle_on_off_on_passthrough() {
        let _serial = TEST_SERIAL.lock();
        let mut guard = TwoDaTestGuard::new();
        MOCK_COL_ORIG_CALLS.store(0, Ordering::Relaxed);

        let slot_k = crate::runtime::knobs::bind_bool(b"perf.twoda", true, true).expect("bind perf.twoda");
        guard.knob_slot = Some(slot_k);
        K_ENABLED.clear_cache();
        LIVE.store(true, Ordering::Release);

        let mut orig_slot: isize = (mock_col_index_orig as *const ()).expose_provenance() as isize;
        SLOT_GET_COL_INDEX.store((&raw mut orig_slot).cast::<c_void>(), Ordering::Release);

        let table = FakeTwoDa::new(b"0", &[b"ALPHA", b"BETA"], &[b"0"], &[&[b"1", b"2"]]);
        let c2da = MockC2da::from_fake(&table);
        let off = MockC2da::offsets();
        let col_exo = FakeExoString::from_bytes(b"beta");
        let col_ptr = (&raw const col_exo).expose_provenance() as isize;

        // ON: served by cache (index 1), trampoline untouched.
        assert_eq!(
            unsafe { get_column_index_dispatch(c2da.as_isize(), col_ptr, Some(&off)) },
            1
        );
        assert_eq!(MOCK_COL_ORIG_CALLS.load(Ordering::Relaxed), 0);

        // OFF: live toggle passes directly to original trampoline (999).
        assert!(crate::runtime::knobs::set_live(
            slot_k,
            cx_core::framework::knob_store::encode_bool(false)
        ));
        assert!(!is_enabled());
        assert_eq!(
            unsafe { get_column_index_dispatch(c2da.as_isize(), col_ptr, Some(&off)) },
            999
        );
        assert_eq!(MOCK_COL_ORIG_CALLS.load(Ordering::Relaxed), 1);

        // ON again: immediately resumes cache fast path without restarting.
        assert!(crate::runtime::knobs::set_live(
            slot_k,
            cx_core::framework::knob_store::encode_bool(true)
        ));
        assert!(is_enabled());
        assert_eq!(
            unsafe { get_column_index_dispatch(c2da.as_isize(), col_ptr, Some(&off)) },
            1
        );
        assert_eq!(MOCK_COL_ORIG_CALLS.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn int_text_cacheable_only_inside_32_bit_range() {
        // Decimal: stock narrows a 64-bit `strtol` result on Linux, so out-of-range text is deferred.
        for ok in [
            &b"0"[..], b"42", b"-5", b"+7", b"  12abc", b"", b"abc", b"2147483647", b"-2147483648",
            b"0000000000000000000005", b"0x", b"1.5",
        ] {
            assert!(int_text_is_cacheable(ok, true), "{ok:?}");
        }
        for bad in [
            &b"2147483648"[..], b"-2147483649", b"4294967297", b"99999999999999999999999",
            b" \t-99999999999",
        ] {
            assert!(!int_text_is_cacheable(bad, true), "{bad:?}");
        }
        // Hex: at most 8 significant digits, and at least one digit after the prefix.
        for ok in [&b"0x0"[..], b"0X2a", b"0xFFFFFFFF", b"0x00000000000001", b"0x7fffffffZZ"] {
            assert!(int_text_is_cacheable(ok, true), "{ok:?}");
        }
        for bad in [&b"0x100000000"[..], b"0x1FFFFFFFF", b"0xZ", b"0x+1", b"0x\0FF"] {
            assert!(!int_text_is_cacheable(bad, true), "{bad:?}");
        }
        // The default value is always read as decimal.
        assert!(int_text_is_cacheable(b"0x1FFFFFFFF", false));
        assert!(!int_text_is_cacheable(b"99999999999", false));
    }

    #[test]
    fn out_of_range_int_cells_and_defaults_defer_to_engine() {
        let _guard = TEST_SERIAL.lock();
        clear_cache();
        stats_reset();

        // One cell stock would narrow differently: the whole int cache is refused, once.
        let table = FakeTwoDa::new(
            b"-1",
            &[b"A", b"B"],
            &[b"r0", b"r1"],
            &[&[b"1", b"4294967297"], &[b"", b"0xFFFFFFFF"]],
        );
        let fp = table.fingerprint();
        let key = (&raw const table).expose_provenance();
        assert_eq!(unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(0, 0)) }, None);
        assert_eq!(stats_snapshot().misses, 1);
        assert_eq!(unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(0, 1)) }, None);
        assert_eq!(unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(9, 9)) }, None);
        assert_eq!(stats_snapshot().misses, 1);
        assert_eq!(unsafe { parse_single_int_cell(&fp, 0, 1) }, None);
        assert_eq!(unsafe { parse_single_int_cell(&fp, 1, 1) }, Some((true, -1)));
        // Names and floats of the same table are still served.
        assert_eq!(unsafe { query_col_with_fp(key, fp, b"b") }, Some(1));
        assert_eq!(
            unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(0, 0)) },
            Some((true, 1.0))
        );

        // A default outside the 32-bit range defers every int lookup of that table.
        let wide_default = FakeTwoDa::new(b"99999999999", &[b"A"], &[b"r0"], &[&[b"5"]]);
        let fp2 = wide_default.fingerprint();
        let key2 = (&raw const wide_default).expose_provenance();
        let misses_before = stats_snapshot().misses;
        assert_eq!(unsafe { query_int_with_fp(key2, fp2, IntQuery::ByIndices(0, 0)) }, None);
        assert_eq!(unsafe { query_int_with_fp(key2, fp2, IntQuery::ByIndices(7, 0)) }, None);
        assert_eq!(stats_snapshot().misses, misses_before + 1);

        clear_cache();
    }

    #[test]
    fn blank_cells_and_empty_labels_match_stock() {
        let _guard = TEST_SERIAL.lock();
        clear_cache();
        stats_reset();

        let table = FakeTwoDa::new(
            b"-7",
            &[b"A", b"", b"C"],
            &[b"r0", b"", b""],
            &[&[b"1", b"2", b""], &[b"", b"4", b"5"], &[b"6", b"7", b"8"]],
        );
        let fp = table.fingerprint();
        let key = (&raw const table).expose_provenance();

        // Stock writes 0 and returns 0 for a blank in-bounds cell (not the table default).
        assert_eq!(unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(0, 2)) }, Some((false, 0)));
        assert_eq!(
            unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(1, 0)) },
            Some((false, 0.0))
        );
        // `CExoString::CompareNoCase` accepts two empty strings: the first empty label wins.
        assert_eq!(unsafe { query_row_with_fp(key, fp, b"") }, Some(1));
        assert_eq!(unsafe { query_col_with_fp(key, fp, b"") }, Some(1));
        assert_eq!(unsafe { query_int_with_fp(key, fp, IntQuery::ByLabels(b"", b"")) }, Some((true, 4)));

        clear_cache();
    }

    #[test]
    fn failed_name_build_is_recorded_until_invalidated() {
        let _guard = TEST_SERIAL.lock();
        clear_cache();
        stats_reset();

        // An embedded NUL makes the row label unreadable, so no name index can be built.
        let table = FakeTwoDa::new(b"0", &[b"A"], &[b"r0", b"bad\0label"], &[&[b"1"], &[b"2"]]);
        let fp = table.fingerprint();
        let key = (&raw const table).expose_provenance();

        assert_eq!(unsafe { query_col_with_fp(key, fp, b"a") }, None);
        assert_eq!(stats_snapshot().misses, 1);
        {
            let mut reg = registry_lock().lock();
            let idx = reg.get_touch(key).expect("failure recorded");
            assert!(idx.names_failed && idx.int_failed && idx.float_failed);
        }

        // Every kind of lookup now goes to the engine without scanning the table again.
        assert_eq!(unsafe { query_col_with_fp(key, fp, b"a") }, None);
        assert_eq!(unsafe { query_row_with_fp(key, fp, b"r0") }, None);
        assert_eq!(unsafe { query_row_and_col_with_fp(key, fp, b"r0", b"a") }, None);
        assert_eq!(unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(0, 0)) }, None);
        assert_eq!(unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(0, 0)) }, None);
        assert_eq!(stats_snapshot().misses, 1);
        assert_eq!(stats_snapshot().live_tables, 1);

        // The lifecycle hooks invalidate by pointer, which clears the record.
        invalidate_ptr(key);
        assert_eq!(unsafe { query_col_with_fp(key, fp, b"a") }, None);
        assert_eq!(stats_snapshot().misses, 2);

        // A changed fingerprint (the table was reloaded in place) is built afresh.
        let good = FakeTwoDa::new(b"0", &[b"A"], &[b"r0", b"r1"], &[&[b"1"], &[b"2"]]);
        let good_fp = good.fingerprint();
        assert_eq!(unsafe { query_col_with_fp(key, good_fp, b"a") }, Some(0));
        assert_eq!(
            unsafe { query_int_with_fp(key, good_fp, IntQuery::ByIndices(1, 0)) },
            Some((true, 2))
        );

        clear_cache();
    }

    #[test]
    fn failed_cell_build_is_recorded_per_kind() {
        let _guard = TEST_SERIAL.lock();
        clear_cache();
        stats_reset();

        let mut table = FakeTwoDa::new(b"0", &[b"A", b"B"], &[b"r0"], &[&[b"3", b"4"]]);
        // Cell (0, 1) claims more bytes than `MAX_CELL_STR_BYTES`, which no cell cache accepts.
        table.rows_storage[0][1].len = (MAX_CELL_STR_BYTES + 1) as u32;
        let fp = table.fingerprint();
        let key = (&raw const table).expose_provenance();

        // First lookup builds names and tries the int cells once.
        assert_eq!(unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(0, 0)) }, None);
        assert_eq!(stats_snapshot().misses, 1);
        for _ in 0..3 {
            assert_eq!(unsafe { query_int_with_fp(key, fp, IntQuery::ByIndices(0, 0)) }, None);
        }
        assert_eq!(stats_snapshot().misses, 1);

        // Names are still served; the float cells fail once on the cached skeleton, then stick.
        assert_eq!(unsafe { query_col_with_fp(key, fp, b"b") }, Some(1));
        assert_eq!(unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(0, 0)) }, None);
        assert_eq!(stats_snapshot().misses, 2);
        for _ in 0..3 {
            assert_eq!(unsafe { query_float_with_fp(key, fp, FloatQuery::ByIndices(0, 0)) }, None);
        }
        assert_eq!(stats_snapshot().misses, 2);
        {
            let mut reg = registry_lock().lock();
            let idx = reg.get_touch(key).expect("skeleton cached");
            assert!(!idx.names_failed && idx.int_failed && idx.float_failed);
            assert!(!idx.has_int_cache && !idx.has_float_cache);
        }

        clear_cache();
    }

    #[test]
    fn flooded_row_labels_abandon_the_name_index() {
        let _guard = TEST_SERIAL.lock();
        clear_cache();
        stats_reset();

        // Enough rows that sharing one bucket costs more probes than the budget allows.
        const ROWS: usize = 80;
        let seed = name_seed();
        assert_eq!(seed, name_seed());
        let mask = (NameHashTable::with_expected(ROWS).unwrap().buckets.len() - 1) as u32;

        // Row labels picked, with the process seed in hand, to home in four buckets side by side: one chain of probes, as
        // from a single bucket, for a quarter of the search.
        let mut labels: Vec<Vec<u8>> = Vec::new();
        let mut nonce: u32 = 0;
        while labels.len() < ROWS {
            let cand = [
                b'a' + (nonce % 26) as u8,
                b'a' + (nonce / 26 % 26) as u8,
                b'a' + (nonce / 676 % 26) as u8,
                b'a' + (nonce / 17_576 % 26) as u8,
            ];
            let h = cx_core::perf::twoda_cache::fnv1a_lower_64_seeded(seed, &cand);
            if (3..7).contains(&((h as u32) & mask)) {
                labels.push(cand.to_vec());
            }
            nonce += 1;
        }
        let row_refs: Vec<&[u8]> = labels.iter().map(Vec::as_slice).collect();
        let cell: &[u8] = b"1";
        let row_cells: &[&[u8]] = &[cell];
        let grid: Vec<&[&[u8]]> = alloc::vec![row_cells; ROWS];

        let table = FakeTwoDa::new(b"0", &[b"A"], &row_refs, &grid);
        let fp = table.fingerprint();
        let key = (&raw const table).expose_provenance();
        assert!(unsafe { build_name_tables(&fp) }.is_none());

        assert_eq!(unsafe { query_row_with_fp(key, fp, &labels[0]) }, None);
        assert_eq!(unsafe { query_row_with_fp(key, fp, &labels[1]) }, None);
        assert_eq!(stats_snapshot().misses, 1);
        assert!(registry_lock().lock().get_touch(key).is_some_and(|idx| idx.names_failed));

        // The same number of ordinary labels builds normally.
        let plain: Vec<Vec<u8>> = (0..ROWS).map(|i| alloc::format!("{i}").into_bytes()).collect();
        let plain_refs: Vec<&[u8]> = plain.iter().map(Vec::as_slice).collect();
        let plain_table = FakeTwoDa::new(b"0", &[b"A"], &plain_refs, &grid);
        let plain_fp = plain_table.fingerprint();
        let plain_key = (&raw const plain_table).expose_provenance();
        assert_eq!(unsafe { query_row_with_fp(plain_key, plain_fp, b"79") }, Some(79));

        clear_cache();
    }
}
