//! Shared constants, C-ABI POD structs, `#![no_std]` math helpers, and Verus specifications
//! for `alloy::pass::env` (Phase 18 Slice 5).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{clamp_f32, exp_f32, floor_f32, max_f32};

// ===========================================================================
// Verus-visible Constants (Integers / Booleans)
// ===========================================================================

// ---- Weather & Storm ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_KIND_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_KIND_RAIN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_KIND_SNOW: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_MAX_ROWS: usize = 32;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_COUNT_CAP: i32 = 400_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_VIZ_MAX: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_EDGE_TAPS_MAX: i32 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_SHELTER_SIZE_MAX: i32 = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_SNOW_FIELD_MAX: i32 = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_PHASE_WRAP_LENGTHS: i32 = 1024;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_SITE_SCENE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_SITE_AFTER_UPSCALE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WEATHER_SITE_AFTER_TAA: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORM_MAX_SEGS: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORM_TRUNK_LEVELS: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORM_BRANCH_LEVELS: usize = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORM_TWIG_LEVELS: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORM_MAX_STROKES: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORM_THUNDER_CAP: usize = 4;

// ---- Weather Surface / Tracks / Splash / Map / WetStep / Feet ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_SIZE: i32 = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_SIZE_USIZE: usize = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_CELLS: usize = 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_TILE_BIAS: i32 = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_TILE_MASK: i32 = 1023;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_KIND_SHIFT: u32 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_KIND_MASK: i32 = 7;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRINT_KIND_WEATHER_SNOW: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRINT_KIND_SNOW: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRINT_KIND_SAND: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRINT_KIND_DIRT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRINT_KIND_MUD: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRINT_KIND_NONE: u8 = 255;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_MODE_AUTO: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_MODE_OFF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_MODE_ON: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_MODE_SNOW: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_MODE_SAND: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_MODE_DIRT: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_MODE_MUD: u8 = 6;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOT_MAX: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOT_CROWNS: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDE_BUCKETS: usize = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLASH_PARTS: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SPLASHES: i32 = 3000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLASH_WRAP_SLICES: i32 = 8192;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_SIZE_MIN: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_SIZE_MAX: i32 = 512;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRY_SURFACES_MASK: u64 = (1u64 << 1)
    | (1u64 << 3)
    | (1u64 << 4)
    | (1u64 << 5)
    | (1u64 << 10)
    | (1u64 << 14)
    | (1u64 << 20)
    | (1u64 << 22);

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_KIND_ENGINE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_KIND_PUDDLES: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_KIND_SNOW: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_LARGE: u8 = 0x10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_PLAYER: u8 = 0x11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_SMALL: u8 = 0x12;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SOFT_STEP_ROW: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOT_NORMAL: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOT_HOOF: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOT_WING_A: i32 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOT_WING_B: i32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOT_NONE: i32 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOT_HORSE: i32 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOT_INVISIBLE_HORSE: i32 = 30;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RASTER_DIM: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STANCE_FEET: i32 = 2;

// ---- Particles ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_CLS_PUNCH: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_CLS_BLEND: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_CLS_ADD: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_CLS_COUNT: i32 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_SORT_CAP: i32 = 2048;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_MIN_RECS: i32 = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_MAX_RECS: i32 = 16_777_216;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TINT_GRID_THRESHOLD: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TINT_GRID_DIM: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TINT_GRID_CELLS: usize = 32 * 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TINT_MAX_CELLS_PER_LIGHT: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TINT_GLOBAL_MARKER: u32 = u32::MAX;

// ---- GrassField & GrassAtlas ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_MAX_PATCHES: usize = 32_768;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_MAX_FACES: usize = 262_144;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_MAX_PATCH_BLADES: i32 = 262_144;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_MAX_SPLIT: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_SPLIT_BLADES: i32 = 2048;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_RECORD_CAP: i64 = 2_097_152;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_SLOTS: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_CMDS: usize = 2 + GRASS_SLOTS;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_MAX_BLADES_PER_FACE: i32 = 4096;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_MAX_MATERIALS: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_PUSH_RES: i32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_PUSH_RES_USIZE: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_PUSH_CHANNELS: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_PUSH_BYTES: usize = 256 * 256 * 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_MASK_CELL: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_MASK_RES: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_MASK_CELLS: usize = 64 * 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_HORIZON_BUCKETS: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRASS_ATLAS_CUT: u8 = 127;

