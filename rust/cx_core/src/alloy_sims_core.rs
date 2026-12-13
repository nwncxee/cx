//! Verus-verified pure `#![no_std]` + `alloc` cores for Phase 17 Slice 3 (`alloy_sims`):
//! - **Dangly Physics** (`Alloy/Physics/DanglyRig*`, `DanglyJoints`, `DanglyColliders`,
//!   `DanglyAir`, `VanillaDangly`, `DanglyBody`): Verus-verified rig grid/topology/index/substep/
//!   collider/capsule bounds + NaN-safe `#![no_std]` Verlet/joint/collider/wind/vanilla solvers.
//! - **Air Area & Places** (`Alloy/Air/AirArea`, `AirPlaces`): Verus-verified tile count/coordinate
//!   arithmetic, terrain tag & place-name parsers, `cx.air.*` variable parsers, stock tileset tables,
//!   biome precedence resolution, and monotonic area-epoch state transitions.
//! - **Ground Mist** (`Alloy/Mist/GroundMist`, `GroundMist.Air`): Verus-verified grid cell/fine
//!   indexing, dirty-box clamping & expansion, shift-source bounds, emitter budget, visual-triangle
//!   span overflow guard, air substep clamping, stamp wraparound, and NaN-safe simulation kernels.
//! - **Behavior & Anim** (`Alloy/Behavior/BehaviorMath`, `BehaviorSolvers`, `Alloy/Anim/AnimKeys`,
//!   `AnimHierarchy`): Verus-verified sorted keyframe binary search, morph frame selection, bounded
//!   cycle-free hierarchy traversal, viewport span clamping, and exact-parity quaternion/solver math.

#![allow(clippy::manual_range_contains, clippy::too_many_arguments)]

extern crate alloc;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::camera_drive::round_ties_even_f32;
use crate::camera_solve::sqrt_f32;
use crate::day_night::acos_f32;
use crate::nui_scrollbars::floor_f32;
use crate::pose_math::{
    abs_f32, atan2_f32, ceil_f32, clamp_f32, cos_f32, exp_f32, max_f32, min_f32, sin_f32,
};
use crate::sound_core::{FLAG_INTERIOR, FLAG_NATURAL, FLAG_UNDERGROUND, exp_f64};

// ===========================================================================
// Constants (Verus-visible where referenced in specs)
// ===========================================================================

// ---- Dangly Physics ----

/// Maximum joints one rig may carry (`4 * (6 + 1) = 28`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MAX_JOINTS: usize = 28;

/// Maximum bones one rig may carry (`4 * 6 + 1 = 25`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MAX_BONES: usize = 25;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MAX_COLUMNS: usize = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MIN_SEGMENTS: usize = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MAX_SEGMENTS: usize = 6;

/// Maximum substeps per frame for `DanglyJoints` (`ceil(0.1 / (1/120)) = 12`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MAX_SUBSTEPS: usize = 12;

/// Maximum static collider faces per Swing part (`DanglyColliders.MaxFaces`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MAX_FACES: usize = 64;

/// Maximum static collider joint-face pairs per Swing part (`DanglyColliders.MaxPairs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MAX_PAIRS: usize = 256;

/// Maximum body capsules for a worn strand (`DanglyBody.MaxCapsules`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_MAX_CAPSULES: usize = 32;

/// Maximum fixed steps per frame for `VanillaDangly` (`VanillaDangly.MaxSteps`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VANILLA_MAX_STEPS: usize = 4;

/// `DanglyClass` enum discriminants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_CLASS_STATIC: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_CLASS_SWAY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_CLASS_JIGGLE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DANGLY_CLASS_SWING: u8 = 3;

pub const DANGLY_SUB_DT: f32 = 1.0 / 120.0;
pub const DANGLY_MAX_FRAME_DT: f32 = 0.1;
pub const DANGLY_TELEPORT_DIST: f32 = 1.0;
pub const DANGLY_GRAVITY: f32 = 9.81;
pub const DANGLY_QUIET_POS: f32 = 1e-4;
pub const DANGLY_QUIET_VEL: f32 = 1e-3;
pub const DANGLY_ITERATIONS: usize = 2;
pub const DANGLY_NEIGHBOUR_STRENGTH: f32 = 0.5;
pub const DANGLY_CHAIN_FRICTION: f32 = 2.0;
pub const DANGLY_STRAND_SPRING: f32 = 3.0;
pub const DANGLY_STRAND_DAMPING: f32 = 2.5;
pub const DANGLY_STRAND_CONE: f32 = 1.047_197_6;
pub const DANGLY_MIN_SPRING: f32 = 0.25;
pub const DANGLY_MAX_OMEGA: f32 = 120.0;
pub const DANGLY_MAX_ZETA: f32 = 4.0;
pub const DANGLY_SWAY_CORRELATION: f32 = 0.5;
pub const DANGLY_JIGGLE_ZETA: f32 = 0.15;
pub const DANGLY_TINY: f32 = 1e-6;
pub const DANGLY_COLLIDER_FRICTION: f32 = 0.5;
pub const DANGLY_COLLIDER_EDGE_SLACK: f32 = 0.02;
pub const DANGLY_COLLIDER_SLOP: f32 = 1e-3;
pub const DANGLY_BODY_CLEARANCE: f32 = 0.03;
pub const DANGLY_BODY_MIN_RADIUS: f32 = 0.04;
pub const DANGLY_BODY_MAX_LENGTH: f32 = 1.5;
pub const DANGLY_AIR_GUST_DEPTH: f32 = 0.6;
pub const DANGLY_AIR_TURB_DEPTH: f32 = 0.35;
pub const VANILLA_STEP_DT: f32 = 1.0 / 60.0;
pub const VANILLA_TELEPORT_DIST: f32 = 1.0;
pub const VANILLA_BLOWN: f32 = 1e10;
pub const VANILLA_CONSTRAINT_MAX: f32 = 255.0;
pub const VANILLA_STIFFNESS_GAIN: f32 = 0.5;
pub const VANILLA_DAMPING_GAIN: f32 = 1.5;
pub const VANILLA_WIND_SCALE: f32 = 20.0;

// ---- Air Area & Places ----

/// Maximum area dimension in tiles supported without overflow (`1024 * 1024 = 1_048_576`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_MAX_TILE_DIM: i32 = 1024;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_CRYPT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_CITY: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_FOREST: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_MEADOW: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_DESERT: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_FROST: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_ASH: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_SWAMP: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_COASTAL: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_PLACE_COUNT: u8 = 10;

/// Special table/hold token values returned by `air_parse_place_token`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_TOKEN_WINTER: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_TOKEN_AUTO: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_TOKEN_UNKNOWN: u8 = 255;

/// `cx.air.quality` levels (`low=0, medium=1, high=2, invalid=255`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_QUALITY_LOW: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_QUALITY_MEDIUM: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_QUALITY_HIGH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_QUALITY_INVALID: u8 = 255;

// ---- Ground Mist ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_SIDE: i32 = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_SIDE_USIZE: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_CELLS: usize = 256 * 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_FINE_SIDE: i32 = 512;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_FINE_CELLS: usize = 512 * 512;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_SNAP: i32 = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_MAX_SOURCES: usize = 512;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_VIS_MAX_TRI_SPAN: i64 = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_AIR_MAX_SUBSTEPS: usize = 200;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_LINK_NEG_X: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_LINK_POS_X: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_LINK_NEG_Y: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_LINK_POS_Y: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIST_ALL_LINKS: u8 = 15;

pub const MIST_DEPTH_PER_AMOUNT: f32 = 1.0 / 3.0;
pub const MIST_MAX_AREA: f32 = 2.0;
pub const MIST_TRACE: f32 = 1e-4;
pub const MIST_FLOW_RATE: f32 = 0.5;
pub const MIST_SLOPE_GAIN: f32 = 30.0;
pub const MIST_MAX_SHARE: f32 = 0.24;
pub const MIST_MAX_STEP: f32 = 1.0;
pub const MIST_MAX_SLOPE: f32 = 4.0;
pub const MIST_LEVEL: f32 = 0.9;
pub const MIST_WATER_MAX_SLOPE_SQ: f32 = (1.0 - MIST_LEVEL * MIST_LEVEL) / (MIST_LEVEL * MIST_LEVEL);
pub const MIST_EDGE_REACH: f32 = 3.0;
pub const MIST_AIR_STEP: f32 = 0.05;
pub const MIST_MAX_COURANT: f32 = 0.2;
pub const MIST_AIR_TAU: f32 = 3.0;
pub const MIST_AIR_QUAD: f32 = 0.4;
pub const MIST_MAX_AIR: f32 = 10.0;
pub const MIST_AIR_REST: f32 = 0.005;
pub const MIST_GRIP: f32 = 1.2;
pub const MIST_LIFT_TAU: f32 = 3.0;
pub const MIST_LIFT_CAP: f32 = 2.0;
pub const MIST_SWIRL: f32 = 2.4;
pub const MIST_SWIRL_CORE: f32 = 1.2;

// ---- Behavior & Anim ----

pub const BEHAVIOR_DEG2RAD: f32 = 0.017_453_292;
pub const BEHAVIOR_RAD2DEG: f32 = 57.295_776;
pub const BEHAVIOR_GUI_UNIT: f32 = 0.01;
pub const BEHAVIOR_MAX_STEP: f32 = 0.1;

// ===========================================================================
// C-ABI POD Structs (Integer / Verified)
// ===========================================================================

/// Grid topology plan for one dangly rig (`DanglyRig.Build`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DanglyGridPlan {
    pub columns: u32,
    pub segments: u32,
    pub joint_count: u32,
    pub bone_count: u32,
}

/// Aggregated terrain counts and presence flags for an area's tiles (`AirPlaces`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AirTileSummary {
    pub tile_count: u32,
    pub tree_tiles: u32,
    pub desert_tiles: u32,
    pub swamp_tiles: u32,
    pub has_lava: u8,
    pub has_water_corner: u8,
    pub has_water_edge: u8,
    pub has_snow: u8,
}

/// Resolved area air look (`CX.Alloy.AirLook`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AirLookResult {
    pub place: u8,
    pub winter: u8,
    pub water: u8,
    pub cave: u8,
}

/// Monotonic area-epoch state for `AirAreaRustService`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AirAreaEpochState {
    pub epoch: u64,
    pub has_loaded: u8,
    pub table_ready: u8,
    pub _pad: [u8; 2],
    pub flags: u32,
    pub tile_count: u32,
    pub trunk_count: u32,
}

/// Inclusive 2D dirty/active box over the `256 x 256` ground-mist grid.
/// Empty when `x0 > x1 || y0 > y1`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MistBox {
    pub x0: i32,
    pub x1: i32,
    pub y0: i32,
    pub y1: i32,
}

/// Checked cell coordinate inside the `256 x 256` ground-mist grid.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MistCellCoord {
    pub valid: u8,
    pub _pad: [u8; 3],
    pub x: i32,
    pub y: i32,
    pub index: i32,
}

/// Checked chunk key + local index (`0..256`) for `GroundMist` 16x16 m visual chunks.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MistVisChunkAddr {
    pub key: i64,
    pub local_index: u32,
    pub _pad: u32,
}

/// Morph frame selection output (`AnimHierarchy.Frames`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MorphFrameResult {
    pub pos_frame: i32,
    pub uv_frame: i32,
    pub lerp_pos: u8,
    pub lerp_uv: u8,
    pub _pad: [u8; 2],
}

/// Result of walking a node parent chain with cycle protection.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ParentChainWalk {
    pub hops: u32,
    pub reached_root: u8,
    pub cyclic_or_oob: u8,
    pub _pad: [u8; 2],
}

// ===========================================================================
// C-ABI POD Structs (Float / External to Verus)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec2F {
    pub x: f32,
    pub y: f32,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec3F {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec4F {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// Engine `(w, x, y, z)` quaternion matching `CX.Engine.Quat`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct QuatWxyz {
    pub w: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// `System.Numerics.Quaternion` `(x, y, z, w)` layout.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct QuatXyzw {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// Row-major 4x4 matrix matching `System.Numerics.Matrix4x4` (`M11..M44`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Mat4F {
    pub m: [f32; 16],
}

/// Precomputed per-part wind terms (`DanglyAir.PartWind`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DanglyPartWind {
    pub base_dir: Vec3F,
    pub base_side: Vec3F,
    pub base_z: Vec3F,
    pub eddy_phases: Vec3F,
    pub turb: f32,
    pub speed: f32,
    pub active: u8,
    pub has_turb: u8,
    pub _pad: [u8; 2],
}

/// Result of inscribing a capsule from a limb bounding box (`DanglyBody.AddBox`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DanglyBodyBoxResult {
    pub accepted: u8,
    pub dropped: u8,
    pub _pad: [u8; 2],
    pub a: Vec3F,
    pub b: Vec3F,
    pub radius: f32,
}

/// Spring parameters computed from authored dangly numbers (`DanglyRig.Build`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DanglySpringParams {
    pub omega: f32,
    pub zeta: f32,
}

/// Keyframe search result (`AnimKeys.Key`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AnimKeyResult {
    pub idx: i32,
    pub alpha: f32,
}

/// Navigate basis (`BehaviorSolvers.NavBasis`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct NavBasisResult {
    pub forward: Vec3F,
    pub right: Vec3F,
}

/// Outcome of `mist_flow_step` / `mist_drift_step`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MistStepOut {
    pub sent: u8,
    pub _pad: [u8; 3],
    pub next_box: MistBox,
}

/// Outcome of `mist_air_coast_step`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MistCoastOut {
    pub any: u8,
    pub _pad: [u8; 3],
    pub air_top: f32,
    pub air_box: MistBox,
}

/// Inputs to `dangly_joints_step` scalar/pose parameters.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DanglyStepParams {
    pub part_world: Mat4F,
    pub mean: Vec3F,
    pub point: Vec3F,
    pub time: f32,
    pub field: f32,
    pub dt: f32,
    pub wind_gain: f32,
    pub tilt: f32,
    pub cage: f32,
    pub strand_knob: f32,
    pub omega: f32,
    pub zeta: f32,
    pub air_gain: f32,
    pub cone: f32,
    pub rest_down: Vec3F,
    pub hang: Vec3F,
    pub class_id: u8,
    pub shear: u8,
    pub rig_strand: u8,
    pub worn: u8,
    pub columns: u32,
    pub segments: u32,
}

/// Mutable state header for `DanglyJointsState` across frames.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DanglyStateHeader {
    pub moved: f32,
    pub prev_scale: f32,
    pub prev_pos: Vec3F,
    pub prev_rot: QuatXyzw,
    pub prev_world: Mat4F,
    pub inv_world: Mat4F,
    pub world_rot: Mat4F,
    pub world_rot_t: Mat4F,
    pub seeded: u8,
    pub has_world: u8,
    pub _pad: [u8; 2],
}

/// Mutable state header for `VanillaDanglyState`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct VanillaStateHeader {
    pub prev_pos: Vec3F,
    pub prev_rot: QuatXyzw,
    pub acc: f32,
    pub seeded: u8,
    pub _pad: [u8; 3],
}

// ===========================================================================
// Verus Specifications
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExDanglyGridPlan(DanglyGridPlan);

    #[verifier::external_type_specification]
    pub struct ExAirTileSummary(AirTileSummary);

    #[verifier::external_type_specification]
    pub struct ExAirLookResult(AirLookResult);

    #[verifier::external_type_specification]
    pub struct ExAirAreaEpochState(AirAreaEpochState);

    #[verifier::external_type_specification]
    pub struct ExMistBox(MistBox);

    #[verifier::external_type_specification]
    pub struct ExMistCellCoord(MistCellCoord);

    #[verifier::external_type_specification]
    pub struct ExMistVisChunkAddr(MistVisChunkAddr);

    #[verifier::external_type_specification]
    pub struct ExMorphFrameResult(MorphFrameResult);

    #[verifier::external_type_specification]
    pub struct ExParentChainWalk(ParentChainWalk);

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if b >= b'A' && b <= b'Z' {
            (b + 32u8) as u8
        } else {
            b
        }
    }

    pub open spec fn spec_mist_box_empty(b: MistBox) -> bool {
        b.x0 > b.x1 || b.y0 > b.y1
    }

    pub open spec fn spec_mist_box_valid(b: MistBox) -> bool {
        spec_mist_box_empty(b)
            || (0 <= b.x0 && b.x0 <= b.x1 && b.x1 < MIST_SIDE
                && 0 <= b.y0 && b.y0 <= b.y1 && b.y1 < MIST_SIDE)
    }

    pub open spec fn spec_sorted_i64(s: Seq<i64>) -> bool {
        forall|i: int, j: int| 0 <= i < j < s.len() ==> s[i] <= s[j]
    }

    pub open spec fn spec_air_is_indoor(flags: u32) -> bool {
        (flags & (FLAG_INTERIOR | FLAG_UNDERGROUND)) != 0
    }

    pub open spec fn spec_air_is_cave(flags: u32) -> bool {
        (flags & FLAG_NATURAL) != 0 && (flags & (FLAG_INTERIOR | FLAG_UNDERGROUND)) != 0
    }
}

// ===========================================================================
// SECTION 1: Dangly Physics (Verus-verified topology/bounds/planners)
// ===========================================================================

/// Compute and clamp a dangly rig's grid dimensions, joint count, and bone count.
/// Guarantees `joint_count <= DANGLY_MAX_JOINTS (28)` and `bone_count <= DANGLY_MAX_BONES (25)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r.columns && r.columns <= DANGLY_MAX_COLUMNS as u32,
        1 <= r.segments && r.segments <= DANGLY_MAX_SEGMENTS as u32,
        r.joint_count == r.columns * (r.segments + 1),
        r.bone_count == r.columns * r.segments + 1,
        r.joint_count <= DANGLY_MAX_JOINTS as u32,
        r.bone_count <= DANGLY_MAX_BONES as u32,
        !is_swing ==> (r.columns == 1 && r.segments == 1 && r.joint_count == 2 && r.bone_count == 2),
        is_swing ==> (DANGLY_MIN_SEGMENTS as u32 <= r.segments && r.segments <= DANGLY_MAX_SEGMENTS as u32),
))]
pub fn dangly_grid_plan(is_swing: bool, raw_cols: i32, raw_segs: i32) -> DanglyGridPlan {
    if !is_swing {
        return DanglyGridPlan {
            columns: 1,
            segments: 1,
            joint_count: 2,
            bone_count: 2,
        };
    }
    let cols: u32 = if raw_cols < 1 {
        1
    } else if raw_cols > DANGLY_MAX_COLUMNS as i32 {
        DANGLY_MAX_COLUMNS as u32
    } else {
        raw_cols as u32
    };
    let segs: u32 = if raw_segs < DANGLY_MIN_SEGMENTS as i32 {
        DANGLY_MIN_SEGMENTS as u32
    } else if raw_segs > DANGLY_MAX_SEGMENTS as i32 {
        DANGLY_MAX_SEGMENTS as u32
    } else {
        raw_segs as u32
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(cols * (segs + 1) <= 28u32 && cols * segs + 1 <= 25u32) by(nonlinear_arith)
            requires 1 <= cols <= 4, 2 <= segs <= 6;
    }
    DanglyGridPlan {
        columns: cols,
        segments: segs,
        joint_count: cols * (segs + 1),
        bone_count: cols * segs + 1,
    }
}

/// Compute joint index and parent index for `(col, seg)` in a Swing grid.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        columns >= 1 && columns <= DANGLY_MAX_COLUMNS,
        segments >= 1 && segments <= DANGLY_MAX_SEGMENTS,
        col < columns,
        seg <= segments,
    ensures
        r.0 < columns * (segments + 1),
        r.0 < DANGLY_MAX_JOINTS,
        seg == 0 ==> r.1 == -1,
        seg > 0 ==> (r.1 >= 0 && (r.1 as usize) + 1 == r.0),
))]
#[allow(unused_variables)]
pub fn dangly_joint_index_and_parent(
    col: usize,
    seg: usize,
    columns: usize,
    segments: usize,
) -> (usize, i32) {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(col * (segments + 1) + seg < columns * (segments + 1) && columns * (segments + 1) <= 28) by(nonlinear_arith)
            requires 1 <= columns <= 4, 1 <= segments <= 6, col < columns, seg <= segments;
    }
    let idx = col * (segments + 1) + seg;
    let parent = if seg == 0 { -1 } else { (idx - 1) as i32 };
    (idx, parent)
}

/// Map `(col, seg)` (`1 <= seg <= segments`) to `(bone_index, joint_index)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        columns >= 1 && columns <= DANGLY_MAX_COLUMNS,
        segments >= 1 && segments <= DANGLY_MAX_SEGMENTS,
        col < columns,
        seg >= 1 && seg <= segments,
    ensures
        1 <= r.0 && r.0 < columns * segments + 1,
        r.0 < DANGLY_MAX_BONES,
        1 <= r.1 && r.1 < columns * (segments + 1),
        r.1 < DANGLY_MAX_JOINTS,
))]
#[allow(unused_variables)]
pub fn dangly_bone_and_joint(
    col: usize,
    seg: usize,
    columns: usize,
    segments: usize,
) -> (usize, usize) {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            1 <= col * segments + seg
                && col * segments + seg < columns * segments + 1
                && columns * segments + 1 <= 25
                && 1 <= col * (segments + 1) + seg
                && col * (segments + 1) + seg < columns * (segments + 1)
                && columns * (segments + 1) <= 28
        ) by(nonlinear_arith)
            requires 1 <= columns <= 4, 1 <= segments <= 6, col < columns, 1 <= seg <= segments;
    }
    let bone = col * segments + seg;
    let joint = col * (segments + 1) + seg;
    (bone, joint)
}

/// Clamp `DanglyJoints` substep count into `1..=DANGLY_MAX_SUBSTEPS (12)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= DANGLY_MAX_SUBSTEPS,
        raw_steps <= 1 ==> r == 1,
        raw_steps >= DANGLY_MAX_SUBSTEPS as i32 ==> r == DANGLY_MAX_SUBSTEPS,
        (raw_steps > 1 && raw_steps < DANGLY_MAX_SUBSTEPS as i32) ==> r == raw_steps as usize,
))]
pub const fn dangly_substep_count(raw_steps: i32) -> usize {
    if raw_steps <= 1 {
        1
    } else if raw_steps >= DANGLY_MAX_SUBSTEPS as i32 {
        DANGLY_MAX_SUBSTEPS
    } else {
        raw_steps as usize
    }
}

/// Clamp `VanillaDangly` step count into `0..=VANILLA_MAX_STEPS (4)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= VANILLA_MAX_STEPS,
        raw_steps <= 0 ==> r == 0,
        raw_steps >= VANILLA_MAX_STEPS as i32 ==> r == VANILLA_MAX_STEPS,
        (raw_steps > 0 && raw_steps < VANILLA_MAX_STEPS as i32) ==> r == raw_steps as usize,
))]
pub const fn vanilla_step_count(raw_steps: i32) -> usize {
    if raw_steps <= 0 {
        0
    } else if raw_steps >= VANILLA_MAX_STEPS as i32 {
        VANILLA_MAX_STEPS
    } else {
        raw_steps as usize
    }
}

