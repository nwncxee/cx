use alloc::boxed::Box;
use cx_core::alloy::db::hit_grid::{HitGrid, FILE_REMOVED};

const CELL_SIZE: f32 = 10.0;
const MAX_QUERY: i32 = 4096;

#[inline]
fn abs_f32(v: f32) -> f32 {
    if v < 0.0 { -v } else { v }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hit_grid_new(max_objects: i32) -> *mut HitGrid {
    let n = if max_objects <= 0 { 1 } else { max_objects as usize };
    Box::into_raw(Box::new(HitGrid::new(n)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_free(g: *mut HitGrid) {
    if !g.is_null() {
        unsafe {
            drop(Box::from_raw(g));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_entry_cap(g: *const HitGrid) -> i32 {
    if g.is_null() { 0 } else { unsafe { (*g).entry_cap() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_entries(g: *const HitGrid) -> i32 {
    if g.is_null() { 0 } else { unsafe { (*g).entries_live() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_oversize(g: *const HitGrid) -> i32 {
    if g.is_null() { 0 } else { unsafe { (*g).oversize_len() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_filed(g: *const HitGrid) -> i32 {
    if g.is_null() { 0 } else { unsafe { (*g).filed_total() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_refiles(g: *const HitGrid) -> i64 {
    if g.is_null() { 0 } else { unsafe { (*g).refiles() as i64 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_refiles_skipped(g: *const HitGrid) -> i64 {
    if g.is_null() { 0 } else { unsafe { (*g).refiles_skipped() as i64 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_truncated(g: *const HitGrid) -> i64 {
    if g.is_null() { 0 } else { unsafe { (*g).truncated() as i64 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_starved(g: *const HitGrid) -> i64 {
    if g.is_null() { 0 } else { unsafe { (*g).starved_objects() as i64 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_file_rect(
    g: *mut HitGrid,
    o: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) -> u8 {
    if g.is_null() || o < 0 {
        return FILE_REMOVED;
    }
    unsafe { (*g).file_rect(o as usize, x0, y0, x1, y1) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_remove(g: *mut HitGrid, o: i32) {
    if g.is_null() || o < 0 {
        return;
    }
    unsafe { (*g).remove(o as usize) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_describe(
    g: *const HitGrid,
    o: i32,
    filed_out: *mut i32,
    oversize_out: *mut i32,
    x0_out: *mut i32,
    y0_out: *mut i32,
    x1_out: *mut i32,
    y1_out: *mut i32,
) {
    let (filed, oversize, x0, y0, x1, y1) = if g.is_null() || o < 0 {
        (false, false, 0, 0, 0, 0)
    } else {
        unsafe { (*g).describe(o as usize) }
    };
    unsafe {
        if !filed_out.is_null() { *filed_out = if filed { 1 } else { 0 }; }
        if !oversize_out.is_null() { *oversize_out = if oversize { 1 } else { 0 }; }
        if !x0_out.is_null() { *x0_out = x0; }
        if !y0_out.is_null() { *y0_out = y0; }
        if !x1_out.is_null() { *x1_out = x1; }
        if !y1_out.is_null() { *y1_out = y1; }
    }
}

/// Run a full 2D DDA ray-segment query across the verified `HitGrid` in a single FFI call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hit_grid_query(
    g: *mut HitGrid,
    from_x: f32,
    from_y: f32,
    to_x: f32,
    to_y: f32,
    mut cx: i32,
    mut cy: i32,
    ex: i32,
    ey: i32,
    out: *mut i32,
    cap: i32,
) -> i32 {
    if g.is_null() {
        return 0;
    }
    let grid = unsafe { &mut *g };
    let buf = if out.is_null() || cap <= 0 {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(out, cap as usize) }
    };

    let mut n = grid.begin_query(buf);
    let dx = to_x - from_x;
    let dy = to_y - from_y;
    let sx = if dx > 0.0 { 1 } else { -1 };
    let sy = if dy > 0.0 { 1 } else { -1 };
    let adx = abs_f32(dx);
    let ady = abs_f32(dy);
    let mut tx = if adx < 1e-12 {
        f32::MAX
    } else {
        (((if dx > 0.0 { cx + 1 } else { cx }) as f32 * CELL_SIZE) - from_x) / dx
    };
    let mut ty = if ady < 1e-12 {
        f32::MAX
    } else {
        (((if dy > 0.0 { cy + 1 } else { cy }) as f32 * CELL_SIZE) - from_y) / dy
    };
    let step_x = if adx < 1e-12 { f32::MAX } else { CELL_SIZE / adx };
    let step_y = if ady < 1e-12 { f32::MAX } else { CELL_SIZE / ady };

    let mut guard = MAX_QUERY;
    while guard > 0 {
        guard -= 1;
        n = grid.gather_cell(cx, cy, buf, n);
        if n >= buf.len() {
            grid.note_truncated();
            break;
        }
        if cx == ex && cy == ey {
            break;
        }
        if tx <= ty {
            if tx > 1.0 {
                break;
            }
            cx = cx.wrapping_add(sx);
            tx += step_x;
        } else {
            if ty > 1.0 {
                break;
            }
            cy = cy.wrapping_add(sy);
            ty += step_y;
        }
    }
    n as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::db::hit_grid::{FILE_CELLS, FILE_OVERSIZE, FILE_UNCHANGED};

    #[test]
    fn ffi_hit_grid_roundtrip() {
        unsafe {
            let g = cxrs_hit_grid_new(64);
            assert!(!g.is_null());
            assert_eq!(cxrs_hit_grid_file_rect(g, 3, 0, 0, 1, 1), FILE_CELLS);
            assert_eq!(cxrs_hit_grid_file_rect(g, 3, 0, 0, 1, 1), FILE_UNCHANGED);
            assert_eq!(cxrs_hit_grid_file_rect(g, 7, 0, 0, 20, 20), FILE_OVERSIZE);

            let mut out = [0i32; 8];
            let n = cxrs_hit_grid_query(g, 1.0, 1.0, 15.0, 15.0, 0, 0, 1, 1, out.as_mut_ptr(), 8);
            assert_eq!(n, 2);
            assert_eq!(out[0], 7);
            assert_eq!(out[1], 3);

            cxrs_hit_grid_remove(g, 3);
            cxrs_hit_grid_remove(g, 7);
            assert_eq!(cxrs_hit_grid_entries(g), 0);
            assert_eq!(cxrs_hit_grid_oversize(g), 0);
            cxrs_hit_grid_free(g);
        }
    }
}