// ---- Halos & Beams ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BEAMS_MAX: usize = 2048;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HALO_FADE_MILLIS_MAX: i32 = 1000;

// ===========================================================================
// Floating-Point Constants (External to Verus)
// ===========================================================================

pub const SRGB_GAMMA: f32 = 2.2;
pub const STORM_RAMP_IN_SEC: f32 = 5.0;
pub const STORM_RAMP_OUT_SEC: f32 = 7.0;
pub const MIN_TINT_CHROMA: f32 = 0.10;
pub const MIN_TINT_BRIGHT: f32 = 0.08;
pub const WEATHER_BOX: f32 = 52.0;
pub const WEATHER_PHASE_WRAP: f64 = (WEATHER_BOX as f64) * (WEATHER_PHASE_WRAP_LENGTHS as f64);
pub const WEATHER_WOBBLE_WRAP: f32 = 400.0 * core::f32::consts::PI;
pub const EDGE_KERNEL_SHARE: f32 = 0.4;
pub const EDGE_KERNEL_MIN_M: f32 = 0.06;
pub const SNOW_DIR_COS_TOL: f32 = 0.965_925_8;
pub const RAIN_DIR_COS_TOL: f32 = 0.999_657_3;
pub const COVER_DEPTH_RADII: f32 = 3.0;
pub const HOLLOW_STEP_M: f32 = 0.12;
pub const SNOW_GAP_M: f32 = 0.75;
pub const SNOW_SOFT_Z_M: f32 = 0.22;
pub const SNOW_BASE_LIFT_M: f32 = 0.30;
pub const SNOW_SLOPE_LIFT_SCALE: f32 = 1.15;
pub const SNOW_SIGMA_SHARE: f32 = 0.65;
pub const SNOW_SIGMA_MIN_M: f32 = 0.20;

pub const TRACK_PERIOD_M: f32 = 12.8;
pub const TRACK_Z_TOL: f32 = 0.75;
pub const TRACK_MIN_SNOW: f32 = 0.05;
pub const FOOT_MIN_WET: f32 = 0.05;
pub const FOOT_LIFE_SEC: f32 = 0.3;
pub const FOOT_STAGGER_SEC: f32 = 0.06;
pub const SAME_STEP_SEC: f32 = 0.12;
pub const SPLASH_LIFE_SEC: f32 = 0.2;
pub const SPLASH_SHARE: f32 = 0.025;
pub const SPLASH_VEL_TAU: f32 = 0.1;
pub const SPLASH_VEL_MAX: f32 = 20.0;
pub const SOAK_FLOOR: f32 = 0.45;
pub const LEAF_SOAK: f32 = 0.5;
pub const WET_STEP_MIN: f32 = 0.35;
pub const SNOW_STEP_MIN: f32 = 0.35;
pub const PRINT_FLAT_RADIUS: f32 = 0.40;
/// A radius outside every outline.
pub const PRINT_RADIUS_NONE: f32 = 1e6;
pub const PRINT_ARCH_SMOOTH: f32 = 0.24;
pub const PLANTED_TOL: f32 = 0.025;
pub const GRADE_MAX: f32 = 1.0;
pub const GRADE_RUN_MIN: f32 = 0.05;
pub const GROUND_DRIFT_MAX: f32 = 0.25;
pub const SOLE_FLAT_CONTACT: f32 = 0.018;
pub const SOLE_CONTACT_MAX: f32 = 0.065;
pub const SOLE_EDGE_BEVEL: f32 = TRACK_PERIOD_M / (TRACK_SIZE as f32);

pub const PART_BYTE_SCALE: f32 = 255.99;
pub const PART_HALF: f32 = 0.5;
pub const PART_NO_LIFE_RATE: f32 = 0.01;
pub const PART_SOFT_SCALE: f32 = 5.0;
pub const PART_MAX_EMISSIVE: f32 = 10.0;
pub const PART_CELL_INSET: f32 = 1.0 / 128.0;
pub const PART_PREV_JUMP_MAX: f32 = 8.0;
pub const TINT_ZERO_DISTANCE: f32 = 1e-6;
pub const TINT_POINT_ATTEN: f32 = 0.9999;
pub const TINT_POINT_RANGE: f32 = 0.01;
pub const TINT_MIN_CELL_SIZE: f32 = 10.0;
pub const TINT_CELL_PAD: f32 = 1e-3;