/// Validate a dangly rig's joint count, parent indices (strictly topological/acyclic), and Swing grid dimensions.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (
            nj >= 1 && nj <= DANGLY_MAX_JOINTS
                && parents.len() >= nj
                && (!is_swing || (columns >= 1 && columns <= DANGLY_MAX_COLUMNS
                    && segments >= 1 && segments <= DANGLY_MAX_SEGMENTS
                    && columns * (segments + 1) <= nj))
                && forall|j: int| 0 <= j < nj as int ==> (
                    parents@[j] == -1 || (0 <= parents@[j] && (parents@[j] as int) < j)
                )
        ),
))]
pub fn dangly_validate_topology(
    nj: usize,
    columns: usize,
    segments: usize,
    is_swing: bool,
    parents: &[i32],
) -> bool {
    if nj == 0 || nj > DANGLY_MAX_JOINTS || parents.len() < nj {
        return false;
    }
    if is_swing {
        if columns == 0 || columns > DANGLY_MAX_COLUMNS || segments == 0 || segments > DANGLY_MAX_SEGMENTS {
            return false;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(columns * (segments + 1) <= 28) by(nonlinear_arith)
                requires 1 <= columns <= 4, 1 <= segments <= 6;
        }
        if columns * (segments + 1) > nj {
            return false;
        }
    }
    let mut j: usize = 0;
    while j < nj {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= nj,
                nj <= DANGLY_MAX_JOINTS,
                nj <= parents.len(),
                forall|k: int| 0 <= k < j as int ==> (
                    parents@[k] == -1 || (0 <= parents@[k] && (parents@[k] as int) < k)
                ),
            ]);
            verus_builtin::decreases(nj - j);
        });
        let p = parents[j];
        if p != -1 && (p < 0 || (p as usize) >= j) {
            return false;
        }
        j += 1;
    }
    true
}

/// Checked slice range `[start, end)` into `DanglyColliders.PairFace` for `joint`.
/// Prevents signed overflow or OOB on corrupted `first`/`count` tables.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= r.1 && r.1 <= pairs_len,
))]
pub fn dangly_collider_pair_range(
    joint: usize,
    first: &[i32],
    count: &[i32],
    pairs_len: usize,
) -> (usize, usize) {
    if joint >= first.len() || joint >= count.len() {
        return (0, 0);
    }
    let f = first[joint];
    let c = count[joint];
    if f < 0 || c <= 0 {
        return (0, 0);
    }
    let start = f as usize;
    let cnt = c as usize;
    if start >= pairs_len {
        return (0, 0);
    }
    let avail = pairs_len - start;
    let clamped = if cnt <= avail { cnt } else { avail };
    (start, start + clamped)
}

/// True iff collider face index `f` is valid within `faces` (`<= DANGLY_MAX_FACES`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (f >= 0 && (f as usize) < faces && faces <= DANGLY_MAX_FACES),
))]
pub const fn dangly_collider_face_valid(f: i32, faces: usize) -> bool {
    faces <= DANGLY_MAX_FACES && f >= 0 && (f as usize) < faces
}

/// True iff `DanglyBody` has room for another capsule (`count < DANGLY_MAX_CAPSULES`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> count < DANGLY_MAX_CAPSULES,
))]
pub const fn dangly_body_can_add(count: usize) -> bool {
    count < DANGLY_MAX_CAPSULES
}

/// Compute non-overlapping prefix sums `first_out[j] = sum_{k < j} counts[k]` clamped within `total_cap`.
/// Used by `DanglyGather.Finish` to pack per-joint collider pair runs safely.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(total =>
    requires
        counts@.len() == old(first_out)@.len(),
        counts@.len() <= DANGLY_MAX_JOINTS,
        total_cap <= DANGLY_MAX_PAIRS as u32,
    ensures
        final(first_out)@.len() == counts@.len(),
        total <= total_cap,
        forall|j: int| 0 <= j < counts@.len() ==> final(first_out)@[j] <= total,
))]
pub fn dangly_gather_prefix_sums(
    counts: &[u32],
    first_out: &mut [u32],
    total_cap: u32,
) -> u32 {
    let n = counts.len();
    let mut at: u32 = 0;
    let mut j: usize = 0;
    while j < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= n,
                n == counts@.len(),
                n == first_out@.len(),
                at <= total_cap,
                forall|k: int| 0 <= k < j as int ==> first_out@[k] <= at,
            ]);
            verus_builtin::decreases(n - j);
        });
        first_out[j] = at;
        let c = counts[j];
        let rem = total_cap - at;
        if c <= rem {
            at += c;
        } else {
            at = total_cap;
        }
        j += 1;
    }
    at
}

// ===========================================================================
// SECTION 2: AirArea & AirPlaces (Verus-verified parsers, precedence, epochs)
// ===========================================================================

/// Checked area tile count (`tile_w * tile_h`) guarded against negative dimensions and i32 overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (tile_w <= 0 || tile_h <= 0 || tile_w > AIR_MAX_TILE_DIM || tile_h > AIR_MAX_TILE_DIM) ==> r == 0,
        (tile_w > 0 && tile_h > 0 && tile_w <= AIR_MAX_TILE_DIM && tile_h <= AIR_MAX_TILE_DIM)
            ==> (r == (tile_w as u32) * (tile_h as u32) && r <= (AIR_MAX_TILE_DIM as u32) * (AIR_MAX_TILE_DIM as u32)),
))]
pub fn air_tile_count(tile_w: i32, tile_h: i32) -> u32 {
    if tile_w <= 0 || tile_h <= 0 || tile_w > AIR_MAX_TILE_DIM || tile_h > AIR_MAX_TILE_DIM {
        return 0;
    }
    let w = tile_w as u32;
    let h = tile_h as u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(w <= 1024u32 && h <= 1024u32);
        assert(w * h <= 1024u32 * 1024u32) by(nonlinear_arith)
            requires w <= 1024u32, h <= 1024u32;
    }
    w * h
}

/// Map linear tile index `idx` into `(col, row)` for an area of width `tile_w > 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        tile_w > 0,
    ensures
        r.0 < tile_w,
        r.1 * tile_w + r.0 == idx,
))]
pub fn air_tile_coords(idx: u32, tile_w: u32) -> (u32, u32) {
    let col = idx % tile_w;
    let row = idx / tile_w;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(row * tile_w + col == idx) by(nonlinear_arith)
            requires tile_w > 0u32, col == idx % tile_w, row == idx / tile_w;
    }
    (col, row)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// ASCII case-insensitive equality of `a[start..end]` against an already-lowercase literal byte slice.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    requires
        start <= end,
        end <= a.len(),
    ensures
        eq <==> (end - start == lower_b.len()
            && forall|k: int| 0 <= k < (end - start) as int ==> spec_ascii_lower(a@[start as int + k]) == lower_b@[k]),
))]
fn eq_ascii_lower_range(a: &[u8], start: usize, end: usize, lower_b: &[u8]) -> bool {
    let len = end - start;
    if len != lower_b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == end - start,
                start <= end,
                end <= a.len(),
                len == lower_b.len(),
                forall|k: int| 0 <= k < i as int ==> spec_ascii_lower(a@[start as int + k]) == lower_b@[k],
            ]);
            verus_builtin::decreases(len - i);
        });
        if ascii_lower(a[start + i]) != lower_b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Strip ASCII spaces/tabs/CR/LF from both ends of `s`, returning `(lo, hi)` bounds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= r.1 && r.1 <= s.len(),
))]
fn trim_ascii_bounds(s: &[u8]) -> (usize, usize) {
    let n = s.len();
    let mut lo: usize = 0;
    while lo < n && (s[lo] == b' ' || s[lo] == b'\t' || s[lo] == b'\r' || s[lo] == b'\n') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= n, n == s.len()]);
            verus_builtin::decreases(n - lo);
        });
        lo += 1;
    }
    let mut hi: usize = n;
    while hi > lo && (s[hi - 1] == b' ' || s[hi - 1] == b'\t' || s[hi - 1] == b'\r' || s[hi - 1] == b'\n') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi, hi <= n, n == s.len()]);
            verus_builtin::decreases(hi - lo);
        });
        hi -= 1;
    }
    (lo, hi)
}

/// Match a `.set` terrain tag against `want_lower` (case-insensitive, stripping one optional trailing `+`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        tag.len() == 0 ==> !ok,
))]
pub fn air_terrain_matches(tag: &[u8], want_lower: &[u8]) -> bool {
    let n = tag.len();
    if n == 0 {
        return false;
    }
    let end = if tag[n - 1] == b'+' { n - 1 } else { n };
    eq_ascii_lower_range(tag, 0, end, want_lower)
}

/// Classify a tile corner terrain tag (`trees`/`forest` -> bit 0, `desert` -> bit 1,
/// `swamp`/`marsh`/`bog`/`mire` -> bit 2, `lava` -> bit 3, `water` -> bit 4, `snow` -> bit 5).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bits =>
    ensures
        bits <= 63u8,
))]
pub fn air_classify_corner_tag(tag: &[u8]) -> u8 {
    let mut bits: u8 = 0;
    if air_terrain_matches(tag, b"trees") || air_terrain_matches(tag, b"forest") {
        bits += 1u8;
    }
    if air_terrain_matches(tag, b"desert") {
        bits += 2u8;
    }
    if air_terrain_matches(tag, b"swamp")
        || air_terrain_matches(tag, b"marsh")
        || air_terrain_matches(tag, b"bog")
        || air_terrain_matches(tag, b"mire")
    {
        bits += 4u8;
    }
    if air_terrain_matches(tag, b"lava") {
        bits += 8u8;
    }
    if air_terrain_matches(tag, b"water") {
        bits += 16u8;
    }
    if air_terrain_matches(tag, b"snow") {
        bits += 32u8;
    }
    bits
}

/// True iff an edge terrain tag marks adjacent outdoor water (`stream`, `river`, `dock`, `sandbank`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        tag.len() == 0 ==> !ok,
))]
pub fn air_is_water_edge_tag(tag: &[u8]) -> bool {
    air_terrain_matches(tag, b"stream")
        || air_terrain_matches(tag, b"river")
        || air_terrain_matches(tag, b"dock")
        || air_terrain_matches(tag, b"sandbank")
}

/// Parse an `air.place` / `cx_airplace.2da` place token (ASCII case-insensitive, whitespace trimmed).
/// Returns `0..=9` for concrete `AirPlace`, `AIR_TOKEN_WINTER (10)` for `"winter"`,
/// `AIR_TOKEN_AUTO (11)` for `"auto"`, or `AIR_TOKEN_UNKNOWN (255)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < AIR_PLACE_COUNT || r == AIR_TOKEN_WINTER || r == AIR_TOKEN_AUTO || r == AIR_TOKEN_UNKNOWN,
))]
pub fn air_parse_place_token(raw: &[u8]) -> u8 {
    let (lo, hi) = trim_ascii_bounds(raw);
    if eq_ascii_lower_range(raw, lo, hi, b"none") {
        AIR_PLACE_NONE
    } else if eq_ascii_lower_range(raw, lo, hi, b"crypt") {
        AIR_PLACE_CRYPT
    } else if eq_ascii_lower_range(raw, lo, hi, b"city") {
        AIR_PLACE_CITY
    } else if eq_ascii_lower_range(raw, lo, hi, b"forest") {
        AIR_PLACE_FOREST
    } else if eq_ascii_lower_range(raw, lo, hi, b"meadow") {
        AIR_PLACE_MEADOW
    } else if eq_ascii_lower_range(raw, lo, hi, b"desert") {
        AIR_PLACE_DESERT
    } else if eq_ascii_lower_range(raw, lo, hi, b"frost") {
        AIR_PLACE_FROST
    } else if eq_ascii_lower_range(raw, lo, hi, b"ash") {
        AIR_PLACE_ASH
    } else if eq_ascii_lower_range(raw, lo, hi, b"swamp") {
        AIR_PLACE_SWAMP
    } else if eq_ascii_lower_range(raw, lo, hi, b"coastal") {
        AIR_PLACE_COASTAL
    } else if eq_ascii_lower_range(raw, lo, hi, b"winter") {
        AIR_TOKEN_WINTER
    } else if eq_ascii_lower_range(raw, lo, hi, b"auto") {
        AIR_TOKEN_AUTO
    } else {
        AIR_TOKEN_UNKNOWN
    }
}

/// Stock tileset default place token matching `AirPlaces.Defaults`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < AIR_PLACE_COUNT || r == AIR_TOKEN_WINTER || r == AIR_TOKEN_UNKNOWN,
))]
pub fn air_default_tileset_token(tileset: &[u8]) -> u8 {
    let (lo, hi) = trim_ascii_bounds(tileset);
    if eq_ascii_lower_range(tileset, lo, hi, b"tcn01") || eq_ascii_lower_range(tileset, lo, hi, b"tcm02") {
        AIR_PLACE_CITY
    } else if eq_ascii_lower_range(tileset, lo, hi, b"ttd01") {
        AIR_PLACE_DESERT
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tti01") {
        AIR_PLACE_FROST
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tii01") {
        AIR_PLACE_ASH
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tds01") {
        AIR_PLACE_SWAMP
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tss13") {
        AIR_PLACE_COASTAL
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tin01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tni01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tic01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tni02")
        || eq_ascii_lower_range(tileset, lo, hi, b"twc03")
        || eq_ascii_lower_range(tileset, lo, hi, b"tsw01")
        || eq_ascii_lower_range(tileset, lo, hi, b"dag01")
    {
        AIR_PLACE_NONE
    } else if eq_ascii_lower_range(tileset, lo, hi, b"trs02") {
        AIR_TOKEN_WINTER
    } else {
        AIR_TOKEN_UNKNOWN
    }
}

/// True iff `tileset` is one of the 8 stock subterranean/crypt/cave tilesets (`AirPlaces.CryptTilesets`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        tileset.len() == 0 ==> !ok,
))]
pub fn air_is_crypt_tileset(tileset: &[u8]) -> bool {
    let (lo, hi) = trim_ascii_bounds(tileset);
    if lo == hi {
        return false;
    }
    eq_ascii_lower_range(tileset, lo, hi, b"tdc01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tde01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdm01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdr01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdt01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdb01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdi01")
        || eq_ascii_lower_range(tileset, lo, hi, b"ttu01")
}

/// True iff ARE flags represent an indoor area (`FlagInterior | FlagUnderground`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_air_is_indoor(flags),
))]
pub const fn air_is_indoor(flags: u32) -> bool {
    (flags & (FLAG_INTERIOR | FLAG_UNDERGROUND)) != 0
}

/// True iff ARE flags classify as cave rock (`SoundScene.Material(flags) == SoundScene.CaveRock`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_air_is_cave(flags),
))]
pub const fn air_is_cave(flags: u32) -> bool {
    (flags & FLAG_NATURAL) != 0 && (flags & (FLAG_INTERIOR | FLAG_UNDERGROUND)) != 0
}

/// Resolve the place inferred solely from an area's terrain features (`AirPlaces.Featured`).
/// Uses overflow-free half-threshold test `k >= total - k` instead of `k * 2 >= total`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(place =>
    ensures
        place < AIR_PLACE_COUNT,
        summary.has_lava != 0 ==> place == AIR_PLACE_ASH,
        (summary.has_lava == 0 && spec_air_is_indoor(flags))
            ==> (place == AIR_PLACE_CRYPT || place == AIR_PLACE_NONE),
        (summary.has_lava == 0 && !spec_air_is_indoor(flags) && summary.tile_count == 0)
            ==> place == AIR_PLACE_MEADOW,
))]
pub fn air_resolve_featured(
    flags: u32,
    is_crypt_tileset: bool,
    summary: &AirTileSummary,
) -> u8 {
    if summary.has_lava != 0 {
        return AIR_PLACE_ASH;
    }
    if air_is_indoor(flags) {
        let underground_or_natural = (flags & (FLAG_UNDERGROUND | FLAG_NATURAL)) != 0;
        return if underground_or_natural || is_crypt_tileset {
            AIR_PLACE_CRYPT
        } else {
            AIR_PLACE_NONE
        };
    }
    let count = summary.tile_count;
    if count == 0 {
        return AIR_PLACE_MEADOW;
    }
    if summary.tree_tiles >= count || summary.tree_tiles >= count - summary.tree_tiles {
        return AIR_PLACE_FOREST;
    }
    if summary.desert_tiles >= count || summary.desert_tiles >= count - summary.desert_tiles {
        return AIR_PLACE_DESERT;
    }
    if summary.swamp_tiles >= count || summary.swamp_tiles >= count - summary.swamp_tiles {
        return AIR_PLACE_SWAMP;
    }
    AIR_PLACE_MEADOW
}

/// Resolve an area's complete `AirLook` with strict precedence:
/// `held_token (if enforced & concrete) > table_token (if concrete) > featured`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.place < AIR_PLACE_COUNT,
        r.winter <= 1u8,
        r.water <= 1u8,
        r.cave <= 1u8,
        (held_enforced && held_token < AIR_PLACE_COUNT) ==> r.place == held_token,
        (!(held_enforced && held_token < AIR_PLACE_COUNT) && table_token < AIR_PLACE_COUNT)
            ==> r.place == table_token,
        (table_token == AIR_TOKEN_WINTER || summary.has_snow != 0) <==> r.winter == 1u8,
        (!spec_air_is_indoor(flags) && (summary.has_water_corner != 0 || summary.has_water_edge != 0))
            <==> r.water == 1u8,
        spec_air_is_cave(flags) <==> r.cave == 1u8,
))]
pub fn air_resolve_look(
    flags: u32,
    is_crypt_tileset: bool,
    held_enforced: bool,
    held_token: u8,
    table_token: u8,
    summary: &AirTileSummary,
) -> AirLookResult {
    let indoor = air_is_indoor(flags);
    let cave = if air_is_cave(flags) { 1u8 } else { 0u8 };
    let water = if !indoor && (summary.has_water_corner != 0 || summary.has_water_edge != 0) {
        1u8
    } else {
        0u8
    };
    let winter = if table_token == AIR_TOKEN_WINTER || summary.has_snow != 0 {
        1u8
    } else {
        0u8
    };
    let place = if held_enforced && held_token < AIR_PLACE_COUNT {
        held_token
    } else if table_token < AIR_PLACE_COUNT {
        table_token
    } else {
        air_resolve_featured(flags, is_crypt_tileset, summary)
    };
    AirLookResult {
        place,
        winter,
        water,
        cave,
    }
}

/// Parse `cx.air.quality` variable value (`low`, `medium`, `high`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == AIR_QUALITY_LOW
            || r == AIR_QUALITY_MEDIUM
            || r == AIR_QUALITY_HIGH
            || r == AIR_QUALITY_INVALID,
))]
pub fn air_parse_cx_quality(raw: &[u8]) -> u8 {
    let (lo, hi) = trim_ascii_bounds(raw);
    if eq_ascii_lower_range(raw, lo, hi, b"low") {
        AIR_QUALITY_LOW
    } else if eq_ascii_lower_range(raw, lo, hi, b"medium") {
        AIR_QUALITY_MEDIUM
    } else if eq_ascii_lower_range(raw, lo, hi, b"high") {
        AIR_QUALITY_HIGH
    } else {
        AIR_QUALITY_INVALID
    }
}

/// Parse a `cx.air.*` boolean variable (`1`/`true`/`on`/`yes` -> `1`, `0`/`false`/`off`/`no` -> `0`, else `255`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0u8 || r == 1u8 || r == 255u8,
))]
pub fn air_parse_cx_bool(raw: &[u8]) -> u8 {
    let (lo, hi) = trim_ascii_bounds(raw);
    if eq_ascii_lower_range(raw, lo, hi, b"1")
        || eq_ascii_lower_range(raw, lo, hi, b"true")
        || eq_ascii_lower_range(raw, lo, hi, b"on")
        || eq_ascii_lower_range(raw, lo, hi, b"yes")
    {
        1
    } else if eq_ascii_lower_range(raw, lo, hi, b"0")
        || eq_ascii_lower_range(raw, lo, hi, b"false")
        || eq_ascii_lower_range(raw, lo, hi, b"off")
        || eq_ascii_lower_range(raw, lo, hi, b"no")
    {
        0
    } else {
        255
    }
}

/// Construct a fresh `AirAreaEpochState` starting at epoch `1` (`has_loaded == 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(st =>
    ensures
        st.epoch == 1u64,
        st.has_loaded == 0u8,
        st.table_ready == 0u8,
        st.flags == 0u32,
        st.tile_count == 0u32,
        st.trunk_count == 0u32,
))]
pub const fn air_epoch_state_new() -> AirAreaEpochState {
    AirAreaEpochState {
        epoch: 1,
        has_loaded: 0,
        table_ready: 0,
        _pad: [0; 2],
        flags: 0,
        tile_count: 0,
        trunk_count: 0,
    }
}

/// Transition `AirAreaEpochState` on area enter: advances epoch strictly (below `u64::MAX`),
/// sets `has_loaded = 1`, and records the new area's metadata.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ep =>
    requires
        old(st).epoch > 0u64,
        old(st).epoch < u64::MAX,
    ensures
        final(st).epoch == old(st).epoch + 1u64,
        final(st).has_loaded == 1u8,
        final(st).table_ready == old(st).table_ready,
        final(st).flags == flags,
        final(st).tile_count == tile_count,
        final(st).trunk_count == trunk_count,
        ep == final(st).epoch,
))]
pub fn air_epoch_enter(
    st: &mut AirAreaEpochState,
    flags: u32,
    tile_count: u32,
    trunk_count: u32,
) -> u64 {
    st.epoch += 1;
    st.has_loaded = 1;
    st.flags = flags;
    st.tile_count = tile_count;
    st.trunk_count = trunk_count;
    st.epoch
}

/// Reset `AirAreaEpochState` on area edge/leave: clears per-area fields and advances epoch.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ep =>
    requires
        old(st).epoch > 0u64,
        old(st).epoch < u64::MAX,
    ensures
        final(st).epoch == old(st).epoch + 1u64,
        final(st).has_loaded == 0u8,
        final(st).flags == 0u32,
        final(st).tile_count == 0u32,
        final(st).trunk_count == 0u32,
        ep == final(st).epoch,
))]
pub fn air_epoch_reset(st: &mut AirAreaEpochState) -> u64 {
    st.epoch += 1;
    st.has_loaded = 0;
    st.flags = 0;
    st.tile_count = 0;
    st.trunk_count = 0;
    st.epoch
}

// ===========================================================================
// SECTION 3: GroundMist (Verus-verified grid indexing, dirty bounds, capacities)
// ===========================================================================

/// Construct an empty `MistBox` (`[256..-1, 256..-1]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        spec_mist_box_empty(b),
        spec_mist_box_valid(b),
))]
pub const fn mist_empty_box() -> MistBox {
    MistBox {
        x0: MIST_SIDE,
        x1: -1,
        y0: MIST_SIDE,
        y1: -1,
    }
}

/// True iff `b` covers no cells (`x0 > x1 || y0 > y1`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_mist_box_empty(*b),
))]
pub const fn mist_box_is_empty(b: &MistBox) -> bool {
    b.x0 > b.x1 || b.y0 > b.y1
}

/// Clamp raw `i64` grid bounds against `clip` and `[0, MIST_SIDE - 1]`, guaranteeing a valid `MistBox`.
/// Eliminates all signed 32-bit overflow bugs in `GroundMist.Place`/`HasFloorInDisc`/`Step`/`Raster`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_mist_box_valid(*clip),
    ensures
        spec_mist_box_valid(r),
        spec_mist_box_empty(*clip) ==> spec_mist_box_empty(r),
        !spec_mist_box_empty(r) ==> (
            r.x0 >= clip.x0 && r.x1 <= clip.x1 && r.y0 >= clip.y0 && r.y1 <= clip.y1
        ),
))]
pub const fn mist_box_clamp(x0: i64, x1: i64, y0: i64, y1: i64, clip: &MistBox) -> MistBox {
    if clip.x0 > clip.x1 || clip.y0 > clip.y1 || x0 > x1 || y0 > y1 {
        return mist_empty_box();
    }
    let cx0 = clip.x0 as i64;
    let cx1 = clip.x1 as i64;
    let cy0 = clip.y0 as i64;
    let cy1 = clip.y1 as i64;
    let nx0 = if x0 > cx0 { x0 } else { cx0 };
    let nx1 = if x1 < cx1 { x1 } else { cx1 };
    let ny0 = if y0 > cy0 { y0 } else { cy0 };
    let ny1 = if y1 < cy1 { y1 } else { cy1 };
    if nx0 > nx1 || ny0 > ny1 {
        mist_empty_box()
    } else {
        MistBox {
            x0: nx0 as i32,
            x1: nx1 as i32,
            y0: ny0 as i32,
            y1: ny1 as i32,
        }
    }
}

