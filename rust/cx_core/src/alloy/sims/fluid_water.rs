//! Verus-verified fluid water simulation controller, clipmap stepper, UBO slice layout,
//! FFT wind-change detector, and crack-free longest-edge water mesh subdivider
//! (`managed/Alloy/Pass/FluidWater.cs`).
//!
//! All discrete control invariants — quality tier specs, microsecond fixed-dt substep
//! accumulation, integer clipmap texel shifts, per-substep flag isolation, 256-byte UBO
//! slice alignment, subdivision capacity/stride bounds, and quantized FFT wind-dirty
//! detection — are deductively proved in Verus under `cfg(verus_keep_ghost)`.

use core::cmp::Ordering;

use crate::math::{clamp_f32, sqrt_f32};
use crate::math::floor_f32;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUALITY_LOW: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUALITY_MEDIUM: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUALITY_HIGH: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_MOVERS: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_WATERFALLS: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FFT_SIZE: u32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FFT_TILES: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PARTICLES: u32 = 8192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SUBSTEPS_CAP: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FIXED_DT_US: u32 = 16_666;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_FRAME_DT_US: u32 = 100_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SNAP_METERS: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CELL_COORD: i32 = 1_000_000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_RESET: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_SPLASHES: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_FFT_READY: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_OBS_READY: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_NS_READY: i32 = 32;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NS_GRID_SIZE: u32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NS_SOR_SWEEPS_LOW: u32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NS_SOR_SWEEPS_MED: u32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NS_SOR_SWEEPS_HIGH: u32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NS_SOR_SWEEPS_MIN: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NS_SOR_SWEEPS_MAX: u32 = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UBO_ALIGN: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_UBO_BLOCK_BYTES: usize = 1_048_576;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLUID_BLOCK_BYTES: usize = 960;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLUID_PART_BYTES: usize = 48;

// ---- MTR opt-in river & fluid flow parameter domains (Verus-verified) ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_SPACE_CHANNEL: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_SPACE_LOCAL: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_SPACE_WORLD: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_SPACE_UV: u32 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_FIELD_SIZE: u32 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_SOLVER_ITERS: u32 = 96;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_MODE_AUTO: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_MODE_CALM: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_MODE_RIVER: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_MODE_OCEAN: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_MODE_WATERFALL: u32 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOW_AUTO_RIVER_SPEED_MILLI: u32 = 50;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SUBDIV_MAX_DEPTH: u32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SUBDIV_MIN_EDGE_MM: u32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SUBDIV_MAX_EDGE_MM: u32 = 10_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SUBDIV_VERT_BYTES: usize = 36;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SUBDIV_MIN_STRIDE_FLOATS: u32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SUBDIV_MAX_OUT_TRIS: u32 = 1_431_655_765;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FFT_WIND_QUANT_THRESHOLD: i32 = 25;

// ---- Submersion wetness & drying constants (Verus-verified integer domains) ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_WET_OBJECTS: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_SOAK_DURATION_MS: u32 = 500;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_DRY_DURATION_MS: u32 = 60_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_SOAK_RATE: u32 = 120;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_LEVEL_MAX: u32 = 60_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_MAX_DT_MS: u32 = 1_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_QUANT_MAX: u32 = 63;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_TOP_Z_BIAS: i32 = 8_192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_TOP_Z_MAX: u32 = 16_383;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_TOP_Z_STEP_MM: i32 = 50;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_TOP_Z_MIN_MM: i32 = -409_600;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_TOP_Z_MAX_MM: i32 = 409_550;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_SUBMERGE_MIN_MM: i32 = 50;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_CAPILLARY_MARGIN_MM: u32 = 150;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_MAX_LINE_REL_MM: u32 = 2_200;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_DRIP_MIN_LEVEL: u32 = 4_800;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_EXT2_BASE_MASK: u32 = 0xFu32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WET_EXT2_F32_EXACT_LIMIT: u32 = 16_777_216u32;

// ---- Underwater camera & half-submerged split-lens constants (Verus-verified integer domains) ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LENS_WET_MAX_MS: u32 = 4_500;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LENS_SOAK_RATE: u32 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LENS_SUBMERGE_THRESHOLD_MILLI: u32 = 50;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAM_UNDERWATER_MARGIN_MM: i32 = 200;

// ---- Wave buoyancy & bobbing constants (Verus-verified integer domains) ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BUOYANCY_OBJECTS: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CREATURE_BOB_DEPTH_NUM: u32 = 75;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CREATURE_BOB_RAMP_FULL_NUM: u32 = 95;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CREATURE_BOB_DEPTH_DEN: u32 = 100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CREATURE_HEIGHT_MIN_MM: u32 = 400;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CREATURE_HEIGHT_MAX_MM: u32 = 6_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUOYANCY_STRENGTH_MAX_MILLI: u32 = 2_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUOYANCY_MAX_BOB_MM: i32 = 1_500;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUOYANCY_MAX_TILT_MILLIRAD: u32 = 260;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUOYANCY_MODEL_MAX_BYTES: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUOYANCY_2DA_MAX_BYTES: usize = 8 * 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_2DA_MAX_BYTES: usize = 4 * 1024 * 1024;
pub const WATER_BODY_TOUCH_EPS_M: f32 = 0.25;
pub const WATER_BODY_Z_EPS_M: f32 = 0.35;
pub const WATER_ROW_Z_TOL_M: f32 = 1.25;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_MODE_OPTOUT: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_Z: u32 = 1 << 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_MODE: u32 = 1 << 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_FLOW: u32 = 1 << 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_TURB: u32 = 1 << 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_FOAM: u32 = 1 << 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_BUOY: u32 = 1 << 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_SPEED: u32 = 1 << 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_VISC: u32 = 1 << 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_THICK: u32 = 1 << 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_CLARITY: u32 = 1 << 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WATER_ROW_HAS_TEXTURE: u32 = 1 << 10;

pub const OCEAN_L0_M: f32 = 48.0;
pub const OCEAN_L1_M: f32 = 9.0;
pub const OCEAN_CHOP_SCALE: f32 = 1.15;
pub const OBS_Z_BELOW_M: f32 = 6.0;
pub const OBS_Z_ABOVE_M: f32 = 10.0;

// ---- 3D waterline wall-slice rasterizer constants (Verus-verified integer domains) ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_WALL_SLICE_RES: u32 = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_WALL_SLICE_CELLS: usize = 262_144;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_WALL_HEIGHT_STEP_MM: u32 = 25;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_WALL_HEIGHT_MAX_MM: u32 = 6_375;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_WALL_SLICE_MIN_STRIDE: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_WALL_SLICE_MAX_STRIDE: u32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_WALL_SLICE_MAX_STEPS: u32 = 2_048;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_OPENNESS_DIFF_SWEEPS: u32 = 48;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_OPENNESS_DIFF_RAW_MAX_Q: u32 = 1_023;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_OPENNESS_DIFF_MASK_MAX: u32 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBS_OPENNESS_DIFF_META_MAX: u32 = 16_384;

pub const OBS_SLAB_ABOVE_M: f32 = 0.60;
pub const OBS_WALL_SLICE_Z_EPS_M: f32 = 0.02;
pub const OBS_WALL_BAND_PAD_M: f32 = 0.50;

const FIXED_DT_SEC: f32 = 1.0 / 60.0;

/// Verified quality tier ripple grid, coverage, substep, particle, clipmap-snap, and water mesh
/// target edge length (`max_edge_mm`) parameters.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct QualitySpec {
    pub grid_size: u32,
    pub world_span_m: u32,
    pub max_substeps: u32,
    pub particle_cap: u32,
    pub snap_cells: u32,
    pub max_edge_mm: u32,
}

/// Verified fixed-timestep accumulator step result.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SubstepResult {
    pub substeps: u32,
    pub new_accum_us: u32,
}

/// Verified integer clipmap recentering result.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ClipmapStep {
    pub origin_cell_x: i32,
    pub origin_cell_y: i32,
    pub shift_x: i32,
    pub shift_y: i32,
    pub reset: bool,
    pub moved: bool,
}

/// Verified per-substep texel shift and flag bitmask.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SubstepControl {
    pub shift_x: i32,
    pub shift_y: i32,
    pub flags: i32,
}

/// Subdivided water surface vertex matching Alloy's `cx_flwater_vs` layout (36 bytes = 9 `f32`s).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SubdivWaterVert {
    pub px: f32,
    pub py: f32,
    pub pz: f32,
    pub u: f32,
    pub v: f32,
    pub nx: f32,
    pub ny: f32,
    pub nz: f32,
    pub draw_slot: f32,
}

/// Per-frame simulation summary returned across FFI to `FluidWater.cs`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FluidFrameSummary {
    pub grid_size: u32,
    pub world_span_m: u32,
    pub particle_cap: u32,
    pub substeps: u32,
    pub max_edge_mm: u32,
    pub origin_wx: f32,
    pub origin_wy: f32,
    pub shift_x: i32,
    pub shift_y: i32,
    pub needs_reset: u8,
    pub fft_init_dirty: u8,
    pub fft_ready: u8,
    pub quality_changed: u8,
    pub obs_dirty: u8,
    pub obs_ready: u8,
    pub ns_ready: u8,
    pub _pad1: u8,
}

/// Exact 960-byte (`(9 + 32 + 1 + 16 + 2) * 16`) std140 UBO matching GLSL `CxFluid` (`cx_fluidblk.glsl`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FluidBlockRaw {
    /// `(origin_wx, origin_wy, world_span_m, inv_span)` -> `uFlOrigin`
    pub origin: [f32; 4],
    /// `(substep_dt_sec, sim_time_sec, cell_size_m, rain_rate)` -> `uFlTime`
    pub time: [f32; 4],
    /// `(shift_x, shift_y, grid_size, inv_grid)` -> `uFlShift`
    pub shift: [f32; 4],
    /// `(wind_dir_x, wind_dir_y, wind_speed, wave_height_scale)` -> `uFlWind`
    pub wind: [f32; 4],
    /// `(clarity, caustics, foam, splash_strength)` -> `uFlLook`
    pub look: [f32; 4],
    /// `(mover_count, particle_cap, flags, frame_seed)` -> `uFlCounts`
    pub counts: [i32; 4],
    /// `(ocean_l0_m, ocean_l1_m, chop_scale, ref_water_z)` -> `uFlOcean`
    pub ocean: [f32; 4],
    /// `(obs_min_x, obs_min_y, obs_span_m, inv_obs_span)` -> `uFlObsBounds`
    pub obs_bounds: [f32; 4],
    /// `(river_vx, river_vy, turbulence, foam_mult)` -> `uFlRiver` (focus-area river advection)
    pub river: [f32; 4],
    /// `(world_x, world_y, world_z, radius_m)` per active mover -> `uFlMoverPos`
    pub mover_pos: [[f32; 4]; MAX_MOVERS],
    /// `(vx, vy, vz, strength)` per active mover -> `uFlMoverVel`
    pub mover_vel: [[f32; 4]; MAX_MOVERS],
    /// `(waterfall_count, focus_x_bits, focus_y_bits, has_focus)` -> `uFlFallCtrl`
    pub fall_ctrl: [i32; 4],
    /// `(p0x, p0y, p1x, p1y)` per active waterfall plunge segment -> `uFlFallSeg`
    pub fall_seg: [[f32; 4]; MAX_WATERFALLS],
    /// `(top_z, bot_z, out_dir_x, out_dir_y)` per active waterfall -> `uFlFallMeta`
    pub fall_meta: [[f32; 4]; MAX_WATERFALLS],
    /// `(min_x, min_y, max_x, max_y)` world bounds of the focus viscous water body -> `uFlViscBox`
    pub visc_box: [f32; 4],
    /// `(viscosity 0..1, 0, 0, 0)` of that body -> `uFlVisc` (ripple damping and wave speed)
    pub visc: [f32; 4],
}

/// Sanitized per-run MTR river/fluid flow uniforms (`uFlFlow` + `uFlFlowTune`, 32 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FluidFlowParamsRaw {
    /// `(dir_x, dir_y, speed_mps, flow_space)` -> `uFlFlow`
    pub flow: [f32; 4],
    /// `(turbulence, foam_mult, mode, has_flowmap)` -> `uFlFlowTune`
    pub tune: [f32; 4],
}

/// Per-object submersion wetness step result returned across FFI to `FluidWater.Wetness.cs`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WetObjectStepOut {
    pub level_ms: u32,
    pub line_rel_mm: u32,
    pub wet_q: u32,
    pub wet_top_z_q: u32,
    pub wetness: f32,
    pub wet_top_z: f32,
    pub drip_rate: f32,
    pub active: u32,
}

/// Per-object wave buoyancy spring-damper step result returned across FFI to `FluidWater.Buoyancy.cs` (32 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BuoyancyStepOut {
    pub bob_z: f32,
    pub bob_vel_z: f32,
    pub tilt_x: f32,
    pub tilt_vel_x: f32,
    pub tilt_y: f32,
    pub tilt_vel_y: f32,
    pub active: u32,
    pub _pad: u32,
}

/// One parsed `placeables.2da` `CxBuoyancy` entry returned across FFI (24 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BuoyancyTableEntry {
    pub model: [u8; BUOYANCY_MODEL_MAX_BYTES],
    pub model_len: u8,
    pub _pad: [u8; 3],
    pub strength_milli: u32,
}

/// One parsed `cx_water.2da` per-body / per-zone override row returned across FFI (84 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaterZoneRow {
    pub area: [u8; BUOYANCY_MODEL_MAX_BYTES],
    pub area_len: u8,
    pub _pad0: [u8; 3],
    pub row_index: u32,
    pub flags: u32,
    pub mode: i32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub radius: f32,
    pub flow_deg: f32,
    pub speed: f32,
    pub turbulence: f32,
    pub foam: f32,
    pub buoyancy_milli: u32,
    pub viscosity: f32,
    pub thickness: f32,
    pub clarity: f32,
    pub texture: f32,
}

/// One horizontal water surface box passed to Rust connected-body labeling and claiming (24 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaterBodyBox {
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub water_z: f32,
    pub _pad: u32,
}

/// World-space XY extent and elevation of one merged water level band for exact 3D waterline slicing.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaterSliceBand {
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub water_z: f32,
}

/// One 2D waterline wall contour segment (local or world XY) with encoded wall height code (`1..=255`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaterWallSegment {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub code: u8,
    pub _pad: [u8; 3],
}

/// Per-area fluid water simulation state: replaced whole on every reset or scene transition
/// so no field from a departed area can leak into the next area.
#[derive(Clone, Debug)]
pub struct FluidWaterArea {
    pub scene_id: u32,
    pub last_frame: i32,
    pub has_origin: bool,
    pub origin_cell_x: i32,
    pub origin_cell_y: i32,
    pub accum_us: u32,
    /// f64: a frame's few milliseconds added to an f32 of hours round up, then to nothing, and the sea stops.
    pub sim_time_sec: f64,
    pub pending_substeps: u32,
    pub shift_x: i32,
    pub shift_y: i32,
    /// The origin the GPU clipmaps (`uFlSim`, `uFlGroundWet`) were last shifted to: set when a packed block
    /// consumes the shift, so `shift_*` is always the whole distance from it to `origin_cell_*`.
    pub has_gpu_origin: bool,
    pub gpu_cell_x: i32,
    pub gpu_cell_y: i32,
    pub needs_reset: bool,
    pub fft_init_dirty: bool,
    pub fft_ready: bool,
    pub fft_wind_seeded: bool,
    pub prev_fft_wind_dir_q: [i32; 2],
    pub prev_fft_wind_spd_q: i32,
    pub obs_dirty: bool,
    pub obs_ready: bool,
    pub ns_ready: bool,
    pub prev_fft_wave_scale_q: i32,
    pub water_z: f32,
    pub prev_focus: [f32; 3],
    pub has_prev_focus: bool,
    pub wind_dir: [f32; 2],
    pub wind_speed: f32,
    pub rain_rate: f32,
    pub mover_count: u32,
    pub mover_pos: [[f32; 4]; MAX_MOVERS],
    pub mover_vel: [[f32; 4]; MAX_MOVERS],
    pub fall_count: u32,
    pub fall_seg: [[f32; 4]; MAX_WATERFALLS],
    pub fall_meta: [[f32; 4]; MAX_WATERFALLS],
}

impl FluidWaterArea {
    /// Clean initial state for a fresh area.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub const fn new() -> Self {
        Self {
            scene_id: 0,
            last_frame: -1,
            has_origin: false,
            origin_cell_x: 0,
            origin_cell_y: 0,
            accum_us: 0,
            sim_time_sec: 0.0,
            pending_substeps: 0,
            shift_x: 0,
            shift_y: 0,
            has_gpu_origin: false,
            gpu_cell_x: 0,
            gpu_cell_y: 0,
            needs_reset: true,
            fft_init_dirty: true,
            fft_ready: false,
            fft_wind_seeded: false,
            prev_fft_wind_dir_q: [1000, 0],
            prev_fft_wind_spd_q: 0,
            obs_dirty: true,
            obs_ready: false,
            ns_ready: false,
            prev_fft_wave_scale_q: 1000,
            water_z: 0.0,
            prev_focus: [0.0; 3],
            has_prev_focus: false,
            wind_dir: [1.0, 0.0],
            wind_speed: 0.0,
            rain_rate: 0.0,
            mover_count: 0,
            mover_pos: [[0.0; 4]; MAX_MOVERS],
            mover_vel: [[0.0; 4]; MAX_MOVERS],
            fall_count: 0,
            fall_seg: [[0.0; 4]; MAX_WATERFALLS],
            fall_meta: [[0.0; 4]; MAX_WATERFALLS],
        }
    }
}

#[cfg(not(verus_keep_ghost))]
impl Default for FluidWaterArea {
    fn default() -> Self {
        Self::new()
    }
}

/// Persistent CPU controller state for the Alloy fluid water pass.
/// Session settings (`quality_tier`, `wave_scale`, `frame_seed`) sit apart from [`FluidWaterArea`],
/// which is replaced whole on area reset or scene transition.
#[derive(Clone, Debug)]
pub struct FluidWaterCore {
    pub quality_tier: u8,
    pub wave_scale: f32,
    pub frame_seed: u32,
    pub area: FluidWaterArea,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExQualitySpec(QualitySpec);

    #[verifier::external_type_specification]
    pub struct ExSubstepResult(SubstepResult);

    #[verifier::external_type_specification]
    pub struct ExClipmapStep(ClipmapStep);

    #[verifier::external_type_specification]
    pub struct ExSubstepControl(SubstepControl);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExSubdivWaterVert(SubdivWaterVert);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExFluidFrameSummary(FluidFrameSummary);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExFluidBlockRaw(FluidBlockRaw);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExFluidWaterArea(FluidWaterArea);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExFluidWaterCore(FluidWaterCore);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExWetObjectStepOut(WetObjectStepOut);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExBuoyancyStepOut(BuoyancyStepOut);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExBuoyancyTableEntry(BuoyancyTableEntry);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExWaterZoneRow(WaterZoneRow);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExWaterBodyBox(WaterBodyBox);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExWaterSliceBand(WaterSliceBand);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExWaterWallSegment(WaterWallSegment);

    pub open spec fn spec_point_in_rect(
        px: int,
        py: int,
        min_x: int,
        max_x: int,
        min_y: int,
        max_y: int,
    ) -> bool {
        min_x <= px && px <= max_x && min_y <= py && py <= max_y
    }

    pub open spec fn spec_ubo_slice_stride(block_bytes: int) -> int {
        let rem = block_bytes % (UBO_ALIGN as int);
        if rem == 0 {
            block_bytes
        } else {
            block_bytes + ((UBO_ALIGN as int) - rem)
        }
    }

    proof fn lemma_pack_flags(b_reset: i32, b_splashes: i32, b_fft: i32, b_obs: i32, b_ns: i32)
        requires
            b_reset == 0i32 || b_reset == FLAG_RESET,
            b_splashes == 0i32 || b_splashes == FLAG_SPLASHES,
            b_fft == 0i32 || b_fft == FLAG_FFT_READY,
            b_obs == 0i32 || b_obs == FLAG_OBS_READY,
            b_ns == 0i32 || b_ns == FLAG_NS_READY,
        ensures
            (((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_RESET) == b_reset,
            (((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_SPLASHES) == b_splashes,
            (((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_FFT_READY) == b_fft,
            (((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_OBS_READY) == b_obs,
            (((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_NS_READY) == b_ns,
    {
        assert(
            (b_reset == 0i32 || b_reset == FLAG_RESET)
                && (b_splashes == 0i32 || b_splashes == FLAG_SPLASHES)
                && (b_fft == 0i32 || b_fft == FLAG_FFT_READY)
                && (b_obs == 0i32 || b_obs == FLAG_OBS_READY)
                && (b_ns == 0i32 || b_ns == FLAG_NS_READY)
                ==> (
                    ((((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_RESET) == b_reset)
                    && ((((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_SPLASHES) == b_splashes)
                    && ((((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_FFT_READY) == b_fft)
                    && ((((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_OBS_READY) == b_obs)
                    && ((((((b_reset | b_splashes) | b_fft) | b_obs) | b_ns) & FLAG_NS_READY) == b_ns)
                )
        ) by (bit_vector);
    }

    /// Any vertex index `v < vert_count` with `stride >= 8` reads lanes `[0..=7]` strictly
    /// within a vertex buffer of length `>= vert_count * stride`.
    pub proof fn lemma_subdiv_vert_in_bounds(
        v: nat,
        vert_count: nat,
        stride: nat,
        verts_len: nat,
    )
        requires
            stride >= SUBDIV_MIN_STRIDE_FLOATS as nat,
            v < vert_count,
            verts_len >= vert_count * stride,
        ensures
            v * stride + 7 < verts_len,
    {
        assert((v + 1) * stride <= vert_count * stride) by (nonlinear_arith)
            requires
                v + 1 <= vert_count,
                0 <= stride;
        assert(v * stride + stride == (v + 1) * stride) by (nonlinear_arith);
        assert(v * stride + 7 < v * stride + stride);
    }

    proof fn lemma_low4_bounds(base_low4: u32)
        ensures
            (base_low4 & WET_EXT2_BASE_MASK) <= WET_EXT2_BASE_MASK,
            (base_low4 & WET_EXT2_BASE_MASK) < WET_EXT2_F32_EXACT_LIMIT,
            ((base_low4 & WET_EXT2_BASE_MASK) & WET_EXT2_BASE_MASK) == (base_low4 & WET_EXT2_BASE_MASK),
            (((base_low4 & WET_EXT2_BASE_MASK) >> 4u32) & WET_QUANT_MAX) == 0u32,
    {
        assert(
            ((base_low4 & WET_EXT2_BASE_MASK) <= WET_EXT2_BASE_MASK)
                && ((base_low4 & WET_EXT2_BASE_MASK) < WET_EXT2_F32_EXACT_LIMIT)
                && (((base_low4 & WET_EXT2_BASE_MASK) & WET_EXT2_BASE_MASK) == (base_low4 & WET_EXT2_BASE_MASK))
                && ((((base_low4 & WET_EXT2_BASE_MASK) >> 4u32) & WET_QUANT_MAX) == 0u32)
        ) by (bit_vector);
    }

    proof fn lemma_pack_wet_ext2_y(low: u32, wet_q: u32, top_q: u32)
        requires
            low <= WET_EXT2_BASE_MASK,
            wet_q <= WET_QUANT_MAX,
            top_q <= WET_TOP_Z_MAX,
        ensures
            ((low | (wet_q << 4u32)) | (top_q << 10u32)) < WET_EXT2_F32_EXACT_LIMIT,
            (((low | (wet_q << 4u32)) | (top_q << 10u32)) & WET_EXT2_BASE_MASK) == low,
            ((((low | (wet_q << 4u32)) | (top_q << 10u32)) >> 4u32) & WET_QUANT_MAX) == wet_q,
            ((((low | (wet_q << 4u32)) | (top_q << 10u32)) >> 10u32) & WET_TOP_Z_MAX) == top_q,
    {
        assert(
            (low <= WET_EXT2_BASE_MASK && wet_q <= WET_QUANT_MAX && top_q <= WET_TOP_Z_MAX)
                ==> (
                    (((low | (wet_q << 4u32)) | (top_q << 10u32)) < WET_EXT2_F32_EXACT_LIMIT)
                    && ((((low | (wet_q << 4u32)) | (top_q << 10u32)) & WET_EXT2_BASE_MASK) == low)
                    && (((((low | (wet_q << 4u32)) | (top_q << 10u32)) >> 4u32) & WET_QUANT_MAX) == wet_q)
                    && (((((low | (wet_q << 4u32)) | (top_q << 10u32)) >> 10u32) & WET_TOP_Z_MAX) == top_q)
                )
        ) by (bit_vector);
    }

    proof fn lemma_pack_openness_diff_meta(raw_q: u32, mask4: u32)
        requires
            raw_q <= OBS_OPENNESS_DIFF_RAW_MAX_Q,
            mask4 <= OBS_OPENNESS_DIFF_MASK_MAX,
        ensures
            ((raw_q << 4u32) | mask4) + 1u32 >= 1u32,
            ((raw_q << 4u32) | mask4) + 1u32 <= OBS_OPENNESS_DIFF_META_MAX,
            (((raw_q << 4u32) | mask4) >> 4u32) == raw_q,
            (((raw_q << 4u32) | mask4) & OBS_OPENNESS_DIFF_MASK_MAX) == mask4,
    {
        assert(
            (raw_q <= OBS_OPENNESS_DIFF_RAW_MAX_Q && mask4 <= OBS_OPENNESS_DIFF_MASK_MAX)
                ==> (
                    ((((raw_q << 4u32) | mask4) + 1u32) >= 1u32)
                    && ((((raw_q << 4u32) | mask4) + 1u32) <= OBS_OPENNESS_DIFF_META_MAX)
                    && ((((raw_q << 4u32) | mask4) >> 4u32) == raw_q)
                    && ((((raw_q << 4u32) | mask4) & OBS_OPENNESS_DIFF_MASK_MAX) == mask4)
                )
        ) by (bit_vector);
    }
}

/// Resolve ripple grid, coverage span, substep cap, particle cap, exact 2 m clipmap snap
/// step in integer cells, and target subdivided water mesh edge length (`max_edge_mm`) for
/// a quality tier (`0` = Low, `1` = Medium / fallback, `2` = High).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.grid_size == 128 || r.grid_size == 256 || r.grid_size == 512,
        r.world_span_m == 64 || r.world_span_m == 128,
        1 <= r.max_substeps && r.max_substeps <= MAX_SUBSTEPS_CAP,
        1 <= r.particle_cap && r.particle_cap <= MAX_PARTICLES,
        r.snap_cells >= 1 && r.snap_cells < r.grid_size / 2,
        (r.grid_size as int) * (SNAP_METERS as int) == (r.snap_cells as int) * (r.world_span_m as int),
        ((r.snap_cells as int) * (NS_GRID_SIZE as int)) % (r.grid_size as int) == 0,
        250 <= r.max_edge_mm && r.max_edge_mm <= 1000,
        tier == QUALITY_LOW ==> (r.grid_size == 128 && r.world_span_m == 64 && r.max_substeps == 1 && r.particle_cap == 2048 && r.snap_cells == 4 && r.max_edge_mm == 750),
        tier == QUALITY_HIGH ==> (r.grid_size == 512 && r.world_span_m == 128 && r.max_substeps == 2 && r.particle_cap == 8192 && r.snap_cells == 8 && r.max_edge_mm == 380),
        (tier != QUALITY_LOW && tier != QUALITY_HIGH) ==> (r.grid_size == 256 && r.world_span_m == 64 && r.max_substeps == 2 && r.particle_cap == 4096 && r.snap_cells == 8 && r.max_edge_mm == 500),
))]
pub fn quality_spec(tier: u8) -> QualitySpec {
    let r = if tier == QUALITY_LOW {
        QualitySpec {
            grid_size: 128,
            world_span_m: 64,
            max_substeps: 1,
            particle_cap: 2048,
            snap_cells: 4,
            max_edge_mm: 750,
        }
    } else if tier == QUALITY_HIGH {
        QualitySpec {
            grid_size: 512,
            world_span_m: 128,
            max_substeps: 2,
            particle_cap: 8192,
            snap_cells: 8,
            max_edge_mm: 380,
        }
    } else {
        QualitySpec {
            grid_size: 256,
            world_span_m: 64,
            max_substeps: 2,
            particle_cap: 4096,
            snap_cells: 8,
            max_edge_mm: 500,
        }
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((4int * 256int) % 128int == 0) by (compute_only);
        assert((8int * 256int) % 512int == 0) by (compute_only);
        assert((8int * 256int) % 256int == 0) by (compute_only);
    }
    r
}

/// Advance the microsecond fixed-timestep accumulator, clamping frame delta to `MAX_FRAME_DT_US`,
/// capping substep work to `max_substeps`, and forcing at least one substep when `needs_reset`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        accum_us < FIXED_DT_US * MAX_SUBSTEPS_CAP,
        1 <= max_substeps && max_substeps <= MAX_SUBSTEPS_CAP,
    ensures
        r.substeps <= max_substeps,
        needs_reset ==> r.substeps >= 1,
        r.new_accum_us < FIXED_DT_US,
))]
pub fn step_accumulator(
    accum_us: u32,
    raw_dt_us: u32,
    max_substeps: u32,
    needs_reset: bool,
) -> SubstepResult {
    let dt_us = if raw_dt_us > MAX_FRAME_DT_US {
        MAX_FRAME_DT_US
    } else {
        raw_dt_us
    };
    let cap = FIXED_DT_US * max_substeps;
    let sum = accum_us + dt_us;
    let total = if sum > cap { cap } else { sum };
    let substeps = total / FIXED_DT_US;
    let rem = total % FIXED_DT_US;
    if needs_reset && substeps == 0 {
        SubstepResult {
            substeps: 1,
            new_accum_us: 0,
        }
    } else {
        SubstepResult {
            substeps,
            new_accum_us: rem,
        }
    }
}

/// Compute integer clipmap texel shift from `prev_cell` to `target_cell`, requesting a full
/// reset on first frame or any jump covering at least half the simulation grid.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        grid_size == 128 || grid_size == 256 || grid_size == 512,
        -MAX_CELL_COORD <= prev_cell_x && prev_cell_x <= MAX_CELL_COORD,
        -MAX_CELL_COORD <= prev_cell_y && prev_cell_y <= MAX_CELL_COORD,
        -MAX_CELL_COORD <= target_cell_x && target_cell_x <= MAX_CELL_COORD,
        -MAX_CELL_COORD <= target_cell_y && target_cell_y <= MAX_CELL_COORD,
    ensures
        r.origin_cell_x == target_cell_x && r.origin_cell_y == target_cell_y,
        r.reset ==> (r.shift_x == 0 && r.shift_y == 0 && r.moved),
        !r.reset ==> (
            -(grid_size as int) / 2 < r.shift_x && r.shift_x < (grid_size as int) / 2
            && -(grid_size as int) / 2 < r.shift_y && r.shift_y < (grid_size as int) / 2
        ),
        !has_prev ==> r.reset,
        !r.reset ==> (r.moved == (r.shift_x != 0 || r.shift_y != 0)),
))]
pub fn step_clipmap(
    has_prev: bool,
    prev_cell_x: i32,
    prev_cell_y: i32,
    target_cell_x: i32,
    target_cell_y: i32,
    grid_size: u32,
) -> ClipmapStep {
    if !has_prev {
        return ClipmapStep {
            origin_cell_x: target_cell_x,
            origin_cell_y: target_cell_y,
            shift_x: 0,
            shift_y: 0,
            reset: true,
            moved: true,
        };
    }
    let dx = target_cell_x - prev_cell_x;
    let dy = target_cell_y - prev_cell_y;
    let half = (grid_size / 2) as i32;
    let abs_dx = if dx < 0 { -dx } else { dx };
    let abs_dy = if dy < 0 { -dy } else { dy };
    if abs_dx >= half || abs_dy >= half {
        ClipmapStep {
            origin_cell_x: target_cell_x,
            origin_cell_y: target_cell_y,
            shift_x: 0,
            shift_y: 0,
            reset: true,
            moved: true,
        }
    } else {
        ClipmapStep {
            origin_cell_x: target_cell_x,
            origin_cell_y: target_cell_y,
            shift_x: dx,
            shift_y: dy,
            reset: false,
            moved: dx != 0 || dy != 0,
        }
    }
}

/// Verified Red-Black SOR sweep count for the live 128x128 2D incompressible Navier-Stokes
/// pressure Poisson solver, scaled by quality tier.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        NS_SOR_SWEEPS_MIN <= r && r <= NS_SOR_SWEEPS_MAX,
        tier == QUALITY_LOW ==> r == NS_SOR_SWEEPS_LOW,
        tier == QUALITY_HIGH ==> r == NS_SOR_SWEEPS_HIGH,
        (tier != QUALITY_LOW && tier != QUALITY_HIGH) ==> r == NS_SOR_SWEEPS_MED,
))]
pub fn fluid_ns_sor_sweeps(tier: u8) -> u32 {
    if tier == QUALITY_LOW {
        NS_SOR_SWEEPS_LOW
    } else if tier == QUALITY_HIGH {
        NS_SOR_SWEEPS_HIGH
    } else {
        NS_SOR_SWEEPS_MED
    }
}

/// Convert a ripple clipmap integer shift (`sim_shift` on `sim_grid_size` = 128, 256, or 512) into
/// the exact corresponding integer shift on the fixed 256x256 Navier-Stokes velocity clipmap.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sim_grid_size == 128 || sim_grid_size == 256 || sim_grid_size == 512,
        -MAX_CELL_COORD <= sim_shift && sim_shift <= MAX_CELL_COORD,
    ensures
        sim_grid_size == 128 ==> r as int == (sim_shift as int) * 2,
        sim_grid_size == 256 ==> r == sim_shift,
        sim_grid_size == 512 ==> (
            (sim_shift >= 0 ==> r as int == (sim_shift as int) / 2)
            && (sim_shift < 0 ==> r as int == -((-(sim_shift as int)) / 2))
        ),
        sim_shift == 0 ==> r == 0,
        (sim_grid_size == 512 && sim_shift % 2 == 0) ==> (r as int) * 2 == sim_shift as int,
        (-(sim_grid_size as int) / 2 < sim_shift && sim_shift < (sim_grid_size as int) / 2) ==> (
            -(NS_GRID_SIZE as int) / 2 < r && r < (NS_GRID_SIZE as int) / 2
        ),
))]
pub fn fluid_ns_clipmap_shift(sim_shift: i32, sim_grid_size: u32) -> i32 {
    if sim_grid_size == 128 {
        sim_shift * 2
    } else if sim_grid_size == NS_GRID_SIZE {
        sim_shift
    } else {
        sim_shift / 2
    }
}

// ---- Verus-verified wave buoyancy & bobbing controller ----

/// Clamp a parsed buoyancy multiplier (in milli-units) to `[0..=BUOYANCY_STRENGTH_MAX_MILLI]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= BUOYANCY_STRENGTH_MAX_MILLI,
        raw_milli <= BUOYANCY_STRENGTH_MAX_MILLI ==> r == raw_milli,
        raw_milli > BUOYANCY_STRENGTH_MAX_MILLI ==> r == BUOYANCY_STRENGTH_MAX_MILLI,
))]
pub fn clamp_buoyancy_milli(raw_milli: u32) -> u32 {
    if raw_milli > BUOYANCY_STRENGTH_MAX_MILLI {
        BUOYANCY_STRENGTH_MAX_MILLI
    } else {
        raw_milli
    }
}

/// Resolve effective buoyancy strength in `[0..=BUOYANCY_STRENGTH_MAX_MILLI]` milli-units from
/// the object class, optional session-only forced override, per-instance `CxBuoyancy` override,
/// `placeables.2da` model override, and `cx_water.2da` zone default. Without the forced override,
/// what bobs is the server's to say: a placeable nothing names stays still, and a swimming
/// creature bobs unless its instance says otherwise.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= BUOYANCY_STRENGTH_MAX_MILLI,
        (!is_creature && !is_placeable) ==> r == 0,
        ((is_creature || is_placeable) && has_force && force_milli == 0) ==> r == 0,
        ((is_creature || is_placeable) && has_force && force_milli <= BUOYANCY_STRENGTH_MAX_MILLI) ==> r == force_milli,
        ((is_creature || is_placeable) && !has_force && has_inst && inst_milli == 0) ==> r == 0,
        ((is_creature || is_placeable) && !has_force && has_inst && inst_milli <= BUOYANCY_STRENGTH_MAX_MILLI) ==> r == inst_milli,
        (is_placeable && !has_force && !has_inst && has_model && model_milli == 0) ==> r == 0,
        (is_placeable && !has_force && !has_inst && has_zone && zone_milli == 0) ==> r == 0,
        (is_creature && !is_placeable && !has_force && !has_inst) ==> r == 1_000,
        (!is_creature && is_placeable && !has_force && !has_inst && !has_model && !has_zone) ==> r == 0,
))]
pub fn buoyancy_resolve_strength_milli(
    is_creature: bool,
    is_placeable: bool,
    has_force: bool,
    force_milli: u32,
    has_inst: bool,
    inst_milli: u32,
    has_model: bool,
    model_milli: u32,
    has_zone: bool,
    zone_milli: u32,
) -> u32 {
    if !is_creature && !is_placeable {
        return 0;
    }
    if has_force {
        return clamp_buoyancy_milli(force_milli);
    }
    if has_inst {
        return clamp_buoyancy_milli(inst_milli);
    }
    if is_placeable && has_model && model_milli == 0 {
        return 0;
    }
    if is_placeable && has_zone && zone_milli == 0 {
        return 0;
    }
    if is_placeable && has_model {
        return clamp_buoyancy_milli(model_milli);
    }
    if is_placeable && has_zone {
        return clamp_buoyancy_milli(zone_milli);
    }
    if is_creature {
        1_000
    } else {
        0
    }
}