pub const GRASS_HORIZON_MIN_FAR: f32 = 35.0;
pub const GRASS_MIN_FAR: f32 = 90.0;
pub const BORDER_UP_NORMAL_MIN: f32 = 0.55;
pub const BORDER_WALK_HEIGHT_TOL_M: f32 = 0.45;
pub const BORDER_GRASS_SHARE_MIN: f32 = 0.55;
pub const BORDER_GRASS_AREA_MIN: f32 = 0.25;
pub const ATLAS_FOREIGN_MAX: f32 = 0.03;
pub const ATLAS_BLOB_MAX: f32 = 0.04;
pub const ATLAS_RUN_MAX: f32 = 0.05;
pub const ATLAS_EXTENT_MIN: f32 = 0.35;
pub const ATLAS_HUE_LO: f32 = 35.0;
pub const ATLAS_HUE_HI: f32 = 175.0;

pub const HALO_MIN_FOCUS_REACH: f32 = 45.0;
pub const HALO_OCCLUSION_SOFTNESS: f32 = 0.6;
pub const HALO_FLARE_RATE: f32 = 3.0;
pub const HALO_FLARE_DT_FLOOR: f32 = 0.02;
pub const HALO_MAX_TINT: f32 = 1e6;
pub const BEAM_WORLD_Z_CLIP: f32 = -20.0;
pub const BEAM_DEFAULT_ALPHA: f32 = 0.05;
pub const DIRECTIONAL_RANGE: f32 = 1000.0;

// ===========================================================================
// C-ABI POD Structs (Integer / Verus-Verified)
// ===========================================================================

/// Checked track-field tile/texel coordinate and flat buffer index (`0..1_048_576`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TrackTexelAddr {
    pub valid: u8,
    pub _pad: [u8; 3],
    pub tx: i32,
    pub ty: i32,
    pub lx: i32,
    pub ly: i32,
    pub index: i32,
}

/// Unpacked `(tx, ty, kind)` fields from a `TrackTexel.Tag`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TrackTagUnpacked {
    pub tx: i32,
    pub ty: i32,
    pub kind: u8,
    pub _pad: [u8; 3],
}

/// Up to two wrapped contiguous dirty row ranges inside `0..size`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TrackRowSpanOut {
    pub y0: i32,
    pub h0: i32,
    pub y1: i32,
    pub h1: i32,
}

/// Clamped inclusive 2D integer rectangle inside `[0, max)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PushBounds {
    pub valid: u8,
    pub _pad: [u8; 3],
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

/// One free slice `[at, at + len)` in the persistent particle record arena.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RecSpan {
    pub at: i32,
    pub len: i32,
}

/// One grouped particle draw range `[first, first + count)` of uniform blend class `cls`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PartGroupDesc {
    pub first: i32,
    pub count: i32,
    pub cls: i32,
    pub first_emitter: i32,
}

// ===========================================================================
// C-ABI POD Structs (Float / External to Verus)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EnvVec2 {
    pub x: f32,
    pub y: f32,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EnvVec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EnvVec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EnvMat4 {
    pub m: [f32; 16],
}

/// One visible grass patch as `grass_plan_regions` sizes it: its blades, its material, and the distances from the
/// eye to its nearest and farthest points.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GrassPatchSpan {
    pub blades: i32,
    pub mat: i32,
    pub near: f32,
    pub far: f32,
}

/// One grass material's four atlas cells: the odds a blade takes each, and the bits of those drawn as procedural
/// blades (the rest are cards).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GrassCells {
    pub prob: [f32; 4],
    pub blade_bits: u32,
}

/// What thins the scatter: the distance ladder, the detailed-blade radius, the share gone under snow, and how many times
/// the ladder's keep a tuft of blades stands by, having thinned inside first (1 for tufts that only go whole).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GrassPlanTerms {
    pub lod: f32,
    pub lod_min: f32,
    pub blade_lod: f32,
    pub snow_thin: f32,
    pub tuft_keep: f32,
}

/// Where the map of the ground's colour lies (`GrassField.Terrain`): its least corner, the height its lowest value
/// stands for, the frame it was drawn at and how often since the area came up; `draws == 0` is none.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GrassTerrain {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Its side and how far up it reaches.
    pub side: f32,
    pub deep: f32,
    pub frame: i32,
    pub draws: i32,
}

/// The frame's record regions: the full-density radius they were sized for, the near and far blade regions, the
/// cards' sum, and whether the radius was pulled in to fit.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GrassRegions {
    pub lod: f32,
    pub near: i32,
    pub far: i32,
    pub cards: i32,
    pub fitted: u32,
}