/// Expand valid `dst` to include valid `add`, preserving the `spec_mist_box_valid` invariant.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        spec_mist_box_valid(*old(dst)),
        spec_mist_box_valid(*add),
    ensures
        spec_mist_box_valid(*final(dst)),
        spec_mist_box_empty(*add) ==> *final(dst) == *old(dst),
        (!spec_mist_box_empty(*add) && spec_mist_box_empty(*old(dst))) ==> *final(dst) == *add,
        (!spec_mist_box_empty(*add) && !spec_mist_box_empty(*old(dst))) ==> (
            !spec_mist_box_empty(*final(dst))
                && final(dst).x0 <= old(dst).x0 && final(dst).x0 <= add.x0
                && final(dst).x1 >= old(dst).x1 && final(dst).x1 >= add.x1
                && final(dst).y0 <= old(dst).y0 && final(dst).y0 <= add.y0
                && final(dst).y1 >= old(dst).y1 && final(dst).y1 >= add.y1
        ),
))]
pub fn mist_box_expand(dst: &mut MistBox, add: &MistBox) {
    if add.x0 > add.x1 || add.y0 > add.y1 {
        return;
    }
    if dst.x0 > dst.x1 || dst.y0 > dst.y1 {
        *dst = *add;
        return;
    }
    if add.x0 < dst.x0 {
        dst.x0 = add.x0;
    }
    if add.x1 > dst.x1 {
        dst.x1 = add.x1;
    }
    if add.y0 < dst.y0 {
        dst.y0 = add.y0;
    }
    if add.y1 > dst.y1 {
        dst.y1 = add.y1;
    }
}

/// Map floored world coordinates `(wx, wy)` relative to field corner `(ox, oy)` into a checked
/// column coordinate and linear index (`0..65536`). Overflow-free for all `i64` inputs.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0u8 || r.valid == 1u8,
        r.valid == 0u8 ==> r.index == -1,
        r.valid == 1u8 ==> (
            0 <= r.x && r.x < MIST_SIDE
                && 0 <= r.y && r.y < MIST_SIDE
                && r.index == r.y * MIST_SIDE + r.x
                && 0 <= r.index && (r.index as usize) < MIST_CELLS
        ),
))]
pub const fn mist_cell_index(wx: i64, wy: i64, ox: i32, oy: i32) -> MistCellCoord {
    let ox64 = ox as i64;
    let oy64 = oy as i64;
    if wx < ox64 || wy < oy64 {
        return MistCellCoord {
            valid: 0,
            _pad: [0; 3],
            x: 0,
            y: 0,
            index: -1,
        };
    }
    // Since wx >= ox64 and ox64 >= i32::MIN, check upper bound before subtraction to avoid i64 overflow.
    if wx > ox64 + (MIST_SIDE as i64 - 1) || wy > oy64 + (MIST_SIDE as i64 - 1) {
        return MistCellCoord {
            valid: 0,
            _pad: [0; 3],
            x: 0,
            y: 0,
            index: -1,
        };
    }
    let lx = (wx - ox64) as i32;
    let ly = (wy - oy64) as i32;
    MistCellCoord {
        valid: 1,
        _pad: [0; 3],
        x: lx,
        y: ly,
        index: ly * MIST_SIDE + lx,
    }
}

/// Checked half-metre fine-grid cell index (`0..262144`), or `-1` when outside `[0, 512)^2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        idx == -1 || (0 <= idx && (idx as usize) < MIST_FINE_CELLS),
        (0 <= fx && fx < MIST_FINE_SIDE as i64 && 0 <= fy && fy < MIST_FINE_SIDE as i64)
            <==> idx >= 0,
))]
pub const fn mist_fine_index(fx: i64, fy: i64) -> i32 {
    if fx < 0 || fx >= MIST_FINE_SIDE as i64 || fy < 0 || fy >= MIST_FINE_SIDE as i64 {
        -1
    } else {
        (fy as i32) * MIST_FINE_SIDE + (fx as i32)
    }
}

/// Checked source cell index when shifting the mist field by `(dx, dy)` in `GroundMist.Follow`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        x < MIST_SIDE_USIZE,
        y < MIST_SIDE_USIZE,
    ensures
        idx == -1 || (0 <= idx && (idx as usize) < MIST_CELLS),
))]
pub const fn mist_shift_source_index(x: usize, y: usize, dx: i64, dy: i64) -> i32 {
    let x64 = x as i64;
    let y64 = y as i64;
    if dx < -x64 || dx > (MIST_SIDE as i64 - 1) - x64 {
        return -1;
    }
    if dy < -y64 || dy > (MIST_SIDE as i64 - 1) - y64 {
        return -1;
    }
    let px = (x64 + dx) as i32;
    let py = (y64 + dy) as i32;
    py * MIST_SIDE + px
}

/// True iff the mist emitter source budget has room (`current < MIST_MAX_SOURCES`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> current < MIST_MAX_SOURCES,
))]
pub const fn mist_can_add_source(current: usize) -> bool {
    current < MIST_MAX_SOURCES
}

/// Overflow-safe visual-triangle world-span guard (`GroundMist.BakeVisualTri`).
/// Fixes signed 32-bit `wx1 - wx0` overflow when a malformed/sky mesh spans extreme coordinates.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (wx0 <= wx1 && wy0 <= wy1
            && wx0 >= i32::MIN as i64 && wx1 <= i32::MAX as i64
            && wy0 >= i32::MIN as i64 && wy1 <= i32::MAX as i64
            && (wx1 - wx0) <= MIST_VIS_MAX_TRI_SPAN
            && (wy1 - wy0) <= MIST_VIS_MAX_TRI_SPAN),
))]
pub const fn mist_vis_tri_span_ok(wx0: i64, wx1: i64, wy0: i64, wy1: i64) -> bool {
    if wx0 > wx1 || wy0 > wy1 {
        return false;
    }
    if wx0 < i32::MIN as i64 || wx1 > i32::MAX as i64 || wy0 < i32::MIN as i64 || wy1 > i32::MAX as i64 {
        return false;
    }
    (wx1 - wx0) <= MIST_VIS_MAX_TRI_SPAN && (wy1 - wy0) <= MIST_VIS_MAX_TRI_SPAN
}

/// Pack world cell `(wx, wy)` into its 16x16 m visual chunk key and local index (`0..256`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.local_index < 256u32,
))]
pub fn mist_vis_chunk_addr(wx: i32, wy: i32) -> MistVisChunkAddr {
    let cx = wx >> 4;
    let cy = wy >> 4;
    let lx_raw = wx & 15;
    let ly_raw = wy & 15;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= lx_raw && lx_raw < 16) by(bit_vector)
            requires lx_raw == (wx & 15i32);
        assert(0 <= ly_raw && ly_raw < 16) by(bit_vector)
            requires ly_raw == (wy & 15i32);
    }
    let lx = lx_raw as u32;
    let ly = ly_raw as u32;
    let local_index = ly * 16 + lx;
    let key = (((cx as u32 as u64) << 32) | (cy as u32 as u64)) as i64;
    MistVisChunkAddr {
        key,
        local_index,
        _pad: 0,
    }
}

/// Clamp `GroundMist.Air` substep count into `1..=MIST_AIR_MAX_SUBSTEPS (200)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= MIST_AIR_MAX_SUBSTEPS,
        raw_steps <= 1 ==> r == 1,
        raw_steps >= MIST_AIR_MAX_SUBSTEPS as i32 ==> r == MIST_AIR_MAX_SUBSTEPS,
))]
pub const fn mist_air_substeps(raw_steps: i32) -> usize {
    if raw_steps <= 1 {
        1
    } else if raw_steps >= MIST_AIR_MAX_SUBSTEPS as i32 {
        MIST_AIR_MAX_SUBSTEPS
    } else {
        raw_steps as usize
    }
}

/// Advance a BFS mark stamp safely without overflowing `i32::MAX`.
/// Returns `(next_stamp, need_clear_marks)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r.0 && r.0 < i32::MAX,
        (stamp <= 0 || stamp >= i32::MAX - 1) ==> (r.0 == 1 && r.1),
        (stamp > 0 && stamp < i32::MAX - 1) ==> (r.0 == stamp + 1 && !r.1),
))]
pub const fn mist_next_stamp(stamp: i32) -> (i32, bool) {
    if stamp <= 0 || stamp >= i32::MAX - 1 {
        (1, true)
    } else {
        (stamp + 1, false)
    }
}

// ===========================================================================
// SECTION 4: Anim & Behavior (Verus-verified binary search, morph frames, hierarchy)
// ===========================================================================

/// Verus-verified lower-bound binary search over a sorted `i64` key array.
/// Returns the smallest index `idx` in `0..=keys.len()` with `keys[idx] >= target`
/// (or `keys.len()` if all keys are `< target`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        spec_sorted_i64(keys@),
    ensures
        idx <= keys.len(),
        forall|k: int| 0 <= k < idx as int ==> keys@[k] < target,
        idx < keys.len() ==> keys@[idx as int] >= target,
))]
pub fn anim_lower_bound_i64(keys: &[i64], target: i64) -> usize {
    let n = keys.len();
    let mut lo: usize = 0;
    let mut hi: usize = n;
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi,
                hi <= n,
                n == keys.len(),
                spec_sorted_i64(keys@),
                forall|k: int| 0 <= k < lo as int ==> keys@[k] < target,
                forall|k: int| hi as int <= k < n as int ==> keys@[k] >= target,
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        if keys[mid] < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Verus-verified `AnimHierarchy.Frames`: shared morph-frame selection for position (`vf`) and UV (`tf`) pools.
/// Fixes negative `vf`/`tf` and `tf == 0` underflow (`uvFrame = -1` in C#) while matching every
/// engine parity row in `AnimMathCheck.MorphFrames`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.lerp_pos <= 1u8,
        r.lerp_uv <= 1u8,
        vf > 0 ==> (0 <= r.pos_frame && r.pos_frame < vf),
        vf > 0 ==> ((r.lerp_pos == 1u8) <==> (frame >= 0 && frame < vf - 1)),
        vf <= 0 ==> (r.pos_frame == frame && r.lerp_pos == 0u8),
        tf > 0 ==> (0 <= r.uv_frame && r.uv_frame < tf),
        tf > 0 ==> (r.lerp_uv == 1u8 ==> r.uv_frame + 1 < tf),
        tf <= 0 ==> (r.uv_frame == 0 && r.lerp_uv == 0u8),
))]
pub const fn anim_morph_frames(frame: i32, vf: i32, tf: i32) -> MorphFrameResult {
    let mut pos_frame = frame;
    let mut lerp_pos: u8 = 0;
    if vf > 0 {
        if pos_frame < 0 {
            pos_frame = 0;
        } else if pos_frame < vf - 1 {
            lerp_pos = 1;
        } else if pos_frame >= vf {
            pos_frame = vf - 1;
        }
    }
    if tf <= 0 {
        return MorphFrameResult {
            pos_frame,
            uv_frame: 0,
            lerp_pos,
            lerp_uv: 0,
            _pad: [0; 2],
        };
    }
    let uf = if pos_frame < 0 { 0 } else { pos_frame };
    let lerp_uv: u8 = if pos_frame >= 0 && uf < tf - 1 { 1 } else { 0 };
    let uv_frame = if lerp_uv != 0 {
        uf
    } else if uf < tf - 1 {
        uf
    } else {
        tf - 1
    };
    MorphFrameResult {
        pos_frame,
        uv_frame,
        lerp_pos,
        lerp_uv,
        _pad: [0; 2],
    }
}

/// Verus-verified cycle-free bounded parent-chain walker (`AuthoredDown` / node hierarchies).
/// Visits at most `min(parents.len(), max_hops)` nodes, guaranteeing termination even on cyclic graphs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        parents.len() <= u32::MAX as usize,
        max_hops <= u32::MAX as usize,
    ensures
        (r.hops as usize) <= parents.len(),
        (r.hops as usize) <= max_hops,
        r.reached_root <= 1u8,
        r.cyclic_or_oob <= 1u8,
        !(r.reached_root == 1u8 && r.cyclic_or_oob == 1u8),
))]
pub fn anim_walk_parent_chain(parents: &[i32], start: i32, max_hops: usize) -> ParentChainWalk {
    let n = parents.len();
    let limit = if max_hops < n { max_hops } else { n };
    if start < 0 {
        return ParentChainWalk {
            hops: 0,
            reached_root: 1,
            cyclic_or_oob: 0,
            _pad: [0; 2],
        };
    }
    let mut cur = start;
    let mut hops: usize = 0;
    while hops < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                hops <= limit,
                limit <= n,
                limit <= max_hops,
                n == parents.len(),
                n <= u32::MAX as usize,
                cur >= 0,
            ]);
            verus_builtin::decreases(limit - hops);
        });
        let idx = cur as usize;
        if idx >= n {
            return ParentChainWalk {
                hops: hops as u32,
                reached_root: 0,
                cyclic_or_oob: 1,
                _pad: [0; 2],
            };
        }
        let next = parents[idx];
        hops += 1;
        if next < 0 {
            return ParentChainWalk {
                hops: hops as u32,
                reached_root: 1,
                cyclic_or_oob: 0,
                _pad: [0; 2],
            };
        }
        cur = next;
    }
    ParentChainWalk {
        hops: hops as u32,
        reached_root: 0,
        cyclic_or_oob: 1,
        _pad: [0; 2],
    }
}

/// Ensure a subwindow viewport span in pixels never collapses below `1` (`BehaviorSolvers.ViewportSpan`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        rounded >= 1 ==> r == rounded,
        rounded < 1 ==> r == 1,
))]
pub const fn behavior_viewport_span_clamp(rounded: i32) -> i32 {
    if rounded >= 1 { rounded } else { 1 }
}

