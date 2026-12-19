//! Shared constants, ABI-safe `#[repr(C)]` POD structs, Verus external type specifications,
//! and shared spec helpers for Phase 19 Slice 6 (`cx_core::alloy::tails`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 1. CullPass, CasterPass.Stage, StageResources & StagePool Constants
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_SRC_UINTS: u64 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_SRC_BYTES: u64 = 40;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_CMD_UINTS: u64 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_CMD_BYTES: u64 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_GROUP_SIZE: u32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_PHASE_COUNT: i32 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_HLOD_NONE: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_HLOD_MEMBER: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_HLOD_PROXY: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_HLOD_COORD_MIN: i32 = -128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_HLOD_COORD_MAX: i32 = 127;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_HLOD_EXP_BITS: u32 = 0x3f80_0000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_STAGE_MAX_DYN_SRC: usize = 8192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_STAGE_MAX_TAIL_GROUPS: i32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_STAGE_MAX_TOMBSTONES: i32 = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_STAGE_SET_STATIC_BIT: i32 = 2; // 1 << CasterGather.SetStatic (1)
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASTER_STAGE_SET_DYNAMIC_BIT: i32 = 4; // 1 << CasterGather.SetDynamic (2)

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_PREFIX_LEN: usize = 3; // "cx_"
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_RESREF_MAX: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_MAX_NAME_CHARS: usize = 31;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_MAX_STAGES: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_MAX_IMAGES: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_MAX_PASSES: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_MAX_2D_SIDE: i32 = 4096;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_MAX_3D_SIDE: i32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_MAX_VIEW_DIV: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_MAX_IMAGE_BYTES: i64 = 512 * 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_SHAPE_2D: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_SHAPE_3D: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_RES_SHAPE_VIEW: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_POOL_MAX_CHUNKS: i32 = 8;

// ===========================================================================
// 2. Core (FrameGraph, FrameInputs, Std140, Shader*, TextureSlots, WorldDepth)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_GRAPH_PASS_COUNT: usize = 25;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_GRAPH_PHASES: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_INPUTS_INITIAL_LIGHTS: i32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_INPUTS_MAX_LIGHTS: i32 = 1_048_576;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_MAX_DEPTH: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_MAX_EXPANDED_CHARS: i32 = 4 * 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_MAX_EXPANSIONS: i32 = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_MAGIC: u32 = 0x0723_0203;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_HEADER_WORDS: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_OP_CAPABILITY: u32 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_OP_ENTRY_POINT: u32 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_CAP_SHADER: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_MAX_MAJOR: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_MAX_MINOR: u32 = 6;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_OK: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_MAGIC: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_LENGTH: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_VERSION: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_HEADER_BOUND_SCHEMA: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_MALFORMED_STREAM: i32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_EXEC_MODEL: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_ENTRY_NAME: i32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_NO_SHADER_CAP: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_ERR_NO_ENTRY: i32 = 9;

// TextureSlots canonical unit contract (verified pairwise disjoint per bracket)
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_DIFFUSE: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_SUN_SHADOW: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_LOCAL_SHADOW: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_MAP_BASE: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_MAP_COUNT: u32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_POST_HDR: u32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_POST_BLOOM: u32 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_PROBE: u32 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_SNAPSHOT_COLOR: u32 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_SNAPSHOT_DEPTH: u32 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_SCENE_DEPTH: u32 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_LOCAL_SHADOW_RAW: u32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_LOCAL_SHADOW_DYN_RAW: u32 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_WET_MAP: u32 = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_PLT_PALETTE: u32 = 19;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_FLUID_FLOW_FIELD: u32 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_FLUID_VEL: u32 = 23;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_FLUID_NS_PRES: u32 = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_FLUID_NS_DIV: u32 = 25;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_LIGHT_REC: u32 = 26;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_FLUID_GROUND_WET: u32 = 28;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_SUN_SHADOW_RAW: u32 = 29;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_SUN_SHADOW_DYN_RAW: u32 = 30;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_SKY_MAP: u32 = 31;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_VFOG: u32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_CONTENT_FB_COLOR: u32 = 33;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_CONTENT_FB_DEPTH: u32 = 34;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_SLOT_RESOURCE_BASE: u32 = 35;

pub const SKY_DIRS: usize = 8;
pub const SKY_STEPS: usize = 4;
pub const SKY_NEAR_M: f32 = 1.0;
pub const SKY_RANGE_M: f32 = 16.0;
pub const SKY_MIN_RADIUS_M: f32 = 48.0;
pub const WORLD_DEPTH_EYE_PULL: f32 = 1.0 / 65536.0;

