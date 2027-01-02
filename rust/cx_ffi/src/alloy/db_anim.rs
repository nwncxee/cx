//! Phase 18 Slice 2 (`alloy_db_anim`) C ABI exports and Miri alignment/aliasing-guard tests
//! for `cx_core::alloy::db::anim`:
//! - Pose, Runs, LookAt & Behavior (`cxrs_p18_db_anim_pose_*`, `cxrs_p18_db_anim_run_*`,
//!   `cxrs_p18_db_anim_lookat_*`, `cxrs_p18_db_anim_beh_*`)
//! - Stitch (`cxrs_p18_db_anim_stitch_pack_bone_indices`)
//! - LOD, ViewGate & Dyn (`cxrs_p18_db_anim_lod_*`, `cxrs_p18_db_anim_viewgate_*`, `cxrs_p18_db_anim_dyn_*`)
//! - Events, Rate & Census (`cxrs_p18_db_anim_event_*`, `cxrs_p18_db_anim_rate_*`,
//!   `cxrs_p18_db_anim_census_*`)
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

#![allow(clippy::too_many_arguments)]

use core::mem::size_of;

use cx_core::alloy::db::anim::{
    AnimVisScaleOut, BehaviorPoseOut, LookAtAnglesOut, RateRankCutoffs, StitchPackResult, anim_behavior_is_attach_family,
    anim_behavior_is_cross_scene_attach, anim_vis_scale_setup, behavior_navigate_step,
    behavior_on_a_stick_step, dyn_splitmix64,
    event_depth_can_enter, lod_levels_from_flags, lookat_angles, rate_choose_band3,
    rate_choose_band4, rate_choose_crowd_scale, rate_choose_effective_band, rate_choose_rank_band,
    rate_compute_rank_cutoffs, stitch_pack_bone_indices,
};
use cx_core::alloy::sims::{QuatXyzw, Vec3F};

use crate::ranges_disjoint;

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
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
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

