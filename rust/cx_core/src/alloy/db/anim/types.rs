//! Shared constants, C-ABI POD structs, and Verus specifications for `alloy::db::anim`
//! (Phase 18 Slice 2: `DbAnim*.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::alloy::sims::{QuatXyzw, Vec3F};

// ===========================================================================
// Constants (Verus-visible integer constants)
// ===========================================================================

/// Animation runs in a short block, the unit the run pool is counted in (`DbAnim.BlockRuns`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_RUNS: usize = 8;

/// Maximum run-pool blocks (`DbAnim.MaxBlocks = SceneDb.MaxObjects`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_BLOCKS: usize = 65_536;

/// Attach-chain runaway guard (`DbAnim.MaxAttach`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_ATTACH: i32 = 8;

/// Dependency / hierarchy walk recursion cap (`DbAnim.MaxDepth`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_DEPTH: i32 = 64;

/// Lifecycle event `sprintf` buffer size including NUL (`DbAnim.NameMax = 0x40`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_NAME_MAX: usize = 64;

/// Event callback re-entry depth guard (`DbAnim.MaxEventDepth`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_EVENT_DEPTH: i32 = 16;

/// Maximum interned distinct animation name sets (`DbAnim.MaxAnimNames`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_ANIM_NAMES: usize = 8192;

/// Renderer bone palette stride (`AlloyRenderer.BoneCount`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_BONE_COUNT: usize = 64;

/// Maximum bone palette slot index whose `(slot + 1) * 64` stays within `i32`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_BONE_SLOT: i32 = 33_554_430;

/// Maximum skinned vertices per creature stitch (`DbAnim.MaxStitchVerts = 1 << 16`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_STITCH_VERTS: usize = 65_536;

/// Maximum skinned parts per creature stitch (`DbAnim.MaxStitchParts = 32`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_STITCH_PARTS: usize = 32;

/// Power-of-two dangly bone cell classes: log2 = 1..=6 -> cells 2, 4, 8, 16, 32, 64 (`DbAnim.DanglyCellClasses`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_DANGLY_CELL_CLASSES: usize = 7;

/// Maximum hops in rest-pose world composition (`DbAnim.MaxRestHops`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_REST_HOPS: i32 = 256;

/// `ComposeCause.Count` (`Other, Stepped, DirtyList, PartMark, Child, Parent`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_COMPOSE_CAUSE_COUNT: usize = 6;

/// Maximum `SceneDb.MaxParts` (`1 << 19`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_MAX_PARTS: usize = 524_288;

/// Animation rate strides per distance/rank band (`DbAnim.Rate.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_RATE_MID_STRIDE: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_RATE_FAR_STRIDE: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_RATE_VERY_FAR_STRIDE: u32 = 8;

/// Maximum off-phase overdue flushes per world pass (`DbAnim.MaxOverdueFlushesPerPass`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_RATE_MAX_OVERDUE_FLUSHES: i32 = 6;

/// Crowd scaling creature thresholds (`DbAnim.CrowdSoftStart`, `CrowdFullAt`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_CROWD_SOFT_START: i32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_CROWD_FULL_AT: i32 = 48;

/// Closest-N non-PC creature rank caps (`DbAnim.RankBand1Max`, `RankBand2Max`, `RankBand4Max`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_RANK_BAND1_MAX: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_RANK_BAND2_MAX: usize = 28;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_RANK_BAND4_MAX: usize = 48;

/// Preallocated per-pass creature distance buffer cap (`DbAnim.RankCap`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_RANK_CAP: usize = 256;

/// `RunFlags` bit constants (`DbAnim.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_FADE_OUT: i32 = 0x1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_NO_FADE_IN: i32 = 0x2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_LOOP: i32 = 0x4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_ADD_IN: i32 = 0x8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_INHERIT_TIME: i32 = 0x10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_QUEUED: i32 = 0x20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_NO_REUSE: i32 = 0x40;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_END_ONLY: i32 = 0x80;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_TRACE: i32 = 0x100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FLAG_FADE_NOW: i32 = 0x200;