/// World XY box of the vertices an object stands on (`GrassField.GroundFoot`); `count == 0` is empty.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GroundFoot {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub count: u32,
}

impl GroundFoot {
    /// The empty box `grass_ground_foot` grows from.
    pub const EMPTY: Self =
        Self { min_x: f32::MAX, min_y: f32::MAX, max_x: f32::MIN, max_y: f32::MIN, count: 0 };
}

/// One lightning return stroke envelope (`Weather.StrokeDef`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct StormStrokeDef {
    pub start: f32,
    pub peak: f32,
    pub flash_tau: f32,
    pub bolt_tau: f32,
}

/// Packed 3D lightning bolt segment matching `StormSegRec` (48 bytes).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct StormSegRec {
    pub pos_width_a: EnvVec4,
    pub pos_width_b: EnvVec4,
    pub meta: EnvVec4,
}

/// Inputs to `storm_evaluate_lighting`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct StormEvalIn {
    pub strength: f32,
    pub storm_mood: f32,
    pub storm_flash: f32,
    pub strike_age: f32,
    pub strike_duration: f32,
    pub strike_distance: f32,
    pub tint_linear: EnvVec3,
    pub strike_active: u8,
    pub strike_is_sheet: u8,
    pub is_snow: u8,
    pub has_tint: u8,
}

/// Outputs of `storm_evaluate_lighting`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct StormEvalOut {
    pub sun_dim: f32,
    pub flash_intensity: f32,
    pub bolt_intensity: f32,
    pub sky_flash_intensity: f32,
    pub afterglow_share: f32,
    pub ambient_tint: EnvVec3,
    pub fog_tint: EnvVec3,
    pub flash_color: EnvVec3,
    pub flash_tail_color: EnvVec3,
    pub flash_ambient: EnvVec3,
    pub flash_diffuse: EnvVec3,
    pub flash_fog: EnvVec3,
}

/// Derived lightning incandescent peak and saturated tail colors.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct StormPaletteOut {
    pub peak: EnvVec3,
    pub tail: EnvVec3,
}

/// Parsed `weather.stormcolor` linear RGB result.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct StormColorParsed {
    pub valid: u8,
    pub _pad: [u8; 3],
    pub linear: EnvVec3,
}

/// Hysteresis state for `Weather.CoverDir`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CoverDirStatePod {
    pub snow_dir: EnvVec3,
    pub rain_dir: EnvVec3,
    pub snow_horiz: EnvVec2,
    pub snow_tilt: f32,
    pub has_snow: u8,
    pub has_rain: u8,
    pub _pad: [u8; 2],
}

/// Weather phase/wobble step output.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WeatherPhaseOut {
    pub phase: f64,
    pub wobble: f32,
    pub _pad: u32,
}

/// Surface wetness/snow/puddle integrators (`Weather.Surface`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SurfaceIntegrators {
    pub wet: f32,
    pub snow: f32,
    pub puddle: f32,
}

/// Area wetness map fit output (`Weather.MapFit`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MapFitOut {
    pub size: i32,
    pub tpm: f32,
}

/// Smoothed splash disc centre velocity state (`Weather.Splash`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SplashVelState {
    pub vel: EnvVec2,
    pub was_c: EnvVec2,
    pub was_t: f32,
}

/// Footprint sole/pad outline matching `Weather.PrintShape`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PrintShapePod {
    pub toe_at: f32,
    pub toe_len: f32,
    pub toe_wide: f32,
    pub heel_at: f32,
    pub heel_len: f32,
    pub heel_wide: f32,
}

/// RGBA32F track texel matching `CX.Alloy.TrackTexel` (16 bytes). `depth` is the print's depth 0..1, plus twice the rim
/// step (0..63) of loose snow standing there, or -1 beside a print; `stamp` is on the clock of the tag's kind.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TrackTexelPod {
    pub depth: f32,
    pub stamp: f32,
    pub tag: f32,
    pub foot_z: f32,
}

/// The clocks prints fade by: soft ground fills back in over seconds, lying weather snow only as fresh snow falls on it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TrackClockPod {
    /// Seconds since the area edge, and the share of a soft-ground print that fills in each second.
    pub now: f32,
    pub rate: f32,
    /// How many times over the snow fallen so far would have filled a print: what a print in lying snow is stamped with.
    pub snow_fill: f32,
}

