//! Shared constants, `#[repr(C)]` POD structs, Verus `external_type_specification` wrappers,
//! and shared `open spec fn` predicates for `cx_core::alloy::scene` (Phase 18 Slice 3).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub use crate::alloy::sims::{Mat4F, QuatWxyz, QuatXyzw, Vec2F, Vec3F, Vec4F};

// ===========================================================================
// Constants (Verus-visible where referenced in specs)
// ===========================================================================

// ---- SceneInputs / Departed-Light Ghosts / Focus ----

/// Maximum departed lights allowed to fade simultaneously (`SceneInputs.MaxGhosts`).
/// More than this vanishing in one frame is treated as an area-transition load edge and
/// every ghost is dropped immediately rather than played out in the next area.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_GHOSTS: usize = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_FADE_FRAMES_BOOT: i32 = 20;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_FOCUS_NONE: i32 = -1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_FOCUS_TARGET: i32 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_FOCUS_GROUND: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_STAGE_MIN: i32 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_STAGE_MAX: i32 = 4;

// ---- FrameDelta / FrameRead ----

pub const FRAME_DELTA_FLOOR: f32 = 0.0001;
pub const FRAME_READ_DOWNWARD_Z: f32 = -0.05;

// ---- PlaceableHold ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_OUT_OF_RANGE_HOLD_MS: u32 = 45_000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_MAX_HELD: usize = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_MAX_OBJECTS: usize = 65_536;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_TYPE: u8 = 9;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_FADED_OUT: u8 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_FADED_IN: u8 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_FADING_OUT: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_STEP_DROP: u8 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_STEP_KEEP: u8 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_STEP_HOLD: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_STEP_RETURN_START: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEABLE_STEP_LET_DROP: u8 = 4;

pub const PLACEABLE_KEEP_BEYOND: f32 = 40.0;
pub const PLACEABLE_RETIRE_SECONDS: f32 = 3.0;

// ---- TileFadeRamp ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_FADE_MODE_AUTO: i32 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_FADE_MODE_NEVER: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_FADE_MODE_ALWAYS: i32 = 4;

/// Fixed-point milli-units (`1000 == 1.0`) for Verus-verified monotonicity proofs of `TileFadeRamp`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_FADE_FP_ONE: i32 = 1000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_FADE_FP_HYST: i32 = 100;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_FADE_FP_RATE: i32 = 4;

pub const TILE_FADE_RATE: f32 = 4.0;
pub const TILE_FADE_HYSTERESIS: f32 = 0.1;
pub const TILE_FADE_MIN_HORIZONTAL: f32 = 0.4;

// ---- Unseen / Silhouette ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNSEEN_SEEN: u8 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNSEEN_HEARD: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNSEEN_INVISIBLE: u8 = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNSEEN_MAX_MARKS: usize = 256;

pub const UNSEEN_ENGINE_ALPHA: f32 = 0.5;
pub const UNSEEN_FADE_SECONDS: f32 = 0.5;

// ---- TargetShape & TargetOverride ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_SHAPE_NONE: i32 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_SHAPE_SPHERE: i32 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_SHAPE_RECT: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_SHAPE_CONE: i32 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_SHAPE_HSPHERE: i32 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_WHERE_OUTSIDE: u8 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_WHERE_INTERIOR: u8 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_WHERE_RIM: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_ADAPTER_NONE: u8 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_ADAPTER_STOCK: u8 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_ADAPTER_SPLIT: u8 = 2;

pub const TARGET_SHAPE_EDGE: f32 = 0.05;
pub const TARGET_CONE_SIN: f32 = 0.5;
pub const TARGET_CONE_COS: f32 = 0.866_025_4;

// ---- AreaGrid ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_GRID_BITS: u32 = 6;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_GRID_DIM: i32 = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_GRID_MASK: i32 = 63;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_GRID_CELLS: usize = 4096;

pub const AREA_GRID_CELL_SIZE: f32 = 10.0;

// ---- EmitterSim ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_MODE_FOUNTAIN: i32 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_MODE_SINGLE: i32 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_MODE_EXPLOSION: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_MODE_LIGHTNING: i32 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_MOVE_STANDARD: i32 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_MOVE_BEZIER: i32 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_MOVE_GRAV: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_MAX_SLOTS: i32 = 1_073_741_824;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_MAX_CONE_FOLDS: usize = 8;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_AZIMUTH_TICKS: i32 = 628;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_FLAG_P2P: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_FLAG_P2P_SEL: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_FLAG_WIND: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_FLAG_BOUNCE: i32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_FLAG_RANDOM: i32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_FLAG_INHERIT: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_FLAG_INHERIT_VEL: i32 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_FLAG_INHERIT_LOCAL: i32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMIT_FLAG_INHERIT_PART: i32 = 1024;

