//! Pure-Rust surgical client AI leaf optimizations (Linux + Windows).
//!
//! 1. Chains `CNWCCreature::UpdateLookAt` (priority 50, beneath `HeadTrack` at 100) so the local
//!    player and connected players keep vanilla/head-track behavior while NPCs evaluate look-at
//!    using a per-frame [`AreaSpatialCache`] (pre-filtered active talkers and spatial player grid),
//!    an `acos`-free 110-degree forward cone check, deterministic staggered cadence when distant
//!    and unchanged, and no-op clear elision when `Gob::lookAt` is already null.
//! 2. Chains `CClientAIMaster::NoCreaturesOnLine` (priority 60, outside `GhostGuard` at 50) using a
//!    per-frame 2D spatial creature grid (excluding retired-invisible creatures) and exact
//!    isotropic 2D segment-circle queries without slope division or `sqrt`.
//! 3. Chains `CNWCObject::SetWind` (priority 50) with a bounded-probe [`WindStateCache`] keyed by
//!    gob pointer and area epoch, cross-checked against live `Gob` wind fields to elide redundant
//!    virtual calls while remaining safe across gob address reuse and DM pause transitions.
//! 4. Registers a `FrameHost` `Start` callback (and optionally chains `CClientAIMaster::UpdateState`
//!    at priority 50) to advance frame/cache generations and bump the area epoch on area transitions.
//!
//! All hot paths avoid holding any `SpinMutex` across engine calls or hook trampolines.

use alloc::vec::Vec;
use core::ffi::c_void;
use core::mem::align_of;
use core::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, AtomicU32, AtomicU64, Ordering};

use cx_core::perf::client_ai::{
    AreaSpatialCache, CreatureEntry, LOOK_AT_DEFAULT_STRIDE, LOOK_AT_PLAYER_RANGE,
    LOOK_AT_SLOT_COUNT, LOOK_AT_SLOT_NONE, LOOK_AT_TALKER_RANGE, MAX_AREA_OBJECTS,
    MAX_PERCEPTION_SCAN, MAX_PLAYERS_SCAN, NpcLookAtStateTable, OBJECT_INVALID, PerceptionNode,
    PlayerEntry, TalkerEntry, WindStateCache, WindUpdate, canonicalize_wind_intensity,
    clamp_look_at_stride, is_look_at_allowed, is_target_perceived, look_at_slot_is_player,
    select_look_at_slot, should_eval_npc_look_at, slot0_ai_target, within_look_at_cone,
};
use cx_core::camera::ghost_guard::{MAX_AI_LIST_OBJECTS, is_invisible_retired};

use crate::engine::builds::{self, BuildRegistry};
use crate::engine::engine_gen::views::{
    CClientAIMaster, CClientExoApp, CClientExoAppInternal, CNWCArea, CNWCCreature, CNWCModule,
    CNWCObject, CNWCPlayer, Gob,
};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::{HostContext, RustService};
use crate::services::{live_exo_app, live_internal, live_module, read_slot, read_trampoline};
use crate::platform::sync::{LazyGlobal, SpinMutex};

const PHASE_START: usize = 0;
const FRAME_START_PRIORITY: i32 = 10;
const AI_UPDATE_PRIORITY: i32 = 50;
const LOOKAT_CHAIN_PRIORITY: i32 = 50;
const NOLINE_CHAIN_PRIORITY: i32 = 60;
const SETWIND_CHAIN_PRIORITY: i32 = 50;

const OBJECT_TYPE_CREATURE: u8 = 5;
const TILE_METERS: f32 = 10.0;
const NEARBY_PLAYER_WAKE_RADIUS: f32 = 5.5;
const STACK_PERCEPTION_CAP: usize = 64;

const SYM_CREATURE_LOOK_AT: &str = "_ZN12CNWCCreature6LookAtEjf";
const SYM_OBJ_SET_WIND: &str = "_ZN10CNWCObject7SetWindEif";

type CreatureLookAtFn = unsafe extern "C" fn(creature: isize, target_oid: u32, max_dist: f32);
type ObjSetWindFn = unsafe extern "C" fn(obj: isize, enabled: i32, intensity: f32);

static LOOKAT_KNOB: KnobRef = KnobRef::new(b"perf.ai_lookat");
static LOOKAT_STRIDE_KNOB: KnobRef = KnobRef::new(b"perf.ai_lookat_stride");
static NOLINE_KNOB: KnobRef = KnobRef::new(b"perf.ai_noline");
static SETWIND_KNOB: KnobRef = KnobRef::new(b"perf.ai_setwind");

static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_LOOKAT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_NOLINE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_SETWIND: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_AI_UPDATE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOOK_AT_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// Dynamically resolved layout offsets (negative when unresolved on the active build).
static OFF_CRE_LOOKAT_SLOTS: AtomicIsize = AtomicIsize::new(-1);
static OFF_OBJ_DIALOG_TARGET: AtomicIsize = AtomicIsize::new(-1);
static OFF_OBJ_TALK_FLAG_A: AtomicIsize = AtomicIsize::new(-1);
static OFF_OBJ_TALK_FLAG_B: AtomicIsize = AtomicIsize::new(-1);
static OFF_STATS_IS_DM: AtomicIsize = AtomicIsize::new(-1);
static OFF_STATS_DM_VISIBLE: AtomicIsize = AtomicIsize::new(-1);
static OFF_GO_AS_CREATURE_SLOT: AtomicIsize = AtomicIsize::new(-1);
static OFF_PLAYER_AS_DM_SLOT: AtomicIsize = AtomicIsize::new(-1);
static OFF_INTERNAL_PAUSE_STATE: AtomicIsize = AtomicIsize::new(-1);

static LOOKAT_ARMED: AtomicBool = AtomicBool::new(false);
static NOLINE_ARMED: AtomicBool = AtomicBool::new(false);
static SETWIND_ARMED: AtomicBool = AtomicBool::new(false);
static AI_TICK_ARMED: AtomicBool = AtomicBool::new(false);

static LOOKAT_PROBED: AtomicBool = AtomicBool::new(false);
static LOOKAT_ROT: AtomicBool = AtomicBool::new(false);

static IN_LOOKAT: AtomicBool = AtomicBool::new(false);
static IN_NOLINE: AtomicBool = AtomicBool::new(false);
static IN_SETWIND: AtomicBool = AtomicBool::new(false);

static FRAME_COUNTER: AtomicU32 = AtomicU32::new(1);
static CACHE_GEN: AtomicU64 = AtomicU64::new(1);
static AREA_EPOCH: AtomicU32 = AtomicU32::new(1);
static LAST_AREA_PTR: AtomicIsize = AtomicIsize::new(0);

static LOOKAT_NPC_EVALS: AtomicU64 = AtomicU64::new(0);
static LOOKAT_NPC_THROTTLED: AtomicU64 = AtomicU64::new(0);
static LOOKAT_CLEAR_ELIDED: AtomicU64 = AtomicU64::new(0);
static LOOKAT_PASSTHROUGH: AtomicU64 = AtomicU64::new(0);

static NOLINE_QUERIES: AtomicU64 = AtomicU64::new(0);
static NOLINE_BLOCKED: AtomicU64 = AtomicU64::new(0);
static NOLINE_REBUILDS: AtomicU64 = AtomicU64::new(0);
static NOLINE_PASSTHROUGH: AtomicU64 = AtomicU64::new(0);

static SETWIND_CALLS: AtomicU64 = AtomicU64::new(0);
static SETWIND_SKIPPED: AtomicU64 = AtomicU64::new(0);
static AREA_TRANSITIONS: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct LookAtStaging {
    talkers: Vec<TalkerEntry>,
    players: Vec<PlayerEntry>,
    all_player_oids: Vec<u32>,
}

#[derive(Default)]
struct CreatureStaging {
    creatures: Vec<CreatureEntry>,
}

static SPATIAL_CACHE: LazyGlobal<SpinMutex<AreaSpatialCache>> = LazyGlobal::new();
static WIND_CACHE: LazyGlobal<SpinMutex<WindStateCache>> = LazyGlobal::new();
static NPC_STATE_TABLE: LazyGlobal<SpinMutex<NpcLookAtStateTable>> = LazyGlobal::new();
static LOOKAT_STAGING: LazyGlobal<SpinMutex<Option<LookAtStaging>>> = LazyGlobal::new();
static CREATURE_STAGING: LazyGlobal<SpinMutex<Option<CreatureStaging>>> = LazyGlobal::new();
static PERC_SCRATCH: LazyGlobal<SpinMutex<Option<Vec<PerceptionNode>>>> = LazyGlobal::new();

#[inline]
fn spatial_cache() -> &'static SpinMutex<AreaSpatialCache> {
    SPATIAL_CACHE.get_or_init(|| SpinMutex::new(AreaSpatialCache::new()))
}

#[inline]
fn wind_cache() -> &'static SpinMutex<WindStateCache> {
    WIND_CACHE.get_or_init(|| SpinMutex::new(WindStateCache::new()))
}

#[inline]
fn npc_state_table() -> &'static SpinMutex<NpcLookAtStateTable> {
    NPC_STATE_TABLE.get_or_init(|| SpinMutex::new(NpcLookAtStateTable::new()))
}

#[inline]
fn lookat_staging_lock() -> &'static SpinMutex<Option<LookAtStaging>> {
    LOOKAT_STAGING.get_or_init(|| SpinMutex::new(Some(LookAtStaging::default())))
}

#[inline]
fn creature_staging_lock() -> &'static SpinMutex<Option<CreatureStaging>> {
    CREATURE_STAGING.get_or_init(|| SpinMutex::new(Some(CreatureStaging::default())))
}

#[inline]
fn perc_scratch_lock() -> &'static SpinMutex<Option<Vec<PerceptionNode>>> {
    PERC_SCRATCH.get_or_init(|| SpinMutex::new(Some(Vec::with_capacity(MAX_PERCEPTION_SCAN))))
}

struct PercScratchGuard {
    buf: Option<Vec<PerceptionNode>>,
}

impl PercScratchGuard {
    #[inline]
    fn try_checkout() -> Option<Self> {
        let buf = perc_scratch_lock().try_lock()?.take()?;
        Some(Self { buf: Some(buf) })
    }

    #[inline]
    fn as_mut(&mut self) -> &mut Vec<PerceptionNode> {
        self.buf.as_mut().expect("PercScratchGuard active")
    }
}

impl Drop for PercScratchGuard {
    #[inline]
    fn drop(&mut self) {
        if let Some(mut buf) = self.buf.take() {
            buf.clear();
            if buf.capacity() > MAX_PERCEPTION_SCAN {
                buf.shrink_to(MAX_PERCEPTION_SCAN);
            }
            *perc_scratch_lock().lock() = Some(buf);
        }
    }
}

/// Whether at least one `PerfAiLeaves` hook is currently armed.
#[inline]
pub fn is_armed() -> bool {
    LOOKAT_ARMED.load(Ordering::Acquire)
        || NOLINE_ARMED.load(Ordering::Acquire)
        || SETWIND_ARMED.load(Ordering::Acquire)
        || AI_TICK_ARMED.load(Ordering::Acquire)
}

/// Snapshot of runtime counters and arming flags for diagnostics and FFI queries.
#[repr(C)]
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct PerfAiLeavesStats {
    pub lookat_armed: u8,
    pub noline_armed: u8,
    pub setwind_armed: u8,
    pub ai_tick_armed: u8,
    pub lookat_npc_evals: u64,
    pub lookat_npc_throttled: u64,
    pub lookat_clear_elided: u64,
    pub lookat_passthrough: u64,
    pub noline_queries: u64,
    pub noline_blocked: u64,
    pub noline_rebuilds: u64,
    pub noline_passthrough: u64,
    pub setwind_calls: u64,
    pub setwind_skipped: u64,
    pub setwind_evictions: u64,
    pub area_transitions: u64,
}