// ===========================================================================
// SECTION 5: Pure `#![no_std]` Float Math & Simulation Kernels (External to Verus)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn sqrt_f64(x: f64) -> f64 {
    if !(x > 0.0) || !x.is_finite() {
        return if x == 0.0 { 0.0 } else if x.is_infinite() && x > 0.0 { x } else { f64::NAN };
    }
    let mut g = sqrt_f32(x as f32) as f64;
    if !(g > 0.0) || !g.is_finite() {
        g = f64::from_bits((x.to_bits() >> 1) + (0x3ff0_0000_0000_0000u64 >> 1));
    }
    let mut i = 0;
    while i < 6 {
        g = 0.5 * (g + x / g);
        i += 1;
    }
    g
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_finite(v: Vec3F) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_zero() -> Vec3F {
    Vec3F { x: 0.0, y: 0.0, z: 0.0 }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_add(a: Vec3F, b: Vec3F) -> Vec3F {
    Vec3F { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_sub(a: Vec3F, b: Vec3F) -> Vec3F {
    Vec3F { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_scale(a: Vec3F, s: f32) -> Vec3F {
    Vec3F { x: a.x * s, y: a.y * s, z: a.z * s }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_dot(a: Vec3F, b: Vec3F) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_cross(a: Vec3F, b: Vec3F) -> Vec3F {
    Vec3F {
        x: a.y * b.z - a.z * b.y,
        y: a.z * b.x - a.x * b.z,
        z: a.x * b.y - a.y * b.x,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_len_sq(a: Vec3F) -> f32 {
    v3_dot(a, a)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_len(a: Vec3F) -> f32 {
    sqrt_f32(v3_len_sq(a))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_lerp(a: Vec3F, b: Vec3F, t: f32) -> Vec3F {
    Vec3F {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
        z: a.z + (b.z - a.z) * t,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_id() -> QuatXyzw {
    QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_conj(q: QuatXyzw) -> QuatXyzw {
    QuatXyzw { x: -q.x, y: -q.y, z: -q.z, w: q.w }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_mul(a: QuatXyzw, b: QuatXyzw) -> QuatXyzw {
    // Matches System.Numerics.Quaternion operator*
    let q1x = a.x;
    let q1y = a.y;
    let q1z = a.z;
    let q1w = a.w;
    let q2x = b.x;
    let q2y = b.y;
    let q2z = b.z;
    let q2w = b.w;
    QuatXyzw {
        x: q2x * q1w + q1x * q2w + (q1y * q2z - q1z * q2y),
        y: q2y * q1w + q1y * q2w + (q1z * q2x - q1x * q2z),
        z: q2z * q1w + q1z * q2w + (q1x * q2y - q1y * q2x),
        w: q1w * q2w - (q1x * q2x + q1y * q2y + q1z * q2z),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_transform(v: Vec3F, q: QuatXyzw) -> Vec3F {
    let x2 = q.x + q.x;
    let y2 = q.y + q.y;
    let z2 = q.z + q.z;
    let wx2 = q.w * x2;
    let wy2 = q.w * y2;
    let wz2 = q.w * z2;
    let xx2 = q.x * x2;
    let xy2 = q.x * y2;
    let xz2 = q.x * z2;
    let yy2 = q.y * y2;
    let yz2 = q.y * z2;
    let zz2 = q.z * z2;
    Vec3F {
        x: v.x * (1.0 - yy2 - zz2) + v.y * (xy2 - wz2) + v.z * (xz2 + wy2),
        y: v.x * (xy2 + wz2) + v.y * (1.0 - xx2 - zz2) + v.z * (yz2 - wx2),
        z: v.x * (xz2 - wy2) + v.y * (yz2 + wx2) + v.z * (1.0 - xx2 - yy2),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_slerp(a: QuatXyzw, b: QuatXyzw, t: f32) -> QuatXyzw {
    let mut cos_omega = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
    let mut flip = false;
    if cos_omega < 0.0 {
        flip = true;
        cos_omega = -cos_omega;
    }
    let (s1, mut s2) = if cos_omega > 1.0 - 1e-6 {
        (1.0 - t, t)
    } else {
        let omega = acos_f32(clamp_f32(cos_omega, -1.0, 1.0));
        let inv_sin = 1.0 / sin_f32(omega);
        (sin_f32((1.0 - t) * omega) * inv_sin, sin_f32(t * omega) * inv_sin)
    };
    if flip {
        s2 = -s2;
    }
    QuatXyzw {
        x: s1 * a.x + s2 * b.x,
        y: s1 * a.y + s2 * b.y,
        z: s1 * a.z + s2 * b.z,
        w: s1 * a.w + s2 * b.w,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_from_axis_angle(axis: Vec3F, angle: f32) -> QuatXyzw {
    let half = angle * 0.5;
    let s = sin_f32(half);
    let c = cos_f32(half);
    QuatXyzw {
        x: axis.x * s,
        y: axis.y * s,
        z: axis.z * s,
        w: c,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_identity() -> Mat4F {
    Mat4F {
        m: [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_translation(t: Vec3F) -> Mat4F {
    Mat4F {
        m: [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            t.x, t.y, t.z, 1.0,
        ],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_from_quat(q: QuatXyzw) -> Mat4F {
    let xx = q.x * q.x;
    let yy = q.y * q.y;
    let zz = q.z * q.z;
    let xy = q.x * q.y;
    let wz = q.z * q.w;
    let xz = q.z * q.x;
    let wy = q.y * q.w;
    let yz = q.y * q.z;
    let wx = q.x * q.w;
    Mat4F {
        m: [
            1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz),       2.0 * (xz - wy),       0.0,
            2.0 * (xy - wz),       1.0 - 2.0 * (zz + xx), 2.0 * (yz + wx),       0.0,
            2.0 * (xz + wy),       2.0 * (yz - wx),       1.0 - 2.0 * (yy + xx), 0.0,
            0.0,                   0.0,                   0.0,                   1.0,
        ],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_mul(a: &Mat4F, b: &Mat4F) -> Mat4F {
    let mut out = [0.0f32; 16];
    let mut r = 0;
    while r < 4 {
        let mut c = 0;
        while c < 4 {
            out[r * 4 + c] = a.m[r * 4] * b.m[c]
                + a.m[r * 4 + 1] * b.m[4 + c]
                + a.m[r * 4 + 2] * b.m[8 + c]
                + a.m[r * 4 + 3] * b.m[12 + c];
            c += 1;
        }
        r += 1;
    }
    Mat4F { m: out }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_transpose(a: &Mat4F) -> Mat4F {
    Mat4F {
        m: [
            a.m[0], a.m[4], a.m[8],  a.m[12],
            a.m[1], a.m[5], a.m[9],  a.m[13],
            a.m[2], a.m[6], a.m[10], a.m[14],
            a.m[3], a.m[7], a.m[11], a.m[15],
        ],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_transform_point(v: Vec3F, m: &Mat4F) -> Vec3F {
    Vec3F {
        x: v.x * m.m[0] + v.y * m.m[4] + v.z * m.m[8] + m.m[12],
        y: v.x * m.m[1] + v.y * m.m[5] + v.z * m.m[9] + m.m[13],
        z: v.x * m.m[2] + v.y * m.m[6] + v.z * m.m[10] + m.m[14],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_transform_normal(v: Vec3F, m: &Mat4F) -> Vec3F {
    Vec3F {
        x: v.x * m.m[0] + v.y * m.m[4] + v.z * m.m[8],
        y: v.x * m.m[1] + v.y * m.m[5] + v.z * m.m[9],
        z: v.x * m.m[2] + v.y * m.m[6] + v.z * m.m[10],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn mat4_invert(m: &Mat4F) -> Option<Mat4F> {
    let a = m.m[0] as f64;  let b = m.m[1] as f64;  let c = m.m[2] as f64;  let d = m.m[3] as f64;
    let e = m.m[4] as f64;  let f = m.m[5] as f64;  let g = m.m[6] as f64;  let h = m.m[7] as f64;
    let i = m.m[8] as f64;  let j = m.m[9] as f64;  let k = m.m[10] as f64; let l = m.m[11] as f64;
    let mm = m.m[12] as f64; let n = m.m[13] as f64; let o = m.m[14] as f64; let p = m.m[15] as f64;

    let kp_lo = k * p - l * o;
    let jp_ln = j * p - l * n;
    let jo_kn = j * o - k * n;
    let ip_lm = i * p - l * mm;
    let io_km = i * o - k * mm;
    let in_jm = i * n - j * mm;

    let a11 = f * kp_lo - g * jp_ln + h * jo_kn;
    let a12 = -(e * kp_lo - g * ip_lm + h * io_km);
    let a13 = e * jp_ln - f * ip_lm + h * in_jm;
    let a14 = -(e * jo_kn - f * io_km + g * in_jm);

    let det = a * a11 + b * a12 + c * a13 + d * a14;
    if !det.is_finite() || det == 0.0 || (if det < 0.0 { -det } else { det }) < 1e-30 {
        return None;
    }
    let inv_det = 1.0 / det;

    let gp_ho = g * p - h * o;
    let fp_hn = f * p - h * n;
    let fo_gn = f * o - g * n;
    let ep_hm = e * p - h * mm;
    let eo_gm = e * o - g * mm;
    let en_fm = e * n - f * mm;

    let gl_hk = g * l - h * k;
    let fl_hj = f * l - h * j;
    let fk_gj = f * k - g * j;
    let el_hi = e * l - h * i;
    let ek_gi = e * k - g * i;
    let ej_fi = e * j - f * i;

    let out = [
        (a11 * inv_det) as f32,
        (-(b * kp_lo - c * jp_ln + d * jo_kn) * inv_det) as f32,
        ((b * gp_ho - c * fp_hn + d * fo_gn) * inv_det) as f32,
        (-(b * gl_hk - c * fl_hj + d * fk_gj) * inv_det) as f32,
        (a12 * inv_det) as f32,
        ((a * kp_lo - c * ip_lm + d * io_km) * inv_det) as f32,
        (-(a * gp_ho - c * ep_hm + d * eo_gm) * inv_det) as f32,
        ((a * gl_hk - c * el_hi + d * ek_gi) * inv_det) as f32,
        (a13 * inv_det) as f32,
        (-(a * jp_ln - b * ip_lm + d * in_jm) * inv_det) as f32,
        ((a * fp_hn - b * ep_hm + d * en_fm) * inv_det) as f32,
        (-(a * fl_hj - b * el_hi + d * ej_fi) * inv_det) as f32,
        (a14 * inv_det) as f32,
        ((a * jo_kn - b * io_km + c * in_jm) * inv_det) as f32,
        (-(a * fo_gn - b * eo_gm + c * en_fm) * inv_det) as f32,
        ((a * fk_gj - b * ek_gi + c * ej_fi) * inv_det) as f32,
    ];
    for &v in &out {
        if !v.is_finite() {
            return None;
        }
    }
    Some(Mat4F { m: out })
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn quat_from_rotation_matrix(m: &Mat4F) -> QuatXyzw {
    let trace = m.m[0] + m.m[5] + m.m[10];
    if trace > 0.0 {
        let s = sqrt_f32(trace + 1.0);
        let inv = 0.5 / s;
        QuatXyzw {
            x: (m.m[6] - m.m[9]) * inv,
            y: (m.m[8] - m.m[2]) * inv,
            z: (m.m[1] - m.m[4]) * inv,
            w: s * 0.5,
        }
    } else if m.m[0] >= m.m[5] && m.m[0] >= m.m[10] {
        let s = sqrt_f32(max_f32(0.0, 1.0 + m.m[0] - m.m[5] - m.m[10]));
        if !(s > DANGLY_TINY) {
            return qxyzw_id();
        }
        let inv = 0.5 / s;
        QuatXyzw {
            x: 0.5 * s,
            y: (m.m[1] + m.m[4]) * inv,
            z: (m.m[2] + m.m[8]) * inv,
            w: (m.m[6] - m.m[9]) * inv,
        }
    } else if m.m[5] > m.m[10] {
        let s = sqrt_f32(max_f32(0.0, 1.0 + m.m[5] - m.m[0] - m.m[10]));
        if !(s > DANGLY_TINY) {
            return qxyzw_id();
        }
        let inv = 0.5 / s;
        QuatXyzw {
            x: (m.m[4] + m.m[1]) * inv,
            y: 0.5 * s,
            z: (m.m[9] + m.m[6]) * inv,
            w: (m.m[8] - m.m[2]) * inv,
        }
    } else {
        let s = sqrt_f32(max_f32(0.0, 1.0 + m.m[10] - m.m[0] - m.m[5]));
        if !(s > DANGLY_TINY) {
            return qxyzw_id();
        }
        let inv = 0.5 / s;
        QuatXyzw {
            x: (m.m[8] + m.m[2]) * inv,
            y: (m.m[9] + m.m[6]) * inv,
            z: 0.5 * s,
            w: (m.m[1] - m.m[4]) * inv,
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_eq(a: &Mat4F, b: &Mat4F) -> bool {
    let mut i = 0;
    while i < 16 {
        if a.m[i] != b.m[i] {
            return false;
        }
        i += 1;
    }
    true
}

// ---- 5A. Dangly Float Solvers ----

/// Compute spring `(omega, zeta)` from authored tightness/period and mean moving constraint.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_compute_spring(
    tightness: f32,
    period: f32,
    moving: usize,
    csum: f64,
) -> DanglySpringParams {
    let tight = if tightness.is_finite() && tightness > 0.0 { tightness } else { 0.0 };
    let per = if period.is_finite() && period > 0.0 { period } else { 0.0 };
    let cbar = if moving > 0 && csum.is_finite() { (csum / (moving as f64)) as f32 } else { 0.0 };
    let ct = max_f32(cbar * tight, DANGLY_MIN_SPRING / VANILLA_STIFFNESS_GAIN);
    let omega = min_f32(sqrt_f32(VANILLA_STIFFNESS_GAIN * ct), DANGLY_MAX_OMEGA);
    let z_raw = if omega > 0.0 {
        VANILLA_DAMPING_GAIN * per / (2.0 * omega)
    } else {
        0.0
    };
    let z_stab = if omega > 0.0 {
        0.5 / (DANGLY_SUB_DT * omega)
    } else {
        DANGLY_MAX_ZETA
    };
    let zeta = min_f32(min_f32(z_raw, DANGLY_MAX_ZETA), z_stab);
    DanglySpringParams { omega, zeta }
}

/// Pearson correlation of vertex mobility with local height (`Z`); NaN-safe, returns `0` when undefined.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_height_correlation(mob: &[f32], pos: &[Vec3F]) -> f32 {
    let n = mob.len().min(pos.len());
    if n == 0 {
        return 0.0;
    }
    let mut sm = 0.0f64;
    let mut sz = 0.0f64;
    let mut valid = 0usize;
    for i in 0..n {
        let m = mob[i];
        let z = pos[i].z;
        if !m.is_finite() || !z.is_finite() {
            continue;
        }
        sm += m as f64;
        sz += z as f64;
        valid += 1;
    }
    if valid == 0 {
        return 0.0;
    }
    let mm = sm / (valid as f64);
    let mz = sz / (valid as f64);
    let mut cov = 0.0f64;
    let mut vm = 0.0f64;
    let mut vz = 0.0f64;
    for i in 0..n {
        let m = mob[i];
        let z = pos[i].z;
        if !m.is_finite() || !z.is_finite() {
            continue;
        }
        let a = (m as f64) - mm;
        let b = (z as f64) - mz;
        cov += a * b;
        vm += a * a;
        vz += b * b;
    }
    if vm > 1e-12 && vz > 1e-12 {
        (cov / sqrt_f64(vm * vz)) as f32
    } else {
        0.0
    }
}

/// Classify a dangly node's motion class (`Static=0, Sway=1, Jiggle=2, Swing=3`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_classify(moving: usize, height_corr: f32, zeta: f32) -> u8 {
    if moving == 0 {
        DANGLY_CLASS_STATIC
    } else if height_corr.is_finite() && height_corr > DANGLY_SWAY_CORRELATION {
        DANGLY_CLASS_SWAY
    } else if zeta.is_finite() && zeta > DANGLY_JIGGLE_ZETA {
        DANGLY_CLASS_JIGGLE
    } else {
        DANGLY_CLASS_SWING
    }
}

/// Compute `DanglyGridPlan` from float `width` and `length` safely without int32 cast overflow.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_grid_plan_f32(is_swing: bool, width: f32, length: f32) -> DanglyGridPlan {
    if !is_swing || !length.is_finite() || length < 1e-3 {
        return dangly_grid_plan(false, 1, 1);
    }
    let w = if width.is_finite() && width > 0.0 { width } else { 0.0 };
    let cols_f = round_ties_even_f32(clamp_f32(2.0 * w / length, 1.0, DANGLY_MAX_COLUMNS as f32));
    let segs_f = round_ties_even_f32(clamp_f32(length / 0.35, DANGLY_MIN_SEGMENTS as f32, DANGLY_MAX_SEGMENTS as f32));
    dangly_grid_plan(true, cols_f as i32, segs_f as i32)
}

const AIR_FRONTS: [[f32; 4]; 3] = [
    [0.21, 0.13, 0.0, 0.55],
    [0.47, -0.29, 1.3, 0.30],
    [1.10, 0.70, 4.1, 0.15],
];
const AIR_EDDIES: [[f32; 4]; 3] = [
    [0.7, 0.9, 0.5, 2.7],
    [-1.5, 1.9, 0.8, 6.3],
    [3.3, -2.0, 3.6, 14.1],
];
const AIR_EDDY_W: [f32; 3] = [0.5, 0.3, 0.2];

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn fast_sin_cos(x: f32) -> (f32, f32) {
    if !x.is_finite() {
        return (0.0, 1.0);
    }
    const PI: f32 = core::f32::consts::PI;
    const TAU: f32 = core::f32::consts::TAU;
    const INV_TAU: f32 = 1.0 / TAU;
    const B: f32 = 4.0 / PI;
    const C: f32 = -4.0 / (PI * PI);
    // Use f64 range reduction when |x| is large so parabola input always stays in [-pi, pi].
    let w = if abs_f32(x) < 1e5 {
        let r = x - round_ties_even_f32(x * INV_TAU) * TAU;
        clamp_f32(r, -PI, PI)
    } else {
        let xd = x as f64;
        let tau64 = core::f64::consts::TAU;
        let k = (xd / tau64 + if xd >= 0.0 { 0.5 } else { -0.5 }) as i64 as f64;
        clamp_f32((xd - k * tau64) as f32, -PI, PI)
    };
    let ys = B * w + C * w * abs_f32(w);
    let s = 0.225 * (ys * abs_f32(ys) - ys) + ys;
    let mut wc = w + PI * 0.5;
    if wc > PI {
        wc -= TAU;
    }
    let yc = B * wc + C * wc * abs_f32(wc);
    let c = 0.225 * (yc * abs_f32(yc) - yc) + yc;
    (s, c)
}

/// Gust envelope in `[-1, 1]` (`DanglyAir.Gust`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_air_gust(carried: f32, across: f32) -> f32 {
    if !carried.is_finite() || !across.is_finite() {
        return 0.0;
    }
    let mut g = 0.0f32;
    let mut i = 0;
    while i < 3 {
        let f = AIR_FRONTS[i];
        g += f[3] * sin_f32(f[0] * carried + f[1] * across + f[2]);
        i += 1;
    }
    g
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn dangly_air_eddy(at: Vec3F, t: f32, phase: f32) -> f32 {
    if !v3_finite(at) || !t.is_finite() {
        return 0.0;
    }
    let mut e = 0.0f32;
    let mut i = 0;
    while i < 3 {
        let k = AIR_EDDIES[i];
        e += AIR_EDDY_W[i]
            * sin_f32(k[3] * t + k[0] * at.x + k[1] * at.y + k[2] * at.z + phase * ((i + 1) as f32));
        i += 1;
    }
    e
}

/// World-space wind velocity at `at` (`DanglyAir.At`), NaN/Inf-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_air_at(at: Vec3F, t: f32, mean: Vec3F, field: f32) -> Vec3F {
    if !v3_finite(at) || !t.is_finite() || !mean.x.is_finite() || !mean.y.is_finite() {
        return v3_zero();
    }
    let s = sqrt_f32(mean.x * mean.x + mean.y * mean.y);
    if !s.is_finite() || !(s > 1e-4) {
        return v3_zero();
    }
    let fld = if field.is_finite() { field } else { 0.0 };
    let dx = mean.x / s;
    let dy = mean.y / s;
    let px = -dy;
    let py = dx;
    let along = at.x * dx + at.y * dy;
    let across = at.x * px + at.y * py;
    let speed = s * (1.0 + fld * DANGLY_AIR_GUST_DEPTH * dangly_air_gust(along - s * t, across));
    let turb = fld * DANGLY_AIR_TURB_DEPTH * speed;
    let e0 = dangly_air_eddy(at, t, 0.0);
    let e1 = dangly_air_eddy(at, t, 2.1);
    let e2 = dangly_air_eddy(at, t, 4.7);
    let mag_dir = speed + turb * e0;
    let mag_side = turb * e1;
    Vec3F {
        x: dx * mag_dir + px * mag_side,
        y: dy * mag_dir + py * mag_side,
        z: 0.3 * turb * e2,
    }
}

/// Pre-sample part wind terms (`DanglyAir.SamplePart`), NaN/Inf-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_air_sample_part(origin: Vec3F, t: f32, mean: Vec3F, field: f32) -> DanglyPartWind {
    if !v3_finite(origin) || !t.is_finite() || !mean.x.is_finite() || !mean.y.is_finite() {
        return DanglyPartWind::default();
    }
    let s = sqrt_f32(mean.x * mean.x + mean.y * mean.y);
    if !s.is_finite() || !(s > 1e-4) {
        return DanglyPartWind::default();
    }
    let dx = mean.x / s;
    let dy = mean.y / s;
    let px = -dy;
    let py = dx;
    let dir = Vec3F { x: dx, y: dy, z: 0.0 };
    let side = Vec3F { x: px, y: py, z: 0.0 };
    let base_z = Vec3F { x: 0.0, y: 0.0, z: 1.0 };
    if !field.is_finite() || field <= 0.0 {
        return DanglyPartWind {
            base_dir: dir,
            base_side: side,
            base_z,
            eddy_phases: v3_zero(),
            turb: 0.0,
            speed: s,
            active: 1,
            has_turb: 0,
            _pad: [0; 2],
        };
    }
    let along = origin.x * dx + origin.y * dy;
    let across = origin.x * px + origin.y * py;
    let speed = s * (1.0 + field * DANGLY_AIR_GUST_DEPTH * dangly_air_gust(along - s * t, across));
    let turb = field * DANGLY_AIR_TURB_DEPTH * speed;
    let phases = Vec3F {
        x: AIR_EDDIES[0][3] * t
            + AIR_EDDIES[0][0] * origin.x
            + AIR_EDDIES[0][1] * origin.y
            + AIR_EDDIES[0][2] * origin.z,
        y: AIR_EDDIES[1][3] * t
            + AIR_EDDIES[1][0] * origin.x
            + AIR_EDDIES[1][1] * origin.y
            + AIR_EDDIES[1][2] * origin.z,
        z: AIR_EDDIES[2][3] * t
            + AIR_EDDIES[2][0] * origin.x
            + AIR_EDDIES[2][1] * origin.y
            + AIR_EDDIES[2][2] * origin.z,
    };
    DanglyPartWind {
        base_dir: dir,
        base_side: side,
        base_z,
        eddy_phases: phases,
        turb,
        speed,
        active: 1,
        has_turb: u8::from(turb != 0.0 && turb.is_finite()),
        _pad: [0; 2],
    }
}

/// Evaluate pre-sampled part wind at joint offset `delta` (`DanglyAir.AtPart`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_air_at_part(w: &DanglyPartWind, delta: Vec3F) -> Vec3F {
    if w.active == 0 || !v3_finite(delta) {
        return v3_zero();
    }
    if w.has_turb == 0 {
        return v3_scale(w.base_dir, w.speed);
    }
    let p0 = w.eddy_phases.x
        + AIR_EDDIES[0][0] * delta.x
        + AIR_EDDIES[0][1] * delta.y
        + AIR_EDDIES[0][2] * delta.z;
    let p1 = w.eddy_phases.y
        + AIR_EDDIES[1][0] * delta.x
        + AIR_EDDIES[1][1] * delta.y
        + AIR_EDDIES[1][2] * delta.z;
    let p2 = w.eddy_phases.z
        + AIR_EDDIES[2][0] * delta.x
        + AIR_EDDIES[2][1] * delta.y
        + AIR_EDDIES[2][2] * delta.z;
    let (s0, c0) = fast_sin_cos(p0);
    let (s1, c1) = fast_sin_cos(p1);
    let (s2, c2) = fast_sin_cos(p2);

    let c21_0 = cos_f32(2.1);
    let s21_0 = sin_f32(2.1);
    let c21_1 = cos_f32(4.2);
    let s21_1 = sin_f32(4.2);
    let c21_2 = cos_f32(6.3);
    let s21_2 = sin_f32(6.3);

    let c47_0 = cos_f32(4.7);
    let s47_0 = sin_f32(4.7);
    let c47_1 = cos_f32(9.4);
    let s47_1 = sin_f32(9.4);
    let c47_2 = cos_f32(14.1);
    let s47_2 = sin_f32(14.1);

    let e0 = AIR_EDDY_W[0] * s0 + AIR_EDDY_W[1] * s1 + AIR_EDDY_W[2] * s2;
    let e1 = AIR_EDDY_W[0] * (s0 * c21_0 + c0 * s21_0)
        + AIR_EDDY_W[1] * (s1 * c21_1 + c1 * s21_1)
        + AIR_EDDY_W[2] * (s2 * c21_2 + c2 * s21_2);
    let e2 = AIR_EDDY_W[0] * (s0 * c47_0 + c0 * s47_0)
        + AIR_EDDY_W[1] * (s1 * c47_1 + c1 * s47_1)
        + AIR_EDDY_W[2] * (s2 * c47_2 + c2 * s47_2);

    v3_add(
        v3_add(
            v3_scale(w.base_dir, w.speed + w.turb * e0),
            v3_scale(w.base_side, w.turb * e1),
        ),
        v3_scale(w.base_z, 0.3 * w.turb * e2),
    )
}

/// Closest point on segment `a..b` to `p` (`DanglyBody.Closest`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_body_closest(a: Vec3F, b: Vec3F, p: Vec3F) -> Vec3F {
    let ab = v3_sub(b, a);
    let l2 = v3_len_sq(ab);
    let t = if l2.is_finite() && l2 > 1e-12 {
        clamp_f32(v3_dot(v3_sub(p, a), ab) / l2, 0.0, 1.0)
    } else {
        0.0
    };
    v3_add(a, v3_scale(ab, t))
}

/// Inscribe a limb capsule along a bounding box's longest axis (`DanglyBody.AddBox`), NaN/Inf-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_body_add_box(
    lo: Vec3F,
    hi: Vec3F,
    world: &Mat4F,
    current_count: usize,
) -> DanglyBodyBoxResult {
    if !v3_finite(lo) || !v3_finite(hi) {
        return DanglyBodyBoxResult::default();
    }
    let half = v3_scale(v3_sub(hi, lo), 0.5);
    if !(half.x >= 0.0 && half.y >= 0.0 && half.z >= 0.0) {
        return DanglyBodyBoxResult::default();
    }
    let (axis, len, r) = if half.x >= half.y && half.x >= half.z {
        (Vec3F { x: 1.0, y: 0.0, z: 0.0 }, half.x, min_f32(half.y, half.z))
    } else if half.y >= half.z {
        (Vec3F { x: 0.0, y: 1.0, z: 0.0 }, half.y, min_f32(half.x, half.z))
    } else {
        (Vec3F { x: 0.0, y: 0.0, z: 1.0 }, half.z, min_f32(half.x, half.y))
    };
    let scale = v3_len(Vec3F { x: world.m[0], y: world.m[1], z: world.m[2] });
    if !scale.is_finite() || !(r * scale >= DANGLY_BODY_MIN_RADIUS) || !(2.0 * len * scale <= DANGLY_BODY_MAX_LENGTH) {
        return DanglyBodyBoxResult::default();
    }
    if !dangly_body_can_add(current_count) {
        return DanglyBodyBoxResult {
            accepted: 0,
            dropped: 1,
            _pad: [0; 2],
            a: v3_zero(),
            b: v3_zero(),
            radius: 0.0,
        };
    }
    let c = v3_scale(v3_add(lo, hi), 0.5);
    let reach = v3_scale(axis, len - r);
    let a = mat4_transform_point(v3_sub(c, reach), world);
    let b = mat4_transform_point(v3_add(c, reach), world);
    if !v3_finite(a) || !v3_finite(b) {
        return DanglyBodyBoxResult::default();
    }
    DanglyBodyBoxResult {
        accepted: 1,
        dropped: 0,
        _pad: [0; 2],
        a,
        b,
        radius: r * scale,
    }
}

/// Push moving joints out of worn-body capsules (`DanglyBody.Push`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_body_push(
    cap_a: &[Vec3F],
    cap_b: &[Vec3F],
    cap_r: &[f32],
    cap_count: usize,
    x: &mut [Vec3F],
    target: &[Vec3F],
    parent: &[i32],
    nj: usize,
    shove: &mut [Vec3F],
) {
    let n_cap = cap_count
        .min(DANGLY_MAX_CAPSULES)
        .min(cap_a.len())
        .min(cap_b.len())
        .min(cap_r.len());
    let n_j = nj
        .min(DANGLY_MAX_JOINTS)
        .min(x.len())
        .min(target.len())
        .min(parent.len())
        .min(shove.len());
    for j in 0..n_j {
        if parent[j] < 0 {
            continue;
        }
        for i in 0..n_cap {
            let rr = cap_r[i] + DANGLY_BODY_CLEARANCE;
            if !rr.is_finite() || rr <= 0.0 {
                continue;
            }
            let t_closest = dangly_body_closest(cap_a[i], cap_b[i], target[j]);
            if v3_len_sq(v3_sub(target[j], t_closest)) < rr * rr {
                continue;
            }
            let q = dangly_body_closest(cap_a[i], cap_b[i], x[j]);
            let mut d = v3_sub(x[j], q);
            let mut len = v3_len(d);
            if !len.is_finite() || len >= rr {
                continue;
            }
            if len < DANGLY_TINY {
                d = v3_sub(target[j], q);
                len = v3_len(d);
                if !len.is_finite() || len < DANGLY_TINY {
                    continue;
                }
            }
            let to = v3_add(q, v3_scale(d, rr / len));
            if v3_finite(to) {
                shove[j] = v3_add(shove[j], v3_sub(to, x[j]));
                x[j] = to;
            }
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn collider_side(e: Vec4F, p: Vec3F) -> bool {
    e.x * p.x + e.y * p.y + e.z * p.z + e.w >= -DANGLY_COLLIDER_EDGE_SLACK
}

/// Push joints out of static wall collider faces (`DanglyColliders.Push`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_colliders_push(
    plane: &[Vec4F],
    e0: &[Vec4F],
    e1: &[Vec4F],
    e2: &[Vec4F],
    faces: usize,
    first: &[i32],
    count: &[i32],
    pair_face: &[i32],
    pair_clear: &[f32],
    pairs: usize,
    x: &mut [Vec3F],
    was: &[Vec3F],
    nj: usize,
) {
    let nf = faces
        .min(DANGLY_MAX_FACES)
        .min(plane.len())
        .min(e0.len())
        .min(e1.len())
        .min(e2.len());
    let np = pairs.min(DANGLY_MAX_PAIRS).min(pair_face.len()).min(pair_clear.len());
    let n_j = nj.min(DANGLY_MAX_JOINTS).min(x.len()).min(was.len());
    for j in 0..n_j {
        let (start, end) = dangly_collider_pair_range(j, first, count, np);
        for k in start..end {
            let fi = pair_face[k];
            if !dangly_collider_face_valid(fi, nf) {
                continue;
            }
            let f = fi as usize;
            let pl = plane[f];
            let n = Vec3F { x: pl.x, y: pl.y, z: pl.z };
            let c = pair_clear[k];
            let now = v3_dot(n, x[j]) + pl.w;
            if !now.is_finite() || !c.is_finite() || now >= c {
                continue;
            }
            let then = v3_dot(n, was[j]) + pl.w;
            if !then.is_finite() || then < c - DANGLY_COLLIDER_SLOP {
                continue;
            }
            let t = if then > now {
                clamp_f32((then - c) / (then - now), 0.0, 1.0)
            } else {
                0.0
            };
            let hit = v3_lerp(was[j], x[j], t);
            if !(collider_side(e0[f], hit) && collider_side(e1[f], hit) && collider_side(e2[f], hit)) {
                continue;
            }
            let depth = c - now;
            let mut p = v3_add(x[j], v3_scale(n, depth));
            let mut slide = v3_sub(p, was[j]);
            slide = v3_sub(slide, v3_scale(n, v3_dot(slide, n)));
            let sl = v3_len(slide);
            let hold = DANGLY_COLLIDER_FRICTION * depth;
            if sl.is_finite() && hold.is_finite() {
                if sl <= hold {
                    p = v3_sub(p, slide);
                } else if sl > DANGLY_TINY {
                    p = v3_sub(p, v3_scale(slide, hold / sl));
                }
            }
            if v3_finite(p) {
                x[j] = p;
            }
        }
    }
}

/// Shortest-arc XYZW quaternion turning `from` onto `to` (`DanglyJoints.Arc`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_arc_xyzw(from: Vec3F, to: Vec3F) -> QuatXyzw {
    let lf = v3_len(from);
    let lt = v3_len(to);
    if !lf.is_finite() || !lt.is_finite() || lf < DANGLY_TINY || lt < DANGLY_TINY {
        return qxyzw_id();
    }
    let a = v3_scale(from, 1.0 / lf);
    let b = v3_scale(to, 1.0 / lt);
    let dot = clamp_f32(v3_dot(a, b), -1.0, 1.0);
    if dot > 0.999_999_9 {
        return qxyzw_id();
    }
    let axis = v3_cross(a, b);
    let al = v3_len(axis);
    if !al.is_finite() || al < 1e-7 {
        if dot > 0.0 {
            return qxyzw_id();
        }
        let any = if abs_f32(a.x) < 0.9 {
            Vec3F { x: 1.0, y: 0.0, z: 0.0 }
        } else {
            Vec3F { x: 0.0, y: 1.0, z: 0.0 }
        };
        let perp = v3_cross(a, any);
        let pl = v3_len(perp);
        if pl < DANGLY_TINY {
            return qxyzw_id();
        }
        return qxyzw_from_axis_angle(v3_scale(perp, 1.0 / pl), core::f32::consts::PI);
    }
    qxyzw_from_axis_angle(v3_scale(axis, 1.0 / al), acos_f32(dot))
}

/// Turn `cur` inside cone of half-angle `acos(cos_limit)` about `rest`, preserving its length (`DanglyJoints.Within`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_within_cone(cur: Vec3F, rest: Vec3F, cos_limit: f32) -> Vec3F {
    let lr = v3_len(rest);
    let lc = v3_len(cur);
    if !lr.is_finite() || !lc.is_finite() || !cos_limit.is_finite() || lr < DANGLY_TINY || lc < DANGLY_TINY {
        return cur;
    }
    let cl = clamp_f32(cos_limit, -1.0, 1.0);
    let a = v3_scale(rest, 1.0 / lr);
    let b = v3_scale(cur, 1.0 / lc);
    let cos = v3_dot(a, b);
    if cos >= cl {
        return cur;
    }
    let side = v3_sub(b, v3_scale(a, cos));
    let ls = v3_len(side);
    if !ls.is_finite() || ls < DANGLY_TINY {
        return cur;
    }
    let sin_lim = sqrt_f32(max_f32(0.0, 1.0 - cl * cl));
    v3_scale(v3_add(v3_scale(a, cl), v3_scale(side, sin_lim / ls)), lc)
}

/// Inelastic contact velocity filter (`DanglyJoints.Contact`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_contact_vel(v: Vec3F, shove: Vec3F) -> Vec3F {
    let len = v3_len(shove);
    if !len.is_finite() || !(len > DANGLY_TINY) {
        return v;
    }
    let n = v3_scale(shove, 1.0 / len);
    let into = v3_dot(v, n);
    if into < 0.0 {
        v3_sub(v, v3_scale(n, into))
    } else {
        v
    }
}

/// Full per-frame `DanglyJoints.Step` solver with Verus-verified topology/substep bounds and
/// post-constraint NaN sanitization. Returns `true` iff bone matrices were updated and published.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_joints_step(
    p: &DanglyStepParams,
    joint_rest: &[Vec3F],
    joint_parent: &[i32],
    joint_cap: &[f32],
    drag_diag: &[Vec3F],
    drag_off: &[Vec3F],
    bone_joint: &[i32],
    hdr: &mut DanglyStateHeader,
    sx: &mut [Vec3F],
    sv: &mut [Vec3F],
    published: &mut [Vec3F],
    cached_target: &mut [Vec3F],
    // Optional static wall colliders (`wall_faces == 0` disables)
    wall_plane: &[Vec4F],
    wall_e0: &[Vec4F],
    wall_e1: &[Vec4F],
    wall_e2: &[Vec4F],
    wall_faces: usize,
    wall_first: &[i32],
    wall_count: &[i32],
    wall_pair_face: &[i32],
    wall_pair_clear: &[f32],
    wall_pairs: usize,
    // Optional worn-body capsules (`body_count == 0` disables)
    body_a: &[Vec3F],
    body_b: &[Vec3F],
    body_r: &[f32],
    body_count: usize,
    bones_out: &mut [Mat4F],
) -> bool {
    let nj = joint_rest.len();
    let nb = bone_joint.len().min(bones_out.len());
    let world = p.part_world;
    let same_world = hdr.has_world != 0 && mat4_eq(&world, &hdr.prev_world);
    let scale = if same_world {
        hdr.prev_scale
    } else {
        v3_len(Vec3F { x: world.m[0], y: world.m[1], z: world.m[2] })
    };
    let is_swing = p.class_id == DANGLY_CLASS_SWING;
    if !dangly_validate_topology(nj, p.columns as usize, p.segments as usize, is_swing, joint_parent)
        || sx.len() < nj
        || sv.len() < nj
        || published.len() < nj
        || joint_cap.len() < nj
        || !scale.is_finite()
        || !(scale > DANGLY_TINY)
    {
        for b in 0..nb {
            bones_out[b] = mat4_identity();
        }
        return false;
    }

    let pos = Vec3F { x: world.m[12], y: world.m[13], z: world.m[14] };
    if !v3_finite(pos) {
        for b in 0..nb {
            bones_out[b] = mat4_identity();
        }
        return false;
    }

    let (rot, rot_t) = if same_world {
        (hdr.world_rot, hdr.world_rot_t)
    } else {
        let k = 1.0 / scale;
        let r = Mat4F {
            m: [
                world.m[0] * k, world.m[1] * k, world.m[2] * k, 0.0,
                world.m[4] * k, world.m[5] * k, world.m[6] * k, 0.0,
                world.m[8] * k, world.m[9] * k, world.m[10] * k, 0.0,
                0.0,            0.0,            0.0,            1.0,
            ],
        };
        (r, mat4_transpose(&r))
    };

    let dt = if p.dt.is_finite() { clamp_f32(p.dt, 0.0, DANGLY_MAX_FRAME_DT) } else { 0.0 };

    let mut target = [v3_zero(); DANGLY_MAX_JOINTS];
    let mut drift = [v3_zero(); DANGLY_MAX_JOINTS];
    let mut from = [v3_zero(); DANGLY_MAX_JOINTS];

    if same_world && cached_target.len() >= nj {
        for j in 0..nj {
            target[j] = cached_target[j];
        }
    } else {
        for j in 0..nj {
            let tv = mat4_transform_point(joint_rest[j], &world);
            target[j] = if v3_finite(tv) { tv } else { pos };
            if cached_target.len() >= nj {
                cached_target[j] = target[j];
            }
        }
    }

    let cache_world = |h: &mut DanglyStateHeader, pos: Vec3F, sc: f32, w: &Mat4F, r: &Mat4F, rt: &Mat4F| {
        h.prev_pos = pos;
        h.prev_rot = quat_from_rotation_matrix(r);
        h.prev_scale = sc;
        h.prev_world = *w;
        h.world_rot = *r;
        h.world_rot_t = *rt;
        h.inv_world = mat4_invert(w).unwrap_or_else(mat4_identity);
        h.has_world = 1;
    };

    let write_bones = |local: &[Vec3F], bones: &mut [Mat4F]| {
        if nb == 0 {
            return;
        }
        bones[0] = mat4_identity();
        for b in 1..nb {
            let ji = bone_joint[b];
            if ji < 0 || (ji as usize) >= nj {
                bones[b] = mat4_identity();
                continue;
            }
            let j = ji as usize;
            if p.shear != 0 {
                bones[b] = mat4_translation(v3_sub(local[j], joint_rest[j]));
                continue;
            }
            let upi = joint_parent[j];
            if upi < 0 || (upi as usize) >= nj {
                bones[b] = mat4_identity();
                continue;
            }
            let up = upi as usize;
            let was_seg = v3_sub(joint_rest[j], joint_rest[up]);
            let now_seg = v3_sub(local[j], local[up]);
            let t0 = mat4_translation(v3_scale(joint_rest[up], -1.0));
            let r0 = mat4_from_quat(dangly_arc_xyzw(was_seg, now_seg));
            let t1 = mat4_translation(local[up]);
            bones[b] = mat4_mul(&mat4_mul(&t0, &r0), &t1);
        }
    };

    let dist_prev = v3_len(v3_sub(pos, hdr.prev_pos));
    if hdr.seeded == 0 || !dist_prev.is_finite() || dist_prev > DANGLY_TELEPORT_DIST {
        for j in 0..nj {
            sx[j] = target[j];
            sv[j] = v3_zero();
        }
        hdr.seeded = 1;
        cache_world(hdr, pos, scale, &world, &rot, &rot_t);
        let mut seed = [v3_zero(); DANGLY_MAX_JOINTS];
        for j in 0..nj {
            seed[j] = mat4_transform_point(sx[j], &hdr.inv_world);
            published[j] = seed[j];
        }
        hdr.moved = f32::INFINITY;
        write_bones(&seed, bones_out);
        return true;
    }

    if same_world {
        for j in 0..nj {
            from[j] = target[j];
            drift[j] = v3_zero();
        }
    } else {
        let s_mat = Mat4F {
            m: [
                hdr.prev_scale, 0.0, 0.0, 0.0,
                0.0, hdr.prev_scale, 0.0, 0.0,
                0.0, 0.0, hdr.prev_scale, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ],
        };
        let before = mat4_mul(&mat4_mul(&s_mat, &mat4_from_quat(hdr.prev_rot)), &mat4_translation(hdr.prev_pos));
        cache_world(hdr, pos, scale, &world, &rot, &rot_t);
        for j in 0..nj {
            from[j] = if dt > 0.0 {
                mat4_transform_point(joint_rest[j], &before)
            } else {
                target[j]
            };
            drift[j] = if dt > 0.0 {
                v3_scale(v3_sub(target[j], from[j]), 1.0 / dt)
            } else {
                v3_zero()
            };
        }
    }

    let mut air = [v3_zero(); DANGLY_MAX_JOINTS];
    let wind = dangly_air_sample_part(pos, p.time, p.mean, p.field);
    let point_safe = if v3_finite(p.point) { p.point } else { v3_zero() };
    for j in 0..nj {
        air[j] = if joint_parent[j] < 0 {
            v3_zero()
        } else {
            v3_add(dangly_air_at_part(&wind, v3_sub(target[j], pos)), point_safe)
        };
    }

    // Substep integration
    let pendulum = is_swing;
    let strand = pendulum && p.rig_strand != 0 && p.worn != 0 && p.strand_knob.is_finite() && p.strand_knob > 0.0;
    let spring = if strand {
        min_f32(DANGLY_STRAND_SPRING / p.strand_knob, DANGLY_MAX_OMEGA)
    } else {
        0.0
    };
    let om2 = if pendulum { spring * spring } else { p.omega * p.omega };
    let damp = if strand { DANGLY_STRAND_DAMPING } else { 2.0 * p.zeta * p.omega };
    let friction = if pendulum { DANGLY_CHAIN_FRICTION } else { 0.0 };
    let tilt = if p.tilt.is_finite() { p.tilt } else { 0.0 };
    let down_world = Vec3F { x: 0.0, y: 0.0, z: -1.0 };
    let mut fall = v3_scale(
        v3_sub(down_world, mat4_transform_normal(p.rest_down, &rot)),
        DANGLY_GRAVITY * tilt,
    );
    if pendulum {
        fall = v3_add(fall, v3_scale(mat4_transform_normal(p.hang, &rot), DANGLY_GRAVITY));
    }
    let wind_gain = if p.wind_gain.is_finite() { p.wind_gain } else { 0.0 };
    let k_air = p.air_gain * wind_gain;
    let raw_steps = ceil_f32(dt / DANGLY_SUB_DT);
    let steps = dangly_substep_count(if raw_steps.is_finite() { raw_steps as i32 } else { DANGLY_MAX_SUBSTEPS as i32 });
    let h = dt / (steps as f32);

    let mut now = [v3_zero(); DANGLY_MAX_JOINTS];
    let mut was = [v3_zero(); DANGLY_MAX_JOINTS];
    let mut shove = [v3_zero(); DANGLY_MAX_JOINTS];

    for step in 0..steps {
        let frac = ((step + 1) as f32) / (steps as f32);
        for j in 0..nj {
            now[j] = v3_lerp(from[j], target[j], frac);
            was[j] = sx[j];
        }
        for j in 0..nj {
            let upi = joint_parent[j];
            if upi < 0 {
                sx[j] = now[j];
                sv[j] = drift[j];
                continue;
            }
            let up = upi as usize;
            let mut acc = v3_add(
                v3_sub(
                    v3_sub(
                        v3_scale(v3_sub(now[j], sx[j]), om2),
                        v3_scale(v3_sub(sv[j], drift[j]), damp),
                    ),
                    v3_scale(v3_sub(sv[j], sv[up]), friction),
                ),
                fall,
            );
            if k_air > 0.0 {
                let turn = if p.shear != 0 {
                    qxyzw_id()
                } else {
                    dangly_arc_xyzw(v3_sub(now[j], now[up]), v3_sub(sx[j], sx[up]))
                };
                let rel_wind = v3_sub(air[j], sv[j]);
                let un_rot = qxyzw_transform(rel_wind, qxyzw_conj(turn));
                let tens = if j < drag_diag.len() && j < drag_off.len() {
                    let v = mat4_transform_normal(un_rot, &rot_t);
                    let d = drag_diag[j];
                    let o = drag_off[j];
                    let n = Vec3F {
                        x: d.x * v.x + o.x * v.y + o.y * v.z,
                        y: o.x * v.x + d.y * v.y + o.z * v.z,
                        z: o.y * v.x + o.z * v.y + d.z * v.z,
                    };
                    mat4_transform_normal(n, &rot)
                } else {
                    un_rot
                };
                let face = qxyzw_transform(tens, turn);
                acc = v3_add(acc, v3_scale(face, k_air * v3_len(face)));
            }
            sv[j] = v3_add(sv[j], v3_scale(acc, h));
            sx[j] = v3_add(sx[j], v3_scale(sv[j], h));
            if !v3_finite(sx[j]) || !v3_finite(sv[j]) {
                sx[j] = now[j];
                sv[j] = v3_zero();
            }
        }

        // Constraints
        if pendulum {
            let cols = p.columns as usize;
            let segs = p.segments as usize;
            let cone = if strand { DANGLY_STRAND_CONE } else { p.cone };
            let limit = cos_f32(cone);
            for _ in 0..DANGLY_ITERATIONS {
                for c in 0..cols {
                    for seg in 1..=segs {
                        let (at, upi) = dangly_joint_index_and_parent(c, seg, cols, segs);
                        let up = upi as usize;
                        let rest_len = v3_len(v3_sub(joint_rest[at], joint_rest[up])) * scale;
                        let d = dangly_within_cone(v3_sub(sx[at], sx[up]), v3_sub(now[at], now[up]), limit);
                        let len = v3_len(d);
                        if len.is_finite() && len > DANGLY_TINY && rest_len > DANGLY_TINY {
                            sx[at] = v3_add(sx[up], v3_scale(d, rest_len / len));
                        }
                    }
                }
                for c in 0..cols.saturating_sub(1) {
                    for seg in 1..=segs {
                        let (a, _) = dangly_joint_index_and_parent(c, seg, cols, segs);
                        let (b, _) = dangly_joint_index_and_parent(c + 1, seg, cols, segs);
                        let rest_len = v3_len(v3_sub(joint_rest[b], joint_rest[a])) * scale;
                        let d = v3_sub(sx[b], sx[a]);
                        let len = v3_len(d);
                        if !len.is_finite() || len <= DANGLY_TINY || rest_len <= DANGLY_TINY {
                            continue;
                        }
                        let fix = v3_scale(d, (rest_len - len) / len * DANGLY_NEIGHBOUR_STRENGTH * 0.5);
                        sx[a] = v3_sub(sx[a], fix);
                        sx[b] = v3_add(sx[b], fix);
                    }
                }
                if wall_faces > 0 && wall_pairs > 0 {
                    dangly_colliders_push(
                        wall_plane, wall_e0, wall_e1, wall_e2, wall_faces,
                        wall_first, wall_count, wall_pair_face, wall_pair_clear, wall_pairs,
                        sx, &was[..nj], nj,
                    );
                }
            }
        } else if p.shear == 0 {
            let limit = cos_f32(p.cone);
            for j in 0..nj {
                let upi = joint_parent[j];
                if upi >= 0 {
                    let up = upi as usize;
                    sx[j] = v3_add(
                        sx[up],
                        dangly_within_cone(v3_sub(sx[j], sx[up]), v3_sub(now[j], now[up]), limit),
                    );
                }
            }
        }

        for j in 0..nj {
            shove[j] = v3_zero();
        }
        if strand {
            if body_count > 0 {
                dangly_body_push(body_a, body_b, body_r, body_count, sx, &now[..nj], joint_parent, nj, &mut shove[..nj]);
            }
        } else if p.shear != 0 || p.worn != 0 {
            let cage_knob = if p.cage.is_finite() { p.cage } else { 0.0 };
            for j in 0..nj {
                if joint_parent[j] < 0 {
                    continue;
                }
                let cap = cage_knob * joint_cap[j] * scale;
                if !(cap >= 0.0) || !cap.is_finite() {
                    continue;
                }
                let off = v3_sub(sx[j], now[j]);
                let len = v3_len(off);
                if len.is_finite() && len > cap && len > DANGLY_TINY {
                    sx[j] = v3_add(now[j], v3_scale(off, cap / len));
                }
            }
        }

        if h > 0.0 {
            for j in 0..nj {
                if joint_parent[j] >= 0 {
                    let raw_v = v3_scale(v3_sub(v3_sub(sx[j], was[j]), shove[j]), 1.0 / h);
                    let nv = dangly_contact_vel(raw_v, shove[j]);
                    if v3_finite(sx[j]) && v3_finite(nv) {
                        sv[j] = nv;
                    } else {
                        sx[j] = now[j];
                        sv[j] = v3_zero();
                    }
                }
            }
        } else {
            for j in 0..nj {
                if !v3_finite(sx[j]) || !v3_finite(sv[j]) {
                    sx[j] = now[j];
                    sv[j] = v3_zero();
                }
            }
        }
    }

    let mut local = [v3_zero(); DANGLY_MAX_JOINTS];
    for j in 0..nj {
        local[j] = mat4_transform_point(sx[j], &hdr.inv_world);
        if !v3_finite(local[j]) {
            local[j] = joint_rest[j];
        }
    }
    let mut quiet = true;
    let mut move_sq = 0.0f32;
    let qp2 = DANGLY_QUIET_POS * DANGLY_QUIET_POS;
    let qv2 = DANGLY_QUIET_VEL * DANGLY_QUIET_VEL;
    for j in 0..nj {
        if joint_parent[j] < 0 {
            continue;
        }
        let d = v3_len_sq(v3_sub(local[j], published[j]));
        if d > move_sq {
            move_sq = d;
        }
        let v2 = v3_len_sq(v3_sub(sv[j], drift[j]));
        quiet &= d <= qp2 && v2 <= qv2;
    }
    if quiet {
        return false;
    }
    write_bones(&local, bones_out);
    for j in 0..nj {
        published[j] = local[j];
    }
    hdr.moved = sqrt_f32(move_sq);
    true
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn vanilla_cap(displacement: f32, c: f32) -> f32 {
    displacement * (1.0 - c / VANILLA_CONSTRAINT_MAX)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn vanilla_axis(rest: f32, p: f32, off: f32, cap: f32) -> f32 {
    if !(off <= cap) {
        rest + cap
    } else if !(-cap <= off) {
        rest - cap
    } else {
        p
    }
}

/// Fixed-timestep stock dangly solver (`VanillaDangly.Run`), guarding accumulator Inf/NaN overflow
/// while preserving exact engine excursion clamping and teleport semantics.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vanilla_dangly_run(
    rest: &[Vec3F],
    constraints: &[f32],
    displacement: f32,
    tightness: f32,
    period: f32,
    hdr: &mut VanillaStateHeader,
    cur: &mut [Vec3F],
    prev: &mut [Vec3F],
    vel: &mut [Vec3F],
    world_pos: Vec3F,
    world_rot: QuatXyzw,
    wind: Vec3F,
    dt: f32,
    dst: &mut [Vec3F],
) -> f32 {
    let n = rest
        .len()
        .min(constraints.len())
        .min(dst.len())
        .min(cur.len())
        .min(prev.len())
        .min(vel.len());
    if n == 0 {
        return 0.0;
    }

    let rot_ok = world_rot.x.is_finite()
        && world_rot.y.is_finite()
        && world_rot.z.is_finite()
        && world_rot.w.is_finite();
    let safe_rot = if rot_ok { world_rot } else { qxyzw_id() };
    let safe_wind = if v3_finite(wind) { wind } else { v3_zero() };
    let safe_disp = if displacement.is_finite() && displacement > 0.0 { displacement } else { 0.0 };
    let safe_tight = if tightness.is_finite() { tightness } else { 0.0 };
    let safe_period = if period.is_finite() { period } else { 0.0 };

    if hdr.seeded == 0 {
        for i in 0..n {
            cur[i] = rest[i];
            prev[i] = rest[i];
            vel[i] = v3_zero();
        }
        hdr.prev_pos = if v3_finite(world_pos) { world_pos } else { v3_zero() };
        hdr.prev_rot = safe_rot;
        hdr.acc = 0.0;
        hdr.seeded = 1;
    }

    let tele_dist = v3_len(v3_sub(world_pos, hdr.prev_pos));
    if !v3_finite(world_pos) || !rot_ok || !tele_dist.is_finite() || tele_dist > VANILLA_TELEPORT_DIST {
        for i in 0..n {
            cur[i] = rest[i];
            prev[i] = rest[i];
            if !v3_finite(vel[i]) {
                vel[i] = v3_zero();
            }
            dst[i] = rest[i];
        }
        hdr.prev_pos = if v3_finite(world_pos) { world_pos } else { v3_zero() };
        hdr.prev_rot = safe_rot;
        hdr.acc = 0.0;
        return f32::INFINITY;
    }

    let prev_rot_ok = hdr.prev_rot.x.is_finite()
        && hdr.prev_rot.y.is_finite()
        && hdr.prev_rot.z.is_finite()
        && hdr.prev_rot.w.is_finite();
    if !prev_rot_ok {
        hdr.prev_rot = safe_rot;
    }
    for i in 0..n {
        if !v3_finite(cur[i]) {
            cur[i] = rest[i];
        }
        if !v3_finite(prev[i]) {
            prev[i] = rest[i];
        }
        if !v3_finite(vel[i]) {
            vel[i] = v3_zero();
        }
        if !v3_finite(dst[i]) {
            dst[i] = rest[i];
        }
    }

    if !hdr.acc.is_finite() || hdr.acc < 0.0 {
        hdr.acc = 0.0;
    }
    let steps: usize;
    if dt.is_finite() && dt > 0.0 {
        let added = hdr.acc + dt;
        let max_span = (VANILLA_MAX_STEPS as f32) * VANILLA_STEP_DT;
        if !added.is_finite() || added >= max_span {
            // Exact cap to VANILLA_MAX_STEPS without 1-ULP loop under-stepping.
            steps = VANILLA_MAX_STEPS;
            hdr.acc = if added.is_finite() {
                let q = floor_f32(added / VANILLA_STEP_DT);
                clamp_f32(added - q * VANILLA_STEP_DT, 0.0, VANILLA_STEP_DT)
            } else {
                0.0
            };
        } else {
            hdr.acc = added;
            let mut raw_steps = 0i32;
            while hdr.acc >= VANILLA_STEP_DT && raw_steps < VANILLA_MAX_STEPS as i32 {
                hdr.acc -= VANILLA_STEP_DT;
                raw_steps += 1;
            }
            steps = vanilla_step_count(raw_steps);
        }
    } else {
        let mut raw_steps = 0i32;
        while hdr.acc >= VANILLA_STEP_DT && raw_steps < VANILLA_MAX_STEPS as i32 {
            hdr.acc -= VANILLA_STEP_DT;
            raw_steps += 1;
        }
        steps = vanilla_step_count(raw_steps);
    }
    if hdr.acc >= VANILLA_STEP_DT || !hdr.acc.is_finite() || hdr.acc < 0.0 {
        let q = if hdr.acc.is_finite() && hdr.acc > 0.0 {
            floor_f32(hdr.acc / VANILLA_STEP_DT)
        } else {
            0.0
        };
        hdr.acc = if hdr.acc.is_finite() && hdr.acc > 0.0 {
            clamp_f32(hdr.acc - q * VANILLA_STEP_DT, 0.0, VANILLA_STEP_DT)
        } else {
            0.0
        };
    }

    let mut from_pos = hdr.prev_pos;
    let mut from_rot = hdr.prev_rot;
    for k in 0..steps {
        let frac = ((k + 1) as f32) / (steps as f32);
        let to_pos = v3_lerp(hdr.prev_pos, world_pos, frac);
        let to_rot = qxyzw_slerp(hdr.prev_rot, safe_rot, frac);
        for i in 0..n {
            prev[i] = cur[i];
        }
        let inv = qxyzw_conj(to_rot);
        let d = qxyzw_mul(inv, from_rot);
        let t_local = qxyzw_transform(v3_sub(from_pos, to_pos), qxyzw_conj(from_rot));
        let wind20 = v3_scale(qxyzw_transform(safe_wind, inv), VANILLA_WIND_SCALE);
        let spring = VANILLA_STIFFNESS_GAIN * safe_tight * VANILLA_STEP_DT;
        let damp = VANILLA_DAMPING_GAIN * safe_period * VANILLA_STEP_DT;

        for i in 0..n {
            let c = constraints[i];
            if !(c > 0.0) || !c.is_finite() {
                continue;
            }
            let r = rest[i];
            let mut p = qxyzw_transform(v3_add(cur[i], t_local), d);
            let mut v = qxyzw_transform(vel[i], d);
            v = v3_sub(v3_add(v, v3_scale(v3_sub(r, p), c * spring)), v3_scale(v, damp));
            if !v3_finite(v) {
                vel[i] = v3_zero();
                cur[i] = r;
                continue;
            }
            vel[i] = v;
            p = v3_add(p, v3_scale(v, VANILLA_STEP_DT));
            let cap = vanilla_cap(safe_disp, c);
            p = v3_add(p, v3_scale(wind20, cap));

            let off = v3_sub(p, r);
            let blown = !v3_finite(p)
                || off.x < -VANILLA_BLOWN
                || off.y < -VANILLA_BLOWN
                || off.z < -VANILLA_BLOWN
                || off.x > VANILLA_BLOWN
                || off.y > VANILLA_BLOWN
                || off.z > VANILLA_BLOWN;
            cur[i] = if blown {
                vel[i] = v3_zero();
                r
            } else {
                Vec3F {
                    x: vanilla_axis(r.x, p.x, off.x, cap),
                    y: vanilla_axis(r.y, p.y, off.y, cap),
                    z: vanilla_axis(r.z, p.z, off.z, cap),
                }
            };
        }
        from_pos = to_pos;
        from_rot = to_rot;
    }

    if steps > 0 {
        hdr.prev_pos = world_pos;
        hdr.prev_rot = safe_rot;
    }

    let alpha = clamp_f32(hdr.acc / VANILLA_STEP_DT, 0.0, 1.0);
    let mut max_sq = 0.0f32;
    for i in 0..n {
        let p = v3_lerp(prev[i], cur[i], alpha);
        let moved = v3_len_sq(v3_sub(p, dst[i]));
        if moved > max_sq {
            max_sq = moved;
        }
        dst[i] = p;
    }
    sqrt_f32(max_sq)
}

// ---- 5B. Air Float Helper ----

/// Clamp `cx.air.dust` into `[0.0, 2.0]` (NaN/Inf -> default `1.0`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_clamp_dust(v: f32) -> f32 {
    if v.is_finite() { clamp_f32(v, 0.0, 2.0) } else { 1.0 }
}

// ---- 5C. GroundMist Float Kernels ----

/// Field corner along one axis for feet position (`GroundMist.CornerFor`), safe on NaN/Inf/huge coords.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_corner_for(feet: f32) -> i32 {
    if !feet.is_finite() {
        return -(MIST_SIDE / 2);
    }
    let snapped = floor_f32(feet / (MIST_SNAP as f32));
    // Guard against i32 overflow for huge coordinates.
    let lo = -100_000_000.0f32;
    let hi = 100_000_000.0f32;
    let s = clamp_f32(snapped, lo, hi) as i32;
    s * MIST_SNAP - (MIST_SIDE / 2)
}

/// Column index for world `(x, y)` or `-1` when unlaid/out-of-bounds/non-finite (`GroundMist.Column`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_column_f32(laid: bool, ox: i32, oy: i32, x: f32, y: f32) -> i32 {
    if !laid || !x.is_finite() || !y.is_finite() {
        return -1;
    }
    let fx = floor_f32(x);
    let fy = floor_f32(y);
    if fx < (i32::MIN as f32) || fx > (i32::MAX as f32) || fy < (i32::MIN as f32) || fy > (i32::MAX as f32) {
        return -1;
    }
    mist_cell_index(fx as i64, fy as i64, ox, oy).index
}

/// Half-metre fine-grid cell index for world `(x, y)` or `-1` (`GroundMist.FineFloorAt`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_fine_index_f32(laid: bool, ox: i32, oy: i32, x: f32, y: f32) -> i32 {
    if !laid || !x.is_finite() || !y.is_finite() {
        return -1;
    }
    let fx = floor_f32((x - (ox as f32)) * 2.0);
    let fy = floor_f32((y - (oy as f32)) * 2.0);
    if !fx.is_finite() || !fy.is_finite() || fx < 0.0 || fy < 0.0 || fx >= (MIST_FINE_SIDE as f32) || fy >= (MIST_FINE_SIDE as f32) {
        return -1;
    }
    mist_fine_index(fx as i64, fy as i64)
}

/// NaN-safe area fog depth (`GroundMist.AreaFog`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_area_level(on: bool, amount: f32) -> f32 {
    if !on || !amount.is_finite() {
        0.0
    } else {
        clamp_f32(amount * MIST_DEPTH_PER_AMOUNT, 0.0, MIST_MAX_AREA)
    }
}

/// NaN-safe headroom floor selector (`GroundMist.Raise`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_raise_floor(floor: &mut f32, z: f32, top: f32, surface: bool) -> bool {
    if !z.is_finite() || !top.is_finite() {
        return false;
    }
    if surface {
        if floor.is_nan() {
            return false;
        }
        if *floor <= top && z > top {
            return false;
        }
        if z <= *floor {
            return false;
        }
        *floor = z;
        return true;
    }
    if floor.is_nan() {
        *floor = z;
        return true;
    }
    let was_under = *floor <= top;
    let now_under = z <= top;
    if was_under && !now_under {
        return false;
    }
    if !was_under && now_under {
        *floor = z;
        return true;
    }
    if if was_under { z <= *floor } else { z >= *floor } {
        return false;
    }
    *floor = z;
    true
}

/// Compute face slope `(gx, gy)` and check against walkmesh/water slope limit (`GroundMist.TrySlope`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_try_slope(a: Vec3F, b: Vec3F, c: Vec3F, inv: f32, water: bool) -> Option<Vec2F> {
    if !v3_finite(a) || !v3_finite(b) || !v3_finite(c) || !inv.is_finite() {
        return None;
    }
    let sx = ((b.z - a.z) * (c.y - a.y) - (c.z - a.z) * (b.y - a.y)) * inv;
    let sy = ((c.z - a.z) * (b.x - a.x) - (b.z - a.z) * (c.x - a.x)) * inv;
    let sq = sx * sx + sy * sy;
    let max_sq = if water { MIST_WATER_MAX_SLOPE_SQ } else { MIST_MAX_SLOPE * MIST_MAX_SLOPE };
    if sq.is_finite() && sq <= max_sq {
        Some(Vec2F { x: sx, y: sy })
    } else {
        None
    }
}

/// Haul speed past grip threshold (`GroundMist.Hauls`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn mist_hauls(v: f32) -> f32 {
    if !v.is_finite() {
        0.0
    } else if v > MIST_GRIP {
        v - MIST_GRIP
    } else if v < -MIST_GRIP {
        v + MIST_GRIP
    } else {
        0.0
    }
}

/// Walker trailing eddy velocity (`GroundMist.Eddy`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn mist_eddy(rel: Vec2F, sign: f32) -> Vec2F {
    if !rel.x.is_finite() || !rel.y.is_finite() || !sign.is_finite() {
        return Vec2F { x: 0.0, y: 0.0 };
    }
    let k = sign * MIST_SWIRL * 2.0 * MIST_SWIRL_CORE / (rel.x * rel.x + rel.y * rel.y + MIST_SWIRL_CORE * MIST_SWIRL_CORE);
    Vec2F { x: -rel.y * k, y: rel.x * k }
}

/// Deterministic blast lobe phases seeded by world position (`GroundMist.Lobes`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_lobes_phases(at: Vec3F) -> [f32; 3] {
    let x = if at.x.is_finite() { clamp_f32(floor_f32(at.x * 4.0), -1e9, 1e9) as i32 as u32 } else { 0u32 };
    let y = if at.y.is_finite() { clamp_f32(floor_f32(at.y * 4.0), -1e9, 1e9) as i32 as u32 } else { 0u32 };
    let mut h = x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ 0x9E37_79B9;
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    let tau = core::f32::consts::TAU;
    [
        ((h & 0x3FF) as f32) / 1024.0 * tau,
        (((h >> 10) & 0x3FF) as f32) / 1024.0 * tau,
        (((h >> 20) & 0x3FF) as f32) / 1024.0 * tau,
    ]
}

/// Evaluate blast lobe unevenness in `[-1, 1]` (`Lobes.Of`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_lobes_of(phases: [f32; 3], angle: f32) -> f32 {
    if !angle.is_finite() {
        return 0.0;
    }
    (sin_f32(3.0 * angle + phases[0])
        + 0.7 * sin_f32(5.0 * angle + phases[1])
        + 0.5 * sin_f32(2.0 * angle + phases[2]))
        / 2.2
}

/// Compute `GroundMist.Air` substep count from `dt` and `air_top` without int32 overflow.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_air_substeps_f32(dt: f32, air_top: f32) -> usize {
    if !dt.is_finite() || dt <= 0.0 {
        return 1;
    }
    let top = if air_top.is_finite() && air_top > 0.0 { air_top } else { 0.0 };
    let raw = ceil_f32(max_f32(dt / MIST_AIR_STEP, top * dt / MIST_MAX_COURANT));
    let raw_i = if !raw.is_finite() || raw >= (MIST_AIR_MAX_SUBSTEPS as f32) {
        MIST_AIR_MAX_SUBSTEPS as i32
    } else if raw <= 1.0 {
        1
    } else {
        raw as i32
    };
    mist_air_substeps(raw_i)
}

/// One mass-conserving downhill flow step (`GroundMist.Flow`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_flow_step(
    depth: &[f32],
    floor: &[f32],
    link: &[u8],
    next: &mut [f32],
    mbox: MistBox,
    fbox: MistBox,
    flat: bool,
    dt: f32,
) -> MistStepOut {
    let empty_out = MistStepOut { sent: 0, _pad: [0; 3], next_box: mbox };
    if depth.len() < MIST_CELLS
        || floor.len() < MIST_CELLS
        || link.len() < MIST_CELLS
        || next.len() < MIST_CELLS
        || !dt.is_finite()
        || dt <= 0.0
    {
        return empty_out;
    }
    let full = MistBox { x0: 0, x1: MIST_SIDE - 1, y0: 0, y1: MIST_SIDE - 1 };
    let mb = mist_box_clamp(mbox.x0 as i64, mbox.x1 as i64, mbox.y0 as i64, mbox.y1 as i64, &full);
    let fb = mist_box_clamp(fbox.x0 as i64, fbox.x1 as i64, fbox.y0 as i64, fbox.y1 as i64, &full);
    if mist_box_is_empty(&mb) {
        return empty_out;
    }
    let rate = MIST_FLOW_RATE * dt;
    let mut sent = false;
    for y in (mb.y0 as usize)..=(mb.y1 as usize) {
        let row = y * MIST_SIDE_USIZE;
        for x in (mb.x0 as usize)..=(mb.x1 as usize) {
            let c = row + x;
            let d = depth[c];
            if !d.is_finite() || d <= 0.0 {
                continue;
            }
            let lk = link[c];
            if lk == 0 {
                next[c] += d;
                continue;
            }
            let f = if flat { 0.0 } else { floor[c] };
            let gain = min_f32(rate * d, MIST_MAX_SHARE);
            let d0 = if (lk & MIST_LINK_NEG_X) != 0 && x > 0 {
                (if flat { 0.0 } else { MIST_SLOPE_GAIN * (f - floor[c - 1]) }) + d - depth[c - 1]
            } else {
                0.0
            };
            let d1 = if (lk & MIST_LINK_POS_X) != 0 && x + 1 < MIST_SIDE_USIZE {
                (if flat { 0.0 } else { MIST_SLOPE_GAIN * (f - floor[c + 1]) }) + d - depth[c + 1]
            } else {
                0.0
            };
            let d2 = if (lk & MIST_LINK_NEG_Y) != 0 && y > 0 {
                (if flat { 0.0 } else { MIST_SLOPE_GAIN * (f - floor[c - MIST_SIDE_USIZE]) }) + d - depth[c - MIST_SIDE_USIZE]
            } else {
                0.0
            };
            let d3 = if (lk & MIST_LINK_POS_Y) != 0 && y + 1 < MIST_SIDE_USIZE {
                (if flat { 0.0 } else { MIST_SLOPE_GAIN * (f - floor[c + MIST_SIDE_USIZE]) }) + d - depth[c + MIST_SIDE_USIZE]
            } else {
                0.0
            };
            let s0 = if d0 > 0.0 { gain * d0 } else { 0.0 };
            let s1 = if d1 > 0.0 { gain * d1 } else { 0.0 };
            let s2 = if d2 > 0.0 { gain * d2 } else { 0.0 };
            let s3 = if d3 > 0.0 { gain * d3 } else { 0.0 };
            let send = s0 + s1 + s2 + s3;
            if !send.is_finite() || send <= 0.0 {
                next[c] += d;
                continue;
            }
            sent = true;
            let sc = if send > d { d / send } else { 1.0 };
            if send < d {
                next[c] += d - send;
            }
            if s0 > 0.0 {
                next[c - 1] += s0 * sc;
            }
            if s1 > 0.0 {
                next[c + 1] += s1 * sc;
            }
            if s2 > 0.0 {
                next[c - MIST_SIDE_USIZE] += s2 * sc;
            }
            if s3 > 0.0 {
                next[c + MIST_SIDE_USIZE] += s3 * sc;
            }
        }
    }
    let next_box = if sent {
        mist_box_clamp(
            (mb.x0 as i64) - 1,
            (mb.x1 as i64) + 1,
            (mb.y0 as i64) - 1,
            (mb.y1 as i64) + 1,
            &fb,
        )
    } else {
        mb
    };
    MistStepOut {
        sent: u8::from(sent),
        _pad: [0; 3],
        next_box,
    }
}

/// One wind-drift advection step (`GroundMist.Drift`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_drift_step(
    depth: &[f32],
    floor: &[f32],
    link: &[u8],
    next: &mut [f32],
    box_in: MistBox,
    area: f32,
    dt: f32,
    wind: Vec2F,
) -> bool {
    if depth.len() < MIST_CELLS
        || floor.len() < MIST_CELLS
        || link.len() < MIST_CELLS
        || next.len() < MIST_CELLS
        || !dt.is_finite()
        || dt <= 0.0
        || !wind.x.is_finite()
        || !wind.y.is_finite()
        || !area.is_finite()
    {
        return false;
    }
    let full = MistBox { x0: 0, x1: MIST_SIDE - 1, y0: 0, y1: MIST_SIDE - 1 };
    let b = mist_box_clamp(box_in.x0 as i64, box_in.x1 as i64, box_in.y0 as i64, box_in.y1 as i64, &full);
    if mist_box_is_empty(&b) {
        return false;
    }
    let fx = min_f32(abs_f32(wind.x) * dt, MIST_MAX_SHARE);
    let fy = min_f32(abs_f32(wind.y) * dt, MIST_MAX_SHARE);
    let sx: i32 = if wind.x < 0.0 { -1 } else { 1 };
    let sy: i32 = if wind.y < 0.0 { -1 } else { 1 };
    let mask_out_x = if sx > 0 { MIST_LINK_POS_X } else { MIST_LINK_NEG_X };
    let mask_in_x = if sx > 0 { MIST_LINK_NEG_X } else { MIST_LINK_POS_X };
    let mask_out_y = if sy > 0 { MIST_LINK_POS_Y } else { MIST_LINK_NEG_Y };
    let mask_in_y = if sy > 0 { MIST_LINK_NEG_Y } else { MIST_LINK_POS_Y };
    let edge_out_x = if sx > 0 { MIST_SIDE - 1 } else { 0 };
    let edge_in_x = if sx > 0 { 0 } else { MIST_SIDE - 1 };
    let edge_out_y = if sy > 0 { MIST_SIDE - 1 } else { 0 };
    let edge_in_y = if sy > 0 { 0 } else { MIST_SIDE - 1 };
    let has_x = fx > 0.0;
    let has_y = fy > 0.0;
    let mut sent = false;

    for y in b.y0..=b.y1 {
        let row = (y as usize) * MIST_SIDE_USIZE;
        let out_y = y == edge_out_y;
        let in_y = y == edge_in_y;
        for x in b.x0..=b.x1 {
            let c = row + (x as usize);
            if floor[c].is_nan() {
                next[c] = 0.0;
                continue;
            }
            let raw_d = depth[c];
            let d = if raw_d.is_finite() { max_f32(raw_d, 0.0) } else { 0.0 };
            let mut e = d;
            let lk = link[c];
            if has_x {
                if x == edge_out_x || (lk & mask_out_x) != 0 {
                    e -= fx * d;
                }
                if x == edge_in_x {
                    e += fx * max_f32(area, 0.0);
                } else if (lk & mask_in_x) != 0 {
                    let prev_c = (c as isize - sx as isize) as usize;
                    let pd = depth[prev_c];
                    if pd.is_finite() && pd > 0.0 {
                        e += fx * pd;
                    }
                }
            }
            if has_y {
                if out_y || (lk & mask_out_y) != 0 {
                    e -= fy * d;
                }
                if in_y {
                    e += fy * max_f32(area, 0.0);
                } else if (lk & mask_in_y) != 0 {
                    let prev_c = (c as isize - (sy as isize) * (MIST_SIDE_USIZE as isize)) as usize;
                    let pd = depth[prev_c];
                    if pd.is_finite() && pd > 0.0 {
                        e += fy * pd;
                    }
                }
            }
            e = if e.is_finite() { max_f32(e, 0.0) } else { 0.0 };
            if e != d {
                sent = true;
            }
            next[c] = e;
        }
    }
    sent
}

/// Decay thrown-up blast lift height (`GroundMist.LiftFalls`), NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_lift_falls_step(depth: &[f32], lift: &mut [f32], dt: f32) -> bool {
    if !dt.is_finite() || dt <= 0.0 {
        return false;
    }
    let n = depth.len().min(lift.len());
    let keep = exp_f32(-dt / MIST_LIFT_TAU);
    let mut any = false;
    for c in 0..n {
        let mut q = min_f32(lift[c] * keep, depth[c] * MIST_LIFT_CAP);
        if !q.is_finite() || q < MIST_TRACE {
            q = 0.0;
        }
        lift[c] = q;
        if q > 0.0 {
            any = true;
        }
    }
    any
}

/// One air advection carry step (`GroundMist.Air.Carry`), bounds-checked & mass-conserving.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_air_carry_step(
    floor: &[f32],
    link: &[u8],
    vx: &[f32],
    vy: &[f32],
    depth: &mut [f32],
    lift: &mut [f32],
    dd: &mut [f32],
    dq: &mut [f32],
    air_box: MistBox,
    h: f32,
) -> MistBox {
    if floor.len() < MIST_CELLS
        || link.len() < MIST_CELLS
        || vx.len() < MIST_CELLS
        || vy.len() < MIST_CELLS
        || depth.len() < MIST_CELLS
        || lift.len() < MIST_CELLS
        || dd.len() < MIST_CELLS
        || dq.len() < MIST_CELLS
        || !h.is_finite()
        || h <= 0.0
    {
        return mist_empty_box();
    }
    let full = MistBox { x0: 0, x1: MIST_SIDE - 1, y0: 0, y1: MIST_SIDE - 1 };
    let b = mist_box_clamp(
        (air_box.x0 as i64) - 1,
        (air_box.x1 as i64) + 1,
        (air_box.y0 as i64) - 1,
        (air_box.y1 as i64) + 1,
        &full,
    );
    if mist_box_is_empty(&b) {
        return b;
    }
    for y in (b.y0 as usize)..=(b.y1 as usize) {
        let row = y * MIST_SIDE_USIZE;
        for x in (b.x0 as usize)..=(b.x1 as usize) {
            let c = row + x;
            dd[c] = 0.0;
            dq[c] = 0.0;
        }
    }
    let edge = |a: usize, bb: usize, bit: u8, raw_u: f32, dd: &mut [f32], dq: &mut [f32]| {
        if raw_u == 0.0 || !raw_u.is_finite() || (link[a] & bit) == 0 {
            return;
        }
        let u = clamp_f32(raw_u, -MIST_MAX_COURANT, MIST_MAX_COURANT);
        let from = if u > 0.0 { a } else { bb };
        let au = abs_f32(u);
        let m = au * depth[from];
        let q = au * lift[from];
        let sign = if u > 0.0 { 1.0 } else { -1.0 };
        dd[a] -= sign * m;
        dd[bb] += sign * m;
        dq[a] -= sign * q;
        dq[bb] += sign * q;
    };
    for y in (b.y0 as usize)..=(b.y1 as usize) {
        let row = y * MIST_SIDE_USIZE;
        for x in (b.x0 as usize)..=(b.x1 as usize) {
            let c = row + x;
            if floor[c].is_nan() {
                continue;
            }
            if x < b.x1 as usize {
                edge(c, c + 1, MIST_LINK_POS_X, mist_hauls((vx[c] + vx[c + 1]) * 0.5) * h, dd, dq);
            }
            if y < b.y1 as usize {
                edge(
                    c,
                    c + MIST_SIDE_USIZE,
                    MIST_LINK_POS_Y,
                    mist_hauls((vy[c] + vy[c + MIST_SIDE_USIZE]) * 0.5) * h,
                    dd,
                    dq,
                );
            }
        }
    }
    for y in (b.y0 as usize)..=(b.y1 as usize) {
        let row = y * MIST_SIDE_USIZE;
        for x in (b.x0 as usize)..=(b.x1 as usize) {
            let c = row + x;
            depth[c] = max_f32(depth[c] + dd[c], 0.0);
            lift[c] = max_f32(lift[c] + dq[c], 0.0);
            dd[c] = 0.0;
            dq[c] = 0.0;
        }
    }
    b
}

/// One semi-Lagrangian air coast/drag step (`GroundMist.Air.Coast`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_air_coast_step(
    floor: &[f32],
    gx: &[f32],
    gy: &[f32],
    vx: &mut [f32],
    vy: &mut [f32],
    nx: &mut [f32],
    ny: &mut [f32],
    air_box: MistBox,
    h: f32,
) -> MistCoastOut {
    let still = MistCoastOut {
        any: 0,
        _pad: [0; 3],
        air_top: 0.0,
        air_box: mist_empty_box(),
    };
    if floor.len() < MIST_CELLS
        || gx.len() < MIST_CELLS
        || gy.len() < MIST_CELLS
        || vx.len() < MIST_CELLS
        || vy.len() < MIST_CELLS
        || nx.len() < MIST_CELLS
        || ny.len() < MIST_CELLS
        || !h.is_finite()
        || h <= 0.0
    {
        return still;
    }
    let full = MistBox { x0: 0, x1: MIST_SIDE - 1, y0: 0, y1: MIST_SIDE - 1 };
    let b = mist_box_clamp(air_box.x0 as i64, air_box.x1 as i64, air_box.y0 as i64, air_box.y1 as i64, &full);
    if mist_box_is_empty(&b) {
        return still;
    }
    let sample = |c: usize, sx: i32, sy: i32, vx: &[f32], vy: &[f32]| -> Vec2F {
        if sx < 0 || sx >= MIST_SIDE || sy < 0 || sy >= MIST_SIDE {
            return Vec2F { x: 0.0, y: 0.0 };
        }
        let at = (sy as usize) * MIST_SIDE_USIZE + (sx as usize);
        if at == c {
            return Vec2F { x: vx[at], y: vy[at] };
        }
        if floor[at].is_nan() {
            return Vec2F { x: 0.0, y: 0.0 };
        }
        let dx = ((at % MIST_SIDE_USIZE) as i32 - (c % MIST_SIDE_USIZE) as i32) as f32;
        let dy = ((at / MIST_SIDE_USIZE) as i32 - (c / MIST_SIDE_USIZE) as i32) as f32;
        let half = 0.5 * (gx[c] * dx + gy[c] * dy);
        let other = 0.5 * (gx[at] * dx + gy[at] * dy);
        if abs_f32(floor[c] + half - (floor[at] - other)) <= MIST_MAX_STEP {
            Vec2F { x: vx[at], y: vy[at] }
        } else {
            Vec2F { x: 0.0, y: 0.0 }
        }
    };

    for y in b.y0..=b.y1 {
        let row = (y as usize) * MIST_SIDE_USIZE;
        for x in b.x0..=b.x1 {
            let c = row + (x as usize);
            let cvx = vx[c];
            let cvy = vy[c];
            if floor[c].is_nan() || !cvx.is_finite() || !cvy.is_finite() || (cvx == 0.0 && cvy == 0.0) {
                nx[c] = 0.0;
                ny[c] = 0.0;
                continue;
            }
            let px = (x as f32) - cvx * h;
            let py = (y as f32) - cvy * h;
            let ix = clamp_f32(floor_f32(px), -1024.0, 1024.0) as i32;
            let iy = clamp_f32(floor_f32(py), -1024.0, 1024.0) as i32;
            let fx = px - (ix as f32);
            let fy = py - (iy as f32);
            let s00 = sample(c, ix, iy, vx, vy);
            let s10 = sample(c, ix + 1, iy, vx, vy);
            let s01 = sample(c, ix, iy + 1, vx, vy);
            let s11 = sample(c, ix + 1, iy + 1, vx, vy);
            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;
            let gx_v = s00.x * w00 + s10.x * w10 + s01.x * w01 + s11.x * w11;
            let gy_v = s00.y * w00 + s10.y * w10 + s01.y * w01 + s11.y * w11;
            let sp = sqrt_f32(gx_v * gx_v + gy_v * gy_v);
            let drag = 1.0 / (1.0 + h * (1.0 / MIST_AIR_TAU + MIST_AIR_QUAD * sp));
            nx[c] = gx_v * drag;
            ny[c] = gy_v * drag;
        }
    }

    let mut any = false;
    let mut top = 0.0f32;
    let mut nb = mist_empty_box();
    for y in b.y0..=b.y1 {
        let row = (y as usize) * MIST_SIDE_USIZE;
        for x in b.x0..=b.x1 {
            let c = row + (x as usize);
            let mut cvx = nx[c];
            let mut cvy = ny[c];
            let sp = sqrt_f32(cvx * cvx + cvy * cvy);
            if !sp.is_finite() || sp < MIST_AIR_REST {
                cvx = 0.0;
                cvy = 0.0;
            } else {
                any = true;
                if sp > top {
                    top = sp;
                }
                let pt = MistBox { x0: x, x1: x, y0: y, y1: y };
                mist_box_expand(&mut nb, &pt);
            }
            vx[c] = cvx;
            vy[c] = cvy;
        }
    }
    MistCoastOut {
        any: u8::from(any),
        _pad: [0; 3],
        air_top: top,
        air_box: nb,
    }
}

// ---- 5D. Anim & Behavior Float Kernels (Exact Parity) ----

/// Binary-search keyframe index and alpha (`AnimKeys.Key`), exact parity with `AnimMathCheck`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_key_sample(times: &[f32], t: f32) -> AnimKeyResult {
    let n = times.len();
    if n == 0 || !(t > times[0]) {
        return AnimKeyResult { idx: 0, alpha: 1.0 };
    }
    let mut lo: usize = 1;
    let mut hi: usize = n - 1;
    while lo <= hi {
        let mid = lo + ((hi - lo) >> 1);
        if times[mid] < t {
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }
    if lo >= n {
        return AnimKeyResult { idx: n as i32, alpha: 1.0 };
    }
    let t0 = times[lo - 1];
    let span = times[lo] - t0;
    if !(span > 0.0) || !span.is_finite() {
        return AnimKeyResult { idx: lo as i32, alpha: 1.0 };
    }
    AnimKeyResult {
        idx: lo as i32,
        alpha: (t - t0) / span,
    }
}

/// Engine `slerp(Quaternion a, Quaternion const& b, float w)` (`AnimKeys.Slerp` / `BehaviorMath.Slerp`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_slerp(mut a: QuatWxyz, b: QuatWxyz, w: f32) -> QuatWxyz {
    let mut d = behavior_quat_dot(a, b);
    if 0.0 > d {
        a.w = -a.w;
        a.x = -a.x;
        a.y = -a.y;
        a.z = -a.z;
        d = behavior_quat_dot(a, b);
    }
    let ad = abs_f32(d);
    if !(ad < 1.0) {
        return a;
    }
    let ang = acos_f32(ad);
    if ang == 0.0 {
        return a;
    }
    let s = sin_f32(ang);
    let ka = sin_f32(ang - w * ang) / s;
    let kb = sin_f32(w * ang) / s;
    QuatWxyz {
        w: a.w * ka + b.w * kb,
        x: a.x * ka + b.x * kb,
        y: a.y * ka + b.y * kb,
        z: a.z * ka + b.z * kb,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_identity() -> QuatWxyz {
    QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 }
}

/// Hamilton product in the engine's exact term grouping (`BehaviorMath.Mul`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_mul(a: QuatWxyz, b: QuatWxyz) -> QuatWxyz {
    QuatWxyz {
        w: ((a.w * b.w - a.x * b.x) - a.y * b.y) - a.z * b.z,
        x: (a.w * b.x + a.x * b.w + b.z * a.y) - a.z * b.y,
        y: (a.w * b.y - b.z * a.x) + a.y * b.w + b.x * a.z,
        z: ((a.w * b.z + a.x * b.y) - a.y * b.x) + a.z * b.w,
    }
}

/// Rotate `v` by `q` preserving the engine's three exact early-outs (`BehaviorMath.Rotate`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_rotate(q: QuatWxyz, v: Vec3F) -> Vec3F {
    if q.w == 1.0 {
        return v;
    }
    if v.x == 0.0 && v.y == 0.0 && v.z == 0.0 {
        return v;
    }
    if q.x == 0.0 && q.y == 0.0 && q.z == 0.0 {
        return v;
    }
    let xx = q.x * q.x;
    let yy = q.y * q.y;
    let zz = q.z * q.z;
    let xy = q.x * q.y;
    let xz = q.x * q.z;
    let yz = q.y * q.z;
    let wx = q.x * q.w;
    let wy = q.y * q.w;
    let wz = q.w * q.z;
    Vec3F {
        x: (1.0 - (yy + zz) * 2.0) * v.x + (xy - wz) * 2.0 * v.y + (xz + wy) * 2.0 * v.z,
        y: (wz + xy) * 2.0 * v.x + (1.0 - (zz + xx) * 2.0) * v.y + (yz - wx) * 2.0 * v.z,
        z: (xz - wy) * 2.0 * v.x + (wx + yz) * 2.0 * v.y + (1.0 - (xx + yy) * 2.0) * v.z,
    }
}

/// Degrees `qZ(yaw) * qX(pitch) * qY(roll)` skipping exact zeros (`BehaviorMath.YawPitchRoll`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn behavior_yaw_pitch_roll(yaw: f32, pitch: f32, roll: f32) -> QuatWxyz {
    let mut q = behavior_quat_identity();
    if yaw != 0.0 {
        let half = yaw * BEHAVIOR_DEG2RAD * 0.5;
        q = QuatWxyz { w: cos_f32(half), x: 0.0, y: 0.0, z: sin_f32(half) };
    }
    if pitch != 0.0 {
        let half = pitch * BEHAVIOR_DEG2RAD * 0.5;
        q = behavior_quat_mul(q, QuatWxyz { w: cos_f32(half), x: sin_f32(half), y: 0.0, z: 0.0 });
    }
    if roll != 0.0 {
        let half = roll * BEHAVIOR_DEG2RAD * 0.5;
        q = behavior_quat_mul(q, QuatWxyz { w: cos_f32(half), x: 0.0, y: sin_f32(half), z: 0.0 });
    }
    q
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_dot(a: QuatWxyz, b: QuatWxyz) -> f32 {
    a.w * b.w + a.x * b.x + a.y * b.y + a.z * b.z
}

/// Normalize quaternion; degenerate/NaN/Inf becomes identity (`BehaviorMath.Normalize`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_normalize(q: QuatWxyz) -> QuatWxyz {
    let len2 = q.w * q.w + q.x * q.x + q.y * q.y + q.z * q.z;
    if len2 == 1.0 {
        return q;
    }
    if !len2.is_finite() || !(len2 > 0.0) {
        return behavior_quat_identity();
    }
    let k = sqrt_f32(1.0 / len2);
    QuatWxyz { w: q.w * k, x: q.x * k, y: q.y * k, z: q.z * k }
}

/// Degrees about Z (`BehaviorMath.Yaw`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_yaw(q: QuatWxyz) -> f32 {
    let a = (q.y * q.x - q.z * q.w) * 2.0;
    let m = 1.0 - (q.x * q.x + q.z * q.z) * 2.0;
    if a == 0.0 && m == 0.0 { 0.0 } else { atan2_f32(-a, m) * BEHAVIOR_RAD2DEG }
}

/// Degrees about X (`BehaviorMath.Pitch`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_pitch(q: QuatWxyz) -> f32 {
    let up = (q.y * q.z + q.w * q.x) * 2.0;
    let a = (q.y * q.x - q.z * q.w) * 2.0;
    let m = 1.0 - (q.x * q.x + q.z * q.z) * 2.0;
    atan2_f32(up, sqrt_f32(a * a + m * m)) * BEHAVIOR_RAD2DEG
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn behavior_axis_angle(mut ax: f32, mut ay: f32, mut az: f32, degrees: f32) -> QuatWxyz {
    let len = sqrt_f32(ax * ax + ay * ay + az * az);
    if len > 0.0 {
        ax /= len;
        ay /= len;
        az /= len;
    }
    let half = degrees * BEHAVIOR_DEG2RAD * 0.5;
    let s = sin_f32(half);
    let c = cos_f32(half);
    QuatWxyz { w: c, x: ax * s, y: ay * s, z: az * s }
}

/// Degrees about Y (`BehaviorMath.Roll`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn behavior_quat_roll(q: QuatWxyz) -> f32 {
    let q1 = behavior_quat_mul(behavior_axis_angle(0.0, 0.0, 1.0, -behavior_quat_yaw(q)), q);
    let q2 = behavior_quat_mul(behavior_axis_angle(1.0, 0.0, 0.0, -behavior_quat_pitch(q1)), q1);
    let a = (q2.z * q2.x - q2.y * q2.w) * 2.0;
    let m = 1.0 - (q2.y * q2.y + q2.z * q2.z) * 2.0;
    atan2_f32(-a, m) * BEHAVIOR_RAD2DEG
}

/// `q * +Z` (`BehaviorMath.Forward`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_forward(q: QuatWxyz) -> Vec3F {
    Vec3F {
        x: (q.x * q.z + q.w * q.y) * 2.0,
        y: (q.y * q.z - q.w * q.x) * 2.0,
        z: 1.0 - (q.x * q.x + q.y * q.y) * 2.0,
    }
}

/// Engine `max(min(v, hi), lo)` deliberately returning `lo` when bounds are crossed (`BehaviorMath.Clamp`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_clamp(v: f32, lo: f32, hi: f32) -> f32 {
    max_f32(min_f32(v, hi), lo)
}

/// Engine round-half-up `(int)(v + 1000.5f) - 1000`, overflow-safe for NaN/Inf/huge inputs (`BehaviorMath.Round`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_round(v: f32) -> i32 {
    if !v.is_finite() {
        return if v.is_nan() { 0 } else if v > 0.0 { i32::MAX } else { i32::MIN };
    }
    if v >= 1e9 {
        return 1_000_000_000;
    }
    if v <= -1e9 {
        return -1_000_000_000;
    }
    let shifted = (v as f64) + 1000.5;
    (if shifted >= 0.0 { shifted as i64 } else { (shifted as i64) - 1 } - 1000) as i32
}

/// Bearing of direction in degrees (`+Y = 0`, `+X = -90`) (`BehaviorMath.YawOf`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_yaw_of(v: Vec3F) -> f32 {
    if v.y == 0.0 && v.x == 0.0 { 0.0 } else { atan2_f32(-v.x, v.y) * BEHAVIOR_RAD2DEG }
}

/// Cross product (`BehaviorMath.Cross`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_cross(a: Vec3F, b: Vec3F) -> Vec3F {
    v3_cross(a, b)
}

/// Exponential zoom (`BehaviorSolvers.Zoom`): `dist * 2^(-zoom_vel * dt * 0.5)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_zoom(dist: f32, zoom_vel: f32, dt: f32) -> f32 {
    if !dist.is_finite() || !zoom_vel.is_finite() || !dt.is_finite() {
        return if dist.is_finite() { dist } else { 0.0 };
    }
    let exp_arg = ((-zoom_vel * dt * 0.5) as f64) * core::f64::consts::LN_2;
    dist * (exp_f64(exp_arg) as f32)
}