// ===========================================================================
// 3. AirScene & Db Constants
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_NOISE_SIDE: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_NOISE_TEXELS: usize = 32 * 32 * 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_NOISE_RG_BYTES: usize = 32 * 32 * 32 * 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_GRID_SIDE: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_GRID_CELLS: usize = 256 * 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_AMBIENT: usize = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_POLLEN: usize = 2048;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_DRIFT: usize = 192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_DRIFT_MAX_SPAWNS: usize = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_PLAN_MAX_BUCKET_VERTS: i32 = 65535;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_BAKE_MAX_ATLAS_SIDE: i32 = 8192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMITTER_CHANNELS_COUNT: i32 = 34;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMITTER_MAX_BLOCKS: i32 = 1_048_576;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_EM_BIRTH_RATE: i32 = 88;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_EM_DETONATE: i32 = 228;

// ===========================================================================
// 4. ABI-Safe `#[repr(C)]` POD Structs (Explicit Zero-Gap Padding)
// ===========================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HlodDecoded {
    pub cx: i32,
    pub cy: i32,
    pub mode: i32,
}

/// 40-byte `CullPass` source draw record matching C# `CullSrcRec`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CullSrcRecPod {
    pub index_count: u32,
    pub first_index: u32,
    pub base_vertex: u32,
    pub slot: u32,
    pub batch: u32,
    pub out_base: u32,
    pub index_count1: u32,
    pub first_index1: u32,
    pub index_count2: u32,
    pub first_index2: u32,
}

/// 16-byte frustum plane matching C# `CullPlane`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CullPlanePod {
    pub nx: f32,
    pub ny: f32,
    pub nz: f32,
    pub offset: f32,
}

/// Overflow-free GPU buffer byte sizes for `CullPass`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CullBufferSizes {
    pub src_bytes: u64,
    pub cmd_bytes: u64,
    pub slot_bytes: u64,
    pub key_bytes: u64,
    pub rej_bytes: u64,
    pub cnt_bytes: u64,
    pub sph_bytes: u64,
    pub box_bytes: u64,
}