/// Read a consistent snapshot of service counters and arming state (never blocks).
pub fn stats() -> PerfAiLeavesStats {
    let setwind_evictions = WIND_CACHE
        .get()
        .and_then(|lock| lock.try_lock().map(|w| w.evictions))
        .unwrap_or(0);
    PerfAiLeavesStats {
        lookat_armed: LOOKAT_ARMED.load(Ordering::Acquire) as u8,
        noline_armed: NOLINE_ARMED.load(Ordering::Acquire) as u8,
        setwind_armed: SETWIND_ARMED.load(Ordering::Acquire) as u8,
        ai_tick_armed: AI_TICK_ARMED.load(Ordering::Acquire) as u8,
        lookat_npc_evals: LOOKAT_NPC_EVALS.load(Ordering::Relaxed),
        lookat_npc_throttled: LOOKAT_NPC_THROTTLED.load(Ordering::Relaxed),
        lookat_clear_elided: LOOKAT_CLEAR_ELIDED.load(Ordering::Relaxed),
        lookat_passthrough: LOOKAT_PASSTHROUGH.load(Ordering::Relaxed),
        noline_queries: NOLINE_QUERIES.load(Ordering::Relaxed),
        noline_blocked: NOLINE_BLOCKED.load(Ordering::Relaxed),
        noline_rebuilds: NOLINE_REBUILDS.load(Ordering::Relaxed),
        noline_passthrough: NOLINE_PASSTHROUGH.load(Ordering::Relaxed),
        setwind_calls: SETWIND_CALLS.load(Ordering::Relaxed),
        setwind_skipped: SETWIND_SKIPPED.load(Ordering::Relaxed),
        setwind_evictions,
        area_transitions: AREA_TRANSITIONS.load(Ordering::Relaxed),
    }
}

/// Explicitly invalidate spatial, NPC state, and wind caches (e.g., on area transition).
pub fn invalidate_area() {
    let next_epoch = bump_area_epoch();
    spatial_cache().lock().invalidate();
    wind_cache().lock().sync_epoch(next_epoch);
    npc_state_table().lock().sync_epoch(next_epoch);
    bump_cache_gen();
}

/// Reset all global state for deterministic unit tests.
pub fn reset_for_test() {
    APP_MANAGER_SYM.store(core::ptr::null_mut(), Ordering::Release);
    SLOT_LOOKAT.store(core::ptr::null_mut(), Ordering::Release);
    SLOT_NOLINE.store(core::ptr::null_mut(), Ordering::Release);
    SLOT_SETWIND.store(core::ptr::null_mut(), Ordering::Release);
    SLOT_AI_UPDATE.store(core::ptr::null_mut(), Ordering::Release);
    LOOK_AT_FN.store(core::ptr::null_mut(), Ordering::Release);

    OFF_CRE_LOOKAT_SLOTS.store(-1, Ordering::Release);
    OFF_OBJ_DIALOG_TARGET.store(-1, Ordering::Release);
    OFF_OBJ_TALK_FLAG_A.store(-1, Ordering::Release);
    OFF_OBJ_TALK_FLAG_B.store(-1, Ordering::Release);
    OFF_STATS_IS_DM.store(-1, Ordering::Release);
    OFF_STATS_DM_VISIBLE.store(-1, Ordering::Release);
    OFF_GO_AS_CREATURE_SLOT.store(-1, Ordering::Release);
    OFF_PLAYER_AS_DM_SLOT.store(-1, Ordering::Release);
    OFF_INTERNAL_PAUSE_STATE.store(-1, Ordering::Release);

    LOOKAT_ARMED.store(false, Ordering::Release);
    NOLINE_ARMED.store(false, Ordering::Release);
    SETWIND_ARMED.store(false, Ordering::Release);
    AI_TICK_ARMED.store(false, Ordering::Release);
    LOOKAT_PROBED.store(false, Ordering::Release);
    LOOKAT_ROT.store(false, Ordering::Release);
    IN_LOOKAT.store(false, Ordering::Release);
    IN_NOLINE.store(false, Ordering::Release);
    IN_SETWIND.store(false, Ordering::Release);

    FRAME_COUNTER.store(1, Ordering::Release);
    CACHE_GEN.store(1, Ordering::Release);
    AREA_EPOCH.store(1, Ordering::Release);
    LAST_AREA_PTR.store(0, Ordering::Release);

    LOOKAT_NPC_EVALS.store(0, Ordering::Release);
    LOOKAT_NPC_THROTTLED.store(0, Ordering::Release);
    LOOKAT_CLEAR_ELIDED.store(0, Ordering::Release);
    LOOKAT_PASSTHROUGH.store(0, Ordering::Release);
    NOLINE_QUERIES.store(0, Ordering::Release);
    NOLINE_BLOCKED.store(0, Ordering::Release);
    NOLINE_REBUILDS.store(0, Ordering::Release);
    NOLINE_PASSTHROUGH.store(0, Ordering::Release);
    SETWIND_CALLS.store(0, Ordering::Release);
    SETWIND_SKIPPED.store(0, Ordering::Release);
    AREA_TRANSITIONS.store(0, Ordering::Release);

    spatial_cache().lock().invalidate();
    {
        let mut w = wind_cache().lock();
        w.clear();
        w.epoch = 1;
        w.hits = 0;
        w.misses = 0;
        w.evictions = 0;
    }
    {
        let mut t = npc_state_table().lock();
        t.clear();
        t.epoch = 1;
    }
    if let Some(lock) = PERC_SCRATCH.get() {
        let mut slot = lock.lock();
        if let Some(buf) = slot.as_mut() {
            buf.clear();
        } else {
            *slot = Some(Vec::with_capacity(MAX_PERCEPTION_SCAN));
        }
    }
}

struct ReentryGuard(&'static AtomicBool);

impl Drop for ReentryGuard {
    #[inline]
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[inline]
fn is_aligned_addr<T>(addr: isize) -> bool {
    addr > 0 && ((addr as usize) & (align_of::<T>() - 1)) == 0
}

#[inline]
fn bump_cache_gen() -> u64 {
    let prev = CACHE_GEN.fetch_add(1, Ordering::AcqRel);
    let next = prev.wrapping_add(1);
    if next == 0 {
        CACHE_GEN.store(1, Ordering::Release);
        1
    } else {
        next
    }
}

#[inline]
fn bump_area_epoch() -> u32 {
    AREA_TRANSITIONS.fetch_add(1, Ordering::Relaxed);
    let prev = AREA_EPOCH.fetch_add(1, Ordering::AcqRel);
    let next = prev.wrapping_add(1);
    if next == 0 {
        AREA_EPOCH.store(1, Ordering::Release);
        1
    } else {
        next
    }
}

#[inline]
fn sync_live_area(area_ptr: isize) -> u32 {
    let prev = LAST_AREA_PTR.load(Ordering::Acquire);
    if prev != area_ptr {
        LAST_AREA_PTR.store(area_ptr, Ordering::Release);
        let next = bump_area_epoch();
        spatial_cache().lock().invalidate();
        wind_cache().lock().sync_epoch(next);
        npc_state_table().lock().sync_epoch(next);
        bump_cache_gen();
        next
    } else {
        AREA_EPOCH.load(Ordering::Acquire)
    }
}

#[inline]
fn resolve_os_offset(reg: &BuildRegistry, cls: &[u8], field: &[u8]) -> isize {
    let (lin, win) = reg.offset_by_name(cls, field);
    let opt = if cfg!(target_os = "windows") { win } else { lin };
    opt.map(|v| v as isize).unwrap_or(-1)
}

#[inline]
unsafe fn read_field_u8(base: isize, off: isize) -> Option<u8> {
    if base <= 0 || off < 0 {
        return None;
    }
    let addr = (base as usize).checked_add(off as usize)?;
    let ptr = core::ptr::with_exposed_provenance::<u8>(addr);
    Some(unsafe { core::ptr::read_unaligned(ptr) })
}

#[inline]
unsafe fn read_field_i32(base: isize, off: isize) -> Option<i32> {
    if base <= 0 || off < 0 {
        return None;
    }
    let addr = (base as usize).checked_add(off as usize)?;
    let ptr = core::ptr::with_exposed_provenance::<i32>(addr);
    Some(unsafe { core::ptr::read_unaligned(ptr) })
}

#[inline]
unsafe fn read_field_u32(base: isize, off: isize) -> Option<u32> {
    if base <= 0 || off < 0 {
        return None;
    }
    let addr = (base as usize).checked_add(off as usize)?;
    let ptr = core::ptr::with_exposed_provenance::<u32>(addr);
    Some(unsafe { core::ptr::read_unaligned(ptr) })
}

#[inline]
unsafe fn write_field_u32(base: isize, off: isize, val: u32) {
    if base <= 0 || off < 0 {
        return;
    }
    if let Some(addr) = (base as usize).checked_add(off as usize) {
        let ptr = core::ptr::with_exposed_provenance_mut::<u32>(addr);
        unsafe { core::ptr::write_unaligned(ptr, val) };
    }
}

#[inline]
unsafe fn call_vtbl_unary_isize(obj: isize, slot_off: isize) -> isize {
    if !is_aligned_addr::<isize>(obj) || slot_off < 0 {
        return 0;
    }
    let vtbl = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(obj as usize))
    };
    if !is_aligned_addr::<isize>(vtbl) {
        return 0;
    }
    let Some(slot_addr) = (vtbl as usize).checked_add(slot_off as usize) else {
        return 0;
    };
    let fp = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(slot_addr))
    };
    if fp <= 0 {
        return 0;
    }
    let f: unsafe extern "C" fn(isize) -> isize =
        unsafe { core::mem::transmute(core::ptr::with_exposed_provenance::<()>(fp as usize)) };
    unsafe { f(obj) }
}

/// Safely invoke `CNWCObject::GetModel(part, flag)` through an explicit vtable byte offset.
///
/// Distinguishes `Ok(0)` (genuinely null model returned by the engine) from `Err(())`
/// (missing offset, null/misaligned object or vtable, or unresolved function pointer).
#[inline]
unsafe fn safe_get_model_at(
    obj: isize,
    slot_off: isize,
    part: u8,
    flag: i32,
) -> Result<isize, ()> {
    if !is_aligned_addr::<isize>(obj) || slot_off < 0 {
        return Err(());
    }
    let vtbl = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(obj as usize))
    };
    if !is_aligned_addr::<isize>(vtbl) {
        return Err(());
    }
    let slot_addr = (vtbl as usize).checked_add(slot_off as usize).ok_or(())?;
    let fp = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(slot_addr))
    };
    if fp <= 0 {
        return Err(());
    }
    let f: unsafe extern "C" fn(isize, u8, i32) -> isize =
        unsafe { core::mem::transmute(core::ptr::with_exposed_provenance::<()>(fp as usize)) };
    Ok(unsafe { f(obj, part, flag) })
}

/// Safely invoke `CNWCObject::GetModel(part, flag)` through the shared `CNWCObject`/`CNWCCreature`
/// vtable slot (`LayoutId::CreatureGetModelSlot`). Caller must not hold any `SpinMutex`.
#[inline]
unsafe fn safe_get_model(obj: isize, part: u8, flag: i32) -> Result<isize, ()> {
    if !builds::has_offset(LayoutId::CreatureGetModelSlot) {
        return Err(());
    }
    let slot_off = builds::offset(LayoutId::CreatureGetModelSlot);
    unsafe { safe_get_model_at(obj, slot_off, part, flag) }
}

#[inline]
unsafe fn area_extent_meters(area_ptr: isize) -> (f32, f32) {
    if !is_aligned_addr::<isize>(area_ptr)
        || !builds::has_offset(LayoutId::AreaTileWidth)
        || !builds::has_offset(LayoutId::AreaTileHeight)
    {
        return (0.0, 0.0);
    }
    let area = CNWCArea::new(area_ptr);
    let tw = unsafe { area.tile_width() };
    let th = unsafe { area.tile_height() };
    if tw > 0 && tw <= 256 && th > 0 && th <= 256 {
        ((tw as f32) * TILE_METERS, (th as f32) * TILE_METERS)
    } else {
        (0.0, 0.0)
    }
}