/// Parse one NWN 2DA `CxBuoyancy` cell into clamped milli-units (`[0..=2000]`).
/// Returns `None` for empty cells, `"****"`, negative values, or malformed tokens.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn parse_buoyancy_cell_milli(cell: &[u8]) -> Option<u32> {
    let mut s = trim_ascii_ws(cell);
    if s.len() >= 2 && s[0] == b'"' && s[s.len() - 1] == b'"' {
        s = trim_ascii_ws(&s[1..s.len() - 1]);
    }
    if s.is_empty() || s == b"****" {
        return None;
    }
    let mut i = 0usize;
    if s[0] == b'-' {
        return None;
    }
    if s[0] == b'+' {
        i = 1;
    }
    if i >= s.len() {
        return None;
    }
    let mut int_part: u32 = 0;
    let mut saw_digit = false;
    while i < s.len() {
        let b = s[i];
        if b.is_ascii_digit() {
            saw_digit = true;
            let d = (b - b'0') as u32;
            int_part = int_part.saturating_mul(10).saturating_add(d).min(10);
            i += 1;
        } else {
            break;
        }
    }
    let mut frac_milli: u32 = 0;
    let mut round_up = false;
    if i < s.len() {
        if s[i] != b'.' {
            return None;
        }
        i += 1;
        let mut frac_idx = 0usize;
        while i < s.len() {
            let b = s[i];
            if !b.is_ascii_digit() {
                return None;
            }
            saw_digit = true;
            let d = (b - b'0') as u32;
            match frac_idx {
                0 => frac_milli += d * 100,
                1 => frac_milli += d * 10,
                2 => frac_milli += d,
                3 => round_up = d >= 5,
                _ => {}
            }
            frac_idx += 1;
            i += 1;
        }
    }
    if !saw_digit {
        return None;
    }
    let mut raw = int_part.saturating_mul(1_000).saturating_add(frac_milli);
    if round_up {
        raw = raw.saturating_add(1);
    }
    Some(clamp_buoyancy_milli(raw))
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn trim_ascii_ws(mut s: &[u8]) -> &[u8] {
    while let Some(&b) = s.first() {
        if b == b' ' || b == b'\t' || b == b'\r' {
            s = &s[1..];
        } else {
            break;
        }
    }
    while let Some(&b) = s.last() {
        if b == b' ' || b == b'\t' || b == b'\r' {
            s = &s[..s.len() - 1];
        } else {
            break;
        }
    }
    s
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn next_2da_token<'a>(line: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let n = line.len();
    let mut i = *pos;
    while i < n && (line[i] == b' ' || line[i] == b'\t' || line[i] == b'\r') {
        i += 1;
    }
    if i >= n {
        *pos = n;
        return None;
    }
    if line[i] == b'"' {
        i += 1;
        let start = i;
        while i < n && line[i] != b'"' {
            i += 1;
        }
        let end = i;
        if i < n {
            i += 1;
        }
        *pos = i;
        Some(&line[start..end])
    } else {
        let start = i;
        while i < n && line[i] != b' ' && line[i] != b'\t' && line[i] != b'\r' {
            i += 1;
        }
        *pos = i;
        Some(&line[start..i])
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn is_ascii_uint(tok: &[u8]) -> bool {
    !tok.is_empty() && tok.iter().all(|b| b.is_ascii_digit())
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn eq_ascii_ci(a: &[u8], lower_ascii: &[u8]) -> bool {
    a.len() == lower_ascii.len()
        && a.iter()
            .zip(lower_ascii.iter())
            .all(|(&x, &y)| x.to_ascii_lowercase() == y)
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn eq_ascii_bytes_ci(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(&x, &y)| x.to_ascii_lowercase() == y.to_ascii_lowercase())
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn parse_ascii_u32(tok: &[u8]) -> Option<u32> {
    if !is_ascii_uint(tok) {
        return None;
    }
    let mut v: u32 = 0;
    for &b in tok {
        v = v.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(v)
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn parse_signed_f32_cell(cell: &[u8]) -> Option<f32> {
    let mut s = trim_ascii_ws(cell);
    if s.len() >= 2 && s[0] == b'"' && s[s.len() - 1] == b'"' {
        s = trim_ascii_ws(&s[1..s.len() - 1]);
    }
    if s.is_empty() || s == b"****" {
        return None;
    }
    let text = core::str::from_utf8(s).ok()?;
    let v = text.parse::<f32>().ok()?;
    if v.is_finite() { Some(v) } else { None }
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn parse_water_mode_cell(cell: &[u8]) -> Option<i32> {
    let mut s = trim_ascii_ws(cell);
    if s.len() >= 2 && s[0] == b'"' && s[s.len() - 1] == b'"' {
        s = trim_ascii_ws(&s[1..s.len() - 1]);
    }
    if s.is_empty() || s == b"****" {
        return None;
    }
    if eq_ascii_ci(s, b"-1") || eq_ascii_ci(s, b"optout") || eq_ascii_ci(s, b"off") || eq_ascii_ci(s, b"stock") {
        Some(WATER_MODE_OPTOUT)
    } else if eq_ascii_ci(s, b"0") || eq_ascii_ci(s, b"auto") {
        Some(FLOW_MODE_AUTO as i32)
    } else if eq_ascii_ci(s, b"1") || eq_ascii_ci(s, b"calm") {
        Some(FLOW_MODE_CALM as i32)
    } else if eq_ascii_ci(s, b"2") || eq_ascii_ci(s, b"river") {
        Some(FLOW_MODE_RIVER as i32)
    } else if eq_ascii_ci(s, b"3") || eq_ascii_ci(s, b"ocean") {
        Some(FLOW_MODE_OCEAN as i32)
    } else if eq_ascii_ci(s, b"4") || eq_ascii_ci(s, b"waterfall") {
        Some(FLOW_MODE_WATERFALL as i32)
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn push_buoyancy_entry(
    out: &mut [BuoyancyTableEntry],
    total: &mut u32,
    m: &[u8],
    strength_milli: u32,
) {
    let idx = *total as usize;
    *total = total.saturating_add(1);
    if idx < out.len() {
        let mut model = [0u8; BUOYANCY_MODEL_MAX_BYTES];
        for (k, &b) in m.iter().enumerate() {
            model[k] = b.to_ascii_lowercase();
        }
        out[idx] = BuoyancyTableEntry {
            model,
            model_len: m.len() as u8,
            _pad: [0; 3],
            strength_milli,
        };
    }
}

/// Extract `(ModelName, CxBuoyancy)` and distinct optional `(LowGore, CxBuoyancy)` overrides from
/// a `placeables.2da` byte buffer without heap allocation. Returns the total number of valid
/// entries found (even when `out` is shorter or empty for two-pass sizing). Rows with `****` or
/// malformed `CxBuoyancy` cells are skipped.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn parse_placeables_2da_buoyancy(bytes: &[u8], out: &mut [BuoyancyTableEntry]) -> u32 {
    if bytes.is_empty() || bytes.len() > BUOYANCY_2DA_MAX_BYTES {
        return 0;
    }
    let data = if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        &bytes[3..]
    } else {
        bytes
    };

    let mut saw_header = false;
    let mut saw_cols = false;
    let mut model_col: Option<usize> = None;
    let mut lowgore_col: Option<usize> = None;
    let mut buoy_col: Option<usize> = None;
    let mut total: u32 = 0;

    for raw_line in data.split(|&b| b == b'\n') {
        let line = trim_ascii_ws(raw_line);
        if line.is_empty() {
            continue;
        }
        if !saw_header {
            saw_header = true;
            continue;
        }
        if !saw_cols {
            if line.len() >= 8 && eq_ascii_ci(&line[..8], b"default:") {
                continue;
            }
            let mut pos = 0usize;
            let mut col = 0usize;
            while let Some(tok) = next_2da_token(line, &mut pos) {
                if eq_ascii_ci(tok, b"modelname") {
                    model_col = Some(col);
                } else if eq_ascii_ci(tok, b"lowgore") {
                    lowgore_col = Some(col);
                } else if eq_ascii_ci(tok, b"cxbuoyancy") {
                    buoy_col = Some(col);
                }
                col += 1;
            }
            saw_cols = true;
            if model_col.is_none() || buoy_col.is_none() {
                return 0;
            }
            continue;
        }

        let (Some(mc), Some(bc)) = (model_col, buoy_col) else {
            return 0;
        };
        let want_model_tok = mc + 1;
        let want_buoy_tok = bc + 1;
        let want_lowgore_tok = lowgore_col.map(|c| c + 1);
        let mut max_tok = want_model_tok.max(want_buoy_tok);
        if let Some(lc) = want_lowgore_tok {
            max_tok = max_tok.max(lc);
        }

        let mut pos = 0usize;
        let mut tok_idx = 0usize;
        let mut model_tok: Option<&[u8]> = None;
        let mut lowgore_tok: Option<&[u8]> = None;
        let mut buoy_tok: Option<&[u8]> = None;
        let mut valid_row = false;
        while tok_idx <= max_tok {
            let Some(tok) = next_2da_token(line, &mut pos) else {
                break;
            };
            if tok_idx == 0 {
                if !is_ascii_uint(tok) {
                    break;
                }
                valid_row = true;
            } else {
                if tok_idx == want_model_tok {
                    model_tok = Some(tok);
                }
                if Some(tok_idx) == want_lowgore_tok {
                    lowgore_tok = Some(tok);
                }
                if tok_idx == want_buoy_tok {
                    buoy_tok = Some(tok);
                }
            }
            tok_idx += 1;
        }
        if !valid_row {
            continue;
        }
        let (Some(mraw), Some(braw)) = (model_tok, buoy_tok) else {
            continue;
        };
        let m = trim_ascii_ws(mraw);
        if m.is_empty() || m == b"****" || m.len() > BUOYANCY_MODEL_MAX_BYTES {
            continue;
        }
        let Some(strength_milli) = parse_buoyancy_cell_milli(braw) else {
            continue;
        };
        push_buoyancy_entry(out, &mut total, m, strength_milli);

        if let Some(lraw) = lowgore_tok {
            let lg = trim_ascii_ws(lraw);
            if !lg.is_empty()
                && lg != b"****"
                && lg.len() <= BUOYANCY_MODEL_MAX_BYTES
                && !eq_ascii_bytes_ci(lg, m)
            {
                push_buoyancy_entry(out, &mut total, lg, strength_milli);
            }
        }
    }
    total
}

/// Parse `cx_water.2da` zone/body override rows without heap allocation.
/// Required columns: `Area`, `X`, `Y`. Optional columns: `Z`, `Radius`, `Mode`, `FlowDeg`,
/// `Speed`, `Turbulence`, `Foam`, `Buoyancy`, `Viscosity`, `Thickness`, `Clarity`, `Texture`. Returns the total number of valid rows found
/// (pass empty `out` for two-pass sizing).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn parse_cx_water_2da(bytes: &[u8], out: &mut [WaterZoneRow]) -> u32 {
    if bytes.is_empty() || bytes.len() > WATER_2DA_MAX_BYTES {
        return 0;
    }
    let data = if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        &bytes[3..]
    } else {
        bytes
    };

    let mut saw_header = false;
    let mut saw_cols = false;
    let mut area_col: Option<usize> = None;
    let mut x_col: Option<usize> = None;
    let mut y_col: Option<usize> = None;
    let mut z_col: Option<usize> = None;
    let mut radius_col: Option<usize> = None;
    let mut mode_col: Option<usize> = None;
    let mut flow_deg_col: Option<usize> = None;
    let mut speed_col: Option<usize> = None;
    let mut turb_col: Option<usize> = None;
    let mut foam_col: Option<usize> = None;
    let mut buoy_col: Option<usize> = None;
    let mut visc_col: Option<usize> = None;
    let mut thick_col: Option<usize> = None;
    let mut clarity_col: Option<usize> = None;
    let mut texture_col: Option<usize> = None;
    let mut total: u32 = 0;

    for raw_line in data.split(|&b| b == b'\n') {
        let line = trim_ascii_ws(raw_line);
        if line.is_empty() {
            continue;
        }
        if !saw_header {
            saw_header = true;
            continue;
        }
        if !saw_cols {
            if line.len() >= 8 && eq_ascii_ci(&line[..8], b"default:") {
                continue;
            }
            let mut pos = 0usize;
            let mut col = 0usize;
            while let Some(tok) = next_2da_token(line, &mut pos) {
                if eq_ascii_ci(tok, b"area") {
                    area_col = Some(col);
                } else if eq_ascii_ci(tok, b"x") {
                    x_col = Some(col);
                } else if eq_ascii_ci(tok, b"y") {
                    y_col = Some(col);
                } else if eq_ascii_ci(tok, b"z") {
                    z_col = Some(col);
                } else if eq_ascii_ci(tok, b"radius") {
                    radius_col = Some(col);
                } else if eq_ascii_ci(tok, b"mode") {
                    mode_col = Some(col);
                } else if eq_ascii_ci(tok, b"flowdeg") {
                    flow_deg_col = Some(col);
                } else if eq_ascii_ci(tok, b"speed") {
                    speed_col = Some(col);
                } else if eq_ascii_ci(tok, b"turbulence") {
                    turb_col = Some(col);
                } else if eq_ascii_ci(tok, b"foam") {
                    foam_col = Some(col);
                } else if eq_ascii_ci(tok, b"buoyancy") {
                    buoy_col = Some(col);
                } else if eq_ascii_ci(tok, b"viscosity") {
                    visc_col = Some(col);
                } else if eq_ascii_ci(tok, b"thickness") {
                    thick_col = Some(col);
                } else if eq_ascii_ci(tok, b"clarity") {
                    clarity_col = Some(col);
                } else if eq_ascii_ci(tok, b"texture") {
                    texture_col = Some(col);
                }
                col += 1;
            }
            saw_cols = true;
            if area_col.is_none() || x_col.is_none() || y_col.is_none() {
                return 0;
            }
            continue;
        }

        let (Some(ac), Some(xc), Some(yc)) = (area_col, x_col, y_col) else {
            return 0;
        };
        let mut max_tok = (ac + 1).max(xc + 1).max(yc + 1);
        for opt in [
            z_col, radius_col, mode_col, flow_deg_col, speed_col, turb_col, foam_col, buoy_col, visc_col, thick_col,
            clarity_col, texture_col,
        ] {
            if let Some(c) = opt {
                max_tok = max_tok.max(c + 1);
            }
        }

        let mut pos = 0usize;
        let mut tok_idx = 0usize;
        let mut row_index: Option<u32> = None;
        let mut area_tok: Option<&[u8]> = None;
        let mut x_tok: Option<&[u8]> = None;
        let mut y_tok: Option<&[u8]> = None;
        let mut z_tok: Option<&[u8]> = None;
        let mut radius_tok: Option<&[u8]> = None;
        let mut mode_tok: Option<&[u8]> = None;
        let mut flow_deg_tok: Option<&[u8]> = None;
        let mut speed_tok: Option<&[u8]> = None;
        let mut turb_tok: Option<&[u8]> = None;
        let mut foam_tok: Option<&[u8]> = None;
        let mut buoy_tok: Option<&[u8]> = None;
        let mut visc_tok: Option<&[u8]> = None;
        let mut thick_tok: Option<&[u8]> = None;
        let mut clarity_tok: Option<&[u8]> = None;
        let mut texture_tok: Option<&[u8]> = None;

        while tok_idx <= max_tok {
            let Some(tok) = next_2da_token(line, &mut pos) else {
                break;
            };
            if tok_idx == 0 {
                row_index = parse_ascii_u32(tok);
                if row_index.is_none() {
                    break;
                }
            } else {
                let col = tok_idx - 1;
                if col == ac { area_tok = Some(tok); }
                if col == xc { x_tok = Some(tok); }
                if col == yc { y_tok = Some(tok); }
                if Some(col) == z_col { z_tok = Some(tok); }
                if Some(col) == radius_col { radius_tok = Some(tok); }
                if Some(col) == mode_col { mode_tok = Some(tok); }
                if Some(col) == flow_deg_col { flow_deg_tok = Some(tok); }
                if Some(col) == speed_col { speed_tok = Some(tok); }
                if Some(col) == turb_col { turb_tok = Some(tok); }
                if Some(col) == foam_col { foam_tok = Some(tok); }
                if Some(col) == buoy_col { buoy_tok = Some(tok); }
                if Some(col) == visc_col { visc_tok = Some(tok); }
                if Some(col) == thick_col { thick_tok = Some(tok); }
                if Some(col) == clarity_col { clarity_tok = Some(tok); }
                if Some(col) == texture_col { texture_tok = Some(tok); }
            }
            tok_idx += 1;
        }
        let (Some(ridx), Some(araw), Some(xraw), Some(yraw)) = (row_index, area_tok, x_tok, y_tok) else {
            continue;
        };
        let a = trim_ascii_ws(araw);
        if a.is_empty() || a == b"****" || a.len() > BUOYANCY_MODEL_MAX_BYTES {
            continue;
        }
        let (Some(x), Some(y)) = (parse_signed_f32_cell(xraw), parse_signed_f32_cell(yraw)) else {
            continue;
        };

        let mut flags = 0u32;
        let mut z = 0.0f32;
        if let Some(zt) = z_tok {
            if let Some(zv) = parse_signed_f32_cell(zt) {
                z = zv;
                flags |= WATER_ROW_HAS_Z;
            }
        }
        let mut radius = 0.0f32;
        if let Some(rt) = radius_tok {
            if let Some(rv) = parse_signed_f32_cell(rt) {
                if rv > 0.0 {
                    radius = rv;
                }
            }
        }
        let mut mode = 0i32;
        if let Some(mt) = mode_tok {
            if let Some(mv) = parse_water_mode_cell(mt) {
                mode = mv;
                flags |= WATER_ROW_HAS_MODE;
            }
        }
        let mut flow_deg = 0.0f32;
        if let Some(ft) = flow_deg_tok {
            if let Some(fv) = parse_signed_f32_cell(ft) {
                flow_deg = fv;
                flags |= WATER_ROW_HAS_FLOW;
            }
        }
        let mut speed = 0.0f32;
        if let Some(st) = speed_tok {
            if let Some(sv) = parse_signed_f32_cell(st) {
                speed = sv.clamp(0.0, 8.0);
                flags |= WATER_ROW_HAS_SPEED;
            }
        }
        let mut turbulence = 0.0f32;
        if let Some(tt) = turb_tok {
            if let Some(tv) = parse_signed_f32_cell(tt) {
                turbulence = tv.clamp(0.0, 2.0);
                flags |= WATER_ROW_HAS_TURB;
            }
        }
        let mut foam = 0.0f32;
        if let Some(fmt) = foam_tok {
            if let Some(fmv) = parse_signed_f32_cell(fmt) {
                foam = fmv.clamp(0.0, 2.0);
                flags |= WATER_ROW_HAS_FOAM;
            }
        }
        let mut buoyancy_milli = 0u32;
        if let Some(bt) = buoy_tok {
            if let Some(bv) = parse_buoyancy_cell_milli(bt) {
                buoyancy_milli = bv;
                flags |= WATER_ROW_HAS_BUOY;
            }
        }
        let mut viscosity = 0.0f32;
        if let Some(vt) = visc_tok {
            if let Some(vv) = parse_signed_f32_cell(vt) {
                viscosity = vv.clamp(0.0, 1.0);
                flags |= WATER_ROW_HAS_VISC;
            }
        }
        let mut thickness = 0.0f32;
        if let Some(tk) = thick_tok {
            if let Some(tkv) = parse_signed_f32_cell(tk) {
                thickness = tkv.clamp(0.0, 1.0);
                flags |= WATER_ROW_HAS_THICK;
            }
        }
        let mut clarity = 1.0f32;
        if let Some(ct) = clarity_tok {
            if let Some(cv) = parse_signed_f32_cell(ct) {
                clarity = cv.clamp(FLUID_MATTER_CLARITY_MIN, FLUID_MATTER_CLARITY_MAX);
                flags |= WATER_ROW_HAS_CLARITY;
            }
        }
        let mut texture = 0.0f32;
        if let Some(xt) = texture_tok {
            if let Some(xv) = parse_signed_f32_cell(xt) {
                texture = xv.clamp(0.0, 1.0);
                flags |= WATER_ROW_HAS_TEXTURE;
            }
        }

        let idx = total as usize;
        total = total.saturating_add(1);
        if idx < out.len() {
            let mut area = [0u8; BUOYANCY_MODEL_MAX_BYTES];
            for (k, &b) in a.iter().enumerate() {
                area[k] = b.to_ascii_lowercase();
            }
            out[idx] = WaterZoneRow {
                area,
                area_len: a.len() as u8,
                _pad0: [0; 3],
                row_index: ridx,
                flags,
                mode,
                x,
                y,
                z,
                radius,
                flow_deg,
                speed,
                turbulence,
                foam,
                buoyancy_milli,
                viscosity,
                thickness,
                clarity,
                texture,
            };
        }
    }
    total
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn uf_find(parent: &mut [u32], mut x: usize) -> usize {
    while parent[x] as usize != x {
        let p = parent[x] as usize;
        parent[x] = parent[p];
        x = p;
    }
    x
}

/// Label connected water bodies in-place using zero-allocation Union-Find.
/// Two boxes merge iff `|zA - zB| <= WATER_BODY_Z_EPS_M` and their XY AABBs touch/overlap within
/// `WATER_BODY_TOUCH_EPS_M`. Writes dense IDs `0..body_count` to `out_body_ids` and returns
/// `body_count`.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn label_water_bodies(boxes: &[WaterBodyBox], out_body_ids: &mut [u32]) -> u32 {
    let n = boxes.len().min(out_body_ids.len());
    if n == 0 {
        return 0;
    }
    for (i, slot) in out_body_ids[..n].iter_mut().enumerate() {
        *slot = i as u32;
    }
    for i in 0..n {
        let a = boxes[i];
        if !(a.min_x.is_finite()
            && a.max_x.is_finite()
            && a.min_y.is_finite()
            && a.max_y.is_finite()
            && a.water_z.is_finite())
        {
            continue;
        }
        for j in (i + 1)..n {
            let b = boxes[j];
            if !(b.min_x.is_finite()
                && b.max_x.is_finite()
                && b.min_y.is_finite()
                && b.max_y.is_finite()
                && b.water_z.is_finite())
            {
                continue;
            }
            if abs_f32(a.water_z - b.water_z) <= WATER_BODY_Z_EPS_M
                && a.max_x + WATER_BODY_TOUCH_EPS_M >= b.min_x
                && b.max_x + WATER_BODY_TOUCH_EPS_M >= a.min_x
                && a.max_y + WATER_BODY_TOUCH_EPS_M >= b.min_y
                && b.max_y + WATER_BODY_TOUCH_EPS_M >= a.min_y
            {
                let ri = uf_find(out_body_ids, i);
                let rj = uf_find(out_body_ids, j);
                if ri < rj {
                    out_body_ids[rj] = ri as u32;
                } else if rj < ri {
                    out_body_ids[ri] = rj as u32;
                }
            }
        }
    }
    for i in 0..n {
        out_body_ids[i] = uf_find(out_body_ids, i) as u32;
    }
    let mut next_id = 0u32;
    for i in 0..n {
        let root = out_body_ids[i] as usize;
        if root == i {
            out_body_ids[i] = next_id;
            next_id = next_id.saturating_add(1);
        } else {
            out_body_ids[i] = out_body_ids[root];
        }
    }
    next_id
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn box_point_dist_sq(b: WaterBodyBox, x: f32, y: f32) -> f32 {
    let dx = if x < b.min_x {
        b.min_x - x
    } else if x > b.max_x {
        x - b.max_x
    } else {
        0.0
    };
    let dy = if y < b.min_y {
        b.min_y - y
    } else if y > b.max_y {
        y - b.max_y
    } else {
        0.0
    };
    dx * dx + dy * dy
}

/// Claim water boxes for an area's `cx_water.2da` rows (in file order; later rows win).
/// Writes the winning index into `rows` (or `-1` if unclaimed) to `out_row_idx`.
/// - `Radius <= 0`: claims the entire connected body of the seed box (0.5 m hit preferred,
///   fallback 2.0 m nearest; Z-filtered within `WATER_ROW_Z_TOL_M` when `WATER_ROW_HAS_Z` is set).
/// - `Radius > 0`: splits locally, claiming every box within `r.radius` of `(r.x, r.y)`.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn claim_water_boxes(
    boxes: &[WaterBodyBox],
    body_ids: &[u32],
    rows: &[WaterZoneRow],
    out_row_idx: &mut [i32],
) {
    let n = boxes.len().min(body_ids.len()).min(out_row_idx.len());
    for slot in out_row_idx[..n].iter_mut() {
        *slot = -1;
    }
    if n == 0 || rows.is_empty() {
        return;
    }
    for (ri, r) in rows.iter().enumerate() {
        if !(r.x.is_finite() && r.y.is_finite()) {
            continue;
        }
        let has_z = (r.flags & WATER_ROW_HAS_Z) != 0 && r.z.is_finite();
        if r.radius > 0.0 && r.radius.is_finite() {
            let rad_sq = r.radius * r.radius;
            for i in 0..n {
                let b = boxes[i];
                if has_z && abs_f32(b.water_z - r.z) > WATER_ROW_Z_TOL_M {
                    continue;
                }
                if box_point_dist_sq(b, r.x, r.y) <= rad_sq {
                    out_row_idx[i] = ri as i32;
                }
            }
        } else {
            let mut best_hit: Option<usize> = None;
            let mut best_hit_d2 = f32::INFINITY;
            let mut best_hit_dz = f32::INFINITY;
            let mut best_near: Option<usize> = None;
            let mut best_near_d2 = 4.0f32 + 1e-6;
            let mut best_near_dz = f32::INFINITY;

            for i in 0..n {
                let b = boxes[i];
                if has_z && abs_f32(b.water_z - r.z) > WATER_ROW_Z_TOL_M {
                    continue;
                }
                let dz = if has_z { abs_f32(b.water_z - r.z) } else { 0.0 };
                let d2_hit = box_point_dist_sq(b, r.x, r.y);
                if d2_hit <= 0.25 {
                    let cx = 0.5 * (b.min_x + b.max_x);
                    let cy = 0.5 * (b.min_y + b.max_y);
                    let cd2 = (cx - r.x) * (cx - r.x) + (cy - r.y) * (cy - r.y);
                    let better = best_hit.is_none()
                        || (has_z && dz + 1e-4 < best_hit_dz)
                        || (abs_f32(dz - best_hit_dz) <= 1e-4 && cd2 < best_hit_d2);
                    if better {
                        best_hit = Some(i);
                        best_hit_dz = dz;
                        best_hit_d2 = cd2;
                    }
                } else if d2_hit <= 4.0 {
                    let better = best_near.is_none()
                        || d2_hit + 1e-4 < best_near_d2
                        || (abs_f32(d2_hit - best_near_d2) <= 1e-4 && dz < best_near_dz);
                    if better {
                        best_near = Some(i);
                        best_near_d2 = d2_hit;
                        best_near_dz = dz;
                    }
                }
            }

            if let Some(seed) = best_hit.or(best_near) {
                let bid = body_ids[seed];
                for i in 0..n {
                    if body_ids[i] == bid {
                        out_row_idx[i] = ri as i32;
                    }
                }
            }
        }
    }
}

/// Linearly ramp creature buoyancy from `0` at `<= 75%` of reference standing height to `1_000`
/// at `>= 95%` of reference standing height (baseline water Z, not wave height).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 1_000,
        (submersion_mm as int) <= (((if height_mm < CREATURE_HEIGHT_MIN_MM {
            CREATURE_HEIGHT_MIN_MM
        } else if height_mm > CREATURE_HEIGHT_MAX_MM {
            CREATURE_HEIGHT_MAX_MM
        } else {
            height_mm
        }) as int) * (CREATURE_BOB_DEPTH_NUM as int)) / (CREATURE_BOB_DEPTH_DEN as int) ==> r == 0,
        (submersion_mm as int) >= (((if height_mm < CREATURE_HEIGHT_MIN_MM {
            CREATURE_HEIGHT_MIN_MM
        } else if height_mm > CREATURE_HEIGHT_MAX_MM {
            CREATURE_HEIGHT_MAX_MM
        } else {
            height_mm
        }) as int) * (CREATURE_BOB_RAMP_FULL_NUM as int)) / (CREATURE_BOB_DEPTH_DEN as int) ==> r == 1_000,
))]
pub fn creature_buoyancy_ramp_milli(submersion_mm: i32, height_mm: u32) -> u32 {
    let h: u32 = if height_mm < CREATURE_HEIGHT_MIN_MM {
        CREATURE_HEIGHT_MIN_MM
    } else if height_mm > CREATURE_HEIGHT_MAX_MM {
        CREATURE_HEIGHT_MAX_MM
    } else {
        height_mm
    };
    let thresh: u32 = (h * CREATURE_BOB_DEPTH_NUM) / CREATURE_BOB_DEPTH_DEN;
    let full: u32 = (h * CREATURE_BOB_RAMP_FULL_NUM) / CREATURE_BOB_DEPTH_DEN;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(CREATURE_HEIGHT_MIN_MM <= h && h <= CREATURE_HEIGHT_MAX_MM);
        assert(300 <= thresh && thresh <= 4_500);
        assert(380 <= full && full <= 5_700);
        assert(full > thresh);
    }
    if submersion_mm <= (thresh as i32) {
        return 0;
    }
    if submersion_mm >= (full as i32) {
        return 1_000;
    }
    let rel: u64 = (submersion_mm as u64) - (thresh as u64);
    let span: u64 = (full - thresh) as u64;
    let num: u64 = rel * 1_000u64;
    let q: u64 = num / span;
    #[cfg(verus_keep_ghost)]
    proof! {
        let r: int = rel as int;
        let s: int = span as int;
        let n: int = num as int;
        assert(s > 0);
        assert(0 < r && r < s);
        assert(n == r * 1_000);
        assert(0 <= n && n < 1_000 * s);
        assert(0 <= n / s && n / s <= 1_000) by (nonlinear_arith)
            requires
                s > 0,
                0 <= n && n < 1_000 * s;
    }
    q as u32
}

/// Clamp a creature's wave bob offset so it can never be pushed down below ground (`-ground_clearance_mm`)
/// or exceed `BUOYANCY_MAX_BOB_MM`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= -(if ground_clearance_mm > (BUOYANCY_MAX_BOB_MM as u32) {
            BUOYANCY_MAX_BOB_MM
        } else {
            ground_clearance_mm as i32
        }),
        r <= BUOYANCY_MAX_BOB_MM,
        ground_clearance_mm == 0 ==> r >= 0,
))]
pub fn clamp_creature_bob_mm(raw_bob_mm: i32, ground_clearance_mm: u32) -> i32 {
    let clear: i32 = if ground_clearance_mm > (BUOYANCY_MAX_BOB_MM as u32) {
        BUOYANCY_MAX_BOB_MM
    } else {
        ground_clearance_mm as i32
    };
    let lo: i32 = -clear;
    if raw_bob_mm < lo {
        lo
    } else if raw_bob_mm > BUOYANCY_MAX_BOB_MM {
        BUOYANCY_MAX_BOB_MM
    } else {
        raw_bob_mm
    }
}

/// Advance one creature or placeable's critically damped wave buoyancy spring-damper.
/// Creatures are strictly vertical-only (`tilt == 0`) and hard-clamped `bob_z >= -ground_clearance_m`
/// both on the target and after integration so wave troughs can never push feet beneath the ground.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn step_buoyancy_f32(
    prev_bob_z: f32,
    prev_bob_vel_z: f32,
    prev_tilt_x: f32,
    prev_tilt_vel_x: f32,
    prev_tilt_y: f32,
    prev_tilt_vel_y: f32,
    wave_z: f32,
    slope_x: f32,
    slope_y: f32,
    eff_weight: f32,
    dt_sec: f32,
    is_creature: bool,
    ground_clearance_m: f32,
) -> BuoyancyStepOut {
    let dt = clamp_f32(sanitize_f32(dt_sec), 0.0, 0.05);
    let w = clamp_f32(sanitize_f32(eff_weight), 0.0, 2.0);
    let max_bob = (BUOYANCY_MAX_BOB_MM as f32) * 0.001;
    let max_tilt = (BUOYANCY_MAX_TILT_MILLIRAD as f32) * 0.001;
    let clear = clamp_f32(sanitize_f32(ground_clearance_m), 0.0, max_bob);

    let wz = sanitize_f32(wave_z);
    let sx = sanitize_f32(slope_x);
    let sy = sanitize_f32(slope_y);

    let raw_target_z = clamp_f32(wz * w, -max_bob, max_bob);
    let target_z = if is_creature {
        let clear_mm = ((clear * 1000.0) + 0.5).max(0.0) as u32;
        let clamped_mm = clamp_creature_bob_mm(meters_to_mm_i32(raw_target_z), clear_mm);
        clamp_f32((clamped_mm as f32) * 0.001, -clear, max_bob)
    } else {
        raw_target_z
    };

    let pos = clamp_f32(sanitize_f32(prev_bob_z), -max_bob, max_bob);
    let vel = clamp_f32(sanitize_f32(prev_bob_vel_z), -4.0, 4.0);
    let omega = if is_creature { 6.5 } else { 4.5 };
    let zeta = 0.85;
    let omega2 = omega * omega;
    let damp = 2.0 * zeta * omega;

    let acc_z = omega2 * (target_z - pos) - damp * vel;
    let mut vel_new = clamp_f32(vel + acc_z * dt, -4.0, 4.0);
    let mut pos_new = clamp_f32(pos + vel_new * dt, -max_bob, max_bob);
    if is_creature && pos_new < -clear {
        pos_new = -clear;
        if vel_new < 0.0 {
            vel_new = 0.0;
        }
    }

    let (tx_new, tvx_new, ty_new, tvy_new) = if is_creature {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        let atan_y = sy / (1.0 + 0.28 * sy * sy);
        let atan_x = sx / (1.0 + 0.28 * sx * sx);
        let target_tx = clamp_f32(atan_y * 0.70 * w, -max_tilt, max_tilt);
        let target_ty = clamp_f32(-atan_x * 0.70 * w, -max_tilt, max_tilt);

        let tx = clamp_f32(sanitize_f32(prev_tilt_x), -max_tilt, max_tilt);
        let tvx = clamp_f32(sanitize_f32(prev_tilt_vel_x), -4.0, 4.0);
        let acc_tx = omega2 * (target_tx - tx) - damp * tvx;
        let tvx_n = clamp_f32(tvx + acc_tx * dt, -4.0, 4.0);
        let tx_n = clamp_f32(tx + tvx_n * dt, -max_tilt, max_tilt);

        let ty = clamp_f32(sanitize_f32(prev_tilt_y), -max_tilt, max_tilt);
        let tvy = clamp_f32(sanitize_f32(prev_tilt_vel_y), -4.0, 4.0);
        let acc_ty = omega2 * (target_ty - ty) - damp * tvy;
        let tvy_n = clamp_f32(tvy + acc_ty * dt, -4.0, 4.0);
        let ty_n = clamp_f32(ty + tvy_n * dt, -max_tilt, max_tilt);

        (tx_n, tvx_n, ty_n, tvy_n)
    };

    let active = if w > 1e-4
        || pos_new.abs() > 1e-4
        || vel_new.abs() > 1e-3
        || tx_new.abs() > 1e-4
        || ty_new.abs() > 1e-4
    {
        1
    } else {
        0
    };

    BuoyancyStepOut {
        bob_z: if active == 0 { 0.0 } else { pos_new },
        bob_vel_z: if active == 0 { 0.0 } else { vel_new },
        tilt_x: if active == 0 { 0.0 } else { tx_new },
        tilt_vel_x: if active == 0 { 0.0 } else { tvx_new },
        tilt_y: if active == 0 { 0.0 } else { ty_new },
        tilt_vel_y: if active == 0 { 0.0 } else { tvy_new },
        active,
        _pad: 0,
    }
}