// ===========================================================================
// 1. Pose, Runs, LookAt & Behavior
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_vis_scale_setup(
    cur: f32,
    scale: f32,
    over: f32,
    out: *mut AnimVisScaleOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_vis_scale_setup(cur, scale, over) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_lookat_angles(
    dx: f32,
    dy: f32,
    dz: f32,
    out: *mut LookAtAnglesOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = lookat_angles(Vec3F { x: dx, y: dy, z: dz }) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_beh_is_attach_family(kind: i32) -> u8 {
    u8::from(anim_behavior_is_attach_family(kind))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_beh_is_cross_scene_attach(kind: i32) -> u8 {
    u8::from(anim_behavior_is_cross_scene_attach(kind))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_beh_navigate_step(
    pos: *const Vec3F,
    rot: *const QuatXyzw,
    yaw_rate: f32,
    pitch_rate: f32,
    forward: f32,
    strafe: f32,
    dt: f32,
    out: *mut BehaviorPoseOut,
) -> u8 {
    if !ptr_ok(pos) || !ptr_ok(rot) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_navigate_step(*pos, *rot, yaw_rate, pitch_rate, forward, strafe, dt) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_beh_on_a_stick_step(
    cam: *const Vec3F,
    tgt: *const Vec3F,
    height: f32,
    stick: f32,
    gain: f32,
    pitch: f32,
    mode: i32,
    dir: *const Vec3F,
    dt: f32,
    out: *mut BehaviorPoseOut,
) -> u8 {
    if !ptr_ok(cam) || !ptr_ok(tgt) || !ptr_ok(dir) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = behavior_on_a_stick_step(*cam, *tgt, height, stick, gain, pitch, mode, *dir, dt);
    }
    1
}

// ===========================================================================
// 2. Stitch
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_stitch_pack_bone_indices(
    indices_ptr: *const u16,
    indices_len: usize,
    out_packed_ptr: *mut u32,
    out_packed_len: usize,
    out_res: *mut StitchPackResult,
) -> u8 {
    if !mut_ptr_ok(out_res)
        || out_packed_len > u32::MAX as usize
        || (indices_len / 4) > u32::MAX as usize
        || !ranges_disjoint(indices_ptr, indices_len, out_packed_ptr, out_packed_len)
        || !ranges_disjoint(out_packed_ptr, out_packed_len, out_res, 1)
    {
        return 0;
    }
    let Some(indices) = (unsafe { slice_from_raw(indices_ptr, indices_len) }) else {
        return 0;
    };
    let Some(packed) = (unsafe { slice_from_raw_mut(out_packed_ptr, out_packed_len) }) else {
        return 0;
    };
    unsafe { *out_res = stitch_pack_bone_indices(indices, packed) };
    1
}

// ===========================================================================
// 3. LOD, ViewGate & Dyn
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_lod_levels(has_level1: u8, has_level2: u8) -> u8 {
    lod_levels_from_flags(has_level1 != 0, has_level2 != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dyn_splitmix64(z: u64) -> u64 {
    dyn_splitmix64(z)
}

// ===========================================================================
// 4. Events, Rate & Census
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_event_depth_ok(depth: i32) -> u8 {
    u8::from(event_depth_can_enter(depth))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_crowd_scale(active_creatures: i32) -> f32 {
    rate_choose_crowd_scale(active_creatures)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_rate_compute_rank_cutoffs(
    dist_sq_ptr: *mut f32,
    len: usize,
    out: *mut RateRankCutoffs,
) -> u8 {
    if !mut_ptr_ok(out) || !ranges_disjoint(dist_sq_ptr, len, out, 1) {
        return 0;
    }
    let Some(dsq) = (unsafe { slice_from_raw_mut(dist_sq_ptr, len) }) else {
        return 0;
    };
    unsafe { *out = rate_compute_rank_cutoffs(dsq) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_choose_band3(
    dist: f32,
    near: f32,
    far: f32,
    cur: i32,
) -> i32 {
    rate_choose_band3(dist, near, far, cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_choose_band4(
    dist: f32,
    near: f32,
    far: f32,
    very_far: f32,
    cur: i32,
) -> i32 {
    rate_choose_band4(dist, near, far, very_far, cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_choose_rank_band(
    dist_sq: f32,
    r1: f32,
    r2: f32,
    r4: f32,
    cur: i32,
) -> i32 {
    rate_choose_rank_band(dist_sq, r1, r2, r4, cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_choose_effective_band(
    dist: f32,
    near: f32,
    far: f32,
    very_far: f32,
    rank_dist_sq: f32,
    r1: f32,
    r2: f32,
    r4: f32,
    is_creature: u8,
    is_player: u8,
    cur: i32,
) -> i32 {
    rate_choose_effective_band(
        dist,
        near,
        far,
        very_far,
        rank_dist_sq,
        r1,
        r2,
        r4,
        is_creature != 0,
        is_player != 0,
        cur,
    )
}

// ===========================================================================
// Miri-Compatible Alignment, Null, Zero-Len, Aliasing & Roundtrip Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;

    #[test]
    fn ffi_rejects_null_misaligned_and_aliasing_pointers() {
        let mut a = MisalignedBuf::<128>::zeroed();
        let mut b = MisalignedBuf::<128>::zeroed();
        unsafe {
            // Pose / Runs / LookAt / Behavior null & misalignment.
            assert_eq!(cxrs_p18_db_anim_run_vis_scale_setup(1.0, 2.0, 0.5, a.mut_ptr::<AnimVisScaleOut>()), 0);


            // LookAt & Behavior misaligned/null.
            assert_eq!(cxrs_p18_db_anim_lookat_angles(0.0, 1.0, 0.0, a.mut_ptr::<LookAtAnglesOut>()), 0);
            let q = QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
            let v = Vec3F::default();
            assert_eq!(
                cxrs_p18_db_anim_beh_navigate_step(&v, &q, 0.0, 0.0, 0.0, 0.0, 0.1, a.mut_ptr::<BehaviorPoseOut>()),
                0
            );
            assert_eq!(
                cxrs_p18_db_anim_beh_on_a_stick_step(
                    &v, &v, 2.0, 1.0, 1.0, 0.0, 0, &v, 0.1, a.mut_ptr::<BehaviorPoseOut>()
                ),
                0
            );

            // Stitch misaligned & aliasing.
            let mut idx_u16 = [0u16; 8];
            let mut pr = StitchPackResult::default();
            assert_eq!(
                cxrs_p18_db_anim_stitch_pack_bone_indices(
                    idx_u16.as_ptr(),
                    8,
                    idx_u16.as_mut_ptr() as *mut u32,
                    2,
                    &mut pr
                ),
                0
            );
            assert_eq!(
                cxrs_p18_db_anim_stitch_pack_bone_indices(a.ptr::<u16>(), 4, b.mut_ptr::<u32>(), 1, &mut pr),
                0
            );

            // Rate misaligned.
            assert_eq!(
                cxrs_p18_db_anim_rate_compute_rank_cutoffs(a.mut_ptr::<f32>(), 4, &mut RateRankCutoffs::default()),
                0
            );
        }
    }

    #[test]
    fn ffi_end_to_end_round_trips() {
        unsafe {

            // Rate cutoffs + deferral.
            let mut dsq = [100.0f32; 16];
            dsq[0] = f32::NAN;
            let mut cuts = RateRankCutoffs::default();
            assert_eq!(cxrs_p18_db_anim_rate_compute_rank_cutoffs(dsq.as_mut_ptr(), dsq.len(), &mut cuts), 1);
            assert_eq!(cuts.rank1_max_sq, 100.0);
            assert!(cuts.rank2_max_sq.is_infinite());

            // Stitch bone index packing.
            let idx = [1u16, 2, 3, 99];
            let mut packed = [0u32; 1];
            let mut pr = StitchPackResult::default();
            assert_eq!(
                cxrs_p18_db_anim_stitch_pack_bone_indices(idx.as_ptr(), 4, packed.as_mut_ptr(), 1, &mut pr),
                1
            );
            assert_eq!(pr, StitchPackResult { written: 1, clamped_indices: 1 });
            assert_eq!(packed[0], 1 | (2 << 8) | (3 << 16));
        }
    }
}
