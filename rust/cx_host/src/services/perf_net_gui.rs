//! Pure-Rust network CRC slice-by-8, packet decompression pre-validation,
//! GUI/picking hit-check memoization, and sweep-and-prune popup bubble layout.
//!
//! Hooks:
//! - `CNetLayerInternal::CRCBlock`: verified slice-by-8 CRC-32 after one-time table match.
//! - `CNetLayerInternal::UncompressMessage`: bounds and expansion-ceiling pre-validation.
//! - `CGuiInGamePopUpBubble::BumpAllBubbles`: nameplate skip or O(B log B) sweep-and-prune layout.
//! - `CGuiMan::GuiObjectHitCheck`: chained at priority `-10` (innermost, below `mouse_look` / `quickbar`).
//! - `CClientExoAppInternal::FeedbackHitCheck*`: chained at priority `-10` (with Linux dispatch fallback)
//!   with TTL, camera pose, area/event epoch, and live `GetGameObject` liveness verification.

use alloc::format;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, AtomicPtr, AtomicU8, AtomicU64, Ordering};

use cx_core::gui_perf::{
    BubbleRect, BubbleSweepScratch, DEFAULT_FEEDBACK_MAX_FRAME_AGE, DEFAULT_FEEDBACK_TTL_MS,
    FEEDBACK_MODE_DISPATCH, FEEDBACK_MODE_HOSTILE, FEEDBACK_MODE_NON_HOSTILE, FeedbackHitKey,
    FeedbackHitResult, GuiHitKey, HitMemoCache, MAX_BUBBLES, MAX_FEEDBACK_TTL_MS,
    bubble_from_f32, bubble_pad_for_mode, bump_bubbles_sweep_with_scratch, hash_camera_pose_bits,
};
use cx_core::net_crc::{
    CRC_TABLE_ENTRIES, FRAME_HEADER_LEN, crc_slice8, validate_uncompress_header, verify_crc_table,
};

use crate::abi::{ExoArrayRec, Vec3, VectorArg};
use crate::builds::{self, BuildRegistry};
use crate::clock;
use crate::engine_gen::views::{
    CClientExoApp, CClientExoAppInternal, CGuiMan, CNWCObject,
};
use crate::engine_gen::{LayoutId, SymId, fns};
use crate::game_gate;
use crate::knobs::KnobRef;
use crate::sdl::{
    SDL_KEYDOWN, SDL_KEYUP, SDL_MOUSEBUTTONDOWN, SDL_MOUSEBUTTONUP, SDL_MOUSEWHEEL, SDL_TEXTINPUT,
    SDL_WINDOWEVENT, SdlRawEvent,
};
use crate::service::{HostContext, RustService};
use crate::services::mouse_look;
use crate::services::nameplate;
use crate::services::{live_exo_app, live_module, read_slot, read_trampoline, store_trampoline};
use crate::sync::{LazyGlobal, SpinMutex};

/// Chain priority for `CGuiMan::GuiObjectHitCheck` (innermost, below `quickbar` @ 10 and `mouse_look` @ 50).
pub const GUI_HIT_CHAIN_PRIORITY: i32 = -10;

/// Chain priority for `CClientExoAppInternal::FeedbackHitCheck*` (innermost, below `mouse_look` @ 50).
pub const FB_HIT_CHAIN_PRIORITY: i32 = -10;

/// Chain priority for the non-swallowing `WinMessageHandler` invalidation observer (above `mouse_look` @ 100).
pub const WIN_MSG_OBSERVER_PRIORITY: i32 = 110;

/// Frame-start invalidation callback priority (phase `0` / `Start`).
pub const FRAME_INVALIDATE_PRIORITY: i32 = -1000;

/// Hook bitmask flags exposed in [`PerfNetGuiStats::hooks_mask`].
pub const HOOK_BIT_CRC_BLOCK: u8 = 1 << 0;
pub const HOOK_BIT_UNCOMPRESS: u8 = 1 << 1;
pub const HOOK_BIT_BUMP_BUBBLES: u8 = 1 << 2;
pub const HOOK_BIT_GUI_HIT: u8 = 1 << 3;
pub const HOOK_BIT_FB_HIT: u8 = 1 << 4;
pub const HOOK_BIT_WIN_OBSERVER: u8 = 1 << 5;
pub const HOOK_BIT_CLEANUP_DANGLING: u8 = 1 << 6;

const OBJECT_INVALID: u32 = 0x7F00_0000;
const PHASE_START: usize = 0;
const MIN_VALID_PTR: usize = 0x1000;

const CRC_TABLE_UNVERIFIED: u8 = 0;
const CRC_TABLE_VERIFIED: u8 = 1;
const CRC_TABLE_MISMATCH: u8 = 2;

const LINUX_8193_37_17_CRC_TABLE_OFF: i32 = 0x28a_4e18;

const SYM_CRC_BLOCK: &str = "_ZN17CNetLayerInternal8CRCBlockEPhj";
const SYM_UNCOMPRESS_MESSAGE: &str = "_ZN17CNetLayerInternal17UncompressMessageEjPhj";
const SYM_BUMP_ALL_BUBBLES: &str = "_ZN21CGuiInGamePopUpBubble14BumpAllBubblesEv";
const SYM_CHAT_BUBBLE_MODE: &str = "_ZN21CGuiInGamePopUpBubble17s_nChatBubbleModeE";
const SYM_DO_BUBBLE_BUMP: &str = "g_bDoBubbleBump";
const SYM_ALL_INGAME_BUBBLES: &str = "_ZN21CGuiInGamePopUpBubble21s_lstAllInGameBubblesE";
const SYM_SET_POS_SCREEN_VEC: &str = "_ZN9CGuiPanel23SetPositionScreenVectorE6Vector";
const SYM_CLEANUP_DANGLING: &str = "_ZN7CGuiMan23CleanupDanglingPointersEP10CGuiObject";
const SYM_ADD_PANEL: &str = "_ZN7CGuiMan8AddPanelEP9CGuiPanel";
const SYM_REMOVE_PANEL: &str = "_ZN7CGuiMan11RemovePanelEP9CGuiPanel";
const SYM_FEEDBACK_DISPATCH: &str =
    "_ZN21CClientExoAppInternal16FeedbackHitCheckEPP10CNWCObjectP6VectorPii";

type CrcBlockFn = unsafe extern "C" fn(this: isize, data: *const u8, len: u32) -> u32;
type UncompressMessageFn =
    unsafe extern "C" fn(this: isize, player_id: u32, data: *mut u8, size: u32) -> i32;
type BumpAllBubblesFn = unsafe extern "C" fn();
type SetPositionScreenVectorFn = unsafe extern "C" fn(panel: isize, pos: VectorArg);
type CleanupDanglingPointersFn = unsafe extern "C" fn(this: isize, obj: isize);
type PanelListMutationFn = unsafe extern "C" fn(this: isize, panel: isize);
type FeedbackDispatchFn = unsafe extern "C" fn(
    app_internal: isize,
    obj: *mut isize,
    point: isize,
    p3: *mut i32,
    p4: i32,
) -> i32;

// ---- Knobs ----------------------------------------------------------------

static K_NET_CRC: KnobRef = KnobRef::new(b"perf.net_crc");
static K_NET_UNCOMPRESS_GUARD: KnobRef = KnobRef::new(b"perf.net_uncompress_guard");
static K_GUI_HIT_MEMO: KnobRef = KnobRef::new(b"perf.gui_hit_memo");
static K_FEEDBACK_MEMO: KnobRef = KnobRef::new(b"perf.gui_feedback_memo");
static K_FEEDBACK_TTL_MS: KnobRef = KnobRef::new(b"perf.gui_feedback_ttl_ms");
static K_BUBBLE_SWEEP: KnobRef = KnobRef::new(b"perf.gui_bubble_sweep");

// ---- Engine globals & trampolines -----------------------------------------

static APP_MGR_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GUI_MAN_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ORIG_CRC_BLOCK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_UNCOMPRESS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_BUMP_BUBBLES: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_FB_DISPATCH: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static NEXT_CLEANUP_DANGLING: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NEXT_ADD_PANEL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NEXT_REMOVE_PANEL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NEXT_GUI_HIT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NEXT_WIN_MSG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NEXT_FB_HOSTILE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NEXT_FB_NON_HOSTILE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CHAT_BUBBLE_MODE_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DO_BUBBLE_BUMP_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ALL_BUBBLES_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SET_POS_VEC_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CRC_TABLE_OFF: AtomicI32 = AtomicI32::new(-1);
static BUBBLE_STATE_OFF: AtomicI32 = AtomicI32::new(-1);
static BUBBLE_WIDTH_OFF: AtomicI32 = AtomicI32::new(-1);
static BUBBLE_HEIGHT_OFF: AtomicI32 = AtomicI32::new(-1);
static BUBBLE_ANCHOR_X_OFF: AtomicI32 = AtomicI32::new(-1);
static BUBBLE_ANCHOR_Y_OFF: AtomicI32 = AtomicI32::new(-1);
static BUBBLE_ANCHOR_Z_OFF: AtomicI32 = AtomicI32::new(-1);

static CRC_TABLE_STATE: AtomicU8 = AtomicU8::new(CRC_TABLE_UNVERIFIED);
static HOOKS_MASK: AtomicU8 = AtomicU8::new(0);

// ---- Epochs & memoization state -------------------------------------------

static FRAME_GEN: AtomicU64 = AtomicU64::new(0);
static GUI_EPOCH: AtomicU64 = AtomicU64::new(1);
static FB_EVENT_EPOCH: AtomicU64 = AtomicU64::new(1);

static CACHE: SpinMutex<HitMemoCache> = SpinMutex::new(HitMemoCache::empty());

struct BubbleWork {
    rects: Vec<BubbleRect>,
    ptrs: Vec<isize>,
    orig_ax: Vec<f32>,
    orig_ay: Vec<f32>,
    orig_ix: Vec<i32>,
    orig_iy: Vec<i32>,
    anchor_z: Vec<f32>,
    scratch: BubbleSweepScratch,
}

impl BubbleWork {
    fn new() -> Self {
        Self {
            rects: Vec::with_capacity(64),
            ptrs: Vec::with_capacity(64),
            orig_ax: Vec::with_capacity(64),
            orig_ay: Vec::with_capacity(64),
            orig_ix: Vec::with_capacity(64),
            orig_iy: Vec::with_capacity(64),
            anchor_z: Vec::with_capacity(64),
            scratch: BubbleSweepScratch::default(),
        }
    }
}

static BUBBLE_WORK: LazyGlobal<SpinMutex<Option<BubbleWork>>> = LazyGlobal::new();

#[inline]
fn bubble_work_lock() -> &'static SpinMutex<Option<BubbleWork>> {
    BUBBLE_WORK.get_or_init(|| SpinMutex::new(Some(BubbleWork::new())))
}

// ---- Lock-free telemetry counters -----------------------------------------

static STAT_CRC_FAST: AtomicU64 = AtomicU64::new(0);
static STAT_CRC_FALLBACK: AtomicU64 = AtomicU64::new(0);
static STAT_UNCOMP_PASSED: AtomicU64 = AtomicU64::new(0);
static STAT_UNCOMP_REJECTED: AtomicU64 = AtomicU64::new(0);
static STAT_BUBBLE_SKIPPED_NAMEPLATES: AtomicU64 = AtomicU64::new(0);
static STAT_BUBBLE_SWEEP_CALLS: AtomicU64 = AtomicU64::new(0);
static STAT_BUBBLE_MOVED_TOTAL: AtomicU64 = AtomicU64::new(0);
static STAT_GUI_HIT_HITS: AtomicU64 = AtomicU64::new(0);
static STAT_GUI_HIT_MISSES: AtomicU64 = AtomicU64::new(0);
static STAT_FB_HIT_HITS: AtomicU64 = AtomicU64::new(0);
static STAT_FB_HIT_MISSES: AtomicU64 = AtomicU64::new(0);
static STAT_FB_STALE_OBJ_REJECTS: AtomicU64 = AtomicU64::new(0);

/// Telemetry snapshot for diagnostics and `cx_ffi` reporting.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PerfNetGuiStats {
    pub crc_fast_calls: u64,
    pub crc_fallback_calls: u64,
    pub uncompress_passed: u64,
    pub uncompress_rejected: u64,
    pub bubble_skipped_nameplates: u64,
    pub bubble_sweep_calls: u64,
    pub bubble_moved_total: u64,
    pub gui_hit_hits: u64,
    pub gui_hit_misses: u64,
    pub fb_hit_hits: u64,
    pub fb_hit_misses: u64,
    pub fb_stale_obj_rejects: u64,
    pub crc_table_state: u8,
    pub hooks_mask: u8,
    pub _pad0: [u8; 6],
}

/// Whether at least one `PerfNetGui` hook is currently armed.
#[inline]
pub fn is_armed() -> bool {
    HOOKS_MASK.load(Ordering::Acquire) != 0
}

