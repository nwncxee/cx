//! Shared constants, `#[repr(C)]` ABI-safe POD structs, Verus external type specifications,
//! and shared spec helpers for `alloy::pass::lighting`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 1. CasterPass & CasterGather Constants
// ===========================================================================

/// Maximum directional sun cascades (`CasterPass.MaxCascades`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_MAX_CASCADES: usize = 4;

/// Maximum local-light shadow cube slots (`CasterPass.MaxCubes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_MAX_CUBES: usize = 64;

/// Faces per shadow cube (`CasterPass.CubeFaces`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_CUBE_FACES: i32 = 6;

/// Bitmask covering all 6 cube faces (`(1 << 6) - 1 = 0x3F`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_ALL_FACES: i32 = 0x3F;

/// `DrawElementsIndirectCommand` uint count (5) and byte stride (20).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_CMD_UINTS: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_CMD_BYTES: usize = 20;

/// Compute gather source record uint stride (`CasterGather.SrcUints`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_SRC_UINTS: usize = 11;

/// Bit shift separating ownership slot from view index in layered `baseInstance` (`CasterGather.ViewShift`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_VIEW_SHIFT: u32 = 18;

/// Low-bit mask extracting ownership slot from layered `baseInstance` (`(1 << 18) - 1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_SLOT_MASK: u32 = 0x3_FFFF;

/// Floats per layered view-table record (`CasterGather.ViewFloats`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_VIEW_FLOATS: usize = 32;

/// Minimum safe command/count buffer rotation (`CasterGather.Rotation >= 2`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_ROTATION_MIN: i32 = 2;

/// Maximum consecutive frames `staticCap` may hold a stale static cube before forcing a bake.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_STATIC_HOLD_MAX: u8 = 8;

/// Cube ranks past `dynFull` that bake at half rate before stepping down to quarter rate.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_DYN_HALF_RANKS: i32 = 8;

/// Default per-frame dynamic cube page bake cap (`CasterPass.DynBakeCap`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_DYN_BAKE_CAP: i32 = 8;

/// Nearest ranked cube lights that bypass `DynBakeCap` (`CasterPass.DynFullNear`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_DYN_FULL_NEAR: i32 = 4;

/// Maximum consecutive frames `DynBakeCap` may defer a valid dynamic cube page (`CasterPass.DynHoldMax`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_DYN_HOLD_MAX: i32 = 4;

/// `BakeWhy` family base offsets: sun=0, cube=3; 3 reasons each (blanket=0, key=1, mover=2).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_WHY_SUN: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_WHY_CUBE: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_WHY_LEN: usize = 6;

/// `CasterGather` population filter sets.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_SET_ALL: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_SET_STATIC: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_SET_DYNAMIC: i32 = 2;

/// `CasterPass.DynBakeAction` discriminants matching C# byte enum.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DYN_ACT_SKIP_CLEAN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DYN_ACT_HOLD_CADENCE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DYN_ACT_HOLD_BUDGET: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DYN_ACT_BAKE: u8 = 3;

/// `CasterPass.Admit` mover reason codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVER_REASON_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVER_REASON_BONE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVER_REASON_APPEAR: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVER_REASON_MATRIX: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVER_REASON_DANGLY: u8 = 4;

/// Batch key field bit offsets (`CasterPass.Stage.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_KEY_STAGE: u32 = 61;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_KEY_CUT: u32 = 58;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_KEY_VAO: u32 = 42;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_KEY_PRIM: u32 = 34;

/// Sentinel "never moved" frame stamp (`int.MinValue / 2`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_NEVER_MOVED: i32 = -1_073_741_824;

/// Extended hold duration for continuously animated props (`MoveHits >= 2`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_ANIM_HOLD_MIN: i32 = 180;

/// Slope of the cone circumscribing a 90-degree cube face (`sqrt(2)` + epsilon).
pub const CASTER_FACE_CONE_SLOPE: f32 = 1.4143;
pub const CASTER_CUBE_NEAR: f32 = 0.3;
pub const CASTER_ROAM_EPSILON: f32 = 1e-3;
pub const CASTER_CUBE_FAR_SHRINK: f32 = 0.5;
pub const CASTER_CUBE_FAR_GROW_PAD: f32 = 1.25;
pub const CASTER_HOT_PAD_M: f32 = 0.05;
pub const CASTER_HOT_PAD_TEXELS: f32 = 1.4143 + 1.0 + 1.0 + 0.75 * 2.0;