/// `ObjAnim` flag bits (`DbAnim.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ANIM_ANIMATING: u32 = 0x0001;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ANIM_FORCED: u32 = 0x0002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ANIM_SYNC: u32 = 0x0008;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ANIM_SEATED: u32 = 0x0010;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ANIM_MOVED: u32 = 0x0020;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ANIM_SKIN_DUE: u32 = 0x0040;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ANIM_POSE_OWED: u32 = 0x0080;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ANIM_CHILDREN_DUE: u32 = 0x0100;

/// `DbBehaviorKind` discriminants (`DbAnim.Behavior.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_UNKNOWN: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_BASE: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_ATTACH: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_ATTACH_TRANSLATE: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_ATTACH_ROTATE: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_ATTACH_NO_ORIENTATION: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_ATTACH_GUI_SCALE: i32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_CROSS_SCENE_ATTACH: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_CROSS_SCENE_ATTACH_OFFSET: i32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_SUBWINDOW: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_NAVIGATE: i32 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_CAMERA_FOLLOW: i32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_CAMERA_LOOSE_FOLLOW: i32 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEH_KIND_CAMERA_ON_A_STICK: i32 = 12;

/// Canonical MDL controller file IDs (`ModelDef.cs: Ctl`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_POSITION: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_ORIENTATION: i32 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_SCALE: i32 = 36;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_LIGHT_COLOR: i32 = 76;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_LIGHT_RADIUS: i32 = 88;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_SELF_ILLUM: i32 = 100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_ALPHA: i32 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_LIGHT_MUL: i32 = 140;

/// `PartKind` enum discriminants (`SceneDb.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_DUMMY: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_MESH: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_SKIN: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_DANGLY: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_ANIM_MESH: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_EMITTER: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_LIGHT: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_REFERENCE: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_AABB: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_CAMERA: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_TRIGGER: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KIND_MERGED: u8 = 11;

/// Kind-scoped controller dispatch verdicts (`DbAnim.Pose.cs: Control`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_POSITION: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_ORIENTATION: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_SCALE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_LIGHT_COLOR: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_LIGHT_RADIUS: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_LIGHT_MUL: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_LIGHT_UNCARRIED: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_MESH_ALPHA: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_MESH_SELF_ILLUM: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_DISPATCH_CHANNEL: u8 = 9;

/// `DbAnim.DanglyPath` discriminants (`DbAnim.Dangly.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_PATH_REST: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_PATH_RIGGED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_PATH_VANILLA: u8 = 2;

/// `HitTest` model classification bits (`HitTest.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_CLASS_EFFECT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_CLASS_DOOR: u8 = 8;

/// Rate deferral decision actions (`DbAnim.Rate.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RATE_ACT_RUN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RATE_ACT_DEFER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RATE_ACT_RUN_CHARGE_OVERDUE: u8 = 2;

/// FNV-1a 32-bit constants (`DbAnim.DanglyBody.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FNV1A32_OFFSET: u32 = 2_166_136_261;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FNV1A32_PRIME: u32 = 16_777_619;

/// FNV-1a 64-bit constants for case-insensitive bone name hashing.
pub const FNV1A64_OFFSET: u64 = 14_695_981_039_346_656_037;
pub const FNV1A64_PRIME: u64 = 1_099_511_628_211;

// ===========================================================================
// Float Constants (External to Verus)
// ===========================================================================