/// Pack the five independent simulation control flags into `uFlCounts.z`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ((r & FLAG_RESET) != 0) == reset,
        ((r & FLAG_SPLASHES) != 0) == splashes_on,
        ((r & FLAG_FFT_READY) != 0) == fft_ready,
        ((r & FLAG_OBS_READY) != 0) == obs_ready,
        ((r & FLAG_NS_READY) != 0) == ns_ready,
))]
pub fn pack_flags(
    reset: bool,
    splashes_on: bool,
    fft_ready: bool,
    obs_ready: bool,
    ns_ready: bool,
) -> i32 {
    let b_reset: i32 = if reset { FLAG_RESET } else { 0 };
    let b_splashes: i32 = if splashes_on { FLAG_SPLASHES } else { 0 };
    let b_fft: i32 = if fft_ready { FLAG_FFT_READY } else { 0 };
    let b_obs: i32 = if obs_ready { FLAG_OBS_READY } else { 0 };
    let b_ns: i32 = if ns_ready { FLAG_NS_READY } else { 0 };
    let flags = (((b_reset | b_splashes) | b_fft) | b_obs) | b_ns;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_pack_flags(b_reset, b_splashes, b_fft, b_obs, b_ns);
    }
    flags
}

/// Produce per-substep texel shift and flag mask: clipmap shifts and `FLAG_RESET` apply only
/// on `substep_idx == 0`, while `FLAG_SPLASHES`, `FLAG_FFT_READY`, `FLAG_OBS_READY`, and
/// `FLAG_NS_READY` apply to every substep.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        substep_idx > 0 ==> (r.shift_x == 0 && r.shift_y == 0 && (r.flags & FLAG_RESET) == 0),
        substep_idx == 0 ==> (r.shift_x == shift_x && r.shift_y == shift_y && ((r.flags & FLAG_RESET) != 0) == reset),
        ((r.flags & FLAG_SPLASHES) != 0) == splashes_on,
        ((r.flags & FLAG_FFT_READY) != 0) == fft_ready,
        ((r.flags & FLAG_OBS_READY) != 0) == obs_ready,
        ((r.flags & FLAG_NS_READY) != 0) == ns_ready,
))]
pub fn substep_control(
    substep_idx: u32,
    shift_x: i32,
    shift_y: i32,
    reset: bool,
    splashes_on: bool,
    fft_ready: bool,
    obs_ready: bool,
    ns_ready: bool,
) -> SubstepControl {
    let apply_shift = substep_idx == 0;
    let flags = pack_flags(apply_shift && reset, splashes_on, fft_ready, obs_ready, ns_ready);
    SubstepControl {
        shift_x: if apply_shift { shift_x } else { 0 },
        shift_y: if apply_shift { shift_y } else { 0 },
        flags,
    }
}

/// Round `block_bytes` up to a 256-byte dynamic UBO slice stride.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        block_bytes <= MAX_UBO_BLOCK_BYTES,
    ensures
        r as int == spec_ubo_slice_stride(block_bytes as int),
        r % UBO_ALIGN == 0,
        r >= block_bytes,
        r < block_bytes + UBO_ALIGN,
))]
pub fn ubo_slice_stride(block_bytes: usize) -> usize {
    let rem = block_bytes % UBO_ALIGN;
    if rem == 0 {
        block_bytes
    } else {
        block_bytes + (UBO_ALIGN - rem)
    }
}

/// Byte offset of dynamic UBO slice `slice_idx` (`0..=MAX_SUBSTEPS_CAP`), guaranteed 256-byte
/// aligned and strictly within `(MAX_SUBSTEPS_CAP + 1) * stride`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        slice_idx <= MAX_SUBSTEPS_CAP,
        block_bytes <= MAX_UBO_BLOCK_BYTES,
    ensures
        r % UBO_ALIGN == 0,
        r as int == (slice_idx as int) * spec_ubo_slice_stride(block_bytes as int),
        (r as int) + (block_bytes as int) <= ((MAX_SUBSTEPS_CAP as int) + 1) * spec_ubo_slice_stride(block_bytes as int),
))]
pub fn ubo_slice_offset(slice_idx: u32, block_bytes: usize) -> usize {
    let stride = ubo_slice_stride(block_bytes);
    let idx = slice_idx as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        let s = stride as int;
        let q = s / (UBO_ALIGN as int);
        assert(s == q * (UBO_ALIGN as int));
        assert(s <= (MAX_UBO_BLOCK_BYTES as int) + (UBO_ALIGN as int));
        if slice_idx == 0 {
            assert(0 * s == 0);
        } else if slice_idx == 1 {
            assert(1 * s == s);
        } else if slice_idx == 2 {
            assert(2 * s == (2 * q) * (UBO_ALIGN as int));
            assert(((2 * q) * (UBO_ALIGN as int)) % (UBO_ALIGN as int) == 0);
        } else {
            assert(slice_idx == 3);
            assert(3 * s == (3 * q) * (UBO_ALIGN as int));
            assert(((3 * q) * (UBO_ALIGN as int)) % (UBO_ALIGN as int) == 0);
        }
        assert((idx as int) * s <= 3 * ((MAX_UBO_BLOCK_BYTES as int) + (UBO_ALIGN as int)));
    }
    idx * stride
}

/// Exact output vertex count (`tri_count * 3`) with overflow freedom proved in Verus.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        tri_count <= SUBDIV_MAX_OUT_TRIS,
    ensures
        r as int == (tri_count as int) * 3,
        r % 3 == 0,
))]
pub fn subdiv_output_verts_for_tris(tri_count: u32) -> u32 {
    tri_count * 3u32
}

/// Maximum whole triangles that fit inside an output buffer of `out_cap_verts` vertices.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r as int == (out_cap_verts as int) / 3,
        (r as int) * 3 <= out_cap_verts as int,
        (out_cap_verts as int) - (r as int) * 3 < 3,
))]
pub fn subdiv_tri_cap_from_verts(out_cap_verts: u32) -> u32 {
    out_cap_verts / 3u32
}

/// Number of whole input triangles represented by `index_count` triangle-list indices.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r as int == (index_count as int) / 3,
        (r as int) * 3 <= index_count as int,
        (index_count as int) - (r as int) * 3 < 3,
))]
pub fn subdiv_index_tri_count(index_count: u32) -> u32 {
    index_count / 3u32
}

/// Validate that a `MeshArena.Section.Mirror` float vertex stride holds at least 8 lanes
/// (`pos[0..3]`, `nrm[3..6]`, `uv[6..8]`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (vert_stride_floats >= SUBDIV_MIN_STRIDE_FLOATS),
))]
pub fn subdiv_stride_valid(vert_stride_floats: u32) -> bool {
    vert_stride_floats >= SUBDIV_MIN_STRIDE_FLOATS
}

/// Strictly monotonic uniform edge-length coarsener (in millimetres) used by `VkFluidSubdivSync`
/// when a scene's exact subdivided vertex count exceeds `max_verts`.
///
/// Steps `cur_edge_mm` up cleanly past longest-edge bisection's `sqrt(2)` power-of-2 cliff
/// (`+20%` per step, or `+42%` when at least 2x over budget) while clamping to
/// `[SUBDIV_MIN_EDGE_MM, SUBDIV_MAX_EDGE_MM]`, guaranteeing finite termination with zero
/// per-tile budget starvation.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= SUBDIV_MIN_EDGE_MM,
        r <= SUBDIV_MAX_EDGE_MM,
        (exact_verts <= max_verts || max_verts == 0) ==> (
            r == (if cur_edge_mm < SUBDIV_MIN_EDGE_MM {
                SUBDIV_MIN_EDGE_MM
            } else if cur_edge_mm > SUBDIV_MAX_EDGE_MM {
                SUBDIV_MAX_EDGE_MM
            } else {
                cur_edge_mm
            })
        ),
        (exact_verts > max_verts && max_verts > 0 && cur_edge_mm < SUBDIV_MAX_EDGE_MM) ==> (
            r > cur_edge_mm
        ),
))]
pub fn subdiv_next_edge_mm(cur_edge_mm: u32, exact_verts: u32, max_verts: u32) -> u32 {
    let cur = if cur_edge_mm < SUBDIV_MIN_EDGE_MM {
        SUBDIV_MIN_EDGE_MM
    } else if cur_edge_mm > SUBDIV_MAX_EDGE_MM {
        SUBDIV_MAX_EDGE_MM
    } else {
        cur_edge_mm
    };
    if exact_verts <= max_verts || max_verts == 0 || cur >= SUBDIV_MAX_EDGE_MM {
        return cur;
    }
    let over_2x = (exact_verts as u64) >= (max_verts as u64) * 2u64;
    let factor: u64 = if over_2x { 142u64 } else { 120u64 };
    let scaled = ((cur as u64) * factor + 99u64) / 100u64;
    let stepped = if scaled <= (cur as u64) {
        (cur as u64) + 1u64
    } else {
        scaled
    };
    if stepped > (SUBDIV_MAX_EDGE_MM as u64) {
        SUBDIV_MAX_EDGE_MM
    } else {
        stepped as u32
    }
}

/// Quantized discrete FFT ocean wind-change detector (units are `round(val * 1000)`).
/// Returns `true` iff initial spectrum synthesis has not run yet or either wind direction
/// or wind speed drifted by more than `FFT_WIND_QUANT_THRESHOLD` (~0.025).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (
            !init_done
            || ((new_dir_q as int) - (prev_dir_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((prev_dir_q as int) - (new_dir_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((new_spd_q as int) - (prev_spd_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((prev_spd_q as int) - (new_spd_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
        ),
))]
pub fn fft_wind_dirty(
    prev_dir_q: i32,
    prev_spd_q: i32,
    new_dir_q: i32,
    new_spd_q: i32,
    init_done: bool,
) -> bool {
    if !init_done {
        return true;
    }
    let dd = (new_dir_q as i64) - (prev_dir_q as i64);
    let ds = (new_spd_q as i64) - (prev_spd_q as i64);
    let abs_dd = if dd < 0 { -dd } else { dd };
    let abs_ds = if ds < 0 { -ds } else { ds };
    let thresh = FFT_WIND_QUANT_THRESHOLD as i64;
    abs_dd > thresh || abs_ds > thresh
}

/// Quantized discrete FFT ocean spectrum-change detector (units are `round(val * 1000)`).
/// Returns `true` iff initial spectrum synthesis has not run yet or any of wind direction
/// `(x, y)`, wind speed, or wave height scale drifted by more than `FFT_WIND_QUANT_THRESHOLD`.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (
            !init_done
            || ((new_dir_x_q as int) - (prev_dir_x_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((prev_dir_x_q as int) - (new_dir_x_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((new_dir_y_q as int) - (prev_dir_y_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((prev_dir_y_q as int) - (new_dir_y_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((new_spd_q as int) - (prev_spd_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((prev_spd_q as int) - (new_spd_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((new_scale_q as int) - (prev_scale_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
            || ((prev_scale_q as int) - (new_scale_q as int)) > (FFT_WIND_QUANT_THRESHOLD as int)
        ),
))]
pub fn fft_spectrum_dirty(
    prev_dir_x_q: i32,
    prev_dir_y_q: i32,
    prev_spd_q: i32,
    prev_scale_q: i32,
    new_dir_x_q: i32,
    new_dir_y_q: i32,
    new_spd_q: i32,
    new_scale_q: i32,
    init_done: bool,
) -> bool {
    if !init_done {
        return true;
    }
    let ddx = (new_dir_x_q as i64) - (prev_dir_x_q as i64);
    let ddy = (new_dir_y_q as i64) - (prev_dir_y_q as i64);
    let ds = (new_spd_q as i64) - (prev_spd_q as i64);
    let dw = (new_scale_q as i64) - (prev_scale_q as i64);
    let abs_ddx = if ddx < 0 { -ddx } else { ddx };
    let abs_ddy = if ddy < 0 { -ddy } else { ddy };
    let abs_ds = if ds < 0 { -ds } else { ds };
    let abs_dw = if dw < 0 { -dw } else { dw };
    let thresh = FFT_WIND_QUANT_THRESHOLD as i64;
    abs_ddx > thresh || abs_ddy > thresh || abs_ds > thresh || abs_dw > thresh
}

/// Returns `true` iff the top-down solid obstacle capture must be refreshed this frame
/// (explicitly dirtied, clipmap origin shifted, or full simulation reset).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (obs_dirty || clipmap_moved || reset),
))]
pub fn obs_capture_needed(obs_dirty: bool, clipmap_moved: bool, reset: bool) -> bool {
    obs_dirty || clipmap_moved || reset
}

/// Returns `true` iff the clipmap origin may advance this frame: only on frames that will
/// dispatch at least one ripple substep (or initialize/reset the clipmap), so a `substeps == 0`
/// frame at >60 FPS never advances `origin` without shifting `uFlSim` or loses its texel shift.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (substeps > 0 || !has_origin || needs_reset),
))]
pub fn clipmap_should_step(substeps: u32, has_origin: bool, needs_reset: bool) -> bool {
    substeps > 0 || !has_origin || needs_reset
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn sanitize_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn abs_f32(v: f32) -> f32 {
    if v < 0.0 { -v } else { v }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn quantize_milli(v: f32) -> i32 {
    let clamped = clamp_f32(sanitize_f32(v), -100_000.0, 100_000.0);
    let scaled = (clamped as f64) * 1000.0;
    let rounded = if scaled >= 0.0 {
        scaled + 0.5
    } else {
        scaled - 0.5
    };
    rounded as i32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn cmp_vert_pos(a: &SubdivWaterVert, b: &SubdivWaterVert) -> Ordering {
    a.px.total_cmp(&b.px)
        .then_with(|| a.py.total_cmp(&b.py))
        .then_with(|| a.pz.total_cmp(&b.pz))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn sort_pair_pos<'a>(
    a: &'a SubdivWaterVert,
    b: &'a SubdivWaterVert,
) -> (&'a SubdivWaterVert, &'a SubdivWaterVert) {
    if cmp_vert_pos(a, b) == Ordering::Greater {
        (b, a)
    } else {
        (a, b)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn edge_len_sq(a: &SubdivWaterVert, b: &SubdivWaterVert) -> f32 {
    let (lo, hi) = sort_pair_pos(a, b);
    let dx = hi.px - lo.px;
    let dy = hi.py - lo.py;
    let dz = hi.pz - lo.pz;
    dx * dx + dy * dy + dz * dz
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn edge_better(
    l_cand: f32,
    c0: &SubdivWaterVert,
    c1: &SubdivWaterVert,
    l_best: f32,
    b0: &SubdivWaterVert,
    b1: &SubdivWaterVert,
) -> bool {
    let max_l = if l_cand > l_best { l_cand } else { l_best };
    let tol = 1e-5 * max_l;
    if l_cand > l_best + tol {
        return true;
    }
    if l_best > l_cand + tol {
        return false;
    }
    let (clo, chi) = sort_pair_pos(c0, c1);
    let (blo, bhi) = sort_pair_pos(b0, b1);
    cmp_vert_pos(clo, blo)
        .then_with(|| cmp_vert_pos(chi, bhi))
        == Ordering::Greater
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn midpoint_vert(a: &SubdivWaterVert, b: &SubdivWaterVert, draw_slot: f32) -> SubdivWaterVert {
    let (lo, hi) = sort_pair_pos(a, b);
    let nx_sum = lo.nx + hi.nx;
    let ny_sum = lo.ny + hi.ny;
    let nz_sum = lo.nz + hi.nz;
    let n_len = sqrt_f32(nx_sum * nx_sum + ny_sum * ny_sum + nz_sum * nz_sum);
    let (nx, ny, nz) = if n_len > 1e-6 {
        let inv = 1.0 / n_len;
        (nx_sum * inv, ny_sum * inv, nz_sum * inv)
    } else {
        (0.5 * nx_sum, 0.5 * ny_sum, 0.5 * nz_sum)
    };
    SubdivWaterVert {
        px: 0.5 * (lo.px + hi.px),
        py: 0.5 * (lo.py + hi.py),
        pz: 0.5 * (lo.pz + hi.pz),
        u: 0.5 * (lo.u + hi.u),
        v: 0.5 * (lo.v + hi.v),
        nx,
        ny,
        nz,
        draw_slot,
    }
}

#[derive(Copy, Clone, Default)]
struct SubdivWorkTri {
    a: SubdivWaterVert,
    b: SubdivWaterVert,
    c: SubdivWaterVert,
    depth: u32,
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn subdiv_tri_is_horizontal(v0: &SubdivWaterVert, v1: &SubdivWaterVert, v2: &SubdivWaterVert) -> bool {
    let e1x = v1.px - v0.px;
    let e1y = v1.py - v0.py;
    let e1z = v1.pz - v0.pz;
    let e2x = v2.px - v0.px;
    let e2y = v2.py - v0.py;
    let e2z = v2.pz - v0.pz;
    let fnx = e1y * e2z - e1z * e2y;
    let fny = e1z * e2x - e1x * e2z;
    let fnz = e1x * e2y - e1y * e2x;
    let fn_len = sqrt_f32(fnx * fnx + fny * fny + fnz * fnz);
    let face_horiz = fn_len > 1e-8 && (abs_f32(fnz) / fn_len) > 0.75;

    let anx = v0.nx + v1.nx + v2.nx;
    let any = v0.ny + v1.ny + v2.ny;
    let anz = v0.nz + v1.nz + v2.nz;
    let an_len = sqrt_f32(anx * anx + any * any + anz * anz);
    let vtx_horiz = an_len > 1e-6 && (abs_f32(anz) / an_len) > 0.75;

    face_horiz || vtx_horiz
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn subdiv_pick_longest_edge(tri: &SubdivWorkTri) -> (u8, f32) {
    let l0 = edge_len_sq(&tri.a, &tri.b);
    let l1 = edge_len_sq(&tri.b, &tri.c);
    let l2 = edge_len_sq(&tri.c, &tri.a);

    let mut best_edge = 0u8;
    let mut best_len_sq = l0;
    if edge_better(l1, &tri.b, &tri.c, best_len_sq, &tri.a, &tri.b) {
        best_edge = 1;
        best_len_sq = l1;
    }
    let (b0, b1) = if best_edge == 0 {
        (&tri.a, &tri.b)
    } else {
        (&tri.b, &tri.c)
    };
    if edge_better(l2, &tri.c, &tri.a, best_len_sq, b0, b1) {
        best_edge = 2;
        best_len_sq = l2;
    }
    (best_edge, best_len_sq)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn subdiv_bisect_tri(tri: &SubdivWorkTri, best_edge: u8, slot: f32) -> (SubdivWorkTri, SubdivWorkTri) {
    let next_depth = tri.depth + 1;
    match best_edge {
        0 => {
            let m = midpoint_vert(&tri.a, &tri.b, slot);
            (
                SubdivWorkTri { a: tri.a, b: m, c: tri.c, depth: next_depth },
                SubdivWorkTri { a: m, b: tri.b, c: tri.c, depth: next_depth },
            )
        }
        1 => {
            let m = midpoint_vert(&tri.b, &tri.c, slot);
            (
                SubdivWorkTri { a: tri.a, b: tri.b, c: m, depth: next_depth },
                SubdivWorkTri { a: tri.a, b: m, c: tri.c, depth: next_depth },
            )
        }
        _ => {
            let m = midpoint_vert(&tri.c, &tri.a, slot);
            (
                SubdivWorkTri { a: tri.a, b: tri.b, c: m, depth: next_depth },
                SubdivWorkTri { a: m, b: tri.b, c: tri.c, depth: next_depth },
            )
        }
    }
}

/// Is a water mesh upright-only once placed in the world? True when it has at least one in-bounds
/// triangle and none that `subdiv_tri_is_horizontal` would call a pool face after the part's world
/// rotation `linear` is applied to its positions and normals. `linear` is the row-vector 3x3
/// (`world = local * linear`), laid out as System.Numerics' `Matrix4x4` `M11..M33`; translation
/// cannot change a normal, so it is left out.
///
/// The fluid path cannot simulate a pool on such a mesh: the regular subdivider passes every one of
/// its triangles through unsubdivided. Unless waterfall detection claims it, the slot stays with the
/// stock water stage (a bumpy-shiny portal pane, say). False for a bad stride or no usable triangle, so
/// unreadable meshes keep the fluid path's old ownership.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn water_mesh_upright_only(
    verts: &[f32],
    vert_stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    linear: &[f32; 9],
) -> bool {
    if vert_stride_floats > (u32::MAX as usize) || !subdiv_stride_valid(vert_stride_floats as u32) {
        return false;
    }
    let effective_verts = vert_count.min(verts.len() / vert_stride_floats);
    let idx_len_u32 = indices.len().min(u32::MAX as usize) as u32;
    let in_tris = subdiv_index_tri_count(idx_len_u32) as usize;
    let l = [
        sanitize_f32(linear[0]), sanitize_f32(linear[1]), sanitize_f32(linear[2]),
        sanitize_f32(linear[3]), sanitize_f32(linear[4]), sanitize_f32(linear[5]),
        sanitize_f32(linear[6]), sanitize_f32(linear[7]), sanitize_f32(linear[8]),
    ];
    let world_vert = |vi: usize| -> SubdivWaterVert {
        let b = vi * vert_stride_floats;
        let (x, y, z) = (sanitize_f32(verts[b]), sanitize_f32(verts[b + 1]), sanitize_f32(verts[b + 2]));
        let (nx, ny, nz) = (sanitize_f32(verts[b + 3]), sanitize_f32(verts[b + 4]), sanitize_f32(verts[b + 5]));
        SubdivWaterVert {
            px: x * l[0] + y * l[3] + z * l[6],
            py: x * l[1] + y * l[4] + z * l[7],
            pz: x * l[2] + y * l[5] + z * l[8],
            u: 0.0,
            v: 0.0,
            nx: nx * l[0] + ny * l[3] + nz * l[6],
            ny: nx * l[1] + ny * l[4] + nz * l[7],
            nz: nx * l[2] + ny * l[5] + nz * l[8],
            draw_slot: 0.0,
        }
    };
    let mut any_tri = false;
    for t in 0..in_tris {
        let i0 = indices[t * 3] as usize;
        let i1 = indices[t * 3 + 1] as usize;
        let i2 = indices[t * 3 + 2] as usize;
        if i0 >= effective_verts || i1 >= effective_verts || i2 >= effective_verts {
            continue;
        }
        let (a, b, c) = (world_vert(i0), world_vert(i1), world_vert(i2));
        if subdiv_tri_is_horizontal(&a, &b, &c) {
            return false;
        }
        // A triangle that collapsed to no face and no normal (zero-area, or a degenerate transform)
        // says nothing about which way the mesh faces.
        let (e1x, e1y, e1z) = (b.px - a.px, b.py - a.py, b.pz - a.pz);
        let (e2x, e2y, e2z) = (c.px - a.px, c.py - a.py, c.pz - a.pz);
        let (fx, fy, fz) = (e1y * e2z - e1z * e2y, e1z * e2x - e1x * e2z, e1x * e2y - e1y * e2x);
        let (nx, ny, nz) = (a.nx + b.nx + c.nx, a.ny + b.ny + c.ny, a.nz + b.nz + c.nz);
        if fx * fx + fy * fy + fz * fz > 1e-16 || nx * nx + ny * ny + nz * nz > 1e-12 {
            any_tri = true;
        }
    }
    any_tri
}

/// Exact dry-run vertex counter for `subdivide_water_triangles`.
///
/// Runs the identical waterfall filter, longest-edge bisection predicate, and `SUBDIV_MAX_DEPTH`
/// termination rule without writing any vertices, so `VkFluidSubdivSync` can solve for the finest
/// uniform `max_edge_m` that fits every water tile inside `FluidSubdivMaxVerts` with zero per-tile
/// starvation and zero inter-tile T-junction cracks.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn count_subdiv_water_verts(
    verts: &[f32],
    vert_stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    world_scale: f32,
    max_edge_m: f32,
) -> u32 {
    count_subdiv_verts_inner(verts, vert_stride_floats, vert_count, indices, world_scale, max_edge_m, false)
}

/// Exact dry-run vertex counter for `subdivide_waterfall_triangles` (subdivides vertical and
/// sloped waterfall triangles as well as horizontal lip triangles).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn count_subdiv_waterfall_verts(
    verts: &[f32],
    vert_stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    world_scale: f32,
    max_edge_m: f32,
) -> u32 {
    count_subdiv_verts_inner(verts, vert_stride_floats, vert_count, indices, world_scale, max_edge_m, true)
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn count_subdiv_verts_inner(
    verts: &[f32],
    vert_stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    world_scale: f32,
    max_edge_m: f32,
    include_vertical: bool,
) -> u32 {
    if vert_stride_floats > (u32::MAX as usize)
        || !subdiv_stride_valid(vert_stride_floats as u32)
        || vert_count == 0
        || indices.len() < 3
    {
        return 0;
    }

    let max_verts_in_buf = verts.len() / vert_stride_floats;
    let effective_verts = vert_count.min(max_verts_in_buf);
    if effective_verts == 0 {
        return 0;
    }

    let idx_len_u32 = indices.len().min(u32::MAX as usize) as u32;
    let in_tris = subdiv_index_tri_count(idx_len_u32) as usize;
    if in_tris == 0 {
        return 0;
    }

    let scale = if world_scale.is_finite() && world_scale > 1e-6 {
        world_scale
    } else {
        1.0
    };
    let max_edge = if max_edge_m.is_finite() && max_edge_m > 0.01 {
        max_edge_m
    } else {
        0.5
    };
    let max_local_edge = max_edge / scale;
    let max_local_edge_sq = max_local_edge * max_local_edge;

    const STACK_CAP: usize = (SUBDIV_MAX_DEPTH as usize) + 5;
    let mut stack = [SubdivWorkTri::default(); STACK_CAP];
    let mut emitted_tris: u32 = 0;

    let read_vert = |vi: usize| -> SubdivWaterVert {
        let base = vi * vert_stride_floats;
        SubdivWaterVert {
            px: sanitize_f32(verts[base]),
            py: sanitize_f32(verts[base + 1]),
            pz: sanitize_f32(verts[base + 2]),
            u: sanitize_f32(verts[base + 6]),
            v: sanitize_f32(verts[base + 7]),
            nx: sanitize_f32(verts[base + 3]),
            ny: sanitize_f32(verts[base + 4]),
            nz: sanitize_f32(verts[base + 5]),
            draw_slot: 0.0,
        }
    };

    for t in 0..in_tris {
        let i0 = indices[t * 3] as usize;
        let i1 = indices[t * 3 + 1] as usize;
        let i2 = indices[t * 3 + 2] as usize;
        if i0 >= effective_verts || i1 >= effective_verts || i2 >= effective_verts {
            continue;
        }

        let v0 = read_vert(i0);
        let v1 = read_vert(i1);
        let v2 = read_vert(i2);

        if !include_vertical && !subdiv_tri_is_horizontal(&v0, &v1, &v2) {
            emitted_tris = emitted_tris.saturating_add(1).min(SUBDIV_MAX_OUT_TRIS);
            continue;
        }

        let mut sp = 1usize;
        stack[0] = SubdivWorkTri {
            a: v0,
            b: v1,
            c: v2,
            depth: 0,
        };

        while sp > 0 {
            sp -= 1;
            let tri = stack[sp];
            let (best_edge, best_len_sq) = subdiv_pick_longest_edge(&tri);

            if tri.depth >= SUBDIV_MAX_DEPTH
                || best_len_sq <= max_local_edge_sq
                || sp + 2 > STACK_CAP
            {
                emitted_tris = emitted_tris.saturating_add(1).min(SUBDIV_MAX_OUT_TRIS);
                continue;
            }

            let (c1, c2) = subdiv_bisect_tri(&tri, best_edge, 0.0);
            stack[sp] = c2;
            stack[sp + 1] = c1;
            sp += 2;
        }
    }

    subdiv_output_verts_for_tris(emitted_tris)
}

/// Pure `#![no_std]`, zero-allocation longest-edge midpoint bisection subdivider for NWN
/// `AlloyClass.Water` triangle meshes (`MeshArena.Section.Mirror` layout: `pos[0..3]`,
/// `nrm[3..6]`, `uv[6..8]`).
///
/// Horizontal water triangles are iteratively bisected along their strictly longest edge
/// (with deterministic canonical endpoint tie-breaking and canonical midpoint averaging so
/// adjacent tiles sharing an edge stay 100% crack-free and T-junction-free) until every edge
/// satisfies `len * world_scale <= max_edge_m` or `SUBDIV_MAX_DEPTH` is reached. Vertical
/// waterfall triangles (`|avg_nrm.z| <= 0.75` and `|face_nrm.z| <= 0.75`) pass through
/// unsubdivided. Returns the exact number of vertices written (always a multiple of 3,
/// bounded by `out_verts.len()`).
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn subdivide_water_triangles(
    verts: &[f32],
    vert_stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    world_scale: f32,
    max_edge_m: f32,
    draw_slot: f32,
    out_verts: &mut [SubdivWaterVert],
) -> usize {
    subdivide_triangles_inner(
        verts, vert_stride_floats, vert_count, indices, world_scale, max_edge_m, draw_slot, out_verts, false,
    )
}

/// Pure `#![no_std]` longest-edge midpoint bisection subdivider for waterfall meshes, subdividing
/// vertical/sloped curtain triangles as well as horizontal crest triangles so waterfalls support
/// smooth normal interpolation and subtle 3D vertex billow.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn subdivide_waterfall_triangles(
    verts: &[f32],
    vert_stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    world_scale: f32,
    max_edge_m: f32,
    draw_slot: f32,
    out_verts: &mut [SubdivWaterVert],
) -> usize {
    subdivide_triangles_inner(
        verts, vert_stride_floats, vert_count, indices, world_scale, max_edge_m, draw_slot, out_verts, true,
    )
}

#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn subdivide_triangles_inner(
    verts: &[f32],
    vert_stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    world_scale: f32,
    max_edge_m: f32,
    draw_slot: f32,
    out_verts: &mut [SubdivWaterVert],
    include_vertical: bool,
) -> usize {
    if vert_stride_floats > (u32::MAX as usize)
        || !subdiv_stride_valid(vert_stride_floats as u32)
        || vert_count == 0
        || indices.len() < 3
        || out_verts.len() < 3
    {
        return 0;
    }

    let max_verts_in_buf = verts.len() / vert_stride_floats;
    let effective_verts = vert_count.min(max_verts_in_buf);
    if effective_verts == 0 {
        return 0;
    }

    let out_cap_u32 = out_verts.len().min(u32::MAX as usize) as u32;
    let tri_cap = subdiv_tri_cap_from_verts(out_cap_u32) as usize;
    if tri_cap == 0 {
        return 0;
    }

    let idx_len_u32 = indices.len().min(u32::MAX as usize) as u32;
    let in_tris = subdiv_index_tri_count(idx_len_u32) as usize;
    if in_tris == 0 {
        return 0;
    }

    let scale = if world_scale.is_finite() && world_scale > 1e-6 {
        world_scale
    } else {
        1.0
    };
    let max_edge = if max_edge_m.is_finite() && max_edge_m > 0.01 {
        max_edge_m
    } else {
        0.5
    };
    let max_local_edge = max_edge / scale;
    let max_local_edge_sq = max_local_edge * max_local_edge;
    let slot = sanitize_f32(draw_slot);

    // LIFO DFS over binary bisection holds at most SUBDIV_MAX_DEPTH + 1 entries; +5 gives headroom.
    const STACK_CAP: usize = (SUBDIV_MAX_DEPTH as usize) + 5;
    let mut stack = [SubdivWorkTri::default(); STACK_CAP];
    let mut emitted_tris = 0usize;

    let read_vert = |vi: usize| -> SubdivWaterVert {
        let base = vi * vert_stride_floats;
        SubdivWaterVert {
            px: sanitize_f32(verts[base]),
            py: sanitize_f32(verts[base + 1]),
            pz: sanitize_f32(verts[base + 2]),
            u: sanitize_f32(verts[base + 6]),
            v: sanitize_f32(verts[base + 7]),
            nx: sanitize_f32(verts[base + 3]),
            ny: sanitize_f32(verts[base + 4]),
            nz: sanitize_f32(verts[base + 5]),
            draw_slot: slot,
        }
    };

    for t in 0..in_tris {
        if emitted_tris >= tri_cap {
            break;
        }
        // Reserve 1 output triangle slot for every remaining unvisited input triangle so a tight
        // vertex budget coarsens subdivision smoothly instead of dropping trailing triangles (holes).
        let remaining_after = in_tris - 1 - t;
        let i0 = indices[t * 3] as usize;
        let i1 = indices[t * 3 + 1] as usize;
        let i2 = indices[t * 3 + 2] as usize;
        if i0 >= effective_verts || i1 >= effective_verts || i2 >= effective_verts {
            continue;
        }

        let v0 = read_vert(i0);
        let v1 = read_vert(i1);
        let v2 = read_vert(i2);

        if !include_vertical && !subdiv_tri_is_horizontal(&v0, &v1, &v2) {
            let o = emitted_tris * 3;
            out_verts[o] = v0;
            out_verts[o + 1] = v1;
            out_verts[o + 2] = v2;
            emitted_tris += 1;
            continue;
        }

        let mut sp = 1usize;
        stack[0] = SubdivWorkTri {
            a: v0,
            b: v1,
            c: v2,
            depth: 0,
        };

        while sp > 0 {
            if emitted_tris >= tri_cap {
                return subdiv_output_verts_for_tris(emitted_tris as u32) as usize;
            }
            sp -= 1;
            let tri = stack[sp];
            let (best_edge, best_len_sq) = subdiv_pick_longest_edge(&tri);

            let can_split = (emitted_tris + sp + 2 + remaining_after) <= tri_cap;
            if tri.depth >= SUBDIV_MAX_DEPTH
                || best_len_sq <= max_local_edge_sq
                || sp + 2 > STACK_CAP
                || !can_split
            {
                let o = emitted_tris * 3;
                out_verts[o] = tri.a;
                out_verts[o + 1] = tri.b;
                out_verts[o + 2] = tri.c;
                emitted_tris += 1;
                continue;
            }

            let (c1, c2) = subdiv_bisect_tri(&tri, best_edge, slot);
            stack[sp] = c2;
            stack[sp + 1] = c1;
            sp += 2;
        }
    }

    subdiv_output_verts_for_tris(emitted_tris as u32) as usize
}

impl FluidWaterCore {
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn new() -> Self {
        Self {
            quality_tier: QUALITY_MEDIUM,
            wave_scale: 1.0,
            frame_seed: 1,
            area: FluidWaterArea::new(),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn reset(&mut self) {
        self.wave_scale = 1.0;
        self.area = FluidWaterArea::new();
    }

    /// Consume and clear the FFT spectrum re-initialization dirty flag, latching the active
    /// wave scale so unchanged settings do not trigger redundant rebuilds.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn take_fft_init_dirty(&mut self) -> bool {
        let dirty = self.area.fft_init_dirty;
        self.area.fft_init_dirty = false;
        if dirty {
            self.area.prev_fft_wave_scale_q = quantize_milli(self.wave_scale);
        }
        dirty
    }

    /// Mark the FFT ocean initial spectrum (`h0`) dirty (for example after GPU image recreation).
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn mark_fft_init_dirty(&mut self) {
        self.area.fft_init_dirty = true;
    }

    /// Record whether the dual-cascade FFT ocean displacement/normal maps have been synthesized.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn set_fft_ready(&mut self, ready: bool) {
        self.area.fft_ready = ready;
    }

    /// Update the scene reference water surface elevation in meters (packed into `uFlOcean.w`).
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn set_water_z(&mut self, water_z: f32) {
        self.area.water_z = clamp_f32(sanitize_f32(water_z), -100_000.0, 100_000.0);
    }

    /// Update the wave height and energy scale multiplier (clamped to `[0.2, 3.0]`),
    /// marking FFT initial spectrum synthesis dirty when the quantized delta exceeds threshold.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn set_wave_scale(&mut self, scale: f32) {
        let finite = if scale.is_finite() { scale } else { 1.0 };
        let clamped = clamp_f32(finite, 0.2, 3.0);
        self.wave_scale = clamped;
        let scale_q = quantize_milli(clamped);
        if fft_spectrum_dirty(0, 0, 0, self.area.prev_fft_wave_scale_q, 0, 0, 0, scale_q, true) {
            self.area.fft_init_dirty = true;
        }
    }

    /// Consume and clear the pending top-down solid obstacle capture dirty flag.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn take_obs_dirty(&mut self) -> bool {
        let dirty = self.area.obs_dirty;
        self.area.obs_dirty = false;
        dirty
    }

    /// Mark the top-down solid obstacle capture dirty so the next frame refreshes it.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn mark_obs_dirty(&mut self) {
        self.area.obs_dirty = true;
    }

    /// Record whether the GPU top-down solid obstacle height/normal map has been captured.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn set_obs_ready(&mut self, ready: bool) {
        self.area.obs_ready = ready;
    }

    /// Record whether the live 128x128 2D incompressible Navier-Stokes velocity field is ready.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn set_ns_ready(&mut self, ready: bool) {
        self.area.ns_ready = ready;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn clear_movers(&mut self) {
        self.area.mover_count = 0;
        self.area.mover_pos = [[0.0; 4]; MAX_MOVERS];
        self.area.mover_vel = [[0.0; 4]; MAX_MOVERS];
    }

    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn push_mover(&mut self, pos_rad: [f32; 4], vel_str: [f32; 4]) -> bool {
        let idx = self.area.mover_count as usize;
        if idx >= MAX_MOVERS {
            return false;
        }
        self.area.mover_pos[idx] = [
            sanitize_f32(pos_rad[0]),
            sanitize_f32(pos_rad[1]),
            sanitize_f32(pos_rad[2]),
            sanitize_f32(pos_rad[3]),
        ];
        self.area.mover_vel[idx] = [
            sanitize_f32(vel_str[0]),
            sanitize_f32(vel_str[1]),
            sanitize_f32(vel_str[2]),
            sanitize_f32(vel_str[3]),
        ];
        self.area.mover_count += 1;
        true
    }

    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn set_movers(&mut self, pos: &[[f32; 4]], vel: &[[f32; 4]]) {
        let n = pos.len().min(vel.len()).min(MAX_MOVERS);
        for i in 0..n {
            self.area.mover_pos[i] = [
                sanitize_f32(pos[i][0]),
                sanitize_f32(pos[i][1]),
                sanitize_f32(pos[i][2]),
                sanitize_f32(pos[i][3]),
            ];
            self.area.mover_vel[i] = [
                sanitize_f32(vel[i][0]),
                sanitize_f32(vel[i][1]),
                sanitize_f32(vel[i][2]),
                sanitize_f32(vel[i][3]),
            ];
        }
        for i in n..MAX_MOVERS {
            self.area.mover_pos[i] = [0.0; 4];
            self.area.mover_vel[i] = [0.0; 4];
        }
        self.area.mover_count = n as u32;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn clear_waterfalls(&mut self) {
        self.area.fall_count = 0;
        self.area.fall_seg = [[0.0; 4]; MAX_WATERFALLS];
        self.area.fall_meta = [[0.0; 4]; MAX_WATERFALLS];
    }

    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn set_waterfalls(&mut self, segs: &[[f32; 4]], metas: &[[f32; 4]]) {
        let n = segs.len().min(metas.len()).min(MAX_WATERFALLS);
        for i in 0..n {
            self.area.fall_seg[i] = [
                sanitize_f32(segs[i][0]),
                sanitize_f32(segs[i][1]),
                sanitize_f32(segs[i][2]),
                sanitize_f32(segs[i][3]),
            ];
            self.area.fall_meta[i] = [
                sanitize_f32(metas[i][0]),
                sanitize_f32(metas[i][1]),
                sanitize_f32(metas[i][2]),
                sanitize_f32(metas[i][3]),
            ];
        }
        for i in n..MAX_WATERFALLS {
            self.area.fall_seg[i] = [0.0; 4];
            self.area.fall_meta[i] = [0.0; 4];
        }
        self.area.fall_count = n as u32;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn origin_world(&self) -> (f32, f32) {
        let spec = quality_spec(self.quality_tier);
        let cell_m = (spec.world_span_m as f32) / (spec.grid_size as f32);
        (
            (self.area.origin_cell_x as f32) * cell_m,
            (self.area.origin_cell_y as f32) * cell_m,
        )
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn advance_frame(
        &mut self,
        scene_id: u32,
        frame_seq: i32,
        quality_tier: u8,
        focus_x: f32,
        focus_y: f32,
        focus_z: f32,
        wind_x: f32,
        wind_y: f32,
        rain_rate: f32,
        dt: f32,
    ) -> FluidFrameSummary {
        let spec = quality_spec(quality_tier);

        // Guard duplicate calls within the same rendered frame.
        if frame_seq >= 0
            && frame_seq == self.area.last_frame
            && self.area.has_origin
            && scene_id == self.area.scene_id
            && quality_tier == self.quality_tier
        {
            let (origin_wx, origin_wy) = self.origin_world();
            return FluidFrameSummary {
                grid_size: spec.grid_size,
                world_span_m: spec.world_span_m,
                particle_cap: spec.particle_cap,
                substeps: 0,
                max_edge_mm: spec.max_edge_mm,
                origin_wx,
                origin_wy,
                shift_x: 0,
                shift_y: 0,
                needs_reset: u8::from(self.area.needs_reset),
                fft_init_dirty: u8::from(self.area.fft_init_dirty),
                fft_ready: u8::from(self.area.fft_ready),
                quality_changed: 0,
                obs_dirty: u8::from(self.area.obs_dirty),
                obs_ready: u8::from(self.area.obs_ready),
                ns_ready: u8::from(self.area.ns_ready),
                _pad1: 0,
            };
        }

        let scene_changed = !self.area.has_origin || scene_id != self.area.scene_id;
        let quality_changed = quality_tier != self.quality_tier;
        if scene_changed {
            self.area = FluidWaterArea::new();
            self.area.scene_id = scene_id;
            self.quality_tier = quality_tier;
        } else if quality_changed {
            self.quality_tier = quality_tier;
            self.area.has_origin = false;
            self.area.has_gpu_origin = false;
            self.area.accum_us = 0;
            self.area.needs_reset = true;
            self.area.obs_dirty = true;
            self.area.ns_ready = false;
            self.area.has_prev_focus = false;
            self.clear_movers();
        }

        let fx = sanitize_f32(focus_x);
        let fy = sanitize_f32(focus_y);
        let fz = sanitize_f32(focus_z);

        let wx = sanitize_f32(wind_x);
        let wy = sanitize_f32(wind_y);
        let wlen = sqrt_f32(wx * wx + wy * wy);
        if wlen > 1e-4 {
            self.area.wind_dir = [wx / wlen, wy / wlen];
            self.area.wind_speed = clamp_f32(wlen, 0.0, 4.0);
        } else {
            self.area.wind_speed = 0.0;
        }
        let dir_qx = quantize_milli(self.area.wind_dir[0]);
        let dir_qy = quantize_milli(self.area.wind_dir[1]);
        let spd_q = quantize_milli(self.area.wind_speed);
        let scale_q = quantize_milli(self.wave_scale);
        if fft_spectrum_dirty(
            self.area.prev_fft_wind_dir_q[0],
            self.area.prev_fft_wind_dir_q[1],
            self.area.prev_fft_wind_spd_q,
            self.area.prev_fft_wave_scale_q,
            dir_qx,
            dir_qy,
            spd_q,
            scale_q,
            self.area.fft_wind_seeded,
        ) {
            self.area.fft_init_dirty = true;
            self.area.prev_fft_wind_dir_q = [dir_qx, dir_qy];
            self.area.prev_fft_wind_spd_q = spd_q;
            self.area.prev_fft_wave_scale_q = scale_q;
            self.area.fft_wind_seeded = true;
        }

        self.area.rain_rate = if rain_rate.is_finite() {
            clamp_f32(rain_rate, 0.0, 1.0)
        } else {
            0.0
        };

        let dt_clamped = if dt.is_finite() && dt > 0.0 {
            clamp_f32(dt, 0.0, (MAX_FRAME_DT_US as f32) * 1e-6)
        } else {
            0.0
        };
        let raw_dt_us = (dt_clamped * 1_000_000.0 + 0.5) as u32;

        let accum_bound = FIXED_DT_US * MAX_SUBSTEPS_CAP - 1;
        let cur_accum = if self.area.accum_us > accum_bound {
            accum_bound
        } else {
            self.area.accum_us
        };
        let acc = step_accumulator(cur_accum, raw_dt_us, spec.max_substeps, self.area.needs_reset);
        self.area.accum_us = acc.new_accum_us;
        self.area.pending_substeps = acc.substeps;

        // Quantize ripple clipmap origin in integer grid cells snapped to `spec.snap_cells`,
        // ONLY on frames that will actually dispatch a ripple substep (or initialize/reset),
        // so >60 FPS frames with `substeps == 0` never shift `uFlOrigin` ahead of `uFlSim`
        // or drop the texel shift before `cx_flrip_cs` consumes it.
        let mut clip_reset = false;
        if clipmap_should_step(acc.substeps, self.area.has_origin, self.area.needs_reset) {
            let cell_m = (spec.world_span_m as f32) / (spec.grid_size as f32);
            let half_m = 0.5 * (spec.world_span_m as f32);
            let snap = spec.snap_cells as i32;
            let lim = MAX_CELL_COORD as f32;
            let raw_cx = clamp_f32(floor_f32((fx - half_m) / cell_m), -lim, lim) as i32;
            let raw_cy = clamp_f32(floor_f32((fy - half_m) / cell_m), -lim, lim) as i32;
            let target_cx = (raw_cx.div_euclid(snap) * snap).clamp(-MAX_CELL_COORD, MAX_CELL_COORD);
            let target_cy = (raw_cy.div_euclid(snap) * snap).clamp(-MAX_CELL_COORD, MAX_CELL_COORD);

            let prev_cx = self.area.origin_cell_x.clamp(-MAX_CELL_COORD, MAX_CELL_COORD);
            let prev_cy = self.area.origin_cell_y.clamp(-MAX_CELL_COORD, MAX_CELL_COORD);
            let clip = step_clipmap(
                self.area.has_origin,
                prev_cx,
                prev_cy,
                target_cx,
                target_cy,
                spec.grid_size,
            );
            self.area.has_origin = true;
            self.area.origin_cell_x = clip.origin_cell_x;
            self.area.origin_cell_y = clip.origin_cell_y;
            // The shift the GPU owes is measured from the origin its clipmaps hold, not from last frame's:
            // frames whose block nobody consumed (water out of view) add up instead of being dropped, and
            // a held distance of half the grid or more resets like a teleport.
            let held = step_clipmap(
                self.area.has_gpu_origin,
                self.area.gpu_cell_x.clamp(-MAX_CELL_COORD, MAX_CELL_COORD),
                self.area.gpu_cell_y.clamp(-MAX_CELL_COORD, MAX_CELL_COORD),
                clip.origin_cell_x,
                clip.origin_cell_y,
                spec.grid_size,
            );
            self.area.shift_x = held.shift_x;
            self.area.shift_y = held.shift_y;
            clip_reset = clip.reset || held.reset;
            if clip_reset {
                self.area.needs_reset = true;
                if self.area.pending_substeps == 0 {
                    self.area.pending_substeps = 1;
                }
            }
            self.area.obs_dirty = obs_capture_needed(self.area.obs_dirty, clip.moved, clip_reset);
        }
        self.area.sim_time_sec += f64::from(dt_clamped);
        self.frame_seed = self
            .frame_seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);

        // Seed default player/focus wake as mover 0; callers may override via `set_movers`.
        self.clear_movers();
        if self.area.has_prev_focus && !clip_reset && dt_clamped > 1e-4 {
            let vx = (fx - self.area.prev_focus[0]) / dt_clamped;
            let vy = (fy - self.area.prev_focus[1]) / dt_clamped;
            let vz = (fz - self.area.prev_focus[2]) / dt_clamped;
            let speed_sq = vx * vx + vy * vy;
            if speed_sq > 0.0025 && speed_sq < 400.0 {
                self.push_mover([fx, fy, fz, 0.45], [vx, vy, vz, 1.0]);
            }
        }
        self.area.prev_focus = [fx, fy, fz];
        self.area.has_prev_focus = true;
        self.area.last_frame = frame_seq;

        let (origin_wx, origin_wy) = self.origin_world();
        FluidFrameSummary {
            grid_size: spec.grid_size,
            world_span_m: spec.world_span_m,
            particle_cap: spec.particle_cap,
            substeps: acc.substeps,
            max_edge_mm: spec.max_edge_mm,
            origin_wx,
            origin_wy,
            shift_x: self.area.shift_x,
            shift_y: self.area.shift_y,
            needs_reset: u8::from(self.area.needs_reset),
            fft_init_dirty: u8::from(self.area.fft_init_dirty),
            fft_ready: u8::from(self.area.fft_ready),
            quality_changed: u8::from(quality_changed),
            obs_dirty: u8::from(self.area.obs_dirty),
            obs_ready: u8::from(self.area.obs_ready),
            ns_ready: u8::from(self.area.ns_ready),
            _pad1: 0,
        }
    }

    /// The world origin the GPU clipmaps are aligned to: where the last consumed block left them, or the
    /// current origin before any block was consumed.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn gpu_origin_world(&self) -> (f32, f32) {
        if !self.area.has_gpu_origin {
            return self.origin_world();
        }
        let spec = quality_spec(self.quality_tier);
        let cell_m = (spec.world_span_m as f32) / (spec.grid_size as f32);
        (
            (self.area.gpu_cell_x as f32) * cell_m,
            (self.area.gpu_cell_y as f32) * cell_m,
        )
    }

    /// The block for substep `substep_idx` of a frame that steps the simulation: the current origin, and on
    /// substep 0 the whole shift the clipmaps owe. `consume_reset` (the frame's last substep) records that
    /// the GPU clipmaps now sit at the current origin.
    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn pack_block(
        &mut self,
        substep_idx: u32,
        consume_reset: bool,
        splashes_on: bool,
        clarity: f32,
        caustics: f32,
        foam: f32,
        splash_strength: f32,
    ) -> FluidBlockRaw {
        self.pack_block_at(substep_idx, consume_reset, false, splashes_on, clarity, caustics, foam, splash_strength)
    }

    /// The block for a frame that shifts no clipmap (no substep due, or only the drip or underwater pass
    /// runs): the origin the GPU clipmaps still hold and a zero shift, so every reader of `uFlOrigin`
    /// stays aligned with the textures. The owed shift is kept for the next stepping frame.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn pack_block_held(
        &mut self,
        splashes_on: bool,
        clarity: f32,
        caustics: f32,
        foam: f32,
        splash_strength: f32,
    ) -> FluidBlockRaw {
        self.pack_block_at(0, false, true, splashes_on, clarity, caustics, foam, splash_strength)
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    fn pack_block_at(
        &mut self,
        substep_idx: u32,
        consume_reset: bool,
        held: bool,
        splashes_on: bool,
        clarity: f32,
        caustics: f32,
        foam: f32,
        splash_strength: f32,
    ) -> FluidBlockRaw {
        let spec = quality_spec(self.quality_tier);
        let ctrl = substep_control(
            substep_idx,
            if held { 0 } else { self.area.shift_x },
            if held { 0 } else { self.area.shift_y },
            self.area.needs_reset,
            splashes_on,
            self.area.fft_ready,
            self.area.obs_ready,
            self.area.ns_ready,
        );
        let (sim_wx, sim_wy) = if held { self.gpu_origin_world() } else { self.origin_world() };
        if consume_reset {
            self.area.needs_reset = false;
            self.area.shift_x = 0;
            self.area.shift_y = 0;
            self.area.has_gpu_origin = true;
            self.area.gpu_cell_x = self.area.origin_cell_x;
            self.area.gpu_cell_y = self.area.origin_cell_y;
        }

        let (origin_wx, origin_wy) = self.origin_world();
        let span_f = spec.world_span_m as f32;
        let grid_f = spec.grid_size as f32;
        let cell_size = span_f / grid_f;
        let seed = self
            .frame_seed
            .wrapping_add(substep_idx.wrapping_mul(0x9E37_79B9));

        FluidBlockRaw {
            origin: [sim_wx, sim_wy, span_f, 1.0 / span_f],
            time: [FIXED_DT_SEC, self.area.sim_time_sec as f32, cell_size, self.area.rain_rate],
            shift: [ctrl.shift_x as f32, ctrl.shift_y as f32, grid_f, 1.0 / grid_f],
            wind: [self.area.wind_dir[0], self.area.wind_dir[1], self.area.wind_speed, self.wave_scale],
            look: [
                sanitize_f32(clarity),
                sanitize_f32(caustics),
                sanitize_f32(foam),
                sanitize_f32(splash_strength),
            ],
            counts: [
                self.area.mover_count.min(MAX_MOVERS as u32) as i32,
                spec.particle_cap as i32,
                ctrl.flags,
                seed as i32,
            ],
            ocean: [OCEAN_L0_M, OCEAN_L1_M, OCEAN_CHOP_SCALE, self.area.water_z],
            obs_bounds: [origin_wx, origin_wy, span_f, 1.0 / span_f],
            river: [0.0; 4],
            mover_pos: self.area.mover_pos,
            mover_vel: self.area.mover_vel,
            fall_ctrl: [
                self.area.fall_count.min(MAX_WATERFALLS as u32) as i32,
                self.area.prev_focus[0].to_bits() as i32,
                self.area.prev_focus[1].to_bits() as i32,
                i32::from(self.area.has_prev_focus),
            ],
            fall_seg: self.area.fall_seg,
            fall_meta: self.area.fall_meta,
            visc_box: [0.0; 4],
            visc: [0.0; 4],
        }
    }
}

#[cfg(not(verus_keep_ghost))]
impl Default for FluidWaterCore {
    fn default() -> Self {
        Self::new()
    }
}

// ---- Verus-verified per-object water submersion wetness, drying & shader bit-packing ----

/// Advance an object's integer wetness level (`0..=WET_LEVEL_MAX`, milli-seconds of remaining
/// drying time: `0` = dry, `60_000` = drenched). While `in_water` is true, wetness ramps up
/// rapidly (`WET_SOAK_RATE = 120x`, saturating in `0.5 s`); once out of water, it dries
/// monotonically over `60.0 s` cleanly to `0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        level_ms <= WET_LEVEL_MAX,
        dt_ms <= WET_MAX_DT_MS,
    ensures
        r <= WET_LEVEL_MAX,
        in_water ==> r >= level_ms,
        !in_water ==> r <= level_ms,
        (!in_water && dt_ms >= level_ms) ==> r == 0,
        (in_water && (level_ms as int) + (dt_ms as int) * (WET_SOAK_RATE as int) >= (WET_LEVEL_MAX as int)) ==> r == WET_LEVEL_MAX,
))]
pub fn step_wet_level(level_ms: u32, dt_ms: u32, in_water: bool) -> u32 {
    if in_water {
        let gain = dt_ms * WET_SOAK_RATE;
        let next = level_ms + gain;
        if next > WET_LEVEL_MAX {
            WET_LEVEL_MAX
        } else {
            next
        }
    } else if dt_ms >= level_ms {
        0
    } else {
        level_ms - dt_ms
    }
}

/// Update the highest wetted height relative to the object's base (`mm`, capped at
/// `WET_MAX_LINE_REL_MM = 2200 mm`). Adds `WET_CAPILLARY_MARGIN_MM` (`150 mm`) for splash
/// wicking while submerged (`submersion_mm >= WET_SUBMERGE_MIN_MM`), preserves the high-water
/// mark while drying, and resets cleanly to `0` once `next_level_ms == 0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        prev_rel_mm <= WET_MAX_LINE_REL_MM,
    ensures
        r <= WET_MAX_LINE_REL_MM,
        next_level_ms == 0 ==> r == 0,
        (in_water && next_level_ms > 0 && submersion_mm >= WET_SUBMERGE_MIN_MM) ==> r >= prev_rel_mm,
))]
pub fn step_wet_line_rel_mm(
    prev_rel_mm: u32,
    submersion_mm: i32,
    in_water: bool,
    next_level_ms: u32,
) -> u32 {
    if next_level_ms == 0 {
        return 0;
    }
    if in_water && submersion_mm >= WET_SUBMERGE_MIN_MM {
        let clamped_sub: u32 = if submersion_mm > WET_MAX_LINE_REL_MM as i32 {
            WET_MAX_LINE_REL_MM
        } else {
            submersion_mm as u32
        };
        let with_cap = clamped_sub + WET_CAPILLARY_MARGIN_MM;
        let target = if with_cap > WET_MAX_LINE_REL_MM {
            WET_MAX_LINE_REL_MM
        } else {
            with_cap
        };
        if target > prev_rel_mm {
            target
        } else {
            prev_rel_mm
        }
    } else {
        prev_rel_mm
    }
}

/// Quantize wetness `level_ms` (`0..=60_000`) into 6 bits (`0..=63`) for `d.ext2.y` bits `4..9`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        level_ms <= WET_LEVEL_MAX,
    ensures
        r <= WET_QUANT_MAX,
        level_ms == 0 ==> r == 0,
        level_ms == WET_LEVEL_MAX ==> r == WET_QUANT_MAX,
))]
pub fn quantize_wet_level(level_ms: u32) -> u32 {
    let num = level_ms * WET_QUANT_MAX + (WET_LEVEL_MAX / 2);
    let q = num / WET_LEVEL_MAX;
    if q > WET_QUANT_MAX {
        WET_QUANT_MAX
    } else {
        q
    }
}

/// Quantize a world-space waterline height (`mm`) into 14 bits (`0..=16383`) at 50 mm (5 cm)
/// steps biased by `WET_TOP_Z_BIAS = 8192`, spanning `[-409.60 m, +409.55 m]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= WET_TOP_Z_MAX,
))]
pub fn quantize_wet_top_z_mm(wet_top_z_mm: i32) -> u32 {
    if wet_top_z_mm <= WET_TOP_Z_MIN_MM {
        0
    } else if wet_top_z_mm >= WET_TOP_Z_MAX_MM {
        WET_TOP_Z_MAX
    } else {
        let shifted: i32 = wet_top_z_mm - WET_TOP_Z_MIN_MM;
        let q: u32 = ((shifted + 25) / WET_TOP_Z_STEP_MM) as u32;
        if q > WET_TOP_Z_MAX {
            WET_TOP_Z_MAX
        } else {
            q
        }
    }
}