/// Frame delta capped to `[0, MaxStep]` (`BehaviorSolvers.Step`), guarding negative/NaN `dt`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_step(dt: f32) -> f32 {
    if !dt.is_finite() || dt <= 0.0 {
        0.0
    } else {
        min_f32(dt, BEHAVIOR_MAX_STEP)
    }
}

/// Frame-rate independent lag factor `1 - 0.5^(dt * rate)` (`BehaviorSolvers.Lag`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_lag(rate: f32, dt: f32) -> f32 {
    if !rate.is_finite() || !dt.is_finite() || dt <= 0.0 || rate <= 0.0 {
        return 0.0;
    }
    1.0 - (exp_f64(-((dt * rate) as f64) * core::f64::consts::LN_2) as f32)
}

/// Camera focus interpolation step (`BehaviorSolvers.FocusStep`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_focus_step(focus: Vec3F, target: Vec3F, offset: Vec3F, a: f32) -> Vec3F {
    let keep = 1.0 - a;
    Vec3F {
        x: (target.x + offset.x) * a + focus.x * keep,
        y: (target.y + offset.y) * a + focus.y * keep,
        z: (target.z + offset.z) * a + focus.z * keep,
    }
}

/// Camera rig position `focus + dist * Forward(q)` (`BehaviorSolvers.Rig`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_rig(focus: Vec3F, dist: f32, q: QuatWxyz) -> Vec3F {
    let f = behavior_quat_forward(q);
    Vec3F {
        x: f.x * dist + focus.x,
        y: f.y * dist + focus.y,
        z: f.z * dist + focus.z,
    }
}

