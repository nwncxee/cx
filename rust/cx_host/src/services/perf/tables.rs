//! Pure-Rust hot-table accelerators for three core NWN:EE lookup paths:
//! 1. `CTlkTable::FetchInternal` -- in-memory `.tlk` image cache + `<Token>` skip path.
//! 2. `CGameObjectArray::GetGameObject` -- 2-level paged flat mirror synced across all mutators.
//! 3. `CResGFF::GetFieldByLabel` -- inline 2x`u64` scan for small structs + lazy open-addressed
//!    label index cache for larger read-only structs.
//!
//! Each subsystem has independent enable flags, independent stand-down logic, and strict
//! lock-free trampoline dispatch (no `SpinMutex` is ever held across an engine call).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use cx_core::perf::gff_index::{
    GFF_CACHE_MAX_ENTRIES, GFF_INDEX_THRESHOLD, GFF_LABEL_BYTES, GFF_MAX_INDEX_FIELDS,
    GFF_NOT_FOUND, GffCacheProbe, GffIndexCache, GffLabelIndex, GffStructKey,
    gff_field_byte_offset, gff_field_index_byte_offset, gff_field_indices_span_valid,
    gff_label_byte_offset, gff_label_hash_slot, gff_struct_byte_offset, pack_gff_label,
};
use cx_core::perf::obj_table::{
    CLIENT_BIT, OBJ_ARRAY_BAD_ID, OBJ_ARRAY_SUCCESS, ObjPageTable, ObjTableRegistry, STRIPPED_MASK,
};
use cx_core::perf::tlk_fast::{
    GENDER_MALE, MAX_TLK_FILE_BYTES, TLK_HEADER_BYTES, TLK_SOUND_RESREF_BYTES, TlkImage,
    TlkPairLookup, resolve_tlk_pair, split_strref,
};

use crate::engine::builds;
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_slot, read_trampoline, require_classes, require_syms, store_trampoline};
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// Chain priority for `perf_tables` hooks (higher than `nameplate::BandWords` priority 50).
pub const PERF_TABLES_PRIORITY: i32 = 100;

/// Maximum nodes walked while lazily seeding a pre-existing `CGameObjectArray`.
const MAX_SEED_NODES: usize = 1_000_000;

/// Maximum buckets scanned while lazily seeding a pre-existing `CGameObjectArray`.
const MAX_SEED_BUCKETS: usize = 4_194_304;

/// Leaf pages one `CGameObjectArray` mirror may hold (32 KiB each, 64 MiB in total). A leaf page
/// lives only while it holds a live object, but a server picks the IDs and can put every live
/// object on its own page; past this cap the mirror is dropped and the array stays on stock.
const OBJ_MIRROR_MAX_PAGES: usize = 2048;

/// Largest `.tlk` image buffered for the fast path; a bigger file stays on stock. The stock
/// `dialog.tlk` files are 12.2 to 13.6 MiB, so this leaves room for a custom TLK several
/// times that size while a hostile one cannot pin `MAX_TLK_FILE_BYTES` per `CTlkFile`.
const TLK_BUFFER_MAX_BYTES: usize = 64 * 1024 * 1024;
const _: () = assert!(TLK_BUFFER_MAX_BYTES <= MAX_TLK_FILE_BYTES);

/// Hash slots one `GffLabelIndex` build may visit per field of the struct. Labels are the
/// server's to choose, so a build past the budget is abandoned and the struct stays on the
/// inline scan. A table at most half full averages under 3 slots per insert.
const GFF_BUILD_PROBES_PER_FIELD: usize = 8;

/// Size in bytes of `CResRef` inside `STR_RES` (16 chars + NUL terminator).
const STR_RES_RESREF_BYTES: usize = 17;

/// Empty NUL-terminated byte literal passed to `CExoString::InitFromCharArray` for 0-length clears.
static EMPTY_CSTR: [u8; 1] = [0];

// ---- Knobs & independent per-subsystem arm/enable gates -----------------------------------

static K_TLK_ENABLED: KnobRef = KnobRef::new(b"perf.tlk");
static K_OBJ_ENABLED: KnobRef = KnobRef::new(b"perf.obj_table");
static K_GFF_ENABLED: KnobRef = KnobRef::new(b"perf.gff_index");

static TLK_HAS_KNOB: AtomicBool = AtomicBool::new(false);
static OBJ_HAS_KNOB: AtomicBool = AtomicBool::new(false);
static GFF_HAS_KNOB: AtomicBool = AtomicBool::new(false);

static TLK_ARMED: AtomicBool = AtomicBool::new(false);
static OBJ_ARMED: AtomicBool = AtomicBool::new(false);
static GFF_ARMED: AtomicBool = AtomicBool::new(false);

/// Monotonic generation bumped on every TLK open/close/reload/destroy to prevent TOCTOU
/// caching of stale `.tlk` images read outside `TLK_STATE`.
static TLK_RELOAD_GEN: AtomicU64 = AtomicU64::new(1);

/// Whether at least one `PerfTables` subsystem (TLK, ObjTable, or GFF) is currently armed.
#[inline]
pub fn is_armed() -> bool {
    TLK_ARMED.load(Ordering::Acquire)
        || OBJ_ARMED.load(Ordering::Acquire)
        || GFF_ARMED.load(Ordering::Acquire)
}

static TLK_ENABLED: AtomicBool = AtomicBool::new(true);
static OBJ_ENABLED: AtomicBool = AtomicBool::new(true);
static GFF_ENABLED: AtomicBool = AtomicBool::new(true);

// ---- Diagnostics counters -----------------------------------------------------------------

static TLK_HITS: AtomicU64 = AtomicU64::new(0);
static TLK_PARSE_SKIPS: AtomicU64 = AtomicU64::new(0);
static TLK_FALLBACKS: AtomicU64 = AtomicU64::new(0);

static OBJ_HITS: AtomicU64 = AtomicU64::new(0);
static OBJ_MISSES: AtomicU64 = AtomicU64::new(0);
static OBJ_SEEDS: AtomicU64 = AtomicU64::new(0);

static GFF_INDEX_HITS: AtomicU64 = AtomicU64::new(0);
static GFF_INDEX_BUILDS: AtomicU64 = AtomicU64::new(0);
static GFF_INLINE_SCANS: AtomicU64 = AtomicU64::new(0);
static GFF_FALLBACKS: AtomicU64 = AtomicU64::new(0);

// ---- TLK hook chain slots & direct helper fn pointers -------------------------------------

static TLK_FETCH_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TLK_OPEN_FILE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TLK_OPEN_FILE_INT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TLK_OPEN_ALT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TLK_CLOSE_FILE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TLK_CLOSE_ALT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TLK_RELOAD_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TLK_SET_OVERRIDE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TLK_CLEAR_OVERRIDES_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TLK_DTOR_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static FN_EXO_STRING_INIT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static FN_TLK_PARSE_STR: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static FN_EXO_FILE_GET_SIZE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static FN_EXO_FILE_SEEK_BEG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static FN_EXO_FILE_READ: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// ---- CGameObjectArray hook chain slots ----------------------------------------------------

static OBJ_GET_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OBJ_ADD_INT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OBJ_ADD_EXT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OBJ_ADD_POS_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OBJ_ADD_CHAR_POS_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OBJ_DEL_OUT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OBJ_DEL_ID_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OBJ_CLEAN_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OBJ_CTOR_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OBJ_DTOR_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// ---- CResGFF hook chain slots -------------------------------------------------------------

static GFF_GET_FIELD_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GFF_RELEASE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GFF_FREED_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GFF_SERVICED_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GFF_FROM_FILE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GFF_FROM_PTR_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GFF_INIT_WRITE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GFF_DTOR_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// ---- Synchronized service state -----------------------------------------------------------

enum CachedTlkFile {
    Loaded(Arc<TlkImage>),
    Unusable,
}

struct TlkCacheState {
    /// Cached `.tlk` images keyed by live `CTlkFile*` address.
    files: BTreeMap<usize, CachedTlkFile>,
    /// Active StrRef overrides keyed by `CTlkTable*` address.
    overrides: BTreeMap<usize, BTreeSet<u32>>,
}

impl TlkCacheState {
    const fn new() -> Self {
        Self {
            files: BTreeMap::new(),
            overrides: BTreeMap::new(),
        }
    }

    fn evict_file(&mut self, file_ptr: usize) {
        if file_ptr != 0 {
            self.files.remove(&file_ptr);
        }
    }

    fn evict_table_overrides(&mut self, table_ptr: usize) {
        self.overrides.remove(&table_ptr);
    }

    fn has_override(&self, table_ptr: usize, strref: u32) -> bool {
        self.overrides
            .get(&table_ptr)
            .is_some_and(|set| set.contains(&strref))
    }
}

struct ObjCacheState {
    reg: ObjTableRegistry,
    /// Ref-counted set of `CGameObjectArray*` instances currently executing `~CGameObjectArray`.
    destroying: BTreeMap<usize, u32>,
    /// Arrays whose mirror outgrew [`OBJ_MIRROR_MAX_PAGES`] (or could not be seeded within the
    /// seed limits): lookups go to stock until the array is constructed, cleaned or destroyed.
    stood_down: BTreeSet<usize>,
}

impl ObjCacheState {
    const fn new() -> Self {
        Self {
            reg: ObjTableRegistry::new(),
            destroying: BTreeMap::new(),
            stood_down: BTreeSet::new(),
        }
    }

    #[inline]
    fn is_stood_down(&self, array_ptr: usize) -> bool {
        self.stood_down.contains(&array_ptr)
    }

    /// Drop `array_ptr`'s mirror and keep it on stock lookups for the rest of its life.
    fn stand_down(&mut self, array_ptr: usize) {
        self.reg.remove(array_ptr);
        self.stood_down.insert(array_ptr);
    }

    /// Forget `array_ptr`'s mirror and stand-down mark after `CGameObjectArray::Clean`.
    fn on_clean(&mut self, array_ptr: usize) {
        self.reg.remove(array_ptr);
        self.stood_down.remove(&array_ptr);
    }

    /// Mirror a successful engine add. `keep_existing` leaves an already mirrored ID untouched.
    /// Server-chosen IDs can spread few objects over many leaf pages, so a mirror past the
    /// page cap stands down.
    fn mirror_add(&mut self, array_ptr: usize, id: u32, obj_ptr: usize, keep_existing: bool) {
        if self.is_destroying(array_ptr) {
            return;
        }
        let Some(tbl) = self.reg.get_mut(array_ptr) else {
            return;
        };
        if keep_existing && tbl.get(id).is_some() {
            return;
        }
        tbl.insert(id, obj_ptr);
        if tbl.alloc_pages() > OBJ_MIRROR_MAX_PAGES {
            self.stand_down(array_ptr);
        }
    }

    #[inline]
    fn is_destroying(&self, array_ptr: usize) -> bool {
        self.destroying.contains_key(&array_ptr)
    }

    fn begin_destroy(&mut self, array_ptr: usize) {
        self.reg.remove(array_ptr);
        self.stood_down.remove(&array_ptr);
        let count = self.destroying.entry(array_ptr).or_insert(0);
        *count = count.saturating_add(1);
    }

    fn end_destroy(&mut self, array_ptr: usize) {
        self.reg.remove(array_ptr);
        self.stood_down.remove(&array_ptr);
        if let Some(count) = self.destroying.get_mut(&array_ptr) {
            if *count <= 1 {
                self.destroying.remove(&array_ptr);
            } else {
                *count -= 1;
            }
        }
    }

    fn on_construct(&mut self, array_ptr: usize) {
        self.destroying.remove(&array_ptr);
        self.stood_down.remove(&array_ptr);
        self.reg.get_or_create(array_ptr).clear();
    }
}

struct ObjDestroyGuard(usize);

impl Drop for ObjDestroyGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            obj_state().lock().end_destroy(self.0);
        }
    }
}

static TLK_STATE: LazyGlobal<SpinMutex<TlkCacheState>> = LazyGlobal::new();
static OBJ_STATE: LazyGlobal<SpinMutex<ObjCacheState>> = LazyGlobal::new();
static GFF_STATE: LazyGlobal<SpinMutex<GffIndexCache>> = LazyGlobal::new();

#[inline]
fn tlk_state() -> &'static SpinMutex<TlkCacheState> {
    TLK_STATE.get_or_init(|| SpinMutex::new(TlkCacheState::new()))
}

#[inline]
fn obj_state() -> &'static SpinMutex<ObjCacheState> {
    OBJ_STATE.get_or_init(|| SpinMutex::new(ObjCacheState::new()))
}

#[inline]
fn gff_state() -> &'static SpinMutex<GffIndexCache> {
    GFF_STATE.get_or_init(|| SpinMutex::new(GffIndexCache::new(GFF_CACHE_MAX_ENTRIES)))
}

// ---- Public control & diagnostic types ----------------------------------------------------

/// Per-subsystem installation outcome returned by [`init`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PerfTablesInitReport {
    pub tlk_armed: u8,
    pub obj_armed: u8,
    pub gff_armed: u8,
    pub _pad: u8,
}

/// Snapshot of runtime hit/miss/fallback counters across all three accelerators.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PerfTablesStats {
    pub tlk_hits: u64,
    pub tlk_parse_skips: u64,
    pub tlk_fallbacks: u64,
    pub obj_hits: u64,
    pub obj_misses: u64,
    pub obj_seeds: u64,
    pub gff_index_hits: u64,
    pub gff_index_builds: u64,
    pub gff_inline_scans: u64,
    pub gff_fallbacks: u64,
}

/// Refresh cached `KnobRef` bindings after C# registers `perf.*` knobs.
pub fn refresh_knob_bindings() {
    K_TLK_ENABLED.clear_cache();
    K_OBJ_ENABLED.clear_cache();
    K_GFF_ENABLED.clear_cache();
    TLK_HAS_KNOB.store(K_TLK_ENABLED.slot().is_some(), Ordering::Release);
    OBJ_HAS_KNOB.store(K_OBJ_ENABLED.slot().is_some(), Ordering::Release);
    GFF_HAS_KNOB.store(K_GFF_ENABLED.slot().is_some(), Ordering::Release);
}

#[inline]
pub fn set_tlk_enabled(enabled: bool) {
    TLK_ENABLED.store(enabled, Ordering::Release);
}

#[inline]
pub fn set_obj_table_enabled(enabled: bool) {
    OBJ_ENABLED.store(enabled, Ordering::Release);
}

#[inline]
pub fn set_gff_index_enabled(enabled: bool) {
    GFF_ENABLED.store(enabled, Ordering::Release);
}

#[inline]
fn tlk_active() -> bool {
    if !TLK_ARMED.load(Ordering::Acquire) || !TLK_ENABLED.load(Ordering::Acquire) {
        return false;
    }
    if TLK_HAS_KNOB.load(Ordering::Acquire) {
        K_TLK_ENABLED.bool_or(true)
    } else {
        true
    }
}

#[inline]
fn obj_active() -> bool {
    if !OBJ_ARMED.load(Ordering::Acquire) || !OBJ_ENABLED.load(Ordering::Acquire) {
        return false;
    }
    if OBJ_HAS_KNOB.load(Ordering::Acquire) {
        K_OBJ_ENABLED.bool_or(true)
    } else {
        true
    }
}

#[inline]
fn gff_active() -> bool {
    if !GFF_ARMED.load(Ordering::Acquire) || !GFF_ENABLED.load(Ordering::Acquire) {
        return false;
    }
    if GFF_HAS_KNOB.load(Ordering::Acquire) {
        K_GFF_ENABLED.bool_or(true)
    } else {
        true
    }
}

/// Return a snapshot of all accelerator counters.
pub fn stats_snapshot() -> PerfTablesStats {
    PerfTablesStats {
        tlk_hits: TLK_HITS.load(Ordering::Acquire),
        tlk_parse_skips: TLK_PARSE_SKIPS.load(Ordering::Acquire),
        tlk_fallbacks: TLK_FALLBACKS.load(Ordering::Acquire),
        obj_hits: OBJ_HITS.load(Ordering::Acquire),
        obj_misses: OBJ_MISSES.load(Ordering::Acquire),
        obj_seeds: OBJ_SEEDS.load(Ordering::Acquire),
        gff_index_hits: GFF_INDEX_HITS.load(Ordering::Acquire),
        gff_index_builds: GFF_INDEX_BUILDS.load(Ordering::Acquire),
        gff_inline_scans: GFF_INLINE_SCANS.load(Ordering::Acquire),
        gff_fallbacks: GFF_FALLBACKS.load(Ordering::Acquire),
    }
}

/// Reset all diagnostic counters to zero.
pub fn stats_reset() {
    TLK_HITS.store(0, Ordering::Release);
    TLK_PARSE_SKIPS.store(0, Ordering::Release);
    TLK_FALLBACKS.store(0, Ordering::Release);
    OBJ_HITS.store(0, Ordering::Release);
    OBJ_MISSES.store(0, Ordering::Release);
    OBJ_SEEDS.store(0, Ordering::Release);
    GFF_INDEX_HITS.store(0, Ordering::Release);
    GFF_INDEX_BUILDS.store(0, Ordering::Release);
    GFF_INLINE_SCANS.store(0, Ordering::Release);
    GFF_FALLBACKS.store(0, Ordering::Release);
}

/// Install all three table accelerators independently; any subsystem whose symbols or layout
/// rows fail to resolve stands down cleanly without affecting the other two.
pub fn init(ctx: &mut HostContext<'_>) -> PerfTablesInitReport {
    let _ = tlk_state();
    let _ = obj_state();
    let _ = gff_state();
    refresh_knob_bindings();

    let tlk = init_tlk(ctx);
    let obj = init_obj_table(ctx);
    let gff = init_gff_index(ctx);

    PerfTablesInitReport {
        tlk_armed: u8::from(tlk),
        obj_armed: u8::from(obj),
        gff_armed: u8::from(gff),
        _pad: 0,
    }
}

// ===========================================================================================
// 1. CTlkTable Fast Path
// ===========================================================================================

const TLK_REQUIRED_SYMS: &[SymId] = &[
    SymId::TlkFetchInternal,
    SymId::TlkParseStr,
    SymId::TlkOpenFile,
    SymId::TlkOpenFileInternal,
    SymId::TlkOpenFileAlternate,
    SymId::TlkCloseFile,
    SymId::TlkCloseFileAlternate,
    SymId::TlkReload,
    SymId::TlkSetOverride,
    SymId::TlkClearOverrides,
    SymId::TlkDtor,
    SymId::ExoStringInit,
    SymId::ExoFileGetSize,
    SymId::ExoFileSeekBeginning,
    SymId::ExoFileRead,
];

const TLK_REQUIRED_CLASSES: &[&str] = &["CTlkTable", "STR_RES"];

fn chain_into(
    ctx: &mut HostContext<'_>,
    slot_cell: &AtomicPtr<c_void>,
    sym: SymId,
    handler: isize,
) -> bool {
    let slot = ctx.hooks.chain_sym(sym, handler, PERF_TABLES_PRIORITY);
    if slot.is_null() {
        slot_cell.store(core::ptr::null_mut(), Ordering::Release);
        false
    } else {
        slot_cell.store(slot.cast(), Ordering::Release);
        true
    }
}