/// Pack `CxOrm` + `CxFootprints` low 4 bits (`base_low4`), 6-bit submersion wetness (`wet_q`),
/// and 14-bit world waterline Z (`wet_top_z_q`) into an exact 24-bit integer representable
/// without loss in IEEE-754 `f32` (`d.ext2.y`). Dry objects (`wet_q == 0`) preserve exact
/// low-4-bit identity with zero upper bits set.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        wet_q <= WET_QUANT_MAX,
        wet_top_z_q <= WET_TOP_Z_MAX,
    ensures
        r < WET_EXT2_F32_EXACT_LIMIT,
        (r & WET_EXT2_BASE_MASK) == (base_low4 & WET_EXT2_BASE_MASK),
        wet_q == 0 ==> r == (base_low4 & WET_EXT2_BASE_MASK),
        ((r >> 4u32) & WET_QUANT_MAX) == wet_q,
        wet_q > 0 ==> ((r >> 10u32) & WET_TOP_Z_MAX) == wet_top_z_q,
))]
pub fn pack_wet_ext2_y_bits(base_low4: u32, wet_q: u32, wet_top_z_q: u32) -> u32 {
    let low = base_low4 & WET_EXT2_BASE_MASK;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_low4_bounds(base_low4);
    }
    if wet_q == 0 {
        return low;
    }
    let packed = (low | (wet_q << 4u32)) | (wet_top_z_q << 10u32);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_pack_wet_ext2_y(low, wet_q, wet_top_z_q);
    }
    packed
}

/// Compute quadratic dripping intensity in `[0..=1000]` (milli-units). Returns `0` while
/// submerged or below `WET_DRIP_MIN_LEVEL` (`wetness < 0.08`); peaks at `1000` right after
/// exiting water and tapers quadratically (`wetness^2`) over the 60-second drying window.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        level_ms <= WET_LEVEL_MAX,
    ensures
        r <= 1_000,
        (in_water || level_ms < WET_DRIP_MIN_LEVEL) ==> r == 0,
        (!in_water && level_ms == WET_LEVEL_MAX) ==> r == 1_000,
))]
pub fn drip_rate_milli(level_ms: u32, in_water: bool) -> u32 {
    if in_water || level_ms < WET_DRIP_MIN_LEVEL {
        return 0;
    }
    let w = level_ms / 60;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((w as int) * (w as int) <= 1_000_000) by (nonlinear_arith)
            requires
                0 <= w <= 1_000;
        if level_ms == WET_LEVEL_MAX {
            assert(w == 1_000);
            assert((w as int) * (w as int) == 1_000_000) by (nonlinear_arith)
                requires
                    w == 1_000;
        }
    }
    (w * w) / 1_000
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn meters_to_mm_i32(m: f32) -> i32 {
    if !m.is_finite() {
        return 0;
    }
    let clamped = clamp_f32(m, -500.0, 500.0);
    let scaled = clamped * 1000.0;
    if scaled >= 0.0 {
        (scaled + 0.5) as i32
    } else {
        (scaled - 0.5) as i32
    }
}

/// Step one object's water submersion wetness, high-water line, shader quantization, and drip rate.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn step_wet_object_f32(
    prev_level_ms: u32,
    prev_line_rel_mm: u32,
    dt_sec: f32,
    in_water: bool,
    submersion_m: f32,
    base_z_m: f32,
) -> WetObjectStepOut {
    let clamped_level = prev_level_ms.min(WET_LEVEL_MAX);
    let clamped_rel = prev_line_rel_mm.min(WET_MAX_LINE_REL_MM);
    let dt_clamped = if dt_sec.is_finite() && dt_sec > 0.0 {
        clamp_f32(dt_sec, 0.0, 1.0)
    } else {
        0.0
    };
    let dt_ms = ((dt_clamped * 1000.0 + 0.5) as u32).min(WET_MAX_DT_MS);
    let sub_mm = if in_water {
        meters_to_mm_i32(submersion_m)
    } else {
        0
    };
    let effective_in_water = in_water && sub_mm >= WET_SUBMERGE_MIN_MM;
    let next_level = step_wet_level(clamped_level, dt_ms, effective_in_water);
    let next_rel = step_wet_line_rel_mm(clamped_rel, sub_mm, effective_in_water, next_level);
    let wet_q = quantize_wet_level(next_level);
    let base_z_clean = if base_z_m.is_finite() { base_z_m } else { 0.0 };
    let wet_top_z = base_z_clean + (next_rel as f32) * 0.001;
    let wet_top_z_q = if wet_q > 0 {
        quantize_wet_top_z_mm(meters_to_mm_i32(wet_top_z))
    } else {
        0
    };
    let drip_milli = drip_rate_milli(next_level, effective_in_water);
    WetObjectStepOut {
        level_ms: next_level,
        line_rel_mm: next_rel,
        wet_q,
        wet_top_z_q,
        wetness: (next_level as f32) * (1.0 / (WET_LEVEL_MAX as f32)),
        wet_top_z,
        drip_rate: (drip_milli as f32) * 0.001,
        active: if next_level > 0 { 1 } else { 0 },
    }
}

/// Pack `d.ext2.y` bits directly from live wetness level and world-space `wet_top_z_m`.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn pack_wet_ext2_y_f32(base_low4: u32, level_ms: u32, wet_top_z_m: f32) -> u32 {
    let wet_q = quantize_wet_level(level_ms.min(WET_LEVEL_MAX));
    let top_q = if wet_q > 0 {
        quantize_wet_top_z_mm(meters_to_mm_i32(wet_top_z_m))
    } else {
        0
    };
    pack_wet_ext2_y_bits(base_low4, wet_q, top_q)
}

// ---- Verus-verified underwater camera & half-submerged split-lens controller ----

/// Compute how submerged the camera lens is in `[0..=1000]` milli-units across the near-plane
/// plus wave-amplitude transition band around `water_z_mm`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 1_000,
        (cam_z_mm as int) >= (water_z_mm as int)
            + (if near_half_h_mm < 10 { 10 } else if near_half_h_mm > 2_000 { 2_000 } else { near_half_h_mm as int })
            + (if wave_amp_mm < 0 { 0 } else if wave_amp_mm > 2_000 { 2_000 } else { wave_amp_mm as int })
            ==> r == 0,
        (cam_z_mm as int) <= (water_z_mm as int)
            - (if near_half_h_mm < 10 { 10 } else if near_half_h_mm > 2_000 { 2_000 } else { near_half_h_mm as int })
            - (if wave_amp_mm < 0 { 0 } else if wave_amp_mm > 2_000 { 2_000 } else { wave_amp_mm as int })
            ==> r == 1_000,
        cam_z_mm == water_z_mm ==> r == 500,
))]
pub fn camera_submerge_frac_milli(
    cam_z_mm: i32,
    water_z_mm: i32,
    near_half_h_mm: i32,
    wave_amp_mm: i32,
) -> u32 {
    let half: i32 = if near_half_h_mm < 10 {
        10
    } else if near_half_h_mm > 2_000 {
        2_000
    } else {
        near_half_h_mm
    };
    let wave: i32 = if wave_amp_mm < 0 {
        0
    } else if wave_amp_mm > 2_000 {
        2_000
    } else {
        wave_amp_mm
    };
    let band: i64 = (half as i64) + (wave as i64);
    let diff: i64 = (water_z_mm as i64) - (cam_z_mm as i64);
    if diff <= -band {
        return 0;
    }
    if diff >= band {
        return 1_000;
    }
    let pos: u64 = (diff + band) as u64;
    let num: u64 = pos * 1_000u64;
    let den: u64 = (2 * band) as u64;
    let q: u64 = num / den;
    #[cfg(verus_keep_ghost)]
    proof! {
        let b: int = band as int;
        let p: int = pos as int;
        let n: int = num as int;
        let dn: int = den as int;
        assert(10 <= b && b <= 4_000);
        assert(0 < p && p < 2 * b);
        assert(dn == 2 * b);
        assert(n == p * 1_000);
        assert(0 <= n && n < 1_000 * dn);
        assert(0 <= n / dn && n / dn <= 1_000) by (nonlinear_arith)
            requires
                dn > 0,
                0 <= n && n < 1_000 * dn;
        if cam_z_mm == water_z_mm {
            assert(p == b);
            assert(n == 500 * dn);
            assert(n / dn == 500) by (nonlinear_arith)
                requires
                    dn > 0,
                    n == 500 * dn;
        }
    }
    q as u32
}

/// Step the emerging wet-lens droplet runoff timer (`0..=LENS_WET_MAX_MS`). Soaks rapidly when
/// `submerged_frac_milli >= LENS_SUBMERGE_THRESHOLD_MILLI` and dries linearly over `4.5 s` once
/// back above water.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next <= LENS_WET_MAX_MS,
        submerged_frac_milli >= LENS_SUBMERGE_THRESHOLD_MILLI && prev_ms <= LENS_WET_MAX_MS ==> next >= prev_ms,
        submerged_frac_milli < LENS_SUBMERGE_THRESHOLD_MILLI && prev_ms <= LENS_WET_MAX_MS ==> next <= prev_ms,
        submerged_frac_milli < LENS_SUBMERGE_THRESHOLD_MILLI && dt_ms >= LENS_WET_MAX_MS ==> next == 0,
))]
pub fn step_camera_lens_wet(prev_ms: u32, submerged_frac_milli: u32, dt_ms: u32) -> u32 {
    let cur = if prev_ms > LENS_WET_MAX_MS {
        LENS_WET_MAX_MS
    } else {
        prev_ms
    };
    let dt = if dt_ms > 5_000 { 5_000 } else { dt_ms };
    if submerged_frac_milli >= LENS_SUBMERGE_THRESHOLD_MILLI {
        let gain = dt * LENS_SOAK_RATE;
        if cur >= LENS_WET_MAX_MS || gain >= LENS_WET_MAX_MS - cur {
            LENS_WET_MAX_MS
        } else {
            cur + gain
        }
    } else if cur <= dt {
        0
    } else {
        cur - dt
    }
}

/// Return `true` iff underwater / split-lens / wet-lens camera post-processing should be active:
/// whenever wet-lens runoff remains (`lens_wet_ms > 0`) or the camera is over water and below the
/// wave-crest ceiling plus `CAM_UNDERWATER_MARGIN_MM`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(active =>
    ensures
        lens_wet_ms > 0 ==> active,
        (!over_water && lens_wet_ms == 0) ==> !active,
))]
pub fn camera_underwater_active(
    over_water: bool,
    cam_z_mm: i32,
    water_z_mm: i32,
    near_half_h_mm: i32,
    wave_amp_mm: i32,
    lens_wet_ms: u32,
) -> bool {
    if lens_wet_ms > 0 {
        return true;
    }
    if !over_water {
        return false;
    }
    let half: i32 = if near_half_h_mm < 10 {
        10
    } else if near_half_h_mm > 2_000 {
        2_000
    } else {
        near_half_h_mm
    };
    let wave: i32 = if wave_amp_mm < 0 {
        0
    } else if wave_amp_mm > 2_000 {
        2_000
    } else {
        wave_amp_mm
    };
    (cam_z_mm as i64)
        < (water_z_mm as i64)
            + (half as i64)
            + (wave as i64)
            + (CAM_UNDERWATER_MARGIN_MM as i64)
}

/// Map camera submersion fraction (`0..=1000` milli) to underwater audio low-pass muffle
/// intensity (`0..=1000` milli): dry above `15%`, smooth linear dip across half-submerged
/// (`500 -> 500`), and full underwater muffling at `>= 85%` submersion.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 1_000,
        submerge_frac_milli <= 150 ==> r == 0,
        submerge_frac_milli >= 850 ==> r == 1_000,
        submerge_frac_milli == 500 ==> r == 500,
))]
pub fn underwater_audio_muffle_milli(submerge_frac_milli: u32) -> u32 {
    if submerge_frac_milli <= 150 {
        return 0;
    }
    if submerge_frac_milli >= 850 {
        return 1_000;
    }
    let rel: u32 = submerge_frac_milli - 150;
    let num: u32 = rel * 1_000;
    let out: u32 = num / 700;
    #[cfg(verus_keep_ghost)]
    proof! {
        let r: int = rel as int;
        let n: int = num as int;
        let o: int = out as int;
        assert(0 < r && r < 700);
        assert(n == r * 1_000);
        assert(o == n / 700);
        assert(0 <= o && o <= 1_000) by (nonlinear_arith)
            requires
                0 < r && r < 700,
                n == r * 1_000,
                o == n / 700;
        if submerge_frac_milli == 500 {
            assert(r == 350);
            assert(n == 350_000);
            assert(o == 500);
        }
    }
    out
}

// ---- Verus-verified MTR river & fluid flow parameter normalization ----

/// Clamp an MTR `cx_fluid_flow_space` integer into `{0=channel, 1=local, 2=world, 3=uv}`.
/// Out-of-range values default to `FLOW_SPACE_CHANNEL` (`0`), which solves smooth curved 2D
/// potential flow along riverbanks with zero NWN tile-rotation seams.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        s <= FLOW_SPACE_UV,
        space_raw == 0 ==> s == FLOW_SPACE_CHANNEL,
        space_raw == 1 ==> s == FLOW_SPACE_LOCAL,
        space_raw == 2 ==> s == FLOW_SPACE_WORLD,
        space_raw == 3 ==> s == FLOW_SPACE_UV,
        (space_raw < 0 || space_raw > 3) ==> s == FLOW_SPACE_CHANNEL,
))]
pub fn fluid_flow_space_clamp(space_raw: i32) -> u32 {
    if space_raw == 1 {
        FLOW_SPACE_LOCAL
    } else if space_raw == 2 {
        FLOW_SPACE_WORLD
    } else if space_raw == 3 {
        FLOW_SPACE_UV
    } else {
        FLOW_SPACE_CHANNEL
    }
}

/// Verified even Jacobi iteration count for the 2D Laplace channel-flow solver so ping-pong
/// relaxation always terminates cleanly on buffer A with bounded GPU dispatch cost.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(iters =>
    ensures
        iters >= 32 && iters <= 128,
        iters % 2 == 0,
))]
pub fn fluid_flow_solver_iters(grid_size: u32) -> u32 {
    if grid_size <= 64 {
        64
    } else if grid_size <= 128 {
        FLOW_SOLVER_ITERS
    } else {
        128
    }
}

/// Resolve an MTR `cx_fluid_mode` integer into `{0=auto, 1=calm, 2=river, 3=ocean, 4=waterfall}`.
/// `0` (`auto`, default) stays `FLOW_MODE_AUTO` even when `cx_fluid_flow` is authored so the GPU
/// can gate river flow and ocean swells smoothly by basin `openness` (`uFlObstacle.b`): narrow
/// channels behave as flowing rivers while open harbors and seas sharing the same `.mtr` stop
/// reading river-specific data and run full 3D ocean swells. Explicit `1=calm`, `2=river`,
/// `3=ocean`, and `4=waterfall` remain hard overrides.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(m =>
    ensures
        m <= FLOW_MODE_WATERFALL,
        mode_raw == 1 ==> m == FLOW_MODE_CALM,
        mode_raw == 2 ==> m == FLOW_MODE_RIVER,
        mode_raw == 3 ==> m == FLOW_MODE_OCEAN,
        mode_raw == 4 ==> m == FLOW_MODE_WATERFALL,
        (mode_raw <= 0 || mode_raw > 4) ==> m == FLOW_MODE_AUTO,
))]
pub fn fluid_flow_mode_resolve(mode_raw: i32, _speed_milli: u32) -> u32 {
    if mode_raw == 1 {
        FLOW_MODE_CALM
    } else if mode_raw == 2 {
        FLOW_MODE_RIVER
    } else if mode_raw == 3 {
        FLOW_MODE_OCEAN
    } else if mode_raw == 4 {
        FLOW_MODE_WATERFALL
    } else {
        FLOW_MODE_AUTO
    }
}