/// Snapshot current lock-free telemetry counters.
pub fn stats() -> PerfNetGuiStats {
    PerfNetGuiStats {
        crc_fast_calls: STAT_CRC_FAST.load(Ordering::Relaxed),
        crc_fallback_calls: STAT_CRC_FALLBACK.load(Ordering::Relaxed),
        uncompress_passed: STAT_UNCOMP_PASSED.load(Ordering::Relaxed),
        uncompress_rejected: STAT_UNCOMP_REJECTED.load(Ordering::Relaxed),
        bubble_skipped_nameplates: STAT_BUBBLE_SKIPPED_NAMEPLATES.load(Ordering::Relaxed),
        bubble_sweep_calls: STAT_BUBBLE_SWEEP_CALLS.load(Ordering::Relaxed),
        bubble_moved_total: STAT_BUBBLE_MOVED_TOTAL.load(Ordering::Relaxed),
        gui_hit_hits: STAT_GUI_HIT_HITS.load(Ordering::Relaxed),
        gui_hit_misses: STAT_GUI_HIT_MISSES.load(Ordering::Relaxed),
        fb_hit_hits: STAT_FB_HIT_HITS.load(Ordering::Relaxed),
        fb_hit_misses: STAT_FB_HIT_MISSES.load(Ordering::Relaxed),
        fb_stale_obj_rejects: STAT_FB_STALE_OBJ_REJECTS.load(Ordering::Relaxed),
        crc_table_state: CRC_TABLE_STATE.load(Ordering::Acquire),
        hooks_mask: HOOKS_MASK.load(Ordering::Acquire),
        _pad0: [0; 6],
    }
}

/// Explicitly invalidate GUI and feedback memoization caches (e.g., on area change or menu toggle).
pub fn invalidate_all() {
    GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
    FB_EVENT_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Some(mut cache) = CACHE.try_lock() {
        cache.invalidate_all();
    }
}

/// Reset state, counters, and cached hooks for isolated unit/Miri tests.
pub fn reset_for_test() {
    APP_MGR_SYM.store(core::ptr::null_mut(), Ordering::Release);
    GUI_MAN_SYM.store(core::ptr::null_mut(), Ordering::Release);
    ORIG_CRC_BLOCK.store(core::ptr::null_mut(), Ordering::Release);
    ORIG_UNCOMPRESS.store(core::ptr::null_mut(), Ordering::Release);
    ORIG_BUMP_BUBBLES.store(core::ptr::null_mut(), Ordering::Release);
    ORIG_FB_DISPATCH.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_CLEANUP_DANGLING.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_ADD_PANEL.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_REMOVE_PANEL.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_GUI_HIT.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_WIN_MSG.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_FB_HOSTILE.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_FB_NON_HOSTILE.store(core::ptr::null_mut(), Ordering::Release);
    CHAT_BUBBLE_MODE_SYM.store(core::ptr::null_mut(), Ordering::Release);
    DO_BUBBLE_BUMP_SYM.store(core::ptr::null_mut(), Ordering::Release);
    ALL_BUBBLES_SYM.store(core::ptr::null_mut(), Ordering::Release);
    SET_POS_VEC_FN.store(core::ptr::null_mut(), Ordering::Release);

    CRC_TABLE_OFF.store(-1, Ordering::Release);
    BUBBLE_STATE_OFF.store(-1, Ordering::Release);
    BUBBLE_WIDTH_OFF.store(-1, Ordering::Release);
    BUBBLE_HEIGHT_OFF.store(-1, Ordering::Release);
    BUBBLE_ANCHOR_X_OFF.store(-1, Ordering::Release);
    BUBBLE_ANCHOR_Y_OFF.store(-1, Ordering::Release);
    BUBBLE_ANCHOR_Z_OFF.store(-1, Ordering::Release);
    CRC_TABLE_STATE.store(CRC_TABLE_UNVERIFIED, Ordering::Release);
    HOOKS_MASK.store(0, Ordering::Release);

    FRAME_GEN.store(0, Ordering::Release);
    GUI_EPOCH.store(1, Ordering::Release);
    FB_EVENT_EPOCH.store(1, Ordering::Release);
    CACHE.lock().invalidate_all();

    STAT_CRC_FAST.store(0, Ordering::Relaxed);
    STAT_CRC_FALLBACK.store(0, Ordering::Relaxed);
    STAT_UNCOMP_PASSED.store(0, Ordering::Relaxed);
    STAT_UNCOMP_REJECTED.store(0, Ordering::Relaxed);
    STAT_BUBBLE_SKIPPED_NAMEPLATES.store(0, Ordering::Relaxed);
    STAT_BUBBLE_SWEEP_CALLS.store(0, Ordering::Relaxed);
    STAT_BUBBLE_MOVED_TOTAL.store(0, Ordering::Relaxed);
    STAT_GUI_HIT_HITS.store(0, Ordering::Relaxed);
    STAT_GUI_HIT_MISSES.store(0, Ordering::Relaxed);
    STAT_FB_HIT_HITS.store(0, Ordering::Relaxed);
    STAT_FB_HIT_MISSES.store(0, Ordering::Relaxed);
    STAT_FB_STALE_OBJ_REJECTS.store(0, Ordering::Relaxed);
}

#[inline]
fn resolve_active_offset(reg: &BuildRegistry, cls: &[u8], field: &[u8]) -> Option<i32> {
    let (lin, win) = reg.offset_by_name(cls, field);
    if cfg!(target_os = "windows") {
        win
    } else {
        lin
    }
}

#[inline]
fn is_plausible_ptr(addr: usize) -> bool {
    addr >= MIN_VALID_PTR && addr <= usize::MAX - MIN_VALID_PTR
}

#[inline]
unsafe fn read_at_checked<T: Copy>(base: usize, off: usize) -> Option<T> {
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
fn store_sym_ptr(slot: &AtomicPtr<c_void>, addr: isize) -> bool {
    if addr > 0 {
        slot.store(
            core::ptr::with_exposed_provenance_mut(addr as usize),
            Ordering::Release,
        );
        true
    } else {
        slot.store(core::ptr::null_mut(), Ordering::Release);
        false
    }
}

// ---------------------------------------------------------------------------
// Hook 1: CNetLayerInternal::CRCBlock (Slice-by-8)
// ---------------------------------------------------------------------------

#[inline]
fn verify_engine_crc_table_once(this: isize) -> u8 {
    let st = CRC_TABLE_STATE.load(Ordering::Acquire);
    if st != CRC_TABLE_UNVERIFIED {
        return st;
    }
    let off = CRC_TABLE_OFF.load(Ordering::Acquire);
    if this == 0 || off < 0 {
        return CRC_TABLE_UNVERIFIED;
    }
    let Some(tbl_addr) = (this as usize).checked_add(off as usize) else {
        CRC_TABLE_STATE.store(CRC_TABLE_MISMATCH, Ordering::Release);
        return CRC_TABLE_MISMATCH;
    };
    if !is_plausible_ptr(tbl_addr) || (tbl_addr % core::mem::align_of::<u32>()) != 0 {
        CRC_TABLE_STATE.store(CRC_TABLE_MISMATCH, Ordering::Release);
        return CRC_TABLE_MISMATCH;
    }
    let ptr = core::ptr::with_exposed_provenance::<u32>(tbl_addr);
    let engine_t0 = unsafe { core::slice::from_raw_parts(ptr, CRC_TABLE_ENTRIES) };
    let next = if verify_crc_table(engine_t0) {
        CRC_TABLE_VERIFIED
    } else {
        CRC_TABLE_MISMATCH
    };
    CRC_TABLE_STATE.store(next, Ordering::Release);
    next
}

unsafe extern "C" fn on_crc_block(this: isize, data: *const u8, len: u32) -> u32 {
    if len == 0 || data.is_null() {
        return 0;
    }
    if K_NET_CRC.bool_or(true) && verify_engine_crc_table_once(this) == CRC_TABLE_VERIFIED {
        let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
        STAT_CRC_FAST.fetch_add(1, Ordering::Relaxed);
        return crc_slice8(slice);
    }
    STAT_CRC_FALLBACK.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) = unsafe { read_trampoline::<CrcBlockFn>(&ORIG_CRC_BLOCK) } {
        unsafe { orig(this, data, len) }
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// Hook 2: CNetLayerInternal::UncompressMessage (Pre-validation Guard)
// ---------------------------------------------------------------------------

unsafe extern "C" fn on_uncompress_message(
    this: isize,
    player_id: u32,
    data: *mut u8,
    size: u32,
) -> i32 {
    if this == 0 || data.is_null() {
        STAT_UNCOMP_REJECTED.fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    if K_NET_UNCOMPRESS_GUARD.bool_or(true) {
        let valid = if (size as usize) < FRAME_HEADER_LEN {
            validate_uncompress_header(player_id, &[], size)
        } else {
            let prefix_len = if size >= 16 { 16 } else { FRAME_HEADER_LEN };
            let prefix = unsafe { core::slice::from_raw_parts(data.cast_const(), prefix_len) };
            validate_uncompress_header(player_id, prefix, size)
        };
        if valid.ok == 0 {
            STAT_UNCOMP_REJECTED.fetch_add(1, Ordering::Relaxed);
            return 0;
        }
    }
    STAT_UNCOMP_PASSED.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) = unsafe { read_trampoline::<UncompressMessageFn>(&ORIG_UNCOMPRESS) } {
        unsafe { orig(this, player_id, data, size) }
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// Hook 3: CGuiInGamePopUpBubble::BumpAllBubbles (Sweep-and-Prune / Skip)
// ---------------------------------------------------------------------------

#[inline]
unsafe fn call_orig_bump_bubbles() {
    if let Some(orig) = unsafe { read_trampoline::<BumpAllBubblesFn>(&ORIG_BUMP_BUBBLES) } {
        unsafe { orig() };
    }
}

unsafe extern "C" fn on_bump_all_bubbles() {
    if nameplate::suppressing() {
        STAT_BUBBLE_SKIPPED_NAMEPLATES.fetch_add(1, Ordering::Relaxed);
        return;
    }
    unsafe { bump_all_bubbles_unsuppressed() };
}

unsafe fn bump_all_bubbles_unsuppressed() {
    if !K_BUBBLE_SWEEP.bool_or(true) {
        unsafe { call_orig_bump_bubbles() };
        return;
    }

    let mode_sym = CHAT_BUBBLE_MODE_SYM.load(Ordering::Acquire);
    let do_bump_sym = DO_BUBBLE_BUMP_SYM.load(Ordering::Acquire);
    let list_sym = ALL_BUBBLES_SYM.load(Ordering::Acquire);
    let Some(set_pos_vec) = (unsafe { read_trampoline::<SetPositionScreenVectorFn>(&SET_POS_VEC_FN) })
    else {
        unsafe { call_orig_bump_bubbles() };
        return;
    };
    let state_off = BUBBLE_STATE_OFF.load(Ordering::Acquire);
    let w_off = BUBBLE_WIDTH_OFF.load(Ordering::Acquire);
    let h_off = BUBBLE_HEIGHT_OFF.load(Ordering::Acquire);
    let x_off = BUBBLE_ANCHOR_X_OFF.load(Ordering::Acquire);
    let y_off = BUBBLE_ANCHOR_Y_OFF.load(Ordering::Acquire);
    let z_off = BUBBLE_ANCHOR_Z_OFF.load(Ordering::Acquire);
    if mode_sym.is_null()
        || do_bump_sym.is_null()
        || list_sym.is_null()
        || state_off < 0
        || w_off < 0
        || h_off < 0
        || x_off < 0
        || y_off < 0
        || z_off < 0
    {
        unsafe { call_orig_bump_bubbles() };
        return;
    }

    let chat_mode = unsafe { core::ptr::read_unaligned(mode_sym.cast::<i32>()) };
    let do_bump = unsafe { core::ptr::read_unaligned(do_bump_sym.cast::<i32>()) };
    if chat_mode == 0 || do_bump == 0 {
        return;
    }

    let arr = unsafe { core::ptr::read_unaligned(list_sym.cast::<ExoArrayRec>()) };
    if arr.items == 0 || !is_plausible_ptr(arr.items as usize) || arr.count <= 0 {
        return;
    }
    let count = arr.count as usize;
    if count > MAX_BUBBLES {
        unsafe { call_orig_bump_bubbles() };
        return;
    }

    // Fast path for a single bubble: still apply SetPositionScreenVector when active,
    // matching `CGuiInGamePopUpBubble::BumpAllBubbles` without touching any mutex or scratch.
    if count == 1 {
        let bp = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(arr.items as usize))
        };
        let bp_u = bp as usize;
        if is_plausible_ptr(bp_u) {
            if unsafe { read_at_checked::<i32>(bp_u, state_off as usize) } == Some(1) {
                if let (Some(ax), Some(ay), Some(az)) = (
                    unsafe { read_at_checked::<f32>(bp_u, x_off as usize) },
                    unsafe { read_at_checked::<f32>(bp_u, y_off as usize) },
                    unsafe { read_at_checked::<f32>(bp_u, z_off as usize) },
                ) {
                    let pos = Vec3 {
                        x: if ax.is_finite() { ax } else { 0.0 },
                        y: if ay.is_finite() { ay } else { 0.0 },
                        z: if az.is_finite() { az } else { 0.0 },
                    };
                    let arg = unsafe { VectorArg::of(&pos) };
                    unsafe { set_pos_vec(bp, arg) };
                }
            }
        }
        STAT_BUBBLE_SWEEP_CALLS.fetch_add(1, Ordering::Relaxed);
        return;
    }

    // Take reusable work buffer out of the spin mutex before any engine calls (re-entrancy safe).
    let work_opt = bubble_work_lock()
        .try_lock()
        .and_then(|mut guard| guard.take());
    let Some(mut work) = work_opt else {
        unsafe { call_orig_bump_bubbles() };
        return;
    };

    work.rects.clear();
    work.ptrs.clear();
    work.orig_ax.clear();
    work.orig_ay.clear();
    work.orig_ix.clear();
    work.orig_iy.clear();
    work.anchor_z.clear();

    let items_base = arr.items as usize;
    for i in 0..count {
        let Some(elem_addr) = items_base.checked_add(i * core::mem::size_of::<isize>()) else {
            break;
        };
        if !is_plausible_ptr(elem_addr) {
            break;
        }
        let bp = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(elem_addr))
        };
        let bp_u = bp as usize;
        let push_inactive = |work: &mut BubbleWork| {
            work.rects.push(BubbleRect::default());
            work.ptrs.push(0);
            work.orig_ax.push(0.0);
            work.orig_ay.push(0.0);
            work.orig_ix.push(0);
            work.orig_iy.push(0);
            work.anchor_z.push(0.0);
        };
        if !is_plausible_ptr(bp_u) {
            push_inactive(&mut work);
            continue;
        }
        if unsafe { read_at_checked::<i32>(bp_u, state_off as usize) } != Some(1) {
            push_inactive(&mut work);
            continue;
        }
        let (Some(ax), Some(ay), Some(az), Some(bw), Some(bh)) = (
            unsafe { read_at_checked::<f32>(bp_u, x_off as usize) },
            unsafe { read_at_checked::<f32>(bp_u, y_off as usize) },
            unsafe { read_at_checked::<f32>(bp_u, z_off as usize) },
            unsafe { read_at_checked::<f32>(bp_u, w_off as usize) },
            unsafe { read_at_checked::<f32>(bp_u, h_off as usize) },
        ) else {
            push_inactive(&mut work);
            continue;
        };
        let rect = bubble_from_f32(ax, ay, bw, bh, true);
        let safe_ax = if ax.is_finite() { ax } else { 0.0 };
        let safe_ay = if ay.is_finite() { ay } else { 0.0 };
        work.orig_ix.push(rect.x);
        work.orig_iy.push(rect.y);
        work.rects.push(rect);
        work.ptrs.push(bp);
        work.orig_ax.push(safe_ax);
        work.orig_ay.push(safe_ay);
        work.anchor_z.push(if az.is_finite() { az } else { 0.0 });
    }

    let pad_x = bubble_pad_for_mode(chat_mode);
    let moved = bump_bubbles_sweep_with_scratch(&mut work.rects, pad_x, &mut work.scratch);
    STAT_BUBBLE_SWEEP_CALLS.fetch_add(1, Ordering::Relaxed);
    STAT_BUBBLE_MOVED_TOTAL.fetch_add(moved as u64, Ordering::Relaxed);

    // Write back bumped anchors and apply SetPositionScreenVector for EVERY active bubble
    // (moved or unmoved) with zero mutexes held, preserving exact vanilla Update -> Bump flow.
    let n = work.rects.len();
    for i in 0..n {
        let bp = work.ptrs[i];
        let bp_u = bp as usize;
        if !is_plausible_ptr(bp_u) {
            continue;
        }
        let (fx, fy) = if work.rects[i].moved != 0 {
            let nx = work.orig_ax[i] + (work.rects[i].x - work.orig_ix[i]) as f32;
            let ny = work.orig_ay[i] + (work.rects[i].y - work.orig_iy[i]) as f32;
            if let (Some(xa), Some(ya)) = (
                bp_u.checked_add(x_off as usize),
                bp_u.checked_add(y_off as usize),
            ) {
                unsafe {
                    core::ptr::write_unaligned(
                        core::ptr::with_exposed_provenance_mut::<f32>(xa),
                        nx,
                    );
                    core::ptr::write_unaligned(
                        core::ptr::with_exposed_provenance_mut::<f32>(ya),
                        ny,
                    );
                }
            }
            (nx, ny)
        } else {
            (work.orig_ax[i], work.orig_ay[i])
        };
        let pos = Vec3 {
            x: fx,
            y: fy,
            z: work.anchor_z[i],
        };
        let arg = unsafe { VectorArg::of(&pos) };
        unsafe { set_pos_vec(bp, arg) };
    }

    *bubble_work_lock().lock() = Some(work);
}

