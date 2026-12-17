use cx_core::alloy::assets::leafcut;
use cx_core::alloy::assets::simplify::Vec3;

unsafe fn slice<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if n == 0 || p.is_null() { &[] } else { unsafe { core::slice::from_raw_parts(p, n) } }
}

/// Cut a leaf-card mesh's two distance levels (`cx_core::alloy::assets::leafcut::cut`). Writes the two index
/// counts to `n1` and `n2`; both 0 for a mesh that is not leaf-card soup.
///
/// # Safety
/// `idx` and `pos` must be valid for their element counts, `out1` and `out2` for `out_len` elements each
/// and aliasing neither input nor each other, and `n1` and `n2` valid for one write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mesh_leaf_cut(
    idx: *const u16,
    idx_len: usize,
    pos: *const Vec3,
    pos_len: usize,
    out1: *mut u16,
    out2: *mut u16,
    out_len: usize,
    n1: *mut i32,
    n2: *mut i32,
) {
    if n1.is_null() || n2.is_null() {
        return;
    }
    unsafe {
        *n1 = 0;
        *n2 = 0;
    }
    if out1.is_null() || out2.is_null() || out_len == 0 {
        return;
    }
    let (a, b) = unsafe {
        leafcut::cut(
            slice(idx, idx_len),
            slice(pos, pos_len),
            core::slice::from_raw_parts_mut(out1, out_len),
            core::slice::from_raw_parts_mut(out2, out_len),
        )
    };
    unsafe {
        *n1 = a as i32;
        *n2 = b as i32;
    }
}

/// The opacity gain a level owes (`cx_core::alloy::assets::leafcut::gain`): 0 unless `run` is a leaf-card
/// level of `idx`.
///
/// # Safety
/// `idx`, `run` and `pos` must be valid for their element counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mesh_leaf_gain(
    idx: *const u16,
    idx_len: usize,
    run: *const u16,
    run_len: usize,
    pos: *const Vec3,
    pos_len: usize,
) -> u8 {
    unsafe { leafcut::gain(slice(idx, idx_len), slice(run, run_len), slice(pos, pos_len)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn ffi_leaf_cut_null_and_empty() {
        let (mut a, mut b) = (7i32, 7i32);
        unsafe { cxrs_mesh_leaf_cut(ptr::null(), 0, ptr::null(), 0, ptr::null_mut(), ptr::null_mut(), 0, &mut a, &mut b) };
        assert_eq!((a, b), (0, 0));
        assert_eq!(unsafe { cxrs_mesh_leaf_gain(ptr::null(), 0, ptr::null(), 0, ptr::null(), 0) }, 0);
    }
}