/// One foot coming down in lying weather snow: where, which way (a unit vector), the player's place, the metres the foot
/// reaches from its centre, and its height.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SnowFootPod {
    pub at: EnvVec2,
    pub heading: EnvVec2,
    pub focus: EnvVec2,
    pub reach: f32,
    pub foot_z: f32,
}

/// One candidate foot in the creature heading frame (`Weather.Feet.Foot`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FootPod {
    pub along: f32,
    pub across: f32,
    pub low: f32,
    pub len: f32,
    pub wide: f32,
    pub down: u8,
    pub rig_side: u8,
    pub _pad: [u8; 2],
}

/// Closest point on 2D triangle output (`Weather.Feet.ClosestPointOnTri2D`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ClosestTriOut {
    pub d2: f32,
    pub z: f32,
}

/// Camera billboard basis output (`Particles.Basis`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PartBasisOut {
    pub fwd: EnvVec3,
    pub q: EnvVec4,
    pub axis_y: EnvVec3,
    pub axis_x: EnvVec3,
}

/// UV-grid frame step and quad UV bounds (`Particles.Frame`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PartFrameOut {
    pub next_frame: i32,
    pub next_frame_time: f32,
    pub u0: f32,
    pub u1: f32,
    pub v0: f32,
    pub v1: f32,
    pub advanced: u8,
    pub _pad: [u8; 3],
}

/// A flipbook's next frame (`part_next_cell`): the share of it shown, and its cell's lower corner in two 16-bit lanes.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PartNextCell {
    pub mix: f32,
    pub uv: u32,
}

/// Resolved `m_isTinted` routing for particle emitters (`commit c595f460`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PartTintModeOut {
    pub cpu_tinted: u8,
    pub _pad: [u8; 3],
    pub lit_centre_w: f32,
}

/// Classified 2x2 grass atlas cell matching `GrassAtlas.Cell`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GrassAtlasCellPod {
    pub blade: u8,
    pub _pad: [u8; 3],
    pub root: EnvVec3,
    pub mid: EnvVec3,
    pub tip: EnvVec3,
    pub height: f32,
}

/// 2D triangle containment hit + interpolated Z (`GrassField.Border.PointInTri2D`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TriHitOut {
    pub hit: u8,
    pub _pad: [u8; 3],
    pub z: f32,
}

/// Validated unit beam extrusion direction (`Beams.DirectionDb` / `DirectionOf`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BeamDirOut {
    pub valid: u8,
    pub _pad: [u8; 3],
    pub dir: EnvVec3,
}