fn init_tlk(ctx: &mut HostContext<'_>) -> bool {
    TLK_ARMED.store(false, Ordering::Release);

    if !require_syms(ctx, TLK_REQUIRED_SYMS, "PerfTables.Tlk")
        || !require_classes(ctx, TLK_REQUIRED_CLASSES, "PerfTables.Tlk")
    {
        return false;
    }

    let ok_helpers = store_trampoline(
        &FN_EXO_STRING_INIT,
        ctx.symbols.resolve(ctx.builds, SymId::ExoStringInit),
    ) && store_trampoline(
        &FN_TLK_PARSE_STR,
        ctx.symbols.resolve(ctx.builds, SymId::TlkParseStr),
    ) && store_trampoline(
        &FN_EXO_FILE_GET_SIZE,
        ctx.symbols.resolve(ctx.builds, SymId::ExoFileGetSize),
    ) && store_trampoline(
        &FN_EXO_FILE_SEEK_BEG,
        ctx.symbols.resolve(ctx.builds, SymId::ExoFileSeekBeginning),
    ) && store_trampoline(
        &FN_EXO_FILE_READ,
        ctx.symbols.resolve(ctx.builds, SymId::ExoFileRead),
    );
    if !ok_helpers {
        ctx.log
            .always("PerfTables.Tlk: helper symbol resolution failed -- standing down");
        return false;
    }

    let ok_hooks = chain_into(
        ctx,
        &TLK_FETCH_SLOT,
        SymId::TlkFetchInternal,
        on_tlk_fetch_internal as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &TLK_OPEN_FILE_SLOT,
        SymId::TlkOpenFile,
        on_tlk_open_file as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &TLK_OPEN_FILE_INT_SLOT,
        SymId::TlkOpenFileInternal,
        on_tlk_open_file_internal as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &TLK_OPEN_ALT_SLOT,
        SymId::TlkOpenFileAlternate,
        on_tlk_open_alt as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &TLK_CLOSE_FILE_SLOT,
        SymId::TlkCloseFile,
        on_tlk_close_file as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &TLK_CLOSE_ALT_SLOT,
        SymId::TlkCloseFileAlternate,
        on_tlk_close_alt as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &TLK_RELOAD_SLOT,
        SymId::TlkReload,
        on_tlk_reload as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &TLK_SET_OVERRIDE_SLOT,
        SymId::TlkSetOverride,
        on_tlk_set_override as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &TLK_CLEAR_OVERRIDES_SLOT,
        SymId::TlkClearOverrides,
        on_tlk_clear_overrides as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &TLK_DTOR_SLOT,
        SymId::TlkDtor,
        on_tlk_dtor as *const () as usize as isize,
    );

    if !ok_hooks {
        ctx.log
            .always("PerfTables.Tlk: one or more TLK hook chains refused -- standing down");
        return false;
    }

    TLK_ARMED.store(true, Ordering::Release);
    ctx.log.info("PerfTables.Tlk: active");
    true
}

#[inline]
unsafe fn read_at<T: Copy>(base: usize, off: usize) -> Option<T> {
    if base == 0 {
        return None;
    }
    let addr = base.checked_add(off)?;
    Some(unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<T>(addr)) })
}

#[inline]
unsafe fn write_at<T: Copy>(base: usize, off: usize, val: T) {
    if base == 0 {
        return;
    }
    if let Some(addr) = base.checked_add(off) {
        unsafe { core::ptr::write_unaligned(core::ptr::with_exposed_provenance_mut::<T>(addr), val) };
    }
}

#[derive(Copy, Clone, Debug)]
struct TlkOffsets {
    file_male: usize,
    file_female: usize,
    file_alt_male: usize,
    file_alt_female: usize,
    current_gender: usize,
    str_res_text: usize,
    str_res_sound_resref: usize,
    str_res_sound_length: usize,
}

impl TlkOffsets {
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
        Some(Self {
            file_male: get(LayoutId::TlkFileMale)?,
            file_female: get(LayoutId::TlkFileFemale)?,
            file_alt_male: get(LayoutId::TlkFileAltMale)?,
            file_alt_female: get(LayoutId::TlkFileAltFemale)?,
            current_gender: get(LayoutId::TlkCurrentGender)?,
            str_res_text: get(LayoutId::StrResText)?,
            str_res_sound_resref: get(LayoutId::StrResSoundResRef)?,
            str_res_sound_length: get(LayoutId::StrResSoundLength)?,
        })
    }
}

/// Evict every `CTlkFile*` currently held by `table_ptr` (male/female base + alternate)
/// and advance `TLK_RELOAD_GEN` under `TLK_STATE`.
unsafe fn evict_table_files(table_ptr: isize) {
    let mut st = tlk_state().lock();
    TLK_RELOAD_GEN.fetch_add(1, Ordering::AcqRel);
    if table_ptr == 0 {
        return;
    }
    if let Some(off) = TlkOffsets::from_builds() {
        let base = table_ptr as usize;
        if let Some(f0) = unsafe { read_at::<isize>(base, off.file_male) } {
            st.evict_file(f0 as usize);
        }
        if let Some(f1) = unsafe { read_at::<isize>(base, off.file_female) } {
            st.evict_file(f1 as usize);
        }
        if let Some(a0) = unsafe { read_at::<isize>(base, off.file_alt_male) } {
            st.evict_file(a0 as usize);
        }
        if let Some(a1) = unsafe { read_at::<isize>(base, off.file_alt_female) } {
            st.evict_file(a1 as usize);
        }
    }
}

/// Evict the two `CTlkFile*` pointers stored in a `CTlkFile**` gender pair `[male, female]`
/// and advance `TLK_RELOAD_GEN` under `TLK_STATE`.
unsafe fn evict_file_pair(pair_ptr: *mut isize) {
    let mut st = tlk_state().lock();
    TLK_RELOAD_GEN.fetch_add(1, Ordering::AcqRel);
    if pair_ptr.is_null() {
        return;
    }
    let f0 = unsafe { core::ptr::read_unaligned(pair_ptr) } as usize;
    let f1 = unsafe { core::ptr::read_unaligned(pair_ptr.add(1)) } as usize;
    st.evict_file(f0);
    st.evict_file(f1);
}

/// `len` zero bytes, or `None` when the allocator cannot supply them.
fn try_zeroed_bytes(len: usize) -> Option<Vec<u8>> {
    let mut buf: Vec<u8> = Vec::new();
    buf.try_reserve_exact(len).ok()?;
    buf.resize(len, 0);
    Some(buf)
}

/// Load a `CTlkFile*` (disk or memory-backed `CTlkResFile`) once into an owned [`TlkImage`].
/// Must be called WITHOUT holding `TLK_STATE`.
unsafe fn load_tlk_file_image(file_ptr: usize) -> Option<Arc<TlkImage>> {
    if file_ptr == 0 {
        return None;
    }
    let get_size = unsafe { read_trampoline::<fns::ExoFileGetSizeFn>(&FN_EXO_FILE_GET_SIZE) }?;
    let seek_beg =
        unsafe { read_trampoline::<fns::ExoFileSeekBeginningFn>(&FN_EXO_FILE_SEEK_BEG) }?;
    let read_fn = unsafe { read_trampoline::<fns::ExoFileReadFn>(&FN_EXO_FILE_READ) }?;

    let raw_size = unsafe { get_size(file_ptr as isize) };
    if raw_size < TLK_HEADER_BYTES as i32 {
        return None;
    }
    let size = raw_size as usize;
    if size > TLK_BUFFER_MAX_BYTES {
        return None;
    }

    if unsafe { seek_beg(file_ptr as isize) } == 0 {
        return None;
    }

    // Out of memory leaves the file on stock (the caller caches it as unusable).
    let mut buf = try_zeroed_bytes(size)?;
    let got = unsafe { read_fn(file_ptr as isize, buf.as_mut_ptr().cast(), 1, size as u32) };
    if (got as usize) != size {
        return None;
    }

    TlkImage::from_bytes(buf).map(Arc::new)
}

/// Fetch a cached `Arc<TlkImage>` for `file_ptr`, loading outside the lock on a cold miss.
/// Snapshots `TLK_RELOAD_GEN` before releasing `TLK_STATE` so a concurrent reload/close/dtor
/// can never cause a stale disk image to be inserted into the cache.
unsafe fn get_or_load_tlk_image(file_ptr: usize) -> Option<Arc<TlkImage>> {
    if file_ptr == 0 {
        return None;
    }
    let reload_gen = {
        let st = tlk_state().lock();
        if let Some(entry) = st.files.get(&file_ptr) {
            return match entry {
                CachedTlkFile::Loaded(img) => Some(Arc::clone(img)),
                CachedTlkFile::Unusable => None,
            };
        }
        TLK_RELOAD_GEN.load(Ordering::Acquire)
    };

    // Load outside the SpinMutex so CExoFile I/O never runs under a spinlock.
    let loaded = unsafe { load_tlk_file_image(file_ptr) };
    if TLK_RELOAD_GEN.load(Ordering::Acquire) != reload_gen {
        return None;
    }
    let mut st = tlk_state().lock();
    if TLK_RELOAD_GEN.load(Ordering::Acquire) != reload_gen {
        return None;
    }
    match &loaded {
        Some(img) => {
            st.files
                .insert(file_ptr, CachedTlkFile::Loaded(Arc::clone(img)));
        }
        None => {
            st.files.insert(file_ptr, CachedTlkFile::Unusable);
        }
    }
    loaded
}

/// Zero the 17-byte `CResRef` at `dst` and copy up to 16 sound-resref bytes up to the first NUL.
#[inline]
unsafe fn write_sound_resref(dst: *mut u8, src: &[u8]) {
    if dst.is_null() {
        return;
    }
    unsafe { core::ptr::write_bytes(dst, 0, STR_RES_RESREF_BYTES) };
    let limit = src.len().min(TLK_SOUND_RESREF_BYTES);
    let mut n = 0usize;
    while n < limit && src[n] != 0 {
        n += 1;
    }
    if n > 0 {
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, n) };
    }
}

unsafe fn tlk_fetch_internal_dispatch(
    self_ptr: isize,
    strref: u32,
    out_ptr: isize,
    b_parse: i32,
    off: Option<&TlkOffsets>,
) -> i32 {
    let fallback = || -> i32 {
        TLK_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        if let Some(next) = unsafe { read_slot::<fns::TlkFetchInternalFn>(&TLK_FETCH_SLOT) } {
            unsafe { next(self_ptr, strref, out_ptr, b_parse) }
        } else {
            0
        }
    };

    if !tlk_active() || self_ptr == 0 || out_ptr == 0 {
        return fallback();
    }
    let Some(o) = off else {
        return fallback();
    };

    let Some(exo_init) =
        (unsafe { read_trampoline::<fns::ExoStringInitFn>(&FN_EXO_STRING_INIT) })
    else {
        return fallback();
    };

    let out_base = out_ptr as usize;
    let Some(text_exo_addr) = out_base.checked_add(o.str_res_text) else {
        return fallback();
    };
    let Some(sound_resref_addr) = out_base.checked_add(o.str_res_sound_resref) else {
        return fallback();
    };
    if out_base.checked_add(o.str_res_sound_length).is_none() {
        return fallback();
    }
    let text_exo_ptr = text_exo_addr as isize;
    let sound_resref_ptr = core::ptr::with_exposed_provenance_mut::<u8>(sound_resref_addr);

    let split = split_strref(strref);

    // Fast path for STRREF_INVALID (0xFFFFFFFF): empty text + zeroed sound resref & length, return 1.
    if split.invalid != 0 {
        unsafe {
            exo_init(text_exo_ptr, EMPTY_CSTR.as_ptr().cast_mut(), 0);
            write_sound_resref(sound_resref_ptr, &[]);
            write_at::<f32>(out_base, o.str_res_sound_length, 0.0);
        }
        TLK_HITS.fetch_add(1, Ordering::Relaxed);
        TLK_PARSE_SKIPS.fetch_add(1, Ordering::Relaxed);
        return 1;
    }

    // Any active StrRef override falls through to the engine's override map.
    let overridden = {
        let st = tlk_state().lock();
        st.has_override(self_ptr as usize, strref)
    };
    if overridden {
        return fallback();
    }

    let tbl_base = self_ptr as usize;
    let Some(gender) = (unsafe { read_at::<u8>(tbl_base, o.current_gender) }) else {
        return fallback();
    };
    let (male_ptr, female_ptr) = if split.is_custom != 0 {
        let m = unsafe { read_at::<isize>(tbl_base, o.file_alt_male) }.unwrap_or(0) as usize;
        let f = unsafe { read_at::<isize>(tbl_base, o.file_alt_female) }.unwrap_or(0) as usize;
        // Let vanilla emit its BadStrRef(%d) string when the selected alternate table is closed.
        let active_alt = if gender == 1 { f } else { m };
        if active_alt == 0 {
            return fallback();
        }
        (m, f)
    } else {
        (
            unsafe { read_at::<isize>(tbl_base, o.file_male) }.unwrap_or(0) as usize,
            unsafe { read_at::<isize>(tbl_base, o.file_female) }.unwrap_or(0) as usize,
        )
    };

    // Load only the needed TLK image(s) outside the lock.
    let male_img = if male_ptr != 0 {
        unsafe { get_or_load_tlk_image(male_ptr) }
    } else {
        None
    };
    let female_img = if gender == 1 && female_ptr != 0 {
        if female_ptr == male_ptr {
            male_img.as_ref().map(Arc::clone)
        } else {
            unsafe { get_or_load_tlk_image(female_ptr) }
        }
    } else {
        None
    };

    match resolve_tlk_pair(male_img.as_deref(), female_img.as_deref(), gender, split.index) {
        TlkPairLookup::Found {
            record,
            fell_back_to_male,
        } => {
            let parse_fn = if b_parse != 0 && record.needs_parse {
                let Some(f) = (unsafe { read_trampoline::<fns::TlkParseStrFn>(&FN_TLK_PARSE_STR) })
                else {
                    return fallback();
                };
                Some(f)
            } else {
                None
            };

            if fell_back_to_male {
                unsafe { write_at::<u8>(tbl_base, o.current_gender, GENDER_MALE) };
            }
            unsafe {
                write_at::<f32>(out_base, o.str_res_sound_length, record.sound_length);
                write_sound_resref(sound_resref_ptr, record.sound_resref);
                if record.text.is_empty() {
                    exo_init(text_exo_ptr, EMPTY_CSTR.as_ptr().cast_mut(), 0);
                } else {
                    exo_init(
                        text_exo_ptr,
                        record.text.as_ptr().cast_mut(),
                        record.text.len() as u32,
                    );
                }
            }

            if let Some(parse_str) = parse_fn {
                unsafe { parse_str(self_ptr, text_exo_ptr) };
            } else {
                TLK_PARSE_SKIPS.fetch_add(1, Ordering::Relaxed);
            }

            TLK_HITS.fetch_add(1, Ordering::Relaxed);
            1
        }
        TlkPairLookup::MissingTable
        | TlkPairLookup::OutOfRange { .. }
        | TlkPairLookup::BadSpan
        | TlkPairLookup::InvalidGender => fallback(),
    }
}

unsafe extern "C" fn on_tlk_fetch_internal(
    self_ptr: isize,
    strref: u32,
    out_ptr: isize,
    b_parse: i32,
) -> i32 {
    let off = TlkOffsets::from_builds();
    unsafe { tlk_fetch_internal_dispatch(self_ptr, strref, out_ptr, b_parse, off.as_ref()) }
}

unsafe extern "C" fn on_tlk_open_file(self_ptr: isize, file: isize) -> i32 {
    unsafe { evict_table_files(self_ptr) };
    let r = if let Some(next) = unsafe { read_slot::<fns::TlkOpenFileFn>(&TLK_OPEN_FILE_SLOT) } {
        unsafe { next(self_ptr, file) }
    } else {
        0
    };
    unsafe { evict_table_files(self_ptr) };
    r
}

unsafe extern "C" fn on_tlk_open_file_internal(
    self_ptr: isize,
    file: isize,
    pair: *mut isize,
) -> i32 {
    unsafe { evict_file_pair(pair) };
    let r = if let Some(next) =
        unsafe { read_slot::<fns::TlkOpenFileInternalFn>(&TLK_OPEN_FILE_INT_SLOT) }
    {
        unsafe { next(self_ptr, file, pair) }
    } else {
        0
    };
    unsafe { evict_file_pair(pair) };
    r
}

unsafe extern "C" fn on_tlk_open_alt(self_ptr: isize, file: isize) -> i32 {
    unsafe { evict_table_files(self_ptr) };
    let r =
        if let Some(next) = unsafe { read_slot::<fns::TlkOpenFileAlternateFn>(&TLK_OPEN_ALT_SLOT) }
        {
            unsafe { next(self_ptr, file) }
        } else {
            0
        };
    unsafe { evict_table_files(self_ptr) };
    r
}

unsafe extern "C" fn on_tlk_close_file(self_ptr: isize, pair: *mut isize) {
    unsafe { evict_file_pair(pair) };
    if let Some(next) = unsafe { read_slot::<fns::TlkCloseFileFn>(&TLK_CLOSE_FILE_SLOT) } {
        unsafe { next(self_ptr, pair) };
    }
    unsafe { evict_file_pair(pair) };
}

unsafe extern "C" fn on_tlk_close_alt(self_ptr: isize) {
    unsafe { evict_table_files(self_ptr) };
    if let Some(next) = unsafe { read_slot::<fns::TlkCloseFileAlternateFn>(&TLK_CLOSE_ALT_SLOT) } {
        unsafe { next(self_ptr) };
    }
    unsafe { evict_table_files(self_ptr) };
}

unsafe extern "C" fn on_tlk_reload(self_ptr: isize) -> i32 {
    unsafe { evict_table_files(self_ptr) };
    let r = if let Some(next) = unsafe { read_slot::<fns::TlkReloadFn>(&TLK_RELOAD_SLOT) } {
        unsafe { next(self_ptr) }
    } else {
        0
    };
    unsafe { evict_table_files(self_ptr) };
    r
}

unsafe extern "C" fn on_tlk_set_override(self_ptr: isize, strref: u32, text: isize) {
    // Check CExoString::m_nBufferLength (+8) before forwarding: length 0 erases the override.
    let is_empty = if text == 0 {
        true
    } else {
        let len_ptr = core::ptr::with_exposed_provenance::<u32>((text as usize).wrapping_add(8));
        unsafe { core::ptr::read_unaligned(len_ptr) == 0 }
    };

    if let Some(next) = unsafe { read_slot::<fns::TlkSetOverrideFn>(&TLK_SET_OVERRIDE_SLOT) } {
        unsafe { next(self_ptr, strref, text) };
    }

    if TLK_ARMED.load(Ordering::Acquire) && self_ptr != 0 {
        let mut st = tlk_state().lock();
        if is_empty {
            if let Some(set) = st.overrides.get_mut(&(self_ptr as usize)) {
                set.remove(&strref);
            }
        } else {
            st.overrides
                .entry(self_ptr as usize)
                .or_default()
                .insert(strref);
        }
    }
}

unsafe extern "C" fn on_tlk_clear_overrides(self_ptr: isize) {
    if let Some(next) = unsafe { read_slot::<fns::TlkClearOverridesFn>(&TLK_CLEAR_OVERRIDES_SLOT) }
    {
        unsafe { next(self_ptr) };
    }
    if self_ptr != 0 {
        tlk_state().lock().evict_table_overrides(self_ptr as usize);
    }
}

unsafe extern "C" fn on_tlk_dtor(self_ptr: isize) {
    unsafe { evict_table_files(self_ptr) };
    if let Some(next) = unsafe { read_slot::<fns::TlkDtorFn>(&TLK_DTOR_SLOT) } {
        unsafe { next(self_ptr) };
    }
    let mut st = tlk_state().lock();
    TLK_RELOAD_GEN.fetch_add(1, Ordering::AcqRel);
    if self_ptr != 0 {
        st.evict_table_overrides(self_ptr as usize);
    }
}