pub const EMIT_TWO_PI: f32 = 6.283_185_5;
pub const EMIT_HALF_PI: f32 = 1.570_796_4;
pub const EMIT_GRAVITY: f32 = -9.81;
pub const EMIT_CENTI: f32 = 0.01;
pub const EMIT_DECI4: f32 = 0.0001;
pub const EMIT_EPSILON: f32 = 0.01;
pub const EMIT_EFFECT_RADIUS: f32 = 1000.0;
pub const EMIT_EXPLOSION_TEX_WAIT_MAX: f32 = 0.5;
pub const EMIT_BOUNCE_LOSS: f32 = 0.75;
pub const EMIT_DT_REF: f32 = 0.033;
pub const EMIT_MIN_BOUNCE_SCALE: f32 = 0.5;
pub const EMIT_LAND_SPEED_SQ: f32 = 0.5;
pub const EMIT_LAND_LIFT: f32 = 0.02;
pub const EMIT_P2P_HIT_LIFT: f32 = 0.005;
pub const EMIT_BOUNCE_BIAS: f32 = 1e-4;

// ---- AlloyCamera & AlloyWind ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_DIM: usize = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_CELLS: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_MASK: i32 = 15;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_OCTAVES: usize = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_NOISE_NUMER: i32 = 500;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_NOISE_DENOM: i32 = 1000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_YAW_OFFSET: i32 = 8;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_CELLS_PER_UNIT: i32 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_MAX_SOURCES: usize = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAM_DEPTH_WORLD: u8 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAM_DEPTH_GUI_BACK: u8 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAM_DEPTH_GUI_FRONT: u8 = 2;

pub const CAM_HALF_FOV_TO_RAD: f32 = core::f32::consts::PI / 360.0;
pub const CAM_ORTHO_UNITS_PER_PIXEL: f32 = 0.01;
pub const CAM_GUI_FRONT_NEAR: f32 = 0.0;
pub const CAM_GUI_FRONT_FAR: f32 = 0.02;
pub const CAM_GUI_BACK_NEAR: f32 = 0.021;
pub const CAM_GUI_BACK_FAR: f32 = 0.1;
pub const WIND_DEFAULT_MAX_YAW: f32 = 130.0;
pub const WIND_DEFAULT_MAX_PITCH: f32 = 0.0;
pub const WIND_DEFAULT_PERIOD: f32 = 0.5;
pub const WIND_MIN_DIST: f32 = 1e-4;

// ---- AirScene & GroundMist.Db ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_LAMPS: usize = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PER_LAMP: usize = 40;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_MOTES: usize = AIR_MAX_LAMPS * AIR_PER_LAMP;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_RIBBONS: usize = 28;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_RIBBON_SEGS: usize = 20;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_RIBBON_SEGS: usize = AIR_MAX_RIBBONS * AIR_RIBBON_SEGS;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_TRUNKS: usize = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_LEAVES: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_SKITTER: usize = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_PACKED_PARTS: usize = 2048;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_AIR_BAND_MAX: usize = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_AIR_BAND_GAP_BYTES: i32 = 8 * 1024;

pub const AIR_MAX_FOG_AMOUNT: f32 = 15.0;
pub const AIR_MAX_DUST_DEPTH: f32 = 0.28;
pub const AIR_TRAVEL_WRAP: f32 = 72.0;
pub const AIR_EVOLVE_SECONDS: f32 = 240.0;
pub const AIR_REFILL: f32 = 0.05;
pub const AIR_SCOUR: f32 = 0.029;
pub const AIR_RIBBON_SEG_SPACING: f32 = 0.28;
pub const AIR_LEAF_DUE_CAP: f32 = 8.0;

// ---- GuiCapture & GuiRec ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_REC_FLOATS: usize = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_REC_BYTES: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_INIT_DRAWS: usize = 2048;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_MAX_DRAWS: usize = 4_194_304;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_INIT_LAYERS: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_MAX_LAYERS: usize = 1_048_576;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_INIT_SKINS: usize = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_MAX_SKINS: usize = 65_536;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_INIT_CON_DRAWS: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_MAX_CON_DRAWS: usize = 1_048_576;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_INIT_VTX_BYTES: usize = 1_048_576;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_MAX_VTX_BYTES: usize = 134_217_728;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_INIT_IDX: usize = 65_536;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_MAX_IDX: usize = 16_777_216;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_FMT_COLOR: u32 = 0x1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_FMT_NORMAL: u32 = 0x2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_FMT_POS: u32 = 0x4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_FMT_UV0: u32 = 0x800;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_FMT_NUKLEAR: u32 = 0x8000_0001;

