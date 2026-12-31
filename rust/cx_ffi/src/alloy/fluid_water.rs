//! C ABI exports for the Verus-verified fluid water simulation controller, FFT wind state,
//! and crack-free water mesh subdivider (`cx_core::fluid_water`, `managed/Framework/RustHost.FluidWater.cs`).
//!
//! All struct outputs are returned via caller-owned out-pointers for Win64 ABI compliance, and
//! every pointer/slice boundary validates nullness, alignment, and length bounds for Miri safety.

use alloc::boxed::Box;
use core::mem::size_of;

use cx_core::alloy::sims::body_drips::drip_spot;
use cx_core::alloy::sims::fluid_water::{
    BuoyancyStepOut, BuoyancyTableEntry, FluidBlockRaw, FluidFlowParamsRaw, FluidFrameSummary,
    FluidWaterCore, MAX_CELL_COORD, MAX_MOVERS, MAX_SUBSTEPS_CAP, MAX_UBO_BLOCK_BYTES,
    MAX_WATERFALLS, OBS_WALL_SLICE_RES, QualitySpec, SubdivWaterVert, WaterBodyBox,
    WaterSliceBand, WaterWallSegment, WaterZoneRow, WetObjectStepOut,
    buoyancy_resolve_strength_milli, camera_submerge_frac_milli, camera_underwater_active,
    claim_water_boxes, clamp_creature_bob_mm, count_subdiv_water_verts,
    count_subdiv_waterfall_verts, creature_buoyancy_ramp_milli, extract_waterline_local_segments,
    extract_waterline_world_segments, fluid_flow_solver_iters, fluid_ns_clipmap_shift,
    fluid_ns_sor_sweeps, fluid_openness_diff_sweeps, label_water_bodies, pack_fluid_flow_params,
    pack_fluid_matter_params,
    pack_wet_ext2_y_f32, parse_buoyancy_cell_milli, parse_cx_water_2da,
    parse_placeables_2da_buoyancy, quality_spec, rasterize_waterline_segments,
    rasterize_waterline_slice_mesh, step_buoyancy_f32, step_camera_lens_wet, step_wet_object_f32,
    subdiv_next_edge_mm, subdiv_stride_valid, subdivide_water_triangles,
    subdivide_waterfall_triangles, transform_waterline_local_segments, ubo_slice_offset,
    ubo_slice_stride, underwater_audio_muffle_milli, wall_slice_mask_ready,
    wall_slice_stride_valid, water_mesh_upright_only,
};
use cx_core::alloy::sims::waterfall::{
    WaterBoxInput, WaterfallCandInput, WaterfallCandMatch, WaterfallLineRaw,
    classify_waterfall_name, detect_waterfalls, sample_waterfall_spray, waterfall_drop_speed,
};

#[inline]
pub(super) unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