// ===========================================================================================
// 2. CGameObjectArray 2-Level Page Table Mirror
// ===========================================================================================

const OBJ_REQUIRED_SYMS: &[SymId] = &[
    SymId::GameObjectArrayGetGameObject,
    SymId::GameObjectArrayAdd,
    SymId::GameObjectArrayAddExternal,
    SymId::GameObjectArrayAddAtPos,
    SymId::GameObjectArrayAddCharAtPos,
    SymId::GameObjectArrayDelete,
    SymId::GameObjectArrayDeleteId,
    SymId::GameObjectArrayClean,
    SymId::GameObjectArrayCtor,
    SymId::GameObjectArrayDtor,
];

const OBJ_REQUIRED_CLASSES: &[&str] = &["CGameObjectArray"];

fn init_obj_table(ctx: &mut HostContext<'_>) -> bool {
    OBJ_ARMED.store(false, Ordering::Release);

    if !require_syms(ctx, OBJ_REQUIRED_SYMS, "PerfTables.ObjTable")
        || !require_classes(ctx, OBJ_REQUIRED_CLASSES, "PerfTables.ObjTable")
    {
        return false;
    }

    // All-or-nothing gate: every single mutator and destructor must chain cleanly or the
    // GetGameObject mirror stands down completely so it can never drift out of sync.
    let ok_all = chain_into(
        ctx,
        &OBJ_GET_SLOT,
        SymId::GameObjectArrayGetGameObject,
        on_obj_array_get as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &OBJ_ADD_INT_SLOT,
        SymId::GameObjectArrayAdd,
        on_obj_array_add_internal as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &OBJ_ADD_EXT_SLOT,
        SymId::GameObjectArrayAddExternal,
        on_obj_array_add_external as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &OBJ_ADD_POS_SLOT,
        SymId::GameObjectArrayAddAtPos,
        on_obj_array_add_at_pos as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &OBJ_ADD_CHAR_POS_SLOT,
        SymId::GameObjectArrayAddCharAtPos,
        on_obj_array_add_char_at_pos as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &OBJ_DEL_OUT_SLOT,
        SymId::GameObjectArrayDelete,
        on_obj_array_delete_out as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &OBJ_DEL_ID_SLOT,
        SymId::GameObjectArrayDeleteId,
        on_obj_array_delete_id as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &OBJ_CLEAN_SLOT,
        SymId::GameObjectArrayClean,
        on_obj_array_clean as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &OBJ_CTOR_SLOT,
        SymId::GameObjectArrayCtor,
        on_obj_array_ctor as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &OBJ_DTOR_SLOT,
        SymId::GameObjectArrayDtor,
        on_obj_array_dtor as *const () as usize as isize,
    );

    if !ok_all {
        ctx.log.always(
            "PerfTables.ObjTable: one or more CGameObjectArray mutator hooks refused -- standing down",
        );
        return false;
    }

    OBJ_ARMED.store(true, Ordering::Release);
    ctx.log.info("PerfTables.ObjTable: active");
    true
}

/// Why a `CGameObjectArray` could not be seeded.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum ObjSeedError {
    /// No bucket array yet, or a layout this build does not understand: retry on a later lookup.
    NotReady,
    /// Past a seed limit or the mirror page cap: the array stands down.
    TooLarge,
}

/// Walk a `CGameObjectArray`'s live hash buckets once to build an initial [`ObjPageTable`] mirror.
/// Buckets `0..array_size` hold IDs with bit 31 clear; buckets `array_size..allocated_buckets`
/// hold IDs with bit 31 set (`CLIENT_BIT`).
unsafe fn seed_array_buckets_raw(
    buckets_ptr: usize,
    array_size: u32,
    allocated_buckets: u32,
) -> Result<ObjPageTable, ObjSeedError> {
    if buckets_ptr == 0 || array_size == 0 || allocated_buckets == 0 {
        return Err(ObjSeedError::NotReady);
    }
    let valid_alloc =
        allocated_buckets == array_size || array_size.checked_mul(2) == Some(allocated_buckets);
    if !valid_alloc {
        return Err(ObjSeedError::NotReady);
    }
    let total_buckets = allocated_buckets as usize;
    if total_buckets > MAX_SEED_BUCKETS {
        return Err(ObjSeedError::TooLarge);
    }
    let half_size = array_size as usize;
    let base = core::ptr::with_exposed_provenance::<usize>(buckets_ptr);

    let mut tbl = ObjPageTable::new();
    let mut visited = 0usize;

    for b in 0..total_buckets {
        let mut node_addr = unsafe { core::ptr::read_unaligned(base.add(b)) };
        let high_bit = if b >= half_size { CLIENT_BIT } else { 0 };
        while node_addr != 0 {
            if visited >= MAX_SEED_NODES {
                return Err(ObjSeedError::TooLarge);
            }
            visited += 1;

            // CGameObjectArrayNode layout (0x18 bytes): u32 stripped_id @ +0, CGameObject* @ +8, Node* next @ +0x10.
            let node_p = core::ptr::with_exposed_provenance::<u8>(node_addr);
            let stripped = unsafe { core::ptr::read_unaligned(node_p.cast::<u32>()) };
            let obj_ptr = unsafe { core::ptr::read_unaligned(node_p.add(8).cast::<usize>()) };
            let next_node = unsafe { core::ptr::read_unaligned(node_p.add(16).cast::<usize>()) };

            let full_id = (stripped & STRIPPED_MASK) | high_bit;
            if obj_ptr != 0 {
                tbl.insert(full_id, obj_ptr);
                if tbl.alloc_pages() > OBJ_MIRROR_MAX_PAGES {
                    return Err(ObjSeedError::TooLarge);
                }
            }
            node_addr = next_node;
        }
    }

    Ok(tbl)
}

#[derive(Copy, Clone, Debug)]
struct ObjArrayOffsets {
    buckets: usize,
    array_size: usize,
    allocated_buckets: usize,
}

impl ObjArrayOffsets {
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
        Some(Self {
            buckets: get(LayoutId::GameObjArrayBuckets)?,
            array_size: get(LayoutId::GameObjArraySize)?,
            allocated_buckets: get(LayoutId::GameObjArrayAllocatedBuckets)?,
        })
    }
}

unsafe fn seed_array_with_offsets(
    array_ptr: isize,
    off: &ObjArrayOffsets,
) -> Result<ObjPageTable, ObjSeedError> {
    if array_ptr == 0 {
        return Err(ObjSeedError::NotReady);
    }
    let base = array_ptr as usize;
    let read = |o: usize| unsafe { read_at::<u32>(base, o) }.ok_or(ObjSeedError::NotReady);
    let buckets =
        unsafe { read_at::<isize>(base, off.buckets) }.ok_or(ObjSeedError::NotReady)? as usize;
    let array_size = read(off.array_size)?;
    let allocated = read(off.allocated_buckets)?;
    unsafe { seed_array_buckets_raw(buckets, array_size, allocated) }
}

unsafe fn obj_array_get_dispatch(
    self_ptr: isize,
    id: u32,
    out_ptr: *mut isize,
    off: Option<&ObjArrayOffsets>,
) -> u8 {
    if !obj_active() || self_ptr == 0 {
        return if let Some(next) =
            unsafe { read_slot::<fns::GameObjectArrayGetGameObjectFn>(&OBJ_GET_SLOT) }
        {
            unsafe { next(self_ptr, id, out_ptr) }
        } else {
            OBJ_ARRAY_BAD_ID
        };
    }

    if out_ptr.is_null() {
        return OBJ_ARRAY_BAD_ID;
    }

    enum ObjLookupStep {
        Destroying,
        Hit(Option<usize>),
        NeedsSeed,
    }

    // Fast hit path when `self_ptr` is already mirrored; skip mirror during teardown and for
    // an array that stood down.
    let step = {
        let st = obj_state().lock();
        if st.is_destroying(self_ptr as usize) {
            ObjLookupStep::Destroying
        } else if let Some(tbl) = st.reg.get(self_ptr as usize) {
            ObjLookupStep::Hit(tbl.get(id))
        } else if st.is_stood_down(self_ptr as usize) {
            ObjLookupStep::Destroying
        } else {
            ObjLookupStep::NeedsSeed
        }
    };

    let found = match step {
        ObjLookupStep::Destroying => {
            return if let Some(next) =
                unsafe { read_slot::<fns::GameObjectArrayGetGameObjectFn>(&OBJ_GET_SLOT) }
            {
                unsafe { next(self_ptr, id, out_ptr) }
            } else {
                OBJ_ARRAY_BAD_ID
            };
        }
        ObjLookupStep::Hit(res) => res,
        ObjLookupStep::NeedsSeed => {
            // Pre-existing array created before hook install: seed once outside the lock.
            let seed = match off {
                Some(o) => unsafe { seed_array_with_offsets(self_ptr, o) },
                None => Err(ObjSeedError::NotReady),
            };
            let seeded = match seed {
                Ok(tbl) => tbl,
                Err(why) => {
                    if why == ObjSeedError::TooLarge {
                        // Remember it: re-walking an oversized array on every lookup is the
                        // cost the limits exist to avoid.
                        let mut st = obj_state().lock();
                        if !st.is_destroying(self_ptr as usize) {
                            st.stand_down(self_ptr as usize);
                        }
                    }
                    return if let Some(next) = unsafe {
                        read_slot::<fns::GameObjectArrayGetGameObjectFn>(&OBJ_GET_SLOT)
                    } {
                        unsafe { next(self_ptr, id, out_ptr) }
                    } else {
                        OBJ_ARRAY_BAD_ID
                    };
                }
            };
            let mut st = obj_state().lock();
            if st.is_destroying(self_ptr as usize) || st.is_stood_down(self_ptr as usize) {
                drop(st);
                return if let Some(next) =
                    unsafe { read_slot::<fns::GameObjectArrayGetGameObjectFn>(&OBJ_GET_SLOT) }
                {
                    unsafe { next(self_ptr, id, out_ptr) }
                } else {
                    OBJ_ARRAY_BAD_ID
                };
            }
            OBJ_SEEDS.fetch_add(1, Ordering::Relaxed);
            if let Some(existing) = st.reg.get(self_ptr as usize) {
                existing.get(id)
            } else {
                let res = seeded.get(id);
                *st.reg.get_or_create(self_ptr as usize) = seeded;
                res
            }
        }
    };

    match found {
        Some(obj) => {
            unsafe { core::ptr::write_unaligned(out_ptr, obj as isize) };
            OBJ_HITS.fetch_add(1, Ordering::Relaxed);
            OBJ_ARRAY_SUCCESS
        }
        None => {
            unsafe { core::ptr::write_unaligned(out_ptr, 0) };
            OBJ_MISSES.fetch_add(1, Ordering::Relaxed);
            OBJ_ARRAY_BAD_ID
        }
    }
}

unsafe extern "C" fn on_obj_array_get(self_ptr: isize, id: u32, out_ptr: *mut isize) -> u8 {
    let off = ObjArrayOffsets::from_builds();
    unsafe { obj_array_get_dispatch(self_ptr, id, out_ptr, off.as_ref()) }
}

unsafe extern "C" fn on_obj_array_add_internal(
    self_ptr: isize,
    id_ptr: *mut u32,
    obj_ptr: isize,
    is_char: i32,
) -> u8 {
    let rc = if let Some(next) = unsafe { read_slot::<fns::GameObjectArrayAddFn>(&OBJ_ADD_INT_SLOT) }
    {
        unsafe { next(self_ptr, id_ptr, obj_ptr, is_char) }
    } else {
        OBJ_ARRAY_BAD_ID
    };

    if OBJ_ARMED.load(Ordering::Acquire)
        && rc == OBJ_ARRAY_SUCCESS
        && self_ptr != 0
        && !id_ptr.is_null()
        && obj_ptr != 0
    {
        let assigned_id = unsafe { core::ptr::read_unaligned(id_ptr) };
        obj_state()
            .lock()
            .mirror_add(self_ptr as usize, assigned_id, obj_ptr as usize, false);
    }
    rc
}

unsafe extern "C" fn on_obj_array_add_external(
    self_ptr: isize,
    id_ptr: *mut u32,
    obj_ptr: isize,
    is_char: i32,
) -> u8 {
    let rc = if let Some(next) =
        unsafe { read_slot::<fns::GameObjectArrayAddExternalFn>(&OBJ_ADD_EXT_SLOT) }
    {
        unsafe { next(self_ptr, id_ptr, obj_ptr, is_char) }
    } else {
        OBJ_ARRAY_BAD_ID
    };

    if OBJ_ARMED.load(Ordering::Acquire)
        && rc == OBJ_ARRAY_SUCCESS
        && self_ptr != 0
        && !id_ptr.is_null()
        && obj_ptr != 0
    {
        let assigned_id = unsafe { core::ptr::read_unaligned(id_ptr) };
        obj_state()
            .lock()
            .mirror_add(self_ptr as usize, assigned_id, obj_ptr as usize, false);
    }
    rc
}

unsafe extern "C" fn on_obj_array_add_at_pos(self_ptr: isize, id: u32, obj_ptr: isize) -> u8 {
    let rc = if let Some(next) =
        unsafe { read_slot::<fns::GameObjectArrayAddAtPosFn>(&OBJ_ADD_POS_SLOT) }
    {
        unsafe { next(self_ptr, id, obj_ptr) }
    } else {
        OBJ_ARRAY_BAD_ID
    };

    if OBJ_ARMED.load(Ordering::Acquire)
        && rc == OBJ_ARRAY_SUCCESS
        && self_ptr != 0
        && obj_ptr != 0
    {
        // Preserve existing binding on duplicate-ID relocation (the relocated ID is inserted
        // by the nested AddObjectAtPos call).
        obj_state()
            .lock()
            .mirror_add(self_ptr as usize, id, obj_ptr as usize, true);
    }
    rc
}

unsafe extern "C" fn on_obj_array_add_char_at_pos(self_ptr: isize, id: u32, obj_ptr: isize) -> u8 {
    let rc = if let Some(next) =
        unsafe { read_slot::<fns::GameObjectArrayAddCharAtPosFn>(&OBJ_ADD_CHAR_POS_SLOT) }
    {
        unsafe { next(self_ptr, id, obj_ptr) }
    } else {
        OBJ_ARRAY_BAD_ID
    };

    if OBJ_ARMED.load(Ordering::Acquire)
        && rc == OBJ_ARRAY_SUCCESS
        && self_ptr != 0
        && obj_ptr != 0
    {
        obj_state()
            .lock()
            .mirror_add(self_ptr as usize, id, obj_ptr as usize, true);
    }
    rc
}

unsafe extern "C" fn on_obj_array_delete_out(
    self_ptr: isize,
    id: u32,
    out_ptr: *mut isize,
) -> u8 {
    let rc =
        if let Some(next) = unsafe { read_slot::<fns::GameObjectArrayDeleteFn>(&OBJ_DEL_OUT_SLOT) }
        {
            unsafe { next(self_ptr, id, out_ptr) }
        } else {
            OBJ_ARRAY_BAD_ID
        };

    if OBJ_ARMED.load(Ordering::Acquire) && self_ptr != 0 {
        let mut st = obj_state().lock();
        if let Some(tbl) = st.reg.get_mut(self_ptr as usize) {
            tbl.delete(id);
        }
    }
    rc
}

/// `CGameObjectArray::Delete(unsigned int)` returns the `unsigned char` status of the two-argument
/// overload it forwards to (the Windows export name carries the return type), so the next
/// handler's value is passed through.
unsafe extern "C" fn on_obj_array_delete_id(self_ptr: isize, id: u32) -> u8 {
    let rc = if let Some(next) =
        unsafe { read_slot::<fns::GameObjectArrayDeleteIdFn>(&OBJ_DEL_ID_SLOT) }
    {
        unsafe { next(self_ptr, id) }
    } else {
        OBJ_ARRAY_BAD_ID
    };

    if OBJ_ARMED.load(Ordering::Acquire) && self_ptr != 0 {
        let mut st = obj_state().lock();
        if let Some(tbl) = st.reg.get_mut(self_ptr as usize) {
            tbl.delete(id);
        }
    }
    rc
}

unsafe extern "C" fn on_obj_array_clean(self_ptr: isize, count: u16) {
    if let Some(next) = unsafe { read_slot::<fns::GameObjectArrayCleanFn>(&OBJ_CLEAN_SLOT) } {
        unsafe { next(self_ptr, count) };
    }
    if OBJ_ARMED.load(Ordering::Acquire) && self_ptr != 0 {
        obj_state().lock().on_clean(self_ptr as usize);
    }
}

unsafe extern "C" fn on_obj_array_ctor(self_ptr: isize, client_mode: i32) -> isize {
    let r = if let Some(next) = unsafe { read_slot::<fns::GameObjectArrayCtorFn>(&OBJ_CTOR_SLOT) } {
        unsafe { next(self_ptr, client_mode) }
    } else {
        self_ptr
    };

    if OBJ_ARMED.load(Ordering::Acquire) && self_ptr != 0 {
        obj_state().lock().on_construct(self_ptr as usize);
    }
    r
}

unsafe extern "C" fn on_obj_array_dtor(self_ptr: isize) {
    // Evict and mark `self_ptr` as destroying before running `~CGameObjectArray` so any object
    // destructor calling `GetGameObject` during teardown skips the mirror and never reads a
    // freed pointer or re-seeds a partially unlinked bucket array.
    let armed = OBJ_ARMED.load(Ordering::Acquire);
    if armed && self_ptr != 0 {
        obj_state().lock().begin_destroy(self_ptr as usize);
    }
    let _guard = ObjDestroyGuard(if armed { self_ptr as usize } else { 0 });
    if let Some(next) = unsafe { read_slot::<fns::GameObjectArrayDtorFn>(&OBJ_DTOR_SLOT) } {
        unsafe { next(self_ptr) };
    }
}

// ===========================================================================================
// 3. CResGFF::GetFieldByLabel Lazy Index
// ===========================================================================================

const GFF_REQUIRED_SYMS: &[SymId] = &[
    SymId::ResGffGetFieldByLabel,
    SymId::ResGffReleaseResource,
    SymId::ResGffOnResourceFreed,
    SymId::ResGffOnResourceServiced,
    SymId::ResGffGetDataFromFile,
    SymId::ResGffGetDataFromPointer,
    SymId::ResGffInitializeForWriting,
    SymId::ResGffDtor,
];

const GFF_REQUIRED_CLASSES: &[&str] = &["CResGFF"];

