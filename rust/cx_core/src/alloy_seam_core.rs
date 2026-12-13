//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 17 Slice 4 (Alloy Aurora Seam):
//! - `SeamShell` & `PartShell` quarantine clock, FIFO ring buffer, overflow/hold policy, and
//!   generational/state-transition guards (`managed/Alloy/Seam/SeamShell.cs`, `PartShell.cs`).
//! - Vtable table layout, per-OS slot validation, address-point bitmap bounds, registry conflict
//!   checks, and all-or-nothing boot factory readiness (`SeamRegistry.cs`, `Facade.cs`,
//!   `Facade.Vtables.cs`, `SeamService.cs`).
//! - Refusal/census power-of-2 throttling, period clock, collision-free dangling-call key packing,
//!   and `SeamHit` / `VisualXform` overflow-free capacity & finite-float validation
//!   (`SeamHit.cs`, `VisualXform.cs`).

extern crate alloc;

use alloc::vec::Vec;

use crate::camera_solve::quat_transform;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants
// ===========================================================================

/// Published frames a retired shell must remain poisoned before reuse or free (`SeamShell.QuarantineFrames`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUARANTINE_FRAMES: u32 = 1800;

/// Retired blocks kept per facade kind before the oldest may be reused (`SeamShell.RingSize`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RING_SIZE: usize = 1024;

/// Facade kind tags matching `CX.Alloy.Seam.FacadeKind`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FACADE_KIND_OBJECT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FACADE_KIND_STRING: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FACADE_KIND_SCENE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FACADE_KIND_CAMERA: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FACADE_KIND_COUNT: usize = 4;

/// Shell lifecycle state tags matching `SeamShell.StateLive` / `StateRetired`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_LIVE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_RETIRED: u8 = 2;

/// Scene membership bitflags matching `SeamShell.InGui` / `InWorld`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_IN_GUI: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_IN_WORLD: u8 = 2;

/// Held-set warning threshold (`SeamShell.HeldWarnFloor`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_WARN_FLOOR: u64 = 4096;

/// Vtable identifiers matching `CX.Alloy.Seam.SeamTable`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TABLE_GOB: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TABLE_SCENE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TABLE_CAMERA: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TABLE_STRING_GOB: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TABLE_CAUR_STRING: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TABLE_CAMERA_GOB: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TABLE_COUNT: usize = 6;

/// Number of distinct logical vtable slots (`SeamVtables.LogicalCount`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOGICAL_COUNT: usize = 279;

/// Maximum per-table slot count accepted by `vtable_layout_words`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TABLE_SLOTS: usize = 4096;

/// Number of slots built for the `Part` vtable (`PartShell.Slots`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_VTABLE_SLOTS: usize = 16;

/// Sentinel logical id for resolutions outside any vtable slot (`SeamSlot.Unnamed`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SEAM_SLOT_UNNAMED: i32 = -1;

/// Frames between seam census log lines (`SeamService.PeriodFrames`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PERIOD_FRAMES: u32 = 600;

/// Shell retire action codes returned by `retire_shell_policy` and `QuarantineRing::push_or_evict`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHELL_RETIRE_IGNORED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHELL_RETIRE_HELD: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHELL_RETIRE_RING: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHELL_RETIRE_EVICTED_AND_RING: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHELL_RETIRE_OVERFLOW: u8 = 4;

/// Part retire action codes (`PartShell.FreeAll`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_RETIRE_HOLD: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_RETIRE_QUARANTINE: u8 = 1;

/// Boot factory readiness bitmask flags (`SeamService.Initialize`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BOOT_READY: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BOOT_MISSING_OBJECT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BOOT_MISSING_STRING: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BOOT_MISSING_SCENE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BOOT_SELFCHECK_FAILED: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BOOT_VTABLES_FAILED: u8 = 16;

/// Registration validation verdict codes (`SeamRegistry.Slot` / `ReplaceEngine`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REG_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REG_ERR_BAD_SLOT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REG_ERR_NULL_IMPL: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REG_ERR_CONFLICT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REG_ERR_BAD_SYMBOL: u8 = 4;

/// `SeamHit` nesting, memo, and ignore-buffer bounds (`SeamHit.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_HIT_DEPTH: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_MEMO_SLOTS: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_MEMO_MAX_IGNORE: usize = 512;
/// Hard ceiling on recorded ignore-list buffer growth (prevents `<<= 1` overflow / infinite loops).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_IGNORE_MAX_CAP: usize = 16_777_216;

/// `VisualXform` channel layout (`VisualXform.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VISUAL_XFORM_LERP_COUNT: usize = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VISUAL_XFORM_ADJUST_CHANNELS: usize = 9;

// ===========================================================================
// `#[repr(C)]` FFI-Safe Structs
// ===========================================================================

/// One entry in a per-kind shell quarantine ring or overflow list.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct QuarantineEntry {
    pub shell: usize,
    pub retired_at: u32,
    pub _pad: u32,
}

/// Outcome of attempting to reuse the oldest block from a full quarantine ring.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RingReuseResult {
    pub shell: usize,
    pub retired_at: u32,
    pub reused: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Outcome of retiring a shell into a quarantine ring (or holding / overflowing it).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RingRetireResult {
    pub evicted_shell: usize,
    pub evicted_retired_at: u32,
    pub action: u8,
    pub warn_overflow: u8,
    pub warn_held: u8,
    pub unmarked: u8,
}

/// All-or-nothing boot factory readiness verdict (`SeamService.Initialize`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FactoryReadinessVerdict {
    pub missing_count: u32,
    pub ready: u8,
    pub missing_mask: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Vtable table-order validation summary.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct VtableValidationResult {
    pub total_slots: u32,
    pub bad_table: i32,
    pub bad_index: i32,
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Result of checking whether a `vptr` lands on an aligned word inside the vtable block.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PointBitCheck {
    pub bit_mask: u64,
    pub word_index: u32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Result of testing & setting a shell's first-report slot-group bit (`SeamShell.FirstReport`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FirstReportOutcome {
    pub new_mask: u32,
    pub is_first: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Result of incrementing a power-of-2 throttled refusal counter.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Pow2CountOutcome {
    pub count: i64,
    pub should_log: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: u32,
}

/// Bounds-checked bit coordinates into `SeamHit`'s per-object ignore bitset.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HitIgnoreBitCoords {
    pub mask: u64,
    pub word: u32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Output of `visual_xform_adjust_step` (finite-guarded position, scale, rotation angles & lerp state).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct VisualXformAdjustResult {
    pub pos_x: f32,
    pub pos_y: f32,
    pub pos_z: f32,
    pub scale: f32,
    pub rot_x: f32,
    pub rot_y: f32,
    pub rot_z: f32,
    pub has_rot: u8,
    pub lerping: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Output of `visual_xform_angles` (finite-guarded Euler angles & non-zero flag).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct VisualAnglesResult {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub non_zero: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Full seam census snapshot exported for diagnostics and period logging.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SeamCensusSnapshot {
    pub live: i64,
    pub quarantined: i64,
    pub held: i64,
    pub unmarked: i64,
    pub allocated: i64,
    pub reused: i64,
    pub overflowed: i64,
    pub foreign_arrays_leaked: i64,
    pub part_alive: i64,
    pub part_quarantined: i64,
    pub part_spares: i64,
    pub part_held: i64,
    pub part_after_death: i64,
    pub unimplemented_calls: i64,
    pub poison_calls: i64,
    pub stale_calls: i64,
    pub alien_calls: i64,
    pub redundant_retires: i64,
    pub base_destructors: i64,
    pub degenerate_bounds: i64,
    pub unresolved_attaches: i64,
    pub hit_too_deep: i64,
    pub frame_no: u32,
    pub stood_down: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Verus-verified fixed-capacity FIFO quarantine ring for one `FacadeKind`.
#[derive(Clone, Debug)]
pub struct QuarantineRing {
    pub entries: Vec<QuarantineEntry>,
    pub head: usize,
    pub tail: usize,
    pub live: usize,
}

// ===========================================================================
// Verus Specifications
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExQuarantineEntry(QuarantineEntry);

    #[verifier::external_type_specification]
    pub struct ExRingReuseResult(RingReuseResult);

    #[verifier::external_type_specification]
    pub struct ExRingRetireResult(RingRetireResult);

    #[verifier::external_type_specification]
    pub struct ExFactoryReadinessVerdict(FactoryReadinessVerdict);

    #[verifier::external_type_specification]
    pub struct ExVtableValidationResult(VtableValidationResult);

    #[verifier::external_type_specification]
    pub struct ExPointBitCheck(PointBitCheck);

    #[verifier::external_type_specification]
    pub struct ExFirstReportOutcome(FirstReportOutcome);

    #[verifier::external_type_specification]
    pub struct ExPow2CountOutcome(Pow2CountOutcome);

    #[verifier::external_type_specification]
    pub struct ExHitIgnoreBitCoords(HitIgnoreBitCoords);

    #[verifier::external_type_specification]
    pub struct ExVisualXformAdjustResult(VisualXformAdjustResult);

    #[verifier::external_type_specification]
    pub struct ExVisualAnglesResult(VisualAnglesResult);

    #[verifier::external_type_specification]
    pub struct ExSeamCensusSnapshot(SeamCensusSnapshot);

    #[verifier::external_type_specification]
    pub struct ExQuarantineRing(QuarantineRing);

    pub open spec fn ring_slot_index(tail: int, offset: int) -> int {
        if tail + offset < RING_SIZE as int {
            tail + offset
        } else {
            tail + offset - RING_SIZE as int
        }
    }

    pub open spec fn ring_wf(r: &QuarantineRing) -> bool {
        r.entries.len() == RING_SIZE
            && r.head < RING_SIZE
            && r.tail < RING_SIZE
            && r.live <= RING_SIZE
            && r.head as int == ring_slot_index(r.tail as int, r.live as int)
            && (forall|k: int| 0 <= k < r.live as int ==>
                r.entries[#[trigger] ring_slot_index(r.tail as int, k)].shell != 0)
    }

    pub open spec fn spec_quarantine_elapsed_u32(current: u32, retired: u32) -> bool {
        current >= retired && (current as int) - (retired as int) >= (QUARANTINE_FRAMES as int)
    }

    pub open spec fn spec_quarantine_elapsed(current: u64, retired: u64, window: u64) -> bool {
        current >= retired && (current as int) - (retired as int) >= (window as int)
    }

    pub open spec fn spec_slots_valid(slots: Seq<i16>) -> bool {
        forall|k: int| 0 <= k < slots.len() ==>
            0i16 <= slots[k] && (slots[k] as usize) < LOGICAL_COUNT
    }

    pub open spec fn spec_logical_id_valid(logical: i32) -> bool {
        logical >= 0 && (logical as usize) < LOGICAL_COUNT
    }
}

// ===========================================================================
// 1. Quarantine Clock, Policy & FIFO Ring (Verus-verified)
// ===========================================================================

/// Monotonic saturating 64-bit frame-clock step.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= frame,
        frame < u64::MAX ==> r == frame + 1,
        frame == u64::MAX ==> r == u64::MAX,
))]
pub const fn advance_frame(frame: u64) -> u64 {
    if frame < u64::MAX { frame + 1 } else { u64::MAX }
}

/// Monotonic saturating 32-bit frame-clock step (`SeamShell.FrameNo`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= frame,
        frame < u32::MAX ==> r == frame + 1,
        frame == u32::MAX ==> r == u32::MAX,
))]
pub const fn advance_frame_u32(frame: u32) -> u32 {
    if frame < u32::MAX { frame + 1 } else { u32::MAX }
}

