//! Shared constants, `#[repr(C)]` ABI-safe POD structs, and Verus external type specifications
//! for `cx_core::alloy::renderer_scene` (Phase 19 Slice 2 — `AlloySceneBridge`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 1. Ownership Table, Record & Sky Block Partitioning Constants
// ===========================================================================

/// Ownership capacity (`AlloyRenderer.MaxOwned`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_OWNED: usize = 163_840;

/// Reserved sky draw slots above owned slots (`AlloyRenderer.MaxSkyDraws`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_SKY_DRAWS: usize = 1_024;

/// Total persistent GPU record slots (`MaxOwned + MaxSkyDraws`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_RECORDS: usize = 164_864;

/// Chunk increment for persistent per-draw SSBO capacity growth (`AlloyRenderer.RecOwnCapChunk`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_REC_OWN_CAP_CHUNK: i32 = 4_096;

/// Engine VDO slot ceiling (`AlloyRenderer.MaxVdos` == `AlloyRenderer.DbVaoBase`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_VDOS: i32 = 4_096;

/// Base caster VAO id for mesh-arena sections (`AlloyRenderer.DbVaoBase`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_DB_VAO_BASE: i32 = 4_096;

/// Maximum diffuse-texture sort keys (`AlloyRenderer.MaxMats`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_MATS: i32 = 16_384;

/// Map slots per material (`AlloyRenderer.MapSlots`, slots 1..7).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAP_SLOTS: usize = 7;

/// Material texture handle slots per record (`TexHandles.MaterialSlots = 8`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MATERIAL_SLOTS: usize = 8;

/// Engine sky texture units (`AlloyRenderer.MaxEngTex = 11`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_ENG_TEX: usize = 11;

/// Draw classes (`AlloyClasses.Count = 5`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_ALLOY_CLASS_COUNT: usize = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_CLASS_OPAQUE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_CLASS_CUTOUT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_CLASS_BLENDED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_CLASS_WATER: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_CLASS_ADDITIVE: u8 = 4;

// ===========================================================================
// 2. Frozen Slot-Mask Bit Layout (All <= 24 bits for exact IEEE-754 f32)
// ===========================================================================

/// AO map slot index (`AlloyRenderer.AoSlot = 6`). Its mask bit is out of line at bit 7 (`AoBit`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_AO_INDEX: i32 = 6;

/// Map bits 0..5 (6 regular map slots: normal, spec, rough, height, illum, flow).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_MAP_BITS_MASK: u32 = 63;

/// Frozen env-map reflectivity mask bit (`AlloyRenderer.EnvSlot = 64 = 1 << 6`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_ENV_BIT: u32 = 64;

/// AO map mask bit (`AlloyRenderer.AoBit = 1 << 7 = 128`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_AO_BIT: u32 = 128;

/// No-shadow opt-out bit (`AlloyRenderer.NoShadowBit = 1 << 8 = 256`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_NO_SHADOW_BIT: u32 = 256;

/// Palette slot count (`AlloyRenderer.PalSlots = 4`) and base bit (`PalBit0 = 1 << 9 = 512`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_PAL_COUNT: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_PAL_BIT0: u32 = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_PAL_MOD: u32 = 16;

/// Silhouette 8-bit field (`SilhouetteShift = 13`, multiplier `8192`, `0..=255`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_SILHOUETTE_SHIFT: u32 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_SILHOUETTE_MUL: u32 = 8_192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_SILHOUETTE_LEVELS: u32 = 255;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_SILHOUETTE_MOD: u32 = 256;

/// Weather opt-out bits (`NoSnowBit = 1 << 21`, `NoWetBit = 1 << 22`) and border tile bit (`1 << 23`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_NO_SNOW_BIT: u32 = 2_097_152;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_NO_WET_BIT: u32 = 4_194_304;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_WEATHER_OPT_OUT_BITS: u32 = 6_291_456;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_BORDER_BIT: u32 = 8_388_608;

/// IEEE-754 `f32` exact unsigned integer ceiling (`1 << 24 = 16_777_216`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_F32_EXACT_LIMIT: u32 = 16_777_216;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_F32_EXACT_MASK: u32 = 16_777_215;