fn init_gff_index(ctx: &mut HostContext<'_>) -> bool {
    GFF_ARMED.store(false, Ordering::Release);

    if !require_syms(ctx, GFF_REQUIRED_SYMS, "PerfTables.GffIndex")
        || !require_classes(ctx, GFF_REQUIRED_CLASSES, "PerfTables.GffIndex")
    {
        return false;
    }

    let ok_all = chain_into(
        ctx,
        &GFF_GET_FIELD_SLOT,
        SymId::ResGffGetFieldByLabel,
        on_gff_get_field_by_label as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &GFF_RELEASE_SLOT,
        SymId::ResGffReleaseResource,
        on_gff_release_resource as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &GFF_FREED_SLOT,
        SymId::ResGffOnResourceFreed,
        on_gff_on_resource_freed as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &GFF_SERVICED_SLOT,
        SymId::ResGffOnResourceServiced,
        on_gff_on_resource_serviced as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &GFF_FROM_FILE_SLOT,
        SymId::ResGffGetDataFromFile,
        on_gff_get_data_from_file as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &GFF_FROM_PTR_SLOT,
        SymId::ResGffGetDataFromPointer,
        on_gff_get_data_from_pointer as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &GFF_INIT_WRITE_SLOT,
        SymId::ResGffInitializeForWriting,
        on_gff_initialize_for_writing as *const () as usize as isize,
    ) && chain_into(
        ctx,
        &GFF_DTOR_SLOT,
        SymId::ResGffDtor,
        on_gff_dtor as *const () as usize as isize,
    );

    if !ok_all {
        ctx.log.always(
            "PerfTables.GffIndex: one or more CResGFF hook chains refused -- standing down",
        );
        return false;
    }

    GFF_ARMED.store(true, Ordering::Release);
    ctx.log.info("PerfTables.GffIndex: active");
    true
}

/// Read up to 16 bytes from a NUL-terminated C string without reading past the first NUL.
#[inline]
unsafe fn read_c_label_16(label_ptr: *const u8) -> Option<(u64, u64)> {
    if label_ptr.is_null() {
        return None;
    }
    let first = unsafe { *label_ptr };
    if first == 0 {
        return None;
    }
    let mut buf = [0u8; GFF_LABEL_BYTES];
    buf[0] = first;
    let mut n = 1usize;
    while n < GFF_LABEL_BYTES {
        let b = unsafe { *label_ptr.add(n) };
        if b == 0 {
            break;
        }
        buf[n] = b;
        n += 1;
    }
    Some(pack_gff_label(&buf[..n]))
}

/// Read raw 16-byte label at `labels_base + label_off` as little-endian `(u64, u64)`.
#[inline]
unsafe fn read_raw_label_pair(labels_base: *const u8, label_off: usize) -> (u64, u64) {
    let p = unsafe { labels_base.add(label_off) };
    let lo = u64::from_le(unsafe { core::ptr::read_unaligned(p.cast::<u64>()) });
    let hi = u64::from_le(unsafe { core::ptr::read_unaligned(p.add(8).cast::<u64>()) });
    (lo, hi)
}

/// Inline overflow-checked linear scan across a struct's fields using 2x`u64` compares.
#[inline]
unsafe fn gff_scan_struct_inline(
    fields_base: *const u8,
    labels_base: *const u8,
    field_indices_base: *const u8,
    total_fields: u32,
    total_labels: u32,
    field_indices_bytes: u32,
    data_or_offset: u32,
    field_count: u32,
    target_lo: u64,
    target_hi: u64,
) -> u32 {
    if field_count == 0 {
        return GFF_NOT_FOUND;
    }
    if field_count == 1 {
        let Some(field_off) = gff_field_byte_offset(data_or_offset, total_fields) else {
            return GFF_NOT_FOUND;
        };
        let label_idx =
            unsafe { core::ptr::read_unaligned(fields_base.add(field_off + 4).cast::<u32>()) };
        let Some(label_off) = gff_label_byte_offset(label_idx, total_labels) else {
            return GFF_NOT_FOUND;
        };
        let (lo, hi) = unsafe { read_raw_label_pair(labels_base, label_off) };
        return if lo == target_lo && hi == target_hi {
            0
        } else {
            GFF_NOT_FOUND
        };
    }

    if field_indices_base.is_null() {
        return GFF_NOT_FOUND;
    }

    let mut local_idx = 0u32;
    while local_idx < field_count {
        let Some(idx_bo) = gff_field_index_byte_offset(
            data_or_offset,
            field_count,
            field_indices_bytes,
            local_idx,
        ) else {
            return GFF_NOT_FOUND;
        };
        let field_idx =
            unsafe { core::ptr::read_unaligned(field_indices_base.add(idx_bo).cast::<u32>()) };
        let Some(field_off) = gff_field_byte_offset(field_idx, total_fields) else {
            return GFF_NOT_FOUND;
        };
        let label_idx =
            unsafe { core::ptr::read_unaligned(fields_base.add(field_off + 4).cast::<u32>()) };
        let Some(label_off) = gff_label_byte_offset(label_idx, total_labels) else {
            return GFF_NOT_FOUND;
        };
        let (lo, hi) = unsafe { read_raw_label_pair(labels_base, label_off) };
        if lo == target_lo && hi == target_hi {
            return local_idx;
        }
        local_idx += 1;
    }
    GFF_NOT_FOUND
}

/// Per-process secret XORed into every label key before it reaches a [`GffLabelIndex`], on
/// insert and on lookup alike, so colliding labels cannot be computed ahead of time. XOR is a
/// bijection on `(lo, hi)`: distinct labels stay distinct and first-match order is unchanged.
/// The index marks empty slots in its value array, so no key value is reserved.
static GFF_LABEL_SEED: LazyGlobal<(u64, u64)> = LazyGlobal::new();

#[inline]
fn gff_label_seed() -> (u64, u64) {
    *GFF_LABEL_SEED.get_or_init(crate::platform::os_random::fresh_seed)
}

/// Slots `insert_first` visits for `(lo, hi)`: the walk from the key's home slot to the first
/// empty slot or the key itself. Stops at `limit + 1`.
#[inline]
fn gff_probe_len(idx: &GffLabelIndex, lo: u64, hi: u64, limit: usize) -> usize {
    let mut slot = gff_label_hash_slot(lo, hi, idx.cap, idx.mask);
    let mut visited = 1usize;
    while visited <= limit {
        if idx.vals[slot] == GFF_NOT_FOUND || (idx.keys_lo[slot] == lo && idx.keys_hi[slot] == hi)
        {
            return visited;
        }
        slot = if slot + 1 < idx.cap { slot + 1 } else { 0 };
        visited += 1;
    }
    visited
}

/// Build an open-addressed [`GffLabelIndex`] for a multi-field read-only struct in linear scan
/// order (stopping on the first out-of-bounds entry to mirror engine behavior). Keys are stored
/// XORed with `seed`. Returns `None`, before allocating, when the struct's field-index span
/// does not fit the table, and when the inserts visit more than `probe_budget` slots.
unsafe fn gff_build_struct_index(
    fields_base: *const u8,
    labels_base: *const u8,
    field_indices_base: *const u8,
    total_fields: u32,
    total_labels: u32,
    field_indices_bytes: u32,
    data_or_offset: u32,
    field_count: u32,
    seed: (u64, u64),
    probe_budget: usize,
) -> Option<GffLabelIndex> {
    if field_indices_base.is_null()
        || !gff_field_indices_span_valid(data_or_offset, field_count, field_indices_bytes)
    {
        return None;
    }
    let mut idx = GffLabelIndex::with_capacity_for(field_count)?;
    let mut probes_left = probe_budget;
    let mut local_idx = 0u32;
    while local_idx < field_count {
        let Some(idx_bo) = gff_field_index_byte_offset(
            data_or_offset,
            field_count,
            field_indices_bytes,
            local_idx,
        ) else {
            break;
        };
        let field_idx =
            unsafe { core::ptr::read_unaligned(field_indices_base.add(idx_bo).cast::<u32>()) };
        let Some(field_off) = gff_field_byte_offset(field_idx, total_fields) else {
            break;
        };
        let label_idx =
            unsafe { core::ptr::read_unaligned(fields_base.add(field_off + 4).cast::<u32>()) };
        let Some(label_off) = gff_label_byte_offset(label_idx, total_labels) else {
            break;
        };
        let (lo, hi) = unsafe { read_raw_label_pair(labels_base, label_off) };
        let (lo, hi) = (lo ^ seed.0, hi ^ seed.1);
        let visited = gff_probe_len(&idx, lo, hi, probes_left);
        if visited > probes_left {
            return None;
        }
        probes_left -= visited;
        let _ = idx.insert_first(lo, hi, local_idx);
        local_idx += 1;
    }
    Some(idx)
}

#[derive(Copy, Clone, Debug)]
struct GffOffsets {
    header: usize,
    structs: usize,
    fields: usize,
    labels: usize,
    field_indices: usize,
    read_only: usize,
}

impl GffOffsets {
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
        Some(Self {
            header: get(LayoutId::GffHeader)?,
            structs: get(LayoutId::GffStructs)?,
            fields: get(LayoutId::GffFields)?,
            labels: get(LayoutId::GffLabels)?,
            field_indices: get(LayoutId::GffFieldIndices)?,
            read_only: get(LayoutId::GffReadOnly)?,
        })
    }
}

unsafe fn gff_get_field_by_label_dispatch(
    self_ptr: isize,
    struct_ptr: isize,
    label_ptr: *mut u8,
    off: Option<&GffOffsets>,
) -> u32 {
    let fallback = || -> u32 {
        GFF_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        if let Some(next) =
            unsafe { read_slot::<fns::ResGffGetFieldByLabelFn>(&GFF_GET_FIELD_SLOT) }
        {
            unsafe { next(self_ptr, struct_ptr, label_ptr) }
        } else {
            GFF_NOT_FOUND
        }
    };

    if !gff_active() || self_ptr == 0 {
        return fallback();
    }
    let Some(o) = off else {
        return fallback();
    };

    let base = self_ptr as usize;
    let labels_addr = unsafe { read_at::<isize>(base, o.labels) }.unwrap_or(0) as usize;
    if label_ptr.is_null() || labels_addr == 0 {
        return fallback();
    }

    // Empty label falls back so the engine emits its diagnostic warning identically.
    let Some((target_lo, target_hi)) = (unsafe { read_c_label_16(label_ptr.cast_const()) }) else {
        return fallback();
    };

    let header_addr = unsafe { read_at::<isize>(base, o.header) }.unwrap_or(0) as usize;
    let structs_addr = unsafe { read_at::<isize>(base, o.structs) }.unwrap_or(0) as usize;
    let fields_addr = unsafe { read_at::<isize>(base, o.fields) }.unwrap_or(0) as usize;
    let field_indices_addr =
        unsafe { read_at::<isize>(base, o.field_indices) }.unwrap_or(0) as usize;
    let read_only = unsafe { read_at::<i32>(base, o.read_only) }.unwrap_or(0);

    if header_addr == 0 || structs_addr == 0 || fields_addr == 0 {
        return fallback();
    }
    if struct_ptr == 0 {
        return GFF_NOT_FOUND;
    }

    let header_p = core::ptr::with_exposed_provenance::<u8>(header_addr);
    let structs_p = core::ptr::with_exposed_provenance::<u8>(structs_addr);
    let fields_p = core::ptr::with_exposed_provenance::<u8>(fields_addr);
    let labels_p = core::ptr::with_exposed_provenance::<u8>(labels_addr);
    let field_indices_p = if field_indices_addr != 0 {
        core::ptr::with_exposed_provenance::<u8>(field_indices_addr)
    } else {
        core::ptr::null()
    };

    // CResGFFHeader layout (56 bytes):
    // +0x0c struct_count, +0x14 field_count, +0x1c label_count, +0x2c field_indices_bytes.
    let struct_count = unsafe { core::ptr::read_unaligned(header_p.add(0x0c).cast::<u32>()) };
    let total_fields = unsafe { core::ptr::read_unaligned(header_p.add(0x14).cast::<u32>()) };
    let total_labels = unsafe { core::ptr::read_unaligned(header_p.add(0x1c).cast::<u32>()) };
    let field_indices_bytes =
        unsafe { core::ptr::read_unaligned(header_p.add(0x2c).cast::<u32>()) };

    let struct_idx = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u32>(
            struct_ptr as usize,
        ))
    };
    let Some(struct_off) = gff_struct_byte_offset(struct_idx, struct_count) else {
        return GFF_NOT_FOUND;
    };
    let data_or_offset =
        unsafe { core::ptr::read_unaligned(structs_p.add(struct_off + 4).cast::<u32>()) };
    let field_count =
        unsafe { core::ptr::read_unaligned(structs_p.add(struct_off + 8).cast::<u32>()) };

    if field_count == 0 {
        return GFF_NOT_FOUND;
    }

    // Small structs or mutable write-mode GFFs stay on the lock-free inline scan.
    if field_count < GFF_INDEX_THRESHOLD || read_only == 0 || field_count > GFF_MAX_INDEX_FIELDS {
        GFF_INLINE_SCANS.fetch_add(1, Ordering::Relaxed);
        return unsafe {
            gff_scan_struct_inline(
                fields_p,
                labels_p,
                field_indices_p,
                total_fields,
                total_labels,
                field_indices_bytes,
                data_or_offset,
                field_count,
                target_lo,
                target_hi,
            )
        };
    }

    if field_indices_p.is_null() {
        return GFF_NOT_FOUND;
    }

    let key = GffStructKey {
        gff_ptr: self_ptr as usize,
        header_ptr: header_addr,
        fields_ptr: fields_addr,
        labels_ptr: labels_addr,
        field_indices_ptr: field_indices_addr,
        struct_data_offset: data_or_offset,
        field_count,
    };

    let inline_scan = || -> u32 {
        GFF_INLINE_SCANS.fetch_add(1, Ordering::Relaxed);
        unsafe {
            gff_scan_struct_inline(
                fields_p,
                labels_p,
                field_indices_p,
                total_fields,
                total_labels,
                field_indices_bytes,
                data_or_offset,
                field_count,
                target_lo,
                target_hi,
            )
        }
    };

    // A span past the field-indices table is never indexed: the scan stops at its first
    // out-of-bounds entry, and no table is allocated for a count the data does not back.
    if !gff_field_indices_span_valid(data_or_offset, field_count, field_indices_bytes) {
        return inline_scan();
    }

    let seed = gff_label_seed();
    let (seeded_lo, seeded_hi) = (target_lo ^ seed.0, target_hi ^ seed.1);
    match gff_state().lock().probe(key, seeded_lo, seeded_hi) {
        GffCacheProbe::Hit(hit) => {
            GFF_INDEX_HITS.fetch_add(1, Ordering::Relaxed);
            return hit;
        }
        GffCacheProbe::Rejected => return inline_scan(),
        GffCacheProbe::Miss => {}
    }

    // Build index outside SpinMutex, then publish into the bounded LRU cache.
    let Some(idx) = (unsafe {
        gff_build_struct_index(
            fields_p,
            labels_p,
            field_indices_p,
            total_fields,
            total_labels,
            field_indices_bytes,
            data_or_offset,
            field_count,
            seed,
            (field_count as usize).saturating_mul(GFF_BUILD_PROBES_PER_FIELD),
        )
    }) else {
        // Over the probe budget: remember the struct so it is not rebuilt on every lookup.
        gff_state().lock().insert_rejected(key);
        return inline_scan();
    };

    let res = idx.lookup_packed(seeded_lo, seeded_hi);
    gff_state().lock().insert(key, idx);
    GFF_INDEX_BUILDS.fetch_add(1, Ordering::Relaxed);
    res
}

unsafe extern "C" fn on_gff_get_field_by_label(
    self_ptr: isize,
    struct_ptr: isize,
    label_ptr: *mut u8,
) -> u32 {
    let off = GffOffsets::from_builds();
    unsafe { gff_get_field_by_label_dispatch(self_ptr, struct_ptr, label_ptr, off.as_ref()) }
}

#[inline]
fn invalidate_gff_ptr(self_ptr: isize) {
    if self_ptr != 0 {
        gff_state().lock().invalidate_gff(self_ptr as usize);
    }
}

unsafe extern "C" fn on_gff_release_resource(self_ptr: isize) {
    invalidate_gff_ptr(self_ptr);
    if let Some(next) = unsafe { read_slot::<fns::ResGffReleaseResourceFn>(&GFF_RELEASE_SLOT) } {
        unsafe { next(self_ptr) };
    }
    invalidate_gff_ptr(self_ptr);
}

unsafe extern "C" fn on_gff_on_resource_freed(self_ptr: isize) -> i32 {
    invalidate_gff_ptr(self_ptr);
    let r = if let Some(next) = unsafe { read_slot::<fns::ResGffOnResourceFreedFn>(&GFF_FREED_SLOT) }
    {
        unsafe { next(self_ptr) }
    } else {
        0
    };
    invalidate_gff_ptr(self_ptr);
    r
}

unsafe extern "C" fn on_gff_on_resource_serviced(self_ptr: isize) -> i32 {
    invalidate_gff_ptr(self_ptr);
    let r = if let Some(next) =
        unsafe { read_slot::<fns::ResGffOnResourceServicedFn>(&GFF_SERVICED_SLOT) }
    {
        unsafe { next(self_ptr) }
    } else {
        0
    };
    invalidate_gff_ptr(self_ptr);
    r
}

unsafe extern "C" fn on_gff_get_data_from_file(self_ptr: isize, path: *mut u8) -> i32 {
    invalidate_gff_ptr(self_ptr);
    let r = if let Some(next) =
        unsafe { read_slot::<fns::ResGffGetDataFromFileFn>(&GFF_FROM_FILE_SLOT) }
    {
        unsafe { next(self_ptr, path) }
    } else {
        0
    };
    invalidate_gff_ptr(self_ptr);
    r
}

unsafe extern "C" fn on_gff_get_data_from_pointer(
    self_ptr: isize,
    ptr: *mut c_void,
    size: i32,
    take_ownership: u8,
) -> i32 {
    invalidate_gff_ptr(self_ptr);
    let r = if let Some(next) =
        unsafe { read_slot::<fns::ResGffGetDataFromPointerFn>(&GFF_FROM_PTR_SLOT) }
    {
        unsafe { next(self_ptr, ptr, size, take_ownership) }
    } else {
        0
    };
    invalidate_gff_ptr(self_ptr);
    r
}

unsafe extern "C" fn on_gff_initialize_for_writing(self_ptr: isize) {
    invalidate_gff_ptr(self_ptr);
    if let Some(next) =
        unsafe { read_slot::<fns::ResGffInitializeForWritingFn>(&GFF_INIT_WRITE_SLOT) }
    {
        unsafe { next(self_ptr) };
    }
    invalidate_gff_ptr(self_ptr);
}