// ===========================================================================
// 2. LightmapBake Constants
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_PAGE_SIZE: i32 = 4096;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_MAX_PAGES: i32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_BLOCK: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_TEXEL_BYTES: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_GUTTER: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_MAX_TIERS: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_OUTDOOR_GROUND: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_IDLE_PRESENTS: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_BLEND_CEILING: i32 = 60;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_AREA_BAND_BYTES: i64 = 4_194_304; // 4 MiB
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_READ_COPY_PER_FRAME: i64 = 4_194_304; // 4 MiB
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HOLD_READ_COPY_PER_FRAME: i64 = 50_331_648; // 48 MiB
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_MAX_DRIFT_CLOSES: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_MAX_REMOVAL_CLOSES: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_CHANNELS: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_BLOB_NAME_DIGITS: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_BLOB_NAME_LEN: usize = 20; // 16 hex + ".lmp"
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HELD_WAIT_EXTRA: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HOLD_CAP_SEC_I32: i32 = 45;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_PACK_BUDGET_MS_NUM: i64 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_PACK_BUDGET_MS_DEN: i64 = 1000;

/// Hold release reason codes for `lm_hold_step_verdict`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HOLD_KEEP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HOLD_RELEASE_BASELINE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HOLD_RELEASE_IDLE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HOLD_RELEASE_NO_RECTS: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HOLD_RELEASE_CAP: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HOLD_RELEASE_DISABLED: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_HOLD_RELEASE_SILENT_CAP: u8 = 6;

/// Of an area's surfaces, one in this many may lack its baked light, or lose it, without the area changing as a whole.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_SHOW_FEW: i64 = 20;
/// How long an area whose baseline is in waits for the detailed light round the player.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_SHOW_DETAIL_MS: i64 = 30_000;

pub const LM_HOLD_CAP_SECONDS: f32 = 45.0;
pub const LM_IDLE_SECONDS: f32 = 2.0;
pub const LM_SILENT_CAP_SECONDS: f32 = 3.0;
pub const LM_FNV_OFFSET: u64 = 14_695_981_039_346_656_037;
pub const LM_FNV_PRIME: u64 = 1_099_511_628_211;

// ===========================================================================
// 3. AlloyLights Constants
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_GRID_X: i32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_GRID_Y: i32 = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_GRID_Z: i32 = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_CLUSTERS: i32 = 13_824; // 32 * 18 * 24
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_SORT_CAP: i32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_GROUP_SIZE: i32 = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_ADAPTIVE_START: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_ADAPTIVE_ENTER_LO: i32 = 73;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_ADAPTIVE_EXIT_LO: i32 = 56;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_ADAPTIVE_MID: i32 = 192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_ADAPTIVE_ENTER_HI: i32 = 209;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_ADAPTIVE_EXIT_HI: i32 = 176;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_ADAPTIVE_CAP_LO: i32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_ADAPTIVE_CAP_HI: i32 = 24;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_STATIC_THRESHOLD: i32 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_STATIC_OFFSET: i32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_SET_STRIDE: i32 = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_SLOT_AMBIENT: i32 = -2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_SLOT_NONE: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_SLOT_MAX: i32 = 127;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_SET_MIN: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_SET_MAX: i32 = 32_766;

pub const LIGHTS_MIN_NEAR: f32 = 0.1;
pub const LIGHTS_SRGB_GAMMA: f32 = 2.2;
pub const LIGHTS_W_ROW_EPSILON: f32 = 1e-4;

// ===========================================================================
// 4. FogVolume, SceneFog & LUT Constants
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOG_MASK_EDGE: i32 = 32;