/// True iff `current_frame >= retired_frame` and at least `window` frames have elapsed.
/// Never wraps around: if `current_frame < retired_frame`, returns `false` (zero premature reuse).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_quarantine_elapsed(current_frame, retired_frame, window),
        current_frame < retired_frame ==> !r,
))]
pub const fn quarantine_elapsed(current_frame: u64, retired_frame: u64, window: u64) -> bool {
    current_frame >= retired_frame && (current_frame - retired_frame) >= window
}

/// 32-bit frame-clock quarantine check against `QUARANTINE_FRAMES` (`1800`).
/// Replaces unchecked wrapping `FrameNo - RetiredAt >= QuarantineFrames` in C#.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_quarantine_elapsed_u32(current_frame, retired_frame),
        current_frame < retired_frame ==> !r,
))]
pub const fn quarantine_elapsed_u32(current_frame: u32, retired_frame: u32) -> bool {
    current_frame >= retired_frame && (current_frame - retired_frame) >= QUARANTINE_FRAMES
}

/// True iff a shell with scene history `scenes` must be held for the session rather than recycled.
/// Only world-exclusively-joined shells (`scenes == SCENE_IN_WORLD`) may enter the reuse ring.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (scenes != SCENE_IN_WORLD),
        scenes == SCENE_NONE ==> r,
        scenes == SCENE_IN_GUI ==> r,
        scenes == (SCENE_IN_GUI + SCENE_IN_WORLD) ==> r,
        scenes == SCENE_IN_WORLD ==> !r,
))]
pub const fn should_hold_shell(scenes: u8) -> bool {
    scenes != SCENE_IN_WORLD
}

/// True iff a non-scene shell retired without ever joining any scene (`SeamShell.Unmarked`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (kind != FACADE_KIND_SCENE && scenes == SCENE_NONE),
        kind == FACADE_KIND_SCENE ==> !r,
))]
pub const fn is_unmarked_shell(kind: u8, scenes: u8) -> bool {
    kind != FACADE_KIND_SCENE && scenes == SCENE_NONE
}

/// Decide the top-level shell retirement route:
/// - Rejects already-retired / non-live shells (prevents double-retire) and invalid kinds (prevents
///   cross-size ring corruption).
/// - Routes any non-world-exclusive shell to permanent hold (`SHELL_RETIRE_HELD`).
/// - Routes world-only shells to the per-kind quarantine ring (`SHELL_RETIRE_RING`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        state != STATE_LIVE ==> r == SHELL_RETIRE_IGNORED,
        (kind as usize) >= FACADE_KIND_COUNT ==> r == SHELL_RETIRE_IGNORED,
        (state == STATE_LIVE && (kind as usize) < FACADE_KIND_COUNT && scenes != SCENE_IN_WORLD)
            ==> r == SHELL_RETIRE_HELD,
        (state == STATE_LIVE && (kind as usize) < FACADE_KIND_COUNT && scenes == SCENE_IN_WORLD)
            ==> r == SHELL_RETIRE_RING,
))]
pub const fn retire_shell_policy(state: u8, kind: u8, scenes: u8) -> u8 {
    if state != STATE_LIVE || (kind as usize) >= FACADE_KIND_COUNT {
        return SHELL_RETIRE_IGNORED;
    }
    if should_hold_shell(scenes) {
        SHELL_RETIRE_HELD
    } else {
        SHELL_RETIRE_RING
    }
}

/// Decide whether a retired `PartShell` is permanently held or enters the part quarantine list.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (scene_kinds != SCENE_IN_WORLD) ==> r == PART_RETIRE_HOLD,
        (scene_kinds == SCENE_IN_WORLD) ==> r == PART_RETIRE_QUARANTINE,
))]
pub const fn retire_part_policy(scene_kinds: u8) -> u8 {
    if should_hold_shell(scene_kinds) {
        PART_RETIRE_HOLD
    } else {
        PART_RETIRE_QUARANTINE
    }
}

/// True iff `n` is a positive power of two (used by `SeamShell`, `PartShell`, `Facade` log throttling).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n == 0 ==> !r,
        r == (n > 0 && (n & ((n - 1) as u64)) == 0),
))]
pub const fn is_power_of_two_u64(n: u64) -> bool {
    n > 0 && (n & (n - 1)) == 0
}

/// True iff a held-shell set reaching `count` should emit a doubling runaway warning (`SeamShell.HeldRunaway`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        count < HELD_WARN_FLOOR ==> !r,
        r == (count >= HELD_WARN_FLOOR && (count & ((count - 1) as u64)) == 0),
))]
pub const fn held_runaway(count: u64) -> bool {
    count >= HELD_WARN_FLOOR && is_power_of_two_u64(count)
}

/// True iff joining a scene of `target_is_world` crosses the world/GUI boundary (`Facade.Crosses`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        target_is_world ==> (r == ((scene_history & SCENE_IN_GUI) != 0)),
        !target_is_world ==> (r == ((scene_history & SCENE_IN_WORLD) != 0)),
))]
pub const fn crosses_scene_boundary(scene_history: u8, target_is_world: bool) -> bool {
    if target_is_world {
        (scene_history & SCENE_IN_GUI) != 0
    } else {
        (scene_history & SCENE_IN_WORLD) != 0
    }
}

/// Test-and-set the slot-group bit in a shell's `Reported` mask (`SeamShell.FirstReport`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_first == 0 || r.is_first == 1,
        ({
            let bit: u32 = 1u32 << ((logical as u32) % 32u32);
            (r.is_first == 0 <==> (reported_mask & bit) != 0u32)
                && (r.is_first == 0 ==> r.new_mask == reported_mask)
                && (r.is_first == 1 ==> r.new_mask == (reported_mask | bit))
        }),
))]
pub const fn first_report_bit(reported_mask: u32, logical: i32) -> FirstReportOutcome {
    let shift: u32 = (logical as u32) % 32;
    let bit: u32 = 1u32 << shift;
    if (reported_mask & bit) != 0 {
        FirstReportOutcome {
            new_mask: reported_mask,
            is_first: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else {
        FirstReportOutcome {
            new_mask: reported_mask | bit,
            is_first: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }
}

/// Collision-free 64-bit key packing `(retired_by: 24b, caller: 24b, logical: 16b)`.
/// Fixes C#'s `((long)by << 40) ^ ((long)now << 16) ^ (uint)logical` XOR collision when `logical == -1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r & 0xFFFFu64) == (((logical as u32) % 65536u32) as u64),
        ((r >> 16u64) & 0xFF_FFFFu64) == (((caller as u32) % 16_777_216u32) as u64),
        (r >> 40u64) == (((retired_by as u32) % 16_777_216u32) as u64),
))]
pub const fn dangler_key(retired_by: i32, caller: i32, logical: i32) -> u64 {
    let lo: u64 = ((logical as u32) % 65536) as u64;
    let mid: u64 = ((caller as u32) % 16_777_216) as u64;
    let hi: u64 = ((retired_by as u32) % 16_777_216) as u64;
    let r = (hi << 40) | (mid << 16) | lo;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((r & 0xFFFFu64) == lo) by (bit_vector)
            requires lo < 65536u64, mid < 16_777_216u64, hi < 16_777_216u64, r == ((hi << 40u64) | (mid << 16u64) | lo);
        assert(((r >> 16u64) & 0xFF_FFFFu64) == mid) by (bit_vector)
            requires lo < 65536u64, mid < 16_777_216u64, hi < 16_777_216u64, r == ((hi << 40u64) | (mid << 16u64) | lo);
        assert((r >> 40u64) == hi) by (bit_vector)
            requires lo < 65536u64, mid < 16_777_216u64, hi < 16_777_216u64, r == ((hi << 40u64) | (mid << 16u64) | lo);
    }
    r
}