unsafe extern "C" fn on_gff_dtor(self_ptr: isize) {
    invalidate_gff_ptr(self_ptr);
    if let Some(next) = unsafe { read_slot::<fns::ResGffDtorFn>(&GFF_DTOR_SLOT) } {
        unsafe { next(self_ptr) };
    }
    invalidate_gff_ptr(self_ptr);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(C)]
    struct FakeObjNode {
        stripped_id: u32,
        _pad: u32,
        obj_ptr: usize,
        next: usize,
    }

    #[test]
    fn read_c_label_16_handles_null_empty_short_and_long() {
        assert_eq!(unsafe { read_c_label_16(core::ptr::null()) }, None);
        assert_eq!(unsafe { read_c_label_16(b"\0".as_ptr()) }, None);

        let a = unsafe { read_c_label_16(b"Tag\0trailing".as_ptr()) };
        assert_eq!(a, Some(pack_gff_label(b"Tag")));

        let b = unsafe { read_c_label_16(b"0123456789ABCDEFextra\0".as_ptr()) };
        assert_eq!(b, Some(pack_gff_label(b"0123456789ABCDEF")));
    }

    #[test]
    fn seed_array_buckets_reconstructs_both_bit31_halves() {
        let n_srv_tail = FakeObjNode {
            stripped_id: 7,
            _pad: 0,
            obj_ptr: 0x1007,
            next: 0,
        };
        let n_srv_head = FakeObjNode {
            stripped_id: 3,
            _pad: 0,
            obj_ptr: 0x1003,
            next: (&raw const n_srv_tail).expose_provenance(),
        };
        let n_cli_char = FakeObjNode {
            stripped_id: 0x7FFF_FFFF,
            _pad: 0,
            obj_ptr: 0x20FF,
            next: 0,
        };

        // array_size = 4, allocated_buckets = 8 (client mode)
        let mut buckets: [usize; 8] = [0; 8];
        buckets[3] = (&raw const n_srv_head).expose_provenance(); // lower half -> bit 31 = 0
        buckets[4 + 3] = (&raw const n_cli_char).expose_provenance(); // upper half -> bit 31 = 1

        let tbl = unsafe { seed_array_buckets_raw(buckets.as_ptr().expose_provenance(), 4, 8) }
            .expect("valid seed");
        assert_eq!(tbl.get(3), Some(0x1003));
        assert_eq!(tbl.get(7), Some(0x1007));
        assert_eq!(tbl.get(0xFFFF_FFFF), Some(0x20FF));
        assert_eq!(tbl.get(0x7FFF_FFFF), None);
        assert_eq!(tbl.get(0x8000_0003), None);
        assert_eq!(tbl.live_count(), 3);
    }

    #[test]
    fn gff_inline_scan_and_lazy_index_agree_including_duplicates_and_bounds() {
        // 10 fields (including duplicate "DupLabel" at local indices 1 and 7)
        let names: [&[u8]; 10] = [
            b"TemplateResRef",
            b"DupLabel",
            b"Tag",
            b"FirstName",
            b"LastName",
            b"Appearance_Type",
            b"HitPoints",
            b"DupLabel",
            b"VarTable",
            b"ExactSixteenByte",
        ];

        let mut labels = vec![0u8; names.len() * GFF_LABEL_BYTES];
        for (i, name) in names.iter().enumerate() {
            let n = name.len().min(GFF_LABEL_BYTES);
            labels[i * GFF_LABEL_BYTES..i * GFF_LABEL_BYTES + n].copy_from_slice(&name[..n]);
        }

        let mut fields = vec![0u8; names.len() * 12];
        for i in 0..names.len() {
            // field_type @ +0, label_index @ +4, data_or_offset @ +8
            fields[i * 12 + 4..i * 12 + 8].copy_from_slice(&(i as u32).to_le_bytes());
        }

        let mut field_indices = vec![0u8; names.len() * 4];
        for i in 0..names.len() {
            field_indices[i * 4..i * 4 + 4].copy_from_slice(&(i as u32).to_le_bytes());
        }

        let idx = unsafe {
            gff_build_struct_index(
                fields.as_ptr(),
                labels.as_ptr(),
                field_indices.as_ptr(),
                names.len() as u32,
                names.len() as u32,
                field_indices.len() as u32,
                0,
                names.len() as u32,
                (0, 0),
                usize::MAX,
            )
        }
        .expect("build index");

        for (i, name) in names.iter().enumerate() {
            let (lo, hi) = pack_gff_label(name);
            let expected = if *name == b"DupLabel" { 1 } else { i as u32 };
            let inline_res = unsafe {
                gff_scan_struct_inline(
                    fields.as_ptr(),
                    labels.as_ptr(),
                    field_indices.as_ptr(),
                    names.len() as u32,
                    names.len() as u32,
                    field_indices.len() as u32,
                    0,
                    names.len() as u32,
                    lo,
                    hi,
                )
            };
            assert_eq!(inline_res, expected);
            assert_eq!(idx.lookup_packed(lo, hi), expected);
        }

        // Wrapped data_or_offset must return GFF_NOT_FOUND without reading OOB
        let (lo, hi) = pack_gff_label(b"Tag");
        let wrapped = unsafe {
            gff_scan_struct_inline(
                fields.as_ptr(),
                labels.as_ptr(),
                field_indices.as_ptr(),
                names.len() as u32,
                names.len() as u32,
                field_indices.len() as u32,
                u32::MAX - 2,
                names.len() as u32,
                lo,
                hi,
            )
        };
        assert_eq!(wrapped, GFF_NOT_FOUND);
    }
}

#[cfg(test)]
mod edge_case_tests {
    use super::*;

    #[repr(C)]
    struct TestObjNode {
        stripped_id: u32,
        _pad: u32,
        obj_ptr: usize,
        next: usize,
    }

    #[test]
    fn write_sound_resref_stops_at_interior_nul_and_zero_pads() {
        let mut dst = [0xAAu8; STR_RES_RESREF_BYTES];
        // Interior NUL stops copy early; remaining bytes through index 16 are zeroed.
        unsafe { write_sound_resref(dst.as_mut_ptr(), b"snd\0GARBAGE12345") };
        assert_eq!(&dst[..4], b"snd\0");
        assert!(dst[3..].iter().all(|&b| b == 0));

        // Exact 16 non-NUL bytes keep byte 16 NUL-terminated.
        dst.fill(0xBB);
        unsafe { write_sound_resref(dst.as_mut_ptr(), b"0123456789ABCDEFextra") };
        assert_eq!(&dst[..16], b"0123456789ABCDEF");
        assert_eq!(dst[16], 0);

        // Leading NUL or empty slice zeroes all 17 bytes.
        dst.fill(0xCC);
        unsafe { write_sound_resref(dst.as_mut_ptr(), b"\0ignored") };
        assert!(dst.iter().all(|&b| b == 0));

        dst.fill(0xDD);
        unsafe { write_sound_resref(dst.as_mut_ptr(), b"") };
        assert!(dst.iter().all(|&b| b == 0));

        // Null destination is a safe no-op.
        unsafe { write_sound_resref(core::ptr::null_mut(), b"vo_test") };
    }

    #[test]
    fn read_c_label_16_handles_all_lengths_and_high_bytes() {
        assert_eq!(
            unsafe { read_c_label_16(b"X\0".as_ptr()) },
            Some(pack_gff_label(b"X"))
        );
        assert_eq!(
            unsafe { read_c_label_16(b"123456789ABCDEF\0".as_ptr()) },
            Some(pack_gff_label(b"123456789ABCDEF"))
        );
        assert_eq!(
            unsafe { read_c_label_16(b"123456789ABCDEFG\0".as_ptr()) },
            Some(pack_gff_label(b"123456789ABCDEFG"))
        );
        let non_ascii = [0x80u8, 0xFF, 0x01, 0xFE, 0];
        assert_eq!(
            unsafe { read_c_label_16(non_ascii.as_ptr()) },
            Some(pack_gff_label(&non_ascii))
        );
    }

    #[test]
    fn seed_array_buckets_validates_modes_and_skips_null_objects() {
        let n_tail = TestObjNode {
            stripped_id: 5,
            _pad: 0,
            obj_ptr: 0x5005,
            next: 0,
        };
        let n_zero = TestObjNode {
            stripped_id: 1,
            _pad: 0,
            obj_ptr: 0, // zero pointer must be skipped while chain continues to n_tail
            next: (&raw const n_tail).expose_provenance(),
        };

        // Server mode: allocated_buckets == array_size (4)
        let mut srv_buckets = [0usize; 4];
        srv_buckets[1] = (&raw const n_zero).expose_provenance();
        let srv_addr = srv_buckets.as_ptr().expose_provenance();
        let tbl = unsafe { seed_array_buckets_raw(srv_addr, 4, 4) }.expect("valid server mode");
        assert_eq!(tbl.get(1), None);
        assert_eq!(tbl.get(5), Some(0x5005));
        assert_eq!(tbl.live_count(), 1);

        // Invalid bucket counts and null/zero inputs are rejected without dereferencing.
        assert!(unsafe { seed_array_buckets_raw(0, 4, 4) }.is_err());
        assert!(unsafe { seed_array_buckets_raw(srv_addr, 0, 4) }.is_err());
        assert!(unsafe { seed_array_buckets_raw(srv_addr, 4, 0) }.is_err());
        assert!(unsafe { seed_array_buckets_raw(srv_addr, 4, 2) }.is_err());
        assert!(unsafe { seed_array_buckets_raw(srv_addr, 4, 5) }.is_err());
        assert!(unsafe { seed_array_buckets_raw(srv_addr, 4, 12) }.is_err());
        assert!(unsafe { seed_array_buckets_raw(srv_addr, (MAX_SEED_BUCKETS as u32) + 1, (MAX_SEED_BUCKETS as u32) + 1) }.is_err());
    }

    #[test]
    fn obj_cache_state_tracks_nested_destruction_and_address_reuse() {
        let mut st = ObjCacheState::new();
        let arr = 0xAA00usize;
        st.on_construct(arr);
        st.reg.get_mut(arr).unwrap().insert(42, 0x1111);
        assert!(!st.is_destroying(arr));
        assert_eq!(st.reg.get(arr).and_then(|t| t.get(42)), Some(0x1111));

        // Entering destructor immediately evicts the mirror and sets destroying flag.
        st.begin_destroy(arr);
        assert!(st.is_destroying(arr));
        assert!(st.reg.get(arr).is_none());

        // Nested destroy increments depth and keeps destroying until outermost exits.
        st.begin_destroy(arr);
        st.end_destroy(arr);
        assert!(st.is_destroying(arr));
        st.end_destroy(arr);
        assert!(!st.is_destroying(arr));

        // Constructing at the same address resets state cleanly.
        st.begin_destroy(arr);
        st.on_construct(arr);
        assert!(!st.is_destroying(arr));
        assert_eq!(st.reg.get(arr).map(|t| t.live_count()), Some(0));
    }

    #[test]
    fn gff_single_field_empty_oob_and_dirty_label_padding_parity() {
        // Two labels: index 0 is clean "Tag" zero-padded; index 1 has non-zero bytes after NUL.
        let mut labels = vec![0u8; 2 * GFF_LABEL_BYTES];
        labels[..3].copy_from_slice(b"Tag");
        labels[GFF_LABEL_BYTES..GFF_LABEL_BYTES + 3].copy_from_slice(b"Tag");
        labels[GFF_LABEL_BYTES + 4] = b'X';

        // Fields: field 0 -> label 0, field 1 -> label 1, field 2 -> OOB label 99.
        let mut fields = vec![0u8; 3 * 12];
        fields[4..8].copy_from_slice(&0u32.to_le_bytes());
        fields[12 + 4..12 + 8].copy_from_slice(&1u32.to_le_bytes());
        fields[24 + 4..24 + 8].copy_from_slice(&99u32.to_le_bytes());

        let (tag_lo, tag_hi) = pack_gff_label(b"Tag");

        // field_count == 0 -> GFF_NOT_FOUND
        assert_eq!(
            unsafe {
                gff_scan_struct_inline(
                    fields.as_ptr(),
                    labels.as_ptr(),
                    core::ptr::null(),
                    3,
                    2,
                    0,
                    0,
                    0,
                    tag_lo,
                    tag_hi,
                )
            },
            GFF_NOT_FOUND
        );

        // field_count == 1 uses data_or_offset directly as field_idx (field_indices may be null).
        assert_eq!(
            unsafe {
                gff_scan_struct_inline(
                    fields.as_ptr(),
                    labels.as_ptr(),
                    core::ptr::null(),
                    3,
                    2,
                    0,
                    0,
                    1,
                    tag_lo,
                    tag_hi,
                )
            },
            0
        );
        // Dirty non-zero padding in label 1 does NOT match zero-padded query "Tag" (exact 16-byte compare).
        assert_eq!(
            unsafe {
                gff_scan_struct_inline(
                    fields.as_ptr(),
                    labels.as_ptr(),
                    core::ptr::null(),
                    3,
                    2,
                    0,
                    1,
                    1,
                    tag_lo,
                    tag_hi,
                )
            },
            GFF_NOT_FOUND
        );
        // OOB field_idx or OOB label_idx in single-field struct returns GFF_NOT_FOUND safely.
        assert_eq!(
            unsafe {
                gff_scan_struct_inline(
                    fields.as_ptr(),
                    labels.as_ptr(),
                    core::ptr::null(),
                    3,
                    2,
                    0,
                    9,
                    1,
                    tag_lo,
                    tag_hi,
                )
            },
            GFF_NOT_FOUND
        );
        assert_eq!(
            unsafe {
                gff_scan_struct_inline(
                    fields.as_ptr(),
                    labels.as_ptr(),
                    core::ptr::null(),
                    3,
                    2,
                    0,
                    2,
                    1,
                    tag_lo,
                    tag_hi,
                )
            },
            GFF_NOT_FOUND
        );

        // Multi-field struct with an OOB label at slot 0 stops scan before reaching valid slot 1
        // identically in both inline scan and index builder.
        let mut field_indices = vec![0u8; 2 * 4];
        field_indices[0..4].copy_from_slice(&2u32.to_le_bytes()); // field 2 -> label 99 (OOB)
        field_indices[4..8].copy_from_slice(&0u32.to_le_bytes()); // field 0 -> label 0 ("Tag")

        let inline_res = unsafe {
            gff_scan_struct_inline(
                fields.as_ptr(),
                labels.as_ptr(),
                field_indices.as_ptr(),
                3,
                2,
                field_indices.len() as u32,
                0,
                2,
                tag_lo,
                tag_hi,
            )
        };
        let idx = unsafe {
            gff_build_struct_index(
                fields.as_ptr(),
                labels.as_ptr(),
                field_indices.as_ptr(),
                3,
                2,
                field_indices.len() as u32,
                0,
                2,
                (0, 0),
                usize::MAX,
            )
        }
        .expect("build index");
        assert_eq!(inline_res, GFF_NOT_FOUND);
        assert_eq!(idx.lookup_packed(tag_lo, tag_hi), GFF_NOT_FOUND);
    }
}

#[cfg(test)]
mod host_hook_tests {
    use super::*;
    use alloc::boxed::Box;
    use alloc::vec::Vec;
    use core::cell::UnsafeCell;
    use core::sync::atomic::AtomicUsize;
    use cx_core::framework::knob_store::{KnobScalarKind, encode_bool};
    use cx_core::perf::tlk_fast::{
        STRREF_INVALID, TLK_ENTRY_V30_BYTES, TLK_FLAG_SOUND, TLK_FLAG_SOUND_LENGTH, TLK_FLAG_TEXT,
    };

    static TEST_SERIAL: SpinMutex<()> = SpinMutex::new(());

    struct PerfTablesTestGuard {
        _lock: crate::platform::sync::SpinGuard<'static, ()>,
    }

    impl PerfTablesTestGuard {
        fn new() -> Self {
            let lock = TEST_SERIAL.lock();
            Self::reset_all();
            Self { _lock: lock }
        }

        fn reset_all() {
            TLK_ARMED.store(false, Ordering::Release);
            OBJ_ARMED.store(false, Ordering::Release);
            GFF_ARMED.store(false, Ordering::Release);
            TLK_ENABLED.store(true, Ordering::Release);
            OBJ_ENABLED.store(true, Ordering::Release);
            GFF_ENABLED.store(true, Ordering::Release);
            TLK_HAS_KNOB.store(false, Ordering::Release);
            OBJ_HAS_KNOB.store(false, Ordering::Release);
            GFF_HAS_KNOB.store(false, Ordering::Release);
            K_TLK_ENABLED.clear_cache();
            K_OBJ_ENABLED.clear_cache();
            K_GFF_ENABLED.clear_cache();

            for key in [b"perf.tlk".as_slice(), b"perf.obj_table", b"perf.gff_index"] {
                if let Some(slot) = crate::runtime::knobs::lookup_slot(key) {
                    crate::runtime::knobs::set_live(slot, encode_bool(true));
                }
            }

            for slot in [
                &TLK_FETCH_SLOT,
                &TLK_OPEN_FILE_SLOT,
                &TLK_OPEN_FILE_INT_SLOT,
                &TLK_OPEN_ALT_SLOT,
                &TLK_CLOSE_FILE_SLOT,
                &TLK_CLOSE_ALT_SLOT,
                &TLK_RELOAD_SLOT,
                &TLK_SET_OVERRIDE_SLOT,
                &TLK_CLEAR_OVERRIDES_SLOT,
                &TLK_DTOR_SLOT,
                &FN_EXO_STRING_INIT,
                &FN_TLK_PARSE_STR,
                &FN_EXO_FILE_GET_SIZE,
                &FN_EXO_FILE_SEEK_BEG,
                &FN_EXO_FILE_READ,
                &OBJ_GET_SLOT,
                &OBJ_ADD_INT_SLOT,
                &OBJ_ADD_EXT_SLOT,
                &OBJ_ADD_POS_SLOT,
                &OBJ_ADD_CHAR_POS_SLOT,
                &OBJ_DEL_OUT_SLOT,
                &OBJ_DEL_ID_SLOT,
                &OBJ_CLEAN_SLOT,
                &OBJ_CTOR_SLOT,
                &OBJ_DTOR_SLOT,
                &GFF_GET_FIELD_SLOT,
                &GFF_RELEASE_SLOT,
                &GFF_FREED_SLOT,
                &GFF_SERVICED_SLOT,
                &GFF_FROM_FILE_SLOT,
                &GFF_FROM_PTR_SLOT,
                &GFF_INIT_WRITE_SLOT,
                &GFF_DTOR_SLOT,
            ] {
                slot.store(core::ptr::null_mut(), Ordering::Release);
            }

            {
                let mut tlk = tlk_state().lock();
                tlk.files.clear();
                tlk.overrides.clear();
            }
            {
                let mut obj = obj_state().lock();
                obj.reg.clear();
                obj.destroying.clear();
                obj.stood_down.clear();
            }
            {
                gff_state().lock().clear();
            }
            stats_reset();
        }
    }

    impl Drop for PerfTablesTestGuard {
        fn drop(&mut self) {
            Self::reset_all();
        }
    }

    /// Miri-clean mock hook chain cell allocated via `Box::into_raw` so moving the guard
    /// never retags the live pointer stored in `target`.
    struct MockHookSlot {
        target: &'static AtomicPtr<c_void>,
        cell: *mut isize,
    }

    impl MockHookSlot {
        fn new(target: &'static AtomicPtr<c_void>, fn_ptr: *const ()) -> Self {
            let cell = Box::into_raw(Box::new(fn_ptr.expose_provenance() as isize));
            target.store(cell.cast::<c_void>(), Ordering::Release);
            Self { target, cell }
        }
    }

    impl Drop for MockHookSlot {
        fn drop(&mut self) {
            self.target.store(core::ptr::null_mut(), Ordering::Release);
            unsafe { drop(Box::from_raw(self.cell)) };
        }
    }

    // ---- Test 1: CGameObjectArray hooks, nested dtor re-entry, and ABA reuse ---------------

    #[repr(C)]
    struct MockObjNode {
        stripped_id: u32,
        _pad: u32,
        obj_ptr: usize,
        next: usize,
    }

    #[repr(C)]
    struct MockObjArray {
        buckets: isize,
        array_size: u32,
        allocated_buckets: u32,
    }

    const MOCK_OBJ_OFF: ObjArrayOffsets = ObjArrayOffsets {
        buckets: core::mem::offset_of!(MockObjArray, buckets),
        array_size: core::mem::offset_of!(MockObjArray, array_size),
        allocated_buckets: core::mem::offset_of!(MockObjArray, allocated_buckets),
    };

    const MOCK_OBJ_FALLBACK_PTR: isize = 0x5A5A_1234;

    static OBJ_GET_ORIG_CALLS: AtomicUsize = AtomicUsize::new(0);
    static OBJ_DTOR_ORIG_CALLS: AtomicUsize = AtomicUsize::new(0);
    static OBJ_DTOR_NESTED_GET_OK: AtomicBool = AtomicBool::new(false);