// ===========================================================================
// Pure `#![no_std]` Float Helpers (External to Verus)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn v2_finite(v: EnvVec2) -> bool {
    v.x.is_finite() && v.y.is_finite()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn v3_finite(v: EnvVec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn clamp01_finite(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        0.0
    } else if v >= 1.0 {
        1.0
    } else {
        v
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn clamp_finite(v: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if !v.is_finite() {
        fallback
    } else {
        clamp_f32(v, lo, hi)
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn lerp_v3(a: EnvVec3, b: EnvVec3, t: f32) -> EnvVec3 {
    EnvVec3 {
        x: lerp_f32(a.x, b.x, t),
        y: lerp_f32(a.y, b.y, t),
        z: lerp_f32(a.z, b.z, t),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn smoothstep_f32(e0: f32, e1: f32, x: f32) -> f32 {
    if !e0.is_finite() || !e1.is_finite() || !x.is_finite() {
        return 0.0;
    }
    let denom = max_f32(e1 - e0, 1e-5);
    let t = clamp01_finite((x - e0) / denom);
    t * t * (3.0 - 2.0 * t)
}

/// Pure `#![no_std]` natural logarithm in `f64` (0-1 ULP in `f32`) for positive finite `x`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ln_f64(mut x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 {
        return f64::NAN;
    }
    let mut e_bias = 0i32;
    let bits = x.to_bits();
    if (bits >> 52) == 0 {
        // Subnormal: rescale into normal range.
        x *= f64::from_bits((1023 + 54) << 52);
        e_bias -= 54;
    }
    let nb = x.to_bits();
    let mut e = (((nb >> 52) & 0x7ff) as i32) - 1023 + e_bias;
    let mut m = f64::from_bits((nb & 0x000f_ffff_ffff_ffff) | (1023u64 << 52));
    if m > core::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    let u = (m - 1.0) / (m + 1.0);
    let u2 = u * u;
    let mut term = u;
    let mut sum = u;
    let mut k = 3.0;
    while k <= 13.0 {
        term *= u2;
        sum += term / k;
        k += 2.0;
    }
    2.0 * sum + (e as f64) * core::f64::consts::LN_2
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn log2_f32(x: f32) -> f32 {
    (ln_f64(x as f64) * core::f64::consts::LOG2_E) as f32
}

/// Pure `#![no_std]` non-negative power `base^exp` built over `ln_f64` + `crate::math::exp_f32`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn pow_f32(base: f32, exp: f32) -> f32 {
    if !exp.is_finite() {
        return 0.0;
    }
    if exp == 0.0 {
        return 1.0;
    }
    if !base.is_finite() || base <= 0.0 {
        return 0.0;
    }
    if base == 1.0 {
        return 1.0;
    }
    let p = (exp as f64) * ln_f64(base as f64);
    let out = exp_f32(p as f32);
    if out.is_finite() { out } else { 0.0 }
}

/// Non-negative Euclidean wrap into `[0, period)` for `f32`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn wrap_f32(v: f32, period: f32) -> f32 {
    if !v.is_finite() || !period.is_finite() || period <= 0.0 {
        return 0.0;
    }
    let q = floor_f32(v / period);
    let r = v - q * period;
    if !r.is_finite() || r < 0.0 || r >= period {
        0.0
    } else {
        r
    }
}

/// Non-negative Euclidean wrap into `[0, period)` for `f64`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn wrap_f64(v: f64, period: f64) -> f64 {
    if !v.is_finite() || !period.is_finite() || period <= 0.0 {
        return 0.0;
    }
    let q = v / period;
    let mut qi = q as i64 as f64;
    if q < qi {
        qi -= 1.0;
    }
    let r = v - qi * period;
    if !r.is_finite() || r < 0.0 || r >= period {
        0.0
    } else {
        r
    }
}

// ===========================================================================
// Verus Specifications & External Type Specs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExTrackTexelAddr(TrackTexelAddr);

    #[verifier::external_type_specification]
    pub struct ExTrackTagUnpacked(TrackTagUnpacked);

    #[verifier::external_type_specification]
    pub struct ExTrackRowSpanOut(TrackRowSpanOut);

    #[verifier::external_type_specification]
    pub struct ExPushBounds(PushBounds);

    #[verifier::external_type_specification]
    pub struct ExRecSpan(RecSpan);

    #[verifier::external_type_specification]
    pub struct ExPartGroupDesc(PartGroupDesc);

    pub open spec fn spec_weather_kind_valid(k: u8) -> bool {
        k == WEATHER_KIND_NONE || k == WEATHER_KIND_RAIN || k == WEATHER_KIND_SNOW
    }

    pub open spec fn spec_track_tile_in_range(t: i32) -> bool {
        -TRACK_TILE_BIAS <= t && t <= TRACK_TILE_MASK - TRACK_TILE_BIAS
    }

    pub open spec fn spec_row_spans_valid(out: TrackRowSpanOut, size: int) -> bool {
        (size <= 0 ==> (out.y0 == 0 && out.h0 == 0 && out.y1 == 0 && out.h1 == 0))
        && (size > 0 ==> (
            0 <= out.y0 && 0 <= out.h0 && out.y0 + out.h0 <= size
            && 0 <= out.y1 && 0 <= out.h1 && out.y1 + out.h1 <= size
            && out.h0 + out.h1 <= size
            && (out.h1 > 0 ==> (out.y0 + out.h0 == size && out.y1 == 0))
        ))
    }

    pub open spec fn spec_push_bounds_valid(b: PushBounds, limit: int) -> bool {
        (b.valid == 0u8 || b.valid == 1u8)
        && (b.valid == 1u8 ==> (
            0 <= b.x0 && b.x0 <= b.x1 && b.x1 < limit
            && 0 <= b.y0 && b.y0 <= b.y1 && b.y1 < limit
        ))
    }

    pub open spec fn spec_rec_spans_wf(spans: Seq<RecSpan>, n: int, top: int) -> bool {
        0 <= n <= spans.len()
        && 0 <= top <= PART_MAX_RECS as int
        && (forall|i: int| 0 <= i < n ==> (
            0 <= (#[trigger] spans[i]).at
            && spans[i].len > 0
            && spans[i].at + spans[i].len < top
        ))
        && (forall|i: int| 0 <= i < n - 1 ==> (
            (#[trigger] spans[i]).at + spans[i].len < spans[i + 1].at
        ))
    }

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if b >= b'A' && b <= b'Z' {
            (b + 32u8) as u8
        } else {
            b
        }
    }
}