#[inline]
fn compute_npc_look_at_sig(
    ai_flags: u16,
    cur_anim: u16,
    ai_target: u32,
    hovered_oid: u32,
    dialog_target: u32,
    has_talkers: bool,
    has_nearby_player: bool,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325u64;
    let words: [u64; 5] = [
        ((ai_flags as u64) << 16) | (cur_anim as u64),
        ai_target as u64,
        hovered_oid as u64,
        dialog_target as u64,
        ((has_talkers as u64) << 1) | (has_nearby_player as u64),
    ];
    for w in words {
        h = (h ^ w).wrapping_mul(0x0000_0100_0000_01b3u64);
    }
    h
}

/// Safely snapshot `CNWCCreature::perception` (`CNWVisibilityNode**`) using explicit node offsets.
/// Skips null/misaligned node entries and caps iteration at `MAX_PERCEPTION_SCAN`.
unsafe fn read_perception_nodes_at(
    list_addr: isize,
    raw_count: i32,
    off_oid: usize,
    off_marks: usize,
    stack_buf: &mut [PerceptionNode; STACK_PERCEPTION_CAP],
    overflow: &mut Vec<PerceptionNode>,
) -> usize {
    if list_addr <= 0 || raw_count <= 0 || !is_aligned_addr::<isize>(list_addr) {
        return 0;
    }
    let count = (raw_count as usize).min(MAX_PERCEPTION_SCAN);
    let arr_ptr = core::ptr::with_exposed_provenance::<isize>(list_addr as usize);
    if count <= STACK_PERCEPTION_CAP {
        let mut n = 0usize;
        for i in 0..count {
            let node_addr = unsafe { core::ptr::read_unaligned(arr_ptr.add(i)) };
            if !is_aligned_addr::<u32>(node_addr) {
                continue;
            }
            let (Some(oid), Some(marks)) = (
                unsafe { read_field_u32(node_addr, off_oid as isize) },
                unsafe { read_field_u8(node_addr, off_marks as isize) },
            ) else {
                continue;
            };
            stack_buf[n] = PerceptionNode { oid, marks };
            n += 1;
        }
        return n;
    }

    overflow.clear();
    let max_write = if overflow.capacity() >= count {
        count
    } else {
        overflow.reserve(count);
        count
    };
    for i in 0..max_write {
        let node_addr = unsafe { core::ptr::read_unaligned(arr_ptr.add(i)) };
        if !is_aligned_addr::<u32>(node_addr) {
            continue;
        }
        let (Some(oid), Some(marks)) = (
            unsafe { read_field_u32(node_addr, off_oid as isize) },
            unsafe { read_field_u8(node_addr, off_marks as isize) },
        ) else {
            continue;
        };
        overflow.push(PerceptionNode { oid, marks });
    }
    overflow.len()
}

/// Safely snapshot `CNWCCreature::perception` (`CNWVisibilityNode**`) into caller storage.
/// Skips null/misaligned node entries and caps iteration at `MAX_PERCEPTION_SCAN`.
unsafe fn read_perception_nodes(
    list_addr: isize,
    raw_count: i32,
    stack_buf: &mut [PerceptionNode; STACK_PERCEPTION_CAP],
    overflow: &mut Vec<PerceptionNode>,
) -> usize {
    if !builds::has_offset(LayoutId::VisNodeOid) || !builds::has_offset(LayoutId::VisNodeMarks) {
        return 0;
    }
    let off_oid = builds::offset(LayoutId::VisNodeOid);
    let off_marks = builds::offset(LayoutId::VisNodeMarks);
    if off_oid < 0 || off_marks < 0 {
        return 0;
    }
    unsafe {
        read_perception_nodes_at(
            list_addr,
            raw_count,
            off_oid as usize,
            off_marks as usize,
            stack_buf,
            overflow,
        )
    }
}

// ===========================================================================
// Hook Callers (Trampolines)
// ===========================================================================

#[inline]
unsafe fn call_next_lookat(creature: isize) {
    if let Some(next) = unsafe { read_slot::<fns::UpdateLookAtFn>(&SLOT_LOOKAT) } {
        unsafe { next(creature) };
    }
}

#[inline]
unsafe fn call_next_noline(
    master: isize,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    exclude_oid: u32,
    radius: f32,
) -> i32 {
    if let Some(next) = unsafe { read_slot::<fns::AiMasterNoCreaturesOnLineFn>(&SLOT_NOLINE) } {
        unsafe { next(master, x1, y1, x2, y2, exclude_oid, radius) }
    } else {
        1
    }
}

#[inline]
unsafe fn call_next_setwind(obj: isize, enabled: i32, intensity: f32) {
    if let Some(next) = unsafe { read_slot::<ObjSetWindFn>(&SLOT_SETWIND) } {
        unsafe { next(obj, enabled, intensity) };
    }
}

#[inline]
unsafe fn call_next_ai_update(master: isize) -> i64 {
    if let Some(next) = unsafe { read_slot::<fns::ClientAiUpdateStateFn>(&SLOT_AI_UPDATE) } {
        unsafe { next(master) }
    } else {
        0
    }
}

