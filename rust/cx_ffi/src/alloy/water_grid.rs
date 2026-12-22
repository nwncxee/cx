//! C ABI over the water box grid (`cx_core::alloy::sims::water_grid`, `managed/Framework/RustHost.WaterGrid.cs`).

use cx_core::alloy::sims::fluid_water::WaterSliceBand;
use cx_core::alloy::sims::water_grid::{WaterGridHead, water_grid_build};

use super::fluid_water::{slice_from_raw, slice_from_raw_mut};

/// File `count` boxes grown by `pad`. Returns the entries that takes, which is more than `items_len` when nothing
/// was filed for want of room, or -1 on a bad pointer or a `starts` of the wrong length.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_water_grid_build(
    boxes: *const WaterSliceBand,
    count: u32,
    pad: f32,
    starts: *mut u32,
    starts_len: u32,
    items: *mut u32,
    items_len: u32,
    out_head: *mut WaterGridHead,
) -> i64 {
    if out_head.is_null() || !out_head.is_aligned() {
        return -1;
    }
    let (Some(b), Some(s), Some(i)) = (
        unsafe { slice_from_raw(boxes, count as usize) },
        unsafe { slice_from_raw_mut(starts, starts_len as usize) },
        unsafe { slice_from_raw_mut(items, items_len as usize) },
    ) else {
        return -1;
    };
    let Some((head, need)) = water_grid_build(b, pad, s, i) else {
        return -1;
    };
    unsafe { out_head.write(head) };
    i64::try_from(need).unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::ptr::{null, null_mut};
    use cx_core::alloy::sims::water_grid::WATER_GRID_STARTS;

    #[test]
    fn water_grid_export_guards_pointers_and_asks_for_room() {
        let sea = WaterSliceBand { min_x: 0.0, max_x: 64.0, min_y: 0.0, max_y: 64.0, water_z: 0.0 };
        let mut starts = vec![0u32; WATER_GRID_STARTS];
        let mut items = vec![9u32; 4096];
        let mut head = WaterGridHead::default();
        let (s, sl, i) = (starts.as_mut_ptr(), WATER_GRID_STARTS as u32, items.as_mut_ptr());
        unsafe {
            assert_eq!(cxrs_water_grid_build(null(), 1, 0.0, s, sl, i, 4096, &raw mut head), -1);
            assert_eq!(cxrs_water_grid_build(&raw const sea, 1, 0.0, null_mut(), sl, i, 4096, &raw mut head), -1);
            assert_eq!(cxrs_water_grid_build(&raw const sea, 1, 0.0, s, sl - 1, i, 4096, &raw mut head), -1);
            assert_eq!(cxrs_water_grid_build(&raw const sea, 1, 0.0, s, sl, i, 4096, null_mut()), -1);
            let need = cxrs_water_grid_build(&raw const sea, 1, 0.0, s, sl, null_mut(), 0, &raw mut head);
            assert!(need > 3000 && need <= 4096);
            assert_eq!(cxrs_water_grid_build(&raw const sea, 1, 0.0, s, sl, i, 4096, &raw mut head), need);
        }
        let c = head.cell(32.0, 32.0).unwrap();
        assert_eq!(&items[starts[c] as usize..starts[c + 1] as usize], &[0]);
    }
}