pub const LOOKAT_EASE_SECONDS: f32 = 0.25;
pub const LOOKAT_LIMIT_MAX_DEG: f32 = 89.0;
pub const LOOKAT_MIN_DIR_LEN: f32 = 1e-4;
pub const RUN_INIT_TIME_EPS: f32 = 1e-5;
pub const STITCH_EPS: f32 = 1e-4;
pub const STITCH_CELL: f32 = STITCH_EPS * 2.0;
pub const WEAVE_SMOOTH_CREASE_COS: f32 = 0.5;
pub const WEAVE_NORMAL_SAME_COS: f32 = 1.0 - 1e-6;
pub const WEAVE_MATRIX_NEAR_EPS: f32 = 1e-5;
pub const WEAVE_DEGREE_RAD: f32 = core::f32::consts::PI / 180.0;
pub const DANGLY_BREEZE_TURN: f32 = 0.05;
pub const DANGLY_POSE_COS_HALF: f32 = 0.999_961_9;
pub const DANGLY_POSE_MOVE: f32 = 0.01;
pub const DANGLY_POSE_SETTLE: f32 = 0.005;
pub const DANGLY_HANDOVER_FADE: f32 = 0.25;
pub const DANGLY_WALL_POSE_SLACK: f32 = 1e-4;
pub const VIEWGATE_SHADOW_DROP: f32 = 5.0;
pub const RATE_BAND_HYST: f32 = 0.15;
pub const RATE_RANK_HYST_SQ: f32 = (1.0 + RATE_BAND_HYST) * (1.0 + RATE_BAND_HYST);
pub const RATE_MAX_HELD: f32 = 0.1;
pub const RATE_MAX_HELD_HARD: f32 = 0.25;
pub const RATE_CROWD_MIN_SCALE: f32 = 0.45;
pub const RATE_FAR_BAND_MULT: f32 = 2.0;
pub const RATE_VERY_FAR_BAND_MULT: f32 = 3.0;

// ===========================================================================
// C-ABI POD Structs (Integer / Verus-Verified)
// ===========================================================================

/// Tail-identity fill decision for `FillBonePalette` (`DbAnim.Skin.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SkinTailPlan {
    pub fill_tail: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub fill_start: u32,
    pub fill_count: u32,
    pub next_tail_slot: i32,
    pub next_tail_limit: u32,
}

/// Window roll & budget verdict for `WallBudgetLeft` (`DbAnim.DanglyWalls.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WallBudgetPlan {
    pub allowed: u8,
    pub rolled: u8,
    pub _pad: [u8; 6],
    pub next_window_at: i64,
    pub next_spent: i64,
}

/// Overflow-safe packing summary for `Weave.Packed` (`DbAnim.Weave.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StitchPackResult {
    pub written: u32,
    pub clamped_indices: u32,
}

// ===========================================================================
// C-ABI POD Structs (Float / External to Verus)
// ===========================================================================

/// Linear ramp step output (`DbAnim.Ramp`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AnimRampOut {
    pub value: f32,
    pub rate: f32,
    pub changed: u8,
    pub _pad: [u8; 3],
}

/// Visual-scale setter computation (`DbAnim.SetVisScale`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AnimVisScaleOut {
    pub value: f32,
    pub target: f32,
    pub rate: f32,
    pub immediate: u8,
    pub _pad: [u8; 3],
}

/// Rebound run playhead output (`DbAnim.RebindActiveRuns`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AnimRebindOut {
    pub time: f32,
    pub prev: f32,
}

/// Phase-1 run time advance / fade-out ladder output (`DbAnim.Advance`).
/// Kept pure so the caller can dispatch re-entrant `Loop`/`Done`/`StartQueued` callbacks safely.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AnimAdvancePhase {
    pub prev: f32,
    pub time: f32,
    pub weight: f32,
    pub blend: f32,
    pub done: u8,
    /// `0 = none, 1 = loop_neg (t < 0 && rate <= 0), 2 = loop_pos (t > len && rate >= 0)`
    pub wrap_event: u8,
    /// `1` if caller must run `StartQueued(k - 1)` before fade decrement.
    pub need_start_queued: u8,
    /// `1` if caller must remove run `k` and fire `Done` immediately (already `done != 0` & `FadeOut`).
    pub remove_and_done: u8,
}

/// Phase-2 blend weight ramp output (`DbAnim.Advance`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AnimWeightRampOut {
    pub weight: f32,
    pub blend: f32,
    pub crossfaded: u8,
    pub evict_older: u8,
    pub _pad: [u8; 2],
}