/// Advance a ring index modulo `RING_SIZE` without division.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        idx < RING_SIZE,
    ensures
        r < RING_SIZE,
        idx + 1 < RING_SIZE ==> r == idx + 1,
        idx + 1 == RING_SIZE ==> r == 0,
))]
pub const fn next_ring_index(idx: usize) -> usize {
    if idx + 1 < RING_SIZE { idx + 1 } else { 0 }
}

/// Construct an empty, well-formed per-kind `QuarantineRing` of capacity `RING_SIZE`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ring_wf(&r),
        r.live == 0,
        r.head == 0,
        r.tail == 0,
))]
pub fn new_quarantine_ring() -> QuarantineRing {
    let mut entries: Vec<QuarantineEntry> = Vec::with_capacity(RING_SIZE);
    let mut i: usize = 0;
    while i < RING_SIZE {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= RING_SIZE,
                entries.len() == i,
            ]);
            verus_builtin::decreases(RING_SIZE - i);
        });
        entries.push(QuarantineEntry {
            shell: 0,
            retired_at: 0,
            _pad: 0,
        });
        i += 1;
    }
    QuarantineRing {
        entries,
        head: 0,
        tail: 0,
        live: 0,
    }
}

impl QuarantineRing {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_quarantine_ring()
    }

    /// Attempt to reuse the oldest quarantined shell in a FULL ring.
    /// Proven by Verus: a block is returned ONLY when `live == RING_SIZE` AND
    /// `current_frame >= retired_at && current_frame - retired_at >= QUARANTINE_FRAMES`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ring_wf(old(self)),
        ensures
            ring_wf(final(self)),
            r.reused == 0 || r.reused == 1,
            (old(self).live == RING_SIZE && spec_quarantine_elapsed_u32(current_frame, old(self).entries[old(self).tail as int].retired_at)) <==> r.reused == 1,
            r.reused == 1 ==> (
                old(self).live == RING_SIZE
                    && final(self).live == RING_SIZE - 1
                    && r.shell != 0
                    && r.shell == old(self).entries[old(self).tail as int].shell
                    && r.retired_at == old(self).entries[old(self).tail as int].retired_at
                    && spec_quarantine_elapsed_u32(current_frame, r.retired_at)
            ),
            r.reused == 0 ==> (
                final(self).live == old(self).live
                    && final(self).head == old(self).head
                    && final(self).tail == old(self).tail
                    && r.shell == 0
            ),
    ))]
    pub fn try_reuse(&mut self, current_frame: u32) -> RingReuseResult {
        if self.live < RING_SIZE {
            return RingReuseResult {
                shell: 0,
                retired_at: 0,
                reused: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        let old_tail = self.tail;
        let oldest = self.entries[old_tail];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(ring_slot_index(old(self).tail as int, 0) == old(self).tail as int);
            assert(oldest.shell != 0);
        }
        if !quarantine_elapsed_u32(current_frame, oldest.retired_at) {
            return RingReuseResult {
                shell: 0,
                retired_at: 0,
                reused: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        self.entries[old_tail] = QuarantineEntry {
            shell: 0,
            retired_at: 0,
            _pad: 0,
        };
        self.tail = next_ring_index(old_tail);
        self.live -= 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.head as int == ring_slot_index(self.tail as int, self.live as int));
            assert forall|k: int| 0 <= k < self.live as int implies
                self.entries[#[trigger] ring_slot_index(self.tail as int, k)].shell != 0
            by {
                let idx = ring_slot_index(self.tail as int, k);
                assert(idx == ring_slot_index(old(self).tail as int, k + 1));
                assert(idx != old_tail as int);
                assert(self.entries[idx] == old(self).entries[idx]);
                assert(old(self).entries[ring_slot_index(old(self).tail as int, k + 1)].shell != 0);
            };
        }
        RingReuseResult {
            shell: oldest.shell,
            retired_at: oldest.retired_at,
            reused: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }

    /// Push a newly retired shell into the ring.
    /// - When the ring has room (`live < RING_SIZE`), appends at `head` (`SHELL_RETIRE_RING`).
    /// - When full and the oldest entry has completed its quarantine, evicts that oldest entry
    ///   for the caller to free and inserts `shell` (`SHELL_RETIRE_EVICTED_AND_RING`).
    /// - When full and the oldest entry is still inside its quarantine, leaves the ring untouched
    ///   and signals `SHELL_RETIRE_OVERFLOW` so the caller routes `shell` to the overflow list
    ///   rather than freeing any entry prematurely.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ring_wf(old(self)),
            shell != 0,
        ensures
            ring_wf(final(self)),
            r.action == SHELL_RETIRE_RING
                || r.action == SHELL_RETIRE_EVICTED_AND_RING
                || r.action == SHELL_RETIRE_OVERFLOW,
            r.action == SHELL_RETIRE_RING <==> old(self).live < RING_SIZE,
            r.action == SHELL_RETIRE_EVICTED_AND_RING <==> (
                old(self).live == RING_SIZE
                    && spec_quarantine_elapsed_u32(current_frame, old(self).entries[old(self).tail as int].retired_at)
            ),
            r.action == SHELL_RETIRE_OVERFLOW <==> (
                old(self).live == RING_SIZE
                    && !spec_quarantine_elapsed_u32(current_frame, old(self).entries[old(self).tail as int].retired_at)
            ),
            r.action == SHELL_RETIRE_RING ==> (
                old(self).live < RING_SIZE
                    && final(self).live == old(self).live + 1
                    && final(self).entries[old(self).head as int].shell == shell
                    && r.evicted_shell == 0
            ),
            r.action == SHELL_RETIRE_EVICTED_AND_RING ==> (
                old(self).live == RING_SIZE
                    && final(self).live == RING_SIZE
                    && r.evicted_shell != 0
                    && r.evicted_shell == old(self).entries[old(self).tail as int].shell
                    && r.evicted_retired_at == old(self).entries[old(self).tail as int].retired_at
                    && spec_quarantine_elapsed_u32(current_frame, r.evicted_retired_at)
            ),
            r.action == SHELL_RETIRE_OVERFLOW ==> (
                old(self).live == RING_SIZE
                    && final(self).live == RING_SIZE
                    && final(self).head == old(self).head
                    && final(self).tail == old(self).tail
                    && r.evicted_shell == 0
            ),
    ))]
    pub fn push_or_evict(&mut self, shell: usize, current_frame: u32) -> RingRetireResult {
        if self.live < RING_SIZE {
            let slot = self.head;
            let old_live = self.live;
            #[cfg(verus_keep_ghost)]
            let old_tail = self.tail;
            self.entries[slot] = QuarantineEntry {
                shell,
                retired_at: current_frame,
                _pad: 0,
            };
            self.head = next_ring_index(slot);
            self.live = old_live + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(slot as int == ring_slot_index(old_tail as int, old_live as int));
                assert(self.head as int == ring_slot_index(self.tail as int, self.live as int));
                assert forall|k: int| 0 <= k < self.live as int implies
                    self.entries[#[trigger] ring_slot_index(self.tail as int, k)].shell != 0
                by {
                    let idx = ring_slot_index(self.tail as int, k);
                    if k == old_live as int {
                        assert(idx == slot as int);
                        assert(self.entries[slot as int].shell == shell);
                    } else {
                        assert(idx == ring_slot_index(old(self).tail as int, k));
                        assert(idx != slot as int);
                        assert(self.entries[idx] == old(self).entries[idx]);
                        assert(old(self).entries[ring_slot_index(old(self).tail as int, k)].shell != 0);
                    }
                };
            }
            return RingRetireResult {
                evicted_shell: 0,
                evicted_retired_at: 0,
                action: SHELL_RETIRE_RING,
                warn_overflow: 0,
                warn_held: 0,
                unmarked: 0,
            };
        }

        let old_tail = self.tail;
        let oldest = self.entries[old_tail];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(ring_slot_index(old(self).tail as int, 0) == old(self).tail as int);
            assert(oldest.shell != 0);
        }
        if !quarantine_elapsed_u32(current_frame, oldest.retired_at) {
            return RingRetireResult {
                evicted_shell: 0,
                evicted_retired_at: 0,
                action: SHELL_RETIRE_OVERFLOW,
                warn_overflow: 0,
                warn_held: 0,
                unmarked: 0,
            };
        }

        self.entries[old_tail] = QuarantineEntry {
            shell,
            retired_at: current_frame,
            _pad: 0,
        };
        let next = next_ring_index(old_tail);
        self.tail = next;
        self.head = next;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.head as int == ring_slot_index(self.tail as int, self.live as int));
            assert forall|k: int| 0 <= k < self.live as int implies
                self.entries[#[trigger] ring_slot_index(self.tail as int, k)].shell != 0
            by {
                let idx = ring_slot_index(self.tail as int, k);
                if k == (RING_SIZE - 1) as int {
                    assert(idx == old_tail as int);
                    assert(self.entries[old_tail as int].shell == shell);
                } else {
                    assert(idx == ring_slot_index(old(self).tail as int, k + 1));
                    assert(idx != old_tail as int);
                    assert(self.entries[idx] == old(self).entries[idx]);
                    assert(old(self).entries[ring_slot_index(old(self).tail as int, k + 1)].shell != 0);
                }
            };
        }
        RingRetireResult {
            evicted_shell: oldest.shell,
            evicted_retired_at: oldest.retired_at,
            action: SHELL_RETIRE_EVICTED_AND_RING,
            warn_overflow: 0,
            warn_held: 0,
            unmarked: 0,
        }
    }

    /// Pop the oldest entry unconditionally for shutdown/self-check teardown (`SeamShell.DropAll`).
    /// When the ring becomes empty, resets BOTH `head = 0` AND `tail = 0`, preserving `ring_wf`
    /// (fixes the C# `DropAll` bug that reset `_ringHead[k] = 0` while leaving `_ringTail[k]` shifted).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ring_wf(old(self)),
        ensures
            ring_wf(final(self)),
            old(self).live == 0 ==> (r.shell == 0 && final(self).live == 0 && final(self).head == 0 && final(self).tail == 0),
            old(self).live > 0 ==> (
                r.shell != 0
                    && r.shell == old(self).entries[old(self).tail as int].shell
                    && r.retired_at == old(self).entries[old(self).tail as int].retired_at
                    && final(self).live == old(self).live - 1
            ),
            final(self).live == 0 ==> (final(self).head == 0 && final(self).tail == 0),
    ))]
    pub fn pop_any(&mut self) -> QuarantineEntry {
        if self.live == 0 {
            self.head = 0;
            self.tail = 0;
            return QuarantineEntry {
                shell: 0,
                retired_at: 0,
                _pad: 0,
            };
        }
        let old_tail = self.tail;
        let entry = self.entries[old_tail];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(ring_slot_index(old(self).tail as int, 0) == old(self).tail as int);
            assert(entry.shell != 0);
        }
        self.entries[old_tail] = QuarantineEntry {
            shell: 0,
            retired_at: 0,
            _pad: 0,
        };
        self.live -= 1;
        if self.live == 0 {
            self.head = 0;
            self.tail = 0;
        } else {
            self.tail = next_ring_index(old_tail);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.head as int == ring_slot_index(self.tail as int, self.live as int));
                assert forall|k: int| 0 <= k < self.live as int implies
                    self.entries[#[trigger] ring_slot_index(self.tail as int, k)].shell != 0
                by {
                    let idx = ring_slot_index(self.tail as int, k);
                    assert(idx == ring_slot_index(old(self).tail as int, k + 1));
                    assert(idx != old_tail as int);
                    assert(self.entries[idx] == old(self).entries[idx]);
                    assert(old(self).entries[ring_slot_index(old(self).tail as int, k + 1)].shell != 0);
                };
            }
        }
        entry
    }
}

