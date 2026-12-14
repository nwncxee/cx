use alloc::boxed::Box;
use cx_core::alloy::db::uniform_grid::{UniformGridState, CELL_NONE, GRID_CELLS};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ugrid_new(capacity: usize, with_movers: u8) -> *mut UniformGridState {
    if capacity > i32::MAX as usize {
        return core::ptr::null_mut();
    }
    Box::into_raw(Box::new(UniformGridState::new(capacity, with_movers != 0)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_free(g: *mut UniformGridState) {
    if !g.is_null() {
        unsafe { drop(Box::from_raw(g)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_begin(g: *mut UniformGridState) {
    if !g.is_null() {
        unsafe { (*g).begin(); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_link(g: *mut UniformGridState, id: i32, cell: i32) -> u8 {
    if g.is_null() || cell < 0 || (cell as usize) >= GRID_CELLS {
        return 0;
    }
    unsafe { (*g).link(id, cell).status }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_add_unboxed(g: *mut UniformGridState, id: i32) -> u8 {
    if g.is_null() {
        return 1;
    }
    unsafe { (*g).add_unboxed(id).status }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_file_mover(g: *mut UniformGridState, id: i32) -> u8 {
    if g.is_null() {
        return 1;
    }
    unsafe { (*g).file_mover(id).status }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_remove(g: *mut UniformGridState, id: i32) {
    if !g.is_null() {
        unsafe { (*g).remove(id); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_cell_of(g: *const UniformGridState, id: i32) -> i32 {
    if g.is_null() { CELL_NONE } else { unsafe { (*g).cell_of(id) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_head_of(g: *const UniformGridState, cell: i32) -> i32 {
    if g.is_null() || cell < 0 || (cell as usize) >= GRID_CELLS {
        CELL_NONE
    } else {
        unsafe { (*g).head_of(cell) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_counts(
    g: *const UniformGridState,
    filed: *mut i32,
    unboxed: *mut i32,
    movers: *mut i32,
    occupied: *mut i32,
) {
    if g.is_null() {
        return;
    }
    let st = unsafe { &*g };
    if !filed.is_null() { unsafe { *filed = st.filed as i32; } }
    if !unboxed.is_null() { unsafe { *unboxed = st.unboxed_n as i32; } }
    if !movers.is_null() { unsafe { *movers = st.mover_n as i32; } }
    if !occupied.is_null() { unsafe { *occupied = st.occupied as i32; } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_collect_always(
    g: *const UniformGridState,
    into: *mut i32,
    cap: usize,
    start_n: usize,
) -> usize {
    if g.is_null() || into.is_null() || start_n >= cap {
        return start_n;
    }
    let buf = unsafe { core::slice::from_raw_parts_mut(into, cap) };
    unsafe { (*g).collect_always(buf, start_n) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ugrid_collect_cell(
    g: *const UniformGridState,
    cell: i32,
    into: *mut i32,
    cap: usize,
    start_n: usize,
) -> usize {
    if g.is_null() || into.is_null() || cell < 0 || (cell as usize) >= GRID_CELLS || start_n >= cap {
        return start_n;
    }
    let buf = unsafe { core::slice::from_raw_parts_mut(into, cap) };
    unsafe { (*g).collect_cell(cell, buf, start_n) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_ugrid_roundtrip() {
        unsafe {
            let g = cxrs_ugrid_new(8, 1);
            assert_eq!(cxrs_ugrid_link(g, 1, 5), 2);
            assert_eq!(cxrs_ugrid_head_of(g, 5), 1);
            let mut out = [0i32; 4];
            let n = cxrs_ugrid_collect_cell(g, 5, out.as_mut_ptr(), 4, 0);
            assert_eq!(n, 1);
            assert_eq!(out[0], 1);
            cxrs_ugrid_free(g);
        }
    }
}