// ---------------------------------------------------------------------------
// Hook 4: CGuiMan::GuiObjectHitCheck Memoization + Invalidators
// ---------------------------------------------------------------------------

unsafe extern "C" fn on_frame_start(_ctx: usize) {
    FRAME_GEN.fetch_add(1, Ordering::AcqRel);
    GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Some(mut cache) = CACHE.try_lock() {
        cache.invalidate_gui();
    }
}

unsafe extern "C" fn on_win_message_observer(ev: isize) -> i32 {
    if ev != 0 {
        let ty = unsafe { SdlRawEvent::new(ev).ev_type() };
        match ty {
            SDL_MOUSEBUTTONDOWN | SDL_MOUSEBUTTONUP | SDL_KEYDOWN | SDL_KEYUP | SDL_WINDOWEVENT => {
                GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
                FB_EVENT_EPOCH.fetch_add(1, Ordering::AcqRel);
            }
            SDL_MOUSEWHEEL | SDL_TEXTINPUT => {
                GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
            }
            _ => {}
        }
    }
    if let Some(next) = unsafe { read_slot::<fns::WinMessageHandlerFn>(&NEXT_WIN_MSG) } {
        unsafe { next(ev) }
    } else {
        0
    }
}

unsafe extern "C" fn on_cleanup_dangling_pointers(this: isize, obj: isize) {
    GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Some(mut cache) = CACHE.try_lock() {
        cache.invalidate_gui();
    }
    if let Some(next) = unsafe { read_slot::<CleanupDanglingPointersFn>(&NEXT_CLEANUP_DANGLING) } {
        unsafe { next(this, obj) };
    }
    GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Some(mut cache) = CACHE.try_lock() {
        cache.invalidate_gui();
    }
}

unsafe extern "C" fn on_add_panel(this: isize, panel: isize) {
    GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Some(mut cache) = CACHE.try_lock() {
        cache.invalidate_gui();
    }
    if let Some(next) = unsafe { read_slot::<PanelListMutationFn>(&NEXT_ADD_PANEL) } {
        unsafe { next(this, panel) };
    }
    GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Some(mut cache) = CACHE.try_lock() {
        cache.invalidate_gui();
    }
}

unsafe extern "C" fn on_remove_panel(this: isize, panel: isize) {
    GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Some(mut cache) = CACHE.try_lock() {
        cache.invalidate_gui();
    }
    if let Some(next) = unsafe { read_slot::<PanelListMutationFn>(&NEXT_REMOVE_PANEL) } {
        unsafe { next(this, panel) };
    }
    GUI_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Some(mut cache) = CACHE.try_lock() {
        cache.invalidate_gui();
    }
}

#[derive(Copy, Clone, Debug)]
struct GuiManOffsets {
    modal_count: usize,
    mouse_capture: usize,
    hit_object: usize,
}

impl GuiManOffsets {
    #[inline]
    fn from_builds() -> Option<Self> {
        let reg = builds::global();
        if !reg.has_offset(LayoutId::GuiManModalCount)
            || !reg.has_offset(LayoutId::GuiManCapture)
            || !reg.has_offset(LayoutId::GuiManHitObject)
        {
            return None;
        }
        let modal_count = reg.offset(LayoutId::GuiManModalCount);
        let mouse_capture = reg.offset(LayoutId::GuiManCapture);
        let hit_object = reg.offset(LayoutId::GuiManHitObject);
        if modal_count < 0 || mouse_capture < 0 || hit_object < 0 {
            return None;
        }
        Some(Self {
            modal_count: modal_count as usize,
            mouse_capture: mouse_capture as usize,
            hit_object: hit_object as usize,
        })
    }
}

unsafe fn gui_object_hit_check_with_offsets(
    self_ptr: isize,
    x: i32,
    y: i32,
    fresh: i32,
    mask: i32,
    off: Option<&GuiManOffsets>,
) -> isize {
    let Some(next) = (unsafe { read_slot::<fns::GuiObjectHitCheckFn>(&NEXT_GUI_HIT) }) else {
        return 0;
    };
    let base = self_ptr as usize;
    let Some(o) = off else {
        return unsafe { next(self_ptr, x, y, fresh, mask) };
    };
    if !K_GUI_HIT_MEMO.bool_or(true) || !is_plausible_ptr(base) {
        return unsafe { next(self_ptr, x, y, fresh, mask) };
    }

    let (Some(modal_count), Some(mouse_capture), Some(engine_hit)) = (
        unsafe { read_at_checked::<i32>(base, o.modal_count) },
        unsafe { read_at_checked::<isize>(base, o.mouse_capture) }.map(|v| v as usize),
        unsafe { read_at_checked::<isize>(base, o.hit_object) }.map(|v| v as usize),
    ) else {
        return unsafe { next(self_ptr, x, y, fresh, mask) };
    };
    let epoch = GUI_EPOCH.load(Ordering::Acquire);

    let key = GuiHitKey {
        x,
        y,
        filter_mask: mask,
        modal_count,
        gui_epoch: epoch,
        mouse_capture,
    };

    if fresh == 0 {
        let hit = CACHE.lock().lookup_gui(key, fresh, engine_hit);
        if let Some(cached_ptr) = hit {
            STAT_GUI_HIT_HITS.fetch_add(1, Ordering::Relaxed);
            return cached_ptr as isize;
        }
    }

    STAT_GUI_HIT_MISSES.fetch_add(1, Ordering::Relaxed);
    let result = unsafe { next(self_ptr, x, y, fresh, mask) };

    if GUI_EPOCH.load(Ordering::Acquire) == epoch {
        if let (Some(post_modal), Some(post_capture)) = (
            unsafe { read_at_checked::<i32>(base, o.modal_count) },
            unsafe { read_at_checked::<isize>(base, o.mouse_capture) }.map(|v| v as usize),
        ) {
            if post_modal == modal_count && post_capture == mouse_capture {
                CACHE.lock().store_gui(key, result as usize);
            }
        }
    }
    result
}

unsafe extern "C" fn on_gui_object_hit_check(
    self_ptr: isize,
    x: i32,
    y: i32,
    fresh: i32,
    mask: i32,
) -> isize {
    let off = GuiManOffsets::from_builds();
    unsafe { gui_object_hit_check_with_offsets(self_ptr, x, y, fresh, mask, off.as_ref()) }
}

// ---------------------------------------------------------------------------
// Hook 5: CClientExoAppInternal::FeedbackHitCheck* Memoization
// ---------------------------------------------------------------------------

#[inline]
unsafe fn read_feedback_key(mode: u8, extra_arg: i32) -> Option<(FeedbackHitKey, isize)> {
    let gui_sym = GUI_MAN_SYM.load(Ordering::Acquire);
    if gui_sym.is_null() {
        return None;
    }
    let gm_ptr = unsafe { core::ptr::read_unaligned(gui_sym.cast::<isize>()) };
    if gm_ptr == 0 {
        return None;
    }
    let app_ptr = unsafe { live_exo_app(&APP_MGR_SYM) };
    if app_ptr == 0 {
        return None;
    }
    let module = unsafe { live_module(&APP_MGR_SYM) };
    if module.is_null() {
        return None;
    }
    let area = unsafe { module.current_area() };
    let cam = unsafe { module.camera() };
    if area.is_null() || cam.is_null() {
        return None;
    }
    let pos = unsafe { cam.pos() };
    let rot = unsafe { cam.rot() };
    let fov = unsafe { cam.view_angle() };
    if !pos.x.is_finite()
        || !pos.y.is_finite()
        || !pos.z.is_finite()
        || !rot.w.is_finite()
        || !rot.x.is_finite()
        || !rot.y.is_finite()
        || !rot.z.is_finite()
        || !fov.is_finite()
    {
        return None;
    }

    let gm = CGuiMan::new(gm_ptr);
    let mouse_x = unsafe { gm.mouse_x() };
    let mouse_y = unsafe { gm.mouse_y() };
    let pose_bits = hash_camera_pose_bits(
        [pos.x.to_bits(), pos.y.to_bits(), pos.z.to_bits()],
        [
            rot.w.to_bits(),
            rot.x.to_bits(),
            rot.y.to_bits(),
            rot.z.to_bits(),
        ],
        fov.to_bits(),
    );
    let area_epoch = (area.ptr as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15u64)
        ^ FB_EVENT_EPOCH.load(Ordering::Acquire);

    Some((
        FeedbackHitKey {
            mouse_x,
            mouse_y,
            camera_pose_bits: pose_bits,
            area_epoch,
            extra_arg,
            mode,
            _pad0: [0; 3],
        },
        app_ptr,
    ))
}