pub const FOG_END_TRANSMITTANCE: f32 = 0.01;
pub const FOG_MAX_HAZE: f32 = 0.9;
pub const FOG_MIN_RAMP: f32 = 0.5;
pub const FOG_AIR_FLOOR: f32 = 150.0;
pub const FOG_NEAR: f32 = 1.0;
pub const FOG_ZOOM_LIMIT: f32 = 25.0;
/// The area fog end, metres, up to which the bank keeps `vfog.top`, and the most it grows past it.
pub const FOG_BANK_REF_END: f32 = 60.0;
pub const FOG_BANK_STRETCH: f32 = 3.0;
/// The shares of the bank's height it stays whole for, and thins by e over.
pub const FOG_BANK_FLOOR: f32 = 0.25;
pub const FOG_BANK_SCALE: f32 = 0.3;
pub const FOG_MAX_HUE: f32 = 2.0;
pub const FOG_BLACK_SKY_MAX: f32 = 1e-4;
pub const FOG_AREA_START_OFFSET: f32 = 10.0;
pub const FOG_MIN_AREA_RAMP: f32 = 1.01;
pub const FOG_RADIAL_REF_CAM_DIST: f32 = 20.0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_MIN_CUBE_SIZE: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_MAX_CUBE_SIZE: i32 = 65;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_MAX_TGA_CUBE_SIZE: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_MAX_FILE_BYTES: usize = 16 * 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_MAX_AREA_ENTRIES: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_RESREF_MAX_LEN: usize = 16;

/// `.cube` parser error codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_EMPTY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_TOO_LARGE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_1D_UNSUPPORTED: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_DUP_SIZE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_BAD_SIZE: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_BAD_DOMAIN: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_UNKNOWN_DIRECTIVE: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_DATA_BEFORE_SIZE: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_TOO_MANY_ENTRIES: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_BAD_TRIPLE: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_MISSING_SIZE: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_TRUNCATED: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_ERR_INVERTED_DOMAIN: u8 = 13;

/// `LutPass.ResolveSpec` precedence source codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_DISABLED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_POLICY_AREA: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_POLICY_AREA_NONE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_POLICY_GLOBAL: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_POLICY_GLOBAL_NONE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_POLICY_GLOBAL_INVALID: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_TABLE_AREA: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_TABLE_AREA_NONE: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_TABLE_WILDCARD: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_TABLE_WILDCARD_NONE: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_PLAYER: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LUT_SRC_NONE: u8 = 11;

pub const LUT_MAX_STEP_DT: f64 = 0.1;
pub const LUT_MAX_FADE_SEC: f32 = 10.0;
/// Maximum finite IEEE-754 half-precision (`binary16`) value (`65504.0`).
pub const LUT_HALF_MAX: f32 = 65504.0;
pub const LUT_DOMAIN_EPS: f32 = 1e-6;

// ===========================================================================
// 5. ABI-Safe `#[repr(C)]` Value Types
// ===========================================================================

/// Selection input for one dynamic cube page candidate (`CasterPass.DynBakeInput`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CasterDynBakeInput {
    pub rank: i32,
    pub slot: i32,
    pub page: i32,
    pub bake_mask: i32,
    pub forced: u8,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Tightly packed 20-byte `DrawElementsIndirectCommand`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CasterDrawCmd {
    pub count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub base_vertex: u32,
    pub base_instance: u32,
}

/// Classification outcome of `CasterPass.Admit`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CasterAdmitOut {
    pub mover: u8,
    pub mover_reason: u8,
    pub dyn_now: u8,
    pub static_event: u8,
    pub held_still: u8,
    pub new_move_hits: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub new_dyn_stamp: i32,
}

/// Combined-mode transition outcome for a cube slot.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CasterCombinedOut {
    pub combined: u8,
    pub force_rekey: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Snapshot of caster staging identity for trailing-frame static map reuse (`CasterPass`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CasterStagingStamp {
    pub frame: i32,
    pub live_gen: i32,
    pub epoch: i32,
    pub collect: i32,
    pub list_ver: i32,
    pub draws: i32,
    pub live: i32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Hold-step verdict for `LightmapBake.Hold`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LmHoldEvalOut {
    pub should_release: u8,
    pub reason: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// How far an area's change from real-time to baked light has come (`LightmapBake.Show`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LmShow {
    /// When the area's baseline was last not in yet: milliseconds on the caller's clock, and the frame.
    pub busy_ms: i64,
    pub busy_frame: i32,
    /// The area draws with its baked light.
    pub open: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Partition/sort counts returned by `AlloyLights.OrderLights`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LightOrderOut {
    pub kept: i32,
    pub cube_count: i32,
}

/// Tile-mask grid bounds and non-empty flag (`FogVolume.TileMask`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FogTileMaskOut {
    pub w: i32,
    pub h: i32,
    pub any: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Precedence selection verdict for `LutPass.ResolveSpec`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LutPolicyChoice {
    pub source_code: u8,
    pub invalid_enforced: u8,
    pub has_lut: u8,
    pub _pad0: u8,
}

/// Attenuation pair validated by `lights_latch_atten`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LightAttenPair {
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub mi: f32,
    pub ff: f32,
}

/// Extracted perspective projection parameters (`AlloyLights.TryPerspective`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LightPerspectiveOut {
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub p00: f32,
    pub p11: f32,
    pub near: f32,
    pub far: f32,
}

/// Volumetric fog medium coefficients (`FogVolume.Medium`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FogMediumOut {
    pub haze: f32,
    pub wall: f32,
    pub start: f32,
    pub end: f32,
}