/// 44-byte `CasterPass` source record matching C# `CasterSrcRec`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CasterSrcRecPod {
    pub index_count: u32,
    pub first_index: u32,
    pub base_vertex: u32,
    pub slot: u32,
    pub batch: u32,
    pub out_base: u32,
    pub set_flag: u32,
    pub count1: u32,
    pub first1: u32,
    pub count2: u32,
    pub first2: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CasterAuditOut {
    pub want: i32,
    pub dyn_count: i32,
    pub extra: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MoverSpherePod {
    pub cx: f32,
    pub cy: f32,
    pub cz: f32,
    pub radius: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StageResExtentOut {
    pub w: i32,
    pub h: i32,
    pub d: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StageResFormatOut {
    pub gl_format: u32,
    pub bpp: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StagePoolRangeOut {
    pub from: i32,
    pub to: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FrameGraphCheckOut {
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub phases: i32,
    pub fail_code: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Std140OffsetOut {
    pub offset: i32,
    pub size: i32,
    pub align: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ShaderSliceBoundsOut {
    pub start: i32,
    pub len: i32,
    pub found: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SpirvValidateOut {
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub err_code: i32,
    pub detail0: u32,
    pub detail1: u32,
    pub word_count: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SkyFitOut {
    pub vp: [f32; 16],
    pub z_at0: f32,
    pub z_per_depth: f32,
    pub uv_per_metre: f32,
    pub centre_x: f32,
    pub centre_y: f32,
    pub centre_z: f32,
    pub radius: f32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WorldDepthDecodeOut {
    pub a: f32,
    pub b: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AirWindWavePod {
    pub dir_x: f32,
    pub dir_y: f32,
    pub prev_dir_x: f32,
    pub prev_dir_y: f32,
    pub phase: f32,
    pub prev_phase: f32,
    pub amp: f32,
    pub prev_amp: f32,
    pub clock: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AirGridBoxOut {
    pub x0: i32,
    pub x1: i32,
    pub y0: i32,
    pub y1: i32,
}

/// Parameters for one batched `AirScene.StepPollen` or `AirScene.StepAmbient` call.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AirGrainStepParams {
    pub dt: f32,
    pub clock: f32,
    pub drift_x: f32,
    pub drift_y: f32,
    pub wind_dir_x: f32,
    pub wind_dir_y: f32,
    pub front_dir_x: f32,
    pub front_dir_y: f32,
    pub front_strength: f32,
    pub wave_amp: f32,
    pub wave_dir_x: f32,
    pub wave_dir_y: f32,
    pub wave_phase: f32,
    pub feet_x: f32,
    pub feet_y: f32,
    pub ox: i32,
    pub oy: i32,
    pub dark_w: i32,
    pub dark_h: i32,
    pub layer: u8,
    pub front_live: u8,
    pub indoors: u8,
    pub dark_outside: u8,
    pub laid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Parameters for one batched `AirScene.StepDrift` call.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AirDriftStepParams {
    pub dt: f32,
    pub wind_x: f32,
    pub wind_y: f32,
    pub speed: f32,
    pub dir_x: f32,
    pub dir_y: f32,
    pub front_dir_x: f32,
    pub front_dir_y: f32,
    pub front_strength: f32,
    pub wave_amp: f32,
    pub wave_dir_x: f32,
    pub wave_dir_y: f32,
    pub wave_phase: f32,
    pub feet_x: f32,
    pub feet_y: f32,
    pub due: f32,
    pub ox: i32,
    pub oy: i32,
    pub next_slot: i32,
    pub births: u32,
    pub place: u8,
    pub front_live: u8,
    pub laid: u8,
    pub _pad0: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AirDriftStepOut {
    pub due: f32,
    pub next_slot: i32,
    pub births: u32,
    pub any: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TileFadeBatchParams {
    pub dt: f32,
    pub nx: f32,
    pub ny: f32,
    pub d: f32,
    pub cam_x: f32,
    pub cam_y: f32,
    pub cam_z: f32,
    pub fwd_x: f32,
    pub fwd_y: f32,
    pub fwd_z: f32,
    pub box_stride: i32,
    pub live: u8,
    pub always: u8,
    pub cull: u8,
    pub _pad0: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TileFadeBatchStats {
    pub fading: i32,
    pub veiled: i32,
    pub classified: i32,
    pub fading_out: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TileFaceOut {
    pub v0: i32,
    pub v1: i32,
    pub v2: i32,
    pub nx: f32,
    pub ny: f32,
    pub nz: f32,
    pub dist: f32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SeamWorldViewSigOut {
    pub sig: u64,
    pub world_count: i32,
    pub odd: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

// ===========================================================================
// 5. Verus External Type Specifications & Shared Spec Helpers
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExHlodDecoded(HlodDecoded);

    #[verifier::external_type_specification]
    pub struct ExCullSrcRecPod(CullSrcRecPod);

    #[verifier::external_type_specification]
    pub struct ExCullBufferSizes(CullBufferSizes);

    #[verifier::external_type_specification]
    pub struct ExCasterSrcRecPod(CasterSrcRecPod);

    #[verifier::external_type_specification]
    pub struct ExCasterAuditOut(CasterAuditOut);

    #[verifier::external_type_specification]
    pub struct ExStageResExtentOut(StageResExtentOut);

    #[verifier::external_type_specification]
    pub struct ExStageResFormatOut(StageResFormatOut);

    #[verifier::external_type_specification]
    pub struct ExStagePoolRangeOut(StagePoolRangeOut);

    #[verifier::external_type_specification]
    pub struct ExFrameGraphCheckOut(FrameGraphCheckOut);

    #[verifier::external_type_specification]
    pub struct ExStd140OffsetOut(Std140OffsetOut);

    #[verifier::external_type_specification]
    pub struct ExShaderSliceBoundsOut(ShaderSliceBoundsOut);

    #[verifier::external_type_specification]
    pub struct ExSpirvValidateOut(SpirvValidateOut);

    #[verifier::external_type_specification]
    pub struct ExAirGridBoxOut(AirGridBoxOut);

    #[verifier::external_type_specification]
    pub struct ExSeamWorldViewSigOut(SeamWorldViewSigOut);

    pub open spec fn spec_is_pow2_u32(a: u32) -> bool {
        a == 1 || a == 2 || a == 4 || a == 8 || a == 16 || a == 32 || a == 64 || a == 128
            || a == 256 || a == 512 || a == 1024 || a == 2048 || a == 4096
    }

    pub open spec fn spec_ceil_div_u64(n: int, d: int) -> int {
        if n <= 0 || d <= 0 { 0 } else { (n + d - 1) / d }
    }

    pub open spec fn spec_ascii_digit(b: u8) -> bool {
        b >= b'0' && b <= b'9'
    }

    pub open spec fn spec_ascii_letter(b: u8) -> bool {
        (b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z')
    }
}
