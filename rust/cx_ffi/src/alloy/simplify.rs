use cx_core::alloy::assets::simplify::{self, Vec3};

/// Run QEM edge-collapse mesh simplification over caller-owned slices.
/// Returns the number of surviving indices written to `out_idx`, or `0`.
///
/// # Safety
/// `idx`, `pos`, and `out_idx` must be valid for their respective element counts when non-zero,
/// and `out_idx` must not alias `idx`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mesh_simplify(
    idx: *const u16,
    idx_len: usize,
    pos: *const Vec3,
    pos_len: usize,
    target_tris: i32,
    error_limit: f32,
    out_idx: *mut u16,
    out_len: usize,
    max_shift: f64,
) -> i32 {
    if target_tris < 1 {
        return 0;
    }
    let idx_slice = if idx_len == 0 || idx.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(idx, idx_len) }
    };
    let pos_slice = if pos_len == 0 || pos.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(pos, pos_len) }
    };
    let out_slice = if out_len == 0 || out_idx.is_null() {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(out_idx, out_len) }
    };
    simplify::simplify(
        idx_slice,
        pos_slice,
        target_tris as usize,
        error_limit,
        out_slice,
        max_shift,
    ) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn ffi_simplify_null_and_degenerate() {
        let rc = unsafe {
            cxrs_mesh_simplify(ptr::null(), 0, ptr::null(), 0, 1, 1.0, ptr::null_mut(), 0, 0.02)
        };
        assert_eq!(rc, 0);
    }
}