impl Default for QuarantineRing {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        new_quarantine_ring()
    }
}

// ===========================================================================
// 2. PartShell Slot Validation & Range Arithmetic (Verus-verified)
// ===========================================================================

/// Convert `EngineLayout.PartGetWorldSlot` (byte offset) to a validated `Part` vtable slot index.
/// Requires positive 8-byte alignment and strict bounds `1 <= slot < PART_VTABLE_SLOTS`
/// (slot 0 is always the destructor on both Linux and Windows). Returns `-1` on refusal.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0 ==> (1 <= r && (r as usize) < PART_VTABLE_SLOTS && r * 8 == byte_offset),
        byte_offset <= 0 ==> r == -1,
        (byte_offset % 8) != 0 ==> r == -1,
))]
pub const fn part_get_world_slot_from_offset(byte_offset: i32) -> i32 {
    if byte_offset <= 0 || (byte_offset % 8) != 0 {
        return -1;
    }
    let slot = byte_offset / 8;
    if slot <= 0 || (slot as usize) >= PART_VTABLE_SLOTS {
        -1
    } else {
        slot
    }
}

/// Overflow-free half-open range membership test `part in [first, first + count)` for `PartShell.SnapshotForPartRange`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (count > 0 && (part as int) >= (first as int) && (part as int) < (first as int) + (count as int)),
))]
pub const fn part_in_range(part: i32, first: i32, count: i32) -> bool {
    count > 0 && part >= first && ((part as i64) - (first as i64)) < (count as i64)
}

// ===========================================================================
// 3. Vtable Layout, Slot Validation, Registry & Boot Readiness (Verus-verified)
// ===========================================================================

/// True iff `table` is a valid `SeamTable` index (`0..TABLE_COUNT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((table as usize) < TABLE_COUNT),
))]
pub const fn table_is_valid(table: u8) -> bool {
    (table as usize) < TABLE_COUNT
}

/// True iff `logical` is a valid logical slot id (`0..LOGICAL_COUNT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (logical >= 0 && (logical as usize) < LOGICAL_COUNT),
))]
pub const fn logical_id_valid(logical: i32) -> bool {
    logical >= 0 && (logical as usize) < LOGICAL_COUNT
}

/// True iff `kind` is a valid `FacadeKind` (`0..FACADE_KIND_COUNT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((kind as usize) < FACADE_KIND_COUNT),
))]
pub const fn facade_kind_valid(kind: u8) -> bool {
    (kind as usize) < FACADE_KIND_COUNT
}

/// Map a `FacadeKind` to its primary `SeamTable` index (`SeamLayout.PrimaryTable`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r as usize) < TABLE_COUNT,
        kind == FACADE_KIND_OBJECT ==> r == TABLE_GOB,
        kind == FACADE_KIND_STRING ==> r == TABLE_STRING_GOB,
        kind == FACADE_KIND_SCENE ==> r == TABLE_SCENE,
        kind == FACADE_KIND_CAMERA ==> r == TABLE_CAMERA,
))]
pub const fn primary_table_for_kind(kind: u8) -> u8 {
    match kind {
        FACADE_KIND_OBJECT => TABLE_GOB,
        FACADE_KIND_STRING => TABLE_STRING_GOB,
        FACADE_KIND_SCENE => TABLE_SCENE,
        _ => TABLE_CAMERA,
    }
}

/// Validate that every entry in a table's slot order is a non-negative logical id `< LOGICAL_COUNT`.
/// Returns `-1` when all slots are valid, or the first invalid index `>= 0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        slots.len() <= i32::MAX as usize,
    ensures
        r == -1 <==> spec_slots_valid(slots@),
        r >= 0 ==> ((r as usize) < slots.len() && (slots[r as int] < 0 || (slots[r as int] as usize) >= LOGICAL_COUNT)),
))]
pub fn validate_table_slots(slots: &[i16]) -> i32 {
    let mut i: usize = 0;
    while i < slots.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= slots.len(),
                slots.len() <= i32::MAX as usize,
                forall|k: int| 0 <= k < i as int ==>
                    0i16 <= slots[k] && (slots[k] as usize) < LOGICAL_COUNT,
            ]);
            verus_builtin::decreases(slots.len() - i);
        });
        let v = slots[i];
        if v < 0 || (v as usize) >= LOGICAL_COUNT {
            return i as i32;
        }
        i += 1;
    }
    -1
}

/// Total words required for all 6 live + 6 poison vtables (each carrying a 2-word Itanium prefix).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        forall|i: int| 0 <= i < TABLE_COUNT as int ==> slot_counts@[i] <= MAX_TABLE_SLOTS,
    ensures
        r <= TABLE_COUNT * 2 * (2 + MAX_TABLE_SLOTS),
        r >= TABLE_COUNT * 4,
))]
pub fn vtable_layout_words(slot_counts: &[usize; TABLE_COUNT]) -> usize {
    let mut words: usize = 0;
    let mut i: usize = 0;
    while i < TABLE_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= TABLE_COUNT,
                forall|k: int| 0 <= k < TABLE_COUNT as int ==> slot_counts@[k] <= MAX_TABLE_SLOTS,
                words <= i * 8196,
                words >= i * 4,
            ]);
            verus_builtin::decreases(TABLE_COUNT - i);
        });
        let sc = slot_counts[i];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(sc <= MAX_TABLE_SLOTS);
            assert(2 * (2 + sc) <= 8196);
        }
        words += 2 * (2 + sc);
        i += 1;
    }
    words
}

/// Total live virtual slots across all 6 tables (fixes `Facade.Build`'s `words - 2 * tables.Length` count bug).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        forall|i: int| 0 <= i < TABLE_COUNT as int ==> slot_counts[i] <= MAX_TABLE_SLOTS,
    ensures
        r <= TABLE_COUNT * MAX_TABLE_SLOTS,
))]
pub fn vtable_live_slot_total(slot_counts: &[usize; TABLE_COUNT]) -> usize {
    let mut total: usize = 0;
    let mut i: usize = 0;
    while i < TABLE_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= TABLE_COUNT,
                forall|k: int| 0 <= k < TABLE_COUNT as int ==> slot_counts[k] <= MAX_TABLE_SLOTS,
                total <= i * MAX_TABLE_SLOTS,
            ]);
            verus_builtin::decreases(TABLE_COUNT - i);
        });
        total += slot_counts[i];
        i += 1;
    }
    total
}