/// Verify a cached non-null `CNWCObject*` is still alive, non-retired, and mapped to `expected_id`.
#[inline]
unsafe fn verify_cached_nwc_object_live(app_ptr: isize, obj_ptr: usize, expected_id: u32) -> bool {
    if obj_ptr == 0 {
        return true;
    }
    if app_ptr == 0 || expected_id == OBJECT_INVALID {
        return false;
    }
    let Some(go) = (unsafe { CClientExoApp::new(app_ptr).get_game_object(expected_id) }) else {
        return false;
    };
    if go.is_null() {
        return false;
    }
    let nwc = unsafe { go.as_nwc_object() };
    !nwc.is_null() && (nwc.ptr as usize) == obj_ptr && unsafe { nwc.retired() == 0 }
}

#[inline]
unsafe fn read_live_nwc_meta(hit_obj_ptr: isize) -> Option<(i32, u32)> {
    if !is_plausible_ptr(hit_obj_ptr as usize) {
        return None;
    }
    let reg = builds::global();
    if !reg.has_offset(LayoutId::ObjRetired) || !reg.has_offset(LayoutId::ObjId) {
        return None;
    }
    let nwc = CNWCObject::new(hit_obj_ptr);
    Some((unsafe { nwc.retired() }, unsafe { nwc.id() }))
}

struct FeedbackEnv {
    in_world: bool,
    read_key: unsafe fn(u8, i32) -> Option<(FeedbackHitKey, isize)>,
    verify_live: unsafe fn(isize, usize, u32) -> bool,
    read_obj_meta: unsafe fn(isize) -> Option<(i32, u32)>,
}

#[inline]
unsafe fn handle_feedback_hit_core(
    mode: u8,
    app_internal: isize,
    obj: *mut isize,
    point: isize,
    p3: *mut i32,
    p4: i32,
    callee: FeedbackDispatchFn,
    env: &FeedbackEnv,
) -> i32 {
    if !K_FEEDBACK_MEMO.bool_or(true)
        || app_internal == 0
        || !env.in_world
        || mouse_look::target_fire_in_flight()
        || mouse_look::action_held()
    {
        return unsafe { callee(app_internal, obj, point, p3, p4) };
    }

    // In fallback `FeedbackHitCheck` dispatch mode, skip caching while an action-target
    // cursor is active so hostile vs non-hostile target mode transitions never alias.
    if mode == FEEDBACK_MODE_DISPATCH && builds::global().has_offset(LayoutId::InternalActionTarget)
    {
        let at = unsafe { CClientExoAppInternal::new(app_internal).action_target() };
        if !at.is_null() {
            return unsafe { callee(app_internal, obj, point, p3, p4) };
        }
    }

    let raw_ttl = K_FEEDBACK_TTL_MS.i32_or(DEFAULT_FEEDBACK_TTL_MS as i32);
    if raw_ttl <= 0 {
        return unsafe { callee(app_internal, obj, point, p3, p4) };
    }
    let ttl_ms = (raw_ttl as u64).min(MAX_FEEDBACK_TTL_MS);

    let Some((key, app_ptr)) = (unsafe { (env.read_key)(mode, p4) }) else {
        return unsafe { callee(app_internal, obj, point, p3, p4) };
    };

    let now_ms = clock::monotonic_ms();
    let frame_gen = FRAME_GEN.load(Ordering::Acquire);
    let pre_event_epoch = FB_EVENT_EPOCH.load(Ordering::Acquire);

    let cached = CACHE.lock().lookup_feedback(
        key,
        now_ms,
        ttl_ms,
        frame_gen,
        DEFAULT_FEEDBACK_MAX_FRAME_AGE,
    );

    if let Some(res) = cached {
        if res.verdict == 0 {
            // On a cached miss (`verdict == 0`), leave caller out-params untouched (matching
            // engine miss semantics and avoiding uninitialized writes/reads).
            STAT_FB_HIT_HITS.fetch_add(1, Ordering::Relaxed);
            return 0;
        }
        let outputs_compatible = (obj.is_null() || res.has_obj != 0)
            && (point == 0 || res.has_point != 0)
            && (p3.is_null() || res.has_out_flag != 0);
        if outputs_compatible {
            let live_ok =
                unsafe { (env.verify_live)(app_ptr, res.hit_obj_ptr, res.hit_obj_id) };
            if live_ok {
                if !obj.is_null() {
                    unsafe { core::ptr::write_unaligned(obj, res.hit_obj_ptr as isize) };
                }
                if point != 0 && is_plausible_ptr(point as usize) {
                    let pt = Vec3 {
                        x: f32::from_bits(res.hit_point_bits[0]),
                        y: f32::from_bits(res.hit_point_bits[1]),
                        z: f32::from_bits(res.hit_point_bits[2]),
                    };
                    unsafe {
                        core::ptr::write_unaligned(
                            core::ptr::with_exposed_provenance_mut::<Vec3>(point as usize),
                            pt,
                        );
                    }
                }
                if !p3.is_null() {
                    unsafe { core::ptr::write_unaligned(p3, res.out_flag) };
                }
                STAT_FB_HIT_HITS.fetch_add(1, Ordering::Relaxed);
                return res.verdict;
            }
            STAT_FB_STALE_OBJ_REJECTS.fetch_add(1, Ordering::Relaxed);
            CACHE.lock().invalidate_feedback();
        }
    }

    STAT_FB_HIT_MISSES.fetch_add(1, Ordering::Relaxed);
    let verdict = unsafe { callee(app_internal, obj, point, p3, p4) };

    // Do not cache if an invalidation occurred mid-call, an object is already retired,
    // or the engine wrote non-finite coordinates (e.g., degenerate ray in drag-select mode).
    if FB_EVENT_EPOCH.load(Ordering::Acquire) != pre_event_epoch {
        return verdict;
    }

    // NEVER read `*obj`, `*point`, or `*p3` when `verdict == 0`: on a miss the engine leaves
    // caller out-parameters uninitialized! Cache the miss itself without touching out-params.
    if verdict == 0 {
        let miss_result = FeedbackHitResult {
            verdict: 0,
            hit_obj_ptr: 0,
            hit_obj_id: OBJECT_INVALID,
            hit_point_bits: [0; 3],
            out_flag: 0,
            has_obj: 0,
            has_out_flag: 0,
            has_point: 0,
            _pad0: 0,
        };
        CACHE
            .lock()
            .store_feedback(key, miss_result, clock::monotonic_ms(), frame_gen);
        return 0;
    }

    let (has_obj, hit_obj_ptr) = if !obj.is_null() {
        (1u8, unsafe { core::ptr::read_unaligned(obj) })
    } else {
        (0u8, 0)
    };
    let mut hit_obj_id = OBJECT_INVALID;
    if hit_obj_ptr != 0 {
        let Some((retired, obj_id)) = (unsafe { (env.read_obj_meta)(hit_obj_ptr) }) else {
            return verdict;
        };
        if retired != 0 {
            return verdict;
        }
        hit_obj_id = obj_id;
    }

    let mut hit_point_bits = [0u32; 3];
    let has_point = if point != 0 {
        if !is_plausible_ptr(point as usize) {
            return verdict;
        }
        let pt = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<Vec3>(point as usize))
        };
        if !pt.x.is_finite() || !pt.y.is_finite() || !pt.z.is_finite() {
            return verdict;
        }
        hit_point_bits = [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()];
        1u8
    } else {
        0u8
    };

    let (has_out_flag, out_flag) = if !p3.is_null() {
        (1u8, unsafe { core::ptr::read_unaligned(p3) })
    } else {
        (0u8, 0)
    };

    let result = FeedbackHitResult {
        verdict,
        hit_obj_ptr: hit_obj_ptr as usize,
        hit_obj_id,
        hit_point_bits,
        out_flag,
        has_obj,
        has_out_flag,
        has_point,
        _pad0: 0,
    };
    CACHE
        .lock()
        .store_feedback(key, result, clock::monotonic_ms(), frame_gen);
    verdict
}

#[inline]
unsafe fn handle_feedback_hit(
    mode: u8,
    app_internal: isize,
    obj: *mut isize,
    point: isize,
    p3: *mut i32,
    p4: i32,
    callee: FeedbackDispatchFn,
) -> i32 {
    let env = FeedbackEnv {
        in_world: game_gate::in_world(),
        read_key: read_feedback_key,
        verify_live: verify_cached_nwc_object_live,
        read_obj_meta: read_live_nwc_meta,
    };
    unsafe { handle_feedback_hit_core(mode, app_internal, obj, point, p3, p4, callee, &env) }
}

unsafe extern "C" fn on_fb_hostile(
    app_internal: isize,
    obj: *mut isize,
    point: isize,
    p3: *mut i32,
    p4: i32,
) -> i32 {
    let Some(next) = (unsafe { read_slot::<fns::FeedbackHitCheckHostileFn>(&NEXT_FB_HOSTILE) })
    else {
        return 0;
    };
    unsafe { handle_feedback_hit(FEEDBACK_MODE_HOSTILE, app_internal, obj, point, p3, p4, next) }
}

unsafe extern "C" fn on_fb_non_hostile(
    app_internal: isize,
    obj: *mut isize,
    point: isize,
    p3: *mut i32,
    p4: i32,
) -> i32 {
    let Some(next) =
        (unsafe { read_slot::<fns::FeedbackHitCheckNonHostileFn>(&NEXT_FB_NON_HOSTILE) })
    else {
        return 0;
    };
    unsafe {
        handle_feedback_hit(
            FEEDBACK_MODE_NON_HOSTILE,
            app_internal,
            obj,
            point,
            p3,
            p4,
            next,
        )
    }
}

unsafe extern "C" fn on_fb_dispatch(
    app_internal: isize,
    obj: *mut isize,
    point: isize,
    p3: *mut i32,
    p4: i32,
) -> i32 {
    let Some(orig) = (unsafe { read_trampoline::<FeedbackDispatchFn>(&ORIG_FB_DISPATCH) }) else {
        return 0;
    };
    unsafe { handle_feedback_hit(FEEDBACK_MODE_DISPATCH, app_internal, obj, point, p3, p4, orig) }
}

// ---------------------------------------------------------------------------
// Initialization & RustService registration
// ---------------------------------------------------------------------------