// ===========================================================================
// C-ABI POD Structs (Integer / Verus-verified)
// ===========================================================================

/// Integer metadata for one departed-light fadeout ghost (`SceneInputs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GhostSlotMeta {
    pub id: u64,
    pub left: i32,
    pub ambient: u8,
    pub _pad: [u8; 3],
}

/// Result of aging and admitting departed lights into the fixed `SCENE_MAX_GHOSTS` table.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GhostPlanOut {
    pub new_ghost_count: u32,
    pub bulk_dropped: u8,
    pub _pad: [u8; 3],
}

/// Shadow-focus source transition counter outcome (`SceneInputs.ShadowFocus`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FocusStepOut {
    pub source: i32,
    pub prev_source: i32,
    pub prev_frames: u32,
    pub cur_frames: u32,
    pub transitioned: u8,
    pub _pad: [u8; 3],
}

/// Discrete fixed-point state for Verus monotonicity proofs of `TileFadeRamp`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TileFadeDiscrete {
    pub fade_milli: i32,
    pub acc_milli: i32,
}

/// Result of parsing `#pragma cx_silhouette` lines (`Unseen.Look.Declared`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct UnseenLookParsed {
    pub valid: u8,
    pub glow: u8,
    pub opacity_pct: u8,
    pub _pad: u8,
}

/// Result of clamping an emitter birth burst against available slot capacity (`EmitterSim.Room`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EmitRoomOut {
    pub admitted: i32,
    pub lost: i32,
}

/// Verified per-quality particle/ribbon budget counts (`AirScene.Particles`, `AirScene.Ribbons`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AirQualityBudgetOut {
    pub keep_per_lamp: u32,
    pub pollen_bucket: u32,
    pub ambient_bucket: u32,
    pub ribbon_target_max: u32,
    pub drift_stride: u32,
    pub drift_keep_mod: u32,
}

/// Contiguous dirty byte range for Vulkan `GroundMist.Db` uploads (`GroundMist.AirSlice`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MistDirtySlice {
    pub offset: i32,
    pub length: i32,
}

/// Vertex stream byte offsets (`GuiStream.Offsets`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GuiStreamOffsets {
    pub pos: i32,
    pub pos_n: i32,
    pub uv: i32,
    pub color: i32,
    pub normal: i32,
    pub valid: u8,
    pub _pad: [u8; 3],
}

/// Layer ordering descriptor for `GuiCapture.Partition`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GuiLayerOrderKey {
    pub orig_index: u32,
    pub overlay: u8,
    pub clear: u8,
    pub _pad: [u8; 2],
}

/// Output of `GuiCapture.Partition`: panel count and first overlay index.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GuiPartitionOut {
    pub panels: u32,
    pub front: u32,
}

/// Verified staging plan for `GuiCapture.Stage`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GuiStagePlanOut {
    pub ok: u8,
    pub _pad: [u8; 3],
    pub vtx_aligned_offset: u32,
    pub vtx_copy_bytes: u32,
    pub new_vtx_n: u32,
    pub new_idx_n: u32,
    pub min_idx: u32,
    pub vert_count: u32,
}

// ===========================================================================
// C-ABI POD Structs (Float / External to Verus)
// ===========================================================================

/// Snapshot of one live area light fed into `SceneInputsRustService::fade_departed_lights`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DepartedLightRec {
    pub id: u64,
    pub pos_range: Vec4F,
    pub color: Vec3F,
    pub ambient: u8,
    pub _pad: [u8; 3],
}

/// One fading departed-light ghost emitted back to `FrameInputs`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GhostLightRec {
    pub id: u64,
    pub pos_range: Vec4F,
    pub color: Vec3F,
    pub left: i32,
    pub ambient: u8,
    pub _pad: [u8; 3],
    pub _pad_end: u32,
}

/// Result of `SceneInputsRustService::update_focus`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FocusUpdateOut {
    pub focus: Vec3F,
    pub source: i32,
    pub prev_source: i32,
    pub prev_frames: u32,
    pub cur_frames: u32,
    pub prev_z: f32,
    pub transitioned: u8,
    pub jumped: u8,
    pub _pad: [u8; 2],
}