/// Validate a `vptr` against the contiguous vtable block and compute its exact bitmap coordinates
/// (`Facade.Shell` / `Facade.PointBit`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> (
            table_base != 0
                && table_bytes > 0
                && vptr >= table_base
                && (vptr - table_base) < table_bytes
                && ((vptr - table_base) % 8) == 0
                && (r.word_index as usize) < point_bits_len
        ),
        table_base == 0 ==> r.valid == 0,
        table_bytes == 0 ==> r.valid == 0,
        vptr < table_base ==> r.valid == 0,
))]
pub const fn point_bit_check(
    vptr: usize,
    table_base: usize,
    table_bytes: usize,
    point_bits_len: usize,
) -> PointBitCheck {
    if table_base == 0 || table_bytes == 0 || vptr < table_base {
        return PointBitCheck {
            bit_mask: 0,
            word_index: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let off = vptr - table_base;
    if off >= table_bytes || (off % 8) != 0 {
        return PointBitCheck {
            bit_mask: 0,
            word_index: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let w = off / 8;
    let word_idx = w / 64;
    let bit_idx = (w % 64) as u32;
    if word_idx >= point_bits_len || word_idx > (u32::MAX as usize) {
        return PointBitCheck {
            bit_mask: 0,
            word_index: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    PointBitCheck {
        bit_mask: 1u64 << bit_idx,
        word_index: word_idx as u32,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Validate a `SeamRegistry.Slot` registration attempt.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !spec_logical_id_valid(logical_id) ==> r == REG_ERR_BAD_SLOT,
        (spec_logical_id_valid(logical_id) && new_impl == 0) ==> r == REG_ERR_NULL_IMPL,
        (spec_logical_id_valid(logical_id) && new_impl != 0 && existing_impl != 0 && existing_impl != new_impl)
            ==> r == REG_ERR_CONFLICT,
        (spec_logical_id_valid(logical_id) && new_impl != 0 && (existing_impl == 0 || existing_impl == new_impl))
            ==> r == REG_OK,
))]
pub const fn registry_check_slot(logical_id: i32, existing_impl: usize, new_impl: usize) -> u8 {
    if !logical_id_valid(logical_id) {
        return REG_ERR_BAD_SLOT;
    }
    if new_impl == 0 {
        return REG_ERR_NULL_IMPL;
    }
    if existing_impl != 0 && existing_impl != new_impl {
        return REG_ERR_CONFLICT;
    }
    REG_OK
}

/// Validate a `SeamRegistry.ReplaceEngine` registration attempt.
/// Fixes C#'s missing null-handler and empty-symbol guards.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        symbol_len == 0 ==> r == REG_ERR_BAD_SYMBOL,
        (symbol_len > 0 && handler == 0) ==> r == REG_ERR_NULL_IMPL,
        (symbol_len > 0 && handler != 0 && already_replaced) ==> r == REG_ERR_CONFLICT,
        (symbol_len > 0 && handler != 0 && !already_replaced) ==> r == REG_OK,
))]
pub const fn registry_check_replace(
    symbol_len: usize,
    handler: usize,
    already_replaced: bool,
) -> u8 {
    if symbol_len == 0 {
        return REG_ERR_BAD_SYMBOL;
    }
    if handler == 0 {
        return REG_ERR_NULL_IMPL;
    }
    if already_replaced {
        return REG_ERR_CONFLICT;
    }
    REG_OK
}

/// All-or-nothing seam factory readiness verdict (`SeamService.Initialize`).
/// Proven by Verus: `ready == 1` iff every prerequisite (self-check, `NewCAurObject`,
/// `NewCAurString`, `NewCAurScene`/`NewCAurCamera`, and vtable build) succeeded with `missing_mask == 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ready == 0 || r.ready == 1,
        (r.ready == 1) <==> (selfcheck_ok && has_new_object && has_new_string && has_scene_hooks && vtables_built),
        (r.ready == 1) <==> (r.missing_mask == BOOT_READY && r.missing_count == 0),
        r.missing_count <= 5,
))]
pub const fn factory_readiness_verdict(
    selfcheck_ok: bool,
    has_new_object: bool,
    has_new_string: bool,
    has_scene_hooks: bool,
    vtables_built: bool,
) -> FactoryReadinessVerdict {
    let mut mask: u8 = BOOT_READY;
    let mut count: u32 = 0;
    if !has_new_object {
        mask += BOOT_MISSING_OBJECT;
        count += 1;
    }
    if !has_new_string {
        mask += BOOT_MISSING_STRING;
        count += 1;
    }
    if !has_scene_hooks {
        mask += BOOT_MISSING_SCENE;
        count += 1;
    }
    if !selfcheck_ok {
        mask += BOOT_SELFCHECK_FAILED;
        count += 1;
    }
    if !vtables_built {
        mask += BOOT_VTABLES_FAILED;
        count += 1;
    }
    FactoryReadinessVerdict {
        missing_count: count,
        ready: if count == 0 { 1 } else { 0 },
        missing_mask: mask,
        _pad0: 0,
        _pad1: 0,
    }
}

// ===========================================================================
// 4. Period Clock & SeamHit Capacity / Bitset Bounds (Verus-verified)
// ===========================================================================

/// Step a periodic frame counter (`SeamService.Period`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        period > 0,
    ensures
        r.0 < period,
        (frames < period - 1) ==> (!r.1 && r.0 == frames + 1),
        (frames >= period - 1) ==> (r.1 && r.0 == 0),
))]
pub const fn period_tick(frames: u32, period: u32) -> (u32, bool) {
    if frames >= period - 1 {
        (0, true)
    } else {
        (frames + 1, false)
    }
}

/// Overflow-free power-of-two capacity growth for `SeamHit.SetIgnore`, capped at `HIT_IGNORE_MAX_CAP`.
/// Returns `0` when `need > HIT_IGNORE_MAX_CAP` (refuses corrupted native counts instead of hanging).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        need > HIT_IGNORE_MAX_CAP ==> r == 0,
        (need > 0 && need <= HIT_IGNORE_MAX_CAP) ==> (need <= r && r <= HIT_IGNORE_MAX_CAP),
        need == 0 ==> r == current_cap,
))]
pub fn next_ignore_cap(current_cap: usize, need: usize) -> usize {
    if need == 0 {
        return current_cap;
    }
    if need > HIT_IGNORE_MAX_CAP {
        return 0;
    }
    let mut cap: usize = if current_cap < 64 {
        64
    } else if current_cap > HIT_IGNORE_MAX_CAP {
        HIT_IGNORE_MAX_CAP
    } else {
        current_cap
    };
    while cap < need {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                64 <= cap,
                cap <= HIT_IGNORE_MAX_CAP,
                need <= HIT_IGNORE_MAX_CAP,
            ]);
            verus_builtin::decreases(HIT_IGNORE_MAX_CAP - cap);
        });
        if cap >= HIT_IGNORE_MAX_CAP / 2 {
            cap = HIT_IGNORE_MAX_CAP;
        } else {
            cap = cap * 2;
        }
    }
    cap
}

/// Bounds-checked bit coordinates into `SeamHit`'s per-object ignore bitset.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> (obj_index >= 0 && (r.word as usize) < bitset_words),
        obj_index < 0 ==> r.valid == 0,
))]
pub const fn hit_ignore_bit_coords(obj_index: i32, bitset_words: usize) -> HitIgnoreBitCoords {
    if obj_index < 0 {
        return HitIgnoreBitCoords {
            mask: 0,
            word: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let idx = obj_index as usize;
    let word = idx / 64;
    let bit = (idx % 64) as u32;
    if word >= bitset_words || word > (u32::MAX as usize) {
        return HitIgnoreBitCoords {
            mask: 0,
            word: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    HitIgnoreBitCoords {
        mask: 1u64 << bit,
        word: word as u32,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Whether `SeamHit` may consult/populate its outermost-cast memo (`depth == 0 && eff_ignore <= 512`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (depth == 0 && eff_ignore <= HIT_MEMO_MAX_IGNORE),
))]
pub const fn hit_memo_can_use(depth: usize, eff_ignore: usize) -> bool {
    depth == 0 && eff_ignore <= HIT_MEMO_MAX_IGNORE
}

/// Advance the round-robin memo cursor into `0..HIT_MEMO_SLOTS`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < HIT_MEMO_SLOTS,
))]
pub const fn hit_memo_next_slot(cur: usize) -> usize {
    ((cur % HIT_MEMO_SLOTS) + 1) % HIT_MEMO_SLOTS
}

/// Overflow-free memo ignore-buffer capacity (`SeamHit.SaveMemo`), bounded to `HIT_MEMO_MAX_IGNORE`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= HIT_MEMO_MAX_IGNORE,
        eff_ignore <= HIT_MEMO_MAX_IGNORE ==> r >= eff_ignore,
        r >= 64,
))]
pub const fn hit_memo_buf_cap(cur_len: usize, eff_ignore: usize) -> usize {
    if eff_ignore >= HIT_MEMO_MAX_IGNORE {
        return HIT_MEMO_MAX_IGNORE;
    }
    let doubled = if cur_len >= HIT_MEMO_MAX_IGNORE / 2 {
        HIT_MEMO_MAX_IGNORE
    } else {
        cur_len * 2
    };
    let mut cap = if eff_ignore > doubled { eff_ignore } else { doubled };
    if cap < 64 {
        cap = 64;
    }
    if cap > HIT_MEMO_MAX_IGNORE {
        HIT_MEMO_MAX_IGNORE
    } else {
        cap
    }
}