/// Sanitized look-at limits (`DbAnim.LookAtBeginParts`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LookAtLimits {
    pub yaw_limit: f32,
    pub pitch_limit: f32,
    pub max_dist: f32,
}

/// Look-at direction angles (`DbAnim.Angles`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LookAtAnglesOut {
    pub yaw: f32,
    pub pitch: f32,
    pub valid: u8,
    pub _pad: [u8; 3],
}

/// Look-at fade-out step (`DbAnim.LookAtStep`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LookAtFadeOut {
    pub weight: f32,
    pub finished: u8,
    pub _pad: [u8; 3],
}

/// Pose output for behavior solvers (`Navigate`, `OnAStick`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BehaviorPoseOut {
    pub pos: Vec3F,
    pub rot: QuatXyzw,
    pub changed: u8,
    pub _pad: [u8; 3],
}

/// Normal-change diagnostic for `Weave.HealGroup`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WeaveNormalOut {
    pub changed: u8,
    pub over_one_deg: u8,
    pub _pad: [u8; 2],
    pub angle_deg: f32,
}

/// Hand-over fade-out step result (`DbAnim.DanglyFadeOut`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DanglyFadeOut {
    pub next_left: f32,
    pub move_dist: f32,
}

/// AnimMesh morph frame + alpha plan (`DbAnim.Morph`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DynMorphPlan {
    pub pos_frame: i32,
    pub uv_frame: i32,
    pub pos_alpha: f32,
    pub uv_alpha: f32,
    pub lerp_pos: u8,
    pub lerp_uv: u8,
    pub _pad: [u8; 2],
}

/// Closest-N creature rank squared-distance cutoffs (`DbAnim.ComputeRankCutoffs`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RateRankCutoffs {
    pub rank1_max_sq: f32,
    pub rank2_max_sq: f32,
    pub rank4_max_sq: f32,
}

/// Full rate-step deferral and time-accumulation output (`DbAnim.RateStep`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RateStepOut {
    /// Step time to advance by (`>= 0`) when running, or `-1.0` when deferred.
    pub step_dt: f32,
    /// Updated held accumulator.
    pub next_held: f32,
    /// `RATE_ACT_RUN`, `RATE_ACT_DEFER`, or `RATE_ACT_RUN_CHARGE_OVERDUE`.
    pub action: u8,
    pub _pad: [u8; 3],
}

// ===========================================================================
// Verus Type Specs & Shared Spec Functions
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExSkinTailPlan(SkinTailPlan);

    #[verifier::external_type_specification]
    pub struct ExWallBudgetPlan(WallBudgetPlan);

    #[verifier::external_type_specification]
    pub struct ExStitchPackResult(StitchPackResult);

    pub open spec fn spec_is_pow2_bone_cell(c: int) -> bool {
        c == 2 || c == 4 || c == 8 || c == 16 || c == 32 || c == 64
    }

    pub open spec fn spec_is_rate_stride(s: int) -> bool {
        s == 1 || s == 2 || s == 4 || s == 8
    }

    /// True iff timestamp `at` falls in the half-open non-wrapping window.
    pub open spec fn spec_event_in_nonwrap(at: int, from: int, to: int, reverse: bool) -> bool {
        if !reverse {
            from < at && at <= to
        } else {
            to <= at && at < from
        }
    }

    /// True iff timestamp `at` falls in the tail half of a wrapping window (`from > to` forward, `from < to` reverse).
    pub open spec fn spec_event_in_wrap_tail(at: int, from: int, reverse: bool) -> bool {
        if !reverse {
            at > from
        } else {
            at < from
        }
    }

    /// True iff timestamp `at` falls in the head half of a wrapping window (`from > to` forward, `from < to` reverse).
    pub open spec fn spec_event_in_wrap_head(at: int, to: int, reverse: bool) -> bool {
        if !reverse {
            at <= to
        } else {
            at >= to
        }
    }
}