// ===========================================================================
// 3. Packed 64-Bit Order Key Layout
//    cls(3) | wash(2) | sortKey(14) | featPrim(13) | texKey(14) | slot(18)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_SLOT_MOD: u64 = 262_144; // 1 << 18
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_TEX_MUL: u64 = 262_144; // 1 << 18
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_TEX_MOD: u64 = 16_384; // 1 << 14
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_FEAT_MUL: u64 = 4_294_967_296; // 1 << 32
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_FEAT_MOD: u64 = 8_192; // 1 << 13
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_SORT_MUL: u64 = 35_184_372_088_832; // 1 << 45
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_SORT_MOD: u64 = 16_384; // 1 << 14
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_WASH_MUL: u64 = 576_460_752_303_423_488; // 1 << 59
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_WASH_MOD: u64 = 4; // 1 << 2
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_CLS_MUL: u64 = 2_305_843_009_213_693_952; // 1 << 61
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ORDER_CLS_MOD: u64 = 8; // 1 << 3

// ===========================================================================
// 4. Route, Visibility, Bones, Motion, Handles & EnvMap Constants
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VIS_WHY_REUSED: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VIS_WHY_INDEXED: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VIS_WHY_FULL: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VIS_AUDIT_SLICES: i32 = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROUTE_GATE_FRUSTUM: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROUTE_GATE_UNCONDITIONAL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROUTE_GATE_TEX_STALE: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BONE_COUNT: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BONE_FLOATS: i32 = 1_024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BONE_SLOTS_INIT: i32 = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FIRST_DB_BONE_SLOTS: i32 = 16;
/// Hard ceiling on bone slot capacity: `65536 * 1024 = 67_108_864` floats (256 MiB per half),
/// well below `i32::MAX` so `slot * BONE_FLOATS` and capacity doubling never overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BONE_CAP: i32 = 65_536;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_PREV_MIN_CAP: i32 = 65_536;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_PREV_MAX_CAP: i32 = 1_073_741_824;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MOVE_HOLD: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HANDLE_HASH_BITS: u32 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HANDLE_TABLE_CAP: usize = 32_768;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HANDLE_TABLE_MASK: usize = 32_767;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HANDLE_TOMBSTONE: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HANDLE_HASH_MUL: u32 = 0x9E37_79B9;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_NAME_BYTES: usize = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENVMAP_RESREF_BYTES: usize = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENVMAP_ACT_NOOP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENVMAP_ACT_ADOPT_WANTED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENVMAP_ACT_FALLBACK: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENVMAP_ACT_MARK_MISSING: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVER_DEPTH_NEARER_OR_EQUAL: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVER_DEPTH_EQUAL: u8 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_MODEL: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_PREV: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_DISSOLVE: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_ALPHA: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_AMB: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_DIF: u32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_EMI: u32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_SLOTS: u32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_FEAT: u32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_STALE: u32 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_REVEAL: u32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_WET: u32 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_WHY_COUNT: u32 = 12;

/// Floating-point geometry/motion constants (external to Verus integer specs).
pub const ROUTE_SLACK_UNITS: f32 = 3.0;
pub const VIS_DRIFT_UNITS: f32 = 8.0;
pub const VIS_REACH_SCALE: f32 = 2.0;
pub const FRUSTUM_CULL_SLACK: f32 = 1.25;
pub const NEVER_CULL: f32 = 1e30;
pub const STATIC_BOX_EPS: f32 = 0.01;
pub const MOVE_STEP: f32 = 1e-4;
pub const CASTER_STEP: f32 = 1e-2;
/// Single-frame displacement squared above which an object is treated as teleported
/// (`50 m` = `2500 m^2`) so its `prev` matrix snaps to `model` instead of smearing velocity/TAA.
pub const TELEPORT_DIST_SQ: f32 = 2500.0;

// ===========================================================================
// 5. `#[repr(C)]` ABI-Safe POD Structs (Zero Implicit Padding)
// ===========================================================================

/// Inward-facing frustum plane (`CullPlane`, 16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SceneCullPlane {
    pub nx: f32,
    pub ny: f32,
    pub nz: f32,
    pub offset: f32,
}

/// Axis-aligned bounding box (`Box`, 24 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SceneBox {
    pub min_x: f32,
    pub min_y: f32,
    pub min_z: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub max_z: f32,
}

/// Bounding sphere (`Sphere`, 16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SceneSphere {
    pub cx: f32,
    pub cy: f32,
    pub cz: f32,
    pub radius: f32,
}

/// Per-slot route gate row (`AlloyRenderer.RouteGate`, 32 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneRouteGate {
    pub rec_gen: i32,
    pub rec_frame: i32,
    pub rec_enroll: i32,
    pub enroll_gen: i32,
    pub tex_stale: u8,
    pub _pad: [u8; 15],
}