// Formal Verus proof exercising the quarantine ring & frame clock contract end-to-end:
// verifies that a retired shell cannot be reused or evicted at frame `retired`, `retired + 1799`,
// or a regressed/wrapped frame `50`, and becomes eligible strictly at `retired + QUARANTINE_FRAMES`.
#[cfg(verus_keep_ghost)]
verus! {
    pub fn prove_quarantine_contract() {
        let mut ring = new_quarantine_ring();
        assert(ring_wf(&ring));
        assert(ring.live == 0);

        let r0 = ring.try_reuse(100);
        assert(r0.reused == 0);

        let retired_at: u32 = 100;
        let push = ring.push_or_evict(0x1000, retired_at);
        assert(push.action == SHELL_RETIRE_RING);
        assert(ring.live == 1);

        let e0 = quarantine_elapsed_u32(100, retired_at);
        let e1 = quarantine_elapsed_u32(1899, retired_at);
        let e2 = quarantine_elapsed_u32(50, retired_at);
        let e3 = quarantine_elapsed_u32(1900, retired_at);
        assert(!e0);
        assert(!e1);
        assert(!e2);
        assert(e3);

        // Double-retire is always refused; GUI/unmarked shells are always held.
        let p0 = retire_shell_policy(STATE_RETIRED, FACADE_KIND_OBJECT, SCENE_IN_WORLD);
        let p1 = retire_shell_policy(STATE_LIVE, 9, SCENE_IN_WORLD);
        let p2 = retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_GUI);
        let p3 = retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_NONE);
        let p4 = retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_GUI + SCENE_IN_WORLD);
        let p5 = retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_WORLD);
        assert(p0 == SHELL_RETIRE_IGNORED);
        assert(p1 == SHELL_RETIRE_IGNORED);
        assert(p2 == SHELL_RETIRE_HELD);
        assert(p3 == SHELL_RETIRE_HELD);
        assert(p4 == SHELL_RETIRE_HELD);
        assert(p5 == SHELL_RETIRE_RING);

        // Popping to empty restores head == 0 && tail == 0.
        let popped = ring.pop_any();
        assert(popped.shell != 0);
        assert(ring.live == 0);
        assert(ring.head == 0 && ring.tail == 0);
    }
}

// ===========================================================================
// 5. Pure Float Math, Hashing & Bounds Validation (`SeamHit` / `VisualXform`)
// ===========================================================================

/// FNV-1a 64-bit hash over an array of native ignore-list pointers (`SeamHit.HashIgnore`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn hit_ignore_hash(ptrs: &[u64]) -> u64 {
    if ptrs.is_empty() {
        return 0;
    }
    let mut h: u64 = 14695981039346656037;
    for &p in ptrs {
        h ^= p;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

/// True iff all three components of a `Vector3` are finite (neither NaN nor ±Inf).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn is_finite_vec3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

/// True iff all four components of a `Quaternion` are finite.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn is_finite_quat(q: [f32; 4]) -> bool {
    q[0].is_finite() && q[1].is_finite() && q[2].is_finite() && q[3].is_finite()
}

/// True iff both ray endpoints are finite (`SeamHit.Cast`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn hit_ray_is_valid(from: [f32; 3], to: [f32; 3]) -> bool {
    is_finite_vec3(from) && is_finite_vec3(to)
}

/// True iff an AABB `[bmin, bmax]` is non-finite, inverted (`bmax < bmin`), or zero-volume/collapsed.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn aabb_is_degenerate(bmin: [f32; 3], bmax: [f32; 3]) -> bool {
    if !is_finite_vec3(bmin) || !is_finite_vec3(bmax) {
        return true;
    }
    let dx = bmax[0] - bmin[0];
    let dy = bmax[1] - bmin[1];
    let dz = bmax[2] - bmin[2];
    if !dx.is_finite() || !dy.is_finite() || !dz.is_finite() {
        return true;
    }
    dx <= 0.0 || dy <= 0.0 || dz <= 0.0
}

/// Surface area `2 * (dx*dy + dy*dz + dz*dx)` of an AABB, returning `0.0` for non-finite or inverted boxes
/// (`SeamService.cs` `SeamBridge.PartArea` — guards against NaN/negative area).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn aabb_surface_area(bmin: [f32; 3], bmax: [f32; 3]) -> f32 {
    if !is_finite_vec3(bmin) || !is_finite_vec3(bmax) {
        return 0.0;
    }
    let dx = bmax[0] - bmin[0];
    let dy = bmax[1] - bmin[1];
    let dz = bmax[2] - bmin[2];
    if !dx.is_finite() || !dy.is_finite() || !dz.is_finite() || dx < 0.0 || dy < 0.0 || dz < 0.0 {
        return 0.0;
    }
    let area = 2.0 * (dx * dy + dy * dz + dz * dx);
    if area.is_finite() && area >= 0.0 { area } else { 0.0 }
}

/// Sanitize a visual-transform scale or animation-speed sample: non-finite values fall back to `1.0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn visual_xform_sanitize_scale(raw: f32) -> f32 {
    if raw.is_finite() { raw } else { 1.0 }
}

