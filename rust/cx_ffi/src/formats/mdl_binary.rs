use alloc::boxed::Box;
use alloc::vec::Vec;
use cx_core::formats::mdl_binary::{
    engine_controller_id, fits_span, fits_u32_span, parse_mdl_wrapper, validate_anim,
    validate_controllers, walk_aabb_tree, walk_node_tree, MdlAabbPlan, MdlAnimPlan,
    MdlControllerPlan, MdlNodePlan, MdlWalkOutput, MdlWrapperInfo, SeenOffsets, N_HEADER,
};

use crate::bytes_from_raw;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