/// Sanitize and pack developer-authored `cx_fluid_*` MTR parameters into shader-ready
/// `uFlFlow` (`dir_x, dir_y, speed_mps, space`) and `uFlFlowTune`
/// (`turbulence, foam_mult, mode, has_flowmap`).
///
/// Supports both 2-float `cx_fluid_flow <vx> <vy>` (`has_speed = false`, where magnitude is the
/// speed in m/s) and 3-float `cx_fluid_flow <dx> <dy> <speed>` (`has_speed = true`).
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pack_fluid_flow_params(
    dx: f32,
    dy: f32,
    speed: f32,
    has_speed: bool,
    space_raw: i32,
    mode_raw: i32,
    turbulence: f32,
    has_turbulence: bool,
    foam_mult: f32,
    has_foam: bool,
    has_flowmap: bool,
) -> FluidFlowParamsRaw {
    let sx = sanitize_f32(dx);
    let sy = sanitize_f32(dy);
    let len = sqrt_f32(sx * sx + sy * sy);

    let (dir_x, dir_y, raw_speed) = if has_speed {
        let sp = clamp_f32(sanitize_f32(speed), 0.0, 8.0);
        if len > 1e-4 {
            (sx / len, sy / len, sp)
        } else {
            (0.0, 0.0, 0.0)
        }
    } else if len > 1e-4 {
        (sx / len, sy / len, clamp_f32(len, 0.0, 8.0))
    } else {
        (0.0, 0.0, 0.0)
    };

    let speed_milli = (raw_speed * 1000.0 + 0.5) as u32;
    let space = fluid_flow_space_clamp(space_raw);
    let mode = fluid_flow_mode_resolve(mode_raw, speed_milli);

    let default_turb = if mode == FLOW_MODE_RIVER
        || (mode == FLOW_MODE_AUTO && (speed_milli >= FLOW_AUTO_RIVER_SPEED_MILLI || has_flowmap))
    {
        0.65
    } else {
        1.0
    };
    let turb_val = if has_turbulence && turbulence.is_finite() {
        clamp_f32(turbulence, 0.0, 2.0)
    } else {
        default_turb
    };
    let foam_val = if has_foam && foam_mult.is_finite() {
        clamp_f32(foam_mult, 0.0, 2.0)
    } else {
        1.0
    };

    FluidFlowParamsRaw {
        flow: [dir_x, dir_y, raw_speed, space as f32],
        tune: [
            turb_val,
            foam_val,
            mode as f32,
            if has_flowmap { 1.0 } else { 0.0 },
        ],
    }
}

/// Lowest per-material `cx_fluid_clarity` multiplier: opaque enough for blood, tar or mud.
pub const FLUID_MATTER_CLARITY_MIN: f32 = 0.05;
/// Highest per-material `cx_fluid_clarity` multiplier, matching the `water.clarity` knob ceiling.
pub const FLUID_MATTER_CLARITY_MAX: f32 = 3.0;

/// `uFlMatter.w` of a material that authors no `cx_fluid_texture`: the shader then shows the diffuse
/// texture as far as the material is thick, so plain water (thickness `0`) shows none of it.
pub const FLUID_MATTER_TEXTURE_AUTO: f32 = -1.0;

/// Sanitize and pack developer-authored MTR `cx_fluid_viscosity`, `cx_fluid_thickness`,
/// `cx_fluid_clarity` and `cx_fluid_texture` into the shader-ready `uFlMatter`
/// (`viscosity 0..1, thickness 0..1, clarity multiplier, texture weight 0..1`).
///
/// An absent or non-finite parameter keeps plain water: viscosity `0`, thickness `0`, clarity `1`,
/// and a texture weight of [`FLUID_MATTER_TEXTURE_AUTO`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pack_fluid_matter_params(
    viscosity: f32,
    has_viscosity: bool,
    thickness: f32,
    has_thickness: bool,
    clarity: f32,
    has_clarity: bool,
    texture: f32,
    has_texture: bool,
) -> [f32; 4] {
    let visc = if has_viscosity && viscosity.is_finite() { clamp_f32(viscosity, 0.0, 1.0) } else { 0.0 };
    let thick = if has_thickness && thickness.is_finite() { clamp_f32(thickness, 0.0, 1.0) } else { 0.0 };
    let clar = if has_clarity && clarity.is_finite() {
        clamp_f32(clarity, FLUID_MATTER_CLARITY_MIN, FLUID_MATTER_CLARITY_MAX)
    } else {
        1.0
    };
    let tex = if has_texture && texture.is_finite() { clamp_f32(texture, 0.0, 1.0) } else { FLUID_MATTER_TEXTURE_AUTO };
    [visc, thick, clar, tex]
}

// ---- Verus-verified 3D waterline wall-slice encoder & supercover DDA rasterizer ----

/// Verified full Red+Black SOR sweep count for wet-only screened-Poisson wave diffraction
/// (`cx_flobs_diff_cs.glsl`) over the obstacle clipmap. Each sweep performs two half-steps
/// (red then black), so `1 + 2 * sweeps` dispatches always terminate symmetrically on `FlowPotB`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(sweeps =>
    ensures
        sweeps >= 24 && sweeps <= 64,
        grid_size == FLOW_FIELD_SIZE ==> sweeps == OBS_OPENNESS_DIFF_SWEEPS,
))]
pub fn fluid_openness_diff_sweeps(grid_size: u32) -> u32 {
    if grid_size <= 64 {
        32
    } else if grid_size <= 128 {
        OBS_OPENNESS_DIFF_SWEEPS
    } else {
        64
    }
}

/// Pack quantized raw openness (`0..=1023`) and symmetric 4-neighbor wet-passage bitmask
/// (`0..=15`) into an exact float32 integer `1..=16384` for `cx_flobs_diff_cs.glsl` (`RG32F.g`),
/// leaving `0` for pass-0 seed and `>= 32768` for the dry-cell sentinel while sign encodes parity.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(packed =>
    requires
        raw_q <= OBS_OPENNESS_DIFF_RAW_MAX_Q,
        mask4 <= OBS_OPENNESS_DIFF_MASK_MAX,
    ensures
        packed >= 1 && packed <= OBS_OPENNESS_DIFF_META_MAX,
        (((packed - 1) as u32) >> 4u32) == raw_q,
        (((packed - 1) as u32) & OBS_OPENNESS_DIFF_MASK_MAX) == mask4,
))]
pub fn pack_openness_diff_meta(raw_q: u32, mask4: u32) -> u32 {
    let payload = (raw_q << 4u32) | mask4;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_pack_openness_diff_meta(raw_q, mask4);
    }
    payload + 1u32
}

/// Validate that a solid mesh vertex stride in floats can safely read `px, py, pz` (`[0..=2]`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (stride_floats >= OBS_WALL_SLICE_MIN_STRIDE && stride_floats <= OBS_WALL_SLICE_MAX_STRIDE),
))]
pub fn wall_slice_stride_valid(stride_floats: u32) -> bool {
    stride_floats >= OBS_WALL_SLICE_MIN_STRIDE && stride_floats <= OBS_WALL_SLICE_MAX_STRIDE
}

/// Encode a waterline-crossing triangle's wall height above water (`height_above_water_mm`)
/// into a non-zero `R8` texel code (`1..=255`, step `25 mm`, max `6375 mm`), reserving `0`
/// strictly for texels where no solid geometry intersects the waterline plane.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(code =>
    ensures
        code >= 1 && code <= 255,
        height_above_water_mm <= 25 ==> code == 1,
        height_above_water_mm >= (OBS_WALL_HEIGHT_MAX_MM as i32) ==> code == 255,
))]
pub fn encode_wall_slice_height_mm(height_above_water_mm: i32) -> u8 {
    if height_above_water_mm <= (OBS_WALL_HEIGHT_STEP_MM as i32) {
        1u8
    } else if height_above_water_mm >= (OBS_WALL_HEIGHT_MAX_MM as i32) {
        255u8
    } else {
        let q: u32 = ((height_above_water_mm as u32) + 12u32) / OBS_WALL_HEIGHT_STEP_MM;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(25 < height_above_water_mm && height_above_water_mm < 6_375);
            assert(37 <= (height_above_water_mm as u32) + 12u32 && (height_above_water_mm as u32) + 12u32 <= 6_386);
            assert(1 <= q && q <= 255);
        }
        if q < 1u32 {
            1u8
        } else if q > 255u32 {
            255u8
        } else {
            q as u8
        }
    }
}

/// Compute a bounds-proved flat index into the `grid_res x grid_res` waterline slice buffer.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        grid_res >= 1 && grid_res <= OBS_WALL_SLICE_RES,
        ix < grid_res,
        iy < grid_res,
    ensures
        idx < (grid_res as usize) * (grid_res as usize),
        idx < OBS_WALL_SLICE_CELLS,
))]
pub fn wall_slice_cell_index(ix: u32, iy: u32, grid_res: u32) -> usize {
    let x = ix as usize;
    let y = iy as usize;
    let n = grid_res as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(y + 1 <= n);
        assert((y + 1) * n <= n * n) by (nonlinear_arith)
            requires
                y + 1 <= n,
                n >= 1;
        assert(y * n + n == (y + 1) * n) by (nonlinear_arith);
        assert(y * n + x < y * n + n);
        assert(n * n <= 512 * 512) by (nonlinear_arith)
            requires
                1 <= n && n <= 512;
    }
    y * n + x
}

/// Compute bounds-proved flat float offsets `(o0, o1, o2)` into `verts` for one triangle's three vertices.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        stride_floats >= OBS_WALL_SLICE_MIN_STRIDE as usize,
        stride_floats <= OBS_WALL_SLICE_MAX_STRIDE as usize,
        vert_count <= (usize::MAX / (OBS_WALL_SLICE_MAX_STRIDE as usize)),
        verts_len >= vert_count * stride_floats,
    ensures
        match res {
            Some((o0, o1, o2)) =>
                o0 + 2 < verts_len
                && o1 + 2 < verts_len
                && o2 + 2 < verts_len
                && o0 == (i0 as usize) * stride_floats
                && o1 == (i1 as usize) * stride_floats
                && o2 == (i2 as usize) * stride_floats,
            None =>
                (i0 as usize) >= vert_count
                || (i1 as usize) >= vert_count
                || (i2 as usize) >= vert_count,
        },
))]
pub fn wall_slice_tri_vertex_offsets(
    i0: u16,
    i1: u16,
    i2: u16,
    vert_count: usize,
    stride_floats: usize,
    verts_len: usize,
) -> Option<(usize, usize, usize)> {
    let _ = verts_len;
    let u0 = i0 as usize;
    let u1 = i1 as usize;
    let u2 = i2 as usize;
    if u0 >= vert_count || u1 >= vert_count || u2 >= vert_count {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((u0 + 1) * stride_floats <= vert_count * stride_floats) by (nonlinear_arith)
            requires u0 + 1 <= vert_count, stride_floats >= 3;
        assert(u0 * stride_floats + stride_floats == (u0 + 1) * stride_floats) by (nonlinear_arith);
        assert((u1 + 1) * stride_floats <= vert_count * stride_floats) by (nonlinear_arith)
            requires u1 + 1 <= vert_count, stride_floats >= 3;
        assert(u1 * stride_floats + stride_floats == (u1 + 1) * stride_floats) by (nonlinear_arith);
        assert((u2 + 1) * stride_floats <= vert_count * stride_floats) by (nonlinear_arith)
            requires u2 + 1 <= vert_count, stride_floats >= 3;
        assert(u2 * stride_floats + stride_floats == (u2 + 1) * stride_floats) by (nonlinear_arith);
    }
    Some((u0 * stride_floats, u1 * stride_floats, u2 * stride_floats))
}

/// Soundness of the Z-first triangle rejection envelope: if `tri_min_z > env_max_z` or
/// `tri_max_z <= env_min_z`, no band slice height `band_zs[k]` inside `[env_min_z, env_max_z]`
/// satisfies the crossing test `tri_min_z <= z && tri_max_z > z`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(reject =>
    requires
        tri_min_z <= tri_max_z,
        env_min_z <= env_max_z,
        forall|k: int| 0 <= k < band_zs.len() ==> env_min_z <= band_zs@[k] && band_zs@[k] <= env_max_z,
    ensures
        reject == (tri_min_z > env_max_z || tri_max_z <= env_min_z),
        reject ==> forall|k: int| 0 <= k < band_zs.len() ==> !(tri_min_z <= band_zs@[k] && tri_max_z > band_zs@[k]),
))]
pub fn wall_slice_z_envelope_rejects(
    tri_min_z: i64,
    tri_max_z: i64,
    env_min_z: i64,
    env_max_z: i64,
    band_zs: &[i64],
) -> bool {
    let _ = band_zs;
    tri_min_z > env_max_z || tri_max_z <= env_min_z
}

/// Compute a bounds-proved write index into a `WaterWallSegment` output buffer of length `cap`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        match slot {
            Some(idx) => idx == written && idx < cap && written + 1 <= cap,
            None => written >= cap,
        },
))]
pub fn wall_slice_seg_slot(written: usize, cap: usize) -> Option<usize> {
    if written < cap {
        Some(written)
    } else {
        None
    }
}

/// Validate single-plane per-vertex Z classification (`0` = `<= z_slice`, `1` = `> z_slice`,
/// `>= 2` = non-finite) and decide whether a triangle straddles the slice plane.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (c0 <= 1u8 && c1 <= 1u8 && c2 <= 1u8
            && !(c0 == 0u8 && c1 == 0u8 && c2 == 0u8)
            && !(c0 == 1u8 && c1 == 1u8 && c2 == 1u8)),
))]
pub fn wall_slice_tri_straddles(c0: u8, c1: u8, c2: u8) -> bool {
    if c0 > 1u8 || c1 > 1u8 || c2 > 1u8 {
        return false;
    }
    !(c0 == c1 && c1 == c2)
}

/// Validate multi-band envelope per-vertex Z classification (`0` = `<= env_min_z`,
/// `1` = `env_min_z < z <= env_max_z`, `2` = `> env_max_z`, `>= 3` = non-finite) and decide
/// whether a triangle can cross at least one band inside `[env_min_z, env_max_z]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (c0 <= 2u8 && c1 <= 2u8 && c2 <= 2u8
            && !(c0 == 0u8 && c1 == 0u8 && c2 == 0u8)
            && !(c0 == 2u8 && c1 == 2u8 && c2 == 2u8)),
))]
pub fn wall_slice_tri_band_env_straddles(c0: u8, c1: u8, c2: u8) -> bool {
    if c0 > 2u8 || c1 > 2u8 || c2 > 2u8 {
        return false;
    }
    if (c0 == 0u8 && c1 == 0u8 && c2 == 0u8) || (c0 == 2u8 && c1 == 2u8 && c2 == 2u8) {
        return false;
    }
    true
}

/// Soundness of 2D AABB rejection for a cached `WaterWallSegment` against an obstacle clipmap box:
/// when `reject` holds, no point `(px, py)` inside the segment's AABB intersects the clipmap box.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(reject =>
    requires
        seg_min_x <= seg_max_x,
        seg_min_y <= seg_max_y,
        box_min_x <= box_max_x,
        box_min_y <= box_max_y,
    ensures
        reject == (seg_max_x < box_min_x || seg_min_x > box_max_x
            || seg_max_y < box_min_y || seg_min_y > box_max_y),
        reject ==> forall|px: int, py: int|
            #[trigger] spec_point_in_rect(px, py, seg_min_x as int, seg_max_x as int, seg_min_y as int, seg_max_y as int)
                ==> !spec_point_in_rect(px, py, box_min_x as int, box_max_x as int, box_min_y as int, box_max_y as int),
))]
#[allow(clippy::too_many_arguments)]
pub fn wall_slice_seg_aabb_rejects(
    seg_min_x: i64,
    seg_max_x: i64,
    seg_min_y: i64,
    seg_max_y: i64,
    box_min_x: i64,
    box_max_x: i64,
    box_min_y: i64,
    box_max_y: i64,
) -> bool {
    seg_max_x < box_min_x
        || seg_min_x > box_max_x
        || seg_max_y < box_min_y
        || seg_min_y > box_max_y
}

/// Validate that `grid_res` and `mask_len` safely cover every cell index produced by
/// [`wall_slice_cell_index`] without overflow or out-of-bounds writes.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (grid_res >= 1 && grid_res <= OBS_WALL_SLICE_RES
            && (grid_res as usize) * (grid_res as usize) <= mask_len),
        ok ==> (grid_res as usize) * (grid_res as usize) <= OBS_WALL_SLICE_CELLS,
))]
pub fn wall_slice_mask_ready(grid_res: u32, mask_len: usize) -> bool {
    if grid_res == 0 || grid_res > OBS_WALL_SLICE_RES {
        return false;
    }
    let n = grid_res as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(n * n <= 512 * 512) by (nonlinear_arith)
            requires
                1 <= n && n <= 512;
    }
    n * n <= mask_len
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn xform_world_xy(x: f32, y: f32, z: f32, m: &[f32; 16]) -> (f32, f32) {
    (
        x * m[0] + y * m[4] + z * m[8] + m[12],
        x * m[1] + y * m[5] + z * m[9] + m[13],
    )
}

#[derive(Copy, Clone)]
struct ActiveSliceBand {
    z_slice: f32,
    water_z: f32,
    clip_min_x: f32,
    clip_max_x: f32,
    clip_min_y: f32,
    clip_max_y: f32,
}

impl ActiveSliceBand {
    const ZERO: Self = Self {
        z_slice: 0.0,
        water_z: 0.0,
        clip_min_x: 0.0,
        clip_max_x: 0.0,
        clip_min_y: 0.0,
        clip_max_y: 0.0,
    };
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
#[allow(clippy::too_many_arguments)]
fn stamp_tri_against_band(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    tri_min_x: f32,
    tri_max_x: f32,
    tri_min_y: f32,
    tri_max_y: f32,
    tri_min_z: f32,
    tri_max_z: f32,
    band: ActiveSliceBand,
    obs_ox: f32,
    obs_oy: f32,
    inv_cell: f32,
    grid_res: u32,
    out_mask: &mut [u8],
) -> u32 {
    if tri_min_z > band.z_slice || tri_max_z <= band.z_slice {
        return 0;
    }
    if tri_max_x < band.clip_min_x
        || tri_min_x > band.clip_max_x
        || tri_max_y < band.clip_min_y
        || tri_min_y > band.clip_max_y
    {
        return 0;
    }
    // Partition vertices strictly on (<= z_slice) vs (> z_slice): guarantees exactly
    // two crossing edges without division by zero or degenerate vertex-on-plane misses.
    let d0 = p0[2] - band.z_slice;
    let d1 = p1[2] - band.z_slice;
    let d2 = p2[2] - band.z_slice;
    let edges = [(p0, d0, p1, d1), (p1, d1, p2, d2), (p2, d2, p0, d0)];
    let mut pts = [[0.0f32; 2]; 2];
    let mut n_pts = 0usize;
    for (a, da, b, db) in edges {
        if (da <= 0.0 && db > 0.0) || (da > 0.0 && db <= 0.0) {
            let denom = db - da;
            if denom.abs() > 1e-12 && n_pts < 2 {
                let frac = clamp_f32(-da / denom, 0.0, 1.0);
                pts[n_pts] = [a[0] + frac * (b[0] - a[0]), a[1] + frac * (b[1] - a[1])];
                n_pts += 1;
            }
        }
    }
    if n_pts != 2 {
        return 0;
    }
    let Some((cx0, cy0, cx1, cy1)) = clip_segment_2d(
        pts[0][0],
        pts[0][1],
        pts[1][0],
        pts[1][1],
        band.clip_min_x,
        band.clip_max_x,
        band.clip_min_y,
        band.clip_max_y,
    ) else {
        return 0;
    };
    let wall_h_mm = meters_to_mm_i32(tri_max_z - band.water_z);
    let code = encode_wall_slice_height_mm(wall_h_mm);
    stamp_supercover_segment(
        out_mask, grid_res, obs_ox, obs_oy, inv_cell, cx0, cy0, cx1, cy1, code,
    )
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn clip_segment_2d(
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
) -> Option<(f32, f32, f32, f32)> {
    let dx = bx - ax;
    let dy = by - ay;
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;

    let checks = [
        (-dx, ax - min_x),
        (dx, max_x - ax),
        (-dy, ay - min_y),
        (dy, max_y - ay),
    ];
    for (p, q) in checks {
        if p.abs() <= 1e-12 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return None;
                }
                if t > t0 {
                    t0 = t;
                }
            } else {
                if t < t0 {
                    return None;
                }
                if t < t1 {
                    t1 = t;
                }
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    Some((
        if t0 == 0.0 { ax } else { ax + t0 * dx },
        if t0 == 0.0 { ay } else { ay + t0 * dy },
        if t1 == 1.0 { bx } else { ax + t1 * dx },
        if t1 == 1.0 { by } else { ay + t1 * dy },
    ))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub(super) fn stamp_supercover_segment(
    out_mask: &mut [u8],
    grid_res: u32,
    obs_ox: f32,
    obs_oy: f32,
    inv_cell: f32,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    code: u8,
) -> u32 {
    let max_idx = (grid_res - 1) as i32;
    let gx0 = (ax - obs_ox) * inv_cell;
    let gy0 = (ay - obs_oy) * inv_cell;
    let gx1 = (bx - obs_ox) * inv_cell;
    let gy1 = (by - obs_oy) * inv_cell;
    if !(gx0.is_finite() && gy0.is_finite() && gx1.is_finite() && gy1.is_finite()) {
        return 0;
    }

    let mut ix = (floor_f32(gx0) as i32).clamp(0, max_idx);
    let mut iy = (floor_f32(gy0) as i32).clamp(0, max_idx);
    let end_x = (floor_f32(gx1) as i32).clamp(0, max_idx);
    let end_y = (floor_f32(gy1) as i32).clamp(0, max_idx);

    let mut stamped = 0u32;
    let idx0 = wall_slice_cell_index(ix as u32, iy as u32, grid_res);
    if code > out_mask[idx0] {
        out_mask[idx0] = code;
        stamped += 1;
    }
    if ix == end_x && iy == end_y {
        return stamped;
    }

    let dx = gx1 - gx0;
    let dy = gy1 - gy0;
    let step_x: i32 = if dx > 0.0 {
        1
    } else if dx < 0.0 {
        -1
    } else {
        0
    };
    let step_y: i32 = if dy > 0.0 {
        1
    } else if dy < 0.0 {
        -1
    } else {
        0
    };

    let (mut t_max_x, t_delta_x) = if step_x > 0 {
        ((((ix + 1) as f32) - gx0) / dx, 1.0 / dx)
    } else if step_x < 0 {
        (((ix as f32) - gx0) / dx, -1.0 / dx)
    } else {
        (f32::INFINITY, f32::INFINITY)
    };
    let (mut t_max_y, t_delta_y) = if step_y > 0 {
        ((((iy + 1) as f32) - gy0) / dy, 1.0 / dy)
    } else if step_y < 0 {
        (((iy as f32) - gy0) / dy, -1.0 / dy)
    } else {
        (f32::INFINITY, f32::INFINITY)
    };

    for _ in 0..OBS_WALL_SLICE_MAX_STEPS {
        if ix == end_x && iy == end_y {
            break;
        }
        let move_x = step_x != 0 && ix != end_x && (step_y == 0 || iy == end_y || t_max_x <= t_max_y);
        let move_y = step_y != 0 && iy != end_y && (step_x == 0 || ix == end_x || t_max_y <= t_max_x);
        if !move_x && !move_y {
            break;
        }
        if move_x {
            ix += step_x;
            t_max_x += t_delta_x;
            if ix >= 0 && ix <= max_idx && iy >= 0 && iy <= max_idx {
                let idx = wall_slice_cell_index(ix as u32, iy as u32, grid_res);
                if code > out_mask[idx] {
                    out_mask[idx] = code;
                    stamped += 1;
                }
            }
        }
        if move_y {
            iy += step_y;
            t_max_y += t_delta_y;
            if ix >= 0 && ix <= max_idx && iy >= 0 && iy <= max_idx {
                let idx = wall_slice_cell_index(ix as u32, iy as u32, grid_res);
                if code > out_mask[idx] {
                    out_mask[idx] = code;
                    stamped += 1;
                }
            }
        }
    }
    stamped
}

/// Intersect one solid world mesh's triangles against each active water elevation band (`Z = water_z + 0.02 m`)
/// and supercover-rasterize exact 3D waterline wall segments into `out_mask` (`grid_res x grid_res` `R8`).
///
/// Overhead geometry (bowsprits, yardarms, sails, bridge decks, overhanging pier planks, roofs, tree canopies)
/// sits strictly above `Z = water_z + 0.02 m` and emits zero texels, while strictly vertical walls (quay walls,
/// ship hulls, bridge piers, wooden pilings, cliffs) emit exact 4-connected waterline contours with encoded
/// wall top heights.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rasterize_waterline_slice_mesh(
    verts: &[f32],
    stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    model: &[f32; 16],
    bands: &[WaterSliceBand],
    obs_ox: f32,
    obs_oy: f32,
    obs_span: f32,
    grid_res: u32,
    out_mask: &mut [u8],
) -> u32 {
    if grid_res == 0
        || grid_res > OBS_WALL_SLICE_RES
        || !wall_slice_stride_valid(stride_floats as u32)
        || vert_count == 0
        || indices.len() < 3
        || bands.is_empty()
        || !obs_ox.is_finite()
        || !obs_oy.is_finite()
        || !obs_span.is_finite()
        || obs_span <= 0.1
    {
        return 0;
    }
    let Some(need_floats) = vert_count.checked_mul(stride_floats) else {
        return 0;
    };
    let need_cells = (grid_res as usize) * (grid_res as usize);
    if verts.len() < need_floats || out_mask.len() < need_cells {
        return 0;
    }
    for &c in model.iter() {
        if !c.is_finite() {
            return 0;
        }
    }

    let obs_max_x = obs_ox + obs_span;
    let obs_max_y = obs_oy + obs_span;

    // Pre-filter and clip water bands once per mesh so the inner triangle loop does zero
    // redundant band validation/clamping and can reject non-crossing triangles by Z first.
    const STACK_BANDS: usize = 16;
    let mut active = [ActiveSliceBand::ZERO; STACK_BANDS];
    let mut active_count = 0usize;
    let mut overflow = false;
    let mut env_min_z = f32::INFINITY;
    let mut env_max_z = f32::NEG_INFINITY;
    let mut env_min_x = f32::INFINITY;
    let mut env_max_x = f32::NEG_INFINITY;
    let mut env_min_y = f32::INFINITY;
    let mut env_max_y = f32::NEG_INFINITY;

    for band in bands {
        if !band.water_z.is_finite()
            || !band.min_x.is_finite()
            || !band.max_x.is_finite()
            || !band.min_y.is_finite()
            || !band.max_y.is_finite()
        {
            continue;
        }
        let z_slice = band.water_z + OBS_WALL_SLICE_Z_EPS_M;
        if !z_slice.is_finite() {
            continue;
        }
        let clip_min_x = obs_ox.max(band.min_x - OBS_WALL_BAND_PAD_M);
        let clip_max_x = obs_max_x.min(band.max_x + OBS_WALL_BAND_PAD_M);
        let clip_min_y = obs_oy.max(band.min_y - OBS_WALL_BAND_PAD_M);
        let clip_max_y = obs_max_y.min(band.max_y + OBS_WALL_BAND_PAD_M);
        if clip_max_x <= clip_min_x || clip_max_y <= clip_min_y {
            continue;
        }
        if z_slice < env_min_z {
            env_min_z = z_slice;
        }
        if z_slice > env_max_z {
            env_max_z = z_slice;
        }
        if clip_min_x < env_min_x {
            env_min_x = clip_min_x;
        }
        if clip_max_x > env_max_x {
            env_max_x = clip_max_x;
        }
        if clip_min_y < env_min_y {
            env_min_y = clip_min_y;
        }
        if clip_max_y > env_max_y {
            env_max_y = clip_max_y;
        }
        if active_count < STACK_BANDS {
            active[active_count] = ActiveSliceBand {
                z_slice,
                water_z: band.water_z,
                clip_min_x,
                clip_max_x,
                clip_min_y,
                clip_max_y,
            };
        } else {
            overflow = true;
        }
        active_count += 1;
    }
    if active_count == 0 {
        return 0;
    }

    let inv_cell = (grid_res as f32) / obs_span;
    let tri_count = indices.len() / 3;
    let upright = model[2] == 0.0 && model[6] == 0.0;
    let m2 = model[2];
    let m6 = model[6];
    let m10 = model[10];
    let m14 = model[14];
    let mut stamped_total = 0u32;

    for t in 0..tri_count {
        let Some((o0, o1, o2)) = wall_slice_tri_vertex_offsets(
            indices[t * 3],
            indices[t * 3 + 1],
            indices[t * 3 + 2],
            vert_count,
            stride_floats,
            verts.len(),
        ) else {
            continue;
        };

        // Compute world Z first (1 FMA per vertex for upright tiles/placeables) and reject
        // triangles whose Z span misses every active waterline slice before transforming X/Y.
        let (z0, z1, z2) = if upright {
            (
                verts[o0 + 2] * m10 + m14,
                verts[o1 + 2] * m10 + m14,
                verts[o2 + 2] * m10 + m14,
            )
        } else {
            (
                verts[o0] * m2 + verts[o0 + 1] * m6 + verts[o0 + 2] * m10 + m14,
                verts[o1] * m2 + verts[o1 + 1] * m6 + verts[o1 + 2] * m10 + m14,
                verts[o2] * m2 + verts[o2 + 1] * m6 + verts[o2 + 2] * m10 + m14,
            )
        };
        if !(z0.is_finite() && z1.is_finite() && z2.is_finite()) {
            continue;
        }
        let tri_min_z = z0.min(z1).min(z2);
        let tri_max_z = z0.max(z1).max(z2);
        if tri_min_z > env_max_z || tri_max_z <= env_min_z {
            continue;
        }
        if !overflow && active_count > 1 {
            let mut crosses_any = false;
            let mut k = 0usize;
            while k < active_count {
                let zs = active[k].z_slice;
                if tri_min_z <= zs && tri_max_z > zs {
                    crosses_any = true;
                    break;
                }
                k += 1;
            }
            if !crosses_any {
                continue;
            }
        }

        let (x0, y0) = xform_world_xy(verts[o0], verts[o0 + 1], verts[o0 + 2], model);
        let (x1, y1) = xform_world_xy(verts[o1], verts[o1 + 1], verts[o1 + 2], model);
        let (x2, y2) = xform_world_xy(verts[o2], verts[o2 + 1], verts[o2 + 2], model);
        if !(x0.is_finite()
            && y0.is_finite()
            && x1.is_finite()
            && y1.is_finite()
            && x2.is_finite()
            && y2.is_finite())
        {
            continue;
        }

        let tri_min_x = x0.min(x1).min(x2);
        let tri_max_x = x0.max(x1).max(x2);
        let tri_min_y = y0.min(y1).min(y2);
        let tri_max_y = y0.max(y1).max(y2);
        if tri_max_x < env_min_x
            || tri_min_x > env_max_x
            || tri_max_y < env_min_y
            || tri_min_y > env_max_y
        {
            continue;
        }

        let p0 = [x0, y0, z0];
        let p1 = [x1, y1, z1];
        let p2 = [x2, y2, z2];
        if !overflow {
            let mut k = 0usize;
            while k < active_count {
                stamped_total = stamped_total.saturating_add(stamp_tri_against_band(
                    p0, p1, p2, tri_min_x, tri_max_x, tri_min_y, tri_max_y, tri_min_z, tri_max_z,
                    active[k], obs_ox, obs_oy, inv_cell, grid_res, out_mask,
                ));
                k += 1;
            }
        } else {
            for band in bands {
                if !band.water_z.is_finite()
                    || !band.min_x.is_finite()
                    || !band.max_x.is_finite()
                    || !band.min_y.is_finite()
                    || !band.max_y.is_finite()
                {
                    continue;
                }
                let z_slice = band.water_z + OBS_WALL_SLICE_Z_EPS_M;
                let clip_min_x = obs_ox.max(band.min_x - OBS_WALL_BAND_PAD_M);
                let clip_max_x = obs_max_x.min(band.max_x + OBS_WALL_BAND_PAD_M);
                let clip_min_y = obs_oy.max(band.min_y - OBS_WALL_BAND_PAD_M);
                let clip_max_y = obs_max_y.min(band.max_y + OBS_WALL_BAND_PAD_M);
                if clip_max_x <= clip_min_x || clip_max_y <= clip_min_y {
                    continue;
                }
                let b = ActiveSliceBand {
                    z_slice,
                    water_z: band.water_z,
                    clip_min_x,
                    clip_max_x,
                    clip_min_y,
                    clip_max_y,
                };
                stamped_total = stamped_total.saturating_add(stamp_tri_against_band(
                    p0, p1, p2, tri_min_x, tri_max_x, tri_min_y, tri_max_y, tri_min_z, tri_max_z,
                    b, obs_ox, obs_oy, inv_cell, grid_res, out_mask,
                ));
            }
        }
    }

    stamped_total
}

/// Extract 2D mesh-local waterline contour segments for an upright solid mesh (`model[2] == 0 && model[6] == 0`,
/// `z_scale > 0`) at local plane `Z = local_z_slice`. Classifies every vertex's local Z once in a single pass
/// so non-straddling triangles skip all floating-point work.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn extract_waterline_local_segments(
    verts: &[f32],
    stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    local_z_slice: f32,
    local_water_z: f32,
    z_scale: f32,
    out_segs: &mut [WaterWallSegment],
) -> u32 {
    if !wall_slice_stride_valid(stride_floats as u32)
        || vert_count == 0
        || indices.len() < 3
        || out_segs.is_empty()
        || !local_z_slice.is_finite()
        || !local_water_z.is_finite()
        || !z_scale.is_finite()
        || z_scale <= 0.0
    {
        return 0;
    }
    let Some(need_floats) = vert_count.checked_mul(stride_floats) else {
        return 0;
    };
    if verts.len() < need_floats {
        return 0;
    }

    // Indices are u16, so at most 65536 vertices are addressable.
    let eff_vc = vert_count.min(65_536);
    const STACK_VERTS: usize = 4096;
    let mut stack_cls = [0u8; STACK_VERTS];
    let mut heap_cls: alloc::vec::Vec<u8>;
    let cls: &mut [u8] = if eff_vc <= STACK_VERTS {
        &mut stack_cls[..eff_vc]
    } else {
        heap_cls = alloc::vec![0u8; eff_vc];
        &mut heap_cls[..]
    };

    let mut has_below = false;
    let mut has_above = false;
    let mut off = 0usize;
    for slot in cls.iter_mut() {
        let z = verts[off + 2];
        if !z.is_finite() {
            *slot = 2;
        } else if z > local_z_slice {
            *slot = 1;
            has_above = true;
        } else {
            *slot = 0;
            has_below = true;
        }
        off += stride_floats;
    }
    if !(has_below && has_above) {
        return 0;
    }

    let tri_count = indices.len() / 3;
    let mut written = 0usize;
    for t in 0..tri_count {
        let i0 = indices[t * 3];
        let i1 = indices[t * 3 + 1];
        let i2 = indices[t * 3 + 2];
        let Some((o0, o1, o2)) = wall_slice_tri_vertex_offsets(
            i0,
            i1,
            i2,
            eff_vc,
            stride_floats,
            verts.len(),
        ) else {
            continue;
        };
        if !wall_slice_tri_straddles(cls[i0 as usize], cls[i1 as usize], cls[i2 as usize]) {
            continue;
        }

        let p0 = [verts[o0], verts[o0 + 1], verts[o0 + 2]];
        let p1 = [verts[o1], verts[o1 + 1], verts[o1 + 2]];
        let p2 = [verts[o2], verts[o2 + 1], verts[o2 + 2]];
        if !(p0[0].is_finite()
            && p0[1].is_finite()
            && p1[0].is_finite()
            && p1[1].is_finite()
            && p2[0].is_finite()
            && p2[1].is_finite())
        {
            continue;
        }

        let d0 = p0[2] - local_z_slice;
        let d1 = p1[2] - local_z_slice;
        let d2 = p2[2] - local_z_slice;
        let edges = [(p0, d0, p1, d1), (p1, d1, p2, d2), (p2, d2, p0, d0)];
        let mut pts = [[0.0f32; 2]; 2];
        let mut n_pts = 0usize;
        for (a, da, b, db) in edges {
            if (da <= 0.0 && db > 0.0) || (da > 0.0 && db <= 0.0) {
                let denom = db - da;
                if denom.abs() > 1e-12 && n_pts < 2 {
                    let frac = clamp_f32(-da / denom, 0.0, 1.0);
                    pts[n_pts] = [a[0] + frac * (b[0] - a[0]), a[1] + frac * (b[1] - a[1])];
                    n_pts += 1;
                }
            }
        }
        if n_pts != 2 {
            continue;
        }
        let Some(slot) = wall_slice_seg_slot(written, out_segs.len()) else {
            break;
        };
        let tri_max_lz = p0[2].max(p1[2]).max(p2[2]);
        let wall_h_mm = meters_to_mm_i32((tri_max_lz - local_water_z) * z_scale);
        let code = encode_wall_slice_height_mm(wall_h_mm);
        out_segs[slot] = WaterWallSegment {
            x0: pts[0][0],
            y0: pts[0][1],
            x1: pts[1][0],
            y1: pts[1][1],
            code,
            _pad: [0; 3],
        };
        written += 1;
    }

    written as u32
}

/// Transform cached 2D mesh-local waterline segments for one upright instance into world XY and
/// clip each segment against the padded water elevation band `[min_x - 0.50, max_x + 0.50] x [min_y - 0.50, max_y + 0.50]`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn transform_waterline_local_segments(
    local_segs: &[WaterWallSegment],
    model: &[f32; 16],
    local_z_slice: f32,
    band: &WaterSliceBand,
    out_world: &mut [WaterWallSegment],
) -> u32 {
    if local_segs.is_empty()
        || out_world.is_empty()
        || !local_z_slice.is_finite()
        || !band.min_x.is_finite()
        || !band.max_x.is_finite()
        || !band.min_y.is_finite()
        || !band.max_y.is_finite()
    {
        return 0;
    }
    for &c in model.iter() {
        if !c.is_finite() {
            return 0;
        }
    }
    let clip_min_x = band.min_x - OBS_WALL_BAND_PAD_M;
    let clip_max_x = band.max_x + OBS_WALL_BAND_PAD_M;
    let clip_min_y = band.min_y - OBS_WALL_BAND_PAD_M;
    let clip_max_y = band.max_y + OBS_WALL_BAND_PAD_M;
    if clip_max_x <= clip_min_x || clip_max_y <= clip_min_y {
        return 0;
    }

    let z_off_x = local_z_slice * model[8] + model[12];
    let z_off_y = local_z_slice * model[9] + model[13];
    let m0 = model[0];
    let m1 = model[1];
    let m4 = model[4];
    let m5 = model[5];
    let mut written = 0usize;

    for seg in local_segs {
        if seg.code == 0 {
            continue;
        }
        let wx0 = seg.x0 * m0 + seg.y0 * m4 + z_off_x;
        let wy0 = seg.x0 * m1 + seg.y0 * m5 + z_off_y;
        let wx1 = seg.x1 * m0 + seg.y1 * m4 + z_off_x;
        let wy1 = seg.x1 * m1 + seg.y1 * m5 + z_off_y;
        if !(wx0.is_finite() && wy0.is_finite() && wx1.is_finite() && wy1.is_finite()) {
            continue;
        }
        if wx0.max(wx1) < clip_min_x
            || wx0.min(wx1) > clip_max_x
            || wy0.max(wy1) < clip_min_y
            || wy0.min(wy1) > clip_max_y
        {
            continue;
        }
        let Some((cx0, cy0, cx1, cy1)) = clip_segment_2d(
            wx0, wy0, wx1, wy1, clip_min_x, clip_max_x, clip_min_y, clip_max_y,
        ) else {
            continue;
        };
        let Some(slot) = wall_slice_seg_slot(written, out_world.len()) else {
            break;
        };
        out_world[slot] = WaterWallSegment {
            x0: cx0,
            y0: cy0,
            x1: cx1,
            y1: cy1,
            code: seg.code,
            _pad: [0; 3],
        };
        written += 1;
    }

    written as u32
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
#[allow(clippy::too_many_arguments)]
fn extract_tri_against_band(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    tri_min_x: f32,
    tri_max_x: f32,
    tri_min_y: f32,
    tri_max_y: f32,
    tri_min_z: f32,
    tri_max_z: f32,
    band: ActiveSliceBand,
    out_segs: &mut [WaterWallSegment],
    written: &mut usize,
) -> bool {
    if tri_min_z > band.z_slice || tri_max_z <= band.z_slice {
        return true;
    }
    if tri_max_x < band.clip_min_x
        || tri_min_x > band.clip_max_x
        || tri_max_y < band.clip_min_y
        || tri_min_y > band.clip_max_y
    {
        return true;
    }
    let d0 = p0[2] - band.z_slice;
    let d1 = p1[2] - band.z_slice;
    let d2 = p2[2] - band.z_slice;
    let edges = [(p0, d0, p1, d1), (p1, d1, p2, d2), (p2, d2, p0, d0)];
    let mut pts = [[0.0f32; 2]; 2];
    let mut n_pts = 0usize;
    for (a, da, b, db) in edges {
        if (da <= 0.0 && db > 0.0) || (da > 0.0 && db <= 0.0) {
            let denom = db - da;
            if denom.abs() > 1e-12 && n_pts < 2 {
                let frac = clamp_f32(-da / denom, 0.0, 1.0);
                pts[n_pts] = [a[0] + frac * (b[0] - a[0]), a[1] + frac * (b[1] - a[1])];
                n_pts += 1;
            }
        }
    }
    if n_pts != 2 {
        return true;
    }
    let Some((cx0, cy0, cx1, cy1)) = clip_segment_2d(
        pts[0][0],
        pts[0][1],
        pts[1][0],
        pts[1][1],
        band.clip_min_x,
        band.clip_max_x,
        band.clip_min_y,
        band.clip_max_y,
    ) else {
        return true;
    };
    let Some(slot) = wall_slice_seg_slot(*written, out_segs.len()) else {
        return false;
    };
    let wall_h_mm = meters_to_mm_i32(tri_max_z - band.water_z);
    let code = encode_wall_slice_height_mm(wall_h_mm);
    out_segs[slot] = WaterWallSegment {
        x0: cx0,
        y0: cy0,
        x1: cx1,
        y1: cy1,
        code,
        _pad: [0; 3],
    };
    *written += 1;
    true
}

/// Extract area-wide 2D world-space waterline contour segments for any solid mesh (tilted, sheared,
/// negative-scale, or upright) against all active water elevation bands, classifying every vertex's
/// world Z once in a single pass before visiting triangles.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn extract_waterline_world_segments(
    verts: &[f32],
    stride_floats: usize,
    vert_count: usize,
    indices: &[u16],
    model: &[f32; 16],
    bands: &[WaterSliceBand],
    out_segs: &mut [WaterWallSegment],
) -> u32 {
    if !wall_slice_stride_valid(stride_floats as u32)
        || vert_count == 0
        || indices.len() < 3
        || bands.is_empty()
        || out_segs.is_empty()
    {
        return 0;
    }
    let Some(need_floats) = vert_count.checked_mul(stride_floats) else {
        return 0;
    };
    if verts.len() < need_floats {
        return 0;
    }
    for &c in model.iter() {
        if !c.is_finite() {
            return 0;
        }
    }

    const STACK_BANDS: usize = 16;
    let mut active = [ActiveSliceBand::ZERO; STACK_BANDS];
    let mut active_count = 0usize;
    let mut overflow = false;
    let mut env_min_z = f32::INFINITY;
    let mut env_max_z = f32::NEG_INFINITY;
    let mut env_min_x = f32::INFINITY;
    let mut env_max_x = f32::NEG_INFINITY;
    let mut env_min_y = f32::INFINITY;
    let mut env_max_y = f32::NEG_INFINITY;

    for band in bands {
        if !band.water_z.is_finite()
            || !band.min_x.is_finite()
            || !band.max_x.is_finite()
            || !band.min_y.is_finite()
            || !band.max_y.is_finite()
        {
            continue;
        }
        let z_slice = band.water_z + OBS_WALL_SLICE_Z_EPS_M;
        if !z_slice.is_finite() {
            continue;
        }
        let clip_min_x = band.min_x - OBS_WALL_BAND_PAD_M;
        let clip_max_x = band.max_x + OBS_WALL_BAND_PAD_M;
        let clip_min_y = band.min_y - OBS_WALL_BAND_PAD_M;
        let clip_max_y = band.max_y + OBS_WALL_BAND_PAD_M;
        if clip_max_x <= clip_min_x || clip_max_y <= clip_min_y {
            continue;
        }
        if z_slice < env_min_z {
            env_min_z = z_slice;
        }
        if z_slice > env_max_z {
            env_max_z = z_slice;
        }
        if clip_min_x < env_min_x {
            env_min_x = clip_min_x;
        }
        if clip_max_x > env_max_x {
            env_max_x = clip_max_x;
        }
        if clip_min_y < env_min_y {
            env_min_y = clip_min_y;
        }
        if clip_max_y > env_max_y {
            env_max_y = clip_max_y;
        }
        if active_count < STACK_BANDS {
            active[active_count] = ActiveSliceBand {
                z_slice,
                water_z: band.water_z,
                clip_min_x,
                clip_max_x,
                clip_min_y,
                clip_max_y,
            };
        } else {
            overflow = true;
        }
        active_count += 1;
    }
    if active_count == 0 {
        return 0;
    }

    let eff_vc = vert_count.min(65_536);
    const STACK_VERTS: usize = 4096;
    let mut stack_z = [0.0f32; STACK_VERTS];
    let mut stack_cls = [0u8; STACK_VERTS];
    let mut heap_z: alloc::vec::Vec<f32>;
    let mut heap_cls: alloc::vec::Vec<u8>;
    let (wz_buf, cls_buf): (&mut [f32], &mut [u8]) = if eff_vc <= STACK_VERTS {
        (&mut stack_z[..eff_vc], &mut stack_cls[..eff_vc])
    } else {
        heap_z = alloc::vec![0.0f32; eff_vc];
        heap_cls = alloc::vec![0u8; eff_vc];
        (&mut heap_z[..], &mut heap_cls[..])
    };

    let upright = model[2] == 0.0 && model[6] == 0.0;
    let m2 = model[2];
    let m6 = model[6];
    let m10 = model[10];
    let m14 = model[14];
    let mut has_le_max = false;
    let mut has_gt_min = false;
    let mut off = 0usize;
    for v in 0..eff_vc {
        let z = if upright {
            verts[off + 2] * m10 + m14
        } else {
            verts[off] * m2 + verts[off + 1] * m6 + verts[off + 2] * m10 + m14
        };
        wz_buf[v] = z;
        if !z.is_finite() {
            cls_buf[v] = 3;
        } else if z <= env_min_z {
            cls_buf[v] = 0;
            has_le_max = true;
        } else if z > env_max_z {
            cls_buf[v] = 2;
            has_gt_min = true;
        } else {
            cls_buf[v] = 1;
            has_le_max = true;
            has_gt_min = true;
        }
        off += stride_floats;
    }
    if !(has_le_max && has_gt_min) {
        return 0;
    }

    let tri_count = indices.len() / 3;
    let mut written = 0usize;
    'tris: for t in 0..tri_count {
        let i0 = indices[t * 3];
        let i1 = indices[t * 3 + 1];
        let i2 = indices[t * 3 + 2];
        let Some((o0, o1, o2)) = wall_slice_tri_vertex_offsets(
            i0,
            i1,
            i2,
            eff_vc,
            stride_floats,
            verts.len(),
        ) else {
            continue;
        };
        if !wall_slice_tri_band_env_straddles(
            cls_buf[i0 as usize],
            cls_buf[i1 as usize],
            cls_buf[i2 as usize],
        ) {
            continue;
        }

        let z0 = wz_buf[i0 as usize];
        let z1 = wz_buf[i1 as usize];
        let z2 = wz_buf[i2 as usize];
        let tri_min_z = z0.min(z1).min(z2);
        let tri_max_z = z0.max(z1).max(z2);
        if tri_min_z > env_max_z || tri_max_z <= env_min_z {
            continue;
        }
        if !overflow && active_count > 1 {
            let mut crosses_any = false;
            let mut k = 0usize;
            while k < active_count {
                let zs = active[k].z_slice;
                if tri_min_z <= zs && tri_max_z > zs {
                    crosses_any = true;
                    break;
                }
                k += 1;
            }
            if !crosses_any {
                continue;
            }
        }

        let (x0, y0) = xform_world_xy(verts[o0], verts[o0 + 1], verts[o0 + 2], model);
        let (x1, y1) = xform_world_xy(verts[o1], verts[o1 + 1], verts[o1 + 2], model);
        let (x2, y2) = xform_world_xy(verts[o2], verts[o2 + 1], verts[o2 + 2], model);
        if !(x0.is_finite()
            && y0.is_finite()
            && x1.is_finite()
            && y1.is_finite()
            && x2.is_finite()
            && y2.is_finite())
        {
            continue;
        }

        let tri_min_x = x0.min(x1).min(x2);
        let tri_max_x = x0.max(x1).max(x2);
        let tri_min_y = y0.min(y1).min(y2);
        let tri_max_y = y0.max(y1).max(y2);
        if tri_max_x < env_min_x
            || tri_min_x > env_max_x
            || tri_max_y < env_min_y
            || tri_min_y > env_max_y
        {
            continue;
        }

        let p0 = [x0, y0, z0];
        let p1 = [x1, y1, z1];
        let p2 = [x2, y2, z2];
        if !overflow {
            let mut k = 0usize;
            while k < active_count {
                if !extract_tri_against_band(
                    p0, p1, p2, tri_min_x, tri_max_x, tri_min_y, tri_max_y, tri_min_z, tri_max_z,
                    active[k], out_segs, &mut written,
                ) {
                    break 'tris;
                }
                k += 1;
            }
        } else {
            for band in bands {
                if !band.water_z.is_finite()
                    || !band.min_x.is_finite()
                    || !band.max_x.is_finite()
                    || !band.min_y.is_finite()
                    || !band.max_y.is_finite()
                {
                    continue;
                }
                let z_slice = band.water_z + OBS_WALL_SLICE_Z_EPS_M;
                let clip_min_x = band.min_x - OBS_WALL_BAND_PAD_M;
                let clip_max_x = band.max_x + OBS_WALL_BAND_PAD_M;
                let clip_min_y = band.min_y - OBS_WALL_BAND_PAD_M;
                let clip_max_y = band.max_y + OBS_WALL_BAND_PAD_M;
                if clip_max_x <= clip_min_x || clip_max_y <= clip_min_y {
                    continue;
                }
                let b = ActiveSliceBand {
                    z_slice,
                    water_z: band.water_z,
                    clip_min_x,
                    clip_max_x,
                    clip_min_y,
                    clip_max_y,
                };
                if !extract_tri_against_band(
                    p0, p1, p2, tri_min_x, tri_max_x, tri_min_y, tri_max_y, tri_min_z, tri_max_z,
                    b, out_segs, &mut written,
                ) {
                    break 'tris;
                }
            }
        }
    }

    written as u32
}