/// Clear active look-at on `creature`, eliding the engine `CNWCCreature::LookAt` call (and its
/// `appearance.2da` lookup) when `pathfind` is null or `Gob::lookAt` is already null.
/// Caller must not hold any `SpinMutex`.
#[inline]
unsafe fn clear_look_at_fast(creature_ptr: isize, look_at_fn: CreatureLookAtFn) {
    let cre = CNWCCreature::new(creature_ptr);
    if unsafe { cre.pathfind().is_null() } {
        LOOKAT_CLEAR_ELIDED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    match unsafe { safe_get_model(creature_ptr, 0xff, 0) } {
        Ok(0) => {
            LOOKAT_CLEAR_ELIDED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        Ok(gob_ptr) => {
            if is_aligned_addr::<isize>(gob_ptr) && builds::has_offset(LayoutId::GobLookAt) {
                if unsafe { Gob::new(gob_ptr).look_at().is_null() } {
                    LOOKAT_CLEAR_ELIDED.fetch_add(1, Ordering::Relaxed);
                    return;
                }
            }
        }
        Err(()) => {}
    }
    unsafe { look_at_fn(creature_ptr, OBJECT_INVALID, 0.0) };
}

// ===========================================================================
// Frame & AI Tick Invalidation
// ===========================================================================

unsafe extern "C" fn on_frame_start(_ctx: usize) {
    FRAME_COUNTER.fetch_add(1, Ordering::Relaxed);
    bump_cache_gen();
    let module = unsafe { live_module(&APP_MANAGER_SYM) };
    let area_ptr = if module.is_null() {
        0
    } else {
        unsafe { module.current_area().ptr }
    };
    let _ = sync_live_area(area_ptr);
}

unsafe extern "C" fn on_ai_update_state(master: isize) -> i64 {
    bump_cache_gen();
    let module = unsafe { live_module(&APP_MANAGER_SYM) };
    let area_ptr = if module.is_null() {
        0
    } else {
        unsafe { module.current_area().ptr }
    };
    let _ = sync_live_area(area_ptr);
    unsafe { call_next_ai_update(master) }
}

// ===========================================================================
// Two-Phase Lock-Free Snapshot Rebuilders
// ===========================================================================

/// Ensure the per-frame talker/player spatial snapshot is populated for `(cache_gen, area_ptr)`.
/// Performs all engine lookups and virtual dispatches outside `SPATIAL_CACHE`.
unsafe fn ensure_lookat_snapshot(
    exo: CClientExoApp,
    intern: CClientExoAppInternal,
    area_ptr: isize,
    cache_gen: u64,
) {
    if spatial_cache()
        .lock()
        .lookat_valid(cache_gen, area_ptr as usize)
    {
        return;
    }

    let off_talk_a = OFF_OBJ_TALK_FLAG_A.load(Ordering::Acquire);
    let off_talk_b = OFF_OBJ_TALK_FLAG_B.load(Ordering::Acquire);
    let off_as_cre = OFF_GO_AS_CREATURE_SLOT.load(Ordering::Acquire);
    let off_as_dm = OFF_PLAYER_AS_DM_SLOT.load(Ordering::Acquire);

    let mut staging = lookat_staging_lock()
        .lock()
        .take()
        .unwrap_or_default();
    staging.talkers.clear();
    staging.players.clear();
    staging.all_player_oids.clear();

    // 1. Snapshot active talkers in area object order (typically 0-3 entries).
    if is_aligned_addr::<isize>(area_ptr) && off_talk_a >= 0 && off_talk_b >= 0 {
        let area = CNWCArea::new(area_ptr);
        let obj_ids_addr = unsafe { area.object_ids() };
        let raw_count = unsafe { area.object_count() };
        if raw_count > 0 && is_aligned_addr::<u32>(obj_ids_addr) {
            let count = (raw_count as usize).min(MAX_AREA_OBJECTS);
            let ids_ptr = core::ptr::with_exposed_provenance::<u32>(obj_ids_addr as usize);
            for i in 0..count {
                let oid = unsafe { core::ptr::read_unaligned(ids_ptr.add(i)) };
                if oid == OBJECT_INVALID {
                    continue;
                }
                let Some(go) = (unsafe { exo.get_game_object(oid) }) else {
                    continue;
                };
                if go.is_null() {
                    continue;
                }
                let obj = unsafe { go.as_nwc_object() };
                if obj.is_null() {
                    continue;
                }
                let talk_a = unsafe { read_field_i32(obj.ptr, off_talk_a) }.unwrap_or(0);
                let talk_b = unsafe { read_field_i32(obj.ptr, off_talk_b) }.unwrap_or(0);
                if talk_a != 0 || talk_b != 0 {
                    let pos = unsafe { obj.position() };
                    if !pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite() {
                        continue;
                    }
                    let obj_oid = unsafe { obj.id() };
                    staging.talkers.push(TalkerEntry {
                        oid: obj_oid,
                        x: pos.x,
                        y: pos.y,
                        z: pos.z,
                    });
                }
            }
        }
    }

    // 2. Snapshot connected players (all OIDs for membership + non-DM same-area players for slot 3).
    if !intern.is_null() && off_as_dm >= 0 {
        let players_addr = unsafe { intern.players() };
        let raw_pcount = unsafe { intern.player_count() };
        if raw_pcount > 0 && is_aligned_addr::<isize>(players_addr) {
            let pcount = (raw_pcount as usize).min(MAX_PLAYERS_SCAN);
            let p_arr = core::ptr::with_exposed_provenance::<isize>(players_addr as usize);
            for i in 0..pcount {
                let player_ptr = unsafe { core::ptr::read_unaligned(p_arr.add(i)) };
                if !is_aligned_addr::<isize>(player_ptr) {
                    continue;
                }
                let player = CNWCPlayer::new(player_ptr);
                let p_oid = unsafe { player.creature_id() };
                if p_oid != OBJECT_INVALID {
                    staging.all_player_oids.push(p_oid);
                }
                // Skip DMs (`AsNWCDungeonMaster() != 0`).
                if unsafe { call_vtbl_unary_isize(player_ptr, off_as_dm) } != 0 {
                    continue;
                }
                if p_oid == OBJECT_INVALID || area_ptr == 0 {
                    continue;
                }
                let Some(go) = (unsafe { exo.get_game_object(p_oid) }) else {
                    continue;
                };
                if go.is_null() {
                    continue;
                }
                let obj = unsafe { go.as_nwc_object() };
                if obj.is_null() || unsafe { obj.area_ptr() != area_ptr } {
                    continue;
                }
                let as_cre = if off_as_cre >= 0 {
                    unsafe { call_vtbl_unary_isize(go.ptr, off_as_cre) }
                } else {
                    0
                };
                let is_creature = as_cre != 0;
                if is_creature && unsafe { CNWCObject::new(as_cre).footstep_skip() != 0 } {
                    continue;
                }
                let pos = unsafe { obj.position() };
                if !pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite() {
                    continue;
                }
                let obj_oid = unsafe { obj.id() };
                staging.players.push(PlayerEntry {
                    oid: obj_oid,
                    x: pos.x,
                    y: pos.y,
                    z: pos.z,
                    is_creature,
                    list_order: i as u32,
                });
            }
        }
    }

    let (area_w, area_h) = unsafe { area_extent_meters(area_ptr) };

    // Brief lock: ingest staged snapshot into AreaSpatialCache (zero engine calls).
    {
        let mut cache = spatial_cache().lock();
        cache.begin_lookat_frame(cache_gen, area_ptr as usize, area_w, area_h);
        for &t in &staging.talkers {
            cache.push_talker(t);
        }
        for &oid in &staging.all_player_oids {
            cache.push_any_player_oid(oid);
        }
        for &p in &staging.players {
            cache.push_player(p);
        }
    }

    *lookat_staging_lock().lock() = Some(staging);
}

/// Ensure the per-frame creature spatial grid is populated for `(cache_gen, area_ptr, ai_count)`.
/// Performs all `CClientAIList` lookups and virtual dispatches outside `SPATIAL_CACHE`.
unsafe fn ensure_creatures_snapshot(
    exo: CClientExoApp,
    intern: CClientExoAppInternal,
    master: CClientAIMaster,
    area_ptr: isize,
    ai_count: usize,
    cache_gen: u64,
) -> bool {
    if spatial_cache()
        .lock()
        .creatures_valid(cache_gen, area_ptr as usize, ai_count)
    {
        return true;
    }

    let list_addr = unsafe { master.ai_objects() };
    if !is_aligned_addr::<u32>(list_addr) {
        return false;
    }
    let off_as_cre = OFF_GO_AS_CREATURE_SLOT.load(Ordering::Acquire);
    if off_as_cre < 0 {
        return false;
    }
    let player_cre_id = if intern.is_null() {
        OBJECT_INVALID
    } else {
        unsafe { intern.player_creature_id() }
    };

    let mut staging = creature_staging_lock()
        .lock()
        .take()
        .unwrap_or_default();
    staging.creatures.clear();

    let ids_ptr = core::ptr::with_exposed_provenance::<u32>(list_addr as usize);
    for i in 0..ai_count {
        let oid = unsafe { core::ptr::read_unaligned(ids_ptr.add(i)) };
        if oid == OBJECT_INVALID {
            continue;
        }
        let Some(go) = (unsafe { exo.get_game_object(oid) }) else {
            continue;
        };
        if go.is_null() || unsafe { go.r#type() != OBJECT_TYPE_CREATURE } {
            continue;
        }
        let obj = unsafe { go.as_nwc_object() };
        if obj.is_null() {
            continue;
        }
        // Harmonize with GhostGuard: exclude retired-invisible creatures from collision.
        if unsafe { is_invisible_retired(obj.retired(), obj.fade_expire(), obj.visible()) } {
            continue;
        }
        let cre_ptr = unsafe { call_vtbl_unary_isize(go.ptr, off_as_cre) };
        if !is_aligned_addr::<isize>(cre_ptr) {
            continue;
        }
        let pathfind = unsafe { CNWCCreature::new(cre_ptr).pathfind() };
        if pathfind.is_null() {
            continue;
        }
        let radius_ptr = pathfind.space_args_ptr();
        let cre_radius = unsafe { core::ptr::read_unaligned(radius_ptr) };
        let pos = unsafe { obj.position() };
        if !pos.x.is_finite()
            || !pos.y.is_finite()
            || !pos.z.is_finite()
            || !cre_radius.is_finite()
            || cre_radius < 0.0
        {
            continue;
        }
        let cre_area = unsafe { obj.area_ptr() } as usize;
        let obj_oid = unsafe { obj.id() };
        staging.creatures.push(CreatureEntry {
            oid: obj_oid,
            x: pos.x,
            y: pos.y,
            z: pos.z,
            radius: cre_radius,
            is_player: obj_oid == player_cre_id,
            area_ptr: cre_area,
        });
    }

    let (area_w, area_h) = unsafe { area_extent_meters(area_ptr) };

    {
        let mut cache = spatial_cache().lock();
        cache.begin_creatures_frame(cache_gen, area_ptr as usize, ai_count, area_w, area_h);
        for &c in &staging.creatures {
            cache.push_creature(c);
        }
    }
    NOLINE_REBUILDS.fetch_add(1, Ordering::Relaxed);
    *creature_staging_lock().lock() = Some(staging);
    true
}

// ===========================================================================
// Hook 1: CNWCCreature::UpdateLookAt (NPC fast path)
// ===========================================================================

unsafe extern "C" fn on_update_look_at(creature_ptr: isize) {
    if !is_aligned_addr::<isize>(creature_ptr) || !LOOKAT_KNOB.bool_or(true) {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    }
    if IN_LOOKAT.swap(true, Ordering::AcqRel) {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    }
    let _guard = ReentryGuard(&IN_LOOKAT);

    let Some(look_at_fn) = (unsafe { read_trampoline::<CreatureLookAtFn>(&LOOK_AT_FN) }) else {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    };

    if !LOOKAT_PROBED.load(Ordering::Acquire) {
        let ok = unsafe {
            builds::global().probe_class_ptr(
                "CNWCCreature",
                core::ptr::with_exposed_provenance::<u8>(creature_ptr as usize),
            )
        };
        if !ok {
            // Publish `LOOKAT_ROT` BEFORE `LOOKAT_PROBED` so concurrent observers never see stale false.
            LOOKAT_ROT.store(true, Ordering::Release);
            LOOKAT_PROBED.store(true, Ordering::Release);
            crate::runtime::log::global_always(
                "PerfAiLeaves: CNWCCreature layout probe failed -- standing down UpdateLookAt",
            );
            LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
            unsafe { call_next_lookat(creature_ptr) };
            return;
        }
        LOOKAT_PROBED.store(true, Ordering::Release);
    } else if LOOKAT_ROT.load(Ordering::Acquire) {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    }

    let off_slots = OFF_CRE_LOOKAT_SLOTS.load(Ordering::Acquire);
    let off_dialog = OFF_OBJ_DIALOG_TARGET.load(Ordering::Acquire);
    if off_slots < 0 || off_dialog < 0 {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    }

    let exo_ptr = unsafe { live_exo_app(&APP_MANAGER_SYM) };
    if !is_aligned_addr::<isize>(exo_ptr) {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    }
    let exo = CClientExoApp::new(exo_ptr);
    let intern = unsafe { exo.internal() };
    if intern.is_null() {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    }

    let obj = CNWCObject::new(creature_ptr);
    let cre = CNWCCreature::new(creature_ptr);
    let self_oid = unsafe { obj.id() };

    // Always delegate the local player creature to HeadTrack / vanilla.
    if self_oid == unsafe { intern.player_creature_id() } {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    }

    let area_ptr = unsafe { obj.area_ptr() };
    if area_ptr == 0 {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    }
    let epoch = sync_live_area(area_ptr);
    let cache_gen = CACHE_GEN.load(Ordering::Acquire);

    // Ensure per-frame snapshot (talkers + players + player membership) is fresh.
    unsafe { ensure_lookat_snapshot(exo, intern, area_ptr, cache_gen) };

    // Delegate any other connected player creature to vanilla.
    let is_player = spatial_cache().lock().is_any_player_oid(self_oid);
    if is_player {
        LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        unsafe { call_next_lookat(creature_ptr) };
        return;
    }

    let ai_flags = unsafe { cre.ai_flags() } as u16;
    let cur_anim = unsafe { obj.animation() } as u16;
    let ai_target = unsafe { cre.ai_target() };
    let hovered_oid = unsafe { cre.hovered_oid() };
    let dialog_target = unsafe { read_field_u32(creature_ptr, off_dialog) }.unwrap_or(OBJECT_INVALID);
    let pos = unsafe { obj.position() };

    let (has_talkers, has_nearby_player) = {
        let cache = spatial_cache().lock();
        (
            !cache.talkers.is_empty(),
            cache.has_player_near(pos.x, pos.y, NEARBY_PLAYER_WAKE_RADIUS),
        )
    };

    let sig = compute_npc_look_at_sig(
        ai_flags,
        cur_anim,
        ai_target,
        hovered_oid,
        dialog_target,
        has_talkers,
        has_nearby_player,
    );
    let state_changed = {
        let mut tbl = npc_state_table().lock();
        tbl.sync_epoch(epoch);
        tbl.check_and_record(self_oid, sig)
    };
    let immediate = state_changed
        || has_talkers
        || has_nearby_player
        || dialog_target != OBJECT_INVALID;
    let stride = clamp_look_at_stride(LOOKAT_STRIDE_KNOB.u32_or(LOOK_AT_DEFAULT_STRIDE));
    let frame = FRAME_COUNTER.load(Ordering::Relaxed);
    if !should_eval_npc_look_at(self_oid, frame, stride, immediate) {
        LOOKAT_NPC_THROTTLED.fetch_add(1, Ordering::Relaxed);
        return;
    }

    if !is_look_at_allowed(ai_flags, cur_anim) {
        unsafe { clear_look_at_fast(creature_ptr, look_at_fn) };
        LOOKAT_NPC_EVALS.fetch_add(1, Ordering::Relaxed);
        return;
    }

    // Read existing priority slots [0..4] (slot 1 is hovered_oid, untouched unless self).
    let mut slots = [OBJECT_INVALID; LOOK_AT_SLOT_COUNT];
    for i in 0..LOOK_AT_SLOT_COUNT {
        slots[i] = unsafe { read_field_u32(creature_ptr, off_slots + (i as isize) * 4) }
            .unwrap_or(OBJECT_INVALID);
    }

    // Slot 0: AI target.
    slots[0] = slot0_ai_target(ai_flags, ai_target);

    // Slot 2: explicit dialog target or nearest active talker strictly within 8.0m.
    if dialog_target != OBJECT_INVALID {
        slots[2] = dialog_target;
    } else if area_ptr != 0 {
        slots[2] = spatial_cache()
            .lock()
            .find_nearest_talker(self_oid, pos.x, pos.y, pos.z);
    }

    // Slot 3: nearest perceived non-DM player strictly within 5.0m (zero hot-path allocations).
    if has_nearby_player {
        let perc_ptr = unsafe { cre.perception() };
        let perc_count = unsafe { cre.perception_count() };
        let mut stack_perc = [PerceptionNode {
            oid: OBJECT_INVALID,
            marks: 0,
        }; STACK_PERCEPTION_CAP];
        if perc_count <= STACK_PERCEPTION_CAP as i32 {
            let mut empty_overflow = Vec::new();
            let perc_len = unsafe {
                read_perception_nodes(perc_ptr, perc_count, &mut stack_perc, &mut empty_overflow)
            };
            let perc_slice = &stack_perc[..perc_len];
            slots[3] = spatial_cache().lock().find_nearest_visible_player(
                pos.x,
                pos.y,
                pos.z,
                |p_oid, is_cre| !is_cre || is_target_perceived(perc_slice, p_oid),
            );
        } else {
            let Some(mut scratch_guard) = PercScratchGuard::try_checkout() else {
                LOOKAT_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
                unsafe { call_next_lookat(creature_ptr) };
                return;
            };
            let _ = unsafe {
                read_perception_nodes(
                    perc_ptr,
                    perc_count,
                    &mut stack_perc,
                    scratch_guard.as_mut(),
                )
            };
            let perc_slice = scratch_guard.as_mut().as_slice();
            slots[3] = spatial_cache().lock().find_nearest_visible_player(
                pos.x,
                pos.y,
                pos.z,
                |p_oid, is_cre| !is_cre || is_target_perceived(perc_slice, p_oid),
            );
        }
    } else {
        slots[3] = OBJECT_INVALID;
    }

    // Persist updated slots back to CNWCCreature before target resolution.
    for i in 0..LOOK_AT_SLOT_COUNT {
        unsafe { write_field_u32(creature_ptr, off_slots + (i as isize) * 4, slots[i]) };
    }

    // Resolve each candidate target position and test 110-degree forward horizontal cone (no lock held).
    let orient = unsafe { obj.orientation() };
    let mut in_cone = [false; LOOK_AT_SLOT_COUNT];
    for i in 0..LOOK_AT_SLOT_COUNT {
        let cand_oid = slots[i];
        if cand_oid == OBJECT_INVALID || cand_oid == self_oid {
            continue;
        }
        let Some(go) = (unsafe { exo.get_game_object(cand_oid) }) else {
            continue;
        };
        if go.is_null() {
            continue;
        }
        let target_obj = unsafe { go.as_nwc_object() };
        if target_obj.is_null() {
            continue;
        }
        let tpos = unsafe { target_obj.position() };
        in_cone[i] = within_look_at_cone(
            pos.x, pos.y, pos.z, orient.x, orient.y, tpos.x, tpos.y, tpos.z,
        );
    }

    let choice = select_look_at_slot(slots, self_oid, in_cone);
    for i in 0..LOOK_AT_SLOT_COUNT {
        if choice.slots[i] != slots[i] {
            unsafe {
                write_field_u32(creature_ptr, off_slots + (i as isize) * 4, choice.slots[i]);
            }
        }
    }

    if choice.chosen_slot < LOOK_AT_SLOT_NONE {
        let max_dist = if look_at_slot_is_player(choice.chosen_slot as usize) {
            LOOK_AT_PLAYER_RANGE
        } else {
            LOOK_AT_TALKER_RANGE
        };
        unsafe { look_at_fn(creature_ptr, choice.chosen_oid, max_dist) };
    } else {
        unsafe { clear_look_at_fast(creature_ptr, look_at_fn) };
    }
    LOOKAT_NPC_EVALS.fetch_add(1, Ordering::Relaxed);
}

// ===========================================================================
// Hook 2: CClientAIMaster::NoCreaturesOnLine (2D Spatial Grid)
// ===========================================================================

/// Gate + spatial-grid dispatch shared by `on_no_creatures_on_line` and synthetic tests.
unsafe fn no_creatures_on_line_dispatch(
    master_ptr: isize,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    exclude_oid: u32,
    radius: f32,
    prepare_grid: impl FnOnce() -> Option<i32>,
) -> i32 {
    if !is_aligned_addr::<isize>(master_ptr) || !NOLINE_KNOB.bool_or(true) {
        NOLINE_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        return unsafe { call_next_noline(master_ptr, x1, y1, x2, y2, exclude_oid, radius) };
    }
    if IN_NOLINE.swap(true, Ordering::AcqRel) {
        NOLINE_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        return unsafe { call_next_noline(master_ptr, x1, y1, x2, y2, exclude_oid, radius) };
    }
    let _guard = ReentryGuard(&IN_NOLINE);

    // Non-finite inputs fall back cleanly to the engine implementation.
    if !x1.is_finite()
        || !y1.is_finite()
        || !x2.is_finite()
        || !y2.is_finite()
        || !radius.is_finite()
    {
        NOLINE_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
        return unsafe { call_next_noline(master_ptr, x1, y1, x2, y2, exclude_oid, radius) };
    }
    if x1 == x2 && y1 == y2 {
        NOLINE_QUERIES.fetch_add(1, Ordering::Relaxed);
        return 1;
    }

    if let Some(early) = prepare_grid() {
        return early;
    }

    let clear = spatial_cache()
        .lock()
        .no_creatures_on_line(x1, y1, x2, y2, exclude_oid, radius);
    NOLINE_QUERIES.fetch_add(1, Ordering::Relaxed);
    if !clear {
        NOLINE_BLOCKED.fetch_add(1, Ordering::Relaxed);
        0
    } else {
        1
    }
}

unsafe extern "C" fn on_no_creatures_on_line(
    master_ptr: isize,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    exclude_oid: u32,
    radius: f32,
) -> i32 {
    unsafe {
        no_creatures_on_line_dispatch(master_ptr, x1, y1, x2, y2, exclude_oid, radius, || {
            let off_is_dm = OFF_STATS_IS_DM.load(Ordering::Acquire);
            let off_dm_vis = OFF_STATS_DM_VISIBLE.load(Ordering::Acquire);
            let off_as_cre = OFF_GO_AS_CREATURE_SLOT.load(Ordering::Acquire);
            if off_is_dm < 0 || off_dm_vis < 0 || off_as_cre < 0 {
                NOLINE_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
                return Some(call_next_noline(
                    master_ptr,
                    x1,
                    y1,
                    x2,
                    y2,
                    exclude_oid,
                    radius,
                ));
            }

            let exo_ptr = live_exo_app(&APP_MANAGER_SYM);
            if !is_aligned_addr::<isize>(exo_ptr) {
                NOLINE_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
                return Some(call_next_noline(
                    master_ptr,
                    x1,
                    y1,
                    x2,
                    y2,
                    exclude_oid,
                    radius,
                ));
            }
            let exo = CClientExoApp::new(exo_ptr);
            let intern = exo.internal();

            // Invisible DM and player-in-cutscene early-outs matching CClientAIMaster::NoCreaturesOnLine.
            if exclude_oid != OBJECT_INVALID {
                if let Some(go) = exo.get_game_object(exclude_oid) {
                    if !go.is_null() && go.r#type() == OBJECT_TYPE_CREATURE {
                        let cre_ptr = call_vtbl_unary_isize(go.ptr, off_as_cre);
                        if is_aligned_addr::<isize>(cre_ptr) {
                            let cre = CNWCCreature::new(cre_ptr);
                            let stats = cre.stats();
                            if !stats.is_null() {
                                let is_dm = read_field_i32(stats.ptr, off_is_dm).unwrap_or(0);
                                let dm_vis = read_field_i32(stats.ptr, off_dm_vis).unwrap_or(1);
                                if is_dm == 1 && dm_vis == 0 {
                                    NOLINE_QUERIES.fetch_add(1, Ordering::Relaxed);
                                    return Some(1);
                                }
                            }
                            if !intern.is_null() {
                                let cre_oid = CNWCObject::new(cre_ptr).id();
                                if cre_oid == intern.player_creature_id()
                                    && intern.cutscene_mode() == 1
                                {
                                    NOLINE_QUERIES.fetch_add(1, Ordering::Relaxed);
                                    return Some(1);
                                }
                            }
                        }
                    }
                }
            }

            let master = CClientAIMaster::new(master_ptr);
            let raw_count = master.ai_count();
            if raw_count <= 0 {
                NOLINE_QUERIES.fetch_add(1, Ordering::Relaxed);
                return Some(1);
            }
            let ai_count = raw_count as usize;
            if ai_count > MAX_AI_LIST_OBJECTS {
                NOLINE_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
                return Some(call_next_noline(
                    master_ptr,
                    x1,
                    y1,
                    x2,
                    y2,
                    exclude_oid,
                    radius,
                ));
            }

            let module = exo.get_module().unwrap_or(CNWCModule::new(0));
            let area_ptr = if module.is_null() {
                0
            } else {
                module.current_area().ptr
            };
            let _ = sync_live_area(area_ptr);
            let cache_gen = CACHE_GEN.load(Ordering::Acquire);

            if !ensure_creatures_snapshot(exo, intern, master, area_ptr, ai_count, cache_gen) {
                NOLINE_PASSTHROUGH.fetch_add(1, Ordering::Relaxed);
                return Some(call_next_noline(
                    master_ptr,
                    x1,
                    y1,
                    x2,
                    y2,
                    exclude_oid,
                    radius,
                ));
            }
            None
        })
    }
}

// ===========================================================================
// Hook 3: CNWCObject::SetWind (Dirty-State Deduplication)
// ===========================================================================

#[derive(Copy, Clone, Debug)]
struct SetWindOffsets {
    intern_ptr: isize,
    pause_state: isize,
    get_model_slot: isize,
    gob_wind_source: isize,
    gob_wind_strength: isize,
    obj_area_ptr: isize,
}

unsafe fn set_wind_dispatch(
    obj_ptr: isize,
    enabled: i32,
    intensity: f32,
    off: Option<&SetWindOffsets>,
) {
    SETWIND_CALLS.fetch_add(1, Ordering::Relaxed);

    if !is_aligned_addr::<isize>(obj_ptr) || !SETWIND_KNOB.bool_or(true) {
        unsafe { call_next_setwind(obj_ptr, enabled, intensity) };
        return;
    }
    if IN_SETWIND.swap(true, Ordering::AcqRel) {
        unsafe { call_next_setwind(obj_ptr, enabled, intensity) };
        return;
    }
    let _guard = ReentryGuard(&IN_SETWIND);

    let Some(o) = off else {
        unsafe { call_next_setwind(obj_ptr, enabled, intensity) };
        return;
    };
    if o.intern_ptr <= 0 || o.pause_state < 0 {
        unsafe { call_next_setwind(obj_ptr, enabled, intensity) };
        return;
    }

    // Resolve gob outside any lock: `Ok(0)` matches `CNWCObject::SetWind`'s early return on null
    // model, while `Err(())` (missing offset or invalid vtable) forwards to `next` instead of
    // silently dropping wind updates.
    let gob_ptr = match unsafe { safe_get_model_at(obj_ptr, o.get_model_slot, 0xff, 0) } {
        Ok(0) => return,
        Ok(p) => p,
        Err(()) => {
            unsafe { call_next_setwind(obj_ptr, enabled, intensity) };
            return;
        }
    };

    let clean_intensity = if !intensity.is_finite() || intensity == 0.0 {
        0.0f32
    } else {
        intensity
    };
    let dm_paused = (unsafe { read_field_u8(o.intern_ptr, o.pause_state) }.unwrap_or(0) & 2) != 0;
    let (eff_enabled, eff_bits) =
        canonicalize_wind_intensity(!dm_paused && enabled != 0, clean_intensity);

    let epoch = if o.obj_area_ptr >= 0 {
        if let Some(area_addr) = (obj_ptr as usize).checked_add(o.obj_area_ptr as usize) {
            let area_ptr = unsafe {
                core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(area_addr))
            };
            if area_ptr != 0 {
                sync_live_area(area_ptr)
            } else {
                AREA_EPOCH.load(Ordering::Acquire)
            }
        } else {
            AREA_EPOCH.load(Ordering::Acquire)
        }
    } else {
        AREA_EPOCH.load(Ordering::Acquire)
    };

    let verdict = {
        let mut cache = wind_cache().lock();
        cache.sync_epoch(epoch);
        cache.check_and_update(gob_ptr as usize, eff_enabled, eff_bits)
    };

    if verdict == WindUpdate::Unchanged
        && is_aligned_addr::<isize>(gob_ptr)
        && o.gob_wind_source >= 0
        && o.gob_wind_strength >= 0
    {
        let live_en = unsafe { read_field_u8(gob_ptr, o.gob_wind_source) };
        let live_bits = unsafe { read_field_u32(gob_ptr, o.gob_wind_strength) };
        if live_en == Some(eff_enabled) && live_bits == Some(eff_bits) {
            SETWIND_SKIPPED.fetch_add(1, Ordering::Relaxed);
            return;
        }
    }

    unsafe { call_next_setwind(obj_ptr, enabled, clean_intensity) };
}

