//! C ABI over the dry hull finder (`cx_core::alloy::sims::fluid_hull`, `managed/Framework/RustHost.FluidHull.cs`).

use alloc::boxed::Box;

use cx_core::alloy::sims::fluid_hull::HullStore;
use cx_core::alloy::sims::fluid_water::WaterSliceBand;

use super::fluid_water::{slice_from_raw, slice_from_raw_mut};

#[inline]
unsafe fn store<'a>(ptr: *mut HullStore) -> Option<&'a mut HullStore> {
    if ptr.is_null() || !ptr.is_aligned() {
        return None;
    }
    Some(unsafe { &mut *ptr })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fluid_hulls_new() -> *mut HullStore {
    Box::into_raw(Box::new(HullStore::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_hulls_free(ptr: *mut HullStore) {
    if !ptr.is_null() && ptr.is_aligned() {
        unsafe { drop(Box::from_raw(ptr)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_hulls_clear(ptr: *mut HullStore) {
    if let Some(s) = unsafe { store(ptr) } {
        s.clear();
    }
}

/// Start one capture over `count` water surfaces.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_hulls_begin_pass(
    ptr: *mut HullStore,
    water: *const WaterSliceBand,
    count: u32,
) {
    let Some(s) = (unsafe { store(ptr) }) else {
        return;
    };
    s.begin_pass(unsafe { slice_from_raw(water, count as usize) }.unwrap_or(&[]));
}

/// Open one object. `1` when its cached patch still holds, which needs no meshes and no commit.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_hulls_begin_object(ptr: *mut HullStore, key: u64, sig: u64) -> u8 {
    match unsafe { store(ptr) } {
        Some(s) => u8::from(s.begin_object(key, sig)),
        None => 0,
    }
}

/// Add one mesh of the open object. `0` on a malformed mesh or pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_hulls_add_mesh(
    ptr: *mut HullStore,
    verts: *const f32,
    vert_stride_floats: u32,
    vert_count: u32,
    indices: *const u16,
    index_count: u32,
    model_4x4: *const f32,
) -> u8 {
    let Some(s) = (unsafe { store(ptr) }) else {
        return 0;
    };
    let Some(floats) = (vert_count as usize).checked_mul(vert_stride_floats as usize) else {
        return 0;
    };
    let (Some(v), Some(i), Some(m)) = (
        unsafe { slice_from_raw(verts, floats) },
        unsafe { slice_from_raw(indices, index_count as usize) },
        unsafe { slice_from_raw(model_4x4, 16) },
    ) else {
        return 0;
    };
    let mut model = [0.0f32; 16];
    model.copy_from_slice(m);
    u8::from(s.add_mesh(v, vert_stride_floats as usize, vert_count as usize, i, &model))
}

/// Close the open object and cache its patch. `1` when it is a hull.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_hulls_commit(ptr: *mut HullStore, key: u64, sig: u64, riding: u8) -> u8 {
    match unsafe { store(ptr) } {
        Some(s) => u8::from(s.commit(key, sig, riding != 0)),
        None => 0,
    }
}

/// Compose this pass's hulls into the hull map and the wall-slice mask; returns how many touch the window.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fluid_hulls_compose(
    ptr: *mut HullStore,
    obs_ox: f32,
    obs_oy: f32,
    obs_span: f32,
    map_res: u32,
    map: *mut u8,
    map_len: u32,
    wall_res: u32,
    walls: *mut u8,
    walls_len: u32,
) -> u32 {
    let Some(s) = (unsafe { store(ptr) }) else {
        return 0;
    };
    let (Some(m), Some(w)) = (
        unsafe { slice_from_raw_mut(map, map_len as usize) },
        unsafe { slice_from_raw_mut(walls, walls_len as usize) },
    ) else {
        return 0;
    };
    s.compose(obs_ox, obs_oy, obs_span, map_res as usize, m, wall_res as usize, w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::ptr::{null, null_mut};

    #[test]
    fn hull_exports_guard_pointers_and_find_a_boat() {
        // an open box: floor at -0.3 m, sides to +0.3 m
        let v: [f32; 24] = [
            3.0, 3.0, -0.3, 5.0, 3.0, -0.3, 5.0, 5.0, -0.3, 3.0, 5.0, -0.3, //
            3.0, 3.0, 0.3, 5.0, 3.0, 0.3, 5.0, 5.0, 0.3, 3.0, 5.0, 0.3,
        ];
        let i: [u16; 30] = [
            0, 1, 2, 0, 2, 3, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7,
        ];
        let id: [f32; 16] =
            [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        // Miri makes the same calls over a sea too low to float the box: finding a boat is safe code, and a minute and a
        // half of it interpreted
        let floats = !cfg!(miri);
        let water_z = if floats { 0.0 } else { -9.0 };
        let sea = WaterSliceBand { min_x: -9.0, max_x: 19.0, min_y: -9.0, max_y: 19.0, water_z };
        let mut map = vec![0u8; 64 * 64 * 2];
        let mut walls = vec![0u8; 32 * 32];
        let (ml, wl) = (map.len() as u32, walls.len() as u32);
        unsafe {
            cxrs_fluid_hulls_free(null_mut());
            cxrs_fluid_hulls_clear(null_mut());
            cxrs_fluid_hulls_begin_pass(null_mut(), &raw const sea, 1);
            assert_eq!(cxrs_fluid_hulls_begin_object(null_mut(), 1, 1), 0);
            assert_eq!(cxrs_fluid_hulls_commit(null_mut(), 1, 1, 0), 0);

            let s = cxrs_fluid_hulls_new();
            cxrs_fluid_hulls_begin_pass(s, null(), 1);
            cxrs_fluid_hulls_begin_pass(s, &raw const sea, 1);
            assert_eq!(cxrs_fluid_hulls_begin_object(s, 1, 1), 0);
            assert_eq!(cxrs_fluid_hulls_add_mesh(s, null(), 3, 8, i.as_ptr(), 30, id.as_ptr()), 0);
            assert_eq!(cxrs_fluid_hulls_add_mesh(s, v.as_ptr(), 3, 8, i.as_ptr(), 30, null()), 0);
            assert_eq!(cxrs_fluid_hulls_add_mesh(s, v.as_ptr(), 3, 8, i.as_ptr(), 30, id.as_ptr()), 1);
            assert_eq!(cxrs_fluid_hulls_commit(s, 1, 1, 0), u8::from(floats));
            assert_eq!(cxrs_fluid_hulls_begin_object(s, 1, 1), 1);
            let w = walls.as_mut_ptr();
            assert_eq!(cxrs_fluid_hulls_compose(s, 0.0, 0.0, 8.0, 64, null_mut(), ml, 32, w, wl), 0);
            assert_eq!(cxrs_fluid_hulls_compose(s, 0.0, 0.0, 8.0, 64, map.as_mut_ptr(), 9, 32, w, wl), 0);
            assert_eq!(cxrs_fluid_hulls_compose(s, 0.0, 0.0, 8.0, 64, map.as_mut_ptr(), ml, 32, w, wl), u32::from(floats));
            cxrs_fluid_hulls_clear(s);
            cxrs_fluid_hulls_free(s);
        }
        if floats {
            assert!(map[(32 * 64 + 32) * 2] > 200);
            assert_eq!(walls[16 * 32 + 16], 1);
        }
    }
}
