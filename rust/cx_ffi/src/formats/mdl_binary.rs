use alloc::boxed::Box;
use alloc::vec::Vec;
use cx_core::formats::mdl_binary::{
    engine_controller_id, fits_span, fits_u32_span, parse_mdl_wrapper, validate_anim,
    validate_controllers, walk_aabb_tree, walk_node_tree, MdlAabbPlan, MdlAnimPlan,
    MdlControllerPlan, MdlNodePlan, MdlWalkOutput, MdlWrapperInfo, SeenOffsets, N_HEADER,
};
use cx_core::formats::mdl_skin::{sanitize_skin_vertices, MdlSkinSanitizeStats};

use crate::{bytes_from_raw, ranges_disjoint};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_parse_wrapper(
    data: *const u8,
    data_len: usize,
    out_info: *mut MdlWrapperInfo,
) -> u8 {
    let slice = unsafe { bytes_from_raw(data, data_len) };
    let info = parse_mdl_wrapper(slice);
    if !out_info.is_null() {
        unsafe { *out_info = info; }
    }
    info.err
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_validate_anim(
    model: *const u8,
    model_len: usize,
    at: i32,
    out_plan: *mut MdlAnimPlan,
) -> u8 {
    let slice = unsafe { bytes_from_raw(model, model_len) };
    let plan = validate_anim(slice, at);
    if !out_plan.is_null() {
        unsafe { *out_plan = plan; }
    }
    plan.ok
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_seen_new() -> *mut SeenOffsets {
    Box::into_raw(Box::new(SeenOffsets::new(131_072)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_seen_free(s: *mut SeenOffsets) {
    if !s.is_null() {
        unsafe {
            drop(Box::from_raw(s));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_walk_tree(
    model: *const u8,
    model_len: usize,
    root_at: i32,
    seen: *mut SeenOffsets,
    cycles: *mut i32,
    clamped: *mut i32,
) -> *mut MdlWalkOutput {
    if seen.is_null() || model_len > i32::MAX as usize {
        return core::ptr::null_mut();
    }
    let slice = unsafe { bytes_from_raw(model, model_len) };
    let mut cyc = if cycles.is_null() { 0 } else { unsafe { *cycles } };
    let mut clm = if clamped.is_null() { 0 } else { unsafe { *clamped } };
    let out = walk_node_tree(slice, root_at, unsafe { &mut *seen }, &mut cyc, &mut clm);
    if !cycles.is_null() {
        unsafe { *cycles = cyc; }
    }
    if !clamped.is_null() {
        unsafe { *clamped = clm; }
    }
    Box::into_raw(Box::new(out))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_walk_free(w: *mut MdlWalkOutput) {
    if !w.is_null() {
        unsafe {
            drop(Box::from_raw(w));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_walk_has_error(
    w: *const MdlWalkOutput,
    out_bad_offset: *mut i32,
) -> u8 {
    if w.is_null() {
        return 1;
    }
    let out = unsafe { &*w };
    if !out_bad_offset.is_null() {
        unsafe { *out_bad_offset = out.bad_offset; }
    }
    u8::from(out.has_error)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_walk_nodes(
    w: *const MdlWalkOutput,
    out_len: *mut usize,
) -> *const MdlNodePlan {
    if w.is_null() {
        if !out_len.is_null() {
            unsafe { *out_len = 0; }
        }
        return core::ptr::null();
    }
    let out = unsafe { &*w };
    if !out_len.is_null() {
        unsafe { *out_len = out.nodes.len(); }
    }
    out.nodes.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_walk_children(
    w: *const MdlWalkOutput,
    out_len: *mut usize,
) -> *const i32 {
    if w.is_null() {
        if !out_len.is_null() {
            unsafe { *out_len = 0; }
        }
        return core::ptr::null();
    }
    let out = unsafe { &*w };
    if !out_len.is_null() {
        unsafe { *out_len = out.children.len(); }
    }
    out.children.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_controllers_new(
    model: *const u8,
    model_len: usize,
    at: usize,
    clamped: *mut i32,
    out_len: *mut usize,
) -> *mut Vec<MdlControllerPlan> {
    let slice = unsafe { bytes_from_raw(model, model_len) };
    let v = if slice.len() > i32::MAX as usize || slice.len() < N_HEADER || at > slice.len() - N_HEADER {
        Vec::new()
    } else {
        let mut clm = if clamped.is_null() { 0 } else { unsafe { *clamped } };
        let res = validate_controllers(slice, at, &mut clm);
        if !clamped.is_null() {
            unsafe { *clamped = clm; }
        }
        res
    };
    if !out_len.is_null() {
        unsafe { *out_len = v.len(); }
    }
    Box::into_raw(Box::new(v))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_controllers_ptr(
    v: *const Vec<MdlControllerPlan>,
) -> *const MdlControllerPlan {
    if v.is_null() { core::ptr::null() } else { unsafe { (*v).as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_controllers_free(v: *mut Vec<MdlControllerPlan>) {
    if !v.is_null() {
        unsafe {
            drop(Box::from_raw(v));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_aabb_walk_new(
    model: *const u8,
    model_len: usize,
    root_at: i32,
    out_len: *mut usize,
) -> *mut Vec<MdlAabbPlan> {
    let slice = unsafe { bytes_from_raw(model, model_len) };
    let v = if slice.len() > i32::MAX as usize {
        Vec::new()
    } else {
        walk_aabb_tree(slice, root_at)
    };
    if !out_len.is_null() {
        unsafe { *out_len = v.len(); }
    }
    Box::into_raw(Box::new(v))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_aabb_walk_ptr(v: *const Vec<MdlAabbPlan>) -> *const MdlAabbPlan {
    if v.is_null() { core::ptr::null() } else { unsafe { (*v).as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_aabb_walk_free(v: *mut Vec<MdlAabbPlan>) {
    if !v.is_null() {
        unsafe {
            drop(Box::from_raw(v));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_fits_span(at: i64, count: i64, stride: i64, len: usize) -> u8 {
    u8::from(fits_span(at, count, stride, len))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_fits_u32_span(off: u32, count: i32, stride: i64, len: usize) -> u8 {
    u8::from(fits_u32_span(off, count, stride, len))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_engine_controller_id(file: i32, kind_class: u8) -> i32 {
    engine_controller_id(file, kind_class)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_sanitize_skin(
    weights: *mut f32,
    bone_indices: *mut u16,
    packed_bones: *mut u32,
    vert_count: usize,
    positions: *const f32,
    pos_count: usize,
    tri_indices: *const u32,
    tri_index_count: usize,
    influences: *mut i32,
    influences_count: usize,
    bone_nodes: *const i32,
    bone_nodes_count: usize,
    bone_nodes_are_map: u8,
    out_stats: *mut MdlSkinSanitizeStats,
) -> u8 {
    let write_zero_stats = |p: *mut MdlSkinSanitizeStats| {
        if !p.is_null() && p.is_aligned() {
            unsafe { *p = MdlSkinSanitizeStats::default(); }
        }
    };

    if vert_count == 0
        || weights.is_null()
        || bone_indices.is_null()
        || packed_bones.is_null()
        || !weights.is_aligned()
        || !bone_indices.is_aligned()
        || !packed_bones.is_aligned()
        || (!out_stats.is_null() && !out_stats.is_aligned())
        || (pos_count > 0 && (positions.is_null() || !positions.is_aligned()))
        || (tri_index_count > 0 && (tri_indices.is_null() || !tri_indices.is_aligned()))
        || (influences_count > 0 && (influences.is_null() || !influences.is_aligned()))
        || (bone_nodes_count > 0 && (bone_nodes.is_null() || !bone_nodes.is_aligned()))
    {
        write_zero_stats(out_stats);
        return 0;
    }

    let Some(w_len) = vert_count.checked_mul(4) else {
        write_zero_stats(out_stats);
        return 0;
    };
    let Some(p_len) = pos_count.checked_mul(3) else {
        write_zero_stats(out_stats);
        return 0;
    };

    if !ranges_disjoint(weights, w_len, bone_indices, w_len)
        || !ranges_disjoint(weights, w_len, packed_bones, vert_count)
        || !ranges_disjoint(weights, w_len, influences, influences_count)
        || !ranges_disjoint(weights, w_len, positions, p_len)
        || !ranges_disjoint(weights, w_len, tri_indices, tri_index_count)
        || !ranges_disjoint(weights, w_len, bone_nodes, bone_nodes_count)
        || !ranges_disjoint(bone_indices, w_len, packed_bones, vert_count)
        || !ranges_disjoint(bone_indices, w_len, influences, influences_count)
        || !ranges_disjoint(bone_indices, w_len, positions, p_len)
        || !ranges_disjoint(bone_indices, w_len, tri_indices, tri_index_count)
        || !ranges_disjoint(bone_indices, w_len, bone_nodes, bone_nodes_count)
        || !ranges_disjoint(packed_bones, vert_count, influences, influences_count)
        || !ranges_disjoint(packed_bones, vert_count, positions, p_len)
        || !ranges_disjoint(packed_bones, vert_count, tri_indices, tri_index_count)
        || !ranges_disjoint(packed_bones, vert_count, bone_nodes, bone_nodes_count)
        || !ranges_disjoint(influences, influences_count, positions, p_len)
        || !ranges_disjoint(influences, influences_count, tri_indices, tri_index_count)
        || !ranges_disjoint(influences, influences_count, bone_nodes, bone_nodes_count)
        || (!out_stats.is_null()
            && (!ranges_disjoint(out_stats, 1, weights, w_len)
                || !ranges_disjoint(out_stats, 1, bone_indices, w_len)
                || !ranges_disjoint(out_stats, 1, packed_bones, vert_count)
                || !ranges_disjoint(out_stats, 1, influences, influences_count)))
    {
        write_zero_stats(out_stats);
        return 0;
    }

    let w_slice = unsafe { core::slice::from_raw_parts_mut(weights as *mut [f32; 4], vert_count) };
    let b_slice = unsafe { core::slice::from_raw_parts_mut(bone_indices as *mut [u16; 4], vert_count) };
    let pb_slice = unsafe { core::slice::from_raw_parts_mut(packed_bones, vert_count) };
    let pos_slice = if pos_count > 0 {
        Some(unsafe { core::slice::from_raw_parts(positions as *const [f32; 3], pos_count) })
    } else {
        None
    };
    let tri_slice = if tri_index_count > 0 {
        unsafe { core::slice::from_raw_parts(tri_indices, tri_index_count) }
    } else {
        &[]
    };
    let inf_slice = if influences_count > 0 {
        Some(unsafe { core::slice::from_raw_parts_mut(influences, influences_count) })
    } else {
        None
    };
    let bn_slice = if bone_nodes_count > 0 {
        unsafe { core::slice::from_raw_parts(bone_nodes, bone_nodes_count) }
    } else {
        &[]
    };

    let stats = sanitize_skin_vertices(
        w_slice,
        b_slice,
        pb_slice,
        pos_slice,
        tri_slice,
        inf_slice,
        bn_slice,
        bone_nodes_are_map != 0,
    );
    if !out_stats.is_null() {
        unsafe { *out_stats = stats; }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;

    #[test]
    fn ffi_mdl_null_and_empty_safe() {
        unsafe {
            let mut info = MdlWrapperInfo::default();
            assert_ne!(cxrs_mdl_parse_wrapper(core::ptr::null(), 0, &mut info), 0);
            let mut anim = MdlAnimPlan::default();
            assert_eq!(cxrs_mdl_validate_anim(core::ptr::null(), 0, 0, &mut anim), 0);
            let seen = cxrs_mdl_seen_new();
            let mut cyc = 0;
            let mut clm = 0;
            let w = cxrs_mdl_walk_tree(core::ptr::null(), 0, 0, seen, &mut cyc, &mut clm);
            assert!(!w.is_null());
            let mut bad = 0;
            assert_eq!(cxrs_mdl_walk_has_error(w, &mut bad), 1);
            cxrs_mdl_walk_free(w);
            cxrs_mdl_seen_free(seen);
            assert_eq!(cxrs_mdl_fits_span(0, i64::MAX, 16, 100), 0);
            assert_eq!(cxrs_mdl_fits_u32_span(0xFFFF_FFFF, 4, 12, 100), 0);
        }
    }

    #[test]
    fn ffi_sanitize_skin_guards_and_roundtrip() {
        unsafe {
            let mut w = [1.0f32, 0.0, 0.0, 0.0, 1e29, 0.0, 0.0, 0.0];
            let mut b = [0u16, 0xFFFF, 0xFFFF, 0xFFFF, 1, 0xFFFF, 0xFFFF, 0xFFFF];
            let mut pb = [0xFFFF_FFFFu32; 2];
            let pos = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0];
            let tri = [0u32, 1, 0];
            let bone_map = [0i32, 1];
            let mut stats = MdlSkinSanitizeStats::default();

            // Zero / null checks.
            assert_eq!(
                cxrs_mdl_sanitize_skin(
                    w.as_mut_ptr(), b.as_mut_ptr(), pb.as_mut_ptr(), 0,
                    core::ptr::null(), 0, core::ptr::null(), 0,
                    core::ptr::null_mut(), 0, core::ptr::null(), 0, 1, &mut stats,
                ),
                0
            );
            assert_eq!(
                cxrs_mdl_sanitize_skin(
                    core::ptr::null_mut(), b.as_mut_ptr(), pb.as_mut_ptr(), 2,
                    core::ptr::null(), 0, core::ptr::null(), 0,
                    core::ptr::null_mut(), 0, core::ptr::null(), 0, 1, &mut stats,
                ),
                0
            );

            // Misaligned buffer rejection.
            let mut mis = MisalignedBuf::<64>::zeroed();
            assert_eq!(
                cxrs_mdl_sanitize_skin(
                    mis.mut_ptr::<f32>(), b.as_mut_ptr(), pb.as_mut_ptr(), 2,
                    core::ptr::null(), 0, core::ptr::null(), 0,
                    core::ptr::null_mut(), 0, core::ptr::null(), 0, 1, &mut stats,
                ),
                0
            );

            // Overlapping / aliased buffer rejection.
            assert_eq!(
                cxrs_mdl_sanitize_skin(
                    w.as_mut_ptr(), b.as_mut_ptr(), w.as_mut_ptr() as *mut u32, 2,
                    core::ptr::null(), 0, core::ptr::null(), 0,
                    core::ptr::null_mut(), 0, core::ptr::null(), 0, 1, &mut stats,
                ),
                0
            );

            // Valid sanitization round-trip.
            let ok = cxrs_mdl_sanitize_skin(
                w.as_mut_ptr(),
                b.as_mut_ptr(),
                pb.as_mut_ptr(),
                2,
                pos.as_ptr(),
                2,
                tri.as_ptr(),
                3,
                core::ptr::null_mut(),
                0,
                bone_map.as_ptr(),
                bone_map.len(),
                1,
                &mut stats,
            );
            assert_eq!(ok, 1);
            assert_eq!(stats.repaired, 1);
            assert_eq!(stats.fallback, 0);
            assert_eq!(&w[4..8], &[1.0, 0.0, 0.0, 0.0]);
            assert_eq!(&b[4..8], &[0, 0xFFFF, 0xFFFF, 0xFFFF]);
            assert_eq!(pb, [0, 0]);
        }
    }
}