/// Sanitize visual-transform rotation angles `(x, y, z)`: non-finite values zero out so `NaN != 0`
/// cannot spuriously trigger rotation.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn visual_xform_angles(x: f32, y: f32, z: f32) -> VisualAnglesResult {
    let rx = if x.is_finite() { x } else { 0.0 };
    let ry = if y.is_finite() { y } else { 0.0 };
    let rz = if z.is_finite() { z } else { 0.0 };
    let nz = rx != 0.0 || ry != 0.0 || rz != 0.0;
    VisualAnglesResult {
        x: rx,
        y: ry,
        z: rz,
        non_zero: u8::from(nz),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Single-pass visual-transform adjustment matching `VisualXform.Adjust` with finite guards:
/// - `lerped9` / `target9`: channels `[ScaleX, ScaleY, ScaleZ, RotateX, RotateY, RotateZ, TranslateX, TranslateY, TranslateZ]`.
/// - `lerping`: true iff any finite channel has `lerped9[i] != target9[i]` (immune to `NaN != NaN` stuck-lerp).
/// - `pos`: adds `quat_transform(rot_xyzw, translate)` when translate is non-zero and inputs are finite.
/// - `rot_angles` + `has_rot`: finite-guarded angles for `YawPitchRoll` on the caller side.
/// - `scale`: `scale * sanitized_scale_x` (guarded finite).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn visual_xform_adjust_step(
    pos: [f32; 3],
    rot_xyzw: [f32; 4],
    scale: f32,
    lerped9: &[f32; VISUAL_XFORM_ADJUST_CHANNELS],
    target9: &[f32; VISUAL_XFORM_ADJUST_CHANNELS],
) -> VisualXformAdjustResult {
    let mut lerping = false;
    let mut i = 0;
    while i < VISUAL_XFORM_ADJUST_CHANNELS {
        let a = lerped9[i];
        let b = target9[i];
        if a.is_finite() && b.is_finite() && a != b {
            lerping = true;
            break;
        }
        i += 1;
    }

    let tx = if lerped9[6].is_finite() { lerped9[6] } else { 0.0 };
    let ty = if lerped9[7].is_finite() { lerped9[7] } else { 0.0 };
    let tz = if lerped9[8].is_finite() { lerped9[8] } else { 0.0 };

    let mut out_pos = pos;
    if (tx != 0.0 || ty != 0.0 || tz != 0.0) && is_finite_vec3(pos) && is_finite_quat(rot_xyzw) {
        let d = quat_transform(rot_xyzw, [tx, ty, tz]);
        if is_finite_vec3(d) {
            let np = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
            if is_finite_vec3(np) {
                out_pos = np;
            }
        }
    }

    let ang = visual_xform_angles(lerped9[3], lerped9[4], lerped9[5]);
    let sx = visual_xform_sanitize_scale(lerped9[0]);
    let scaled = if scale.is_finite() { scale * sx } else { scale };
    let out_scale = if scaled.is_finite() { scaled } else { scale };

    VisualXformAdjustResult {
        pos_x: out_pos[0],
        pos_y: out_pos[1],
        pos_z: out_pos[2],
        scale: out_scale,
        rot_x: ang.x,
        rot_y: ang.y,
        rot_z: ang.z,
        has_rot: ang.non_zero,
        lerping: u8::from(lerping),
        _pad0: 0,
        _pad1: 0,
    }
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_clock_monotonic_and_saturates_without_wrap() {
        assert_eq!(advance_frame(0), 1);
        assert_eq!(advance_frame(u64::MAX - 1), u64::MAX);
        assert_eq!(advance_frame(u64::MAX), u64::MAX);

        assert_eq!(advance_frame_u32(0), 1);
        assert_eq!(advance_frame_u32(u32::MAX - 1), u32::MAX);
        assert_eq!(advance_frame_u32(u32::MAX), u32::MAX);
    }

    #[test]
    fn quarantine_elapsed_boundary_off_by_one_and_no_wrap_uaf() {
        assert!(!quarantine_elapsed_u32(100, 100));
        assert!(!quarantine_elapsed_u32(100 + QUARANTINE_FRAMES - 1, 100));
        assert!(quarantine_elapsed_u32(100 + QUARANTINE_FRAMES, 100));
        assert!(quarantine_elapsed_u32(100 + QUARANTINE_FRAMES + 1, 100));
        // Regressed / wrapped frame must NEVER look elapsed (fixes C# uint wrap UAF!).
        assert!(!quarantine_elapsed_u32(0, 1));
        assert!(!quarantine_elapsed_u32(50, u32::MAX));
        assert!(!quarantine_elapsed(10, 20, 0));
        assert!(quarantine_elapsed(20, 20, 0));
    }

    #[test]
    fn ring_never_reuses_or_evicts_prematurely_and_resets_cleanly_on_drop() {
        let mut ring = QuarantineRing::new();
        // Fill ring at frame 10.
        for k in 0..RING_SIZE {
            let res = ring.push_or_evict(0x1000 + k * 16, 10);
            assert_eq!(res.action, SHELL_RETIRE_RING);
            assert_eq!(res.evicted_shell, 0);
        }
        assert_eq!(ring.live, RING_SIZE);

        // One frame before quarantine expiry: reuse refused, push overflows instead of evicting!
        let r_early = ring.try_reuse(10 + QUARANTINE_FRAMES - 1);
        assert_eq!(r_early.reused, 0);
        assert_eq!(r_early.shell, 0);
        let p_early = ring.push_or_evict(0xDEAD_0000, 10 + QUARANTINE_FRAMES - 1);
        assert_eq!(p_early.action, SHELL_RETIRE_OVERFLOW);
        assert_eq!(p_early.evicted_shell, 0);
        assert_eq!(ring.live, RING_SIZE);

        // Exactly at quarantine expiry: reuse returns oldest shell (0x1000).
        let r_ok = ring.try_reuse(10 + QUARANTINE_FRAMES);
        assert_eq!(r_ok.reused, 1);
        assert_eq!(r_ok.shell, 0x1000);
        assert_eq!(r_ok.retired_at, 10);
        assert_eq!(ring.live, RING_SIZE - 1);

        // Refill one slot, then push another at expiry: evicts second oldest (0x1010).
        let p_refill = ring.push_or_evict(0x2000_0000, 10 + QUARANTINE_FRAMES);
        assert_eq!(p_refill.action, SHELL_RETIRE_RING);
        assert_eq!(ring.live, RING_SIZE);

        let p_evict = ring.push_or_evict(0x2000_0010, 10 + QUARANTINE_FRAMES);
        assert_eq!(p_evict.action, SHELL_RETIRE_EVICTED_AND_RING);
        assert_eq!(p_evict.evicted_shell, 0x1010);
        assert_eq!(p_evict.evicted_retired_at, 10);
        assert_eq!(ring.live, RING_SIZE);

        // Drain everything via pop_any: must leave head == 0 && tail == 0 (no C# DropAll skew!).
        let mut popped = 0;
        while ring.live > 0 {
            let e = ring.pop_any();
            assert_ne!(e.shell, 0);
            popped += 1;
        }
        assert_eq!(popped, RING_SIZE);
        assert_eq!(ring.head, 0);
        assert_eq!(ring.tail, 0);
        assert_eq!(ring.pop_any().shell, 0);
    }

    #[test]
    fn retire_policy_prevents_double_retire_bad_kind_and_holds_gui_and_unmarked() {
        assert_eq!(
            retire_shell_policy(STATE_RETIRED, FACADE_KIND_OBJECT, SCENE_IN_WORLD),
            SHELL_RETIRE_IGNORED
        );
        assert_eq!(
            retire_shell_policy(STATE_NONE, FACADE_KIND_OBJECT, SCENE_IN_WORLD),
            SHELL_RETIRE_IGNORED
        );
        assert_eq!(
            retire_shell_policy(STATE_LIVE, 4, SCENE_IN_WORLD),
            SHELL_RETIRE_IGNORED
        );
        assert_eq!(
            retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_NONE),
            SHELL_RETIRE_HELD
        );
        assert_eq!(
            retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_GUI),
            SHELL_RETIRE_HELD
        );
        assert_eq!(
            retire_shell_policy(
                STATE_LIVE,
                FACADE_KIND_OBJECT,
                SCENE_IN_GUI | SCENE_IN_WORLD
            ),
            SHELL_RETIRE_HELD
        );
        assert_eq!(
            retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_WORLD),
            SHELL_RETIRE_RING
        );
        assert!(is_unmarked_shell(FACADE_KIND_OBJECT, SCENE_NONE));
        assert!(!is_unmarked_shell(FACADE_KIND_SCENE, SCENE_NONE));
        assert_eq!(retire_part_policy(SCENE_IN_GUI), PART_RETIRE_HOLD);
        assert_eq!(retire_part_policy(SCENE_IN_WORLD), PART_RETIRE_QUARANTINE);
    }

    #[test]
    fn held_runaway_crossings_first_report_and_dangler_key() {
        assert!(!held_runaway(2048));
        assert!(!held_runaway(4095));
        assert!(held_runaway(4096));
        assert!(!held_runaway(6000));
        assert!(held_runaway(8192));
        assert!(held_runaway(1 << 20));

        assert!(!crosses_scene_boundary(SCENE_NONE, true));
        assert!(!crosses_scene_boundary(SCENE_NONE, false));
        assert!(crosses_scene_boundary(SCENE_IN_WORLD, false));
        assert!(crosses_scene_boundary(SCENE_IN_GUI, true));
        assert!(!crosses_scene_boundary(SCENE_IN_WORLD, true));
        assert!(!crosses_scene_boundary(SCENE_IN_GUI, false));

        let f1 = first_report_bit(0, 25);
        assert_eq!(f1.is_first, 1);
        let f2 = first_report_bit(f1.new_mask, 25);
        assert_eq!(f2.is_first, 0);
        assert_eq!(f2.new_mask, f1.new_mask);
        // Unnamed (-1) maps safely to bit 31 without UB.
        let fu = first_report_bit(0, SEAM_SLOT_UNNAMED);
        assert_eq!(fu.is_first, 1);
        assert_eq!(fu.new_mask, 1u32 << 31);

        // Collision-free dangler key for logical == -1 vs distinct callers.
        assert_ne!(dangler_key(1, 2, -1), dangler_key(1, 3, -1));
        assert_ne!(dangler_key(1, 0, -1), dangler_key(1, 0xFFFF, 0));
    }

    #[test]
    fn vtable_validation_point_bit_registry_and_boot_verdict() {
        assert_eq!(validate_table_slots(&[0, 1, 278]), -1);
        assert_eq!(validate_table_slots(&[0, -1, 5]), 1);
        assert_eq!(validate_table_slots(&[0, 279]), 1);

        let counts = [94, 88, 41, 143, 52, 94];
        assert_eq!(vtable_live_slot_total(&counts), 512);
        assert_eq!(vtable_layout_words(&counts), 2 * (12 + 512));

        let ok_pt = point_bit_check(0x1010, 0x1000, 128, 1);
        assert_eq!(ok_pt.valid, 1);
        assert_eq!(ok_pt.word_index, 0);
        assert_eq!(ok_pt.bit_mask, 1u64 << 2);
        // Misaligned or out-of-range vptrs refused.
        assert_eq!(point_bit_check(0x1004, 0x1000, 128, 1).valid, 0);
        assert_eq!(point_bit_check(0x1080, 0x1000, 128, 1).valid, 0);
        assert_eq!(point_bit_check(0x0FF8, 0x1000, 128, 1).valid, 0);
        assert_eq!(point_bit_check(0x1010, 0, 128, 1).valid, 0);

        assert_eq!(registry_check_slot(-1, 0, 0x100), REG_ERR_BAD_SLOT);
        assert_eq!(registry_check_slot(279, 0, 0x100), REG_ERR_BAD_SLOT);
        assert_eq!(registry_check_slot(5, 0, 0), REG_ERR_NULL_IMPL);
        assert_eq!(registry_check_slot(5, 0x100, 0x200), REG_ERR_CONFLICT);
        assert_eq!(registry_check_slot(5, 0x100, 0x100), REG_OK);
        assert_eq!(registry_check_slot(5, 0, 0x100), REG_OK);

        assert_eq!(registry_check_replace(0, 0x100, false), REG_ERR_BAD_SYMBOL);
        assert_eq!(registry_check_replace(10, 0, false), REG_ERR_NULL_IMPL);
        assert_eq!(registry_check_replace(10, 0x100, true), REG_ERR_CONFLICT);
        assert_eq!(registry_check_replace(10, 0x100, false), REG_OK);

        let ready = factory_readiness_verdict(true, true, true, true, true);
        assert_eq!(ready.ready, 1);
        assert_eq!(ready.missing_mask, BOOT_READY);
        assert_eq!(ready.missing_count, 0);

        let partial = factory_readiness_verdict(true, true, false, false, true);
        assert_eq!(partial.ready, 0);
        assert_eq!(partial.missing_mask, BOOT_MISSING_STRING | BOOT_MISSING_SCENE);
        assert_eq!(partial.missing_count, 2);
    }

    #[test]
    fn part_slot_range_and_hit_helpers_handle_boundaries_and_overflow() {
        assert_eq!(part_get_world_slot_from_offset(0x20), 4); // Linux
        assert_eq!(part_get_world_slot_from_offset(0x18), 3); // Windows
        assert_eq!(part_get_world_slot_from_offset(0), -1); // Destructor / unresolved
        assert_eq!(part_get_world_slot_from_offset(0x24), -1); // Misaligned!
        assert_eq!(part_get_world_slot_from_offset(16 * 8), -1); // Out of range

        assert!(part_in_range(10, 10, 5));
        assert!(part_in_range(14, 10, 5));
        assert!(!part_in_range(15, 10, 5));
        assert!(!part_in_range(9, 10, 5));
        // Overflow-safe near i32::MAX!
        assert!(part_in_range(i32::MAX, i32::MAX - 2, 10));
        assert!(!part_in_range(0, i32::MAX - 2, 10));

        assert_eq!(next_ignore_cap(0, 10), 64);
        assert_eq!(next_ignore_cap(64, 65), 128);
        assert_eq!(next_ignore_cap(64, HIT_IGNORE_MAX_CAP), HIT_IGNORE_MAX_CAP);
        assert_eq!(next_ignore_cap(64, HIT_IGNORE_MAX_CAP + 1), 0);
        assert_eq!(next_ignore_cap(64, usize::MAX), 0);

        let c_ok = hit_ignore_bit_coords(65, 2);
        assert_eq!(c_ok.valid, 1);
        assert_eq!(c_ok.word, 1);
        assert_eq!(c_ok.mask, 2);
        assert_eq!(hit_ignore_bit_coords(-1, 2).valid, 0);
        assert_eq!(hit_ignore_bit_coords(128, 2).valid, 0);

        assert!(hit_memo_can_use(0, 512));
        assert!(!hit_memo_can_use(1, 0));
        assert!(!hit_memo_can_use(0, 513));
        assert_eq!(hit_memo_next_slot(3), 0);
        assert_eq!(hit_memo_buf_cap(usize::MAX, 10), HIT_MEMO_MAX_IGNORE);
        assert_eq!(hit_memo_buf_cap(0, 10), 64);
    }

    #[test]
    fn float_bounds_hit_and_visual_xform_guards() {
        assert!(!aabb_is_degenerate([0.0, 0.0, 0.0], [1.0, 2.0, 3.0]));
        assert!(aabb_is_degenerate([1.0, 0.0, 0.0], [1.0, 2.0, 3.0]));
        assert!(aabb_is_degenerate([f32::NAN, 0.0, 0.0], [1.0, 2.0, 3.0]));

        assert_eq!(aabb_surface_area([0.0, 0.0, 0.0], [2.0, 3.0, 4.0]), 52.0);
        assert_eq!(aabb_surface_area([2.0, 0.0, 0.0], [1.0, 3.0, 4.0]), 0.0);
        assert_eq!(aabb_surface_area([f32::NAN, 0.0, 0.0], [1.0, 1.0, 1.0]), 0.0);

        assert!(hit_ray_is_valid([0.0, 0.0, 0.0], [1.0, 2.0, 3.0]));
        assert!(!hit_ray_is_valid([f32::INFINITY, 0.0, 0.0], [1.0, 2.0, 3.0]));

        assert_eq!(visual_xform_sanitize_scale(2.5), 2.5);
        assert_eq!(visual_xform_sanitize_scale(f32::NAN), 1.0);
        assert_eq!(visual_xform_sanitize_scale(f32::INFINITY), 1.0);

        let ang_nan = visual_xform_angles(f32::NAN, 0.0, 0.0);
        assert_eq!(ang_nan.non_zero, 0);
        assert_eq!(ang_nan.x, 0.0);

        // Identity rotation + translation + scale + NaN-safe lerp check.
        let lerped = [2.0, 1.0, 1.0, 0.0, 0.5, 0.0, 1.0, 2.0, 3.0];
        let target = [2.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 2.0, 3.0];
        let adj = visual_xform_adjust_step([10.0, 20.0, 30.0], [0.0, 0.0, 0.0, 1.0], 3.0, &lerped, &target);
        assert_eq!(adj.pos_x, 11.0);
        assert_eq!(adj.pos_y, 22.0);
        assert_eq!(adj.pos_z, 33.0);
        assert_eq!(adj.scale, 6.0);
        assert_eq!(adj.has_rot, 1);
        assert_eq!(adj.rot_y, 0.5);
        assert_eq!(adj.lerping, 1);

        // NaN in lerp endpoints must NOT stick `lerping` true or poison `scale`.
        let nan_arr = [f32::NAN; 9];
        let adj_nan = visual_xform_adjust_step([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0], 2.0, &nan_arr, &nan_arr);
        assert_eq!(adj_nan.lerping, 0);
        assert_eq!(adj_nan.has_rot, 0);
        assert_eq!(adj_nan.scale, 2.0);
        assert_eq!((adj_nan.pos_x, adj_nan.pos_y, adj_nan.pos_z), (1.0, 2.0, 3.0));
    }

    #[test]
    fn quarantine_ring_multi_lap_fifo_wraparound_and_drop_all_reuse() {
        let mut ring = new_quarantine_ring();
        // Fill first lap with strictly increasing timestamps.
        for i in 0..RING_SIZE {
            let r = ring.push_or_evict(0x1000 + i * 8, i as u32);
            assert_eq!(r.action, SHELL_RETIRE_RING);
            assert_eq!(ring.live, i + 1);
        }
        // Drive 3 full laps (3 * RING_SIZE) via eviction when elapsed, asserting strict FIFO order.
        for lap in 0..(3 * RING_SIZE) {
            let expected_evict = 0x1000 + lap * 8;
            let push_shell = 0x1000 + (RING_SIZE + lap) * 8;
            let head_ts = ring.entries[ring.head].retired_at;
            let now = head_ts + QUARANTINE_FRAMES;
            // One frame too early -> overflow, ring untouched!
            let early = ring.push_or_evict(push_shell, now - 1);
            assert_eq!(early.action, SHELL_RETIRE_OVERFLOW);
            assert_eq!(early.evicted_shell, 0);
            // At exact quarantine boundary -> evicts oldest FIFO entry!
            let ok = ring.push_or_evict(push_shell, now);
            assert_eq!(ok.action, SHELL_RETIRE_EVICTED_AND_RING);
            assert_eq!(ok.evicted_shell, expected_evict);
            assert_eq!(ring.live, RING_SIZE);
        }
        // Interleave reuse + refill across wrap boundary.
        let base_idx = 3 * RING_SIZE;
        let reuse_now = ring.entries[ring.head].retired_at + QUARANTINE_FRAMES;
        let reused = ring.try_reuse(reuse_now);
        assert_eq!(reused.reused, 1);
        assert_eq!(reused.shell, 0x1000 + base_idx * 8);
        assert_eq!(ring.live, RING_SIZE - 1);
        // Drain all remaining entries and confirm exact count & post-drop clean reuse.
        let mut drained = 0usize;
        let mut prev_shell = reused.shell;
        loop {
            let e = ring.pop_any();
            if e.shell == 0 {
                break;
            }
            assert_eq!(e.shell, prev_shell + 8);
            prev_shell = e.shell;
            drained += 1;
        }
        assert_eq!(drained, RING_SIZE - 1);
        assert_eq!((ring.live, ring.head, ring.tail), (0, 0, 0));
        // Ring works cleanly after DropAll.
        let after = ring.push_or_evict(0xDEAD_BEEF, 99_999);
        assert_eq!(after.action, SHELL_RETIRE_RING);
        assert_eq!(ring.live, 1);
        assert_eq!(ring.pop_any().shell, 0xDEAD_BEEF);
    }

    #[test]
    fn seam_numerical_and_integer_extremes() {
        // Huge AABB overflowing area to +Inf must clamp/return 0.0, not +Inf/NaN.
        assert_eq!(aabb_surface_area([-1e20, -1e20, -1e20], [1e20, 1e20, 1e20]), 0.0);
        assert!(aabb_is_degenerate([-2e38, 0.0, 0.0], [2e38, 1.0, 1.0]));
        // Scale overflow in VisualXform preserves previous scale instead of Inf.
        let lerped = [2.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let adj_ovf = visual_xform_adjust_step([0.0; 3], [0.0, 0.0, 0.0, 1.0], f32::MAX, &lerped, &lerped);
        assert!(adj_ovf.scale.is_finite());
        // Integer wrapping / boundaries on point_bit_check, first_report_bit, dangler_key.
        assert_eq!(point_bit_check(usize::MAX - 16, usize::MAX - 8, 64, 8).valid, 0);
        assert_eq!(point_bit_check(usize::MAX, 16, 64, 8).valid, 0);
        assert_eq!(point_bit_check(usize::MAX - 8, usize::MAX - 16, 64, 8).valid, 1);
        let fr_min = first_report_bit(0, i32::MIN);
        assert_eq!(fr_min.is_first, 1);
        assert_ne!(fr_min.new_mask, 0);
        let dk = dangler_key(i32::MIN, i32::MAX, -1);
        assert_eq!(dk & 0xFFFF, 0xFFFF);
        assert_eq!((dk >> 16) & 0xFF_FFFF, (i32::MAX as u64) & 0xFF_FFFF);
    }
}