#[inline]
pub(super) unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_new() -> *mut FluidWaterCore {
    Box::into_raw(Box::new(FluidWaterCore::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_free(ptr: *mut FluidWaterCore) {
    if !ptr.is_null() && ptr.is_aligned() {
        unsafe { drop(Box::from_raw(ptr)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_reset(ptr: *mut FluidWaterCore) {
    if !ptr.is_null() && ptr.is_aligned() {
        unsafe { (*ptr).reset() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_quality_spec(tier: u8, out: *mut QualitySpec) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { *out = quality_spec(tier) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_ubo_stride(block_bytes: usize) -> usize {
    if block_bytes > MAX_UBO_BLOCK_BYTES {
        return 0;
    }
    ubo_slice_stride(block_bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_ubo_offset(slice_idx: u32, block_bytes: usize) -> usize {
    if slice_idx > MAX_SUBSTEPS_CAP || block_bytes > MAX_UBO_BLOCK_BYTES {
        return 0;
    }
    ubo_slice_offset(slice_idx, block_bytes)
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_frame(
    ptr: *mut FluidWaterCore,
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
    out_summary: *mut FluidFrameSummary,
) -> u8 {
    if ptr.is_null() || !ptr.is_aligned() || out_summary.is_null() || !out_summary.is_aligned() {
        return 0;
    }
    let core = unsafe { &mut *ptr };
    let summary = core.advance_frame(
        scene_id,
        frame_seq,
        quality_tier,
        focus_x,
        focus_y,
        focus_z,
        wind_x,
        wind_y,
        rain_rate,
        dt,
    );
    unsafe { *out_summary = summary };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_set_movers(
    ptr: *mut FluidWaterCore,
    pos: *const [f32; 4],
    vel: *const [f32; 4],
    count: u32,
) {
    if ptr.is_null() || !ptr.is_aligned() {
        return;
    }
    let core = unsafe { &mut *ptr };
    if count == 0 {
        core.clear_movers();
        return;
    }
    let n = (count as usize).min(MAX_MOVERS);
    let Some(pos_slice) = (unsafe { slice_from_raw(pos, n) }) else {
        return;
    };
    let Some(vel_slice) = (unsafe { slice_from_raw(vel, n) }) else {
        return;
    };
    core.set_movers(pos_slice, vel_slice);
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_pack_block(
    ptr: *mut FluidWaterCore,
    substep_idx: u32,
    consume_reset: u8,
    splashes_on: u8,
    clarity: f32,
    caustics: f32,
    foam: f32,
    splash_strength: f32,
    out_block: *mut FluidBlockRaw,
) -> u8 {
    if ptr.is_null() || !ptr.is_aligned() || out_block.is_null() || !out_block.is_aligned() {
        return 0;
    }
    let core = unsafe { &mut *ptr };
    let block = core.pack_block(
        substep_idx,
        consume_reset != 0,
        splashes_on != 0,
        clarity,
        caustics,
        foam,
        splash_strength,
    );
    unsafe { *out_block = block };
    1
}

/// The block for a frame that shifts no clipmap: the origin the GPU clipmaps hold and a zero shift.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_pack_block_held(
    ptr: *mut FluidWaterCore,
    splashes_on: u8,
    clarity: f32,
    caustics: f32,
    foam: f32,
    splash_strength: f32,
    out_block: *mut FluidBlockRaw,
) -> u8 {
    if ptr.is_null() || !ptr.is_aligned() || out_block.is_null() || !out_block.is_aligned() {
        return 0;
    }
    let core = unsafe { &mut *ptr };
    let block = core.pack_block_held(splashes_on != 0, clarity, caustics, foam, splash_strength);
    unsafe { *out_block = block };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_take_fft_init_dirty(core: *mut FluidWaterCore) -> u8 {
    if core.is_null() || !core.is_aligned() {
        return 0;
    }
    u8::from(unsafe { (*core).take_fft_init_dirty() })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_mark_fft_init_dirty(core: *mut FluidWaterCore) {
    if !core.is_null() && core.is_aligned() {
        unsafe { (*core).mark_fft_init_dirty() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_set_fft_ready(core: *mut FluidWaterCore, ready: u8) {
    if !core.is_null() && core.is_aligned() {
        unsafe { (*core).set_fft_ready(ready != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_set_water_z(core: *mut FluidWaterCore, water_z: f32) {
    if !core.is_null() && core.is_aligned() {
        unsafe { (*core).set_water_z(water_z) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_set_wave_scale(
    core: *mut FluidWaterCore,
    wave_scale: f32,
) {
    if !core.is_null() && core.is_aligned() {
        unsafe { (*core).set_wave_scale(wave_scale) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_take_obs_dirty(core: *mut FluidWaterCore) -> u8 {
    if core.is_null() || !core.is_aligned() {
        return 0;
    }
    u8::from(unsafe { (*core).take_obs_dirty() })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_mark_obs_dirty(core: *mut FluidWaterCore) {
    if !core.is_null() && core.is_aligned() {
        unsafe { (*core).mark_obs_dirty() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_set_obs_ready(core: *mut FluidWaterCore, ready: u8) {
    if !core.is_null() && core.is_aligned() {
        unsafe { (*core).set_obs_ready(ready != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_subdiv_count(
    verts: *const f32,
    vert_stride_floats: u32,
    vert_count: u32,
    indices: *const u16,
    index_count: u32,
    world_scale: f32,
    max_edge_m: f32,
) -> u32 {
    if !subdiv_stride_valid(vert_stride_floats) || vert_count == 0 || index_count < 3 {
        return 0;
    }
    let Some(total_floats) = (vert_count as usize).checked_mul(vert_stride_floats as usize) else {
        return 0;
    };
    let Some(verts_slice) = (unsafe { slice_from_raw(verts, total_floats) }) else {
        return 0;
    };
    let Some(idx_slice) = (unsafe { slice_from_raw(indices, index_count as usize) }) else {
        return 0;
    };

    count_subdiv_water_verts(
        verts_slice,
        vert_stride_floats as usize,
        vert_count as usize,
        idx_slice,
        world_scale,
        max_edge_m,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_subdiv_next_edge_mm(
    cur_edge_mm: u32,
    exact_verts: u32,
    max_verts: u32,
) -> u32 {
    subdiv_next_edge_mm(cur_edge_mm, exact_verts, max_verts)
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_subdivide(
    verts: *const f32,
    vert_stride_floats: u32,
    vert_count: u32,
    indices: *const u16,
    index_count: u32,
    world_scale: f32,
    max_edge_m: f32,
    draw_slot: f32,
    out_verts: *mut SubdivWaterVert,
    out_cap_verts: u32,
) -> u32 {
    if !subdiv_stride_valid(vert_stride_floats)
        || vert_count == 0
        || index_count < 3
        || out_cap_verts < 3
    {
        return 0;
    }
    let Some(total_floats) = (vert_count as usize).checked_mul(vert_stride_floats as usize) else {
        return 0;
    };
    let Some(verts_slice) = (unsafe { slice_from_raw(verts, total_floats) }) else {
        return 0;
    };
    let Some(idx_slice) = (unsafe { slice_from_raw(indices, index_count as usize) }) else {
        return 0;
    };
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_verts, out_cap_verts as usize) })
    else {
        return 0;
    };

    subdivide_water_triangles(
        verts_slice,
        vert_stride_floats as usize,
        vert_count as usize,
        idx_slice,
        world_scale,
        max_edge_m,
        draw_slot,
        out_slice,
    ) as u32
}

/// Advance one object's submersion wetness, high-water mark, shader quantization, and drip rate.
/// Returns `1` on success, `0` when `out` is null or misaligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_step_wetness(
    prev_level_ms: u32,
    prev_line_rel_mm: u32,
    dt_sec: f32,
    in_water: u8,
    submersion_m: f32,
    base_z_m: f32,
    out: *mut WetObjectStepOut,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = step_wet_object_f32(
        prev_level_ms,
        prev_line_rel_mm,
        dt_sec,
        in_water != 0,
        submersion_m,
        base_z_m,
    );
    unsafe { out.write(res) };
    1
}

/// Pack `d.ext2.y` bits preserving `base_low4` (`CxOrm` / `CxFootprints`) with 6-bit wetness
/// and 14-bit world waterline Z inside IEEE-754 `f32` exact integer range (`< 2^24`).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_pack_wet_ext2y(
    base_low4: u32,
    level_ms: u32,
    wet_top_z_m: f32,
) -> u32 {
    pack_wet_ext2_y_f32(base_low4, level_ms, wet_top_z_m)
}

/// The part drop `nth` of `frame` leaves body `who` from, whose `n` parts are `sizes` large, and into `along` how far
/// along that part's vertices. Returns `-1` for a body of no size and for a bad pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_drip_spot(
    sizes: *const f32,
    n: usize,
    who: u32,
    frame: u32,
    nth: u32,
    along: *mut f32,
) -> i32 {
    if along.is_null() || !along.is_aligned() {
        return -1;
    }
    let Some(sizes) = (unsafe { slice_from_raw(sizes, n) }) else { return -1 };
    let Some((part, at)) = drip_spot(sizes, who, frame, nth) else { return -1 };
    unsafe { along.write(at) };
    i32::try_from(part).unwrap_or(-1)
}

/// Compute camera lens submersion fraction in `[0..=1000]` milli-units across the near-plane + wave band.
#[unsafe(no_mangle)]
pub extern "C" fn cx_fluid_camera_submerge_frac_milli(
    cam_z_mm: i32,
    water_z_mm: i32,
    near_half_h_mm: i32,
    wave_amp_mm: i32,
) -> u32 {
    camera_submerge_frac_milli(cam_z_mm, water_z_mm, near_half_h_mm, wave_amp_mm)
}

/// Advance the emerging wet-lens droplet runoff timer (`0..=4500` ms) from lens submersion and delta time.
#[unsafe(no_mangle)]
pub extern "C" fn cx_fluid_step_camera_lens_wet(
    prev_ms: u32,
    submerged_frac_milli: u32,
    dt_ms: u32,
) -> u32 {
    step_camera_lens_wet(prev_ms, submerged_frac_milli, dt_ms)
}

/// Return `1` iff underwater / split-lens / wet-lens camera post-processing should run this frame.
#[unsafe(no_mangle)]
pub extern "C" fn cx_fluid_camera_underwater_active(
    over_water: u8,
    cam_z_mm: i32,
    water_z_mm: i32,
    near_half_h_mm: i32,
    wave_amp_mm: i32,
    lens_wet_ms: u32,
) -> u8 {
    u8::from(camera_underwater_active(
        over_water != 0,
        cam_z_mm,
        water_z_mm,
        near_half_h_mm,
        wave_amp_mm,
        lens_wet_ms,
    ))
}

/// Map camera submersion fraction (`0..=1000` milli) to underwater audio muffle (`0..=1000` milli).
#[unsafe(no_mangle)]
pub extern "C" fn cx_fluid_underwater_audio_muffle_milli(submerge_frac_milli: u32) -> u32 {
    underwater_audio_muffle_milli(submerge_frac_milli)
}

/// Verified even Jacobi iteration count for the 2D Laplace channel-flow solver.
#[unsafe(no_mangle)]
pub extern "C" fn cx_fluid_flow_solver_iters(grid_size: u32) -> u32 {
    fluid_flow_solver_iters(grid_size)
}

/// Verified full Red+Black SOR sweep count for wet-only wave diffraction openness smoothing.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_openness_diff_sweeps(grid_size: u32) -> u32 {
    fluid_openness_diff_sweeps(grid_size)
}

/// Verified Red-Black SOR sweep count for the live 128x128 2D incompressible Navier-Stokes solver.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_ns_sor_sweeps(tier: u8) -> u32 {
    fluid_ns_sor_sweeps(tier)
}

/// Convert a ripple clipmap integer shift into the exact corresponding shift on the 256x256 NS grid.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_ns_clipmap_shift(sim_shift: i32, sim_grid_size: u32) -> i32 {
    if sim_grid_size != 128 && sim_grid_size != 256 && sim_grid_size != 512 {
        return 0;
    }
    let clamped = sim_shift.clamp(-MAX_CELL_COORD, MAX_CELL_COORD);
    fluid_ns_clipmap_shift(clamped, sim_grid_size)
}

/// Record whether the live 128x128 2D incompressible Navier-Stokes velocity field is ready.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_set_ns_ready(ptr: *mut FluidWaterCore, ready: u8) {
    if !ptr.is_null() && ptr.is_aligned() {
        unsafe { (*ptr).set_ns_ready(ready != 0) };
    }
}

/// Resolve effective buoyancy strength in `[0..=2000]` milli-units from class,
/// per-instance `CxBuoyancy`, `placeables.2da` model override, and `cx_water.2da` zone default.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_buoyancy_resolve_strength_milli(
    is_creature: u8,
    is_placeable: u8,
    has_force: u8,
    force_milli: u32,
    has_inst: u8,
    inst_milli: u32,
    has_model: u8,
    model_milli: u32,
    has_zone: u8,
    zone_milli: u32,
) -> u32 {
    buoyancy_resolve_strength_milli(
        is_creature != 0,
        is_placeable != 0,
        has_force != 0,
        force_milli,
        has_inst != 0,
        inst_milli,
        has_model != 0,
        model_milli,
        has_zone != 0,
        zone_milli,
    )
}

/// Parse one ASCII `CxBuoyancy` value into clamped milli-units (`[0..=2000]`).
/// Returns `1` on valid input, `0` otherwise (empty, `****`, negative, malformed, or bad pointers).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_parse_buoyancy_cell_milli(
    bytes: *const u8,
    len: u32,
    out_milli: *mut u32,
) -> u8 {
    if bytes.is_null() || len == 0 || out_milli.is_null() || !out_milli.is_aligned() {
        return 0;
    }
    let Some(data) = (unsafe { slice_from_raw(bytes, len as usize) }) else {
        return 0;
    };
    match parse_buoyancy_cell_milli(data) {
        Some(v) => {
            unsafe { out_milli.write(v) };
            1
        }
        None => 0,
    }
}

/// Extract `(ModelName, CxBuoyancy)` and optional `(LowGore, CxBuoyancy)` entries from
/// `placeables.2da` bytes into `out_entries`. Passing null `out_entries` or `out_cap == 0`
/// returns the required entry count without writing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_parse_placeables_2da(
    bytes: *const u8,
    len: u32,
    out_entries: *mut BuoyancyTableEntry,
    out_cap: u32,
) -> u32 {
    if bytes.is_null() || len == 0 {
        return 0;
    }
    let Some(data) = (unsafe { slice_from_raw(bytes, len as usize) }) else {
        return 0;
    };
    if !out_entries.is_null() && !out_entries.is_aligned() {
        return 0;
    }
    if out_entries.is_null() || out_cap == 0 {
        return parse_placeables_2da_buoyancy(data, &mut []);
    }
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_entries, out_cap as usize) }) else {
        return 0;
    };
    parse_placeables_2da_buoyancy(data, out_slice)
}

/// Extract per-body / per-zone override rows from `cx_water.2da` bytes into `out_rows`.
/// Passing null `out_rows` or `out_cap == 0` returns the required row count without writing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_parse_cx_water_2da(
    bytes: *const u8,
    len: u32,
    out_rows: *mut WaterZoneRow,
    out_cap: u32,
) -> u32 {
    if bytes.is_null() || len == 0 {
        return 0;
    }
    let Some(data) = (unsafe { slice_from_raw(bytes, len as usize) }) else {
        return 0;
    };
    if !out_rows.is_null() && !out_rows.is_aligned() {
        return 0;
    }
    if out_rows.is_null() || out_cap == 0 {
        return parse_cx_water_2da(data, &mut []);
    }
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_rows, out_cap as usize) }) else {
        return 0;
    };
    parse_cx_water_2da(data, out_slice)
}

/// Label connected water bodies in-place from horizontal water boxes. Returns dense body count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_label_water_bodies(
    boxes: *const WaterBodyBox,
    count: u32,
    out_body_ids: *mut u32,
    out_cap: u32,
) -> u32 {
    if count == 0 || out_cap == 0 {
        return 0;
    }
    let Some(box_slice) = (unsafe { slice_from_raw(boxes, count as usize) }) else {
        return 0;
    };
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_body_ids, out_cap as usize) }) else {
        return 0;
    };
    label_water_bodies(box_slice, out_slice)
}

/// Claim water boxes for an area's `cx_water.2da` rows (later rows win). Writes winning row index
/// into `out_row_idx` (or `-1` if unclaimed).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_claim_water_boxes(
    boxes: *const WaterBodyBox,
    body_ids: *const u32,
    box_count: u32,
    rows: *const WaterZoneRow,
    row_count: u32,
    out_row_idx: *mut i32,
    out_cap: u32,
) {
    if box_count == 0 || out_cap == 0 {
        return;
    }
    let Some(box_slice) = (unsafe { slice_from_raw(boxes, box_count as usize) }) else {
        return;
    };
    let Some(bid_slice) = (unsafe { slice_from_raw(body_ids, box_count as usize) }) else {
        return;
    };
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_row_idx, out_cap as usize) }) else {
        return;
    };
    let row_slice = if row_count == 0 || rows.is_null() {
        &[]
    } else {
        let Some(rs) = (unsafe { slice_from_raw(rows, row_count as usize) }) else {
            return;
        };
        rs
    };
    claim_water_boxes(box_slice, bid_slice, row_slice, out_slice);
}

/// Linearly ramp creature buoyancy from `0` at `<= 75%` standing height to `1000` at `>= 95%`.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_creature_buoyancy_ramp_milli(
    submersion_mm: i32,
    height_mm: u32,
) -> u32 {
    creature_buoyancy_ramp_milli(submersion_mm, height_mm)
}

/// Clamp a creature's wave bob offset above `-ground_clearance_mm` and below `1500 mm`.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_clamp_creature_bob_mm(
    raw_bob_mm: i32,
    ground_clearance_mm: u32,
) -> i32 {
    clamp_creature_bob_mm(raw_bob_mm, ground_clearance_mm)
}

/// Advance one creature or placeable's critically damped wave buoyancy spring-damper.
/// Returns `1` on success, `0` when `out` is null or misaligned.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_step_buoyancy(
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
    is_creature: u8,
    ground_clearance_m: f32,
    out: *mut BuoyancyStepOut,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = step_buoyancy_f32(
        prev_bob_z,
        prev_bob_vel_z,
        prev_tilt_x,
        prev_tilt_vel_x,
        prev_tilt_y,
        prev_tilt_vel_y,
        wave_z,
        slope_x,
        slope_y,
        eff_weight,
        dt_sec,
        is_creature != 0,
        ground_clearance_m,
    );
    unsafe { out.write(res) };
    1
}

/// Sanitize and pack MTR `cx_fluid_*` parameters into shader-ready `uFlFlow` and `uFlFlowTune`.
/// Returns `1` on success, `0` when `out` is null or misaligned.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cx_fluid_pack_flow_params(
    dx: f32,
    dy: f32,
    speed: f32,
    has_speed: u8,
    space_raw: i32,
    mode_raw: i32,
    turbulence: f32,
    has_turbulence: u8,
    foam_mult: f32,
    has_foam: u8,
    has_flowmap: u8,
    out: *mut FluidFlowParamsRaw,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = pack_fluid_flow_params(
        dx,
        dy,
        speed,
        has_speed != 0,
        space_raw,
        mode_raw,
        turbulence,
        has_turbulence != 0,
        foam_mult,
        has_foam != 0,
        has_flowmap != 0,
    );
    unsafe { out.write(res) };
    1
}

/// Sanitize and pack MTR `cx_fluid_viscosity` / `cx_fluid_thickness` / `cx_fluid_clarity` /
/// `cx_fluid_texture` into the shader-ready `uFlMatter`. Returns `1` on success, `0` when `out` is null or misaligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cx_fluid_pack_matter_params(
    viscosity: f32,
    has_viscosity: u8,
    thickness: f32,
    has_thickness: u8,
    clarity: f32,
    has_clarity: u8,
    texture: f32,
    has_texture: u8,
    out: *mut [f32; 4],
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let res = pack_fluid_matter_params(
        viscosity,
        has_viscosity != 0,
        thickness,
        has_thickness != 0,
        clarity,
        has_clarity != 0,
        texture,
        has_texture != 0,
    );
    unsafe { out.write(res) };
    1
}

/// Slice one solid world mesh against active water elevation bands (`Z = water_z + 0.02 m`)
/// and supercover-rasterize exact 3D waterline wall contours into `out_mask` (`grid_res x grid_res`).
/// Returns the number of newly heightened texels written, or `0` on invalid pointers/dimensions.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_slice_mesh(
    verts: *const f32,
    vert_stride_floats: u32,
    vert_count: u32,
    indices: *const u16,
    index_count: u32,
    model_4x4: *const f32,
    bands: *const WaterSliceBand,
    band_count: u32,
    obs_ox: f32,
    obs_oy: f32,
    obs_span: f32,
    grid_res: u32,
    out_mask: *mut u8,
    out_mask_len: u32,
) -> u32 {
    if !wall_slice_stride_valid(vert_stride_floats)
        || vert_count == 0
        || index_count < 3
        || band_count == 0
        || grid_res == 0
        || grid_res > OBS_WALL_SLICE_RES
    {
        return 0;
    }
    let Some(total_floats) = (vert_count as usize).checked_mul(vert_stride_floats as usize) else {
        return 0;
    };
    let Some(need_cells) = (grid_res as usize).checked_mul(grid_res as usize) else {
        return 0;
    };
    if (out_mask_len as usize) < need_cells {
        return 0;
    }
    let Some(verts_slice) = (unsafe { slice_from_raw(verts, total_floats) }) else {
        return 0;
    };
    let Some(idx_slice) = (unsafe { slice_from_raw(indices, index_count as usize) }) else {
        return 0;
    };
    let Some(model_slice) = (unsafe { slice_from_raw(model_4x4, 16) }) else {
        return 0;
    };
    let Some(band_slice) = (unsafe { slice_from_raw(bands, band_count as usize) }) else {
        return 0;
    };
    let Some(mask_slice) = (unsafe { slice_from_raw_mut(out_mask, out_mask_len as usize) }) else {
        return 0;
    };

    let mut model = [0.0f32; 16];
    model.copy_from_slice(model_slice);

    rasterize_waterline_slice_mesh(
        verts_slice,
        vert_stride_floats as usize,
        vert_count as usize,
        idx_slice,
        &model,
        band_slice,
        obs_ox,
        obs_oy,
        obs_span,
        grid_res,
        mask_slice,
    )
}

/// Extract 2D mesh-local waterline contour segments for an upright solid mesh (`m10 > 0`) at `local_z_slice`.
/// Returns the number of segments written to `out_segs`, or `0` on invalid pointers/dimensions.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_extract_local_segments(
    verts: *const f32,
    vert_stride_floats: u32,
    vert_count: u32,
    indices: *const u16,
    index_count: u32,
    local_z_slice: f32,
    local_water_z: f32,
    z_scale: f32,
    out_segs: *mut WaterWallSegment,
    out_cap: u32,
) -> u32 {
    if !wall_slice_stride_valid(vert_stride_floats)
        || vert_count == 0
        || index_count < 3
        || out_cap == 0
    {
        return 0;
    }
    let Some(total_floats) = (vert_count as usize).checked_mul(vert_stride_floats as usize) else {
        return 0;
    };
    let Some(verts_slice) = (unsafe { slice_from_raw(verts, total_floats) }) else {
        return 0;
    };
    let Some(idx_slice) = (unsafe { slice_from_raw(indices, index_count as usize) }) else {
        return 0;
    };
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_segs, out_cap as usize) }) else {
        return 0;
    };
    extract_waterline_local_segments(
        verts_slice,
        vert_stride_floats as usize,
        vert_count as usize,
        idx_slice,
        local_z_slice,
        local_water_z,
        z_scale,
        out_slice,
    )
}

/// Transform cached 2D mesh-local waterline segments into world XY and clip to `band` padded bounds.
/// Returns the number of world segments written to `out_world_segs`, or `0` on invalid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_transform_local_segments(
    local_segs: *const WaterWallSegment,
    local_count: u32,
    model_4x4: *const f32,
    local_z_slice: f32,
    band: *const WaterSliceBand,
    out_world_segs: *mut WaterWallSegment,
    out_cap: u32,
) -> u32 {
    if local_count == 0 || out_cap == 0 || band.is_null() || !band.is_aligned() {
        return 0;
    }
    let Some(local_slice) = (unsafe { slice_from_raw(local_segs, local_count as usize) }) else {
        return 0;
    };
    let Some(model_slice) = (unsafe { slice_from_raw(model_4x4, 16) }) else {
        return 0;
    };
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_world_segs, out_cap as usize) }) else {
        return 0;
    };
    let mut model = [0.0f32; 16];
    model.copy_from_slice(model_slice);
    let band_ref = unsafe { &*band };
    transform_waterline_local_segments(local_slice, &model, local_z_slice, band_ref, out_slice)
}