/// Install all available network CRC, decompression guard, GUI hit-check memoization,
/// feedback hit-check memoization, and popup-bubble sweep-and-prune hooks.
pub fn init(ctx: &mut HostContext<'_>) -> u8 {
    let mut mask: u8 = 0;

    let _ = store_sym_ptr(&APP_MGR_SYM, ctx.symbols.resolve(ctx.builds, SymId::AppManager));
    let _ = store_sym_ptr(&GUI_MAN_SYM, ctx.symbols.resolve(ctx.builds, SymId::GuiMan));

    // 1. CNetLayerInternal::CRCBlock
    let crc_off = resolve_active_offset(ctx.builds, b"CNetLayerInternal", b"crcTable").or_else(
        || {
            if !cfg!(target_os = "windows") && ctx.builds.current_name() == "8193.37-17" {
                Some(LINUX_8193_37_17_CRC_TABLE_OFF)
            } else {
                None
            }
        },
    );
    CRC_TABLE_OFF.store(crc_off.unwrap_or(-1), Ordering::Release);
    CRC_TABLE_STATE.store(CRC_TABLE_UNVERIFIED, Ordering::Release);

    let crc_target = ctx.symbols.resolve_by_name(ctx.builds, SYM_CRC_BLOCK);
    if crc_target > 0 {
        let mut rc = 0;
        let orig = ctx.hooks.install_at(
            crc_target,
            on_crc_block as *const () as usize as isize,
            &mut rc,
        );
        if store_trampoline(&ORIG_CRC_BLOCK, orig) {
            mask |= HOOK_BIT_CRC_BLOCK;
        }
    }

    // 2. CNetLayerInternal::UncompressMessage
    let uncomp_target = ctx
        .symbols
        .resolve_by_name(ctx.builds, SYM_UNCOMPRESS_MESSAGE);
    if uncomp_target > 0 {
        let mut rc = 0;
        let orig = ctx.hooks.install_at(
            uncomp_target,
            on_uncompress_message as *const () as usize as isize,
            &mut rc,
        );
        if store_trampoline(&ORIG_UNCOMPRESS, orig) {
            mask |= HOOK_BIT_UNCOMPRESS;
        }
    }

    // 3. CGuiInGamePopUpBubble::BumpAllBubbles
    let _ = store_sym_ptr(
        &CHAT_BUBBLE_MODE_SYM,
        ctx.symbols.resolve_by_name(ctx.builds, SYM_CHAT_BUBBLE_MODE),
    );
    let _ = store_sym_ptr(
        &DO_BUBBLE_BUMP_SYM,
        ctx.symbols.resolve_by_name(ctx.builds, SYM_DO_BUBBLE_BUMP),
    );
    let _ = store_sym_ptr(
        &ALL_BUBBLES_SYM,
        ctx.symbols
            .resolve_by_name(ctx.builds, SYM_ALL_INGAME_BUBBLES),
    );
    let _ = store_sym_ptr(
        &SET_POS_VEC_FN,
        ctx.symbols
            .resolve_by_name(ctx.builds, SYM_SET_POS_SCREEN_VEC),
    );

    let text_str_ok = ctx.builds.has_offset(LayoutId::TextBubbleString);
    let text_str_off = ctx.builds.offset(LayoutId::TextBubbleString) as i32;
    let state_off = ctx
        .builds
        .has_offset(LayoutId::GuiPanelState)
        .then_some(ctx.builds.offset(LayoutId::GuiPanelState) as i32);
    let x_off = ctx
        .builds
        .has_offset(LayoutId::BubbleAnchorX)
        .then_some(ctx.builds.offset(LayoutId::BubbleAnchorX) as i32);
    let y_off = ctx
        .builds
        .has_offset(LayoutId::BubbleAnchorY)
        .then_some(ctx.builds.offset(LayoutId::BubbleAnchorY) as i32);
    let w_off = resolve_active_offset(ctx.builds, b"CGuiTextBubble", b"width")
        .or_else(|| text_str_ok.then_some(text_str_off + 8));
    let h_off = resolve_active_offset(ctx.builds, b"CGuiTextBubble", b"height")
        .or_else(|| text_str_ok.then_some(text_str_off + 12));
    let z_off = resolve_active_offset(ctx.builds, b"CGuiInGamePopUpBubble", b"anchorZ")
        .or_else(|| y_off.map(|y| y + 4));
    BUBBLE_STATE_OFF.store(state_off.unwrap_or(-1), Ordering::Release);
    BUBBLE_ANCHOR_X_OFF.store(x_off.unwrap_or(-1), Ordering::Release);
    BUBBLE_ANCHOR_Y_OFF.store(y_off.unwrap_or(-1), Ordering::Release);
    BUBBLE_WIDTH_OFF.store(w_off.unwrap_or(-1), Ordering::Release);
    BUBBLE_HEIGHT_OFF.store(h_off.unwrap_or(-1), Ordering::Release);
    BUBBLE_ANCHOR_Z_OFF.store(z_off.unwrap_or(-1), Ordering::Release);

    let bump_target = ctx.symbols.resolve_by_name(ctx.builds, SYM_BUMP_ALL_BUBBLES);
    if bump_target > 0 && state_off.is_some() && x_off.is_some() && y_off.is_some() {
        // Pre-warm reusable scratch allocation outside hot loop.
        let _ = bubble_work_lock();
        let mut rc = 0;
        let orig = ctx.hooks.install_at(
            bump_target,
            on_bump_all_bubbles as *const () as usize as isize,
            &mut rc,
        );
        if store_trampoline(&ORIG_BUMP_BUBBLES, orig) {
            mask |= HOOK_BIT_BUMP_BUBBLES;
        }
    }

    // 4. GUI/event/panel invalidators first; only arm `CGuiMan::GuiObjectHitCheck` when
    // all required invalidation hooks actually installed so the cache can never serve stale widgets.
    let win_slot = ctx.hooks.chain_sym(
        SymId::WinMessageHandler,
        on_win_message_observer as *const () as usize as isize,
        WIN_MSG_OBSERVER_PRIORITY,
    );
    let ok_win = !win_slot.is_null();
    if ok_win {
        NEXT_WIN_MSG.store(win_slot.cast::<c_void>(), Ordering::Release);
        mask |= HOOK_BIT_WIN_OBSERVER;
    }

    let cleanup_target = ctx.symbols.resolve_by_name(ctx.builds, SYM_CLEANUP_DANGLING);
    let mut ok_cleanup = false;
    if cleanup_target > 0 {
        let mut layer = 0;
        let slot = ctx.hooks.chain_at(
            cleanup_target,
            on_cleanup_dangling_pointers as *const () as usize as isize,
            GUI_HIT_CHAIN_PRIORITY,
            &mut layer,
        );
        if !slot.is_null() {
            NEXT_CLEANUP_DANGLING.store(slot.cast::<c_void>(), Ordering::Release);
            mask |= HOOK_BIT_CLEANUP_DANGLING;
            ok_cleanup = true;
        }
    }

    let add_panel_target = ctx.symbols.resolve_by_name(ctx.builds, SYM_ADD_PANEL);
    let mut ok_add_panel = false;
    if add_panel_target > 0 {
        let mut layer = 0;
        let slot = ctx.hooks.chain_at(
            add_panel_target,
            on_add_panel as *const () as usize as isize,
            GUI_HIT_CHAIN_PRIORITY,
            &mut layer,
        );
        if !slot.is_null() {
            NEXT_ADD_PANEL.store(slot.cast::<c_void>(), Ordering::Release);
            ok_add_panel = true;
        }
    }

    let remove_panel_target = ctx.symbols.resolve_by_name(ctx.builds, SYM_REMOVE_PANEL);
    let mut ok_remove_panel = false;
    if remove_panel_target > 0 {
        let mut layer = 0;
        let slot = ctx.hooks.chain_at(
            remove_panel_target,
            on_remove_panel as *const () as usize as isize,
            GUI_HIT_CHAIN_PRIORITY,
            &mut layer,
        );
        if !slot.is_null() {
            NEXT_REMOVE_PANEL.store(slot.cast::<c_void>(), Ordering::Release);
            ok_remove_panel = true;
        }
    }

    let gui_classes_ok = ctx.builds.has_offset(LayoutId::GuiManModalCount)
        && ctx.builds.has_offset(LayoutId::GuiManHitObject)
        && ctx.builds.has_offset(LayoutId::GuiManCapture);
    if gui_classes_ok && ok_win && ok_cleanup && ok_add_panel && ok_remove_panel {
        let hit_slot = ctx.hooks.chain_sym(
            SymId::GuiObjectHitCheck,
            on_gui_object_hit_check as *const () as usize as isize,
            GUI_HIT_CHAIN_PRIORITY,
        );
        if !hit_slot.is_null() {
            NEXT_GUI_HIT.store(hit_slot.cast::<c_void>(), Ordering::Release);
            mask |= HOOK_BIT_GUI_HIT;
        }
    }

    // 5. CClientExoAppInternal::FeedbackHitCheck* (chained @ -10, or Linux dispatcher fallback)
    let fb_layout_ok = ctx.builds.has_offset(LayoutId::GuiManMouseX)
        && ctx.builds.has_offset(LayoutId::GuiManMouseY)
        && ctx.builds.has_offset(LayoutId::ModuleCurrentArea)
        && ctx.builds.has_offset(LayoutId::ModuleCamera)
        && ctx.builds.has_offset(LayoutId::CamPos)
        && ctx.builds.has_offset(LayoutId::CamRot)
        && ctx.builds.has_offset(LayoutId::CamViewAngle)
        && ctx.builds.has_offset(LayoutId::ObjId)
        && ctx.builds.has_offset(LayoutId::ObjRetired)
        && ctx.symbols.resolve(ctx.builds, SymId::GetGameObject) > 0
        && ctx.symbols.resolve(ctx.builds, SymId::GetModule) > 0;
    if fb_layout_ok {
        let h_slot = ctx.hooks.chain_sym(
            SymId::FeedbackHitCheckHostile,
            on_fb_hostile as *const () as usize as isize,
            FB_HIT_CHAIN_PRIORITY,
        );
        let nh_slot = ctx.hooks.chain_sym(
            SymId::FeedbackHitCheckNonHostile,
            on_fb_non_hostile as *const () as usize as isize,
            FB_HIT_CHAIN_PRIORITY,
        );
        if !h_slot.is_null() {
            NEXT_FB_HOSTILE.store(h_slot.cast::<c_void>(), Ordering::Release);
            mask |= HOOK_BIT_FB_HIT;
        }
        if !nh_slot.is_null() {
            NEXT_FB_NON_HOSTILE.store(nh_slot.cast::<c_void>(), Ordering::Release);
            mask |= HOOK_BIT_FB_HIT;
        }
        if h_slot.is_null() && nh_slot.is_null() {
            let disp_target = ctx.symbols.resolve_by_name(ctx.builds, SYM_FEEDBACK_DISPATCH);
            if disp_target > 0 {
                let mut rc = 0;
                let orig = ctx.hooks.install_at(
                    disp_target,
                    on_fb_dispatch as *const () as usize as isize,
                    &mut rc,
                );
                if store_trampoline(&ORIG_FB_DISPATCH, orig) {
                    mask |= HOOK_BIT_FB_HIT;
                }
            }
        }
    }

    if mask != 0 {
        let _ = ctx.frames.register_native(
            PHASE_START,
            FRAME_INVALIDATE_PRIORITY,
            on_frame_start,
            0,
            "PerfNetGui.FrameEdge",
        );
    }

    HOOKS_MASK.store(mask, Ordering::Release);
    if mask != 0 {
        ctx.log.info(&format!("PerfNetGui: active (mask=0x{mask:02x})"));
    }
    mask
}

/// Pure-Rust `RustService` wrapper for `PerfNetGui`.
pub struct PerfNetGuiService;