    unsafe extern "C" fn mock_obj_get(
        _self_ptr: isize,
        _id: u32,
        out_ptr: *mut isize,
    ) -> u8 {
        OBJ_GET_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        if !out_ptr.is_null() {
            unsafe { core::ptr::write_unaligned(out_ptr, MOCK_OBJ_FALLBACK_PTR) };
        }
        OBJ_ARRAY_SUCCESS
    }

    unsafe extern "C" fn mock_obj_add_int(
        _self_ptr: isize,
        id_ptr: *mut u32,
        _obj_ptr: isize,
        _is_char: i32,
    ) -> u8 {
        if !id_ptr.is_null() {
            unsafe { core::ptr::write_unaligned(id_ptr, 0x0000_002A) };
        }
        OBJ_ARRAY_SUCCESS
    }

    unsafe extern "C" fn mock_obj_add_pos(_self_ptr: isize, _id: u32, _obj_ptr: isize) -> u8 {
        OBJ_ARRAY_SUCCESS
    }

    unsafe extern "C" fn mock_obj_del_out(
        _self_ptr: isize,
        _id: u32,
        out_ptr: *mut isize,
    ) -> u8 {
        if !out_ptr.is_null() {
            unsafe { core::ptr::write_unaligned(out_ptr, 0x1003) };
        }
        OBJ_ARRAY_SUCCESS
    }

    /// Status the mock `Delete(id)` returns, distinct from both engine codes.
    const MOCK_OBJ_DEL_ID_RET: u8 = 0x5C;

    unsafe extern "C" fn mock_obj_del_id(_self_ptr: isize, _id: u32) -> u8 {
        MOCK_OBJ_DEL_ID_RET
    }

    unsafe extern "C" fn mock_obj_ctor(self_ptr: isize, _client_mode: i32) -> isize {
        self_ptr
    }

    unsafe extern "C" fn mock_obj_dtor(self_ptr: isize) {
        let prev = OBJ_DTOR_ORIG_CALLS.fetch_add(1, Ordering::AcqRel);
        if prev == 0 && OBJ_ARMED.load(Ordering::Acquire) {
            // Re-enter dtor (depth 1 -> 2 -> 1) and verify GetGameObject bypasses the mirror
            // while destroying > 0 without re-seeding.
            unsafe { on_obj_array_dtor(self_ptr) };

            let mut out = 0isize;
            let rc = unsafe {
                obj_array_get_dispatch(self_ptr, 0x2A, &raw mut out, Some(&MOCK_OBJ_OFF))
            };
            let ok = rc == OBJ_ARRAY_SUCCESS
                && out == MOCK_OBJ_FALLBACK_PTR
                && obj_state().lock().is_destroying(self_ptr as usize)
                && obj_state().lock().reg.get(self_ptr as usize).is_none();
            OBJ_DTOR_NESTED_GET_OK.store(ok, Ordering::Release);
        } else if prev == 1 && OBJ_ARMED.load(Ordering::Acquire) {
            // At depth == 2, GetGameObject must also bypass directly to mock_obj_get.
            let mut out = 0isize;
            let rc = unsafe {
                obj_array_get_dispatch(self_ptr, 0x2A, &raw mut out, Some(&MOCK_OBJ_OFF))
            };
            assert_eq!(rc, OBJ_ARRAY_SUCCESS);
            assert_eq!(out, MOCK_OBJ_FALLBACK_PTR);
        }
    }

    #[test]
    fn obj_array_hooks_seed_add_get_delete_and_nested_dtor() {
        let _guard = PerfTablesTestGuard::new();
        OBJ_GET_ORIG_CALLS.store(0, Ordering::Release);
        OBJ_DTOR_ORIG_CALLS.store(0, Ordering::Release);
        OBJ_DTOR_NESTED_GET_OK.store(false, Ordering::Release);

        let _s_get = MockHookSlot::new(&OBJ_GET_SLOT, mock_obj_get as *const ());
        let _s_add = MockHookSlot::new(&OBJ_ADD_INT_SLOT, mock_obj_add_int as *const ());
        let _s_pos = MockHookSlot::new(&OBJ_ADD_POS_SLOT, mock_obj_add_pos as *const ());
        let _s_del = MockHookSlot::new(&OBJ_DEL_OUT_SLOT, mock_obj_del_out as *const ());
        let _s_did = MockHookSlot::new(&OBJ_DEL_ID_SLOT, mock_obj_del_id as *const ());
        let _s_ctr = MockHookSlot::new(&OBJ_CTOR_SLOT, mock_obj_ctor as *const ());
        let _s_dtr = MockHookSlot::new(&OBJ_DTOR_SLOT, mock_obj_dtor as *const ());

        // Unarmed dtor must forward to orig without inserting into `destroying`.
        OBJ_ARMED.store(false, Ordering::Release);
        unsafe { on_obj_array_dtor(0x4444) };
        assert_eq!(OBJ_DTOR_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert!(obj_state().lock().destroying.is_empty());

        OBJ_DTOR_ORIG_CALLS.store(0, Ordering::Release);
        OBJ_ARMED.store(true, Ordering::Release);

        let node_srv = MockObjNode {
            stripped_id: 3,
            _pad: 0,
            obj_ptr: 0x1003,
            next: 0,
        };
        let node_cli = MockObjNode {
            stripped_id: 5,
            _pad: 0,
            obj_ptr: 0x2005,
            next: 0,
        };
        let mut buckets = [0usize; 8];
        buckets[3] = (&raw const node_srv).expose_provenance();
        buckets[4 + 1] = (&raw const node_cli).expose_provenance();

        let arr_mem = MockObjArray {
            buckets: buckets.as_ptr().expose_provenance() as isize,
            array_size: 4,
            allocated_buckets: 8,
        };
        let arr_ptr = (&raw const arr_mem).expose_provenance() as isize;

        // First lookup lazily seeds the mirror from synthetic buckets.
        let mut out = 0isize;
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 3, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(out, 0x1003);
        assert_eq!(OBJ_GET_ORIG_CALLS.load(Ordering::Acquire), 0);
        assert_eq!(stats_snapshot().obj_seeds, 1);

        // Client-half ID (bit 31 set) hits the seeded mirror without re-seeding.
        assert_eq!(
            unsafe {
                obj_array_get_dispatch(arr_ptr, CLIENT_BIT | 5, &raw mut out, Some(&MOCK_OBJ_OFF))
            },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(out, 0x2005);
        assert_eq!(stats_snapshot().obj_seeds, 1);
        assert_eq!(stats_snapshot().obj_hits, 2);

        // Missing ID returns BAD_ID and writes 0 to out.
        out = 0x1234;
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 999, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_BAD_ID
        );
        assert_eq!(out, 0);
        assert_eq!(stats_snapshot().obj_misses, 1);

        // AddInternal mirrors newly assigned ID 0x2A; duplicate AddAtPos preserves existing ptr.
        let mut assigned_id = 0u32;
        assert_eq!(
            unsafe { on_obj_array_add_internal(arr_ptr, &raw mut assigned_id, 0x302A, 0) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(assigned_id, 0x2A);
        assert_eq!(
            unsafe { on_obj_array_add_at_pos(arr_ptr, 0x2A, 0x9999) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(
            unsafe { on_obj_array_add_at_pos(arr_ptr, 0x2B, 0x302B) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 0x2A, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(out, 0x302A);
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 0x2B, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(out, 0x302B);

        // Delete (with out) and DeleteId both evict from the mirror.
        let mut deleted = 0isize;
        assert_eq!(
            unsafe { on_obj_array_delete_out(arr_ptr, 3, &raw mut deleted) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(deleted, 0x1003);
        // Delete(id) hands the next handler's status back unchanged.
        assert_eq!(
            unsafe { on_obj_array_delete_id(arr_ptr, 0x2B) },
            MOCK_OBJ_DEL_ID_RET
        );
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 3, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_BAD_ID
        );
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 0x2B, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_BAD_ID
        );

        // Nested dtor keeps `destroying > 0` across inner exit and routes re-entrant Get to orig.
        unsafe { on_obj_array_dtor(arr_ptr) };
        assert_eq!(OBJ_DTOR_ORIG_CALLS.load(Ordering::Acquire), 2);
        assert_eq!(OBJ_GET_ORIG_CALLS.load(Ordering::Acquire), 2);
        assert!(OBJ_DTOR_NESTED_GET_OK.load(Ordering::Acquire));
        assert!(!obj_state().lock().is_destroying(arr_ptr as usize));
        assert!(obj_state().lock().reg.get(arr_ptr as usize).is_none());

        // ABA pointer reuse: constructing a new CGameObjectArray at the same address resets
        // the mirror to empty so old IDs do not bleed through.
        assert_eq!(unsafe { on_obj_array_ctor(arr_ptr, 1) }, arr_ptr);
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 0x2A, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_BAD_ID
        );
        assert_eq!(out, 0);
        assert_eq!(
            unsafe { on_obj_array_add_at_pos(arr_ptr, 0x2A, 0x7777) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 0x2A, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(out, 0x7777);
    }

    // ---- Test 2: CResGFF inline scan -> lazy index promotion, invalidation, & null fallback

    #[repr(C)]
    struct MockResGff {
        header: isize,
        structs: isize,
        fields: isize,
        labels: isize,
        field_indices: isize,
        read_only: i32,
        _pad: i32,
    }

    const MOCK_GFF_OFF: GffOffsets = GffOffsets {
        header: core::mem::offset_of!(MockResGff, header),
        structs: core::mem::offset_of!(MockResGff, structs),
        fields: core::mem::offset_of!(MockResGff, fields),
        labels: core::mem::offset_of!(MockResGff, labels),
        field_indices: core::mem::offset_of!(MockResGff, field_indices),
        read_only: core::mem::offset_of!(MockResGff, read_only),
    };

    const MOCK_GFF_FALLBACK_RET: u32 = 0x7777_0001;

    static GFF_ORIG_CALLS: AtomicUsize = AtomicUsize::new(0);
    static GFF_RELEASE_CALLS: AtomicUsize = AtomicUsize::new(0);
    static GFF_DTOR_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn mock_gff_get_field(
        _self_ptr: isize,
        _struct_ptr: isize,
        _label_ptr: *mut u8,
    ) -> u32 {
        GFF_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        MOCK_GFF_FALLBACK_RET
    }

    unsafe extern "C" fn mock_gff_release(_self_ptr: isize) {
        GFF_RELEASE_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    unsafe extern "C" fn mock_gff_dtor(_self_ptr: isize) {
        GFF_DTOR_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    struct SyntheticGff {
        header: [u8; 56],
        structs: Vec<u8>,
        fields: Vec<u8>,
        labels: Vec<u8>,
        field_indices: Vec<u8>,
    }

    impl SyntheticGff {
        fn build() -> Self {
            // Struct 0: 4 fields (< GFF_INDEX_THRESHOLD && < 16) -> inline scan
            // Struct 1: 20 fields (>= 16) -> promotes to lazy index when read_only != 0
            let total = 24usize;
            let mut header = [0u8; 56];
            header[0x0c..0x10].copy_from_slice(&2u32.to_le_bytes()); // struct_count
            header[0x14..0x18].copy_from_slice(&(total as u32).to_le_bytes()); // total_fields
            header[0x1c..0x20].copy_from_slice(&(total as u32).to_le_bytes()); // total_labels
            header[0x2c..0x30].copy_from_slice(&((total * 4) as u32).to_le_bytes()); // field_indices_bytes

            let mut structs = vec![0u8; 2 * 12];
            // Struct 0: data_or_offset = 0, field_count = 4
            structs[4..8].copy_from_slice(&0u32.to_le_bytes());
            structs[8..12].copy_from_slice(&4u32.to_le_bytes());
            // Struct 1: data_or_offset = 16 bytes (4 * u32), field_count = 20
            structs[12 + 4..12 + 8].copy_from_slice(&16u32.to_le_bytes());
            structs[12 + 8..12 + 12].copy_from_slice(&20u32.to_le_bytes());

            let mut labels = vec![0u8; total * GFF_LABEL_BYTES];
            let mut fields = vec![0u8; total * 12];
            let mut field_indices = vec![0u8; total * 4];

            for i in 0..total {
                let name = if i < 4 {
                    alloc::format!("Small{i}")
                } else {
                    alloc::format!("Big{:02}", i - 4)
                };
                let b = name.as_bytes();
                labels[i * GFF_LABEL_BYTES..i * GFF_LABEL_BYTES + b.len()].copy_from_slice(b);
                fields[i * 12 + 4..i * 12 + 8].copy_from_slice(&(i as u32).to_le_bytes());
                field_indices[i * 4..i * 4 + 4].copy_from_slice(&(i as u32).to_le_bytes());
            }

            Self {
                header,
                structs,
                fields,
                labels,
                field_indices,
            }
        }
    }

    #[test]
    fn gff_hooks_inline_to_index_promotion_and_invalidation() {
        let _guard = PerfTablesTestGuard::new();
        GFF_ORIG_CALLS.store(0, Ordering::Release);
        GFF_RELEASE_CALLS.store(0, Ordering::Release);
        GFF_DTOR_CALLS.store(0, Ordering::Release);

        let _s_get = MockHookSlot::new(&GFF_GET_FIELD_SLOT, mock_gff_get_field as *const ());
        let _s_rel = MockHookSlot::new(&GFF_RELEASE_SLOT, mock_gff_release as *const ());
        let _s_dtr = MockHookSlot::new(&GFF_DTOR_SLOT, mock_gff_dtor as *const ());
        GFF_ARMED.store(true, Ordering::Release);

        let syn = SyntheticGff::build();
        let gff_cell = UnsafeCell::new(MockResGff {
            header: syn.header.as_ptr().expose_provenance() as isize,
            structs: syn.structs.as_ptr().expose_provenance() as isize,
            fields: syn.fields.as_ptr().expose_provenance() as isize,
            labels: syn.labels.as_ptr().expose_provenance() as isize,
            field_indices: syn.field_indices.as_ptr().expose_provenance() as isize,
            read_only: 0,
            _pad: 0,
        });
        let gff_addr = gff_cell.get().expose_provenance();
        let gff_ptr = gff_addr as isize;

        let s0_idx = 0u32;
        let s1_idx = 1u32;
        let s0_ptr = (&raw const s0_idx).expose_provenance() as isize;
        let s1_ptr = (&raw const s1_idx).expose_provenance() as isize;

        // Small struct (4 fields < 16) uses lock-free inline scan.
        let mut lbl_small = *b"Small2\0";
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s0_ptr,
                    lbl_small.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            2
        );
        assert_eq!(stats_snapshot().gff_inline_scans, 1);
        assert_eq!(stats_snapshot().gff_index_builds, 0);

        // Large struct (20 fields >= 16) in mutable write mode (`read_only == 0`) stays inline.
        let mut lbl_big17 = *b"Big17\0";
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s1_ptr,
                    lbl_big17.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            17
        );
        assert_eq!(stats_snapshot().gff_inline_scans, 2);
        assert_eq!(stats_snapshot().gff_index_builds, 0);

        // Switch to read-only: first query builds & caches index, subsequent queries hit cache.
        unsafe { write_at::<i32>(gff_addr, MOCK_GFF_OFF.read_only, 1) };
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s1_ptr,
                    lbl_big17.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            17
        );
        assert_eq!(stats_snapshot().gff_index_builds, 1);
        assert_eq!(stats_snapshot().gff_index_hits, 0);

        let mut lbl_big03 = *b"Big03\0";
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s1_ptr,
                    lbl_big03.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            3
        );
        assert_eq!(stats_snapshot().gff_index_builds, 1);
        assert_eq!(stats_snapshot().gff_index_hits, 1);

        let mut lbl_missing = *b"Missing\0";
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s1_ptr,
                    lbl_missing.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            GFF_NOT_FOUND
        );
        assert_eq!(stats_snapshot().gff_index_hits, 2);

        // ReleaseResource evicts cached index -> next query rebuilds.
        unsafe { on_gff_release_resource(gff_ptr) };
        assert_eq!(GFF_RELEASE_CALLS.load(Ordering::Acquire), 1);
        let mut lbl_big19 = *b"Big19\0";
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s1_ptr,
                    lbl_big19.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            19
        );
        assert_eq!(stats_snapshot().gff_index_builds, 2);

        // Dtor evicts cached index -> next query rebuilds again.
        unsafe { on_gff_dtor(gff_ptr) };
        assert_eq!(GFF_DTOR_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s1_ptr,
                    lbl_big03.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            3
        );
        assert_eq!(stats_snapshot().gff_index_builds, 3);
        assert_eq!(GFF_ORIG_CALLS.load(Ordering::Acquire), 0);

        // Null header/structs/fields must call fallback() instead of silently returning NOT_FOUND.
        let saved_header = syn.header.as_ptr().expose_provenance() as isize;
        let saved_structs = syn.structs.as_ptr().expose_provenance() as isize;
        unsafe { write_at::<isize>(gff_addr, MOCK_GFF_OFF.header, 0) };
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s1_ptr,
                    lbl_big03.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            MOCK_GFF_FALLBACK_RET
        );
        assert_eq!(GFF_ORIG_CALLS.load(Ordering::Acquire), 1);

        unsafe {
            write_at::<isize>(gff_addr, MOCK_GFF_OFF.header, saved_header);
            write_at::<isize>(gff_addr, MOCK_GFF_OFF.structs, 0);
        }
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s1_ptr,
                    lbl_big03.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            MOCK_GFF_FALLBACK_RET
        );
        assert_eq!(GFF_ORIG_CALLS.load(Ordering::Acquire), 2);

        unsafe {
            write_at::<isize>(gff_addr, MOCK_GFF_OFF.structs, saved_structs);
            write_at::<isize>(gff_addr, MOCK_GFF_OFF.fields, 0);
        }
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s1_ptr,
                    lbl_big03.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            MOCK_GFF_FALLBACK_RET
        );
        assert_eq!(GFF_ORIG_CALLS.load(Ordering::Acquire), 3);
        assert_eq!(stats_snapshot().gff_fallbacks, 3);
    }

    // ---- Test 3: TLK unarmed override guard, STRREF_INVALID zeroing, & reload TOCTOU -------

    #[repr(C)]
    struct MockExoString {
        data: isize,
        len: u32,
        _pad: u32,
    }

    #[repr(C)]
    struct MockStrRes {
        text: MockExoString,
        sound_resref: [u8; STR_RES_RESREF_BYTES],
        _pad: [u8; 3],
        sound_length: f32,
    }

    #[repr(C)]
    struct MockTlkTable {
        file_male: isize,
        file_female: isize,
        file_alt_male: isize,
        file_alt_female: isize,
        current_gender: u8,
        _pad: [u8; 7],
    }

    const MOCK_TLK_OFF: TlkOffsets = TlkOffsets {
        file_male: core::mem::offset_of!(MockTlkTable, file_male),
        file_female: core::mem::offset_of!(MockTlkTable, file_female),
        file_alt_male: core::mem::offset_of!(MockTlkTable, file_alt_male),
        file_alt_female: core::mem::offset_of!(MockTlkTable, file_alt_female),
        current_gender: core::mem::offset_of!(MockTlkTable, current_gender),
        str_res_text: core::mem::offset_of!(MockStrRes, text),
        str_res_sound_resref: core::mem::offset_of!(MockStrRes, sound_resref),
        str_res_sound_length: core::mem::offset_of!(MockStrRes, sound_length),
    };

    const MOCK_TLK_FALLBACK_RET: i32 = 99;

    static TLK_FETCH_ORIG_CALLS: AtomicUsize = AtomicUsize::new(0);
    static TLK_SET_OV_ORIG_CALLS: AtomicUsize = AtomicUsize::new(0);
    static EXO_INIT_CALLS: AtomicUsize = AtomicUsize::new(0);
    static EXO_INIT_LAST_LEN: AtomicUsize = AtomicUsize::new(usize::MAX);
    static EXO_INIT_LAST_FIRST: AtomicUsize = AtomicUsize::new(0);
    static MOCK_TLK_FILE_BYTES: LazyGlobal<SpinMutex<Vec<u8>>> = LazyGlobal::new();
    static SIMULATE_RELOAD_DURING_READ: AtomicBool = AtomicBool::new(false);

    fn mock_tlk_bytes() -> &'static SpinMutex<Vec<u8>> {
        MOCK_TLK_FILE_BYTES.get_or_init(|| SpinMutex::new(Vec::new()))
    }