/// Extract area-wide 2D world-space waterline contour segments for any solid mesh against `bands`.
/// Returns the number of segments written to `out_segs`, or `0` on invalid pointers/dimensions.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_extract_world_segments(
    verts: *const f32,
    vert_stride_floats: u32,
    vert_count: u32,
    indices: *const u16,
    index_count: u32,
    model_4x4: *const f32,
    bands: *const WaterSliceBand,
    band_count: u32,
    out_segs: *mut WaterWallSegment,
    out_cap: u32,
) -> u32 {
    if !wall_slice_stride_valid(vert_stride_floats)
        || vert_count == 0
        || index_count < 3
        || band_count == 0
        || out_cap == 0
    {
        return 0;
    }
    let Some(total_floats) = (vert_count as usize).checked_mul(vert_stride_floats as usize) else {
        return 0;
    };
    let Some(verts_slice) = (unsafe { slice_from_raw(verts, total_floats) }) else {
        return 0;
    };
    let Some(idx_slice) = (unsafe { slice_from_raw(indices, index_count as usize) }) else {
        return 0;
    };
    let Some(model_slice) = (unsafe { slice_from_raw(model_4x4, 16) }) else {
        return 0;
    };
    let Some(band_slice) = (unsafe { slice_from_raw(bands, band_count as usize) }) else {
        return 0;
    };
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_segs, out_cap as usize) }) else {
        return 0;
    };
    let mut model = [0.0f32; 16];
    model.copy_from_slice(model_slice);
    extract_waterline_world_segments(
        verts_slice,
        vert_stride_floats as usize,
        vert_count as usize,
        idx_slice,
        &model,
        band_slice,
        out_slice,
    )
}

