//! Constants, `#[repr(C)]` FFI-safe structs, and shared Verus specifications for the Alloy Aurora Seam.

extern crate alloc;

use alloc::vec::Vec;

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