impl RustService for PerfNetGuiService {
    fn name(&self) -> &'static str {
        "PerfNetGui"
    }

    fn init_order(&self) -> i32 {
        // Run after `mouse_look` so single-owner pick hooks (if not yet chained) are never blocked.
        200
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let _ = init(ctx);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::net_crc::{CRC_TABLES, FLAG_COMPRESSED, MAX_UNCOMPRESSED_PACKET, crc_reference};

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());
    static MOCK_UNCOMP_CALLS: AtomicU64 = AtomicU64::new(0);
    static MOCK_CRC_FALLBACK_CALLS: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" fn mock_uncompress(
        _this: isize,
        _player_id: u32,
        _data: *mut u8,
        _size: u32,
    ) -> i32 {
        MOCK_UNCOMP_CALLS.fetch_add(1, Ordering::Relaxed);
        1
    }

    unsafe extern "C" fn mock_crc_orig(_this: isize, _data: *const u8, _len: u32) -> u32 {
        MOCK_CRC_FALLBACK_CALLS.fetch_add(1, Ordering::Relaxed);
        0xDEAD_BEEF
    }

    #[test]
    #[allow(unused_assignments)]
    fn crc_block_hook_verifies_engine_table_and_matches_reference() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        MOCK_CRC_FALLBACK_CALLS.store(0, Ordering::Relaxed);
        assert!(store_trampoline(
            &ORIG_CRC_BLOCK,
            mock_crc_orig as *const () as usize as isize
        ));

        #[repr(align(4))]
        struct FakeNetLayer {
            table: [u32; 256],
        }
        let mut fake = FakeNetLayer { table: [0; 256] };
        fake.table.copy_from_slice(&CRC_TABLES[..256]);
        CRC_TABLE_OFF.store(0, Ordering::Release);

        let this_ptr = (&raw const fake).expose_provenance() as isize;
        let payload = b"Neverwinter Nights network CRC slice-by-8 verification payload!";
        let got = unsafe { on_crc_block(this_ptr, payload.as_ptr(), payload.len() as u32) };
        assert_eq!(got, crc_reference(payload));
        assert_eq!(stats().crc_fast_calls, 1);
        assert_eq!(stats().crc_table_state, CRC_TABLE_VERIFIED);

        // Null pointer or zero length never dereferences or falls through unsafely.
        assert_eq!(unsafe { on_crc_block(this_ptr, core::ptr::null(), 16) }, 0);
        assert_eq!(unsafe { on_crc_block(this_ptr, payload.as_ptr(), 0) }, 0);

        // Corrupted engine table cleanly falls back to original engine implementation.
        reset_for_test();
        assert!(store_trampoline(
            &ORIG_CRC_BLOCK,
            mock_crc_orig as *const () as usize as isize
        ));
        fake.table[42] ^= 1;
        CRC_TABLE_OFF.store(0, Ordering::Release);
        let this_ptr_corrupt = (&raw const fake).expose_provenance() as isize;
        let fallback_res =
            unsafe { on_crc_block(this_ptr_corrupt, payload.as_ptr(), payload.len() as u32) };
        assert_eq!(fallback_res, 0xDEAD_BEEF);
        assert_eq!(stats().crc_table_state, CRC_TABLE_MISMATCH);
        assert_eq!(stats().crc_fallback_calls, 1);
        assert_eq!(MOCK_CRC_FALLBACK_CALLS.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn uncompress_hook_rejects_malformed_and_forwards_valid_packets() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        MOCK_UNCOMP_CALLS.store(0, Ordering::Relaxed);
        assert!(store_trampoline(
            &ORIG_UNCOMPRESS,
            mock_uncompress as *const () as usize as isize
        ));

        // Null this / null data rejected before trampoline.
        assert_eq!(unsafe { on_uncompress_message(0, 1, core::ptr::null_mut(), 32) }, 0);

        // Too-short compressed packet (size 15 < 16) rejected without touching trampoline.
        let mut pkt = [0u8; 32];
        pkt[7] = FLAG_COMPRESSED;
        assert_eq!(
            unsafe { on_uncompress_message(0x1000, 1, pkt.as_mut_ptr(), 15) },
            0
        );
        // Huge claimed uncompressed size on tiny payload rejected.
        pkt[12..16].copy_from_slice(&MAX_UNCOMPRESSED_PACKET.to_le_bytes());
        assert_eq!(
            unsafe { on_uncompress_message(0x1000, 1, pkt.as_mut_ptr(), 20) },
            0
        );
        assert_eq!(MOCK_UNCOMP_CALLS.load(Ordering::Relaxed), 0);
        assert_eq!(stats().uncompress_rejected, 3);

        // Valid uncompressed packet forwards cleanly.
        pkt[7] = 0;
        assert_eq!(
            unsafe { on_uncompress_message(0x1000, 1, pkt.as_mut_ptr(), 24) },
            1
        );
        assert_eq!(MOCK_UNCOMP_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(stats().uncompress_passed, 1);
    }

    #[test]
    fn frame_start_and_invalidate_bump_epochs_cleanly() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        let g0 = GUI_EPOCH.load(Ordering::Acquire);
        let f0 = FRAME_GEN.load(Ordering::Acquire);
        unsafe { on_frame_start(0) };
        assert_eq!(GUI_EPOCH.load(Ordering::Acquire), g0 + 1);
        assert_eq!(FRAME_GEN.load(Ordering::Acquire), f0 + 1);

        let fb0 = FB_EVENT_EPOCH.load(Ordering::Acquire);
        invalidate_all();
        assert_eq!(GUI_EPOCH.load(Ordering::Acquire), g0 + 2);
        assert_eq!(FB_EVENT_EPOCH.load(Ordering::Acquire), fb0 + 1);
    }

    #[repr(C, align(8))]
    struct MockBubble {
        state: i32,
        _pad: i32,
        width: f32,
        height: f32,
        anchor_x: f32,
        anchor_y: f32,
        anchor_z: f32,
    }

    static MOCK_POS_LOG: SpinMutex<Vec<(isize, f32, f32, f32)>> = SpinMutex::new(Vec::new());

    unsafe extern "C" fn mock_set_pos_screen_vec(panel: isize, pos: VectorArg) {
        let v = unsafe { pos.value() };
        MOCK_POS_LOG.lock().push((panel, v.x, v.y, v.z));
    }

    #[test]
    #[allow(unused_assignments)]
    fn bump_all_bubbles_updates_single_unmoved_and_moved_bubbles_with_writeback() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        MOCK_POS_LOG.lock().clear();

        let chat_mode = core::cell::UnsafeCell::new(1i32);
        let do_bump = core::cell::UnsafeCell::new(1i32);
        let b0 = core::cell::UnsafeCell::new(MockBubble {
            state: 1,
            _pad: 0,
            width: 100.0,
            height: 30.0,
            anchor_x: 200.25,
            anchor_y: 200.5,
            anchor_z: -0.75,
        });
        let b1 = core::cell::UnsafeCell::new(MockBubble {
            state: 1,
            _pad: 0,
            width: 100.0,
            height: 30.0,
            anchor_x: 200.25,
            anchor_y: 200.5,
            anchor_z: -0.5,
        });
        let b_far = core::cell::UnsafeCell::new(MockBubble {
            state: 1,
            _pad: 0,
            width: 80.0,
            height: 24.0,
            anchor_x: 750.75,
            anchor_y: 120.125,
            anchor_z: -0.25,
        });
        let b_inactive = core::cell::UnsafeCell::new(MockBubble {
            state: 0,
            _pad: 0,
            width: 100.0,
            height: 30.0,
            anchor_x: 200.25,
            anchor_y: 200.5,
            anchor_z: 0.0,
        });

        let p0 = b0.get().expose_provenance() as isize;
        let p1 = b1.get().expose_provenance() as isize;
        let p_far = b_far.get().expose_provenance() as isize;
        let p_inact = b_inactive.get().expose_provenance() as isize;

        let items_one: [isize; 1] = [p0];
        let list = core::cell::UnsafeCell::new(ExoArrayRec {
            items: items_one.as_ptr().expose_provenance() as isize,
            count: 1,
            alloc: 1,
        });

        let chat_mode_addr = chat_mode.get().expose_provenance();
        let do_bump_addr = do_bump.get().expose_provenance();
        let list_addr = list.get().expose_provenance();

        assert!(store_sym_ptr(&CHAT_BUBBLE_MODE_SYM, chat_mode_addr as isize));
        assert!(store_sym_ptr(&DO_BUBBLE_BUMP_SYM, do_bump_addr as isize));
        assert!(store_sym_ptr(&ALL_BUBBLES_SYM, list_addr as isize));
        assert!(store_trampoline(
            &SET_POS_VEC_FN,
            mock_set_pos_screen_vec as *const () as usize as isize
        ));
        BUBBLE_STATE_OFF.store(core::mem::offset_of!(MockBubble, state) as i32, Ordering::Release);
        BUBBLE_WIDTH_OFF.store(core::mem::offset_of!(MockBubble, width) as i32, Ordering::Release);
        BUBBLE_HEIGHT_OFF.store(core::mem::offset_of!(MockBubble, height) as i32, Ordering::Release);
        BUBBLE_ANCHOR_X_OFF.store(core::mem::offset_of!(MockBubble, anchor_x) as i32, Ordering::Release);
        BUBBLE_ANCHOR_Y_OFF.store(core::mem::offset_of!(MockBubble, anchor_y) as i32, Ordering::Release);
        BUBBLE_ANCHOR_Z_OFF.store(core::mem::offset_of!(MockBubble, anchor_z) as i32, Ordering::Release);

        // 1. Single active bubble MUST still receive SetPositionScreenVector with exact fractional coords.
        unsafe { bump_all_bubbles_unsuppressed() };
        {
            let log = MOCK_POS_LOG.lock();
            assert_eq!(log.len(), 1);
            assert_eq!(log[0], (items_one[0], 200.25, 200.5, -0.75));
        }
        MOCK_POS_LOG.lock().clear();

        // 2. Multi-bubble pass: overlapping b0/b1, distant unmoved b_far, inactive b_inactive.
        let items_four: [isize; 4] = [p0, p1, p_far, p_inact];
        unsafe {
            let lp = core::ptr::with_exposed_provenance_mut::<ExoArrayRec>(list_addr);
            (*lp).items = items_four.as_ptr().expose_provenance() as isize;
            (*lp).count = 4;
            (*lp).alloc = 4;
        }

        unsafe { bump_all_bubbles_unsuppressed() };
        // b1 was bumped vertically by +30 and written back to anchor_y while preserving fractional .5!
        let b0_v = unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<MockBubble>(p0 as usize)) };
        let b1_v = unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<MockBubble>(p1 as usize)) };
        let b_far_v = unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<MockBubble>(p_far as usize)) };
        assert_eq!(b0_v.anchor_x, 200.25);
        assert_eq!(b0_v.anchor_y, 200.5);
        assert_eq!(b1_v.anchor_x, 200.25);
        assert_eq!(b1_v.anchor_y, 230.5);
        // Unmoved distant bubble preserves exact fractional coords.
        assert_eq!(b_far_v.anchor_x, 750.75);
        assert_eq!(b_far_v.anchor_y, 120.125);
        {
            let log = MOCK_POS_LOG.lock();
            // All 3 active bubbles positioned; inactive bubble skipped.
            assert_eq!(log.len(), 3);
            assert_eq!(log[0], (p0, 200.25, 200.5, -0.75));
            assert_eq!(log[1], (p1, 200.25, 230.5, -0.5));
            assert_eq!(log[2], (p_far, 750.75, 120.125, -0.25));
        }

        // 3. Disabled chat_mode or do_bump skips without calling SetPositionScreenVector.
        MOCK_POS_LOG.lock().clear();
        unsafe { *core::ptr::with_exposed_provenance_mut::<i32>(chat_mode_addr) = 0 };
        unsafe { bump_all_bubbles_unsuppressed() };
        unsafe {
            *core::ptr::with_exposed_provenance_mut::<i32>(chat_mode_addr) = 1;
            *core::ptr::with_exposed_provenance_mut::<i32>(do_bump_addr) = 0;
        }
        unsafe { bump_all_bubbles_unsuppressed() };
        assert!(MOCK_POS_LOG.lock().is_empty());
    }

    static PANEL_NEXT_CALLS: AtomicU64 = AtomicU64::new(0);
    static PANEL_EPOCH_SEEN_IN_NEXT: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" fn mock_panel_next(_this: isize, _panel: isize) {
        assert!(CACHE.try_lock().is_some());
        PANEL_EPOCH_SEEN_IN_NEXT.store(GUI_EPOCH.load(Ordering::Acquire), Ordering::Release);
        PANEL_NEXT_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn panel_and_dangling_hooks_invalidate_gui_epoch_without_holding_lock() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        PANEL_NEXT_CALLS.store(0, Ordering::Relaxed);

        let mut next_slot: isize = (mock_panel_next as *const ()).expose_provenance() as isize;
        let slot_ptr = (&raw mut next_slot).cast::<c_void>();
        NEXT_ADD_PANEL.store(slot_ptr, Ordering::Release);
        NEXT_REMOVE_PANEL.store(slot_ptr, Ordering::Release);
        NEXT_CLEANUP_DANGLING.store(slot_ptr, Ordering::Release);

        let k = GuiHitKey {
            x: 10,
            y: 20,
            filter_mask: 1,
            modal_count: 0,
            gui_epoch: GUI_EPOCH.load(Ordering::Acquire),
            mouse_capture: 0,
        };
        CACHE.lock().store_gui(k, 0x1000);
        assert!(CACHE.lock().lookup_gui(k, 0, 0x1000).is_some());

        // Each mutation hook bumps GUI_EPOCH BOTH before calling `next` and after returning.
        let e0 = GUI_EPOCH.load(Ordering::Acquire);
        unsafe { on_add_panel(0x100, 0x200) };
        assert_eq!(PANEL_EPOCH_SEEN_IN_NEXT.load(Ordering::Acquire), e0 + 1);
        assert_eq!(GUI_EPOCH.load(Ordering::Acquire), e0 + 2);
        assert!(CACHE.lock().lookup_gui(k, 0, 0x1000).is_none());

        CACHE.lock().store_gui(k, 0x1000);
        unsafe { on_remove_panel(0x100, 0x200) };
        assert_eq!(PANEL_EPOCH_SEEN_IN_NEXT.load(Ordering::Acquire), e0 + 3);
        assert_eq!(GUI_EPOCH.load(Ordering::Acquire), e0 + 4);
        assert!(CACHE.lock().lookup_gui(k, 0, 0x1000).is_none());

        CACHE.lock().store_gui(k, 0x1000);
        unsafe { on_cleanup_dangling_pointers(0x100, 0x200) };
        assert_eq!(PANEL_EPOCH_SEEN_IN_NEXT.load(Ordering::Acquire), e0 + 5);
        assert_eq!(GUI_EPOCH.load(Ordering::Acquire), e0 + 6);
        assert!(CACHE.lock().lookup_gui(k, 0, 0x1000).is_none());

        assert_eq!(PANEL_NEXT_CALLS.load(Ordering::Relaxed), 3);
    }

    struct NetGuiTestGuard {
        bool_knobs: Vec<u16>,
        ttl_slot: Option<u16>,
    }

    impl NetGuiTestGuard {
        fn new() -> Self {
            reset_for_test();
            Self {
                bool_knobs: Vec::new(),
                ttl_slot: None,
            }
        }

        fn bind_bool_knob(&mut self, key: &[u8], val: bool) -> u16 {
            let slot = crate::knobs::bind_bool(key, val, true).expect("bind bool knob");
            self.bool_knobs.push(slot);
            slot
        }
    }

    impl Drop for NetGuiTestGuard {
        fn drop(&mut self) {
            for &slot in &self.bool_knobs {
                let _ = crate::knobs::set_live(slot, cx_core::knob_store::encode_bool(true));
            }
            if let Some(slot) = self.ttl_slot {
                let _ = crate::knobs::set_live(
                    slot,
                    cx_core::knob_store::encode_i32(DEFAULT_FEEDBACK_TTL_MS as i32),
                );
            }
            K_NET_CRC.clear_cache();
            K_NET_UNCOMPRESS_GUARD.clear_cache();
            K_GUI_HIT_MEMO.clear_cache();
            K_FEEDBACK_MEMO.clear_cache();
            K_FEEDBACK_TTL_MS.clear_cache();
            K_BUBBLE_SWEEP.clear_cache();
            reset_for_test();
        }
    }

    #[repr(C, align(8))]
    struct MockNwcObj {
        retired: i32,
        id: u32,
    }

    static FB_MOCK_CALLS: AtomicU64 = AtomicU64::new(0);
    static FB_MOCK_OBJ_PTR: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    static FB_MOCK_VERDICT: AtomicI32 = AtomicI32::new(0);
    static FB_MOCK_FLAG: AtomicI32 = AtomicI32::new(0);
    static FB_MOCK_PT_BITS: [core::sync::atomic::AtomicU32; 3] = [
        core::sync::atomic::AtomicU32::new(0),
        core::sync::atomic::AtomicU32::new(0),
        core::sync::atomic::AtomicU32::new(0),
    ];
    static FB_MOCK_BUMP_EPOCH: core::sync::atomic::AtomicBool =
        core::sync::atomic::AtomicBool::new(false);

    unsafe fn mock_fb_read_key(mode: u8, extra_arg: i32) -> Option<(FeedbackHitKey, isize)> {
        Some((
            FeedbackHitKey {
                mouse_x: 320,
                mouse_y: 240,
                camera_pose_bits: 0x1122_3344_5566_7788,
                area_epoch: 0x9999 ^ FB_EVENT_EPOCH.load(Ordering::Acquire),
                extra_arg,
                mode,
                _pad0: [0; 3],
            },
            0x4000,
        ))
    }

    unsafe fn mock_fb_read_meta(obj_ptr: isize) -> Option<(i32, u32)> {
        if !is_plausible_ptr(obj_ptr as usize) {
            return None;
        }
        let p = core::ptr::with_exposed_provenance::<MockNwcObj>(obj_ptr as usize);
        let m = unsafe { core::ptr::read_unaligned(p) };
        Some((m.retired, m.id))
    }

    unsafe fn mock_fb_verify_live(_app_ptr: isize, obj_ptr: usize, expected_id: u32) -> bool {
        if obj_ptr == 0 {
            return true;
        }
        if expected_id == OBJECT_INVALID || !is_plausible_ptr(obj_ptr) {
            return false;
        }
        let p = core::ptr::with_exposed_provenance::<MockNwcObj>(obj_ptr);
        let m = unsafe { core::ptr::read_unaligned(p) };
        m.retired == 0 && m.id == expected_id
    }

    unsafe extern "C" fn mock_fb_miss_callee(
        _app_internal: isize,
        _obj: *mut isize,
        _point: isize,
        _p3: *mut i32,
        _p4: i32,
    ) -> i32 {
        FB_MOCK_CALLS.fetch_add(1, Ordering::Relaxed);
        // Intentionally leaves ALL out-params uninitialized / untouched on miss (`verdict == 0`).
        0
    }

    unsafe extern "C" fn mock_fb_configurable_callee(
        _app_internal: isize,
        obj: *mut isize,
        point: isize,
        p3: *mut i32,
        _p4: i32,
    ) -> i32 {
        FB_MOCK_CALLS.fetch_add(1, Ordering::Relaxed);
        if FB_MOCK_BUMP_EPOCH.load(Ordering::Acquire) {
            FB_EVENT_EPOCH.fetch_add(1, Ordering::AcqRel);
        }
        let v = FB_MOCK_VERDICT.load(Ordering::Acquire);
        if v != 0 {
            if !obj.is_null() {
                unsafe {
                    core::ptr::write_unaligned(obj, FB_MOCK_OBJ_PTR.load(Ordering::Acquire) as isize)
                };
            }
            if point != 0 {
                let pt = Vec3 {
                    x: f32::from_bits(FB_MOCK_PT_BITS[0].load(Ordering::Acquire)),
                    y: f32::from_bits(FB_MOCK_PT_BITS[1].load(Ordering::Acquire)),
                    z: f32::from_bits(FB_MOCK_PT_BITS[2].load(Ordering::Acquire)),
                };
                unsafe {
                    core::ptr::write_unaligned(
                        core::ptr::with_exposed_provenance_mut::<Vec3>(point as usize),
                        pt,
                    );
                }
            }
            if !p3.is_null() {
                unsafe { core::ptr::write_unaligned(p3, FB_MOCK_FLAG.load(Ordering::Acquire)) };
            }
        }
        v
    }

    #[test]
    fn feedback_hit_uninit_out_params_on_miss_is_miri_clean() {
        let _guard = TEST_LOCK.lock();
        let mut tguard = NetGuiTestGuard::new();
        let ttl_slot = crate::knobs::bind_i32(
            b"perf.gui_feedback_ttl_ms",
            MAX_FEEDBACK_TTL_MS as i32,
            DEFAULT_FEEDBACK_TTL_MS as i32,
        )
        .expect("bind ttl");
        tguard.ttl_slot = Some(ttl_slot);
        K_FEEDBACK_TTL_MS.clear_cache();
        FB_MOCK_CALLS.store(0, Ordering::Relaxed);

        let env = FeedbackEnv {
            in_world: true,
            read_key: mock_fb_read_key,
            verify_live: mock_fb_verify_live,
            read_obj_meta: mock_fb_read_meta,
        };

        // Pass strictly UNINITIALIZED out-params; any read when `verdict == 0` is immediate Miri UB.
        let mut out_obj = core::mem::MaybeUninit::<isize>::uninit();
        let mut out_pt = core::mem::MaybeUninit::<Vec3>::uninit();
        let mut out_flag = core::mem::MaybeUninit::<i32>::uninit();
        let pt_addr = out_pt.as_mut_ptr().expose_provenance() as isize;

        let v1 = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_HOSTILE,
                0x2000,
                out_obj.as_mut_ptr(),
                pt_addr,
                out_flag.as_mut_ptr(),
                0,
                mock_fb_miss_callee,
                &env,
            )
        };
        assert_eq!(v1, 0);
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(stats().fb_hit_misses, 1);

        // Second call hits the cached miss and returns 0 WITHOUT reading or writing out-params.
        let v2 = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_HOSTILE,
                0x2000,
                out_obj.as_mut_ptr(),
                pt_addr,
                out_flag.as_mut_ptr(),
                0,
                mock_fb_miss_callee,
                &env,
            )
        };
        assert_eq!(v2, 0);
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(stats().fb_hit_hits, 1);
    }

    #[test]
    fn feedback_hit_caches_verifies_liveness_and_rejects_retired_or_aba() {
        let _guard = TEST_LOCK.lock();
        let mut tguard = NetGuiTestGuard::new();
        let ttl_slot = crate::knobs::bind_i32(
            b"perf.gui_feedback_ttl_ms",
            MAX_FEEDBACK_TTL_MS as i32,
            DEFAULT_FEEDBACK_TTL_MS as i32,
        )
        .expect("bind ttl");
        tguard.ttl_slot = Some(ttl_slot);
        K_FEEDBACK_TTL_MS.clear_cache();

        let mock_obj = core::cell::UnsafeCell::new(MockNwcObj {
            retired: 0,
            id: 100,
        });
        let obj_addr = mock_obj.get().expose_provenance();

        FB_MOCK_CALLS.store(0, Ordering::Relaxed);
        FB_MOCK_OBJ_PTR.store(obj_addr, Ordering::Release);
        FB_MOCK_VERDICT.store(1, Ordering::Release);
        FB_MOCK_FLAG.store(7, Ordering::Release);
        FB_MOCK_PT_BITS[0].store(1.5f32.to_bits(), Ordering::Release);
        FB_MOCK_PT_BITS[1].store(2.25f32.to_bits(), Ordering::Release);
        FB_MOCK_PT_BITS[2].store(3.0f32.to_bits(), Ordering::Release);
        FB_MOCK_BUMP_EPOCH.store(false, Ordering::Release);

        let env = FeedbackEnv {
            in_world: true,
            read_key: mock_fb_read_key,
            verify_live: mock_fb_verify_live,
            read_obj_meta: mock_fb_read_meta,
        };

        let mut out_obj: isize = 0;
        let mut out_pt = Vec3::default();
        let mut out_flag: i32 = 0;

        // 1. Cold miss populates cache.
        let v1 = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(v1, 1);
        assert_eq!(out_obj as usize, obj_addr);
        assert_eq!(out_pt, Vec3 { x: 1.5, y: 2.25, z: 3.0 });
        assert_eq!(out_flag, 7);
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 1);

        // 2. Cache hit replays cached outputs without calling engine.
        out_obj = 0;
        out_pt = Vec3::default();
        out_flag = 0;
        let v2 = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(v2, 1);
        assert_eq!(out_obj as usize, obj_addr);
        assert_eq!(out_pt, Vec3 { x: 1.5, y: 2.25, z: 3.0 });
        assert_eq!(out_flag, 7);
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(stats().fb_hit_hits, 1);

        // 3. Retired object (`retired = 1`) is rejected on cache lookup AND suppressed from re-caching.
        unsafe { (*core::ptr::with_exposed_provenance_mut::<MockNwcObj>(obj_addr)).retired = 1 };
        let v3 = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(v3, 1);
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 2);
        assert_eq!(stats().fb_stale_obj_rejects, 1);
        // Because the returned object is retired, it was NOT cached -> next call invokes callee again.
        let _ = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 3);

        // 4. ABA reuse (`retired = 0`, cached with `id = 100`, then `id` mutates to `200` at same addr).
        unsafe {
            let p = core::ptr::with_exposed_provenance_mut::<MockNwcObj>(obj_addr);
            (*p).retired = 0;
            (*p).id = 100;
        }
        let _ = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 4);
        // Mutate ID in-place (ABA object replacement at same address).
        unsafe { (*core::ptr::with_exposed_provenance_mut::<MockNwcObj>(obj_addr)).id = 200 };
        let _ = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 5);
        assert_eq!(stats().fb_stale_obj_rejects, 2);

        // 5. Mid-call `FB_EVENT_EPOCH` bump suppresses caching.
        CACHE.lock().invalidate_feedback();
        FB_MOCK_BUMP_EPOCH.store(true, Ordering::Release);
        let _ = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 6);
        FB_MOCK_BUMP_EPOCH.store(false, Ordering::Release);
        let _ = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 7);

        // 6. Non-finite (`NaN`) `Vec3` hit point suppresses caching.
        CACHE.lock().invalidate_feedback();
        FB_MOCK_PT_BITS[0].store(f32::NAN.to_bits(), Ordering::Release);
        let _ = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 8);
        // Not cached because point was NaN -> next call invokes callee again.
        let _ = unsafe {
            handle_feedback_hit_core(
                FEEDBACK_MODE_NON_HOSTILE,
                0x2000,
                &raw mut out_obj,
                (&raw mut out_pt).expose_provenance() as isize,
                &raw mut out_flag,
                1,
                mock_fb_configurable_callee,
                &env,
            )
        };
        assert_eq!(FB_MOCK_CALLS.load(Ordering::Relaxed), 9);
    }

    #[repr(C, align(8))]
    struct MockGuiMan {
        modal_count: i32,
        _pad: i32,
        mouse_capture: isize,
        hit_object: isize,
    }

    impl MockGuiMan {
        fn offsets() -> GuiManOffsets {
            GuiManOffsets {
                modal_count: core::mem::offset_of!(MockGuiMan, modal_count),
                mouse_capture: core::mem::offset_of!(MockGuiMan, mouse_capture),
                hit_object: core::mem::offset_of!(MockGuiMan, hit_object),
            }
        }
    }

    static GUI_HIT_NEXT_CALLS: AtomicU64 = AtomicU64::new(0);
    static GUI_HIT_NEXT_RET: core::sync::atomic::AtomicIsize =
        core::sync::atomic::AtomicIsize::new(0x5500);
    static WIN_OBS_NEXT_CALLS: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" fn mock_gui_hit_next(
        _self_ptr: isize,
        _x: i32,
        _y: i32,
        _fresh: i32,
        _mask: i32,
    ) -> isize {
        GUI_HIT_NEXT_CALLS.fetch_add(1, Ordering::Relaxed);
        GUI_HIT_NEXT_RET.load(Ordering::Acquire)
    }

    unsafe extern "C" fn mock_win_msg_next(_ev: isize) -> i32 {
        WIN_OBS_NEXT_CALLS.fetch_add(1, Ordering::Relaxed);
        1
    }

    #[test]
    fn gui_hit_check_memoizes_and_invalidates_on_panel_and_input() {
        let _guard = TEST_LOCK.lock();
        let mut tguard = NetGuiTestGuard::new();
        let k_slot = tguard.bind_bool_knob(b"perf.gui_hit_memo", true);
        K_GUI_HIT_MEMO.clear_cache();

        GUI_HIT_NEXT_CALLS.store(0, Ordering::Relaxed);
        GUI_HIT_NEXT_RET.store(0x5500, Ordering::Release);
        WIN_OBS_NEXT_CALLS.store(0, Ordering::Relaxed);
        PANEL_NEXT_CALLS.store(0, Ordering::Relaxed);

        let mut gui_next_slot: isize = (mock_gui_hit_next as *const ()).expose_provenance() as isize;
        let mut panel_slot: isize = (mock_panel_next as *const ()).expose_provenance() as isize;
        let mut win_slot: isize = (mock_win_msg_next as *const ()).expose_provenance() as isize;
        NEXT_GUI_HIT.store((&raw mut gui_next_slot).cast::<c_void>(), Ordering::Release);
        NEXT_ADD_PANEL.store((&raw mut panel_slot).cast::<c_void>(), Ordering::Release);
        NEXT_CLEANUP_DANGLING.store((&raw mut panel_slot).cast::<c_void>(), Ordering::Release);
        NEXT_WIN_MSG.store((&raw mut win_slot).cast::<c_void>(), Ordering::Release);

        let gm = MockGuiMan {
            modal_count: 0,
            _pad: 0,
            mouse_capture: 0,
            hit_object: 0x5500,
        };
        let gm_ptr = (&raw const gm).expose_provenance() as isize;
        let off = MockGuiMan::offsets();

        // 1. Cold miss -> calls next and memoizes 0x5500.
        assert_eq!(
            unsafe { gui_object_hit_check_with_offsets(gm_ptr, 100, 200, 0, 1, Some(&off)) },
            0x5500
        );
        assert_eq!(GUI_HIT_NEXT_CALLS.load(Ordering::Relaxed), 1);

        // 2. Identical query with `fresh == 0` -> memoized hit!
        assert_eq!(
            unsafe { gui_object_hit_check_with_offsets(gm_ptr, 100, 200, 0, 1, Some(&off)) },
            0x5500
        );
        assert_eq!(GUI_HIT_NEXT_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(stats().gui_hit_hits, 1);

        // 3. `on_add_panel` invalidates memo -> next query misses.
        unsafe { on_add_panel(gm_ptr, 0x9000) };
        assert_eq!(
            unsafe { gui_object_hit_check_with_offsets(gm_ptr, 100, 200, 0, 1, Some(&off)) },
            0x5500
        );
        assert_eq!(GUI_HIT_NEXT_CALLS.load(Ordering::Relaxed), 2);

        // 4. `on_cleanup_dangling_pointers` invalidates memo -> next query misses.
        unsafe { on_cleanup_dangling_pointers(gm_ptr, 0x5500) };
        assert_eq!(
            unsafe { gui_object_hit_check_with_offsets(gm_ptr, 100, 200, 0, 1, Some(&off)) },
            0x5500
        );
        assert_eq!(GUI_HIT_NEXT_CALLS.load(Ordering::Relaxed), 3);

        // 5. `on_win_message_observer` receiving SDL_MOUSEBUTTONDOWN bumps GUI & FB epochs.
        let mut raw_sdl = [0u8; 64];
        raw_sdl[0..4].copy_from_slice(&SDL_MOUSEBUTTONDOWN.to_le_bytes());
        let fb_before = FB_EVENT_EPOCH.load(Ordering::Acquire);
        assert_eq!(
            unsafe { on_win_message_observer(raw_sdl.as_ptr().expose_provenance() as isize) },
            1
        );
        assert_eq!(FB_EVENT_EPOCH.load(Ordering::Acquire), fb_before + 1);
        assert_eq!(WIN_OBS_NEXT_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(
            unsafe { gui_object_hit_check_with_offsets(gm_ptr, 100, 200, 0, 1, Some(&off)) },
            0x5500
        );
        assert_eq!(GUI_HIT_NEXT_CALLS.load(Ordering::Relaxed), 4);

        // 6. Live `perf.gui_hit_memo = false` bypasses cache; toggling back to `true` re-enables.
        assert!(crate::knobs::set_live(
            k_slot,
            cx_core::knob_store::encode_bool(false)
        ));
        assert_eq!(
            unsafe { gui_object_hit_check_with_offsets(gm_ptr, 100, 200, 0, 1, Some(&off)) },
            0x5500
        );
        assert_eq!(GUI_HIT_NEXT_CALLS.load(Ordering::Relaxed), 5);

        assert!(crate::knobs::set_live(
            k_slot,
            cx_core::knob_store::encode_bool(true)
        ));
        assert_eq!(
            unsafe { gui_object_hit_check_with_offsets(gm_ptr, 100, 200, 0, 1, Some(&off)) },
            0x5500
        );
        assert_eq!(GUI_HIT_NEXT_CALLS.load(Ordering::Relaxed), 5);
    }

    static MOCK_BUMP_ORIG_CALLS: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" fn mock_bump_orig() {
        MOCK_BUMP_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    #[allow(unused_assignments)]
    fn bubble_sweep_overflow_reentrancy_null_entry_and_nan_fallback() {
        let _guard = TEST_LOCK.lock();
        let mut tguard = NetGuiTestGuard::new();
        let k_bubble = tguard.bind_bool_knob(b"perf.gui_bubble_sweep", true);
        let k_crc = tguard.bind_bool_knob(b"perf.net_crc", true);
        K_BUBBLE_SWEEP.clear_cache();
        K_NET_CRC.clear_cache();

        MOCK_POS_LOG.lock().clear();
        MOCK_BUMP_ORIG_CALLS.store(0, Ordering::Relaxed);
        MOCK_CRC_FALLBACK_CALLS.store(0, Ordering::Relaxed);

        let chat_mode = core::cell::UnsafeCell::new(1i32);
        let do_bump = core::cell::UnsafeCell::new(1i32);
        let b_nan = core::cell::UnsafeCell::new(MockBubble {
            state: 1,
            _pad: 0,
            width: 80.0,
            height: 20.0,
            anchor_x: 100.0,
            anchor_y: 120.0,
            anchor_z: f32::NAN,
        });
        let b_ok = core::cell::UnsafeCell::new(MockBubble {
            state: 1,
            _pad: 0,
            width: 80.0,
            height: 20.0,
            anchor_x: 300.0,
            anchor_y: 120.0,
            anchor_z: -0.25,
        });

        let p_nan = b_nan.get().expose_provenance() as isize;
        let p_ok = b_ok.get().expose_provenance() as isize;
        let items_single: [isize; 1] = [p_nan];
        let list = core::cell::UnsafeCell::new(ExoArrayRec {
            items: items_single.as_ptr().expose_provenance() as isize,
            count: 1,
            alloc: 1,
        });
        let list_addr = list.get().expose_provenance();

        assert!(store_sym_ptr(
            &CHAT_BUBBLE_MODE_SYM,
            chat_mode.get().expose_provenance() as isize
        ));
        assert!(store_sym_ptr(
            &DO_BUBBLE_BUMP_SYM,
            do_bump.get().expose_provenance() as isize
        ));
        assert!(store_sym_ptr(&ALL_BUBBLES_SYM, list_addr as isize));
        assert!(store_trampoline(
            &SET_POS_VEC_FN,
            (mock_set_pos_screen_vec as *const ()).expose_provenance() as isize
        ));
        assert!(store_trampoline(
            &ORIG_BUMP_BUBBLES,
            (mock_bump_orig as *const ()).expose_provenance() as isize
        ));
        BUBBLE_STATE_OFF.store(core::mem::offset_of!(MockBubble, state) as i32, Ordering::Release);
        BUBBLE_WIDTH_OFF.store(core::mem::offset_of!(MockBubble, width) as i32, Ordering::Release);
        BUBBLE_HEIGHT_OFF.store(core::mem::offset_of!(MockBubble, height) as i32, Ordering::Release);
        BUBBLE_ANCHOR_X_OFF.store(core::mem::offset_of!(MockBubble, anchor_x) as i32, Ordering::Release);
        BUBBLE_ANCHOR_Y_OFF.store(core::mem::offset_of!(MockBubble, anchor_y) as i32, Ordering::Release);
        BUBBLE_ANCHOR_Z_OFF.store(core::mem::offset_of!(MockBubble, anchor_z) as i32, Ordering::Release);

        // 1. Single-bubble path with `NaN` `az`: sanitized to `0.0` (never passes NaN).
        unsafe { bump_all_bubbles_unsuppressed() };
        {
            let log = MOCK_POS_LOG.lock();
            assert_eq!(log.len(), 1);
            assert_eq!(log[0].3, 0.0);
            assert!(log[0].3.is_finite());
        }
        MOCK_POS_LOG.lock().clear();

        // 2. Multi-bubble path with null entry + `NaN` `az`: null skipped, NaN sanitized to 0.0.
        let items_multi: [isize; 3] = [0, p_nan, p_ok];
        unsafe {
            let lp = core::ptr::with_exposed_provenance_mut::<ExoArrayRec>(list_addr);
            (*lp).items = items_multi.as_ptr().expose_provenance() as isize;
            (*lp).count = 3;
            (*lp).alloc = 3;
        }
        unsafe { bump_all_bubbles_unsuppressed() };
        {
            let log = MOCK_POS_LOG.lock();
            assert_eq!(log.len(), 2);
            assert_eq!(log[0], (p_nan, 100.0, 120.0, 0.0));
            assert_eq!(log[1], (p_ok, 300.0, 120.0, -0.25));
        }
        MOCK_POS_LOG.lock().clear();

        // 3. Re-entrancy / contention: holding `BUBBLE_WORK` falls back to `orig` without deadlocking.
        {
            let _held = bubble_work_lock().lock();
            unsafe { bump_all_bubbles_unsuppressed() };
        }
        assert_eq!(MOCK_BUMP_ORIG_CALLS.load(Ordering::Relaxed), 1);

        // 4. Overflow (`count > MAX_BUBBLES`): falls back to `orig` without scanning.
        unsafe {
            (*core::ptr::with_exposed_provenance_mut::<ExoArrayRec>(list_addr)).count =
                (MAX_BUBBLES + 1) as i32;
        }
        unsafe { bump_all_bubbles_unsuppressed() };
        assert_eq!(MOCK_BUMP_ORIG_CALLS.load(Ordering::Relaxed), 2);
        unsafe {
            (*core::ptr::with_exposed_provenance_mut::<ExoArrayRec>(list_addr)).count = 3;
        }

        // 5. Live `perf.gui_bubble_sweep` knob toggle (`false -> true`).
        assert!(crate::knobs::set_live(
            k_bubble,
            cx_core::knob_store::encode_bool(false)
        ));
        unsafe { bump_all_bubbles_unsuppressed() };
        assert_eq!(MOCK_BUMP_ORIG_CALLS.load(Ordering::Relaxed), 3);
        assert!(crate::knobs::set_live(
            k_bubble,
            cx_core::knob_store::encode_bool(true)
        ));
        unsafe { bump_all_bubbles_unsuppressed() };
        assert_eq!(MOCK_BUMP_ORIG_CALLS.load(Ordering::Relaxed), 3);

        // 6. Live `perf.net_crc` knob toggle (`true -> false -> true`).
        #[repr(align(4))]
        struct FakeNet {
            table: [u32; 256],
        }
        let mut net = FakeNet { table: [0; 256] };
        net.table.copy_from_slice(&CRC_TABLES[..256]);
        CRC_TABLE_OFF.store(0, Ordering::Release);
        assert!(store_trampoline(
            &ORIG_CRC_BLOCK,
            (mock_crc_orig as *const ()).expose_provenance() as isize
        ));
        let net_ptr = (&raw const net).expose_provenance() as isize;
        let payload = b"crc-toggle-check";
        assert_eq!(
            unsafe { on_crc_block(net_ptr, payload.as_ptr(), payload.len() as u32) },
            crc_reference(payload)
        );
        assert_eq!(MOCK_CRC_FALLBACK_CALLS.load(Ordering::Relaxed), 0);

        assert!(crate::knobs::set_live(
            k_crc,
            cx_core::knob_store::encode_bool(false)
        ));
        assert_eq!(
            unsafe { on_crc_block(net_ptr, payload.as_ptr(), payload.len() as u32) },
            0xDEAD_BEEF
        );
        assert_eq!(MOCK_CRC_FALLBACK_CALLS.load(Ordering::Relaxed), 1);

        assert!(crate::knobs::set_live(
            k_crc,
            cx_core::knob_store::encode_bool(true)
        ));
        assert_eq!(
            unsafe { on_crc_block(net_ptr, payload.as_ptr(), payload.len() as u32) },
            crc_reference(payload)
        );
        assert_eq!(MOCK_CRC_FALLBACK_CALLS.load(Ordering::Relaxed), 1);
    }
}
