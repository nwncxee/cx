//! Shared constants, C-ABI POD structs, and Verus specifications for `alloy::sims`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use crate::services::sound::{FLAG_INTERIOR, FLAG_NATURAL, FLAG_UNDERGROUND};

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
pub const MIST_MAX_SOURCES: usize = 2048;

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

/// The engine's own degree/radian constants (`DegToRad` @0x5b3100 and the literal `57.295776` its Euler extractors
/// multiply by), not `180/pi` to the last bit.
pub const BEHAVIOR_DEG2RAD: f32 = 0.017_453_292;
/// See [`BEHAVIOR_DEG2RAD`].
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