unsafe extern "C" fn on_set_wind(obj_ptr: isize, enabled: i32, intensity: f32) {
    let off_pause = OFF_INTERNAL_PAUSE_STATE.load(Ordering::Acquire);
    let intern = unsafe { live_internal(&APP_MANAGER_SYM) };
    let off = if off_pause >= 0 && !intern.is_null() {
        Some(SetWindOffsets {
            intern_ptr: intern.ptr,
            pause_state: off_pause,
            get_model_slot: if builds::has_offset(LayoutId::CreatureGetModelSlot) {
                builds::offset(LayoutId::CreatureGetModelSlot)
            } else {
                -1
            },
            gob_wind_source: if builds::has_offset(LayoutId::GobWindSource) {
                builds::offset(LayoutId::GobWindSource)
            } else {
                -1
            },
            gob_wind_strength: if builds::has_offset(LayoutId::GobWindStrength) {
                builds::offset(LayoutId::GobWindStrength)
            } else {
                -1
            },
            obj_area_ptr: if builds::has_offset(LayoutId::ObjAreaPtr) {
                builds::offset(LayoutId::ObjAreaPtr)
            } else {
                -1
            },
        })
    } else {
        None
    };
    unsafe { set_wind_dispatch(obj_ptr, enabled, intensity, off.as_ref()) };
}