    fn build_single_entry_tlk(text: &[u8], sound: &[u8], sound_len: f32) -> Vec<u8> {
        let entries_offset = (TLK_HEADER_BYTES + TLK_ENTRY_V30_BYTES) as u32;
        let mut raw = vec![0u8; entries_offset as usize + text.len()];
        raw[0..8].copy_from_slice(b"TLK V3.0");
        raw[8..12].copy_from_slice(&0u32.to_le_bytes()); // language_id
        raw[12..16].copy_from_slice(&1u32.to_le_bytes()); // string_count
        raw[16..20].copy_from_slice(&entries_offset.to_le_bytes());

        let e = TLK_HEADER_BYTES;
        let flags = TLK_FLAG_TEXT | TLK_FLAG_SOUND | TLK_FLAG_SOUND_LENGTH;
        raw[e..e + 4].copy_from_slice(&flags.to_le_bytes());
        let sn = sound.len().min(TLK_SOUND_RESREF_BYTES);
        raw[e + 4..e + 4 + sn].copy_from_slice(&sound[..sn]);
        raw[e + 28..e + 32].copy_from_slice(&0u32.to_le_bytes()); // offset_to_string
        raw[e + 32..e + 36].copy_from_slice(&(text.len() as u32).to_le_bytes());
        raw[e + 36..e + 40].copy_from_slice(&sound_len.to_bits().to_le_bytes());
        raw[entries_offset as usize..].copy_from_slice(text);
        raw
    }

    unsafe extern "C" fn mock_tlk_fetch(
        _self_ptr: isize,
        _strref: u32,
        _out_ptr: isize,
        _b_parse: i32,
    ) -> i32 {
        TLK_FETCH_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        MOCK_TLK_FALLBACK_RET
    }