/// Supercover-rasterize cached world-space 2D waterline wall segments into `out_mask` (`grid_res x grid_res`).
/// Returns the number of newly heightened texels written, or `0` on invalid pointers/dimensions.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_rasterize_segments(
    segs: *const WaterWallSegment,
    seg_count: u32,
    obs_ox: f32,
    obs_oy: f32,
    obs_span: f32,
    grid_res: u32,
    out_mask: *mut u8,
    out_mask_len: u32,
) -> u32 {
    if seg_count == 0 || !wall_slice_mask_ready(grid_res, out_mask_len as usize) {
        return 0;
    }
    let Some(seg_slice) = (unsafe { slice_from_raw(segs, seg_count as usize) }) else {
        return 0;
    };
    let Some(mask_slice) = (unsafe { slice_from_raw_mut(out_mask, out_mask_len as usize) }) else {
        return 0;
    };
    rasterize_waterline_segments(seg_slice, obs_ox, obs_oy, obs_span, grid_res, mask_slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_set_waterfalls(
    ptr: *mut FluidWaterCore,
    segs: *const [f32; 4],
    metas: *const [f32; 4],
    count: u32,
) {
    if ptr.is_null() || !ptr.is_aligned() {
        return;
    }
    let core = unsafe { &mut *ptr };
    if count == 0 {
        core.clear_waterfalls();
        return;
    }
    let n = (count as usize).min(MAX_WATERFALLS);
    let Some(seg_slice) = (unsafe { slice_from_raw(segs, n) }) else {
        return;
    };
    let Some(meta_slice) = (unsafe { slice_from_raw(metas, n) }) else {
        return;
    };
    core.set_waterfalls(seg_slice, meta_slice);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_subdiv_waterfall_count(
    verts: *const f32,
    vert_stride_floats: u32,
    vert_count: u32,
    indices: *const u16,
    index_count: u32,
    world_scale: f32,
    max_edge_m: f32,
) -> u32 {
    if !subdiv_stride_valid(vert_stride_floats) || vert_count == 0 || index_count < 3 {
        return 0;
    }
    let Some(total_floats) = (vert_count as usize).checked_mul(vert_stride_floats as usize) else {
        return 0;
    };
    let Some(verts_slice) = (unsafe { slice_from_raw(verts, total_floats) }) else {
        return 0;
    };
    let Some(idx_slice) = (unsafe { slice_from_raw(indices, index_count as usize) }) else {
        return 0;
    };
    count_subdiv_waterfall_verts(
        verts_slice,
        vert_stride_floats as usize,
        vert_count as usize,
        idx_slice,
        world_scale,
        max_edge_m,
    )
}

/// 1 when the water mesh has no world-horizontal triangle under the row-vector 3x3 `linear`
/// (9 floats, `Matrix4x4` M11..M33); 0 otherwise, and for any bad pointer or length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_mesh_upright_only(
    verts: *const f32,
    vert_stride_floats: u32,
    vert_count: u32,
    indices: *const u16,
    index_count: u32,
    linear: *const f32,
) -> u32 {
    if !subdiv_stride_valid(vert_stride_floats) || vert_count == 0 || index_count < 3 {
        return 0;
    }
    let Some(total_floats) = (vert_count as usize).checked_mul(vert_stride_floats as usize) else {
        return 0;
    };
    let Some(verts_slice) = (unsafe { slice_from_raw(verts, total_floats) }) else {
        return 0;
    };
    let Some(idx_slice) = (unsafe { slice_from_raw(indices, index_count as usize) }) else {
        return 0;
    };
    let Some(lin) = (unsafe { slice_from_raw(linear, 9) }).and_then(|s| <&[f32; 9]>::try_from(s).ok()) else {
        return 0;
    };
    u32::from(water_mesh_upright_only(
        verts_slice,
        vert_stride_floats as usize,
        vert_count as usize,
        idx_slice,
        lin,
    ))
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_subdivide_waterfall(
    verts: *const f32,
    vert_stride_floats: u32,
    vert_count: u32,
    indices: *const u16,
    index_count: u32,
    world_scale: f32,
    max_edge_m: f32,
    draw_slot: f32,
    out_verts: *mut SubdivWaterVert,
    out_cap_verts: u32,
) -> u32 {
    if !subdiv_stride_valid(vert_stride_floats)
        || vert_count == 0
        || index_count < 3
        || out_cap_verts < 3
    {
        return 0;
    }
    let Some(total_floats) = (vert_count as usize).checked_mul(vert_stride_floats as usize) else {
        return 0;
    };
    let Some(verts_slice) = (unsafe { slice_from_raw(verts, total_floats) }) else {
        return 0;
    };
    let Some(idx_slice) = (unsafe { slice_from_raw(indices, index_count as usize) }) else {
        return 0;
    };
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_verts, out_cap_verts as usize) })
    else {
        return 0;
    };
    let written = subdivide_waterfall_triangles(
        verts_slice,
        vert_stride_floats as usize,
        vert_count as usize,
        idx_slice,
        world_scale,
        max_edge_m,
        draw_slot,
        out_slice,
    );
    written.min(u32::MAX as usize) as u32
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_detect_waterfalls(
    boxes: *const WaterBoxInput,
    box_count: u32,
    cands: *const WaterfallCandInput,
    cand_count: u32,
    out_matches: *mut WaterfallCandMatch,
    match_cap: u32,
    out_lines: *mut WaterfallLineRaw,
    line_cap: u32,
    out_match_count: *mut u32,
    out_line_count: *mut u32,
) -> u8 {
    if out_match_count.is_null()
        || !out_match_count.is_aligned()
        || out_line_count.is_null()
        || !out_line_count.is_aligned()
    {
        return 0;
    }
    unsafe {
        *out_match_count = 0;
        *out_line_count = 0;
    }
    let Some(box_slice) = (unsafe { slice_from_raw(boxes, box_count as usize) }) else {
        return 0;
    };
    let Some(cand_slice) = (unsafe { slice_from_raw(cands, cand_count as usize) }) else {
        return 0;
    };
    let Some(match_slice) = (unsafe { slice_from_raw_mut(out_matches, match_cap as usize) }) else {
        return 0;
    };
    let Some(line_slice) = (unsafe { slice_from_raw_mut(out_lines, line_cap as usize) }) else {
        return 0;
    };
    let (mc, lc) = detect_waterfalls(box_slice, cand_slice, match_slice, line_slice);
    unsafe {
        *out_match_count = mc.min(u32::MAX as usize) as u32;
        *out_line_count = lc.min(u32::MAX as usize) as u32;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_waterfall_name_class(
    name: *const u8,
    name_len: u32,
) -> i32 {
    if name_len == 0 {
        return 0;
    }
    let Some(bytes) = (unsafe { slice_from_raw(name, name_len as usize) }) else {
        return 0;
    };
    classify_waterfall_name(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_water_waterfall_drop_speed(top_z: f32, bot_z: f32) -> f32 {
    waterfall_drop_speed(top_z, bot_z)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_water_sample_waterfall_spray(
    x: f32,
    y: f32,
    z: f32,
    lines: *const WaterfallLineRaw,
    line_count: u32,
    wind_x: f32,
    wind_y: f32,
    wind_speed: f32,
) -> f32 {
    if line_count == 0 {
        return 0.0;
    }
    let n = (line_count as usize).min(MAX_WATERFALLS);
    let Some(line_slice) = (unsafe { slice_from_raw(lines, n) }) else {
        return 0.0;
    };
    sample_waterfall_spray(x, y, z, line_slice, wind_x, wind_y, wind_speed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use alloc::vec;
    use cx_core::alloy::sims::fluid_water::{
        FLAG_FFT_READY, FLAG_NS_READY, FLAG_OBS_READY, FLAG_RESET, FLAG_SPLASHES,
        FLUID_BLOCK_BYTES,
        OCEAN_CHOP_SCALE, OCEAN_L0_M, OCEAN_L1_M, QUALITY_HIGH, QUALITY_LOW, QUALITY_MEDIUM,
        SUBDIV_VERT_BYTES,
    };

    #[test]
    fn fluid_water_ffi_lifecycle_is_miri_clean() {
        let mut spec = QualitySpec::default();
        assert_eq!(
            unsafe { cxrs_fluid_water_quality_spec(QUALITY_LOW, &raw mut spec) },
            1
        );
        assert_eq!(spec.grid_size, 128);
        assert_eq!(spec.world_span_m, 64);
        assert_eq!(spec.particle_cap, 2048);
        assert_eq!(spec.snap_cells, 4);
        assert_eq!(spec.max_edge_mm, 750);

        assert_eq!(
            unsafe { cxrs_fluid_water_quality_spec(QUALITY_HIGH, &raw mut spec) },
            1
        );
        assert_eq!(spec.grid_size, 512);
        assert_eq!(spec.world_span_m, 128);
        assert_eq!(spec.particle_cap, 8192);
        assert_eq!(spec.snap_cells, 8);
        assert_eq!(spec.max_edge_mm, 380);

        assert_eq!(FLUID_BLOCK_BYTES, 960);
        assert_eq!(size_of::<SubdivWaterVert>(), SUBDIV_VERT_BYTES);
        assert_eq!(cxrs_fluid_water_ubo_stride(FLUID_BLOCK_BYTES), 1024);
        assert_eq!(cxrs_fluid_water_ubo_offset(2, FLUID_BLOCK_BYTES), 2048);
        assert_eq!(cxrs_fluid_water_ubo_offset(99, FLUID_BLOCK_BYTES), 0);

        let core = cxrs_fluid_water_new();
        assert!(!core.is_null());

        unsafe {
            let mut summary = FluidFrameSummary::default();
            assert_eq!(
                cxrs_fluid_water_frame(
                    core,
                    7,
                    1,
                    QUALITY_MEDIUM,
                    12.0,
                    24.0,
                    0.5,
                    1.0,
                    0.0,
                    0.3,
                    0.016667,
                    &raw mut summary,
                ),
                1
            );
            assert_eq!(summary.grid_size, 256);
            assert_eq!(summary.world_span_m, 64);
            assert_eq!(summary.max_edge_mm, 500);
            assert_eq!(summary.substeps, 1);
            assert_eq!(summary.needs_reset, 1);
            assert_eq!(summary.fft_init_dirty, 1);
            assert_eq!(summary.fft_ready, 0);
            assert_eq!(summary.obs_dirty, 1);
            assert_eq!(summary.obs_ready, 0);
            assert_eq!(summary.ns_ready, 0);

            assert_eq!(cxrs_fluid_water_take_fft_init_dirty(core), 1);
            assert_eq!(cxrs_fluid_water_take_fft_init_dirty(core), 0);
            cxrs_fluid_water_mark_fft_init_dirty(core);
            assert_eq!(cxrs_fluid_water_take_fft_init_dirty(core), 1);

            assert_eq!(cxrs_fluid_water_take_obs_dirty(core), 1);
            assert_eq!(cxrs_fluid_water_take_obs_dirty(core), 0);
            cxrs_fluid_water_mark_obs_dirty(core);
            assert_eq!(cxrs_fluid_water_take_obs_dirty(core), 1);

            cxrs_fluid_water_set_wave_scale(core, 2.25);
            assert_eq!(cxrs_fluid_water_take_fft_init_dirty(core), 1);
            assert_eq!(cxrs_fluid_water_take_fft_init_dirty(core), 0);

            cxrs_fluid_water_set_fft_ready(core, 1);
            cxrs_fluid_water_set_obs_ready(core, 1);
            cxrs_fluid_water_set_ns_ready(core, 1);
            cxrs_fluid_water_set_ns_ready(core::ptr::null_mut(), 0);
            cxrs_fluid_water_set_water_z(core, 1.5);

            assert_eq!(cxrs_fluid_water_ns_sor_sweeps(0), 6);
            assert_eq!(cxrs_fluid_water_ns_sor_sweeps(1), 8);
            assert_eq!(cxrs_fluid_water_ns_sor_sweeps(2), 10);
            assert_eq!(cxrs_fluid_water_ns_sor_sweeps(99), 8);
            assert_eq!(cxrs_fluid_water_ns_clipmap_shift(4, 128), 8);
            assert_eq!(cxrs_fluid_water_ns_clipmap_shift(-8, 256), -8);
            assert_eq!(cxrs_fluid_water_ns_clipmap_shift(8, 512), 4);
            assert_eq!(cxrs_fluid_water_ns_clipmap_shift(16, 1024), 0);

            let pos = [[12.0, 24.0, 0.5, 0.5]];
            let vel = [[2.0, 0.0, 0.0, 1.0]];
            cxrs_fluid_water_set_movers(core, pos.as_ptr(), vel.as_ptr(), 1);

            let mut block = FluidBlockRaw::default();
            assert_eq!(
                cxrs_fluid_water_pack_block(core, 0, 1, 1, 0.9, 0.7, 0.5, 0.8, &raw mut block),
                1
            );
            assert_eq!(
                block.counts[2],
                FLAG_RESET | FLAG_SPLASHES | FLAG_FFT_READY | FLAG_OBS_READY | FLAG_NS_READY
            );
            assert_eq!(block.counts[0], 1);
            assert!((block.wind[3] - 2.25).abs() < 1e-4);
            assert_eq!(
                block.ocean,
                [OCEAN_L0_M, OCEAN_L1_M, OCEAN_CHOP_SCALE, 1.5]
            );
            assert_eq!(block.mover_pos[0], pos[0]);
            assert_eq!(block.mover_vel[0], vel[0]);

            cxrs_fluid_water_set_movers(core, core::ptr::null(), core::ptr::null(), 0);
            assert_eq!(
                cxrs_fluid_water_pack_block(core, 1, 0, 0, 0.9, 0.7, 0.5, 0.8, &raw mut block),
                1
            );
            assert_eq!(block.counts[0], 0);
            assert_eq!(block.counts[2], FLAG_FFT_READY | FLAG_OBS_READY | FLAG_NS_READY);

            let mut held = FluidBlockRaw::default();
            assert_eq!(cxrs_fluid_water_pack_block_held(core, 1, 0.9, 0.7, 0.5, 0.8, &raw mut held), 1);
            assert_eq!(held.origin, block.origin);
            assert_eq!((held.shift[0], held.shift[1]), (0.0, 0.0));
            assert_ne!(held.counts[2] & FLAG_NS_READY, 0);
            assert_eq!(cxrs_fluid_water_pack_block_held(core::ptr::null_mut(), 1, 0.9, 0.7, 0.5, 0.8, &raw mut held), 0);
            assert_eq!(cxrs_fluid_water_pack_block_held(core, 1, 0.9, 0.7, 0.5, 0.8, core::ptr::null_mut()), 0);

            // Exercise water mesh subdivision across FFI (4m x 4m horizontal quad -> <= 1.0m edges).
            let quad_verts: [f32; 32] = [
                0.0, 0.0, 1.5, 0.0, 0.0, 1.0, 0.0, 0.0,
                4.0, 0.0, 1.5, 0.0, 0.0, 1.0, 1.0, 0.0,
                4.0, 4.0, 1.5, 0.0, 0.0, 1.0, 1.0, 1.0,
                0.0, 4.0, 1.5, 0.0, 0.0, 1.0, 0.0, 1.0,
            ];
            let quad_idx: [u16; 6] = [0, 1, 2, 0, 2, 3];
            let mut out_verts = vec![SubdivWaterVert::default(); 512];
            let written = cxrs_fluid_water_subdivide(
                quad_verts.as_ptr(),
                8,
                4,
                quad_idx.as_ptr(),
                6,
                1.0,
                1.0,
                5.0,
                out_verts.as_mut_ptr(),
                512,
            );
            assert!(written > 6 && written % 3 == 0);
            assert_eq!(out_verts[0].draw_slot, 5.0);

            cxrs_fluid_water_reset(core);
            cxrs_fluid_water_free(core);
        }
    }

    #[test]
    fn fluid_water_ffi_guards_null_and_misaligned_pointers() {
        let mut mis_spec = MisalignedBuf::<64>::zeroed();
        let mut mis_sum = MisalignedBuf::<64>::zeroed();
        let mut mis_blk = MisalignedBuf::<1024>::zeroed();
        let mis_f32 = MisalignedBuf::<64>::zeroed();
        let mis_u16 = MisalignedBuf::<64>::zeroed();
        let mut mis_vert = MisalignedBuf::<128>::zeroed();
        let mis_vec4 = MisalignedBuf::<64>::zeroed();

        let core = cxrs_fluid_water_new();
        assert!(!core.is_null());

        unsafe {
            assert_eq!(cxrs_fluid_water_quality_spec(0, core::ptr::null_mut()), 0);
            assert_eq!(
                cxrs_fluid_water_quality_spec(0, mis_spec.mut_ptr::<QualitySpec>()),
                0
            );

            let mut summary = FluidFrameSummary::default();
            assert_eq!(
                cxrs_fluid_water_frame(
                    core::ptr::null_mut(),
                    1,
                    0,
                    1,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.016,
                    &raw mut summary,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_frame(
                    core,
                    1,
                    0,
                    1,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.016,
                    mis_sum.mut_ptr::<FluidFrameSummary>(),
                ),
                0
            );

            assert_eq!(
                cxrs_fluid_water_pack_block(
                    core,
                    0,
                    1,
                    1,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    mis_blk.mut_ptr::<FluidBlockRaw>(),
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_pack_block(
                    core::ptr::null_mut(),
                    0,
                    1,
                    1,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    core::ptr::null_mut(),
                ),
                0
            );

            // Null / misaligned FFT, obstacle, wave_scale, and water_z helpers are no-ops.
            assert_eq!(cxrs_fluid_water_take_fft_init_dirty(core::ptr::null_mut()), 0);
            cxrs_fluid_water_mark_fft_init_dirty(core::ptr::null_mut());
            cxrs_fluid_water_set_fft_ready(core::ptr::null_mut(), 1);
            cxrs_fluid_water_set_water_z(core::ptr::null_mut(), 1.0);
            cxrs_fluid_water_set_wave_scale(core::ptr::null_mut(), 1.5);
            assert_eq!(cxrs_fluid_water_take_obs_dirty(core::ptr::null_mut()), 0);
            cxrs_fluid_water_mark_obs_dirty(core::ptr::null_mut());
            cxrs_fluid_water_set_obs_ready(core::ptr::null_mut(), 1);
            let mis_core = mis_blk.mut_ptr::<FluidWaterCore>();
            cxrs_fluid_water_set_wave_scale(mis_core, 2.0);
            assert_eq!(cxrs_fluid_water_take_obs_dirty(mis_core), 0);
            cxrs_fluid_water_mark_obs_dirty(mis_core);
            cxrs_fluid_water_set_obs_ready(mis_core, 1);

            // Misaligned movers ignored cleanly.
            cxrs_fluid_water_set_movers(
                core,
                mis_vec4.ptr::<[f32; 4]>(),
                mis_vec4.ptr::<[f32; 4]>(),
                1,
            );

            // Subdivision guards: null, misaligned, invalid stride, zero/tiny caps.
            let valid_verts = [0.0f32; 24];
            let valid_idx = [0u16, 1, 2];
            let mut valid_out = [SubdivWaterVert::default(); 12];
            assert_eq!(
                cxrs_fluid_water_subdivide(
                    core::ptr::null(),
                    8,
                    3,
                    valid_idx.as_ptr(),
                    3,
                    1.0,
                    0.5,
                    0.0,
                    valid_out.as_mut_ptr(),
                    12,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_subdivide(
                    mis_f32.ptr::<f32>(),
                    8,
                    3,
                    valid_idx.as_ptr(),
                    3,
                    1.0,
                    0.5,
                    0.0,
                    valid_out.as_mut_ptr(),
                    12,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_subdivide(
                    valid_verts.as_ptr(),
                    8,
                    3,
                    mis_u16.ptr::<u16>(),
                    3,
                    1.0,
                    0.5,
                    0.0,
                    valid_out.as_mut_ptr(),
                    12,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_subdivide(
                    valid_verts.as_ptr(),
                    8,
                    3,
                    valid_idx.as_ptr(),
                    3,
                    1.0,
                    0.5,
                    0.0,
                    mis_vert.mut_ptr::<SubdivWaterVert>(),
                    3,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_subdivide(
                    valid_verts.as_ptr(),
                    7,
                    3,
                    valid_idx.as_ptr(),
                    3,
                    1.0,
                    0.5,
                    0.0,
                    valid_out.as_mut_ptr(),
                    12,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_subdivide(
                    valid_verts.as_ptr(),
                    8,
                    3,
                    valid_idx.as_ptr(),
                    3,
                    1.0,
                    0.5,
                    0.0,
                    valid_out.as_mut_ptr(),
                    2,
                ),
                0
            );

            cxrs_fluid_water_reset(core::ptr::null_mut());
            cxrs_fluid_water_free(core::ptr::null_mut());
            cxrs_fluid_water_free(core);

            // Wetness FFI guards + lifecycle (null, misaligned, soak, dry, ext2.y packing).
            let mut mis_wet = MisalignedBuf::<64>::zeroed();
            assert_eq!(
                cxrs_fluid_water_step_wetness(0, 0, 0.5, 1, 1.0, 0.0, core::ptr::null_mut()),
                0
            );
            assert_eq!(
                cxrs_fluid_water_step_wetness(
                    0,
                    0,
                    0.5,
                    1,
                    1.0,
                    0.0,
                    mis_wet.mut_ptr::<WetObjectStepOut>(),
                ),
                0
            );
            let mut wet_out = WetObjectStepOut::default();
            assert_eq!(
                cxrs_fluid_water_step_wetness(0, 0, 0.5, 1, 0.85, 1.0, &raw mut wet_out),
                1
            );
            assert_eq!(wet_out.active, 1);
            assert_eq!(wet_out.wet_q, 63);
            assert_eq!(wet_out.drip_rate, 0.0);
            let packed = cxrs_fluid_water_pack_wet_ext2y(0b0101, wet_out.level_ms, wet_out.wet_top_z);
            assert_eq!(packed & 0xF, 0b0101);
            assert_eq!((packed >> 4) & 63, 63);
            assert_eq!(cxrs_fluid_water_pack_wet_ext2y(0b0101, 0, wet_out.wet_top_z), 0b0101);

            // Where a drop leaves a body: guards, a body of no size, and the one part that has any.
            let mis_sizes = MisalignedBuf::<64>::zeroed();
            let mut along = -1.0f32;
            assert_eq!(cxrs_fluid_water_drip_spot(core::ptr::null(), 2, 1, 1, 0, &raw mut along), -1);
            assert_eq!(cxrs_fluid_water_drip_spot(mis_sizes.ptr::<f32>(), 2, 1, 1, 0, &raw mut along), -1);
            assert_eq!(cxrs_fluid_water_drip_spot([1.0f32].as_ptr(), 1, 1, 1, 0, core::ptr::null_mut()), -1);
            assert_eq!(cxrs_fluid_water_drip_spot([0.0f32; 2].as_ptr(), 2, 1, 1, 0, &raw mut along), -1);
            assert_eq!(along, -1.0);
            assert_eq!(cxrs_fluid_water_drip_spot([0.0f32, 2.0].as_ptr(), 2, 1, 1, 0, &raw mut along), 1);
            assert!((0.0..1.0).contains(&along));

            // Underwater camera & split-lens FFI exports.
            assert_eq!(cx_fluid_camera_submerge_frac_milli(5_000, 2_000, 200, 650), 0);
            assert_eq!(cx_fluid_camera_submerge_frac_milli(2_000, 2_000, 200, 650), 500);
            assert_eq!(cx_fluid_camera_submerge_frac_milli(0, 2_000, 200, 650), 1_000);
            let soaked = cx_fluid_step_camera_lens_wet(0, 500, 300);
            assert_eq!(soaked, 4_500);
            assert_eq!(cx_fluid_step_camera_lens_wet(soaked, 0, 2_000), 2_500);
            assert_eq!(cx_fluid_step_camera_lens_wet(soaked, 0, 4_500), 0);
            assert_eq!(cx_fluid_camera_underwater_active(0, 0, 2_000, 200, 650, 0), 0);
            assert_eq!(cx_fluid_camera_underwater_active(0, 9_000, 2_000, 200, 650, 1), 1);
            assert_eq!(cx_fluid_camera_underwater_active(1, 2_000, 2_000, 200, 650, 0), 1);
            assert_eq!(cx_fluid_camera_underwater_active(1, 5_000, 2_000, 200, 650, 0), 0);
            assert_eq!(cx_fluid_underwater_audio_muffle_milli(0), 0);
            assert_eq!(cx_fluid_underwater_audio_muffle_milli(500), 500);
            assert_eq!(cx_fluid_underwater_audio_muffle_milli(1_000), 1_000);

            // MTR river/fluid flow parameter packing FFI + null/misaligned guards.
            let mut mis_flow = MisalignedBuf::<64>::zeroed();
            assert_eq!(
                cx_fluid_pack_flow_params(
                    0.0,
                    -1.0,
                    1.5,
                    1,
                    0,
                    0,
                    0.7,
                    1,
                    1.2,
                    1,
                    0,
                    core::ptr::null_mut(),
                ),
                0
            );
            assert_eq!(
                cx_fluid_pack_flow_params(
                    0.0,
                    -1.0,
                    1.5,
                    1,
                    0,
                    0,
                    0.7,
                    1,
                    1.2,
                    1,
                    0,
                    mis_flow.mut_ptr::<FluidFlowParamsRaw>(),
                ),
                0
            );
            let mut flow_out = FluidFlowParamsRaw::default();
            assert_eq!(
                cx_fluid_pack_flow_params(
                    0.0,
                    -2.0,
                    0.0,
                    0,
                    0,
                    0,
                    0.0,
                    0,
                    1.3,
                    1,
                    1,
                    &raw mut flow_out,
                ),
                1
            );
            assert_eq!(cx_fluid_flow_solver_iters(128), 96);
            assert_eq!(cxrs_fluid_water_openness_diff_sweeps(128), 48);
            assert_eq!(flow_out.flow, [0.0, -1.0, 2.0, 0.0]);
            assert!((flow_out.tune[0] - 0.65).abs() < 1e-5);
            assert!((flow_out.tune[1] - 1.3).abs() < 1e-5);
            assert_eq!(flow_out.tune[2], 0.0);
            assert_eq!(flow_out.tune[3], 1.0);

            // MTR viscosity/thickness/clarity/texture packing FFI + null/misaligned guards.
            assert_eq!(cx_fluid_pack_matter_params(0.8, 1, 1.0, 1, 0.3, 1, 0.5, 1, core::ptr::null_mut()), 0);
            assert_eq!(
                cx_fluid_pack_matter_params(0.8, 1, 1.0, 1, 0.3, 1, 0.5, 1, mis_flow.mut_ptr::<[f32; 4]>()),
                0
            );
            let mut matter_out = [9.0f32; 4];
            assert_eq!(cx_fluid_pack_matter_params(0.8, 1, 2.0, 1, 0.3, 0, 0.5, 0, &raw mut matter_out), 1);
            assert_eq!(matter_out, [0.8, 1.0, 1.0, -1.0]);
            assert_eq!(cx_fluid_pack_matter_params(0.8, 1, 2.0, 1, 0.3, 0, 0.5, 1, &raw mut matter_out), 1);
            assert_eq!(matter_out, [0.8, 1.0, 1.0, 0.5]);

            // Exact dry-run subdivision counter + monotonic edge stepper FFI guards.
            assert_eq!(
                cxrs_fluid_water_subdiv_count(core::ptr::null(), 8, 3, valid_idx.as_ptr(), 3, 1.0, 0.5),
                0
            );
            assert_eq!(
                cxrs_fluid_water_subdiv_count(
                    mis_f32.ptr::<f32>(),
                    8,
                    3,
                    valid_idx.as_ptr(),
                    3,
                    1.0,
                    0.5,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_subdiv_count(
                    valid_verts.as_ptr(),
                    8,
                    3,
                    mis_u16.ptr::<u16>(),
                    3,
                    1.0,
                    0.5,
                ),
                0
            );
            let cnt = cxrs_fluid_water_subdiv_count(
                valid_verts.as_ptr(),
                8,
                3,
                valid_idx.as_ptr(),
                3,
                1.0,
                0.5,
            );
            assert!(cnt >= 3 && cnt % 3 == 0);
            assert_eq!(cxrs_fluid_water_subdiv_next_edge_mm(500, 100, 1000), 500);
            assert!(cxrs_fluid_water_subdiv_next_edge_mm(380, 1500, 1000) > 380);

            // 3D waterline wall-slice FFI guards (null/misaligned/bounds) and live slice check.
            let ident = [
                1.0f32, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ];
            let band = WaterSliceBand {
                min_x: 0.0,
                max_x: 16.0,
                min_y: 0.0,
                max_y: 16.0,
                water_z: 0.0,
            };
            let wall_verts = [
                4.0f32, 4.0, -1.0,
                4.0, 12.0, -1.0,
                4.0, 12.0, 2.0,
                4.0, 4.0, 2.0,
            ];
            let wall_idx = [0u16, 1, 2, 0, 2, 3];
            let mut slice_mask = vec![0u8; 64 * 64];
            assert_eq!(
                cxrs_fluid_water_slice_mesh(
                    core::ptr::null(),
                    3,
                    4,
                    wall_idx.as_ptr(),
                    6,
                    ident.as_ptr(),
                    &raw const band,
                    1,
                    0.0,
                    0.0,
                    16.0,
                    64,
                    slice_mask.as_mut_ptr(),
                    slice_mask.len() as u32,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_slice_mesh(
                    wall_verts.as_ptr(),
                    3,
                    4,
                    wall_idx.as_ptr(),
                    6,
                    mis_f32.ptr::<f32>(),
                    &raw const band,
                    1,
                    0.0,
                    0.0,
                    16.0,
                    64,
                    slice_mask.as_mut_ptr(),
                    slice_mask.len() as u32,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_slice_mesh(
                    wall_verts.as_ptr(),
                    3,
                    4,
                    wall_idx.as_ptr(),
                    6,
                    ident.as_ptr(),
                    &raw const band,
                    1,
                    0.0,
                    0.0,
                    16.0,
                    64,
                    slice_mask.as_mut_ptr(),
                    100, // too small for 64x64
                ),
                0
            );
            let wall_stamped = cxrs_fluid_water_slice_mesh(
                wall_verts.as_ptr(),
                3,
                4,
                wall_idx.as_ptr(),
                6,
                ident.as_ptr(),
                &raw const band,
                1,
                0.0,
                0.0,
                16.0,
                64,
                slice_mask.as_mut_ptr(),
                slice_mask.len() as u32,
            );
            assert!(wall_stamped >= 30);
            assert_eq!(slice_mask[32 * 64 + 16], 80); // x=4.0 => ix=16, height 2.0m => code 80
            assert_eq!(slice_mask[32 * 64 + 32], 0);  // open water at x=8.0 stays 0

            // Cached segment extraction + transform + rasterization FFI guards and parity check.
            let mut local_segs = [WaterWallSegment::default(); 16];
            let mut world_segs = [WaterWallSegment::default(); 16];
            let mut seg_mask = vec![0u8; 64 * 64];
            assert_eq!(
                cxrs_fluid_water_extract_local_segments(
                    core::ptr::null(), 3, 4, wall_idx.as_ptr(), 6, 0.02, 0.0, 1.0,
                    local_segs.as_mut_ptr(), 16,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_extract_world_segments(
                    wall_verts.as_ptr(), 3, 4, wall_idx.as_ptr(), 6, mis_f32.ptr::<f32>(),
                    &raw const band, 1, world_segs.as_mut_ptr(), 16,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_transform_local_segments(
                    local_segs.as_ptr(), 1, ident.as_ptr(), 0.02, core::ptr::null(),
                    world_segs.as_mut_ptr(), 16,
                ),
                0
            );
            assert_eq!(
                cxrs_fluid_water_rasterize_segments(
                    core::ptr::null(), 1, 0.0, 0.0, 16.0, 64,
                    seg_mask.as_mut_ptr(), seg_mask.len() as u32,
                ),
                0
            );
            let n_loc = cxrs_fluid_water_extract_local_segments(
                wall_verts.as_ptr(), 3, 4, wall_idx.as_ptr(), 6, 0.02, 0.0, 1.0,
                local_segs.as_mut_ptr(), 16,
            );
            assert_eq!(n_loc, 2);
            let n_wld = cxrs_fluid_water_transform_local_segments(
                local_segs.as_ptr(), n_loc, ident.as_ptr(), 0.02, &raw const band,
                world_segs.as_mut_ptr(), 16,
            );
            assert_eq!(n_wld, 2);
            let seg_stamped = cxrs_fluid_water_rasterize_segments(
                world_segs.as_ptr(), n_wld, 0.0, 0.0, 16.0, 64,
                seg_mask.as_mut_ptr(), seg_mask.len() as u32,
            );
            assert_eq!(seg_stamped, wall_stamped);
            assert_eq!(seg_mask, slice_mask);

            let n_w2 = cxrs_fluid_water_extract_world_segments(
                wall_verts.as_ptr(), 3, 4, wall_idx.as_ptr(), 6, ident.as_ptr(),
                &raw const band, 1, world_segs.as_mut_ptr(), 16,
            );
            assert_eq!(n_w2, 2);
            seg_mask.fill(0);
            assert_eq!(
                cxrs_fluid_water_rasterize_segments(
                    world_segs.as_ptr(), n_w2, 0.0, 0.0, 16.0, 64,
                    seg_mask.as_mut_ptr(), seg_mask.len() as u32,
                ),
                wall_stamped
            );
            assert_eq!(seg_mask, slice_mask);

            // Waterfall FFI lifecycle, detection, subdivision, and spray sampling (Miri-safe).
            let wf_core = cxrs_fluid_water_new();
            assert!(!wf_core.is_null());
            let wf_boxes = [
                WaterBoxInput { min_x: 0.0, max_x: 10.0, min_y: 5.0, max_y: 15.0, water_z: 4.0, tex_id: 11 },
                WaterBoxInput { min_x: 0.0, max_x: 10.0, min_y: -10.0, max_y: 4.2, water_z: 0.0, tex_id: 22 },
            ];
            let wf_cands = [WaterfallCandInput {
                slot: 77,
                flags: (1 << 3) | (1 << 4),
                min_x: 2.0, max_x: 8.0, min_y: 4.3, max_y: 4.9, min_z: 0.0, max_z: 4.0,
                avg_nx: 0.0, avg_ny: -1.0, avg_nz: 0.0, non_horiz_frac: 0.95,
                span_p0_x: 2.0, span_p0_y: 4.6, span_p1_x: 8.0, span_p1_y: 4.6,
            }];
            let mut wf_matches = [WaterfallCandMatch::default(); 4];
            let mut wf_lines = [WaterfallLineRaw::default(); MAX_WATERFALLS];
            let mut mc = 0u32;
            let mut lc = 0u32;
            assert_eq!(
                cxrs_fluid_water_detect_waterfalls(
                    wf_boxes.as_ptr(), 2, wf_cands.as_ptr(), 1,
                    wf_matches.as_mut_ptr(), 4, wf_lines.as_mut_ptr(), MAX_WATERFALLS as u32,
                    &raw mut mc, &raw mut lc,
                ),
                1
            );
            assert_eq!(mc, 1);
            assert_eq!(lc, 1);
            assert_eq!(wf_matches[0].slot, 77);

            let segs_in = [wf_lines[0].seg];
            let metas_in = [wf_lines[0].meta];
            cxrs_fluid_water_set_waterfalls(wf_core, segs_in.as_ptr(), metas_in.as_ptr(), 1);
            let mut fb = FluidBlockRaw::default();
            assert_eq!(
                cxrs_fluid_water_pack_block(wf_core, 0, 0, 1, 1.0, 1.0, 1.0, 1.0, &raw mut fb),
                1
            );
            assert_eq!(fb.fall_ctrl[0], 1);
            assert_eq!(fb.fall_seg[0], wf_lines[0].seg);
            assert_eq!(fb.fall_meta[0], wf_lines[0].meta);

            let name = b"ttr01_wfall01";
            assert_eq!(cxrs_fluid_water_waterfall_name_class(name.as_ptr(), name.len() as u32), 1);
            assert!(cxrs_fluid_water_waterfall_drop_speed(4.0, 0.0) > 1.5);
            assert!(
                cxrs_fluid_water_sample_waterfall_spray(
                    5.0, 3.6, 0.5, wf_lines.as_ptr(), 1, 0.0, 0.0, 0.0
                ) > 0.5
            );
            cxrs_fluid_water_free(wf_core);
        }
    }

    #[test]
    fn mesh_upright_only_ffi_rejects_bad_pointers() {
        let pane: [f32; 24] = [
            1.0, 0.0, 0.0,   0.0, -1.0, 0.0,  0.0, 0.0,
            -1.0, 0.0, 0.0,  0.0, -1.0, 0.0,  1.0, 0.0,
            0.0, 0.0, 2.0,   0.0, -1.0, 0.0,  0.0, 1.0,
        ];
        let idx = [0u16, 1, 2];
        let lin: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let call = |v: *const f32, i: *const u16, l: *const f32| unsafe {
            cxrs_fluid_water_mesh_upright_only(v, 8, 3, i, 3, l)
        };
        assert_eq!(call(pane.as_ptr(), idx.as_ptr(), lin.as_ptr()), 1);
        assert_eq!(call(core::ptr::null(), idx.as_ptr(), lin.as_ptr()), 0);
        assert_eq!(call(pane.as_ptr(), core::ptr::null(), lin.as_ptr()), 0);
        assert_eq!(call(pane.as_ptr(), idx.as_ptr(), core::ptr::null()), 0);
        let bad = MisalignedBuf::<64>::zeroed();
        assert_eq!(call(pane.as_ptr(), idx.as_ptr(), bad.ptr::<f32>()), 0);
        assert_eq!(unsafe { cxrs_fluid_water_mesh_upright_only(pane.as_ptr(), 4, 3, idx.as_ptr(), 3, lin.as_ptr()) }, 0);
    }

    #[test]
    fn buoyancy_ffi_roundtrip_and_rejects_bad_pointers() {
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 0, 0, 0, 1, 1500, 1, 1200, 1, 800), 0);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 0, 1, 1250, 1, 1500, 1, 1200, 1, 800), 0);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(1, 0, 0, 0, 0, 0, 0, 0, 0, 0), 1000);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(1, 0, 1, 0, 1, 1500, 0, 0, 0, 0), 0);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 1, 1, 1250, 1, 0, 1, 0, 1, 0), 1250);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 1, 1, 9999, 0, 0, 0, 0, 0, 0), 2000);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 1, 0, 0, 0, 0, 0, 0, 0, 0), 0);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 1, 0, 0, 0, 0, 1, 1200, 0, 0), 1200);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 1, 0, 0, 0, 0, 0, 0, 1, 800), 800);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 1, 0, 0, 1, 1500, 1, 0, 1, 0), 1500);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 1, 0, 0, 0, 0, 1, 0, 0, 0), 0);
        assert_eq!(cxrs_fluid_water_buoyancy_resolve_strength_milli(0, 1, 0, 0, 0, 0, 0, 0, 1, 0), 0);
        assert_eq!(cxrs_fluid_water_creature_buoyancy_ramp_milli(1350, 1800), 0);
        assert_eq!(cxrs_fluid_water_creature_buoyancy_ramp_milli(1710, 1800), 1000);
        assert_eq!(cxrs_fluid_water_clamp_creature_bob_mm(-300, 0), 0);
        assert_eq!(cxrs_fluid_water_clamp_creature_bob_mm(-300, 500), -300);

        let mut parsed_milli = 0u32;
        let bad = MisalignedBuf::<128>::zeroed();
        assert_eq!(
            unsafe { cxrs_fluid_water_parse_buoyancy_cell_milli(core::ptr::null(), 3, &raw mut parsed_milli) },
            0
        );
        assert_eq!(
            unsafe { cxrs_fluid_water_parse_buoyancy_cell_milli(b"1.25".as_ptr(), 4, core::ptr::null_mut()) },
            0
        );
        assert_eq!(
            unsafe { cxrs_fluid_water_parse_buoyancy_cell_milli(b"1.25".as_ptr(), 4, bad.ptr::<u32>() as *mut u32) },
            0
        );
        assert_eq!(
            unsafe { cxrs_fluid_water_parse_buoyancy_cell_milli(b"1.25".as_ptr(), 4, &raw mut parsed_milli) },
            1
        );
        assert_eq!(parsed_milli, 1250);
        assert_eq!(
            unsafe { cxrs_fluid_water_parse_buoyancy_cell_milli(b"-0.5".as_ptr(), 4, &raw mut parsed_milli) },
            0
        );

        let mut out = BuoyancyStepOut::default();
        assert_eq!(
            unsafe {
                cxrs_fluid_water_step_buoyancy(
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.1, -0.1, 1.0, 1.0 / 60.0, 1, 0.0,
                    core::ptr::null_mut(),
                )
            },
            0
        );
        assert_eq!(
            unsafe {
                cxrs_fluid_water_step_buoyancy(
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.1, -0.1, 1.0, 1.0 / 60.0, 1, 0.0,
                    bad.ptr::<BuoyancyStepOut>() as *mut BuoyancyStepOut,
                )
            },
            0
        );
        assert_eq!(
            unsafe {
                cxrs_fluid_water_step_buoyancy(
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.1, -0.1, 1.0, 1.0 / 60.0, 1, 0.0,
                    &raw mut out,
                )
            },
            1
        );
        assert_eq!(out.active, 1);
        assert!(out.bob_z > 0.0 && out.tilt_x == 0.0 && out.tilt_y == 0.0);

        let table = b"2DA V2.0\n\n  Label ModelName LowGore CxBuoyancy\n0 \"Boat\" PLC_Boat PLC_Boat_LG 1.5\n1 \"Pier\" plc_pier **** 0\n2 \"Skip\" plc_skip **** ****\n";
        let mut entries = [BuoyancyTableEntry::default(); 4];
        assert_eq!(
            unsafe { cxrs_fluid_water_parse_placeables_2da(core::ptr::null(), 10, entries.as_mut_ptr(), 4) },
            0
        );
        assert_eq!(
            unsafe {
                cxrs_fluid_water_parse_placeables_2da(
                    table.as_ptr(),
                    table.len() as u32,
                    bad.ptr::<BuoyancyTableEntry>() as *mut BuoyancyTableEntry,
                    4,
                )
            },
            0
        );
        let needed = unsafe {
            cxrs_fluid_water_parse_placeables_2da(
                table.as_ptr(),
                table.len() as u32,
                core::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(needed, 3);
        let written = unsafe {
            cxrs_fluid_water_parse_placeables_2da(
                table.as_ptr(),
                table.len() as u32,
                entries.as_mut_ptr(),
                entries.len() as u32,
            )
        };
        assert_eq!(written, 3);
        assert_eq!(&entries[0].model[..entries[0].model_len as usize], b"plc_boat");
        assert_eq!(entries[0].strength_milli, 1500);
        assert_eq!(&entries[1].model[..entries[1].model_len as usize], b"plc_boat_lg");
        assert_eq!(entries[1].strength_milli, 1500);
        assert_eq!(&entries[2].model[..entries[2].model_len as usize], b"plc_pier");
        assert_eq!(entries[2].strength_milli, 0);

        let wtable = b"2DA V2.0\n\n  Area X Y Mode FlowDeg Speed Buoyancy\n0 ar_test 5 5 river 90 1.5 0.5\n";
        let mut wrows = [WaterZoneRow::default(); 2];
        assert_eq!(
            unsafe { cxrs_fluid_water_parse_cx_water_2da(core::ptr::null(), 8, wrows.as_mut_ptr(), 2) },
            0
        );
        assert_eq!(
            unsafe {
                cxrs_fluid_water_parse_cx_water_2da(
                    wtable.as_ptr(),
                    wtable.len() as u32,
                    bad.ptr::<WaterZoneRow>() as *mut WaterZoneRow,
                    2,
                )
            },
            0
        );
        let wn = unsafe {
            cxrs_fluid_water_parse_cx_water_2da(
                wtable.as_ptr(),
                wtable.len() as u32,
                core::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(wn, 1);
        assert_eq!(
            unsafe {
                cxrs_fluid_water_parse_cx_water_2da(
                    wtable.as_ptr(),
                    wtable.len() as u32,
                    wrows.as_mut_ptr(),
                    2,
                )
            },
            1
        );
        let wboxes = [
            WaterBodyBox { min_x: 0.0, max_x: 10.0, min_y: 0.0, max_y: 10.0, water_z: 0.0, _pad: 0 },
            WaterBodyBox { min_x: 10.0, max_x: 20.0, min_y: 0.0, max_y: 10.0, water_z: 0.0, _pad: 0 },
        ];
        let mut bids = [99u32; 2];
        assert_eq!(
            unsafe { cxrs_fluid_water_label_water_bodies(core::ptr::null(), 2, bids.as_mut_ptr(), 2) },
            0
        );
        assert_eq!(
            unsafe { cxrs_fluid_water_label_water_bodies(wboxes.as_ptr(), 2, bad.ptr::<u32>() as *mut u32, 2) },
            0
        );
        let bc = unsafe { cxrs_fluid_water_label_water_bodies(wboxes.as_ptr(), 2, bids.as_mut_ptr(), 2) };
        assert_eq!(bc, 1);
        assert_eq!(bids, [0, 0]);
        let mut claimed = [-9i32; 2];
        unsafe {
            cxrs_fluid_water_claim_water_boxes(
                wboxes.as_ptr(),
                bids.as_ptr(),
                2,
                wrows.as_ptr(),
                1,
                bad.ptr::<i32>() as *mut i32,
                2,
            );
        }
        unsafe {
            cxrs_fluid_water_claim_water_boxes(
                wboxes.as_ptr(),
                bids.as_ptr(),
                2,
                wrows.as_ptr(),
                1,
                claimed.as_mut_ptr(),
                2,
            );
        }
        assert_eq!(claimed, [0, 0]);
    }
}