/// Rolling audit slice interval (`AlloyRenderer.AuditSlice`, 16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneAuditSliceOut {
    pub from: i32,
    pub to: i32,
    pub next_at: i32,
    pub _pad0: i32,
}

/// Ownership slot allocation / release state transition (28 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneSlotAllocOut {
    pub slot: i32,
    pub new_own_count: i32,
    pub new_free_count: i32,
    pub new_free_avail: i32,
    pub new_own_live: i32,
    pub swapped_from: i32,
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Open-addressed handle-table probe outcome (12 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneHandleProbeOut {
    pub found: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub hit: i32,
    pub free: i32,
}

/// Handle generation advance / validation outcome (8 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneHandleGenOut {
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub new_gen: u32,
}

/// Two-tier matrix motion + teleport + NaN classification (4 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneMoveLevelsOut {
    pub caster_moved: u8,
    pub mover_moved: u8,
    pub teleported: u8,
    pub non_finite: u8,
}

/// Validated DB bone cell bounds and 64-bone bitmask (24 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneBoneCellOut {
    pub slot: i32,
    pub off: i32,
    pub len: i32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub cell_mask: u64,
}

/// Previous-frame bone slot coherence masks from `DbBonePublish` (40 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneBonePublishOut {
    pub diff_mask: u64,
    pub changed_mask: u64,
    pub carry_mask: u64,
    pub need_second_mask: u64,
    pub any_write: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: i32,
}

/// Arvo world-box transform + static-motion delta outcome (28 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SceneWorldBoxOut {
    pub box_out: SceneBox,
    pub changed: u8,
    pub static_moved: u8,
    pub valid_model_box: u8,
    pub _pad0: u8,
}

/// Pure caster route classification outcome (8 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneCasterEvalOut {
    pub can_cast: u8,
    pub opaque: u8,
    pub blended: u8,
    pub faded: u8,
    pub env_alpha: u8,
    pub skinned: u8,
    pub coverage: u8,
    pub _pad0: u8,
}

/// Sanitized mover sphere outcome (20 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SceneMoverSphereOut {
    pub cx: f32,
    pub cy: f32,
    pub cz: f32,
    pub r: f32,
    pub degenerate: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Sky draw texture/PBR masks and partitioned record slot (16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneSkyMasksOut {
    pub tex_mask: i32,
    pub pbr_mask: i32,
    pub srec: i32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// `AlloyEnvMap.Step` state transition outcome (4 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneEnvMapStepOut {
    pub action: u8,
    pub next_on_fallback: u8,
    pub next_missing: u8,
    pub next_dirty: u8,
}

/// Flat-span texture retirement / zero-handle scan summary (12 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneRetireScanOut {
    pub matched: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub match_count: i32,
    pub zeroed_count: i32,
}

/// Flat-span owned-name swap scan summary (8 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneSwapScanOut {
    pub swapped_count: i32,
    pub overflow: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Static/dynamic packed order-key merge counts (8 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneOrderMergeOut {
    pub order_count: i32,
    pub dyn_count: i32,
}

/// 2D wind fallback selection output (8 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SceneVec2Out {
    pub x: f32,
    pub y: f32,
}

/// 3D vector output (12 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SceneVec3Out {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

// ===========================================================================
// 6. Verus External Type Specifications
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExSceneRouteGate(SceneRouteGate);

    #[verifier::external_type_specification]
    pub struct ExSceneAuditSliceOut(SceneAuditSliceOut);

    #[verifier::external_type_specification]
    pub struct ExSceneSlotAllocOut(SceneSlotAllocOut);

    #[verifier::external_type_specification]
    pub struct ExSceneHandleProbeOut(SceneHandleProbeOut);

    #[verifier::external_type_specification]
    pub struct ExSceneHandleGenOut(SceneHandleGenOut);

    #[verifier::external_type_specification]
    pub struct ExSceneBoneCellOut(SceneBoneCellOut);

    #[verifier::external_type_specification]
    pub struct ExSceneBonePublishOut(SceneBonePublishOut);

    #[verifier::external_type_specification]
    pub struct ExSceneCasterEvalOut(SceneCasterEvalOut);

    #[verifier::external_type_specification]
    pub struct ExSceneSkyMasksOut(SceneSkyMasksOut);

    #[verifier::external_type_specification]
    pub struct ExSceneEnvMapStepOut(SceneEnvMapStepOut);

    #[verifier::external_type_specification]
    pub struct ExSceneOrderMergeOut(SceneOrderMergeOut);
}