/// Supercover-rasterize cached world-space 2D waterline wall segments into `out_mask`
/// (`grid_res x grid_res` `R8`) with fast AABB rejection against `[obs_ox, obs_ox+obs_span] x [obs_oy, obs_oy+obs_span]`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rasterize_waterline_segments(
    segs: &[WaterWallSegment],
    obs_ox: f32,
    obs_oy: f32,
    obs_span: f32,
    grid_res: u32,
    out_mask: &mut [u8],
) -> u32 {
    if segs.is_empty()
        || !wall_slice_mask_ready(grid_res, out_mask.len())
        || !obs_ox.is_finite()
        || !obs_oy.is_finite()
        || !obs_span.is_finite()
        || obs_span <= 0.1
    {
        return 0;
    }

    let obs_max_x = obs_ox + obs_span;
    let obs_max_y = obs_oy + obs_span;
    if !(obs_max_x.is_finite() && obs_max_y.is_finite()) {
        return 0;
    }
    let inv_cell = (grid_res as f32) / obs_span;
    let mut stamped_total = 0u32;

    for seg in segs {
        if seg.code == 0
            || !(seg.x0.is_finite() && seg.y0.is_finite() && seg.x1.is_finite() && seg.y1.is_finite())
        {
            continue;
        }
        let s_min_x = seg.x0.min(seg.x1);
        let s_max_x = seg.x0.max(seg.x1);
        let s_min_y = seg.y0.min(seg.y1);
        let s_max_y = seg.y0.max(seg.y1);
        if s_max_x < obs_ox || s_min_x > obs_max_x || s_max_y < obs_oy || s_min_y > obs_max_y {
            continue;
        }
        let Some((cx0, cy0, cx1, cy1)) = clip_segment_2d(
            seg.x0, seg.y0, seg.x1, seg.y1, obs_ox, obs_max_x, obs_oy, obs_max_y,
        ) else {
            continue;
        };
        stamped_total = stamped_total.saturating_add(stamp_supercover_segment(
            out_mask, grid_res, obs_ox, obs_oy, inv_cell, cx0, cy0, cx1, cy1, seg.code,
        ));
    }

    stamped_total
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::mem::size_of;

    #[test]
    fn quality_specs_cover_all_tiers_and_exact_snap_invariant() {
        let low = quality_spec(QUALITY_LOW);
        assert_eq!(low.grid_size, 128);
        assert_eq!(low.world_span_m, 64);
        assert_eq!(low.max_substeps, 1);
        assert_eq!(low.particle_cap, 2048);
        assert_eq!(low.snap_cells, 4);
        assert_eq!(low.max_edge_mm, 750);
        assert_eq!(low.grid_size * SNAP_METERS, low.snap_cells * low.world_span_m);

        let med = quality_spec(QUALITY_MEDIUM);
        assert_eq!(med.grid_size, 256);
        assert_eq!(med.world_span_m, 64);
        assert_eq!(med.max_substeps, 2);
        assert_eq!(med.particle_cap, 4096);
        assert_eq!(med.snap_cells, 8);
        assert_eq!(med.max_edge_mm, 500);
        assert_eq!(med.grid_size * SNAP_METERS, med.snap_cells * med.world_span_m);

        let high = quality_spec(QUALITY_HIGH);
        assert_eq!(high.grid_size, 512);
        assert_eq!(high.world_span_m, 128);
        assert_eq!(high.max_substeps, 2);
        assert_eq!(high.particle_cap, 8192);
        assert_eq!(high.snap_cells, 8);
        assert_eq!(high.max_edge_mm, 380);
        assert_eq!(high.grid_size * SNAP_METERS, high.snap_cells * high.world_span_m);

        // Out-of-range tier falls back to Medium.
        assert_eq!(quality_spec(99), med);
        assert_eq!(quality_spec(255), med);
    }

    #[test]
    fn accumulator_clamps_and_enforces_reset_substep() {
        let r0 = step_accumulator(0, 0, 2, false);
        assert_eq!(r0.substeps, 0);
        assert_eq!(r0.new_accum_us, 0);

        let r_reset = step_accumulator(0, 0, 2, true);
        assert_eq!(r_reset.substeps, 1);
        assert_eq!(r_reset.new_accum_us, 0);

        let r_norm = step_accumulator(0, 25_000, 2, false);
        assert_eq!(r_norm.substeps, 1);
        assert_eq!(r_norm.new_accum_us, 25_000 - FIXED_DT_US);
        assert!(r_norm.new_accum_us < FIXED_DT_US);

        let r_huge = step_accumulator(10_000, 500_000, 2, false);
        assert_eq!(r_huge.substeps, 2);
        assert_eq!(r_huge.new_accum_us, 0);
    }

    #[test]
    fn clipmap_handles_first_frame_small_shift_and_teleport() {
        let first = step_clipmap(false, 0, 0, 42, -16, 128);
        assert!(first.reset);
        assert!(first.moved);
        assert_eq!((first.origin_cell_x, first.origin_cell_y), (42, -16));
        assert_eq!((first.shift_x, first.shift_y), (0, 0));

        let still = step_clipmap(true, 42, -16, 42, -16, 128);
        assert!(!still.reset);
        assert!(!still.moved);

        let small = step_clipmap(true, 42, -16, 50, -24, 128);
        assert!(!small.reset);
        assert!(small.moved);
        assert_eq!((small.shift_x, small.shift_y), (8, -8));

        // Jump of >= grid_size/2 triggers reset with zero shift.
        let tele = step_clipmap(true, 0, 0, 64, 0, 128);
        assert!(tele.reset);
        assert!(tele.moved);
        assert_eq!((tele.shift_x, tele.shift_y), (0, 0));
    }

    #[test]
    fn clipmap_waits_for_substep_at_high_fps_and_never_drops_shift() {
        let mut core = FluidWaterCore::new();
        let f0 = core.advance_frame(1, 1, QUALITY_MEDIUM, 10.0, 10.0, 0.0, 1.0, 0.0, 0.0, 0.008);
        assert_eq!(f0.substeps, 1);
        assert_eq!(f0.needs_reset, 1);
        let _ = core.pack_block(0, true, true, 1.0, 1.0, 1.0, 1.0);
        let _ = core.take_obs_dirty();

        // High-FPS frame (8 ms < 16.67 ms -> substeps == 0) crossing a 2 m snap boundary must
        // keep origin fixed and defer the shift until the next substep frame.
        let f1 = core.advance_frame(1, 2, QUALITY_MEDIUM, 12.5, 10.0, 0.0, 1.0, 0.0, 0.0, 0.008);
        assert_eq!(f1.substeps, 0);
        assert_eq!(f1.origin_wx, f0.origin_wx);
        assert_eq!(f1.shift_x, 0);
        assert_eq!(f1.obs_dirty, 0);

        // Next 8 ms frame hits substeps == 1 and delivers the exact deferred shift + obs refresh.
        let f2 = core.advance_frame(1, 3, QUALITY_MEDIUM, 12.5, 10.0, 0.0, 1.0, 0.0, 0.0, 0.009);
        assert_eq!(f2.substeps, 1);
        assert_eq!(f2.shift_x, 8);
        assert_eq!(f2.obs_dirty, 1);
        assert!((f2.origin_wx - f0.origin_wx - 2.0).abs() < 1e-4);
    }

    #[test]
    fn clipmap_shift_adds_up_while_no_block_is_consumed() {
        let mut core = FluidWaterCore::new();
        let f0 = core.advance_frame(1, 1, QUALITY_MEDIUM, 10.0, 10.0, 0.0, 1.0, 0.0, 0.0, 0.017);
        let b0 = core.pack_block(0, true, true, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(b0.origin[0], f0.origin_wx);

        // Water out of view: two stepping frames each cross one 2 m snap cell and nobody consumes a block.
        // The held block keeps the origin the GPU clipmaps sit at and shifts nothing.
        let f1 = core.advance_frame(1, 2, QUALITY_MEDIUM, 12.5, 10.0, 0.0, 1.0, 0.0, 0.0, 0.017);
        assert_eq!(f1.shift_x, 8);
        let h1 = core.pack_block_held(true, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(h1.origin[0], f0.origin_wx);
        assert_eq!((h1.shift[0], h1.shift[1]), (0.0, 0.0));
        let f2 = core.advance_frame(1, 3, QUALITY_MEDIUM, 14.5, 10.0, 0.0, 1.0, 0.0, 0.0, 0.017);
        assert_eq!(f2.shift_x, 16);
        assert_eq!(f2.needs_reset, 0);

        // Water back in view: substep 0 carries the whole owed shift with the current origin, once.
        let b2 = core.pack_block(0, true, true, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(b2.shift[0], 16.0);
        assert_eq!(b2.origin[0], f2.origin_wx);
        assert_eq!(b2.counts[2] & FLAG_RESET, 0);
        let h2 = core.pack_block_held(true, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(h2.origin[0], f2.origin_wx);
        let f3 = core.advance_frame(1, 4, QUALITY_MEDIUM, 14.6, 10.0, 0.0, 1.0, 0.0, 0.0, 0.017);
        assert_eq!(f3.shift_x, 0);
    }

    #[test]
    fn clipmap_resets_once_the_held_shift_reaches_half_the_grid() {
        let mut core = FluidWaterCore::new();
        let _ = core.advance_frame(1, 1, QUALITY_MEDIUM, 10.0, 10.0, 0.0, 1.0, 0.0, 0.0, 0.017);
        let _ = core.pack_block(0, true, true, 1.0, 1.0, 1.0, 1.0);

        // 2 m a frame is 8 texels of Medium's 256 over 64 m: no single step is a teleport, the held sum is at 128.
        let mut last = FluidFrameSummary::default();
        for i in 1..=16 {
            last = core.advance_frame(1, 1 + i, QUALITY_MEDIUM, 10.0 + 2.0 * i as f32, 10.0, 0.0, 1.0, 0.0, 0.0, 0.017);
            if i < 16 {
                assert_eq!(last.needs_reset, 0);
                assert_eq!(last.shift_x, 8 * i);
            }
        }
        assert_eq!(last.needs_reset, 1);
        assert_eq!(last.shift_x, 0);
        let b = core.pack_block(0, true, true, 1.0, 1.0, 1.0, 1.0);
        assert_ne!(b.counts[2] & FLAG_RESET, 0);
        assert_eq!(b.origin[0], last.origin_wx);
    }

    #[test]
    fn substep_control_isolates_shift_and_reset_to_substep_zero() {
        assert_eq!(
            pack_flags(true, true, true, true, true),
            FLAG_RESET | FLAG_SPLASHES | FLAG_FFT_READY | FLAG_OBS_READY | FLAG_NS_READY
        );
        assert_eq!(pack_flags(false, false, false, true, false), FLAG_OBS_READY);
        assert_eq!(pack_flags(false, false, false, false, true), FLAG_NS_READY);
        assert_eq!(pack_flags(false, false, false, false, false), 0);

        let s0 = substep_control(0, 16, -16, true, true, true, true, true);
        assert_eq!((s0.shift_x, s0.shift_y), (16, -16));
        assert_eq!(
            s0.flags,
            FLAG_RESET | FLAG_SPLASHES | FLAG_FFT_READY | FLAG_OBS_READY | FLAG_NS_READY
        );

        let s1 = substep_control(1, 16, -16, true, true, false, true, true);
        assert_eq!((s1.shift_x, s1.shift_y), (0, 0));
        assert_eq!(s1.flags, FLAG_SPLASHES | FLAG_OBS_READY | FLAG_NS_READY);

        let s2 = substep_control(2, -8, 8, true, false, true, false, false);
        assert_eq!((s2.shift_x, s2.shift_y), (0, 0));
        assert_eq!(s2.flags, FLAG_FFT_READY);
    }

    #[test]
    fn ns_helpers_and_ready_state_behave_as_specified() {
        assert_eq!(fluid_ns_sor_sweeps(QUALITY_LOW), NS_SOR_SWEEPS_LOW);
        assert_eq!(fluid_ns_sor_sweeps(QUALITY_MEDIUM), NS_SOR_SWEEPS_MED);
        assert_eq!(fluid_ns_sor_sweeps(QUALITY_HIGH), NS_SOR_SWEEPS_HIGH);
        assert_eq!(fluid_ns_sor_sweeps(99), NS_SOR_SWEEPS_MED);

        for tier in [QUALITY_LOW, QUALITY_MEDIUM, QUALITY_HIGH] {
            let spec = quality_spec(tier);
            assert_eq!((spec.snap_cells * NS_GRID_SIZE) % spec.grid_size, 0);
            let s = spec.snap_cells as i32;
            let pos = fluid_ns_clipmap_shift(s, spec.grid_size);
            let neg = fluid_ns_clipmap_shift(-s, spec.grid_size);
            assert_eq!(pos, -neg);
            assert_eq!(pos * (spec.grid_size as i32), s * (NS_GRID_SIZE as i32));
        }
        assert_eq!(fluid_ns_clipmap_shift(4, 128), 8);
        assert_eq!(fluid_ns_clipmap_shift(-4, 128), -8);
        assert_eq!(fluid_ns_clipmap_shift(8, 256), 8);
        assert_eq!(fluid_ns_clipmap_shift(-8, 256), -8);
        assert_eq!(fluid_ns_clipmap_shift(8, 512), 4);
        assert_eq!(fluid_ns_clipmap_shift(-8, 512), -4);
        assert_eq!(fluid_ns_clipmap_shift(0, 256), 0);

        let mut core = FluidWaterCore::new();
        let f0 = core.advance_frame(1, 1, QUALITY_MEDIUM, 10.5, 11.25, 0.0, 1.0, 0.0, 0.0, 0.017);
        assert_eq!(f0.ns_ready, 0);
        core.set_ns_ready(true);
        let b0 = core.pack_block(0, true, false, 1.0, 1.0, 1.0, 1.0);
        assert_ne!(b0.counts[2] & FLAG_NS_READY, 0);
        assert_eq!(b0.fall_ctrl[3], 1);
        assert_eq!(f32::from_bits(b0.fall_ctrl[1] as u32), 10.5);
        assert_eq!(f32::from_bits(b0.fall_ctrl[2] as u32), 11.25);
        let h0 = core.pack_block_held(false, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(h0.fall_ctrl[3], 1);
        assert_eq!(f32::from_bits(h0.fall_ctrl[1] as u32), 10.5);
        assert_eq!(f32::from_bits(h0.fall_ctrl[2] as u32), 11.25);
        let f1 = core.advance_frame(1, 2, QUALITY_MEDIUM, 10.0, 10.0, 0.0, 1.0, 0.0, 0.0, 0.017);
        assert_eq!(f1.ns_ready, 1);

        // Quality change clears ns_ready so the resized clipmap cold-seeds cleanly.
        let fq = core.advance_frame(1, 3, QUALITY_HIGH, 10.0, 10.0, 0.0, 1.0, 0.0, 0.0, 0.017);
        assert_eq!(fq.ns_ready, 0);
        core.set_ns_ready(true);
        // Scene change clears ns_ready too.
        let fs = core.advance_frame(2, 4, QUALITY_HIGH, 10.0, 10.0, 0.0, 1.0, 0.0, 0.0, 0.017);
        assert_eq!(fs.ns_ready, 0);
    }

    #[test]
    fn ubo_and_subdiv_vert_layouts_match_contracts() {
        assert_eq!(size_of::<FluidBlockRaw>(), FLUID_BLOCK_BYTES);
        assert_eq!(FLUID_BLOCK_BYTES, 960);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, ocean), 96);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, obs_bounds), 112);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, river), 128);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, mover_pos), 144);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, mover_vel), 400);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, fall_ctrl), 656);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, fall_seg), 672);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, fall_meta), 800);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, visc_box), 928);
        assert_eq!(core::mem::offset_of!(FluidBlockRaw, visc), 944);
        assert_eq!(size_of::<FluidFlowParamsRaw>(), 32);
        assert_eq!(size_of::<SubdivWaterVert>(), SUBDIV_VERT_BYTES);
        assert_eq!(SUBDIV_VERT_BYTES, 36);

        let stride = ubo_slice_stride(FLUID_BLOCK_BYTES);
        assert_eq!(stride, 1024);
        assert_eq!(stride % UBO_ALIGN, 0);
        for i in 0..=MAX_SUBSTEPS_CAP {
            let off = ubo_slice_offset(i, FLUID_BLOCK_BYTES);
            assert_eq!(off % UBO_ALIGN, 0);
            assert_eq!(off, (i as usize) * stride);
            assert!(off + FLUID_BLOCK_BYTES <= (MAX_SUBSTEPS_CAP as usize + 1) * stride);
        }
    }

    #[test]
    fn fft_wind_dirty_detects_initial_and_threshold_crossings() {
        assert!(fft_wind_dirty(1000, 500, 1000, 500, false));
        assert!(!fft_wind_dirty(1000, 500, 1025, 475, true));
        assert!(fft_wind_dirty(1000, 500, 1026, 500, true));
        assert!(fft_wind_dirty(1000, 500, 1000, 526, true));
        assert!(fft_wind_dirty(i32::MIN, 0, i32::MAX, 0, true));

        assert!(fft_spectrum_dirty(1000, 0, 500, 1000, 1000, 0, 500, 1000, false));
        assert!(!fft_spectrum_dirty(1000, 0, 500, 1000, 1025, -25, 475, 1025, true));
        assert!(fft_spectrum_dirty(1000, 0, 500, 1000, 1000, 0, 500, 1026, true));
        assert!(fft_spectrum_dirty(1000, 0, 500, 1000, 1000, 26, 500, 1000, true));

        assert!(!obs_capture_needed(false, false, false));
        assert!(obs_capture_needed(true, false, false));
        assert!(obs_capture_needed(false, true, false));
        assert!(obs_capture_needed(false, false, true));
    }

    #[test]
    fn subdivide_helpers_preserve_exact_multiples_and_bounds() {
        assert_eq!(subdiv_output_verts_for_tris(0), 0);
        assert_eq!(subdiv_output_verts_for_tris(12), 36);
        assert_eq!(subdiv_tri_cap_from_verts(11), 3);
        assert_eq!(subdiv_index_tri_count(8), 2);
        assert!(!subdiv_stride_valid(7));
        assert!(subdiv_stride_valid(8));
        assert!(subdiv_stride_valid(12));
    }

    #[test]
    fn subdivide_10m_quad_meets_max_edge_and_is_watertight_across_adjacent_tiles() {
        // Two 10m x 10m NWN water tiles sharing edge x = 10, y in [0..10].
        // Tile A: [0..10] x [0..10], Tile B: [10..20] x [0..10].
        let make_tile = |x0: f32| -> ([f32; 32], [u16; 6]) {
            let verts = [
                // px, py, pz, nx, ny, nz, u, v
                x0,        0.0, 1.5,  0.0, 0.0, 1.0,  0.0, 0.0,
                x0 + 10.0, 0.0, 1.5,  0.0, 0.0, 1.0,  1.0, 0.0,
                x0 + 10.0, 10.0, 1.5, 0.0, 0.0, 1.0,  1.0, 1.0,
                x0,        10.0, 1.5, 0.0, 0.0, 1.0,  0.0, 1.0,
            ];
            let indices = [0u16, 1, 2, 0, 2, 3];
            (verts, indices)
        };

        let (va, ia) = make_tile(0.0);
        let (vb, ib) = make_tile(10.0);
        let mut out_a = vec![SubdivWaterVert::default(); 16_384];
        let mut out_b = vec![SubdivWaterVert::default(); 16_384];

        let max_edge = 0.50f32;
        let na = subdivide_water_triangles(&va, 8, 4, &ia, 1.0, max_edge, 3.0, &mut out_a);
        let nb = subdivide_water_triangles(&vb, 8, 4, &ib, 1.0, max_edge, 4.0, &mut out_b);

        assert!(na > 6 && na % 3 == 0);
        assert_eq!(na, nb);

        // Verify every edge <= max_edge, winding preserved (+Z), and draw_slot stamped.
        let mut seam_y_a = alloc::vec::Vec::new();
        for t in (0..na).step_by(3) {
            let a = &out_a[t];
            let b = &out_a[t + 1];
            let c = &out_a[t + 2];
            assert_eq!(a.draw_slot, 3.0);
            assert!((a.pz - 1.5).abs() < 1e-6);
            assert!(sqrt_f32(edge_len_sq(a, b)) <= max_edge + 1e-4);
            assert!(sqrt_f32(edge_len_sq(b, c)) <= max_edge + 1e-4);
            assert!(sqrt_f32(edge_len_sq(c, a)) <= max_edge + 1e-4);
            let cross_z = (b.px - a.px) * (c.py - a.py) - (b.py - a.py) * (c.px - a.px);
            assert!(cross_z > 0.0, "winding flipped: cross_z={cross_z}");
            for v in [a, b, c] {
                if (v.px - 10.0).abs() < 1e-5 {
                    seam_y_a.push(v.py.to_bits());
                }
            }
        }

        let mut seam_y_b = alloc::vec::Vec::new();
        for v in &out_b[..nb] {
            if (v.px - 10.0).abs() < 1e-5 {
                seam_y_b.push(v.py.to_bits());
            }
        }
        seam_y_a.sort_unstable();
        seam_y_a.dedup();
        seam_y_b.sort_unstable();
        seam_y_b.dedup();
        assert!(!seam_y_a.is_empty());
        assert_eq!(seam_y_a, seam_y_b, "shared seam vertices must match bitwise");
    }

    #[test]
    fn upright_only_water_mesh_is_judged_in_world_space() {
        const IDENTITY: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        // +90 degrees about X, row-vector form: local +Z turns to world -Y, local +Y to world +Z.
        const TIP_X: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0];

        // One face of the reported portal ("Doors" in dag_prtlgrn): sloped 63 degrees, normal (0, -0.894, 0.447).
        let pane: [f32; 24] = [
            1.64, -1.64, 0.0,    0.0, -0.894, 0.447,  0.0, 0.0,
            -0.515, -0.515, 2.25, 0.0, -0.894, 0.447, 0.0, 1.0,
            -1.64, -1.64, 0.0,   0.0, -0.894, 0.447,  1.0, 0.0,
        ];
        let flat: [f32; 24] = [
            0.0, 0.0, 0.0,   0.0, 0.0, 1.0,  0.0, 0.0,
            10.0, 0.0, 0.0,  0.0, 0.0, 1.0,  1.0, 0.0,
            0.0, 10.0, 0.0,  0.0, 0.0, 1.0,  0.0, 1.0,
        ];
        // Lies in local XZ with a -Y normal: upright as authored, a pool once tipped by TIP_X.
        let wall: [f32; 24] = [
            0.0, 0.0, 0.0,   0.0, -1.0, 0.0,  0.0, 0.0,
            10.0, 0.0, 0.0,  0.0, -1.0, 0.0,  1.0, 0.0,
            0.0, 0.0, 10.0,  0.0, -1.0, 0.0,  0.0, 1.0,
        ];
        let tri = [0u16, 1, 2];
        assert!(water_mesh_upright_only(&pane, 8, 3, &tri, &IDENTITY));
        assert!(!water_mesh_upright_only(&flat, 8, 3, &tri, &IDENTITY));
        assert!(water_mesh_upright_only(&flat, 8, 3, &tri, &TIP_X));
        assert!(water_mesh_upright_only(&wall, 8, 3, &tri, &IDENTITY));
        assert!(!water_mesh_upright_only(&wall, 8, 3, &tri, &TIP_X));

        // A mixed pool + curtain mesh is not upright-only: one pool face is enough.
        let mut mixed = [0f32; 48];
        mixed[..24].copy_from_slice(&wall);
        mixed[24..].copy_from_slice(&flat);
        assert!(!water_mesh_upright_only(&mixed, 8, 6, &[0, 1, 2, 3, 4, 5], &IDENTITY));

        // Nothing readable keeps the old ownership: bad stride, no triangle, out-of-bounds indices.
        assert!(!water_mesh_upright_only(&pane, 6, 4, &tri, &IDENTITY));
        assert!(!water_mesh_upright_only(&pane, 8, 3, &[], &IDENTITY));
        assert!(!water_mesh_upright_only(&pane, 8, 3, &[0, 1, 9], &IDENTITY));
        assert!(!water_mesh_upright_only(&pane, 8, 3, &tri, &[f32::NAN; 9]));
    }

    #[test]
    fn subdivide_skips_vertical_waterfalls_truncates_cleanly_and_ignores_oob_indices() {
        // Vertical waterfall quad (lies in XZ plane, normal = (0, -1, 0)).
        let wf_verts: [f32; 24] = [
            0.0, 0.0, 0.0,   0.0, -1.0, 0.0,  0.0, 0.0,
            10.0, 0.0, 0.0,  0.0, -1.0, 0.0,  1.0, 0.0,
            0.0, 0.0, 10.0,  0.0, -1.0, 0.0,  0.0, 1.0,
        ];
        let wf_idx = [0u16, 1, 2];
        let mut out = [SubdivWaterVert::default(); 32];
        let n_wf = subdivide_water_triangles(&wf_verts, 8, 3, &wf_idx, 1.0, 0.5, 9.0, &mut out);
        assert_eq!(n_wf, 3);
        assert_eq!(out[0].draw_slot, 9.0);

        // Out-of-bounds index triangle is safely skipped.
        let bad_idx = [0u16, 1, 99];
        assert_eq!(
            subdivide_water_triangles(&wf_verts, 8, 3, &bad_idx, 1.0, 0.5, 1.0, &mut out),
            0
        );

        // Horizontal triangle truncated by tiny non-multiple-of-3 output buffer stays a multiple of 3.
        let horiz_verts: [f32; 24] = [
            0.0, 0.0, 0.0,   0.0, 0.0, 1.0,  0.0, 0.0,
            10.0, 0.0, 0.0,  0.0, 0.0, 1.0,  1.0, 0.0,
            0.0, 10.0, 0.0,  0.0, 0.0, 1.0,  0.0, 1.0,
        ];
        let mut tiny = [SubdivWaterVert::default(); 11];
        let n_tiny = subdivide_water_triangles(&horiz_verts, 8, 3, &wf_idx, 1.0, 0.5, 2.0, &mut tiny);
        assert_eq!(n_tiny, 9);
        assert_eq!(n_tiny % 3, 0);
    }

    #[test]
    fn core_full_frame_progression_fft_wind_and_block_packing() {
        assert_eq!(FFT_TILES, 4);
        assert_eq!(OCEAN_L0_M, 48.0);
        assert_eq!(OCEAN_L1_M, 9.0);
        assert_eq!(OCEAN_CHOP_SCALE, 1.15);
        assert_eq!(OBS_Z_BELOW_M, 6.0);
        assert_eq!(OBS_Z_ABOVE_M, 10.0);

        let mut core = FluidWaterCore::new();

        // Frame 0: initial reset forces >= 1 substep and marks FFT init + obstacle capture dirty.
        let f0 = core.advance_frame(1, 0, QUALITY_MEDIUM, 10.0, 20.0, 0.0, 3.0, 4.0, 0.5, 0.008);
        assert_eq!(f0.grid_size, 256);
        assert_eq!(f0.world_span_m, 64);
        assert_eq!(f0.particle_cap, 4096);
        assert_eq!(f0.max_edge_mm, 500);
        assert_eq!(f0.substeps, 1);
        assert_eq!(f0.needs_reset, 1);
        assert_eq!(f0.fft_init_dirty, 1);
        assert_eq!(f0.fft_ready, 0);
        assert_eq!(f0.obs_dirty, 1);
        assert_eq!(f0.obs_ready, 0);

        assert!(core.take_fft_init_dirty());
        assert!(!core.take_fft_init_dirty());
        assert!(core.take_obs_dirty());
        assert!(!core.take_obs_dirty());
        core.set_fft_ready(true);
        core.set_obs_ready(true);
        core.set_water_z(2.25);

        let b0 = core.pack_block(0, true, true, 0.8, 0.6, 0.4, 0.9);
        assert_eq!(
            b0.counts[2],
            FLAG_RESET | FLAG_SPLASHES | FLAG_FFT_READY | FLAG_OBS_READY
        );
        assert!((b0.wind[0] - 0.6).abs() < 1e-4);
        assert!((b0.wind[1] - 0.8).abs() < 1e-4);
        assert!((b0.wind[2] - 4.0).abs() < 1e-4);
        assert!((b0.wind[3] - 1.0).abs() < 1e-4);
        assert_eq!(b0.ocean, [48.0, 9.0, 1.15, 2.25]);

        // Frame 1: same wind & sub-snap move -> FFT and obstacle capture stay clean.
        let f1 = core.advance_frame(1, 1, QUALITY_MEDIUM, 10.033, 20.0, 0.0, 3.0, 4.0, 0.25, 0.016667);
        assert_eq!(f1.substeps, 1);
        assert_eq!(f1.needs_reset, 0);
        assert_eq!(f1.fft_init_dirty, 0);
        assert_eq!(f1.fft_ready, 1);
        assert_eq!(f1.obs_dirty, 0);
        assert_eq!(f1.obs_ready, 1);

        // Changing wave_scale triggers FFT init dirty and clamps to [0.2, 3.0].
        core.set_wave_scale(1.01);
        assert!(!core.take_fft_init_dirty());
        core.set_wave_scale(2.5);
        assert!(core.take_fft_init_dirty());
        assert!(!core.take_fft_init_dirty());
        core.set_wave_scale(9.0);
        assert!((core.wave_scale - 3.0).abs() < 1e-6);
        assert!(core.take_fft_init_dirty());
        let b_wave = core.pack_block(0, false, true, 1.0, 1.0, 1.0, 1.0);
        assert!((b_wave.wind[3] - 3.0).abs() < 1e-4);

        // Frame 2: wind changes direction + 2m clipmap move -> FFT & obstacle capture both dirty.
        let f2 = core.advance_frame(1, 2, QUALITY_MEDIUM, 12.1, 20.0, 0.0, 0.0, 2.0, 0.0, 0.016667);
        assert_eq!(f2.fft_init_dirty, 1);
        assert_eq!(f2.obs_dirty, 1);
        assert!(core.take_fft_init_dirty());
        assert!(core.take_obs_dirty());
        assert!(!core.take_obs_dirty());

        core.mark_obs_dirty();
        assert!(core.take_obs_dirty());

        // Frame 3: quality change to High resets clipmap, dirties obstacle capture, and updates max_edge_mm.
        let f3 = core.advance_frame(1, 3, QUALITY_HIGH, 10.0, 20.0, 0.0, 0.0, 2.0, 0.0, 0.05);
        assert_eq!(f3.quality_changed, 1);
        assert_eq!(f3.grid_size, 512);
        assert_eq!(f3.world_span_m, 128);
        assert_eq!(f3.particle_cap, 8192);
        assert_eq!(f3.max_edge_mm, 380);
        assert_eq!(f3.needs_reset, 1);
        assert_eq!(f3.obs_dirty, 1);
        assert_eq!(f3.substeps, 2);

        // Two days in one area at 500 fps: an f32 clock would have stopped long before.
        core.area.sim_time_sec = 172_800.0;
        let t0 = core.area.sim_time_sec;
        core.area.sim_time_sec += f64::from(0.002f32);
        assert!((core.area.sim_time_sec - t0 - 0.002).abs() < 1e-6);

        // Explicit reset replaces the entire FluidWaterArea whole, clearing every per-area field.
        core.reset();
        assert!(core.area.obs_dirty);
        assert!(!core.area.obs_ready);
        assert!(core.area.fft_init_dirty);
        assert_eq!(core.area.scene_id, 0);
        assert_eq!(core.area.sim_time_sec, 0.0);
        assert_eq!(core.area.water_z, 0.0);
        assert_eq!(core.area.prev_focus, [0.0; 3]);
        assert_eq!(core.area.wind_speed, 0.0);
        assert_eq!(core.area.rain_rate, 0.0);
        assert_eq!(core.area.mover_count, 0);
    }

    #[test]
    fn submersion_soak_60s_dry_waterline_and_drip_curve() {
        // Rapid 0.5 s soak saturates at WET_LEVEL_MAX (60_000 ms).
        let s1 = step_wet_level(0, 250, true);
        assert_eq!(s1, 30_000);
        let s2 = step_wet_level(s1, 250, true);
        assert_eq!(s2, WET_LEVEL_MAX);
        assert_eq!(step_wet_level(WET_LEVEL_MAX, 500, true), WET_LEVEL_MAX);

        // Drying out of water takes exactly 60_000 ms to reach 0.
        let mut lvl = WET_LEVEL_MAX;
        for _ in 0..59 {
            lvl = step_wet_level(lvl, 1_000, false);
            assert!(lvl > 0);
        }
        assert_eq!(lvl, 1_000);
        lvl = step_wet_level(lvl, 1_000, false);
        assert_eq!(lvl, 0);
        assert_eq!(step_wet_level(0, 500, false), 0);

        // Ankle-deep wading sets high-water mark = submersion + 150 mm capillary margin;
        // wading deeper raises it; exiting preserves it until fully dry.
        let l_ankle = step_wet_line_rel_mm(0, 300, true, 30_000);
        assert_eq!(l_ankle, 450);
        let l_waist = step_wet_line_rel_mm(l_ankle, 1_000, true, 60_000);
        assert_eq!(l_waist, 1_150);
        let l_shallow = step_wet_line_rel_mm(l_waist, 200, true, 60_000);
        assert_eq!(l_shallow, 1_150);
        let l_full = step_wet_line_rel_mm(l_waist, 2_500, true, 60_000);
        assert_eq!(l_full, WET_MAX_LINE_REL_MM);
        assert_eq!(step_wet_line_rel_mm(l_full, 0, false, 10_000), WET_MAX_LINE_REL_MM);
        assert_eq!(step_wet_line_rel_mm(l_full, 0, false, 0), 0);

        // Drip curve: zero while in water, peak 1000 right on exit, quadratic taper, zero below threshold.
        assert_eq!(drip_rate_milli(WET_LEVEL_MAX, true), 0);
        assert_eq!(drip_rate_milli(WET_LEVEL_MAX, false), 1_000);
        assert_eq!(drip_rate_milli(30_000, false), 250);
        assert_eq!(drip_rate_milli(WET_DRIP_MIN_LEVEL - 1, false), 0);
        assert!(drip_rate_milli(WET_DRIP_MIN_LEVEL, false) > 0);
    }

    #[test]
    fn wet_ext2_y_packing_preserves_low4_and_fits_exact_f32() {
        // Dry object leaves bits 4..23 strictly zero and preserves CxOrm/CxFootprints bits 0..3.
        for base in 0u32..16u32 {
            assert_eq!(pack_wet_ext2_y_bits(base, 0, 12_345), base);
            assert_eq!(pack_wet_ext2_y_f32(base, 0, 12.5), base);
        }

        // Wet object round-trips low4, 6-bit wetness, and 14-bit topZ exactly through f32.
        let top_q = quantize_wet_top_z_mm(1_750); // +1.75 m -> 8192 + 35 = 8227
        assert_eq!(top_q, 8_227);
        let packed = pack_wet_ext2_y_bits(0b1011, 63, top_q);
        assert!(packed < WET_EXT2_F32_EXACT_LIMIT);
        let as_f32 = packed as f32;
        let back = as_f32 as u32;
        assert_eq!(back, packed);
        assert_eq!(back & 0xF, 0b1011);
        assert_eq!((back >> 4) & 63, 63);
        let decoded_z = (((back >> 10) & 16_383) as i32 - WET_TOP_Z_BIAS) as f32 * 0.05;
        assert!((decoded_z - 1.75).abs() < 1e-4);

        // Negative elevation round-trips cleanly too.
        let neg_q = quantize_wet_top_z_mm(-3_500);
        let neg_decoded = (neg_q as i32 - WET_TOP_Z_BIAS) as f32 * 0.05;
        assert!((neg_decoded - (-3.50)).abs() < 1e-4);

        // End-to-end f32 step wrapper ignores shallow (< 5 cm) contact and soaks/dries cleanly.
        let shallow = step_wet_object_f32(0, 0, 0.5, true, 0.03, 1.0);
        assert_eq!(shallow.active, 0);
        assert_eq!(shallow.wet_q, 0);

        let soaked = step_wet_object_f32(0, 0, 0.5, true, 0.90, 1.0);
        assert_eq!(soaked.active, 1);
        assert_eq!(soaked.wet_q, 63);
        assert_eq!(soaked.drip_rate, 0.0);
        assert!((soaked.wet_top_z - 2.05).abs() < 1e-3);

        let exited = step_wet_object_f32(soaked.level_ms, soaked.line_rel_mm, 0.05, false, 0.0, 2.0);
        assert_eq!(exited.active, 1);
        assert!(exited.drip_rate > 0.95);
        assert!((exited.wet_top_z - 3.05).abs() < 1e-3);
    }

    #[test]
    fn camera_submerge_frac_and_extremes() {
        // band = 200 + 650 = 850 mm around water_z = 2000 mm -> [1150..2850]
        assert_eq!(camera_submerge_frac_milli(5_000, 2_000, 200, 650), 0);
        assert_eq!(camera_submerge_frac_milli(2_850, 2_000, 200, 650), 0);
        assert_eq!(camera_submerge_frac_milli(2_000, 2_000, 200, 650), 500);
        assert_eq!(camera_submerge_frac_milli(1_150, 2_000, 200, 650), 1_000);
        assert_eq!(camera_submerge_frac_milli(-1_000, 2_000, 200, 650), 1_000);

        // Linear ramp at 25% and 75% across band = 500 + 500 = 1000 mm.
        assert_eq!(camera_submerge_frac_milli(2_500, 2_000, 500, 500), 250);
        assert_eq!(camera_submerge_frac_milli(1_500, 2_000, 500, 500), 750);

        // Clamped band extremes (near_half_h < 10 -> 10, wave < 0 -> 0; max -> 2000 + 2000).
        assert_eq!(camera_submerge_frac_milli(2_000, 2_000, -50, -100), 500);
        assert_eq!(camera_submerge_frac_milli(2_010, 2_000, -50, -100), 0);
        assert_eq!(camera_submerge_frac_milli(1_990, 2_000, -50, -100), 1_000);
        assert_eq!(camera_submerge_frac_milli(2_000, 2_000, 99_999, 99_999), 500);
        assert_eq!(camera_submerge_frac_milli(6_000, 2_000, 99_999, 99_999), 0);
        assert_eq!(camera_submerge_frac_milli(-2_000, 2_000, 99_999, 99_999), 1_000);

        // Extreme i32 inputs never overflow.
        assert_eq!(camera_submerge_frac_milli(i32::MAX, i32::MIN, i32::MAX, i32::MAX), 0);
        assert_eq!(camera_submerge_frac_milli(i32::MIN, i32::MAX, i32::MIN, i32::MIN), 1_000);
        assert_eq!(camera_submerge_frac_milli(i32::MIN, i32::MIN, i32::MIN, i32::MIN), 500);
        assert_eq!(camera_submerge_frac_milli(i32::MAX, i32::MAX, i32::MAX, i32::MAX), 500);
    }

    #[test]
    fn camera_lens_wet_soaks_and_dries_and_activation_holds() {
        // Rapid soak at threshold (50 milli) saturates 4500 ms in 300 ms (15x rate).
        let w1 = step_camera_lens_wet(0, LENS_SUBMERGE_THRESHOLD_MILLI, 100);
        assert_eq!(w1, 1_500);
        let w2 = step_camera_lens_wet(w1, LENS_SUBMERGE_THRESHOLD_MILLI, 200);
        assert_eq!(w2, LENS_WET_MAX_MS);
        assert_eq!(step_camera_lens_wet(LENS_WET_MAX_MS, 1_000, 5_000), LENS_WET_MAX_MS);

        // Below threshold dries linearly over 4.5 s to 0.
        let mut wet = LENS_WET_MAX_MS;
        wet = step_camera_lens_wet(wet, LENS_SUBMERGE_THRESHOLD_MILLI - 1, 2_000);
        assert_eq!(wet, 2_500);
        wet = step_camera_lens_wet(wet, 0, 2_499);
        assert_eq!(wet, 1);
        wet = step_camera_lens_wet(wet, 0, 1);
        assert_eq!(wet, 0);
        assert_eq!(step_camera_lens_wet(0, 0, 1_000), 0);

        // Oversized inputs clamp cleanly without overflow.
        assert_eq!(step_camera_lens_wet(u32::MAX, 0, 1_000), LENS_WET_MAX_MS - 1_000);
        assert_eq!(step_camera_lens_wet(u32::MAX, 0, u32::MAX), 0);
        assert_eq!(step_camera_lens_wet(0, 1_000, u32::MAX), LENS_WET_MAX_MS);

        // Activation gate: dry land with 0 wetness is inactive; wet lens always stays active.
        assert!(!camera_underwater_active(false, 0, 2_000, 200, 650, 0));
        assert!(camera_underwater_active(false, 9_000, 2_000, 200, 650, 1));
        // Over water: ceiling is water_z + half + wave + margin = 2000 + 200 + 650 + 200 = 3050.
        assert!(camera_underwater_active(true, 3_049, 2_000, 200, 650, 0));
        assert!(!camera_underwater_active(true, 3_050, 2_000, 200, 650, 0));
        assert!(!camera_underwater_active(true, i32::MAX, i32::MIN, i32::MAX, i32::MAX, 0));
        assert!(camera_underwater_active(true, i32::MIN, i32::MAX, i32::MIN, i32::MIN, 0));

        assert_eq!(underwater_audio_muffle_milli(0), 0);
        assert_eq!(underwater_audio_muffle_milli(150), 0);
        assert_eq!(underwater_audio_muffle_milli(500), 500);
        assert_eq!(underwater_audio_muffle_milli(850), 1_000);
        assert_eq!(underwater_audio_muffle_milli(1_000), 1_000);
        assert_eq!(underwater_audio_muffle_milli(u32::MAX), 1_000);
        let m1 = underwater_audio_muffle_milli(300);
        let m2 = underwater_audio_muffle_milli(700);
        assert!(m1 > 0 && m1 < 500 && m2 > 500 && m2 < 1_000);
    }

    #[test]
    fn subdivide_never_drops_triangles_under_tight_cap() {
        // 6 large 10x10 m triangles (300 m^2 total area) given a tight output cap of 24 triangles
        // (far below full subdivision): must preserve 100% of total geometric area with zero holes.
        let mut verts = [0.0f32; 24 * 8];
        let mut indices = [0u16; 18];
        for t in 0..6usize {
            let x0 = (t as f32) * 10.0;
            let pts = [
                (x0, 0.0, 0.0),
                (x0 + 10.0, 0.0, 0.0),
                (x0, 10.0, 0.0),
            ];
            for (k, (px, py, pz)) in pts.iter().enumerate() {
                let vi = t * 3 + k;
                let base = vi * 8;
                verts[base] = *px;
                verts[base + 1] = *py;
                verts[base + 2] = *pz;
                verts[base + 3] = 0.0;
                verts[base + 4] = 0.0;
                verts[base + 5] = 1.0;
                verts[base + 6] = 0.0;
                verts[base + 7] = 0.0;
                indices[vi] = vi as u16;
            }
        }
        let mut out = [SubdivWaterVert::default(); 24 * 3];
        let written = subdivide_water_triangles(&verts, 8, 18, &indices, 1.0, 0.35, 1.0, &mut out);
        assert!(written >= 6 * 3 && written <= 24 * 3 && written % 3 == 0);
        let mut total_area = 0.0f32;
        for tri in 0..(written / 3) {
            let a = out[tri * 3];
            let b = out[tri * 3 + 1];
            let c = out[tri * 3 + 2];
            let area = 0.5 * abs_f32((b.px - a.px) * (c.py - a.py) - (c.px - a.px) * (b.py - a.py));
            total_area += area;
        }
        assert!(
            abs_f32(total_area - 300.0) < 1e-2,
            "expected full 300 m^2 coverage with zero dropped triangles, got {total_area}"
        );
    }

    #[test]
    fn flow_params_clamp_space_resolve_mode_and_normalize_vectors() {
        assert_eq!(fluid_flow_space_clamp(0), FLOW_SPACE_CHANNEL);
        assert_eq!(fluid_flow_space_clamp(1), FLOW_SPACE_LOCAL);
        assert_eq!(fluid_flow_space_clamp(2), FLOW_SPACE_WORLD);
        assert_eq!(fluid_flow_space_clamp(3), FLOW_SPACE_UV);
        assert_eq!(fluid_flow_space_clamp(-5), FLOW_SPACE_CHANNEL);
        assert_eq!(fluid_flow_space_clamp(99), FLOW_SPACE_CHANNEL);

        assert_eq!(fluid_flow_solver_iters(64), 64);
        assert_eq!(fluid_flow_solver_iters(128), 96);
        assert_eq!(fluid_flow_solver_iters(256), 128);
        assert_eq!(fluid_flow_solver_iters(128) % 2, 0);

        // Mode auto stays auto (0) so GPU openness gates rivers vs seas on shared materials; explicit modes stay sticky.
        assert_eq!(fluid_flow_mode_resolve(0, 0), FLOW_MODE_AUTO);
        assert_eq!(fluid_flow_mode_resolve(0, 49), FLOW_MODE_AUTO);
        assert_eq!(fluid_flow_mode_resolve(0, 50), FLOW_MODE_AUTO);
        assert_eq!(fluid_flow_mode_resolve(1, 3_000), FLOW_MODE_CALM);
        assert_eq!(fluid_flow_mode_resolve(2, 0), FLOW_MODE_RIVER);
        assert_eq!(fluid_flow_mode_resolve(3, 2_000), FLOW_MODE_OCEAN);
        assert_eq!(fluid_flow_mode_resolve(4, 0), FLOW_MODE_WATERFALL);
        assert_eq!(fluid_flow_mode_resolve(-1, 500), FLOW_MODE_AUTO);
        assert_eq!(fluid_flow_mode_resolve(99, 0), FLOW_MODE_AUTO);

        // 2-float velocity vector (<vx vy>): magnitude is speed, auto stays openness-gated (0), default turb 0.65.
        let p2 = pack_fluid_flow_params(0.0, -1.5, 0.0, false, 0, 0, 0.0, false, 0.0, false, false);
        assert!((p2.flow[0] - 0.0).abs() < 1e-5);
        assert!((p2.flow[1] - (-1.0)).abs() < 1e-5);
        assert!((p2.flow[2] - 1.5).abs() < 1e-5);
        assert_eq!(p2.flow[3], 0.0);
        assert!((p2.tune[0] - 0.65).abs() < 1e-5);
        assert_eq!(p2.tune[1], 1.0);
        assert_eq!(p2.tune[2], 0.0);
        assert_eq!(p2.tune[3], 0.0);

        // 3-float (<dx dy speed>) with explicit river mode (2) normalizes direction, clamps speed/turb/foam, honors world space & flowmap.
        let p3 = pack_fluid_flow_params(3.0, 4.0, 20.0, true, 2, 2, 5.0, true, -2.0, true, true);
        assert!((p3.flow[0] - 0.6).abs() < 1e-5);
        assert!((p3.flow[1] - 0.8).abs() < 1e-5);
        assert_eq!(p3.flow[2], 8.0);
        assert_eq!(p3.flow[3], 2.0);
        assert_eq!(p3.tune[0], 2.0);
        assert_eq!(p3.tune[1], 0.0);
        assert_eq!(p3.tune[2], 2.0);
        assert_eq!(p3.tune[3], 1.0);

        // NaN/Inf inputs sanitize cleanly without producing non-finite shader uniforms.
        let p_nan = pack_fluid_flow_params(
            f32::NAN,
            f32::INFINITY,
            f32::NAN,
            true,
            1,
            1,
            f32::NAN,
            true,
            f32::INFINITY,
            true,
            false,
        );
        assert_eq!(p_nan.flow, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(p_nan.tune, [1.0, 1.0, 1.0, 0.0]);
    }

    #[test]
    fn fluid_matter_params_default_to_water_and_clamp() {
        // Nothing authored: plain water, whatever the ignored values hold.
        const AUTO: f32 = FLUID_MATTER_TEXTURE_AUTO;
        assert_eq!(pack_fluid_matter_params(0.9, false, 0.9, false, 0.1, false, 0.7, false), [0.0, 0.0, 1.0, AUTO]);
        // Authored blood-like pool passes through unchanged; its texture weight is left to its thickness.
        assert_eq!(pack_fluid_matter_params(0.85, true, 1.0, true, 0.25, true, 0.0, false), [0.85, 1.0, 0.25, AUTO]);
        // One authored parameter leaves the others at water.
        assert_eq!(pack_fluid_matter_params(0.5, true, 0.0, false, 0.0, false, 0.0, false), [0.5, 0.0, 1.0, AUTO]);
        // An authored texture weight is kept whatever the thickness, 0 included, and clamps into 0..1.
        assert_eq!(pack_fluid_matter_params(0.0, false, 1.0, true, 1.0, false, 0.0, true), [0.0, 1.0, 1.0, 0.0]);
        assert_eq!(pack_fluid_matter_params(0.0, false, 0.0, false, 1.0, false, 0.6, true), [0.0, 0.0, 1.0, 0.6]);
        assert_eq!(pack_fluid_matter_params(0.0, false, 0.0, false, 1.0, false, 5.0, true), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(pack_fluid_matter_params(0.0, false, 0.0, false, 1.0, false, -5.0, true), [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(pack_fluid_matter_params(0.0, false, 0.0, false, 1.0, false, f32::NAN, true), [0.0, 0.0, 1.0, AUTO]);
        // Out-of-range values clamp into the shader's ranges.
        assert_eq!(
            pack_fluid_matter_params(7.0, true, -3.0, true, 0.0, true, 0.0, false),
            [1.0, 0.0, FLUID_MATTER_CLARITY_MIN, AUTO]
        );
        assert_eq!(
            pack_fluid_matter_params(-1.0, true, 9.0, true, 50.0, true, 0.0, false),
            [0.0, 1.0, FLUID_MATTER_CLARITY_MAX, AUTO]
        );
        // Non-finite values fall back to water instead of reaching a uniform.
        assert_eq!(
            pack_fluid_matter_params(f32::NAN, true, f32::INFINITY, true, f32::NEG_INFINITY, true, 0.0, false),
            [0.0, 0.0, 1.0, AUTO]
        );
    }

    #[test]
    fn subdiv_count_matches_emit_and_uniform_budget_eliminates_tile_seam_starvation() {
        // 10m x 10m ocean tile (2 tris).
        let quad_verts: [f32; 4 * 8] = [
            0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
            10.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0,
            10.0, 10.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0,
            0.0, 10.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0,
        ];
        let quad_idx: [u16; 6] = [0, 1, 2, 0, 2, 3];

        // River bend tile (4 tris, 4m seam edges at x=-3.5 and y=-3.5, matching Arelith tcm02_g01).
        let bend_verts: [f32; 6 * 8] = [
            1.23, 4.41, 0.0, 0.0, 0.0, 1.0, 0.5, 1.0,
            -3.5, 3.5, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0,
            -3.5, -0.5, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5,
            -0.5, -3.5, 0.0, 0.0, 0.0, 1.0, 0.5, 0.0,
            4.74, 1.08, 0.0, 0.0, 0.0, 1.0, 1.0, 0.5,
            3.5, -3.5, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0,
        ];
        let bend_idx: [u16; 12] = [0, 1, 2, 0, 2, 3, 4, 0, 3, 5, 4, 3];

        // Straight river tile (4 tris, 4m seam edges at y=-5 and y=+5, matching Arelith tcm02_g02).
        let straight_verts: [f32; 6 * 8] = [
            -2.0, -5.0, -0.01, 0.0, 0.0, 1.0, 0.0, 0.0,
            2.0, -5.0, -0.01, 0.0, 0.0, 1.0, 1.0, 0.0,
            3.0, 2.0, -0.01, 0.0, 0.0, 1.0, 1.0, 0.7,
            -3.0, -2.0, -0.01, 0.0, 0.0, 1.0, 0.0, 0.3,
            -2.0, 5.0, -0.01, 0.0, 0.0, 1.0, 0.0, 1.0,
            2.0, 5.0, -0.01, 0.0, 0.0, 1.0, 1.0, 1.0,
        ];
        let straight_idx: [u16; 12] = [0, 1, 2, 3, 0, 2, 4, 3, 2, 5, 4, 2];

        // Verify exact count == emitted vertex count across all three mesh topologies & edge targets.
        let mut buf = alloc::vec![SubdivWaterVert::default(); 32_768];
        for edge_m in [0.38f32, 0.50, 0.65, 0.75, 1.0] {
            let cq = count_subdiv_water_verts(&quad_verts, 8, 4, &quad_idx, 1.0, edge_m) as usize;
            let eq = subdivide_water_triangles(&quad_verts, 8, 4, &quad_idx, 1.0, edge_m, 1.0, &mut buf);
            assert_eq!(cq, eq, "quad count mismatch at edge={edge_m}");

            let cb = count_subdiv_water_verts(&bend_verts, 8, 6, &bend_idx, 1.0, edge_m) as usize;
            let eb = subdivide_water_triangles(&bend_verts, 8, 6, &bend_idx, 1.0, edge_m, 2.0, &mut buf);
            assert_eq!(cb, eb, "bend count mismatch at edge={edge_m}");

            let cs = count_subdiv_water_verts(&straight_verts, 8, 6, &straight_idx, 1.0, edge_m) as usize;
            let es = subdivide_water_triangles(&straight_verts, 8, 6, &straight_idx, 1.0, edge_m, 3.0, &mut buf);
            assert_eq!(cs, es, "straight count mismatch at edge={edge_m}");
        }

        // Simulate the exact 116-ocean-quad + 27-river-tile coastal area under both 650K and 1M caps:
        // the uniform exact-fit solver must converge cleanly with exact_total <= budget and identical
        // seam vertex coordinates between rotated bend (0 deg vs 180 deg) and straight (90 deg) tiles.
        for &budget in &[650_000u32, 1_048_576u32] {
            let mut edge_mm = 380u32; // QUALITY_HIGH
            let mut total: u32;
            for _ in 0..24 {
                let em = (edge_mm as f32) * 0.001;
                let qv = count_subdiv_water_verts(&quad_verts, 8, 4, &quad_idx, 1.0, em);
                let bv = count_subdiv_water_verts(&bend_verts, 8, 6, &bend_idx, 1.0, em);
                total = qv.saturating_mul(116).saturating_add(bv.saturating_mul(27));
                if total <= budget {
                    break;
                }
                let next_mm = subdiv_next_edge_mm(edge_mm, total, budget);
                assert!(next_mm > edge_mm);
                edge_mm = next_mm;
            }
            let em = (edge_mm as f32) * 0.001;
            let qv = count_subdiv_water_verts(&quad_verts, 8, 4, &quad_idx, 1.0, em);
            let bv = count_subdiv_water_verts(&bend_verts, 8, 6, &bend_idx, 1.0, em);
            total = qv.saturating_mul(116).saturating_add(bv.saturating_mul(27));
            assert!(
                total <= budget && total > 0,
                "uniform solver must fit {total} <= {budget} (edge_mm={edge_mm})"
            );

            // Check seam parity at y=50.0 between bend at (16.5,46.5) rot 180 and bend at (13.5,53.5) rot 0,
            // AND at x=10.0 between bend at (13.5,53.5) rot 0 and straight at (5.0,55.0) rot 90.
            let eb = subdivide_water_triangles(&bend_verts, 8, 6, &bend_idx, 1.0, em, 1.0, &mut buf);
            let mut seam_rot0: alloc::vec::Vec<i32> = buf[..eb]
                .iter()
                .filter(|v| abs_f32(v.py - (-3.5)) < 1e-4)
                .map(|v| quantize_milli(13.5 + v.px))
                .collect();
            let mut seam_rot180: alloc::vec::Vec<i32> = buf[..eb]
                .iter()
                .filter(|v| abs_f32(v.py - (-3.5)) < 1e-4)
                .map(|v| quantize_milli(16.5 - v.px))
                .collect();
            seam_rot0.sort_unstable();
            seam_rot0.dedup();
            seam_rot180.sort_unstable();
            seam_rot180.dedup();
            assert!(seam_rot0.len() >= 5, "seam must be finely subdivided, got {}", seam_rot0.len());
            assert_eq!(seam_rot0, seam_rot180, "0-deg and 180-deg river bend tiles must share exact seam vertices");

            let mut bend_west_seam: alloc::vec::Vec<i32> = buf[..eb]
                .iter()
                .filter(|v| abs_f32(v.px - (-3.5)) < 1e-4)
                .map(|v| quantize_milli(53.5 + v.py))
                .collect();
            bend_west_seam.sort_unstable();
            bend_west_seam.dedup();

            let es = subdivide_water_triangles(&straight_verts, 8, 6, &straight_idx, 1.0, em, 2.0, &mut buf);
            // rot 90 deg at (5.0, 55.0): wx = 5.0 - ly, wy = 55.0 + lx; seam at ly = -5.0 => wx = 10.0.
            let mut straight_east_seam: alloc::vec::Vec<i32> = buf[..es]
                .iter()
                .filter(|v| abs_f32(v.py - (-5.0)) < 1e-4)
                .map(|v| quantize_milli(55.0 + v.px))
                .collect();
            straight_east_seam.sort_unstable();
            straight_east_seam.dedup();
            assert_eq!(
                bend_west_seam, straight_east_seam,
                "bend and straight river tiles must share exact seam vertices across x=10.0"
            );
        }

        // Edge-stepper boundary invariants.
        assert_eq!(subdiv_next_edge_mm(500, 100_000, 1_048_576), 500);
        assert_eq!(subdiv_next_edge_mm(5, 100_000, 1_048_576), SUBDIV_MIN_EDGE_MM);
        assert_eq!(subdiv_next_edge_mm(99_999, 2_000_000, 1_048_576), SUBDIV_MAX_EDGE_MM);
        assert!(subdiv_next_edge_mm(380, 1_500_000, 1_048_576) > 380);
    }

    #[test]
    fn waterline_slice_ignores_overhangs_and_captures_vertical_hull_and_piers() {
        // Height encoding & bounds checks.
        assert_eq!(encode_wall_slice_height_mm(-100), 1);
        assert_eq!(encode_wall_slice_height_mm(25), 1);
        assert_eq!(encode_wall_slice_height_mm(1000), 40);
        assert_eq!(encode_wall_slice_height_mm(6375), 255);
        assert_eq!(encode_wall_slice_height_mm(20_000), 255);
        assert!(wall_slice_stride_valid(3));
        assert!(wall_slice_stride_valid(12));
        assert!(!wall_slice_stride_valid(2));
        assert!(!wall_slice_stride_valid(65));
        assert_eq!(wall_slice_cell_index(511, 511, 512), 262_143);

        let grid = 64u32;
        let obs_ox = 0.0f32;
        let obs_oy = 0.0f32;
        let obs_span = 16.0f32; // 0.25 m / texel
        let ident = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ];
        let band = [WaterSliceBand {
            min_x: 0.0,
            max_x: 16.0,
            min_y: 0.0,
            max_y: 16.0,
            water_z: 0.0,
        }];

        // 1. Overhanging ship bowsprit (Z = +2.2..+4.5 m), yardarm (Z = +6.0 m), bridge deck (+2.5..+3.0 m),
        //    and deep seabed (Z = -3.0..-1.0 m) MUST emit zero waterline wall texels.
        let overhang_verts: [f32; 36] = [
            // Bowsprit beam sticking out over open water (Z = 2.2..4.5)
            2.0, 8.0, 2.2,  8.0, 8.0, 4.5,  8.0, 8.6, 4.5,  2.0, 8.6, 2.2,
            // Bridge deck floating above water (Z = 2.5..3.0)
            4.0, 2.0, 2.5,  12.0, 2.0, 2.5,  12.0, 4.0, 3.0,  4.0, 4.0, 3.0,
            // Deep seabed well below water (Z = -3.0..-1.0)
            0.0, 0.0, -3.0,  16.0, 0.0, -1.0,  16.0, 16.0, -2.0,  0.0, 16.0, -3.0,
        ];
        let overhang_idx: [u16; 18] = [
            0, 1, 2, 0, 2, 3,
            4, 5, 6, 4, 6, 7,
            8, 9, 10, 8, 10, 11,
        ];
        let mut mask = vec![0u8; (grid * grid) as usize];
        let stamped_overhang = rasterize_waterline_slice_mesh(
            &overhang_verts, 3, 12, &overhang_idx, &ident, &band,
            obs_ox, obs_oy, obs_span, grid, &mut mask,
        );
        assert_eq!(stamped_overhang, 0, "overhangs and deep seabed must stamp 0 waterline texels");
        assert!(mask.iter().all(|&b| b == 0));

        // 2. Strictly vertical diagonal ship hull wall from (2, 2) to (10, 10), spanning Z = -1.5..+2.0 m.
        //    A strictly top-down depth pass drops this wall (0 projected area); the 3D waterline slicer
        //    must capture every texel along the 4-connected supercover line with encoded height ~2.0 m (code 80).
        let wall_verts: [f32; 12] = [
            2.0,  2.0, -1.5,
            10.0, 10.0, -1.5,
            10.0, 10.0,  2.0,
            2.0,  2.0,  2.0,
        ];
        let wall_idx: [u16; 6] = [0, 1, 2, 0, 2, 3];
        let stamped_wall = rasterize_waterline_slice_mesh(
            &wall_verts, 3, 4, &wall_idx, &ident, &band,
            obs_ox, obs_oy, obs_span, grid, &mut mask,
        );
        assert!(stamped_wall >= 32, "diagonal 8m vertical wall must stamp continuous supercover texels, got {stamped_wall}");
        // Every cell along diagonal ix == iy in [8..40) must be marked with height ~2.0 m (code 80).
        for c in 8..40usize {
            let v = mask[c * (grid as usize) + c];
            assert_eq!(v, 80, "cell ({c},{c}) expected height code 80 (2.0m), got {v}");
        }
        // Check 4-connectivity across the diagonal (adjacent cell (c+1, c) or (c, c+1) stamped so rays cannot slip through).
        for c in 8..39usize {
            let right = mask[c * (grid as usize) + (c + 1)];
            let up = mask[(c + 1) * (grid as usize) + c];
            assert!(
                right > 0 || up > 0,
                "supercover diagonal at ({c},{c}) must be 4-connected with no corner leak"
            );
        }
        // Open water well away from the diagonal wall remains 0.
        assert_eq!(mask[4 * (grid as usize) + 50], 0);
        assert_eq!(mask[50 * (grid as usize) + 4], 0);

        // 3. Multi-elevation waterfall isolation: upper pond at Z=+4.0 m in x=[0..6], lower river at Z=0.0 m in x=[8..16].
        //    A tall cliff wall at x=5.0 spanning Z=+3.0..+6.0 m crosses the upper pond ONLY and must never stamp
        //    into the lower river band, while a bridge pier at x=12.0 spanning Z=-1.0..+2.0 m stamps only at x=12.
        let multi_bands = [
            WaterSliceBand { min_x: 0.0, max_x: 6.0, min_y: 0.0, max_y: 16.0, water_z: 4.0 },
            WaterSliceBand { min_x: 8.0, max_x: 16.0, min_y: 0.0, max_y: 16.0, water_z: 0.0 },
        ];
        let multi_verts: [f32; 24] = [
            // Upper cliff at x=5.0 spanning Z=3.0..6.0 (2.0 m above upper water)
            5.0, 2.0, 3.0,  5.0, 14.0, 3.0,  5.0, 14.0, 6.0,  5.0, 2.0, 6.0,
            // Lower bridge pier at x=12.0 spanning Z=-1.0..+1.5 (1.5 m above lower water)
            12.0, 6.0, -1.0,  12.0, 10.0, -1.0,  12.0, 10.0, 1.5,  12.0, 6.0, 1.5,
        ];
        let multi_idx: [u16; 12] = [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7];
        mask.fill(0);
        let stamped_multi = rasterize_waterline_slice_mesh(
            &multi_verts, 3, 8, &multi_idx, &ident, &multi_bands,
            obs_ox, obs_oy, obs_span, grid, &mut mask,
        );
        assert!(stamped_multi > 0);
        // Upper cliff at ix=20 (x=5.0), iy=32 (y=8.0): code 80 (2.0 m above Z=4.0).
        assert_eq!(mask[32 * (grid as usize) + 20], 80);
        // Lower pier at ix=48 (x=12.0), iy=32 (y=8.0): code 60 (1.5 m above Z=0.0).
        assert_eq!(mask[32 * (grid as usize) + 48], 60);
        // Mid-channel between cliff and pier remains completely clear.
        assert_eq!(mask[32 * (grid as usize) + 34], 0);
    }

    #[test]
    fn waterline_slice_z_first_upright_tilted_overflow_and_nan_match_reference() {
        // Verus-verified helpers direct unit coverage.
        assert_eq!(wall_slice_tri_vertex_offsets(0, 1, 2, 3, 3, 9), Some((0, 3, 6)));
        assert_eq!(wall_slice_tri_vertex_offsets(0, 1, 3, 3, 3, 9), None);
        let band_zs = [0i64, 25, 50];
        assert!(wall_slice_z_envelope_rejects(100, 200, 0, 50, &band_zs));
        assert!(wall_slice_z_envelope_rejects(-200, 0, 0, 50, &band_zs));
        assert!(!wall_slice_z_envelope_rejects(-200, 1, 0, 50, &band_zs));

        // Reference unoptimized rasterizer using full 4x4 transform on every triangle.
        fn reference_slice(
            verts: &[f32],
            stride: usize,
            vc: usize,
            idx: &[u16],
            m: &[f32; 16],
            bands: &[WaterSliceBand],
            obs_ox: f32,
            obs_oy: f32,
            obs_span: f32,
            grid_res: u32,
            out_mask: &mut [u8],
        ) -> u32 {
            let obs_max_x = obs_ox + obs_span;
            let obs_max_y = obs_oy + obs_span;
            let inv_cell = (grid_res as f32) / obs_span;
            let mut total = 0u32;
            for t in 0..(idx.len() / 3) {
                let (i0, i1, i2) = (idx[t * 3] as usize, idx[t * 3 + 1] as usize, idx[t * 3 + 2] as usize);
                if i0 >= vc || i1 >= vc || i2 >= vc { continue; }
                let xf = |o: usize| [
                    verts[o] * m[0] + verts[o + 1] * m[4] + verts[o + 2] * m[8] + m[12],
                    verts[o] * m[1] + verts[o + 1] * m[5] + verts[o + 2] * m[9] + m[13],
                    verts[o] * m[2] + verts[o + 1] * m[6] + verts[o + 2] * m[10] + m[14],
                ];
                let (p0, p1, p2) = (xf(i0 * stride), xf(i1 * stride), xf(i2 * stride));
                if !p0.iter().chain(p1.iter()).chain(p2.iter()).all(|v| v.is_finite()) { continue; }
                let tri_min_x = p0[0].min(p1[0]).min(p2[0]);
                let tri_max_x = p0[0].max(p1[0]).max(p2[0]);
                let tri_min_y = p0[1].min(p1[1]).min(p2[1]);
                let tri_max_y = p0[1].max(p1[1]).max(p2[1]);
                if tri_max_x < obs_ox || tri_min_x > obs_max_x || tri_max_y < obs_oy || tri_min_y > obs_max_y { continue; }
                let tri_min_z = p0[2].min(p1[2]).min(p2[2]);
                let tri_max_z = p0[2].max(p1[2]).max(p2[2]);
                for band in bands {
                    if !(band.water_z.is_finite() && band.min_x.is_finite() && band.max_x.is_finite() && band.min_y.is_finite() && band.max_y.is_finite()) { continue; }
                    let clip_min_x = obs_ox.max(band.min_x - OBS_WALL_BAND_PAD_M);
                    let clip_max_x = obs_max_x.min(band.max_x + OBS_WALL_BAND_PAD_M);
                    let clip_min_y = obs_oy.max(band.min_y - OBS_WALL_BAND_PAD_M);
                    let clip_max_y = obs_max_y.min(band.max_y + OBS_WALL_BAND_PAD_M);
                    if clip_max_x <= clip_min_x || clip_max_y <= clip_min_y { continue; }
                    let b = ActiveSliceBand {
                        z_slice: band.water_z + OBS_WALL_SLICE_Z_EPS_M,
                        water_z: band.water_z,
                        clip_min_x, clip_max_x, clip_min_y, clip_max_y,
                    };
                    total = total.saturating_add(stamp_tri_against_band(
                        p0, p1, p2, tri_min_x, tri_max_x, tri_min_y, tri_max_y, tri_min_z, tri_max_z,
                        b, obs_ox, obs_oy, inv_cell, grid_res, out_mask,
                    ));
                }
            }
            total
        }

        let verts: [f32; 33] = [
            // Upright crossing quad
            1.0, 2.0, -1.0,  7.0, 5.0, -1.0,  7.0, 5.0, 2.5,  1.0, 2.0, 2.5,
            // Exact waterline boundary (z == 0.02) and high roof
            2.0, 2.0, 0.02,  6.0, 2.0, 0.02,  6.0, 6.0, 0.02,
            // NaN X vertex with valid Z (must be rejected identically!)
            f32::NAN, 3.0, -1.0,  5.0, 3.0, 1.5,  5.0, 6.0, 1.5,
            // Inf Z vertex
            3.0, 3.0, f32::INFINITY,
        ];
        let idx: [u16; 15] = [0, 1, 2, 0, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 10];
        let upright_rot = [
            0.0, 1.0, 0.0, 0.0,
            -1.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 1.5, 0.0,
            10.0, 2.0, 0.5, 1.0,
        ];
        let tilted = [
            0.866_025_4, 0.0, 0.5, 0.0,
            0.0, 1.0, 0.25, 0.0,
            -0.5, 0.0, 0.866_025_4, 0.0,
            3.0, 4.0, -0.2, 1.0,
        ];
        // Both <= 16 bands (stack path) and 18 bands (overflow path).
        let mut many_bands = vec![];
        for b in 0..18 {
            many_bands.push(WaterSliceBand {
                min_x: 0.0,
                max_x: 16.0,
                min_y: 0.0,
                max_y: 16.0,
                water_z: -1.0 + (b as f32) * 0.25,
            });
        }

        for model in [upright_rot, tilted] {
            for band_slice in [&many_bands[..3], &many_bands[..18]] {
                let mut fast_mask = vec![0u8; 64 * 64];
                let mut ref_mask = vec![0u8; 64 * 64];
                let fast_n = rasterize_waterline_slice_mesh(
                    &verts, 3, 11, &idx, &model, band_slice, 0.0, 0.0, 16.0, 64, &mut fast_mask,
                );
                let ref_n = reference_slice(
                    &verts, 3, 11, &idx, &model, band_slice, 0.0, 0.0, 16.0, 64, &mut ref_mask,
                );
                assert_eq!(fast_n, ref_n, "stamped count must match reference");
                assert_eq!(fast_mask, ref_mask, "rasterized mask must be bit-identical to reference");
            }
        }
    }

    #[test]
    fn openness_diffraction_sweeps_and_meta_pack_round_trip() {
        assert_eq!(fluid_openness_diff_sweeps(64), 32);
        assert_eq!(fluid_openness_diff_sweeps(128), 48);
        assert_eq!(fluid_openness_diff_sweeps(256), 64);

        for raw_q in [0u32, 1, 511, 1_023] {
            for mask4 in 0u32..=15 {
                let packed = pack_openness_diff_meta(raw_q, mask4);
                assert!((1..=OBS_OPENNESS_DIFF_META_MAX).contains(&packed));
                assert_eq!((packed as f32) as u32, packed, "must stay exact in float32");
                let payload = packed - 1;
                assert_eq!(payload >> 4, raw_q);
                assert_eq!(payload & 15, mask4);
            }
        }
    }

    #[test]
    fn waterline_segments_match_direct_slice_bit_for_bit() {
        assert_eq!(core::mem::size_of::<WaterWallSegment>(), 20);
        // Verified helper edge cases.
        assert_eq!(wall_slice_seg_slot(0, 4), Some(0));
        assert_eq!(wall_slice_seg_slot(4, 4), None);
        assert!(wall_slice_tri_straddles(0, 1, 0));
        assert!(!wall_slice_tri_straddles(0, 0, 0));
        assert!(!wall_slice_tri_straddles(1, 1, 1));
        assert!(!wall_slice_tri_straddles(0, 1, 2));
        assert!(wall_slice_tri_band_env_straddles(0, 2, 0));
        assert!(wall_slice_tri_band_env_straddles(1, 1, 1));
        assert!(!wall_slice_tri_band_env_straddles(0, 0, 0));
        assert!(!wall_slice_tri_band_env_straddles(2, 2, 2));
        assert!(!wall_slice_tri_band_env_straddles(0, 1, 3));
        assert!(wall_slice_seg_aabb_rejects(0, 5, 0, 5, 6, 10, 0, 5));
        assert!(!wall_slice_seg_aabb_rejects(0, 6, 0, 5, 6, 10, 0, 5));
        assert!(wall_slice_mask_ready(64, 64 * 64));
        assert!(!wall_slice_mask_ready(64, 64 * 64 - 1));
        assert!(!wall_slice_mask_ready(0, 64));

        // Multi-shape test mesh: diagonal vertical wall, sloped ramp, overhead overhang, deep seabed, NaN vertex.
        let verts: [f32; 48] = [
            // Diagonal quay wall
            1.0, 2.0, -1.5,   8.0, 6.0, -1.5,   8.0, 6.0, 2.2,   1.0, 2.0, 2.2,
            // Sloped embankment
            2.0, 10.0, -0.8,  10.0, 12.0, -0.8, 10.0, 14.0, 1.6, 2.0, 12.0, 1.6,
            // Overhead beam (must emit 0)
            3.0, 3.0, 5.0,    9.0, 3.0, 5.0,    9.0, 9.0, 6.0,   3.0, 9.0, 6.0,
            // NaN X vertex + valid Z + deep seabed
            f32::NAN, 4.0, -1.0,  6.0, 4.0, 2.0,  6.0, 8.0, 2.0,  2.0, 2.0, -4.0,
        ];
        let idx: [u16; 24] = [
            0, 1, 2,  0, 2, 3,
            4, 5, 6,  4, 6, 7,
            8, 9, 10, 8, 10, 11,
            12, 13, 14, 0, 1, 15,
        ];

        // 1. Upright 90-deg rotated + scaled + translated
        let upright_rot = [
            0.0, 1.0, 0.0, 0.0,
            -1.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 1.25, 0.0,
            14.0, 1.5, 0.3, 1.0,
        ];
        // 2. Tilted 3D rotation
        let tilted = [
            0.866_025_4, 0.0, 0.5, 0.0,
            0.0, 1.0, 0.25, 0.0,
            -0.5, 0.0, 0.866_025_4, 0.0,
            2.5, 1.0, -0.2, 1.0,
        ];
        // 3. Negative scale (mirrored X and negative Z)
        let neg_scale = [
            -1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, -1.5, 0.0,
            15.0, 1.0, 0.6, 1.0,
        ];
        // 4. Multi-band (3 bands) and overflow (>16 bands)
        let multi_bands = [
            WaterSliceBand { min_x: 0.0, max_x: 10.0, min_y: 0.0, max_y: 16.0, water_z: 0.0 },
            WaterSliceBand { min_x: 6.0, max_x: 16.0, min_y: 0.0, max_y: 16.0, water_z: 1.0 },
            WaterSliceBand { min_x: 0.0, max_x: 16.0, min_y: 8.0, max_y: 16.0, water_z: -0.5 },
        ];
        let mut many_bands = vec![];
        for b in 0..18 {
            many_bands.push(WaterSliceBand {
                min_x: 0.0,
                max_x: 16.0,
                min_y: 0.0,
                max_y: 16.0,
                water_z: -1.0 + (b as f32) * 0.2,
            });
        }

        let grid = 64u32;
        let obs_ox = 0.0f32;
        let obs_oy = 0.0f32;
        let obs_span = 16.0f32;
        let mut segs = vec![WaterWallSegment::default(); 512];

        for model in [upright_rot, tilted, neg_scale] {
            for band_slice in [&multi_bands[..1], &multi_bands[..], &many_bands[..]] {
                let mut ref_mask = vec![0u8; (grid * grid) as usize];
                let mut seg_mask = vec![0u8; (grid * grid) as usize];

                let _ = rasterize_waterline_slice_mesh(
                    &verts, 3, 16, &idx, &model, band_slice,
                    obs_ox, obs_oy, obs_span, grid, &mut ref_mask,
                );

                let n_segs = extract_waterline_world_segments(
                    &verts, 3, 16, &idx, &model, band_slice, &mut segs,
                ) as usize;
                let _ = rasterize_waterline_segments(
                    &segs[..n_segs], obs_ox, obs_oy, obs_span, grid, &mut seg_mask,
                );
                assert_eq!(
                    seg_mask, ref_mask,
                    "world segment extract + rasterize must be bit-for-bit identical to direct slice"
                );
            }
        }

        // Verify upright local-segment extraction + transform + rasterize matches direct slice bit-for-bit!
        let single_band = [WaterSliceBand {
            min_x: 0.0,
            max_x: 16.0,
            min_y: 0.0,
            max_y: 16.0,
            water_z: 0.0,
        }];
        let mut ref_mask = vec![0u8; (grid * grid) as usize];
        let mut loc_mask = vec![0u8; (grid * grid) as usize];
        let _ = rasterize_waterline_slice_mesh(
            &verts, 3, 16, &idx, &upright_rot, &single_band,
            obs_ox, obs_oy, obs_span, grid, &mut ref_mask,
        );
        let z_scale = upright_rot[10];
        let z_off = upright_rot[14];
        let local_z_slice = (single_band[0].water_z + OBS_WALL_SLICE_Z_EPS_M - z_off) / z_scale;
        let local_water_z = (single_band[0].water_z - z_off) / z_scale;
        let mut local_segs = vec![WaterWallSegment::default(); 256];
        let mut world_segs = vec![WaterWallSegment::default(); 256];
        let n_loc = extract_waterline_local_segments(
            &verts, 3, 16, &idx, local_z_slice, local_water_z, z_scale, &mut local_segs,
        ) as usize;
        assert!(n_loc > 0, "upright crossing mesh must produce local waterline segments");
        let n_wld = transform_waterline_local_segments(
            &local_segs[..n_loc], &upright_rot, local_z_slice, &single_band[0], &mut world_segs,
        ) as usize;
        assert_eq!(n_wld, n_loc);
        let _ = rasterize_waterline_segments(
            &world_segs[..n_wld], obs_ox, obs_oy, obs_span, grid, &mut loc_mask,
        );
        assert_eq!(
            loc_mask, ref_mask,
            "local upright segment extract + transform + rasterize must be bit-for-bit identical"
        );

        // Verify negative z_scale safely returns 0 from local extractor (caller uses world extractor).
        assert_eq!(
            extract_waterline_local_segments(&verts, 3, 16, &idx, 0.0, 0.0, -1.0, &mut local_segs),
            0
        );

        // Verify off-window segments are AABB-rejected cleanly with 0 stamped texels.
        let mut far_mask = vec![0u8; (grid * grid) as usize];
        let far_stamped = rasterize_waterline_segments(
            &world_segs[..n_wld], 200.0, 200.0, 16.0, grid, &mut far_mask,
        );
        assert_eq!(far_stamped, 0);
        assert!(far_mask.iter().all(|&b| b == 0));
    }

    #[test]
    fn buoyancy_resolve_ramp_clamp_and_spring() {
        // Precedence matrix: neither -> force -> inst -> model==0 -> zone==0 -> model -> zone -> creature -> 0.
        assert_eq!(buoyancy_resolve_strength_milli(false, false, false, 0, true, 1500, true, 1200, true, 800), 0);
        assert_eq!(buoyancy_resolve_strength_milli(false, false, true, 1250, true, 1500, true, 1200, true, 800), 0);
        assert_eq!(buoyancy_resolve_strength_milli(true, false, true, 0, true, 1500, false, 0, false, 0), 0);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, true, 1250, true, 0, true, 0, true, 0), 1250);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, true, 9999, false, 0, false, 0, false, 0), 2000);
        assert_eq!(buoyancy_resolve_strength_milli(true, false, false, 0, false, 0, false, 0, false, 0), 1000);
        assert_eq!(buoyancy_resolve_strength_milli(true, false, false, 0, true, 0, false, 0, false, 0), 0);
        assert_eq!(buoyancy_resolve_strength_milli(true, false, false, 0, true, 1400, false, 0, false, 0), 1400);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, false, 0, false, 0, false, 0, false, 0), 0);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, false, 0, false, 0, false, 0, true, 750), 750);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, false, 0, false, 0, true, 1500, true, 750), 1500);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, false, 0, false, 0, true, 1500, true, 0), 0);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, false, 0, false, 0, true, 0, true, 900), 0);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, false, 0, true, 1800, true, 0, true, 0), 1800);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, false, 0, true, 9999, false, 0, false, 0), 2000);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, false, 0, false, 0, true, 0, false, 0), 0);
        assert_eq!(buoyancy_resolve_strength_milli(false, true, false, 0, false, 0, false, 0, true, 0), 0);

        // Creature 75%..95% depth ramp (human 1800 mm -> 1350..1710 mm, halfling 1100 mm -> 825..1045 mm).
        assert_eq!(creature_buoyancy_ramp_milli(1350, 1800), 0);
        assert_eq!(creature_buoyancy_ramp_milli(1530, 1800), 500);
        assert_eq!(creature_buoyancy_ramp_milli(1710, 1800), 1000);
        assert_eq!(creature_buoyancy_ramp_milli(2500, 1800), 1000);
        assert_eq!(creature_buoyancy_ramp_milli(825, 1100), 0);
        assert_eq!(creature_buoyancy_ramp_milli(1045, 1100), 1000);

        // Ground-floor invariant.
        assert_eq!(clamp_creature_bob_mm(-350, 0), 0);
        assert_eq!(clamp_creature_bob_mm(300, 0), 300);
        assert_eq!(clamp_creature_bob_mm(-250, 400), -250);
        assert_eq!(clamp_creature_bob_mm(-600, 400), -400);
        assert_eq!(clamp_creature_bob_mm(3000, 0), BUOYANCY_MAX_BOB_MM);

        // Creature trough never pushes below ground; crest lifts smoothly; tilt stays 0.
        let mut c = BuoyancyStepOut::default();
        for _ in 0..60 {
            c = step_buoyancy_f32(c.bob_z, c.bob_vel_z, c.tilt_x, c.tilt_vel_x, c.tilt_y, c.tilt_vel_y,
                                  -0.4, 0.2, -0.2, 1.0, 1.0 / 60.0, true, 0.0);
            assert!(c.bob_z >= 0.0 && c.tilt_x == 0.0 && c.tilt_y == 0.0);
        }
        for _ in 0..120 {
            c = step_buoyancy_f32(c.bob_z, c.bob_vel_z, c.tilt_x, c.tilt_vel_x, c.tilt_y, c.tilt_vel_y,
                                  0.35, 0.2, -0.2, 1.0, 1.0 / 60.0, true, 0.0);
        }
        assert!((c.bob_z - 0.35).abs() < 0.02, "creature spring converges to crest: {}", c.bob_z);

        // Placeable tilts and converges to wave height, then settles cleanly to inactive when dry.
        let mut p = BuoyancyStepOut::default();
        for _ in 0..180 {
            p = step_buoyancy_f32(p.bob_z, p.bob_vel_z, p.tilt_x, p.tilt_vel_x, p.tilt_y, p.tilt_vel_y,
                                  0.25, 0.20, -0.15, 1.0, 1.0 / 60.0, false, 0.0);
        }
        assert!((p.bob_z - 0.25).abs() < 0.02 && p.tilt_x < -0.05 && p.tilt_y < -0.05 && p.active == 1);
        for _ in 0..400 {
            p = step_buoyancy_f32(p.bob_z, p.bob_vel_z, p.tilt_x, p.tilt_vel_x, p.tilt_y, p.tilt_vel_y,
                                  0.0, 0.0, 0.0, 0.0, 1.0 / 60.0, false, 0.0);
        }
        assert_eq!(p.active, 0);
    }

    #[test]
    fn placeables_2da_buoyancy_parser_handles_stock_quotes_and_overrides() {
        // Stock placeables.2da without CxBuoyancy returns 0 immediately.
        let stock = b"2DA V2.0\n\n    Label        ModelName\n0   Barrel       plc_barrel\n";
        let mut out = [BuoyancyTableEntry::default(); 16];
        assert_eq!(parse_placeables_2da_buoyancy(stock, &mut out), 0);

        // Full custom table: BOM, CRLF, DEFAULT line, quoted Label with spaces, rounding, clamping,
        // **** skipping, invalid cells, and duplicate ModelName ordering.
        let table = b"\xEF\xBB\xBF2DA V2.0\r\nDEFAULT: ****\r\n   label                   modelname       lowgore         cxbuoyancy\r\n0  \"D: Small Rowboat [TR]\" PLC_Rowboat01   PLC_Rowboat_LG  1.0\r\n1  \"D: Pier Piling\"        plc_pier01      PLC_PIER01      0\r\n2  \"D: Buoy\"               plc_buoy01      ****            .75\r\n3  \"D: Flotsam\"            plc_flot01      ****            1.2555\r\n4  \"D: Clamped\"            plc_clamp01     ****            5.0\r\n5  \"D: Default\"            plc_crate01     plc_crate_lg    ****\r\n6  \"D: Negative\"           plc_neg01       ****            -0.5\r\n7  \"D: Alpha\"              plc_bad01       ****            abc\r\n8  \"D: Trailing\"           plc_bad02       ****            1.0x\r\n9  \"D: ZeroDot\"            plc_zero02      ****            0.0\r\n10 \"D: Half\"               plc_half01      ****            +0.5\r\n11 \"D: Int\"                plc_int01       ****            1\r\n12 \"D: BlankAfterBoat\"     plc_rowboat01   ****            ****\r\n13 \"D: OverrideBoat\"       plc_rowboat01   plc_lg_too_long_123 0\r\n14 \"D: TooLongModelNameXX\" plc_name_over_sixteen_bytes **** 1.0\r\n";

        let count_only = parse_placeables_2da_buoyancy(table, &mut []);
        assert_eq!(count_only, 10);
        let filled = parse_placeables_2da_buoyancy(table, &mut out);
        assert_eq!(filled, count_only);

        fn name(e: &BuoyancyTableEntry) -> &[u8] {
            &e.model[..e.model_len as usize]
        }
        assert_eq!((name(&out[0]), out[0].strength_milli), (&b"plc_rowboat01"[..], 1000));
        assert_eq!((name(&out[1]), out[1].strength_milli), (&b"plc_rowboat_lg"[..], 1000));
        assert_eq!((name(&out[2]), out[2].strength_milli), (&b"plc_pier01"[..], 0));
        assert_eq!((name(&out[3]), out[3].strength_milli), (&b"plc_buoy01"[..], 750));
        assert_eq!((name(&out[4]), out[4].strength_milli), (&b"plc_flot01"[..], 1256));
        assert_eq!((name(&out[5]), out[5].strength_milli), (&b"plc_clamp01"[..], 2000));
        assert_eq!((name(&out[6]), out[6].strength_milli), (&b"plc_zero02"[..], 0));
        assert_eq!((name(&out[7]), out[7].strength_milli), (&b"plc_half01"[..], 500));
        assert_eq!((name(&out[8]), out[8].strength_milli), (&b"plc_int01"[..], 1000));
        // Duplicate **** row was skipped; explicit override 0 appears last so callers overwriting by key pick 0.
        assert_eq!((name(&out[9]), out[9].strength_milli), (&b"plc_rowboat01"[..], 0));
    }

    #[test]
    fn cx_water_2da_parse_label_and_claim_bodies() {
        assert_eq!(core::mem::size_of::<WaterZoneRow>(), 84);

        // Optional Viscosity / Thickness / Clarity / Texture columns: clamped, flagged only where a cell holds a number.
        let matter = b"2DA V2.0\n\n  Area X Y Viscosity Thickness Clarity Texture\n0 ar_gore 1 1 0.9 4 0.001 3\n1 ar_gore 9 9 **** **** 0.4 ****\n";
        let mut mrows = [WaterZoneRow::default(); 2];
        assert_eq!(parse_cx_water_2da(matter, &mut mrows), 2);
        let all = WATER_ROW_HAS_VISC | WATER_ROW_HAS_THICK | WATER_ROW_HAS_CLARITY | WATER_ROW_HAS_TEXTURE;
        assert_eq!(mrows[0].flags & all, all);
        assert_eq!((mrows[0].texture, mrows[1].texture), (1.0, 0.0));
        assert_eq!((mrows[0].viscosity, mrows[0].thickness, mrows[0].clarity), (0.9, 1.0, FLUID_MATTER_CLARITY_MIN));
        assert_eq!(mrows[1].flags & all, WATER_ROW_HAS_CLARITY);
        assert_eq!((mrows[1].viscosity, mrows[1].thickness, mrows[1].clarity), (0.0, 0.0, 0.4));
        assert_eq!(core::mem::size_of::<WaterBodyBox>(), 24);

        let table = b"\xEF\xBB\xBF2DA V2.0\r\nDEFAULT: ****\r\n   Area      X      Y      Z      Radius  Mode    FlowDeg  Speed  Turbulence  Foam  Buoyancy\r\n0  AR_Harbor 10.0   5.0    0.0    0       river   90       2.5    0.4         1.2   0.8\r\n1  AR_Harbor 28.0   5.0    0.0    4.0     calm    ****     0      ****        ****  0\r\n2  AR_Harbor 10.0   5.0    5.0    ****    ocean   ****     ****   ****        ****  1.5\r\n3  AR_Harbor 50.0   5.0    0.0    0       optout  ****     ****   ****        ****  ****\r\n4  AR_Bad    nan    1.0    0.0    0       calm    0        0      0           0     0\r\n5  ar_harbor 10.0   5.0    0.0    0       2       180      9.5    3.0         -1.0  ****\r\n";

        let count_only = parse_cx_water_2da(table, &mut []);
        assert_eq!(count_only, 5);
        let mut rows = [WaterZoneRow::default(); 8];
        let written = parse_cx_water_2da(table, &mut rows);
        assert_eq!(written, 5);
        assert_eq!(&rows[0].area[..rows[0].area_len as usize], b"ar_harbor");
        assert_eq!(rows[0].row_index, 0);
        assert_eq!(rows[0].mode, FLOW_MODE_RIVER as i32);
        assert_eq!(rows[0].buoyancy_milli, 800);
        assert_ne!(rows[0].flags & WATER_ROW_HAS_SPEED, 0);
        assert_eq!(
            rows[0].flags & (WATER_ROW_HAS_Z | WATER_ROW_HAS_MODE | WATER_ROW_HAS_FLOW | WATER_ROW_HAS_TURB | WATER_ROW_HAS_FOAM | WATER_ROW_HAS_BUOY | WATER_ROW_HAS_SPEED),
            WATER_ROW_HAS_Z | WATER_ROW_HAS_MODE | WATER_ROW_HAS_FLOW | WATER_ROW_HAS_TURB | WATER_ROW_HAS_FOAM | WATER_ROW_HAS_BUOY | WATER_ROW_HAS_SPEED
        );
        assert_eq!(rows[1].mode, FLOW_MODE_CALM as i32);
        assert_eq!(rows[1].flags & WATER_ROW_HAS_FLOW, 0);
        assert_ne!(rows[1].flags & WATER_ROW_HAS_SPEED, 0);
        assert_eq!(rows[1].radius, 4.0);
        assert_eq!(rows[1].buoyancy_milli, 0);
        assert_eq!(rows[2].mode, FLOW_MODE_OCEAN as i32);
        assert_eq!(rows[2].flags & (WATER_ROW_HAS_FLOW | WATER_ROW_HAS_SPEED), 0);
        assert_eq!(rows[2].speed, 0.0);
        assert_eq!(rows[2].z, 5.0);
        assert_eq!(rows[3].mode, WATER_MODE_OPTOUT);
        assert_eq!(rows[4].row_index, 5);
        assert_eq!(rows[4].speed, 8.0);
        assert_eq!(rows[4].turbulence, 2.0);
        assert_eq!(rows[4].foam, 0.0);

        // Two touching tiles at Z=0, a third slightly detached at x=20..30 Z=0 (separate body or split by radius),
        // one stacked upper pond at Z=5 over tile 0, and one far opt-out pond at x=48..55 Z=0.
        let boxes = [
            WaterBodyBox { min_x: 0.0,  max_x: 10.0, min_y: 0.0, max_y: 10.0, water_z: 0.0, _pad: 0 },
            WaterBodyBox { min_x: 10.1, max_x: 20.0, min_y: 0.0, max_y: 10.0, water_z: 0.2, _pad: 0 },
            WaterBodyBox { min_x: 20.2, max_x: 30.0, min_y: 0.0, max_y: 10.0, water_z: 0.0, _pad: 0 },
            WaterBodyBox { min_x: 0.0,  max_x: 10.0, min_y: 0.0, max_y: 10.0, water_z: 5.0, _pad: 0 },
            WaterBodyBox { min_x: 48.0, max_x: 55.0, min_y: 0.0, max_y: 10.0, water_z: 0.0, _pad: 0 },
        ];
        let mut body_ids = [0u32; 5];
        let body_count = label_water_bodies(&boxes, &mut body_ids);
        assert_eq!(body_count, 3);
        assert_eq!(body_ids[0], body_ids[1]);
        assert_eq!(body_ids[1], body_ids[2]);
        assert_ne!(body_ids[0], body_ids[3]);
        assert_ne!(body_ids[0], body_ids[4]);

        let mut claimed = [0i32; 5];
        claim_water_boxes(&boxes, &body_ids, &rows[..5], &mut claimed);
        // Row 5 (idx 4) overwrote whole lower body (0,1,2), except row 1 (radius 4 at x=28) ran earlier so row 4 wins!
        assert_eq!(claimed[0], 4);
        assert_eq!(claimed[1], 4);
        assert_eq!(claimed[2], 4);
        assert_eq!(claimed[3], 2);
        assert_eq!(claimed[4], 3);

        // With row 1 placed after row 0 (and without row 4), Radius=4 splits box 2 locally.
        claim_water_boxes(&boxes, &body_ids, &rows[..4], &mut claimed);
        assert_eq!(claimed[0], 0);
        assert_eq!(claimed[1], 0);
        assert_eq!(claimed[2], 1);
        assert_eq!(claimed[3], 2);
        assert_eq!(claimed[4], 3);
    }

    #[test]
    fn large_single_water_quad_subdivides_past_depth_13() {
        // 320m x 320m unsubdivided quad (2 triangles, hypotenuse ~452.55m).
        // Depth 16 yields 2 * 2^16 = 131_072 tris (393_216 verts), fitting under 1_048_576 verts
        // with max edge <= 2.0m (old depth 13 cap left 5.0m edges).
        let quad_verts: [f32; 32] = [
            0.0,   0.0,   0.0,  0.0, 0.0, 1.0,  0.0, 0.0,
            320.0, 0.0,   0.0,  0.0, 0.0, 1.0,  1.0, 0.0,
            320.0, 320.0, 0.0,  0.0, 0.0, 1.0,  1.0, 1.0,
            0.0,   320.0, 0.0,  0.0, 0.0, 1.0,  0.0, 1.0,
        ];
        let quad_idx: [u16; 6] = [0, 1, 2, 0, 2, 3];

        let expected = count_subdiv_water_verts(&quad_verts, 8, 4, &quad_idx, 1.0, 0.5);
        assert_eq!(expected, 393_216);
        assert!(expected <= 1_048_576);

        let mut out = alloc::vec![SubdivWaterVert::default(); expected as usize];
        let written = subdivide_water_triangles(&quad_verts, 8, 4, &quad_idx, 1.0, 0.5, 42.0, &mut out);
        assert_eq!(written, expected as usize);

        let mut max_edge_sq: f32 = 0.0;
        for tri in out.chunks_exact(3) {
            let (a, b, c) = (tri[0], tri[1], tri[2]);
            let e0 = (b.px - a.px) * (b.px - a.px) + (b.py - a.py) * (b.py - a.py) + (b.pz - a.pz) * (b.pz - a.pz);
            let e1 = (c.px - b.px) * (c.px - b.px) + (c.py - b.py) * (c.py - b.py) + (c.pz - b.pz) * (c.pz - b.pz);
            let e2 = (a.px - c.px) * (a.px - c.px) + (a.py - c.py) * (a.py - c.py) + (a.pz - c.pz) * (a.pz - c.pz);
            max_edge_sq = max_edge_sq.max(e0).max(e1).max(e2);
        }
        assert!(max_edge_sq <= 2.0 * 2.0, "expected max edge <= 2.0m, got sqrt({max_edge_sq})");
    }
}