/// Output of `TileFadeRamp.Plane`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TileFadePlaneOut {
    pub valid: u8,
    pub _pad: [u8; 3],
    pub nx: f32,
    pub ny: f32,
    pub d: f32,
}

/// Output of `TileFadeRamp.Step`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
#[repr(C)]
pub struct TileFadeStepOut {
    pub fade: f32,
    pub acc: f32,
}

/// Output of `EmitterSim.Basis`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EmitBasisOut {
    pub bx: Vec3F,
    pub by: Vec3F,
    pub bz: Vec3F,
}

/// Output of `EmitterSim.ShouldDeferExplosionBurst`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EmitDeferOut {
    pub defer: u8,
    pub _pad: [u8; 3],
    pub next_wait: f32,
}

/// Output of `EmitterSim.LandStandard` / `EmitterSim.LandP2p`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EmitBounceOut {
    pub pos: Vec3F,
    pub vel: Vec3F,
    pub quat: QuatWxyz,
    pub splat_normal: Vec3F,
    pub landed: u8,
    pub _pad: [u8; 3],
}

/// Output of `AlloyCamera.ViewportScales`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ViewportScaleOut {
    pub x_scale: f32,
    pub y_scale: f32,
}

/// Output of `AlloyCamera.DepthRange` / `GuiCapture.DepthOf`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DepthRangeOut {
    pub near: f32,
    pub far: f32,
    pub is_gui: u8,
    pub is_front: u8,
    pub clear: u8,
    pub _pad: u8,
}

/// One live wind point source (`AlloyWind.Source`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WindSourceRec {
    pub pos: Vec3F,
    pub radius: f32,
    pub life: f32,
    pub strength: f32,
    pub duration: f32,
}

/// Output of advancing `AlloyWind`'s blend clock.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WindClockOut {
    pub accum: f32,
    pub t: f32,
    pub swapped: u8,
    pub _pad: [u8; 3],
}

/// Output of `AirScene.GroundParams`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AirGroundParamsOut {
    pub dust_scale: f32,
    pub wall_gather: f32,
    pub rest_height: f32,
}

// ===========================================================================
// Verus External Type Specifications & Shared Spec Predicates
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExGhostSlotMeta(GhostSlotMeta);

    #[verifier::external_type_specification]
    pub struct ExGhostPlanOut(GhostPlanOut);

    #[verifier::external_type_specification]
    pub struct ExFocusStepOut(FocusStepOut);

    #[verifier::external_type_specification]
    pub struct ExTileFadeDiscrete(TileFadeDiscrete);

    #[verifier::external_type_specification]
    pub struct ExUnseenLookParsed(UnseenLookParsed);

    #[verifier::external_type_specification]
    pub struct ExEmitRoomOut(EmitRoomOut);

    #[verifier::external_type_specification]
    pub struct ExAirQualityBudgetOut(AirQualityBudgetOut);

    #[verifier::external_type_specification]
    pub struct ExMistDirtySlice(MistDirtySlice);

    #[verifier::external_type_specification]
    pub struct ExGuiStreamOffsets(GuiStreamOffsets);

    #[verifier::external_type_specification]
    pub struct ExGuiLayerOrderKey(GuiLayerOrderKey);

    #[verifier::external_type_specification]
    pub struct ExGuiPartitionOut(GuiPartitionOut);

    #[verifier::external_type_specification]
    pub struct ExGuiStagePlanOut(GuiStagePlanOut);

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if b >= b'A' && b <= b'Z' {
            (b + 32u8) as u8
        } else {
            b
        }
    }

    pub open spec fn spec_valid_focus_source(s: i32) -> bool {
        s == SCENE_FOCUS_NONE || s == SCENE_FOCUS_TARGET || s == SCENE_FOCUS_GROUND
    }

    pub open spec fn spec_tile_fade_wf(st: TileFadeDiscrete) -> bool {
        0 <= st.fade_milli && st.fade_milli <= TILE_FADE_FP_ONE
    }

    pub open spec fn spec_area_grid_cell_valid(c: i32) -> bool {
        0 <= c && c < AREA_GRID_CELLS as i32
    }

    pub open spec fn spec_wind_cell_valid(c: i32) -> bool {
        0 <= c && c < WIND_DIM as i32
    }

    pub open spec fn spec_slices_valid(s: Seq<MistDirtySlice>, count: int) -> bool {
        0 <= count && count <= s.len()
            && forall|i: int| 0 <= i < count ==> (
                s[i].offset >= 0 && s[i].length > 0
                    && (s[i].offset as int) + (s[i].length as int) <= i32::MAX as int
            )
    }
}