    unsafe extern "C" fn mock_tlk_set_override(_self_ptr: isize, _strref: u32, _text: isize) {
        TLK_SET_OV_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    unsafe extern "C" fn mock_exo_string_init(dst: isize, src: *mut u8, len: u32) {
        EXO_INIT_CALLS.fetch_add(1, Ordering::Relaxed);
        EXO_INIT_LAST_LEN.store(len as usize, Ordering::Release);
        let first = if !src.is_null() && len > 0 {
            unsafe { *src }
        } else {
            0
        };
        EXO_INIT_LAST_FIRST.store(first as usize, Ordering::Release);
        if dst != 0 {
            let p = core::ptr::with_exposed_provenance_mut::<MockExoString>(dst as usize);
            unsafe {
                core::ptr::write_unaligned(
                    p,
                    MockExoString {
                        data: if len == 0 { 0 } else { first as isize },
                        len,
                        _pad: 0,
                    },
                );
            }
        }
    }

    unsafe extern "C" fn mock_exo_file_get_size(_file: isize) -> i32 {
        mock_tlk_bytes().lock().len() as i32
    }

    unsafe extern "C" fn mock_exo_file_seek_beg(_file: isize) -> i32 {
        1
    }

    unsafe extern "C" fn mock_exo_file_read(
        _file: isize,
        dst: *mut c_void,
        elem_size: u32,
        count: u32,
    ) -> u32 {
        let bytes = mock_tlk_bytes().lock().clone();
        let want = (elem_size as usize).saturating_mul(count as usize);
        let n = want.min(bytes.len());
        if !dst.is_null() && n > 0 {
            unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast::<u8>(), n) };
        }
        if SIMULATE_RELOAD_DURING_READ.swap(false, Ordering::AcqRel) {
            // Concurrent reload/close advances TLK_RELOAD_GEN while the disk read is in flight.
            unsafe { on_tlk_reload(0) };
        }
        n as u32
    }

    #[test]
    fn tlk_override_unarmed_guard_and_strref_invalid_zeroes_sound_length() {
        let _guard = PerfTablesTestGuard::new();
        TLK_FETCH_ORIG_CALLS.store(0, Ordering::Release);
        TLK_SET_OV_ORIG_CALLS.store(0, Ordering::Release);
        EXO_INIT_CALLS.store(0, Ordering::Release);
        EXO_INIT_LAST_LEN.store(usize::MAX, Ordering::Release);
        EXO_INIT_LAST_FIRST.store(0, Ordering::Release);
        SIMULATE_RELOAD_DURING_READ.store(false, Ordering::Release);

        let _s_fetch = MockHookSlot::new(&TLK_FETCH_SLOT, mock_tlk_fetch as *const ());
        let _s_ov = MockHookSlot::new(&TLK_SET_OVERRIDE_SLOT, mock_tlk_set_override as *const ());
        FN_EXO_STRING_INIT.store(
            (mock_exo_string_init as *const c_void).cast_mut(),
            Ordering::Release,
        );
        FN_EXO_FILE_GET_SIZE.store(
            (mock_exo_file_get_size as *const c_void).cast_mut(),
            Ordering::Release,
        );
        FN_EXO_FILE_SEEK_BEG.store(
            (mock_exo_file_seek_beg as *const c_void).cast_mut(),
            Ordering::Release,
        );
        FN_EXO_FILE_READ.store(
            (mock_exo_file_read as *const c_void).cast_mut(),
            Ordering::Release,
        );

        let non_empty_exo = MockExoString {
            data: 0x1234,
            len: 5,
            _pad: 0,
        };
        let empty_exo = MockExoString {
            data: 0,
            len: 0,
            _pad: 0,
        };
        let non_empty_ptr = (&raw const non_empty_exo).expose_provenance() as isize;
        let empty_ptr = (&raw const empty_exo).expose_provenance() as isize;

        // When TLK is unarmed, SetOverride must forward to orig and NOT populate `overrides`.
        TLK_ARMED.store(false, Ordering::Release);
        unsafe { on_tlk_set_override(0x7000, 123, non_empty_ptr) };
        assert_eq!(TLK_SET_OV_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert!(tlk_state().lock().overrides.is_empty());

        // When TLK is armed, non-empty SetOverride records and empty SetOverride clears.
        TLK_ARMED.store(true, Ordering::Release);
        unsafe { on_tlk_set_override(0x7000, 123, non_empty_ptr) };
        assert!(tlk_state().lock().has_override(0x7000, 123));
        unsafe { on_tlk_set_override(0x7000, 123, empty_ptr) };
        assert!(!tlk_state().lock().has_override(0x7000, 123));

        // STRREF_INVALID must zero sound_length, all 17 bytes of sound_resref, and text.
        let fake_file_sentinel: u64 = 0x1111;
        let file_ptr = (&raw const fake_file_sentinel).expose_provenance() as isize;
        let tbl = MockTlkTable {
            file_male: file_ptr,
            file_female: 0,
            file_alt_male: 0,
            file_alt_female: 0,
            current_gender: GENDER_MALE,
            _pad: [0; 7],
        };
        let tbl_ptr = (&raw const tbl).expose_provenance() as isize;

        let out_cell = UnsafeCell::new(MockStrRes {
            text: MockExoString {
                data: 0xCAFE,
                len: 42,
                _pad: 0,
            },
            sound_resref: [0xEE; STR_RES_RESREF_BYTES],
            _pad: [0; 3],
            sound_length: 9.75,
        });
        let out_addr = out_cell.get().expose_provenance();
        let out_ptr = out_addr as isize;

        assert_eq!(
            unsafe {
                tlk_fetch_internal_dispatch(tbl_ptr, STRREF_INVALID, out_ptr, 1, Some(&MOCK_TLK_OFF))
            },
            1
        );
        assert_eq!(TLK_FETCH_ORIG_CALLS.load(Ordering::Acquire), 0);
        assert_eq!(EXO_INIT_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(EXO_INIT_LAST_LEN.load(Ordering::Acquire), 0);
        let out_val = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<MockStrRes>(out_addr))
        };
        assert_eq!(out_val.text.len, 0);
        assert!(out_val.sound_resref.iter().all(|&b| b == 0));
        assert_eq!(out_val.sound_length.to_bits(), 0.0f32.to_bits());

        // Reload TOCTOU: if TLK_RELOAD_GEN advances mid-read, the stale image is NOT cached
        // and the lookup falls back cleanly; the next lookup caches and serves the entry.
        *mock_tlk_bytes().lock() = build_single_entry_tlk(b"Hello", b"vo_hi", 2.25);
        SIMULATE_RELOAD_DURING_READ.store(true, Ordering::Release);
        assert_eq!(
            unsafe { tlk_fetch_internal_dispatch(tbl_ptr, 0, out_ptr, 0, Some(&MOCK_TLK_OFF)) },
            MOCK_TLK_FALLBACK_RET
        );
        assert_eq!(TLK_FETCH_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert!(tlk_state().lock().files.is_empty());

        // Clean read populates cache and serves entry 0 without calling fallback.
        assert_eq!(
            unsafe { tlk_fetch_internal_dispatch(tbl_ptr, 0, out_ptr, 0, Some(&MOCK_TLK_OFF)) },
            1
        );
        assert_eq!(TLK_FETCH_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(tlk_state().lock().files.len(), 1);
        assert_eq!(EXO_INIT_LAST_LEN.load(Ordering::Acquire), 5);
        assert_eq!(EXO_INIT_LAST_FIRST.load(Ordering::Acquire), b'H' as usize);
        let out_after = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<MockStrRes>(out_addr))
        };
        assert_eq!(&out_after.sound_resref[..6], b"vo_hi\0");
        assert_eq!(out_after.sound_length.to_bits(), 2.25f32.to_bits());
    }

    // ---- Test 4: Late knob registration, refresh_knob_bindings, & live true/false/true -----

    #[test]
    fn perf_tables_late_knob_registration_and_toggle() {
        let _guard = PerfTablesTestGuard::new();
        TLK_FETCH_ORIG_CALLS.store(0, Ordering::Release);
        OBJ_GET_ORIG_CALLS.store(0, Ordering::Release);
        GFF_ORIG_CALLS.store(0, Ordering::Release);

        let _s_tlk = MockHookSlot::new(&TLK_FETCH_SLOT, mock_tlk_fetch as *const ());
        let _s_obj = MockHookSlot::new(&OBJ_GET_SLOT, mock_obj_get as *const ());
        let _s_gff = MockHookSlot::new(&GFF_GET_FIELD_SLOT, mock_gff_get_field as *const ());
        FN_EXO_STRING_INIT.store(
            (mock_exo_string_init as *const c_void).cast_mut(),
            Ordering::Release,
        );

        TLK_ARMED.store(true, Ordering::Release);
        OBJ_ARMED.store(true, Ordering::Release);
        GFF_ARMED.store(true, Ordering::Release);

        // Before binding/refresh, *_HAS_KNOB are false and all three armed paths default active.
        assert!(!TLK_HAS_KNOB.load(Ordering::Acquire));
        assert!(!OBJ_HAS_KNOB.load(Ordering::Acquire));
        assert!(!GFF_HAS_KNOB.load(Ordering::Acquire));
        assert!(tlk_active() && obj_active() && gff_active());

        // Simulate late C# knob registration and refresh.
        let s_tlk = crate::runtime::knobs::bind(
            b"perf.tlk",
            KnobScalarKind::Bool,
            encode_bool(true),
            encode_bool(true),
        )
        .expect("bind perf.tlk");
        let s_obj = crate::runtime::knobs::bind(
            b"perf.obj_table",
            KnobScalarKind::Bool,
            encode_bool(true),
            encode_bool(true),
        )
        .expect("bind perf.obj_table");
        let s_gff = crate::runtime::knobs::bind(
            b"perf.gff_index",
            KnobScalarKind::Bool,
            encode_bool(true),
            encode_bool(true),
        )
        .expect("bind perf.gff_index");

        refresh_knob_bindings();
        assert!(TLK_HAS_KNOB.load(Ordering::Acquire));
        assert!(OBJ_HAS_KNOB.load(Ordering::Acquire));
        assert!(GFF_HAS_KNOB.load(Ordering::Acquire));

        // Minimal synthetic fixtures for all three dispatches.
        let tlk_tbl = MockTlkTable {
            file_male: 0,
            file_female: 0,
            file_alt_male: 0,
            file_alt_female: 0,
            current_gender: GENDER_MALE,
            _pad: [0; 7],
        };
        let tlk_tbl_ptr = (&raw const tlk_tbl).expose_provenance() as isize;
        let tlk_out = UnsafeCell::new(MockStrRes {
            text: MockExoString {
                data: 0,
                len: 0,
                _pad: 0,
            },
            sound_resref: [0; STR_RES_RESREF_BYTES],
            _pad: [0; 3],
            sound_length: 1.0,
        });
        let tlk_out_ptr = tlk_out.get().expose_provenance() as isize;

        let obj_arr_ptr = 0x9100isize;
        obj_state()
            .lock()
            .reg
            .get_or_create(obj_arr_ptr as usize)
            .insert(7, 0x7007);

        let syn = SyntheticGff::build();
        let gff_mem = MockResGff {
            header: syn.header.as_ptr().expose_provenance() as isize,
            structs: syn.structs.as_ptr().expose_provenance() as isize,
            fields: syn.fields.as_ptr().expose_provenance() as isize,
            labels: syn.labels.as_ptr().expose_provenance() as isize,
            field_indices: syn.field_indices.as_ptr().expose_provenance() as isize,
            read_only: 1,
            _pad: 0,
        };
        let gff_ptr = (&raw const gff_mem).expose_provenance() as isize;
        let s0_idx = 0u32;
        let s0_ptr = (&raw const s0_idx).expose_provenance() as isize;
        let mut lbl = *b"Small1\0";

        // Phase 1: all knobs = true -> all three hit fast paths (zero orig fallbacks).
        let mut obj_out = 0isize;
        assert_eq!(
            unsafe {
                tlk_fetch_internal_dispatch(
                    tlk_tbl_ptr,
                    STRREF_INVALID,
                    tlk_out_ptr,
                    0,
                    Some(&MOCK_TLK_OFF),
                )
            },
            1
        );
        assert_eq!(
            unsafe { obj_array_get_dispatch(obj_arr_ptr, 7, &raw mut obj_out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(obj_out, 0x7007);
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s0_ptr,
                    lbl.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            1
        );
        assert_eq!(TLK_FETCH_ORIG_CALLS.load(Ordering::Acquire), 0);
        assert_eq!(OBJ_GET_ORIG_CALLS.load(Ordering::Acquire), 0);
        assert_eq!(GFF_ORIG_CALLS.load(Ordering::Acquire), 0);

        // Phase 2: flip all three knobs to false -> all three forward directly to trampolines.
        assert!(crate::runtime::knobs::set_live(s_tlk, encode_bool(false)));
        assert!(crate::runtime::knobs::set_live(s_obj, encode_bool(false)));
        assert!(crate::runtime::knobs::set_live(s_gff, encode_bool(false)));
        assert!(!tlk_active() && !obj_active() && !gff_active());

        assert_eq!(
            unsafe {
                tlk_fetch_internal_dispatch(
                    tlk_tbl_ptr,
                    STRREF_INVALID,
                    tlk_out_ptr,
                    0,
                    Some(&MOCK_TLK_OFF),
                )
            },
            MOCK_TLK_FALLBACK_RET
        );
        assert_eq!(
            unsafe { obj_array_get_dispatch(obj_arr_ptr, 7, &raw mut obj_out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(obj_out, MOCK_OBJ_FALLBACK_PTR);
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s0_ptr,
                    lbl.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            MOCK_GFF_FALLBACK_RET
        );
        assert_eq!(TLK_FETCH_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(OBJ_GET_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(GFF_ORIG_CALLS.load(Ordering::Acquire), 1);

        // Phase 3: flip all three knobs back to true -> fast paths resume immediately.
        assert!(crate::runtime::knobs::set_live(s_tlk, encode_bool(true)));
        assert!(crate::runtime::knobs::set_live(s_obj, encode_bool(true)));
        assert!(crate::runtime::knobs::set_live(s_gff, encode_bool(true)));
        assert!(tlk_active() && obj_active() && gff_active());

        assert_eq!(
            unsafe {
                tlk_fetch_internal_dispatch(
                    tlk_tbl_ptr,
                    STRREF_INVALID,
                    tlk_out_ptr,
                    0,
                    Some(&MOCK_TLK_OFF),
                )
            },
            1
        );
        assert_eq!(
            unsafe { obj_array_get_dispatch(obj_arr_ptr, 7, &raw mut obj_out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(obj_out, 0x7007);
        assert_eq!(
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s0_ptr,
                    lbl.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            },
            1
        );
        assert_eq!(TLK_FETCH_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(OBJ_GET_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(GFF_ORIG_CALLS.load(Ordering::Acquire), 1);
    }

    // ---- Security bounds: mirror page cap, GFF index build budget, TLK buffer cap ---------

    #[test]
    fn obj_mirror_churn_keeps_one_leaf_page_with_knob_off() {
        let _guard = PerfTablesTestGuard::new();
        let _s_pos = MockHookSlot::new(&OBJ_ADD_POS_SLOT, mock_obj_add_pos as *const ());
        let _s_del = MockHookSlot::new(&OBJ_DEL_OUT_SLOT, mock_obj_del_out as *const ());
        let _s_did = MockHookSlot::new(&OBJ_DEL_ID_SLOT, mock_obj_del_id as *const ());
        let _s_ctr = MockHookSlot::new(&OBJ_CTOR_SLOT, mock_obj_ctor as *const ());
        OBJ_ARMED.store(true, Ordering::Release);
        // The add/delete hooks mirror while `perf.obj_table` is off; the bound holds there too.
        OBJ_ENABLED.store(false, Ordering::Release);

        let arr_ptr = 0x00C0_FFEE_0000isize;
        assert_eq!(unsafe { on_obj_array_ctor(arr_ptr, 1) }, arr_ptr);
        assert_eq!(
            unsafe { on_obj_array_add_at_pos(arr_ptr, 1, 0xBEEF) },
            OBJ_ARRAY_SUCCESS
        );

        let pages = if cfg!(miri) { 24u32 } else { 5000u32 };
        let mut deleted = 0isize;
        for page in 1..=pages {
            let id = (page << 12) | 7;
            assert_eq!(
                unsafe { on_obj_array_add_at_pos(arr_ptr, id, 0x10_0000 + page as isize) },
                OBJ_ARRAY_SUCCESS
            );
            if page % 2 == 0 {
                unsafe { on_obj_array_delete_id(arr_ptr, id) };
            } else {
                unsafe { on_obj_array_delete_out(arr_ptr, id, &raw mut deleted) };
            }
            let st = obj_state().lock();
            assert_eq!(st.reg.get(arr_ptr as usize).map(|t| t.alloc_pages()), Some(1));
        }
        let st = obj_state().lock();
        let tbl = st.reg.get(arr_ptr as usize).expect("mirror kept");
        assert_eq!(tbl.live_count(), 1);
        assert_eq!(tbl.get(1), Some(0xBEEF));
        assert!(!st.is_stood_down(arr_ptr as usize));
    }

    #[test]
    #[cfg_attr(miri, ignore = "allocates the full page cap")]
    fn obj_mirror_stands_down_past_page_cap_until_array_is_rebuilt() {
        let _guard = PerfTablesTestGuard::new();
        OBJ_GET_ORIG_CALLS.store(0, Ordering::Release);
        let _s_get = MockHookSlot::new(&OBJ_GET_SLOT, mock_obj_get as *const ());
        let _s_pos = MockHookSlot::new(&OBJ_ADD_POS_SLOT, mock_obj_add_pos as *const ());
        let _s_did = MockHookSlot::new(&OBJ_DEL_ID_SLOT, mock_obj_del_id as *const ());
        let _s_ctr = MockHookSlot::new(&OBJ_CTOR_SLOT, mock_obj_ctor as *const ());
        OBJ_ARMED.store(true, Ordering::Release);

        // No bucket array: a lookup that reaches the seeder finds nothing to walk.
        let arr_mem = MockObjArray {
            buckets: 0,
            array_size: 0,
            allocated_buckets: 0,
        };
        let arr_ptr = (&raw const arr_mem).expose_provenance() as isize;
        assert_eq!(unsafe { on_obj_array_ctor(arr_ptr, 1) }, arr_ptr);

        // One live object per leaf page, up to the cap: still mirrored.
        for page in 0..OBJ_MIRROR_MAX_PAGES as u32 {
            assert_eq!(
                unsafe { on_obj_array_add_at_pos(arr_ptr, page << 12, 0x1000 + page as isize) },
                OBJ_ARRAY_SUCCESS
            );
        }
        assert_eq!(
            obj_state().lock().reg.get(arr_ptr as usize).map(|t| t.alloc_pages()),
            Some(OBJ_MIRROR_MAX_PAGES)
        );
        let mut out = 0isize;
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 5 << 12, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(out, 0x1005);
        assert_eq!(OBJ_GET_ORIG_CALLS.load(Ordering::Acquire), 0);

        // The next page drops the mirror; lookups, adds and deletes go to stock from here on.
        let over = (OBJ_MIRROR_MAX_PAGES as u32) << 12;
        assert_eq!(
            unsafe { on_obj_array_add_at_pos(arr_ptr, over, 0x9000) },
            OBJ_ARRAY_SUCCESS
        );
        {
            let st = obj_state().lock();
            assert!(st.reg.get(arr_ptr as usize).is_none());
            assert!(st.is_stood_down(arr_ptr as usize));
        }
        assert_eq!(
            unsafe { obj_array_get_dispatch(arr_ptr, 5 << 12, &raw mut out, Some(&MOCK_OBJ_OFF)) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(out, MOCK_OBJ_FALLBACK_PTR);
        assert_eq!(OBJ_GET_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(stats_snapshot().obj_seeds, 0);
        assert_eq!(
            unsafe { on_obj_array_add_at_pos(arr_ptr, 3, 0x9003) },
            OBJ_ARRAY_SUCCESS
        );
        assert_eq!(
            unsafe { on_obj_array_delete_id(arr_ptr, over) },
            MOCK_OBJ_DEL_ID_RET
        );
        assert!(obj_state().lock().reg.get(arr_ptr as usize).is_none());

        // Clean forgets the mark; a fresh array at the address is mirrored again.
        unsafe { on_obj_array_clean(arr_ptr, 0) };
        assert!(!obj_state().lock().is_stood_down(arr_ptr as usize));
        obj_state().lock().stand_down(arr_ptr as usize);
        assert_eq!(unsafe { on_obj_array_ctor(arr_ptr, 1) }, arr_ptr);
        let st = obj_state().lock();
        assert!(!st.is_stood_down(arr_ptr as usize));
        assert_eq!(st.reg.get(arr_ptr as usize).map(|t| t.alloc_pages()), Some(0));
    }

    #[test]
    #[cfg_attr(miri, ignore = "allocates the full page cap")]
    fn obj_seed_over_page_cap_stands_array_down() {
        let _guard = PerfTablesTestGuard::new();
        OBJ_GET_ORIG_CALLS.store(0, Ordering::Release);
        let _s_get = MockHookSlot::new(&OBJ_GET_SLOT, mock_obj_get as *const ());
        OBJ_ARMED.store(true, Ordering::Release);

        // One chain of live objects, each on its own leaf page, one page past the cap.
        let n = OBJ_MIRROR_MAX_PAGES + 1;
        let mut nodes: Vec<MockObjNode> = (0..n)
            .map(|i| MockObjNode {
                stripped_id: (i as u32) << 12,
                _pad: 0,
                obj_ptr: 0x1000 + i,
                next: 0,
            })
            .collect();
        let base = nodes.as_mut_ptr();
        for i in 0..n - 1 {
            unsafe { (*base.add(i)).next = base.add(i + 1).expose_provenance() };
        }
        let mut buckets = [0usize; 4];
        buckets[0] = base.expose_provenance();
        let buckets_addr = buckets.as_ptr().expose_provenance();

        assert_eq!(
            unsafe { seed_array_buckets_raw(buckets_addr, 4, 4) }.err(),
            Some(ObjSeedError::TooLarge)
        );
        assert_eq!(
            unsafe { seed_array_buckets_raw(0, 4, 4) }.err(),
            Some(ObjSeedError::NotReady)
        );

        let arr_mem = MockObjArray {
            buckets: buckets_addr as isize,
            array_size: 4,
            allocated_buckets: 4,
        };
        let arr_ptr = (&raw const arr_mem).expose_provenance() as isize;
        let mut out = 0isize;
        for calls in 1..=2 {
            assert_eq!(
                unsafe { obj_array_get_dispatch(arr_ptr, 0, &raw mut out, Some(&MOCK_OBJ_OFF)) },
                OBJ_ARRAY_SUCCESS
            );
            assert_eq!(out, MOCK_OBJ_FALLBACK_PTR);
            assert_eq!(OBJ_GET_ORIG_CALLS.load(Ordering::Acquire), calls);
            let st = obj_state().lock();
            assert!(st.is_stood_down(arr_ptr as usize));
            assert!(st.reg.get(arr_ptr as usize).is_none());
        }
        assert_eq!(stats_snapshot().obj_seeds, 0);
    }

    /// A read-only GFF with one struct whose fields carry the given raw 16-byte labels.
    struct RawLabelGff {
        header: [u8; 56],
        structs: Vec<u8>,
        fields: Vec<u8>,
        labels: Vec<u8>,
        field_indices: Vec<u8>,
    }

    impl RawLabelGff {
        fn build(raw_labels: &[[u8; GFF_LABEL_BYTES]]) -> Self {
            let n = raw_labels.len();
            let mut header = [0u8; 56];
            header[0x0c..0x10].copy_from_slice(&1u32.to_le_bytes());
            header[0x14..0x18].copy_from_slice(&(n as u32).to_le_bytes());
            header[0x1c..0x20].copy_from_slice(&(n as u32).to_le_bytes());
            header[0x2c..0x30].copy_from_slice(&((n * 4) as u32).to_le_bytes());
            let mut structs = vec![0u8; 12];
            structs[8..12].copy_from_slice(&(n as u32).to_le_bytes());
            let mut labels = vec![0u8; n * GFF_LABEL_BYTES];
            let mut fields = vec![0u8; n * 12];
            let mut field_indices = vec![0u8; n * 4];
            for (i, raw) in raw_labels.iter().enumerate() {
                labels[i * GFF_LABEL_BYTES..(i + 1) * GFF_LABEL_BYTES].copy_from_slice(raw);
                fields[i * 12 + 4..i * 12 + 8].copy_from_slice(&(i as u32).to_le_bytes());
                field_indices[i * 4..i * 4 + 4].copy_from_slice(&(i as u32).to_le_bytes());
            }
            Self {
                header,
                structs,
                fields,
                labels,
                field_indices,
            }
        }

        unsafe fn build_index(&self, seed: (u64, u64), probe_budget: usize) -> Option<GffLabelIndex> {
            let n = (self.fields.len() / 12) as u32;
            unsafe {
                gff_build_struct_index(
                    self.fields.as_ptr(),
                    self.labels.as_ptr(),
                    self.field_indices.as_ptr(),
                    n,
                    n,
                    self.field_indices.len() as u32,
                    0,
                    n,
                    seed,
                    probe_budget,
                )
            }
        }

        unsafe fn inline_scan(&self, lo: u64, hi: u64) -> u32 {
            let n = (self.fields.len() / 12) as u32;
            unsafe {
                gff_scan_struct_inline(
                    self.fields.as_ptr(),
                    self.labels.as_ptr(),
                    self.field_indices.as_ptr(),
                    n,
                    n,
                    self.field_indices.len() as u32,
                    0,
                    n,
                    lo,
                    hi,
                )
            }
        }
    }

    /// `n` distinct raw labels that all land in hash slot 0 of an `n`-field index under `seed`.
    fn colliding_raw_labels(seed: (u64, u64), n: usize) -> Vec<[u8; GFF_LABEL_BYTES]> {
        let cap = GffLabelIndex::with_capacity_for(n as u32).expect("capacity").cap;
        let mut out = Vec::new();
        let mut key_lo = 1u64;
        while out.len() < n {
            if gff_label_hash_slot(key_lo, 0, cap, cap - 1) == 0 {
                // The index stores `raw ^ seed`, so the raw label is `key ^ seed`.
                let mut raw = [0u8; GFF_LABEL_BYTES];
                raw[..8].copy_from_slice(&(key_lo ^ seed.0).to_le_bytes());
                raw[8..].copy_from_slice(&seed.1.to_le_bytes());
                out.push(raw);
            }
            key_lo += 1;
        }
        out
    }

    fn raw_label_pair(raw: &[u8; GFF_LABEL_BYTES]) -> (u64, u64) {
        unsafe { read_raw_label_pair(raw.as_ptr(), 0) }
    }

    #[test]
    fn gff_index_build_abandons_colliding_labels_and_a_secret_seed_spreads_them() {
        const N: usize = 64;
        let known = (0x0123_4567_89AB_CDEF_u64, 0x0F1E_2D3C_4B5A_6978_u64);
        let secret = (0x9E37_79B9_7F4A_7C15_u64, 0xC2B2_AE3D_27D4_EB4F_u64);
        let mut raw = colliding_raw_labels(known, N);
        raw[40] = raw[7]; // duplicate label: the first field wins
        let gff = RawLabelGff::build(&raw);
        let budget = N * GFF_BUILD_PROBES_PER_FIELD;

        // Labels computed against a known seed pile into one probe chain (N^2 / 2 slots).
        assert!(unsafe { gff.build_index(known, budget) }.is_none());
        assert!(unsafe { gff.build_index(known, N * N / 2 - N) }.is_none());

        // Against a seed the label author did not know, the same labels index within budget
        // and answer exactly like the inline scan, duplicates included.
        let spread = unsafe { gff.build_index(secret, budget) }.expect("builds within budget");
        // With no budget the colliding build still completes with the same answers.
        let piled = unsafe { gff.build_index(known, usize::MAX) }.expect("unbounded build");
        for (i, label) in raw.iter().enumerate() {
            let (lo, hi) = raw_label_pair(label);
            let expected = if i == 40 { 7 } else { i as u32 };
            assert_eq!(unsafe { gff.inline_scan(lo, hi) }, expected);
            assert_eq!(spread.lookup_packed(lo ^ secret.0, hi ^ secret.1), expected);
            assert_eq!(piled.lookup_packed(lo ^ known.0, hi ^ known.1), expected);
        }
        let (lo, hi) = pack_gff_label(b"Absent");
        assert_eq!(spread.lookup_packed(lo ^ secret.0, hi ^ secret.1), GFF_NOT_FOUND);
    }

    #[test]
    fn gff_index_build_rejects_span_past_field_indices_table() {
        let raw: Vec<[u8; GFF_LABEL_BYTES]> = (0..16u8).map(|i| [b'A' + i; 16]).collect();
        let gff = RawLabelGff::build(&raw);
        let build = |data_or_offset: u32, field_count: u32, indices_bytes: u32| unsafe {
            gff_build_struct_index(
                gff.fields.as_ptr(),
                gff.labels.as_ptr(),
                gff.field_indices.as_ptr(),
                16,
                16,
                indices_bytes,
                data_or_offset,
                field_count,
                (0, 0),
                usize::MAX,
            )
        };
        assert!(build(0, 16, 64).is_some());
        // A field count the table does not back, an offset past it, and a wrapping offset.
        assert!(build(0, GFF_MAX_INDEX_FIELDS, 64).is_none());
        assert!(build(0, 17, 64).is_none());
        assert!(build(4, 16, 64).is_none());
        assert!(build(u32::MAX - 3, 16, 64).is_none());
    }

    #[test]
    fn gff_label_seed_is_stable_within_the_process() {
        let seed = gff_label_seed();
        assert_eq!(seed, gff_label_seed());
    }

    #[test]
    fn gff_hooks_remember_abandoned_build_and_skip_index_for_invalid_span() {
        let _guard = PerfTablesTestGuard::new();
        GFF_ORIG_CALLS.store(0, Ordering::Release);
        let _s_get = MockHookSlot::new(&GFF_GET_FIELD_SLOT, mock_gff_get_field as *const ());
        GFF_ARMED.store(true, Ordering::Release);

        // 64 labels colliding under this process's seed, with an ordinary label at field 5.
        const N: usize = 64;
        let mut raw = colliding_raw_labels(gff_label_seed(), N);
        raw[5] = [0u8; GFF_LABEL_BYTES];
        raw[5][..3].copy_from_slice(b"Tag");
        let mut syn = RawLabelGff::build(&raw);
        let gff_cell = UnsafeCell::new(MockResGff {
            header: syn.header.as_mut_ptr().expose_provenance() as isize,
            structs: syn.structs.as_ptr().expose_provenance() as isize,
            fields: syn.fields.as_ptr().expose_provenance() as isize,
            labels: syn.labels.as_ptr().expose_provenance() as isize,
            field_indices: syn.field_indices.as_ptr().expose_provenance() as isize,
            read_only: 1,
            _pad: 0,
        });
        let gff_ptr = gff_cell.get().expose_provenance() as isize;
        let s0_idx = 0u32;
        let s0_ptr = (&raw const s0_idx).expose_provenance() as isize;
        let key = GffStructKey {
            gff_ptr: gff_ptr as usize,
            header_ptr: syn.header.as_ptr().expose_provenance(),
            fields_ptr: syn.fields.as_ptr().expose_provenance(),
            labels_ptr: syn.labels.as_ptr().expose_provenance(),
            field_indices_ptr: syn.field_indices.as_ptr().expose_provenance(),
            struct_data_offset: 0,
            field_count: N as u32,
        };
        let query = |label: &[u8]| {
            let mut c_label = label.to_vec();
            c_label.push(0);
            unsafe {
                gff_get_field_by_label_dispatch(
                    gff_ptr,
                    s0_ptr,
                    c_label.as_mut_ptr(),
                    Some(&MOCK_GFF_OFF),
                )
            }
        };

        // The build blows its probe budget: the struct is answered by the inline scan, the
        // refusal is cached, and later lookups do not build again.
        assert_eq!(query(b"Tag"), 5);
        assert_eq!(stats_snapshot().gff_index_builds, 0);
        assert_eq!(stats_snapshot().gff_inline_scans, 1);
        assert_eq!(gff_state().lock().probe(key, 0, 0), GffCacheProbe::Rejected);
        assert_eq!(query(b"Absent"), GFF_NOT_FOUND);
        assert_eq!(query(b"Tag"), 5);
        assert_eq!(stats_snapshot().gff_index_builds, 0);
        assert_eq!(stats_snapshot().gff_inline_scans, 3);
        assert_eq!(gff_state().lock().len(), 1);

        // A struct whose field-index span overruns the table is scanned inline and never
        // cached or indexed.
        invalidate_gff_ptr(gff_ptr);
        assert!(gff_state().lock().is_empty());
        syn.header[0x2c..0x30].copy_from_slice(&((N as u32) * 4 - 4).to_le_bytes());
        assert_eq!(query(b"Tag"), 5);
        assert_eq!(query(b"Absent"), GFF_NOT_FOUND);
        assert!(gff_state().lock().is_empty());
        assert_eq!(stats_snapshot().gff_index_builds, 0);
        assert_eq!(stats_snapshot().gff_inline_scans, 5);
        assert_eq!(GFF_ORIG_CALLS.load(Ordering::Acquire), 0);
        assert_eq!(stats_snapshot().gff_fallbacks, 0);
    }

    static OVERSIZE_TLK_IO_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn mock_exo_file_get_size_over_cap(_file: isize) -> i32 {
        (TLK_BUFFER_MAX_BYTES + 1) as i32
    }

    unsafe extern "C" fn mock_exo_file_seek_beg_counting(_file: isize) -> i32 {
        OVERSIZE_TLK_IO_CALLS.fetch_add(1, Ordering::Relaxed);
        1
    }

    unsafe extern "C" fn mock_exo_file_read_counting(
        _file: isize,
        _dst: *mut c_void,
        _elem_size: u32,
        _count: u32,
    ) -> u32 {
        OVERSIZE_TLK_IO_CALLS.fetch_add(1, Ordering::Relaxed);
        0
    }

    #[test]
    fn tlk_image_over_buffer_cap_or_unallocatable_stays_on_stock() {
        let _guard = PerfTablesTestGuard::new();
        OVERSIZE_TLK_IO_CALLS.store(0, Ordering::Release);
        FN_EXO_FILE_GET_SIZE.store(
            (mock_exo_file_get_size_over_cap as *const c_void).cast_mut(),
            Ordering::Release,
        );
        FN_EXO_FILE_SEEK_BEG.store(
            (mock_exo_file_seek_beg_counting as *const c_void).cast_mut(),
            Ordering::Release,
        );
        FN_EXO_FILE_READ.store(
            (mock_exo_file_read_counting as *const c_void).cast_mut(),
            Ordering::Release,
        );

        // One byte over the cap: refused before any seek, read or allocation, then cached as
        // unusable so the fetch hook leaves the file to stock.
        assert!(unsafe { get_or_load_tlk_image(0x7711_0000) }.is_none());
        assert_eq!(OVERSIZE_TLK_IO_CALLS.load(Ordering::Acquire), 0);
        assert!(matches!(
            tlk_state().lock().files.get(&0x7711_0000),
            Some(CachedTlkFile::Unusable)
        ));

        // The buffer allocation is fallible: a size no allocator can supply is `None`, not an abort.
        assert!(try_zeroed_bytes(usize::MAX).is_none());
        // Miri treats a request that reaches the allocator and cannot be met as a hard error.
        #[cfg(not(miri))]
        assert!(try_zeroed_bytes(isize::MAX as usize).is_none());
        assert_eq!(try_zeroed_bytes(0).map(|b| b.len()), Some(0));
        let buf = try_zeroed_bytes(4096).expect("small buffer");
        assert_eq!(buf.len(), 4096);
        assert!(buf.iter().all(|&b| b == 0));
    }
}