/// GUI-scaled point dividing X/Y by `scale` while guarding `scale == 0` / non-finite (`BehaviorSolvers.GuiScaled`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_gui_scaled(p: Vec3F, scale: f32) -> Vec3F {
    if !scale.is_finite() || scale == 0.0 {
        return p;
    }
    Vec3F { x: p.x / scale, y: p.y / scale, z: p.z }
}

/// Subwindow viewport pixel span (`BehaviorSolvers.ViewportSpan`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_viewport_span(lo: f32, hi: f32) -> i32 {
    if !lo.is_finite() || !hi.is_finite() {
        return 1;
    }
    behavior_viewport_span_clamp(behavior_round((hi - lo) / BEHAVIOR_GUI_UNIT))
}

/// Navigate forward & right basis at `yaw_deg` (`BehaviorSolvers.NavBasis`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_nav_basis(yaw_deg: f32) -> NavBasisResult {
    let rad = if yaw_deg.is_finite() { yaw_deg * BEHAVIOR_DEG2RAD } else { 0.0 };
    let s = sin_f32(rad);
    let c = cos_f32(rad);
    let fwd = Vec3F { x: -s, y: c, z: 0.0 };
    let right = behavior_cross(fwd, Vec3F { x: 0.0, y: 0.0, z: 1.0 });
    NavBasisResult { forward: fwd, right }
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn dangly_grid_topology_and_substeps_bounds() {
        let non_swing = dangly_grid_plan(false, 99, 99);
        assert_eq!(non_swing, DanglyGridPlan { columns: 1, segments: 1, joint_count: 2, bone_count: 2 });

        let max_swing = dangly_grid_plan(true, 1000, 1000);
        assert_eq!(max_swing, DanglyGridPlan { columns: 4, segments: 6, joint_count: 28, bone_count: 25 });
        assert_eq!(max_swing.joint_count as usize, DANGLY_MAX_JOINTS);
        assert_eq!(max_swing.bone_count as usize, DANGLY_MAX_BONES);

        // Float overflow bug fix: huge width/length must clamp to max, never wrap negative to 1.
        let huge = dangly_grid_plan_f32(true, 1e15, 1e12);
        assert_eq!(huge.columns, 4);
        assert_eq!(huge.segments, 6);
        assert_eq!(dangly_grid_plan_f32(true, f32::NAN, 1.0).columns, 1);

        assert_eq!(dangly_substep_count(-5), 1);
        assert_eq!(dangly_substep_count(0), 1);
        assert_eq!(dangly_substep_count(7), 7);
        assert_eq!(dangly_substep_count(999), DANGLY_MAX_SUBSTEPS);

        assert_eq!(vanilla_step_count(-1), 0);
        assert_eq!(vanilla_step_count(3), 3);
        assert_eq!(vanilla_step_count(99), VANILLA_MAX_STEPS);

        let parents = [-1, 0, 1];
        assert!(dangly_validate_topology(3, 1, 2, true, &parents));
        assert!(!dangly_validate_topology(3, 2, 2, true, &parents)); // 2*3 = 6 > 3
        assert!(!dangly_validate_topology(3, 1, 2, true, &[-1, 5, 1])); // OOB parent

        let mut first = [0u32; 4];
        let tot = dangly_gather_prefix_sums(&[10, 200, 100, 5], &mut first, DANGLY_MAX_PAIRS as u32);
        assert_eq!(first, [0, 10, 210, 256]);
        assert_eq!(tot, 256);
    }

    #[test]
    fn dangly_solvers_resist_nan_inf_zero_edges_and_extreme_dt() {
        // Air wind with Inf/NaN mean never returns NaN.
        let w_inf = dangly_air_at(Vec3F { x: 1.0, y: 2.0, z: 3.0 }, 1.0, Vec3F { x: f32::INFINITY, y: 0.0, z: 0.0 }, 1.0);
        assert_eq!(w_inf, v3_zero());
        let w_huge = dangly_air_sample_part(Vec3F { x: 1e7, y: -1e7, z: 0.0 }, 1e6, Vec3F { x: 3.5, y: 0.0, z: 0.0 }, 1.0);
        let at_p = dangly_air_at_part(&w_huge, Vec3F { x: 0.5, y: 0.5, z: 0.5 });
        assert!(v3_finite(at_p));

        // Body AddBox with degenerate/Inf box.
        let id = mat4_identity();
        let ok_box = dangly_body_add_box(Vec3F { x: -0.1, y: -0.1, z: -0.3 }, Vec3F { x: 0.1, y: 0.1, z: 0.3 }, &id, 0);
        assert_eq!(ok_box.accepted, 1);
        assert!((ok_box.radius - 0.1).abs() < 1e-6);
        let full_box = dangly_body_add_box(Vec3F { x: -0.1, y: -0.1, z: -0.3 }, Vec3F { x: 0.1, y: 0.1, z: 0.3 }, &id, DANGLY_MAX_CAPSULES);
        assert_eq!(full_box.accepted, 0);
        assert_eq!(full_box.dropped, 1);
        let nan_box = dangly_body_add_box(Vec3F { x: f32::NAN, y: 0.0, z: 0.0 }, Vec3F { x: 1.0, y: 1.0, z: 1.0 }, &id, 0);
        assert_eq!(nan_box.accepted, 0);

        // Zero-length segment in Within / Arc / Closest.
        assert_eq!(dangly_arc_xyzw(v3_zero(), Vec3F { x: 1.0, y: 0.0, z: 0.0 }), qxyzw_id());
        assert_eq!(dangly_within_cone(v3_zero(), Vec3F { x: 0.0, y: 0.0, z: -1.0 }, 0.5), v3_zero());
        let cl = dangly_body_closest(Vec3F { x: 1.0, y: 2.0, z: 3.0 }, Vec3F { x: 1.0, y: 2.0, z: 3.0 }, Vec3F { x: 5.0, y: 6.0, z: 7.0 });
        assert_eq!(cl, Vec3F { x: 1.0, y: 2.0, z: 3.0 });

        // DanglyJoints step with tiny strand knob (no Inf) and NaN wind/dt.
        let mut p = DanglyStepParams {
            part_world: mat4_identity(),
            mean: Vec3F { x: 3.5, y: 0.0, z: 0.0 },
            point: Vec3F { x: f32::NAN, y: 0.0, z: 0.0 },
            time: 1.0,
            field: 1.0,
            dt: 10.0,
            wind_gain: 1.0,
            tilt: 1.0,
            cage: 1.0,
            strand_knob: 1e-20,
            omega: 5.0,
            zeta: 0.1,
            air_gain: 1.0,
            cone: 1.2,
            rest_down: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
            hang: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
            class_id: DANGLY_CLASS_SWING,
            shear: 0,
            rig_strand: 1,
            worn: 1,
            columns: 1,
            segments: 2,
        };
        let rest = [
            Vec3F { x: 0.0, y: 0.0, z: 0.0 },
            Vec3F { x: 0.0, y: 0.0, z: -0.5 },
            Vec3F { x: 0.0, y: 0.0, z: -1.0 },
        ];
        let parent = [-1, 0, 1];
        let cap = [0.0, 0.3, 0.3];
        let diag = [Vec3F { x: 0.33, y: 0.33, z: 0.33 }; 3];
        let off = [v3_zero(); 3];
        let bjoint = [-1, 1, 2];
        let mut hdr = DanglyStateHeader { prev_scale: 1.0, ..Default::default() };
        let mut sx = [v3_zero(); 3];
        let mut sv = [v3_zero(); 3];
        let mut pub_x = [v3_zero(); 3];
        let mut targ = [v3_zero(); 3];
        let mut bones = [mat4_identity(); 3];

        // First call seeds.
        assert!(dangly_joints_step(
            &p, &rest, &parent, &cap, &diag, &off, &bjoint,
            &mut hdr, &mut sx, &mut sv, &mut pub_x, &mut targ,
            &[], &[], &[], &[], 0, &[], &[], &[], &[], 0,
            &[], &[], &[], 0, &mut bones,
        ));
        // Second call integrates with huge dt (clamped) & tiny strand_knob & NaN point wind -> finite!
        p.dt = 100.0;
        let _ = dangly_joints_step(
            &p, &rest, &parent, &cap, &diag, &off, &bjoint,
            &mut hdr, &mut sx, &mut sv, &mut pub_x, &mut targ,
            &[], &[], &[], &[], 0, &[], &[], &[], &[], 0,
            &[], &[], &[], 0, &mut bones,
        );
        for v in &sx {
            assert!(v3_finite(*v));
        }
        for v in &sv {
            assert!(v3_finite(*v));
        }

        // VanillaDangly with huge dt (`f32::MAX`) does not poison acc with NaN.
        let v_rest = [Vec3F { x: 0.0, y: 0.0, z: 0.0 }, Vec3F { x: 0.0, y: 0.0, z: 1.0 }];
        let v_cons = [0.0f32, 112.0];
        let mut v_hdr = VanillaStateHeader::default();
        let mut v_cur = [v3_zero(); 2];
        let mut v_prev = [v3_zero(); 2];
        let mut v_vel = [v3_zero(); 2];
        let mut v_dst = [v3_zero(); 2];
        let moved = vanilla_dangly_run(
            &v_rest, &v_cons, 0.3, 1.0, 0.8,
            &mut v_hdr, &mut v_cur, &mut v_prev, &mut v_vel,
            v3_zero(), qxyzw_id(), Vec3F { x: 1.0, y: 0.0, z: 0.0 }, f32::MAX, &mut v_dst,
        );
        assert!(moved.is_finite());
        assert!(v_hdr.acc.is_finite());
        for d in &v_dst {
            assert!(v3_finite(*d));
        }
    }

    #[test]
    fn air_places_parsing_precedence_and_epoch_transitions() {
        // Tile count overflow/negative guard
        assert_eq!(air_tile_count(-4, -4), 0);
        assert_eq!(air_tile_count(0, 10), 0);
        assert_eq!(air_tile_count(2000, 2000), 0);
        assert_eq!(air_tile_count(16, 12), 192);
        assert_eq!(air_tile_coords(25, 16), (9, 1));

        // Terrain tag matching with trailing '+' and mixed case
        assert!(air_terrain_matches(b"Trees+", b"trees"));
        assert!(air_terrain_matches(b"SWAMP", b"swamp"));
        assert!(!air_terrain_matches(b"Trees++", b"trees"));
        assert_eq!(air_classify_corner_tag(b"Forest+"), 1);
        assert_eq!(air_classify_corner_tag(b"LAVA"), 8);
        assert!(air_is_water_edge_tag(b"River+"));

        // Case-insensitive place token parsing (fixes C# case-sensitive Named() bug!)
        assert_eq!(air_parse_place_token(b"  Forest \n"), AIR_PLACE_FOREST);
        assert_eq!(air_parse_place_token(b"CRYPT"), AIR_PLACE_CRYPT);
        assert_eq!(air_parse_place_token(b"winter"), AIR_TOKEN_WINTER);
        assert_eq!(air_parse_place_token(b"auto"), AIR_TOKEN_AUTO);
        assert_eq!(air_parse_place_token(b"bogus"), AIR_TOKEN_UNKNOWN);

        // Stock tileset defaults & crypt tilesets
        assert_eq!(air_default_tileset_token(b"TCN01"), AIR_PLACE_CITY);
        assert_eq!(air_default_tileset_token(b"trs02"), AIR_TOKEN_WINTER);
        assert!(air_is_crypt_tileset(b"TDC01"));
        assert!(!air_is_crypt_tileset(b"tcn01"));

        // Precedence: held > table > featured; winter from trs02 + featured forest
        let sum = AirTileSummary {
            tile_count: 10,
            tree_tiles: 6,
            desert_tiles: 0,
            swamp_tiles: 0,
            has_lava: 0,
            has_water_corner: 1,
            has_water_edge: 0,
            has_snow: 0,
        };
        let look = air_resolve_look(0, false, false, AIR_TOKEN_AUTO, AIR_TOKEN_WINTER, &sum);
        assert_eq!(look, AirLookResult { place: AIR_PLACE_FOREST, winter: 1, water: 1, cave: 0 });
        let held_look = air_resolve_look(0, false, true, AIR_PLACE_DESERT, AIR_PLACE_CITY, &sum);
        assert_eq!(held_look.place, AIR_PLACE_DESERT);

        // Indoor cave vs artificial interior
        let cave_look = air_resolve_look(FLAG_INTERIOR | FLAG_NATURAL, false, false, AIR_TOKEN_AUTO, AIR_TOKEN_UNKNOWN, &AirTileSummary::default());
        assert_eq!(cave_look, AirLookResult { place: AIR_PLACE_CRYPT, winter: 0, water: 0, cave: 1 });
        let house_look = air_resolve_look(FLAG_INTERIOR, false, false, AIR_TOKEN_AUTO, AIR_TOKEN_UNKNOWN, &AirTileSummary::default());
        assert_eq!(house_look, AirLookResult { place: AIR_PLACE_NONE, winter: 0, water: 0, cave: 0 });

        // Epoch transitions
        let mut st = air_epoch_state_new();
        assert_eq!(st.epoch, 1);
        assert_eq!(st.has_loaded, 0);
        assert_eq!(air_epoch_enter(&mut st, 3, 64, 16), 2);
        assert_eq!(st.has_loaded, 1);
        assert_eq!(st.tile_count, 64);
        assert_eq!(air_epoch_reset(&mut st), 3);
        assert_eq!(st.has_loaded, 0);
        assert_eq!(st.tile_count, 0);
    }

    #[test]
    fn ground_mist_bounds_overflow_and_flow_mass_conservation() {
        // CornerFor & Column with extreme/NaN values never overflow
        assert_eq!(mist_corner_for(0.0), -128);
        assert_eq!(mist_corner_for(f32::NAN), -128);
        assert_eq!(mist_column_f32(true, -128, -128, f32::NAN, 0.0), -1);
        assert_eq!(mist_column_f32(true, i32::MIN, 0, 1e9, 0.0), -1);
        assert_eq!(mist_column_f32(true, -128, -128, 0.5, 0.5), 128 * 256 + 128);

        // Visual triangle span overflow guard (fixes C# i32 wx1 - wx0 wraparound!)
        assert!(!mist_vis_tri_span_ok(-2_000_000_000, 2_000_000_000, 0, 10));
        assert!(mist_vis_tri_span_ok(-100, 100, -50, 50));

        // Air substep clamp on huge/NaN dt
        assert_eq!(mist_air_substeps_f32(f32::NAN, 5.0), 1);
        assert_eq!(mist_air_substeps_f32(1e12, 10.0), MIST_AIR_MAX_SUBSTEPS);
        assert_eq!(mist_area_level(true, f32::NAN), 0.0);

        // Stamp wraparound
        assert_eq!(mist_next_stamp(i32::MAX - 1), (1, true));
        assert_eq!(mist_next_stamp(5), (6, false));

        // Flow mass conservation on a 3x3 linked flat patch
        let mut depth = vec![0.0f32; MIST_CELLS];
        let mut floor = vec![f32::NAN; MIST_CELLS];
        let mut link = vec![0u8; MIST_CELLS];
        let mut next = vec![0.0f32; MIST_CELLS];
        for y in 10..=12 {
            for x in 10..=12 {
                let c = y * MIST_SIDE_USIZE + x;
                floor[c] = 0.0;
                let mut lk = 0u8;
                if x > 10 { lk |= MIST_LINK_NEG_X; }
                if x < 12 { lk |= MIST_LINK_POS_X; }
                if y > 10 { lk |= MIST_LINK_NEG_Y; }
                if y < 12 { lk |= MIST_LINK_POS_Y; }
                link[c] = lk;
            }
        }
        depth[11 * MIST_SIDE_USIZE + 11] = 1.0;
        let b = MistBox { x0: 10, x1: 12, y0: 10, y1: 12 };
        let out = mist_flow_step(&depth, &floor, &link, &mut next, b, b, true, 0.5);
        assert_eq!(out.sent, 1);
        let mass: f32 = next.iter().sum();
        assert!((mass - 1.0).abs() < 1e-6);
    }

    #[test]
    fn behavior_and_anim_parity_and_edge_cases() {
        // Anim lower bound & key sampling
        let sorted = [10i64, 20, 20, 40];
        assert_eq!(anim_lower_bound_i64(&sorted, 5), 0);
        assert_eq!(anim_lower_bound_i64(&sorted, 20), 1);
        assert_eq!(anim_lower_bound_i64(&sorted, 41), 4);

        let times = [0.0f32, 1.0, 1.0, 2.0];
        assert_eq!(anim_key_sample(&times, 0.0), AnimKeyResult { idx: 0, alpha: 1.0 });
        assert_eq!(anim_key_sample(&times, 0.5), AnimKeyResult { idx: 1, alpha: 0.5 });
        assert_eq!(anim_key_sample(&times, 3.0), AnimKeyResult { idx: 4, alpha: 1.0 });
        assert_eq!(anim_key_sample(&[], 1.0), AnimKeyResult { idx: 0, alpha: 1.0 });

        // Morph frames: all 8 AnimMathCheck rows + negative/zero tf safety
        let rows = [
            (2, 8, 8, 2, 1, 2, 1),
            (7, 8, 8, 7, 0, 7, 0),
            (99, 8, 8, 7, 0, 7, 0),
            (-3, 8, 8, 0, 0, 0, 1),
            (-3, 0, 8, -3, 0, 0, 0),
            (2, 0, 8, 2, 0, 2, 1),
            (12, 4, 16, 3, 0, 3, 1),
            (99, 4, 2, 3, 0, 1, 0),
        ];
        for (f, vf, tf, p, lp, u, lu) in rows {
            let r = anim_morph_frames(f, vf, tf);
            assert_eq!((r.pos_frame, r.lerp_pos, r.uv_frame, r.lerp_uv), (p, lp, u, lu));
        }
        // Bug fix: tf == 0 never yields uv_frame == -1
        let zero_tf = anim_morph_frames(2, 4, 0);
        assert_eq!(zero_tf.uv_frame, 0);
        assert_eq!(zero_tf.lerp_uv, 0);

        // Parent chain cycle detection
        let tree = [-1, 0, 1, 2];
        let ok_walk = anim_walk_parent_chain(&tree, 3, 16);
        assert_eq!((ok_walk.hops, ok_walk.reached_root, ok_walk.cyclic_or_oob), (4, 1, 0));
        let cyclic = [1, 2, 0];
        let cyc_walk = anim_walk_parent_chain(&cyclic, 0, 16);
        assert_eq!((cyc_walk.hops, cyc_walk.reached_root, cyc_walk.cyclic_or_oob), (3, 0, 1));

        // BehaviorMath & BehaviorSolvers parity checks
        let q = behavior_yaw_pitch_roll(37.0, 21.0, 24.0);
        assert!((behavior_quat_yaw(q) - 37.0).abs() < 2e-4);
        assert!((behavior_quat_pitch(q) - 21.0).abs() < 2e-4);
        assert!((behavior_quat_roll(q) - 24.0).abs() < 2e-4);
        assert_eq!(behavior_clamp(5.0, 10.0, 0.0), 10.0);
        assert_eq!(behavior_round(0.5), 1);
        assert_eq!(behavior_round(-0.5), 0);
        assert_eq!(behavior_round(-1.5), -1);
        assert_eq!(behavior_round(f32::NAN), 0);
        assert!((behavior_zoom(8.0, 2.0, 1.0) - 4.0).abs() < 1e-5);
        assert!((behavior_lag(1.0, 2.0) - 0.75).abs() < 1e-5);
        assert_eq!(behavior_step(-1.0), 0.0);
        assert_eq!(behavior_step(1.1), 0.1);
        assert_eq!(behavior_gui_scaled(Vec3F { x: 10.0, y: 20.0, z: 3.0 }, 0.0), Vec3F { x: 10.0, y: 20.0, z: 3.0 });
        assert_eq!(behavior_viewport_span(0.0, 6.4), 640);
        assert_eq!(behavior_viewport_span(5.0, 1.0), 1);
        let nav = behavior_nav_basis(90.0);
        assert!((nav.forward.x + 1.0).abs() < 1e-5 && (nav.right.y - 1.0).abs() < 1e-5);
    }

    #[test]
    fn dangly_joints_step_worn_strand_body_count_zero_not_caged_and_topology_acyclic() {
        // Topological acyclicity check: reject self-loop and forward-parent cycle.
        assert!(dangly_validate_topology(3, 1, 2, true, &[-1, 0, 1]));
        assert!(!dangly_validate_topology(2, 1, 1, false, &[0, 0])); // self-loop on 0
        assert!(!dangly_validate_topology(3, 1, 2, true, &[-1, 1, 1])); // self-loop on 1
        assert!(!dangly_validate_topology(3, 1, 2, true, &[-1, 2, 1])); // forward parent / cycle

        // Worn strand with body_count == 0 must NOT be caged when rig_strand == 1 and strand_knob > 0,
        // while rig_strand == 0, strand_knob == 0.0, or strand_knob == NaN MUST be caged.
        let run_case = |rig_strand: u8, strand_knob: f32| -> f32 {
            let mut p = DanglyStepParams {
                part_world: mat4_identity(),
                mean: Vec3F { x: 18.0, y: 0.0, z: 0.0 },
                point: Vec3F::default(),
                time: 0.0,
                field: 1.0,
                dt: 0.05,
                wind_gain: 1.0,
                tilt: 1.0,
                cage: 1.0,
                strand_knob,
                omega: 4.0,
                zeta: 0.1,
                air_gain: 1.0,
                cone: 1.35,
                rest_down: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
                hang: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
                class_id: DANGLY_CLASS_SWING,
                shear: 0,
                rig_strand,
                worn: 1,
                columns: 1,
                segments: 1,
            };
            let rest = [Vec3F { x: 0.0, y: 0.0, z: 0.0 }, Vec3F { x: 0.0, y: 0.0, z: -1.0 }];
            let parent = [-1, 0];
            let cap = [0.0, 0.05]; // tight cage of 0.05m
            let diag = [Vec3F { x: 0.5, y: 0.5, z: 0.5 }; 2];
            let off = [v3_zero(); 2];
            let bjoint = [-1, 1];
            let mut hdr = DanglyStateHeader { prev_scale: 1.0, ..Default::default() };
            let mut sx = [v3_zero(); 2];
            let mut sv = [v3_zero(); 2];
            let mut pub_x = [v3_zero(); 2];
            let mut targ = [v3_zero(); 2];
            let mut bones = [mat4_identity(); 2];
            assert!(dangly_joints_step(
                &p, &rest, &parent, &cap, &diag, &off, &bjoint,
                &mut hdr, &mut sx, &mut sv, &mut pub_x, &mut targ,
                &[], &[], &[], &[], 0, &[], &[], &[], &[], 0,
                &[], &[], &[], 0, &mut bones,
            ));
            for step in 1..=20 {
                p.time = step as f32 * 0.05;
                let _ = dangly_joints_step(
                    &p, &rest, &parent, &cap, &diag, &off, &bjoint,
                    &mut hdr, &mut sx, &mut sv, &mut pub_x, &mut targ,
                    &[], &[], &[], &[], 0, &[], &[], &[], &[], 0,
                    &[], &[], &[], 0, &mut bones,
                );
            }
            v3_len(v3_sub(sx[1], rest[1]))
        };

        let free_excursion = run_case(1, 1.0);
        let non_strand = run_case(0, 1.0);
        let zero_knob = run_case(1, 0.0);
        let nan_knob = run_case(1, f32::NAN);

        assert!(free_excursion > 0.15, "worn strand with body_count=0 must swing past 0.05 cage, got {free_excursion}");
        assert!(non_strand <= 0.055, "rig_strand=0 must stay caged, got {non_strand}");
        assert!(zero_knob <= 0.055, "strand_knob=0 must stay caged, got {zero_knob}");
        assert!(nan_knob <= 0.055, "strand_knob=NaN must stay caged, got {nan_knob}");
    }

    #[test]
    fn vanilla_dangly_run_nan_inf_teleport_blown_and_exact_max_steps() {
        let rest = [Vec3F { x: 0.0, y: 0.0, z: 0.0 }, Vec3F { x: 0.0, y: 0.0, z: 1.0 }];
        let cons = [0.0f32, 100.0];
        let mut hdr = VanillaStateHeader::default();
        let mut cur = [v3_zero(); 2];
        let mut prev = [v3_zero(); 2];
        let mut vel = [v3_zero(); 2];
        let mut dst = [v3_zero(); 2];

        // Seed + normal step with NaN wind -> stays finite.
        let m0 = vanilla_dangly_run(
            &rest, &cons, 0.3, 1.0, 0.8,
            &mut hdr, &mut cur, &mut prev, &mut vel,
            v3_zero(), qxyzw_id(), Vec3F { x: f32::NAN, y: f32::INFINITY, z: 0.0 }, 0.02, &mut dst,
        );
        assert!(m0.is_finite());
        assert!(v3_finite(dst[1]));

        // Poison state with NaN cur/vel/dst, then step with exact VANILLA_MAX_STEPS * VANILLA_STEP_DT.
        cur[1] = Vec3F { x: f32::NAN, y: 0.0, z: 0.0 };
        vel[1] = Vec3F { x: f32::INFINITY, y: 0.0, z: 0.0 };
        dst[1] = Vec3F { x: f32::NAN, y: 0.0, z: 0.0 };
        hdr.acc = 0.0;
        let m1 = vanilla_dangly_run(
            &rest, &cons, 0.3, 1.0, 0.8,
            &mut hdr, &mut cur, &mut prev, &mut vel,
            Vec3F { x: 0.1, y: 0.0, z: 0.0 }, qxyzw_id(),
            Vec3F { x: 2.0, y: 0.0, z: 0.0 },
            (VANILLA_MAX_STEPS as f32) * VANILLA_STEP_DT,
            &mut dst,
        );
        assert!(m1.is_finite());
        assert!(v3_finite(cur[1]) && v3_finite(vel[1]) && v3_finite(dst[1]));
        assert!(hdr.acc < VANILLA_STEP_DT && hdr.acc >= 0.0);

        // NaN world_pos triggers teleport reset to rest & returns +Inf, keeping finite vel (stock parity)
        // while sanitizing any non-finite vel.
        let kept_vel = vel[1];
        vel[0] = Vec3F { x: f32::NAN, y: 0.0, z: 0.0 };
        let m2 = vanilla_dangly_run(
            &rest, &cons, 0.3, 1.0, 0.8,
            &mut hdr, &mut cur, &mut prev, &mut vel,
            Vec3F { x: f32::NAN, y: 0.0, z: 0.0 }, qxyzw_id(),
            v3_zero(), 0.05, &mut dst,
        );
        assert!(m2.is_infinite());
        assert_eq!(dst[1].z, rest[1].z);
        assert_eq!(vel[0].x, 0.0);
        assert_eq!(vel[1], kept_vel);
        assert!(v3_finite(hdr.prev_pos));

        // Blown displacement resets to rest and zeroes velocity.
        let m3 = vanilla_dangly_run(
            &rest, &cons, 1000.0, 1.0, 0.8,
            &mut hdr, &mut cur, &mut prev, &mut vel,
            v3_zero(), qxyzw_id(),
            Vec3F { x: 1e6, y: 0.0, z: 0.0 }, 0.05, &mut dst,
        );
        assert!(m3.is_finite());
        assert_eq!(cur[1].x, rest[1].x);
        assert_eq!(vel[1].x, 0.0);
    }

    #[test]
    fn anim_key_sample_duplicate_timestamps_nan_and_slerp_antipodal() {
        // Duplicate timestamps must never produce NaN alpha.
        let dup = [0.0f32, 1.0, 1.0, 2.0];
        let r = anim_key_sample(&dup, 1.0);
        assert_eq!(r.idx, 1);
        assert!(r.alpha.is_finite());

        // Zero-span bracket directly hit (strictly greater than previous, equal to dup).
        let dup_zero = [0.0f32, 0.0, 1.0];
        let r0 = anim_key_sample(&dup_zero, 0.0);
        assert_eq!(r0, AnimKeyResult { idx: 0, alpha: 1.0 });

        // Out-of-order / descending timestamps (corrupted MDL) never divide by zero or produce NaN.
        let bad = [0.0f32, 2.0, 2.0, 2.0];
        let rb = anim_key_sample(&bad, 2.0);
        assert!(rb.alpha.is_finite());
        let rnan = anim_key_sample(&dup, f32::NAN);
        assert_eq!(rnan, AnimKeyResult { idx: 0, alpha: 1.0 });
        let rnan_arr = anim_key_sample(&[f32::NAN, 1.0], 0.5);
        assert_eq!(rnan_arr, AnimKeyResult { idx: 0, alpha: 1.0 });

        // Antipodal quaternion slerp takes shortest arc (negates a when dot < 0).
        let qa = QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };
        let qb = QuatWxyz { w: -1.0, x: 0.0, y: 0.0, z: 0.0 };
        let mid = anim_slerp(qa, qb, 0.5);
        let norm = sqrt_f32(mid.w * mid.w + mid.x * mid.x + mid.y * mid.y + mid.z * mid.z);
        assert!((norm - 1.0).abs() < 1e-5);
    }

    #[test]
    fn mist_drift_carry_coast_nan_floor_and_edge_safety() {
        let mut depth = vec![0.0f32; MIST_CELLS];
        let mut floor = vec![f32::NAN; MIST_CELLS];
        let mut link = vec![0u8; MIST_CELLS];
        let mut next = vec![99.0f32; MIST_CELLS];
        let c0 = 5 * MIST_SIDE_USIZE + 5;
        let c1 = 5 * MIST_SIDE_USIZE + 6;
        floor[c0] = 0.0;
        floor[c1] = 0.0;
        link[c0] = MIST_LINK_POS_X;
        link[c1] = MIST_LINK_NEG_X;
        depth[c0] = f32::NAN; // poisoned cell must sanitize to 0
        depth[c1] = 1.0;

        let b = MistBox { x0: 4, x1: 6, y0: 5, y1: 5 };
        let _ = mist_drift_step(&depth, &floor, &link, &mut next, b, 0.2, 0.25, Vec2F { x: 1.0, y: 0.0 });
        // NaN floor cell at (4, 5) explicitly zeroed (not stale 99.0).
        assert_eq!(next[5 * MIST_SIDE_USIZE + 4], 0.0);
        // Poisoned depth[c0] never propagates NaN into next[c0] or next[c1].
        assert!(next[c0].is_finite() && next[c0] >= 0.0);
        assert!(next[c1].is_finite() && next[c1] >= 0.0);

        // Air carry and coast with NaN velocity sanitize cleanly.
        let mut vx = vec![0.0f32; MIST_CELLS];
        let mut vy = vec![0.0f32; MIST_CELLS];
        let gx = vec![0.0f32; MIST_CELLS];
        let gy = vec![0.0f32; MIST_CELLS];
        let mut lift = vec![0.2f32; MIST_CELLS];
        let mut dd = vec![0.0f32; MIST_CELLS];
        let mut dq = vec![0.0f32; MIST_CELLS];
        let mut nx = vec![0.0f32; MIST_CELLS];
        let mut ny = vec![0.0f32; MIST_CELLS];
        depth[c0] = 0.5;
        vx[c0] = f32::NAN;
        vx[c1] = 2.0;
        let _ = mist_air_carry_step(&floor, &link, &vx, &vy, &mut depth, &mut lift, &mut dd, &mut dq, b, 0.1);
        assert!(depth[c0].is_finite() && depth[c1].is_finite());
        let coast = mist_air_coast_step(&floor, &gx, &gy, &mut vx, &mut vy, &mut nx, &mut ny, b, 0.1);
        assert_eq!(vx[c0], 0.0);
        assert!(coast.air_top.is_finite());
    }
}