// ===========================================================================
// Service Registration & Initialization
// ===========================================================================

/// Pure-Rust service owning client AI leaf performance hooks.
pub struct PerfAiLeavesService;

impl RustService for PerfAiLeavesService {
    fn name(&self) -> &'static str {
        "PerfAiLeaves"
    }

    fn init_order(&self) -> i32 {
        15
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        init(ctx);
        Ok(())
    }
}

/// Arm available client AI leaf hooks independently, standing down any leg whose required symbols
/// or layout offsets are absent on the active build.
pub fn init(ctx: &mut HostContext<'_>) {
    let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
    if app_mgr <= 0 {
        ctx.log
            .info("PerfAiLeaves: AppManager unresolved -- standing down");
        return;
    }
    APP_MANAGER_SYM.store(
        core::ptr::with_exposed_provenance_mut(app_mgr as usize),
        Ordering::Release,
    );

    // Cache dynamic offsets from the active build TSV.
    let off_slots = resolve_os_offset(ctx.builds, b"CNWCCreature", b"lookAtSlots");
    let off_dialog = resolve_os_offset(ctx.builds, b"CNWCObject", b"dialogTarget");
    let off_talk_a = resolve_os_offset(ctx.builds, b"CNWCObject", b"talkFlagA");
    let off_talk_b = resolve_os_offset(ctx.builds, b"CNWCObject", b"talkFlagB");
    let off_is_dm = resolve_os_offset(ctx.builds, b"CNWCCreatureStats", b"isDm");
    let off_dm_vis = resolve_os_offset(ctx.builds, b"CNWCCreatureStats", b"dmVisible");
    let off_as_cre = resolve_os_offset(ctx.builds, b"CGameObject", b"vtbl.AsNWCCreature");
    let off_as_dm = resolve_os_offset(ctx.builds, b"CNWCPlayer", b"vtbl.AsNWCDungeonMaster");
    let off_pause = resolve_os_offset(ctx.builds, b"CClientExoAppInternal", b"pauseState");

    OFF_CRE_LOOKAT_SLOTS.store(off_slots, Ordering::Release);
    OFF_OBJ_DIALOG_TARGET.store(off_dialog, Ordering::Release);
    OFF_OBJ_TALK_FLAG_A.store(off_talk_a, Ordering::Release);
    OFF_OBJ_TALK_FLAG_B.store(off_talk_b, Ordering::Release);
    OFF_STATS_IS_DM.store(off_is_dm, Ordering::Release);
    OFF_STATS_DM_VISIBLE.store(off_dm_vis, Ordering::Release);
    OFF_GO_AS_CREATURE_SLOT.store(off_as_cre, Ordering::Release);
    OFF_PLAYER_AS_DM_SLOT.store(off_as_dm, Ordering::Release);
    OFF_INTERNAL_PAUSE_STATE.store(off_pause, Ordering::Release);

    // 1. Optional ClientAiUpdateState pre-tick invalidation (non-fatal if Windows Hole or single-owned).
    let ai_slot = ctx.hooks.chain_sym(
        SymId::ClientAiUpdateState,
        on_ai_update_state as *const () as usize as isize,
        AI_UPDATE_PRIORITY,
    );
    if !ai_slot.is_null() {
        SLOT_AI_UPDATE.store(ai_slot.cast::<c_void>(), Ordering::Release);
        AI_TICK_ARMED.store(true, Ordering::Release);
    }

    let has_get_obj = ctx.symbols.resolve(ctx.builds, SymId::GetGameObject) > 0;
    let has_get_mod = ctx.symbols.resolve(ctx.builds, SymId::GetModule) > 0;

    // 2. Arm NPC UpdateLookAt leg.
    let look_at_addr = ctx
        .symbols
        .resolve_by_name(ctx.builds, SYM_CREATURE_LOOK_AT);
    let lookat_offsets_ok = off_slots >= 0
        && off_dialog >= 0
        && off_talk_a >= 0
        && off_talk_b >= 0
        && off_as_cre >= 0
        && off_as_dm >= 0
        && ctx.builds.require_classes(&[
            "CClientExoApp",
            "CClientExoAppInternal",
            "CGameObject",
            "CNWCObject",
            "CNWCArea",
            "CNWCCreature",
            "CNWCPlayer",
            "CNWVisibilityNode",
        ]);
    if has_get_obj && look_at_addr > 0 && lookat_offsets_ok {
        // Pre-warm reusable perception scratch outside the hot hook.
        let _ = perc_scratch_lock();
        LOOK_AT_FN.store(
            core::ptr::with_exposed_provenance_mut(look_at_addr as usize),
            Ordering::Release,
        );
        let slot = ctx.hooks.chain_sym(
            SymId::UpdateLookAt,
            on_update_look_at as *const () as usize as isize,
            LOOKAT_CHAIN_PRIORITY,
        );
        if !slot.is_null() {
            SLOT_LOOKAT.store(slot.cast::<c_void>(), Ordering::Release);
            LOOKAT_ARMED.store(true, Ordering::Release);
        }
    }

    // 3. Arm NoCreaturesOnLine spatial grid leg.
    let noline_offsets_ok = off_is_dm >= 0
        && off_dm_vis >= 0
        && off_as_cre >= 0
        && ctx.builds.require_classes(&[
            "CClientAIMaster",
            "CClientExoApp",
            "CClientExoAppInternal",
            "CGameObject",
            "CNWCObject",
            "CNWCCreature",
            "CNWCModule",
            "CPathfindInformation",
        ]);
    if has_get_obj && has_get_mod && noline_offsets_ok {
        let slot = ctx.hooks.chain_sym(
            SymId::AiMasterNoCreaturesOnLine,
            on_no_creatures_on_line as *const () as usize as isize,
            NOLINE_CHAIN_PRIORITY,
        );
        if !slot.is_null() {
            SLOT_NOLINE.store(slot.cast::<c_void>(), Ordering::Release);
            NOLINE_ARMED.store(true, Ordering::Release);
        }
    }

    // 4. Arm CNWCObject::SetWind dirty-state deduplication leg.
    let setwind_addr = ctx.symbols.resolve_by_name(ctx.builds, SYM_OBJ_SET_WIND);
    let setwind_offsets_ok = off_pause >= 0
        && ctx.builds.has_offset(LayoutId::CreatureGetModelSlot)
        && ctx.builds.has_offset(LayoutId::GobWindSource)
        && ctx.builds.has_offset(LayoutId::GobWindStrength);
    if setwind_addr > 0 && setwind_offsets_ok {
        let mut layer = 0;
        let slot = ctx.hooks.chain_at(
            setwind_addr,
            on_set_wind as *const () as usize as isize,
            SETWIND_CHAIN_PRIORITY,
            &mut layer,
        );
        if !slot.is_null() {
            SLOT_SETWIND.store(slot.cast::<c_void>(), Ordering::Release);
            SETWIND_ARMED.store(true, Ordering::Release);
        }
    }

    // Register FrameStart invalidation callback ONLY if at least one AI leaf hook armed.
    if is_armed() {
        let _ = ctx.frames.register_native(
            PHASE_START,
            FRAME_START_PRIORITY,
            on_frame_start,
            0,
            "perf.ai.frame",
        );
        ctx.log.info("PerfAiLeaves: active");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::platform::image::ImageIdentity;
    use crate::runtime::service::HostRuntime;
    use alloc::string::String;

    static TEST_SERIAL: SpinMutex<()> = SpinMutex::new(());

    struct AiLeavesTestGuard {
        bool_knobs: Vec<u16>,
    }

    impl AiLeavesTestGuard {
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

    impl Drop for AiLeavesTestGuard {
        fn drop(&mut self) {
            for &slot in &self.bool_knobs {
                let _ = crate::runtime::knobs::set_live(slot, cx_core::framework::knob_store::encode_bool(true));
            }
            LOOKAT_KNOB.clear_cache();
            LOOKAT_STRIDE_KNOB.clear_cache();
            NOLINE_KNOB.clear_cache();
            SETWIND_KNOB.clear_cache();
            reset_for_test();
        }
    }

    #[test]
    fn area_transition_invalidates_spatial_wind_and_npc_caches() {
        let _serial = TEST_SERIAL.lock();
        let _guard = AiLeavesTestGuard::new();
        {
            let mut cache = spatial_cache().lock();
            cache.begin_creatures_frame(1, 0x1000, 1, 80.0, 80.0);
            cache.push_creature(CreatureEntry {
                oid: 42,
                x: 10.0,
                y: 10.0,
                z: 0.0,
                radius: 0.5,
                is_player: false,
                area_ptr: 0x1000,
            });
            assert!(cache.creatures_valid(1, 0x1000, 1));
        }
        {
            let mut wind = wind_cache().lock();
            assert_eq!(wind.check_and_update(0x5000, 1, 0x3f80_0000), WindUpdate::Changed);
            assert_eq!(wind.check_and_update(0x5000, 1, 0x3f80_0000), WindUpdate::Unchanged);
        }
        {
            let mut tbl = npc_state_table().lock();
            assert!(tbl.check_and_record(77, 0xdead_beef));
            assert!(!tbl.check_and_record(77, 0xdead_beef));
        }

        let e0 = AREA_EPOCH.load(Ordering::Acquire);
        invalidate_area();
        let e1 = AREA_EPOCH.load(Ordering::Acquire);
        assert_ne!(e0, e1);
        assert!(!spatial_cache().lock().creatures_valid(1, 0x1000, 1));
        assert_eq!(
            wind_cache().lock().check_and_update(0x5000, 1, 0x3f80_0000),
            WindUpdate::Changed
        );
        assert!(npc_state_table().lock().check_and_record(77, 0xdead_beef));
        assert!(stats().area_transitions >= 1);
    }

    #[test]
    fn npc_look_at_sig_distinguishes_state_changes() {
        let base = compute_npc_look_at_sig(3, 0, OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID, false, false);
        let diff_anim = compute_npc_look_at_sig(3, 2, OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID, false, false);
        let diff_target = compute_npc_look_at_sig(3, 0, 99, OBJECT_INVALID, OBJECT_INVALID, false, false);
        let diff_hover = compute_npc_look_at_sig(3, 0, OBJECT_INVALID, 99, OBJECT_INVALID, false, false);
        let diff_talk = compute_npc_look_at_sig(3, 0, OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID, true, false);
        let diff_player = compute_npc_look_at_sig(3, 0, OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID, false, true);

        assert_ne!(base, diff_anim);
        assert_ne!(base, diff_target);
        assert_ne!(base, diff_hover);
        assert_ne!(base, diff_talk);
        assert_ne!(base, diff_player);
    }

    #[test]
    fn perception_reader_handles_null_and_negative_counts() {
        let mut stack_buf = [PerceptionNode {
            oid: OBJECT_INVALID,
            marks: 0,
        }; STACK_PERCEPTION_CAP];
        let mut heap_buf = Vec::new();
        assert_eq!(
            unsafe { read_perception_nodes(0, 10, &mut stack_buf, &mut heap_buf) },
            0
        );
        assert_eq!(
            unsafe { read_perception_nodes(0x1000, -5, &mut stack_buf, &mut heap_buf) },
            0
        );
        assert_eq!(
            unsafe { read_perception_nodes(0x1000, 0, &mut stack_buf, &mut heap_buf) },
            0
        );
        // Misaligned pointer rejected safely without deref
        assert_eq!(
            unsafe { read_perception_nodes(0x1001, 4, &mut stack_buf, &mut heap_buf) },
            0
        );
    }

    #[test]
    fn service_stands_down_cleanly_when_symbols_missing() {
        let _serial = TEST_SERIAL.lock();
        let _guard = AiLeavesTestGuard::new();
        let id = ImageIdentity {
            key: String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        let mut rt = HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\n\
                 linux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\n\
                 windows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        );
        let mut svc = PerfAiLeavesService;
        let log = NullLogSink;
        let ok = rt.init_services(&mut [&mut svc], &log);
        assert_eq!(ok, 1);
        assert!(!is_armed());
        assert!(rt.frames.ordered_entries(PHASE_START).is_empty());
        let s = stats();
        assert_eq!(s.lookat_armed, 0);
        assert_eq!(s.noline_armed, 0);
        assert_eq!(s.setwind_armed, 0);
    }

    #[repr(C, align(8))]
    struct MockVisNode {
        oid: u32,
        marks: u8,
        _pad: [u8; 3],
    }

    #[test]
    fn read_perception_nodes_stack_scratch_and_corrupt_entries() {
        let _serial = TEST_SERIAL.lock();
        let _guard = AiLeavesTestGuard::new();
        let off_oid = core::mem::offset_of!(MockVisNode, oid);
        let off_marks = core::mem::offset_of!(MockVisNode, marks);

        // Build 80 valid synthetic perception nodes (`> STACK_PERCEPTION_CAP = 64`).
        let mut nodes: Vec<MockVisNode> = (0u32..80)
            .map(|i| MockVisNode {
                oid: 0x100 + i,
                marks: (i & 3) as u8,
                _pad: [0; 3],
            })
            .collect();
        let mut ptrs: Vec<isize> = nodes
            .iter()
            .map(|n| (&raw const *n).expose_provenance() as isize)
            .collect();

        let mut stack_buf = [PerceptionNode {
            oid: OBJECT_INVALID,
            marks: 0,
        }; STACK_PERCEPTION_CAP];

        // 1. Small count (`<= 64`) uses stack buffer only (zero scratch touch).
        let mut unused_overflow = Vec::new();
        let n_small = unsafe {
            read_perception_nodes_at(
                ptrs.as_ptr().expose_provenance() as isize,
                10,
                off_oid,
                off_marks,
                &mut stack_buf,
                &mut unused_overflow,
            )
        };
        assert_eq!(n_small, 10);
        assert!(unused_overflow.is_empty());
        assert_eq!(stack_buf[0], PerceptionNode { oid: 0x100, marks: 0 });
        assert_eq!(stack_buf[9], PerceptionNode { oid: 0x109, marks: 1 });

        // 2. Large count (`80 > 64`) uses reusable pre-allocated `PercScratchGuard` (zero realloc!).
        {
            let mut scratch = PercScratchGuard::try_checkout().expect("checkout scratch");
            let cap_before = scratch.as_mut().capacity();
            assert!(cap_before >= MAX_PERCEPTION_SCAN);
            // Concurrent checkout while held must return None (re-entrancy / contention fallback).
            assert!(PercScratchGuard::try_checkout().is_none());

            let n_large = unsafe {
                read_perception_nodes_at(
                    ptrs.as_ptr().expose_provenance() as isize,
                    80,
                    off_oid,
                    off_marks,
                    &mut stack_buf,
                    scratch.as_mut(),
                )
            };
            assert_eq!(n_large, 80);
            assert_eq!(scratch.as_mut().capacity(), cap_before);
            assert_eq!(scratch.as_mut()[79], PerceptionNode { oid: 0x14F, marks: 3 });
        }
        // After guard drop, scratch is cleared and returned cleanly.
        {
            let mut scratch2 = PercScratchGuard::try_checkout().expect("re-checkout scratch");
            assert!(scratch2.as_mut().is_empty());
        }

        // 3. Mixed null (`0`), negative (`-8`), and misaligned (`ptr + 1`) entries skipped cleanly.
        #[repr(align(8))]
        struct Pad([u8; 16]);
        let pad = Pad([0; 16]);
        let misaligned = (pad.0.as_ptr().expose_provenance() + 1) as isize;
        let mixed: [isize; 5] = [
            0,
            ptrs[0],
            misaligned,
            -8,
            ptrs[1],
        ];
        let mut mixed_ov = Vec::new();
        let n_mixed = unsafe {
            read_perception_nodes_at(
                mixed.as_ptr().expose_provenance() as isize,
                5,
                off_oid,
                off_marks,
                &mut stack_buf,
                &mut mixed_ov,
            )
        };
        assert_eq!(n_mixed, 2);
        assert_eq!(stack_buf[0].oid, 0x100);
        assert_eq!(stack_buf[1].oid, 0x101);
        // Keep `nodes` and `ptrs` live until end of scope.
        let _ = (&mut nodes, &mut ptrs);
    }

    #[repr(C, align(8))]
    struct MockGob {
        wind_source: u8,
        _pad: [u8; 3],
        wind_strength: f32,
    }

    #[repr(C, align(8))]
    struct MockWindVtbl {
        as_nwc_object: isize,
        get_model: isize,
    }

    #[repr(C, align(8))]
    struct MockWindObj {
        vtbl: isize,
        area_ptr: isize,
        model_ptr: isize,
    }

    #[repr(C, align(8))]
    struct MockWindInternal {
        pause_state: u8,
        _pad: [u8; 7],
    }

    static SETWIND_NEXT_CALLS: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" fn mock_as_nwc_object(obj: isize) -> isize {
        obj
    }

    unsafe extern "C" fn mock_get_model(obj: isize, _part: u8, _flag: i32) -> isize {
        let p = core::ptr::with_exposed_provenance::<MockWindObj>(obj as usize);
        unsafe { (*p).model_ptr }
    }

    unsafe extern "C" fn mock_setwind_next(obj: isize, enabled: i32, intensity: f32) {
        SETWIND_NEXT_CALLS.fetch_add(1, Ordering::Relaxed);
        if is_aligned_addr::<isize>(obj) {
            let p = core::ptr::with_exposed_provenance::<MockWindObj>(obj as usize);
            let gob_ptr = unsafe { (*p).model_ptr };
            if is_aligned_addr::<isize>(gob_ptr) {
                let g = core::ptr::with_exposed_provenance_mut::<MockGob>(gob_ptr as usize);
                unsafe {
                    (*g).wind_source = u8::from(enabled != 0);
                    (*g).wind_strength = intensity;
                }
            }
        }
    }

    #[test]
    fn on_set_wind_caches_unchanged_and_invalidates_on_area_change() {
        let _serial = TEST_SERIAL.lock();
        let mut guard = AiLeavesTestGuard::new();
        let k_wind = guard.bind_bool_knob(b"perf.ai_setwind", true);
        SETWIND_KNOB.clear_cache();
        SETWIND_NEXT_CALLS.store(0, Ordering::Relaxed);

        let mut next_slot: isize = (mock_setwind_next as *const ()).expose_provenance() as isize;
        SLOT_SETWIND.store((&raw mut next_slot).cast::<c_void>(), Ordering::Release);

        let vtbl = MockWindVtbl {
            as_nwc_object: (mock_as_nwc_object as *const ()).expose_provenance() as isize,
            get_model: (mock_get_model as *const ()).expose_provenance() as isize,
        };
        let vtbl_addr = (&raw const vtbl).expose_provenance() as isize;
        let gob_cell = core::cell::UnsafeCell::new(MockGob {
            wind_source: 0,
            _pad: [0; 3],
            wind_strength: 0.0,
        });
        let gob_addr = gob_cell.get().expose_provenance() as isize;
        let obj_cell = core::cell::UnsafeCell::new(MockWindObj {
            vtbl: vtbl_addr,
            area_ptr: 0xA000,
            model_ptr: gob_addr,
        });
        let obj_addr = obj_cell.get().expose_provenance() as isize;
        let intern = MockWindInternal {
            pause_state: 0,
            _pad: [0; 7],
        };
        let off = SetWindOffsets {
            intern_ptr: (&raw const intern).expose_provenance() as isize,
            pause_state: core::mem::offset_of!(MockWindInternal, pause_state) as isize,
            get_model_slot: core::mem::offset_of!(MockWindVtbl, get_model) as isize,
            gob_wind_source: core::mem::offset_of!(MockGob, wind_source) as isize,
            gob_wind_strength: core::mem::offset_of!(MockGob, wind_strength) as isize,
            obj_area_ptr: core::mem::offset_of!(MockWindObj, area_ptr) as isize,
        };

        // 1. First call forwards to `SETWIND_NEXT` and populates Gob + cache.
        unsafe { set_wind_dispatch(obj_addr, 1, 0.75, Some(&off)) };
        assert_eq!(SETWIND_NEXT_CALLS.load(Ordering::Relaxed), 1);

        // 2. Identical `(model, mode, strength)` skips `SETWIND_NEXT`.
        unsafe { set_wind_dispatch(obj_addr, 1, 0.75, Some(&off)) };
        assert_eq!(SETWIND_NEXT_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(stats().setwind_skipped, 1);

        // 3. Changed strength forwards to `SETWIND_NEXT`.
        unsafe { set_wind_dispatch(obj_addr, 1, 0.5, Some(&off)) };
        assert_eq!(SETWIND_NEXT_CALLS.load(Ordering::Relaxed), 2);

        // 4. Area transition forces re-send even for identical `(1, 0.5)`.
        unsafe { (*core::ptr::with_exposed_provenance_mut::<MockWindObj>(obj_addr as usize)).area_ptr = 0xB000 };
        unsafe { set_wind_dispatch(obj_addr, 1, 0.5, Some(&off)) };
        assert_eq!(SETWIND_NEXT_CALLS.load(Ordering::Relaxed), 3);

        // 5. Missing/corrupt vtable (`vtbl = 0` or missing slot offset) MUST forward to `SETWIND_NEXT`
        //    instead of silently dropping the wind update!
        unsafe { (*core::ptr::with_exposed_provenance_mut::<MockWindObj>(obj_addr as usize)).vtbl = 0 };
        unsafe { set_wind_dispatch(obj_addr, 1, 0.5, Some(&off)) };
        assert_eq!(SETWIND_NEXT_CALLS.load(Ordering::Relaxed), 4);
        unsafe { (*core::ptr::with_exposed_provenance_mut::<MockWindObj>(obj_addr as usize)).vtbl = vtbl_addr };

        let mut bad_slot_off = off;
        bad_slot_off.get_model_slot = -1;
        unsafe { set_wind_dispatch(obj_addr, 1, 0.5, Some(&bad_slot_off)) };
        assert_eq!(SETWIND_NEXT_CALLS.load(Ordering::Relaxed), 5);

        // 6. Genuine null model (`GetModel` returns 0) returns early without forwarding.
        unsafe { (*core::ptr::with_exposed_provenance_mut::<MockWindObj>(obj_addr as usize)).model_ptr = 0 };
        unsafe { set_wind_dispatch(obj_addr, 1, 0.5, Some(&off)) };
        assert_eq!(SETWIND_NEXT_CALLS.load(Ordering::Relaxed), 5);
        unsafe { (*core::ptr::with_exposed_provenance_mut::<MockWindObj>(obj_addr as usize)).model_ptr = gob_addr };

        // 7. Disabling `perf.ai_setwind` forwards identical calls straight to `SETWIND_NEXT`.
        assert!(crate::runtime::knobs::set_live(
            k_wind,
            cx_core::framework::knob_store::encode_bool(false)
        ));
        unsafe { set_wind_dispatch(obj_addr, 1, 0.5, Some(&off)) };
        assert_eq!(SETWIND_NEXT_CALLS.load(Ordering::Relaxed), 6);
    }

    static NOLINE_NEXT_CALLS: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" fn mock_noline_next(
        _master: isize,
        _x1: f32,
        _y1: f32,
        _x2: f32,
        _y2: f32,
        _exclude_oid: u32,
        _radius: f32,
    ) -> i32 {
        NOLINE_NEXT_CALLS.fetch_add(1, Ordering::Relaxed);
        7
    }

    #[test]
    fn on_no_creatures_on_line_spatial_grid_and_corrupt_fallback() {
        let _serial = TEST_SERIAL.lock();
        let mut guard = AiLeavesTestGuard::new();
        let k_noline = guard.bind_bool_knob(b"perf.ai_noline", true);
        NOLINE_KNOB.clear_cache();
        NOLINE_NEXT_CALLS.store(0, Ordering::Relaxed);

        let mut next_slot: isize = (mock_noline_next as *const ()).expose_provenance() as isize;
        SLOT_NOLINE.store((&raw mut next_slot).cast::<c_void>(), Ordering::Release);

        // Populate spatial cache with one creature at (5.0, 5.0), radius 0.6.
        {
            let mut cache = spatial_cache().lock();
            cache.begin_creatures_frame(1, 0x1000, 1, 80.0, 80.0);
            cache.push_creature(CreatureEntry {
                oid: 42,
                x: 5.0,
                y: 5.0,
                z: 0.0,
                radius: 0.6,
                is_player: false,
                area_ptr: 0x1000,
            });
        }

        let dummy_master = 0u64;
        let master_ptr = (&raw const dummy_master).expose_provenance() as isize;

        // 1. Clear line far from (5, 5) -> returns 1 without invoking `NOLINE_NEXT`.
        assert_eq!(
            unsafe {
                no_creatures_on_line_dispatch(
                    master_ptr,
                    0.0,
                    20.0,
                    10.0,
                    20.0,
                    OBJECT_INVALID,
                    0.5,
                    || None,
                )
            },
            1
        );
        // 2. Line passing straight through (5, 5) -> blocked (`0`), `NOLINE_NEXT` not called.
        assert_eq!(
            unsafe {
                no_creatures_on_line_dispatch(
                    master_ptr,
                    0.0,
                    5.0,
                    10.0,
                    5.0,
                    OBJECT_INVALID,
                    0.5,
                    || None,
                )
            },
            0
        );
        // Excluded creature OID does not block its own line -> returns 1.
        assert_eq!(
            unsafe {
                no_creatures_on_line_dispatch(master_ptr, 0.0, 5.0, 10.0, 5.0, 42, 0.5, || None)
            },
            1
        );
        assert_eq!(NOLINE_NEXT_CALLS.load(Ordering::Relaxed), 0);
        assert_eq!(stats().noline_blocked, 1);

        // 3. `NaN` coordinate or null/misaligned `master_ptr` falls back cleanly to `NOLINE_NEXT`.
        assert_eq!(
            unsafe { on_no_creatures_on_line(0, 0.0, 0.0, 1.0, 1.0, OBJECT_INVALID, 0.5) },
            7
        );
        assert_eq!(
            unsafe { on_no_creatures_on_line(master_ptr, f32::NAN, 0.0, 1.0, 1.0, OBJECT_INVALID, 0.5) },
            7
        );
        assert_eq!(
            unsafe { on_no_creatures_on_line(master_ptr, 0.0, 0.0, 1.0, 1.0, OBJECT_INVALID, f32::NAN) },
            7
        );
        assert_eq!(NOLINE_NEXT_CALLS.load(Ordering::Relaxed), 3);

        // 4. Live `perf.ai_noline = false` forwards to `NOLINE_NEXT`; toggling back resumes grid!
        assert!(crate::runtime::knobs::set_live(
            k_noline,
            cx_core::framework::knob_store::encode_bool(false)
        ));
        assert_eq!(
            unsafe {
                no_creatures_on_line_dispatch(
                    master_ptr,
                    0.0,
                    5.0,
                    10.0,
                    5.0,
                    OBJECT_INVALID,
                    0.5,
                    || None,
                )
            },
            7
        );
        assert_eq!(NOLINE_NEXT_CALLS.load(Ordering::Relaxed), 4);

        assert!(crate::runtime::knobs::set_live(
            k_noline,
            cx_core::framework::knob_store::encode_bool(true)
        ));
        assert_eq!(
            unsafe {
                no_creatures_on_line_dispatch(
                    master_ptr,
                    0.0,
                    5.0,
                    10.0,
                    5.0,
                    OBJECT_INVALID,
                    0.5,
                    || None,
                )
            },
            0
        );
        assert_eq!(NOLINE_NEXT_CALLS.load(Ordering::Relaxed), 4);
    }

    static LOOKAT_NEXT_CALLS: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" fn mock_lookat_next(_creature: isize) {
        LOOKAT_NEXT_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn on_update_look_at_reentry_and_knob_toggle() {
        let _serial = TEST_SERIAL.lock();
        let mut guard = AiLeavesTestGuard::new();
        let k_lookat = guard.bind_bool_knob(b"perf.ai_lookat", true);
        LOOKAT_KNOB.clear_cache();
        LOOKAT_NEXT_CALLS.store(0, Ordering::Relaxed);

        let mut next_slot: isize = (mock_lookat_next as *const ()).expose_provenance() as isize;
        SLOT_LOOKAT.store((&raw mut next_slot).cast::<c_void>(), Ordering::Release);

        let dummy_cre = 0u64;
        let cre_ptr = (&raw const dummy_cre).expose_provenance() as isize;

        // 1. Re-entry (`IN_LOOKAT == true`) forwards immediately to `SLOT_LOOKAT` without deadlocking.
        IN_LOOKAT.store(true, Ordering::Release);
        unsafe { on_update_look_at(cre_ptr) };
        assert_eq!(LOOKAT_NEXT_CALLS.load(Ordering::Relaxed), 1);
        assert!(IN_LOOKAT.load(Ordering::Acquire)); // outer holder's flag preserved!
        IN_LOOKAT.store(false, Ordering::Release);

        // 2. Null or misaligned creature pointer forwards cleanly.
        unsafe { on_update_look_at(0) };
        assert_eq!(LOOKAT_NEXT_CALLS.load(Ordering::Relaxed), 2);

        // 3. Live `perf.ai_lookat = false` forwards directly without probing layout.
        assert!(crate::runtime::knobs::set_live(
            k_lookat,
            cx_core::framework::knob_store::encode_bool(false)
        ));
        unsafe { on_update_look_at(cre_ptr) };
        assert_eq!(LOOKAT_NEXT_CALLS.load(Ordering::Relaxed), 3);
        assert!(!LOOKAT_PROBED.load(Ordering::Acquire));

        // 4. Re-enabling `perf.ai_lookat = true` resumes normal entry (falls back cleanly when
        //    `LOOK_AT_FN` is null, leaving `IN_LOOKAT` cleared on exit).
        assert!(crate::runtime::knobs::set_live(
            k_lookat,
            cx_core::framework::knob_store::encode_bool(true)
        ));
        unsafe { on_update_look_at(cre_ptr) };
        assert_eq!(LOOKAT_NEXT_CALLS.load(Ordering::Relaxed), 4);
        assert!(!IN_LOOKAT.load(Ordering::Acquire));
    }
}

#[cfg(test)]
mod edge_case_tests {
    use super::*;

    #[test]
    fn noline_chain_priority_is_outer_of_ghost_guard() {
        assert!(NOLINE_CHAIN_PRIORITY > 50);
        assert!(LOOKAT_CHAIN_PRIORITY < 100);
    }

    #[test]
    fn is_aligned_addr_rejects_zero_negative_and_misaligned() {
        assert!(!is_aligned_addr::<isize>(0));
        assert!(!is_aligned_addr::<isize>(-8));
        assert!(!is_aligned_addr::<isize>(isize::MIN));
        assert!(!is_aligned_addr::<isize>(1));
        assert!(!is_aligned_addr::<u32>(2));
        assert!(is_aligned_addr::<u32>(4));
        assert!(is_aligned_addr::<isize>(align_of::<isize>() as isize));
        assert!(is_aligned_addr::<u8>(1));
        assert!(!is_aligned_addr::<u8>(0));
    }

    #[test]
    fn npc_look_at_sig_distinguishes_dialog_target_and_ai_flags() {
        let base = compute_npc_look_at_sig(
            3,
            0,
            OBJECT_INVALID,
            OBJECT_INVALID,
            OBJECT_INVALID,
            false,
            false,
        );
        let diff_flags = compute_npc_look_at_sig(
            1,
            0,
            OBJECT_INVALID,
            OBJECT_INVALID,
            OBJECT_INVALID,
            false,
            false,
        );
        let diff_dialog = compute_npc_look_at_sig(
            3,
            0,
            OBJECT_INVALID,
            OBJECT_INVALID,
            0x1234,
            false,
            false,
        );
        let both_bools = compute_npc_look_at_sig(
            3,
            0,
            OBJECT_INVALID,
            OBJECT_INVALID,
            OBJECT_INVALID,
            true,
            true,
        );
        assert_ne!(base, diff_flags);
        assert_ne!(base, diff_dialog);
        assert_ne!(base, both_bools);
        assert_ne!(diff_flags, diff_dialog);
    }

    #[test]
    fn reentry_guard_clears_flag_on_scope_exit() {
        static LOCAL_REENTRY: AtomicBool = AtomicBool::new(false);
        assert!(!LOCAL_REENTRY.swap(true, Ordering::AcqRel));
        {
            let _g = ReentryGuard(&LOCAL_REENTRY);
            assert!(LOCAL_REENTRY.load(Ordering::Acquire));
        }
        assert!(!LOCAL_REENTRY.load(Ordering::Acquire));
    }

    #[test]
    fn read_and_write_field_helpers_check_bounds_and_provenance() {
        let mut buf = [0u8; 16];
        buf[0] = 0x5A;
        buf[4..8].copy_from_slice(&(-42i32).to_le_bytes());
        buf[8..12].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());

        // Reject zero/negative base or negative offset without dereferencing.
        assert_eq!(unsafe { read_field_u8(0, 0) }, None);
        assert_eq!(unsafe { read_field_u8(-16, 0) }, None);
        assert_eq!(unsafe { read_field_u8(isize::MIN, 0) }, None);
        assert_eq!(unsafe { read_field_u8(16, -1) }, None);
        assert_eq!(unsafe { read_field_i32(16, isize::MIN) }, None);
        assert_eq!(unsafe { read_field_u32(0, 4) }, None);
        unsafe { write_field_u32(0, 0, 1) };
        unsafe { write_field_u32(16, -4, 1) };

        let base = buf.as_mut_ptr().expose_provenance() as isize;
        if base > 0 {
            assert_eq!(unsafe { read_field_u8(base, 0) }, Some(0x5A));
            assert_eq!(unsafe { read_field_i32(base, 4) }, Some(-42));
            assert_eq!(unsafe { read_field_u32(base, 8) }, Some(0xDEAD_BEEF));
            unsafe { write_field_u32(base, 12, 0xCAFE_BABE) };
            assert_eq!(unsafe { read_field_u32(base, 12) }, Some(0xCAFE_BABE));
        }
    }
}