/// The fog bank's shape, metres above the fog's origin (`FogVolume.BankFor`); `top` is the knob's own value.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FogBankOut {
    pub floor: f32,
    pub scale: f32,
    pub height: f32,
    pub top: f32,
}

/// The fog cull's reach terms, metres (`FogVolume.CullReach`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FogCullReachOut {
    pub base: f32,
    pub span: f32,
}

/// Sun-share scatter vector (`FogVolume.SunShare`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FogSunShareOut {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// 3D float vector out-struct (for `Ambient`, `Jitter`, `Scale`/`Bias`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec3Out {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Parsed `.cube` LUT metadata, domain, and UV scale/bias (`lut::lut_decode`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LutCubeHeaderOut {
    pub err: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub size: i32,
    pub entry_count: i32,
    pub err_line: i32,
    pub dom_min_x: f32,
    pub dom_min_y: f32,
    pub dom_min_z: f32,
    pub dom_max_x: f32,
    pub dom_max_y: f32,
    pub dom_max_z: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub scale_z: f32,
    pub bias_x: f32,
    pub bias_y: f32,
    pub bias_z: f32,
}

/// POD state for `LutPass.StepFade` (8-byte fields first for strict zero-gap layout).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LutFadeStatePod {
    pub cur_id: u64,
    pub prev_id: u64,
    pub last_want_id: u64,
    pub last_sec: f64,
    pub cur_start_w: f32,
    pub cur_target_w: f32,
    pub prev_start_w: f32,
    pub last_want_strength: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub has_target: u8,
    pub has_time: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: u8,
    pub _pad4: u8,
    pub _pad5: u8,
}

/// Output of one `lut_step_fade` frame step.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LutFadeStepOut {
    pub cur_id: u64,
    pub prev_id: u64,
    pub cur_w: f32,
    pub prev_w: f32,
}

// ===========================================================================
// 6. Verus External Type Specifications & Shared Spec Helpers
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExCasterDynBakeInput(CasterDynBakeInput);

    #[verifier::external_type_specification]
    pub struct ExCasterDrawCmd(CasterDrawCmd);

    #[verifier::external_type_specification]
    pub struct ExCasterAdmitOut(CasterAdmitOut);

    #[verifier::external_type_specification]
    pub struct ExCasterCombinedOut(CasterCombinedOut);

    #[verifier::external_type_specification]
    pub struct ExCasterStagingStamp(CasterStagingStamp);

    #[verifier::external_type_specification]
    pub struct ExLmHoldEvalOut(LmHoldEvalOut);

    #[verifier::external_type_specification]
    pub struct ExLmShow(LmShow);

    #[verifier::external_type_specification]
    pub struct ExLightOrderOut(LightOrderOut);

    #[verifier::external_type_specification]
    pub struct ExFogTileMaskOut(FogTileMaskOut);

    #[verifier::external_type_specification]
    pub struct ExLutPolicyChoice(LutPolicyChoice);

    pub open spec fn spec_clamp_i32(x: int, lo: int, hi: int) -> int {
        if x < lo { lo } else if x > hi { hi } else { x }
    }

    pub open spec fn spec_min_i32(a: int, b: int) -> int {
        if a < b { a } else { b }
    }

    pub open spec fn spec_max_i32(a: int, b: int) -> int {
        if a > b { a } else { b }
    }

    pub open spec fn spec_ascii_resref_byte(b: u8) -> bool {
        (b >= b'a' && b <= b'z') || (b >= b'0' && b <= b'9') || b == b'_'
    }
}
