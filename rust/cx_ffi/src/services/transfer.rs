//! FFI exports of the inventory's group moves (`cx_core::services::transfer`, `cx_host::services::hud::transfer`) for
//! `managed/Framework/RustHost.Transfer.cs`.

use core::slice;

use cx_core::services::inventory::InvRect;
use cx_core::services::transfer::{GROUP_MAX, GridView, GroupHold, GroupItem, GroupRun, STEP_WAIT, place_group};
use cx_host::services::hud::transfer as host;

use super::inventory::checked_inv_rects;

/// A [`GridView`] as C# passes it.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct GridArg {
    pub rects: *const InvRect,
    pub count: usize,
    pub cols: i32,
    pub rows: i32,
    pub pages: i32,
    pub seen: u8,
    pub is_bag: u8,
    pub _pad: [u8; 2],
}

unsafe fn grid<'a>(arg: *const GridArg) -> Option<GridView<'a>> {
    if arg.is_null() || !arg.is_aligned() {
        return None;
    }
    let a = unsafe { *arg };
    if !(1..=64).contains(&a.cols) || !(1..=64).contains(&a.rows) || !(1..=255).contains(&a.pages) {
        return None;
    }
    let rects = unsafe { checked_inv_rects(a.rects, a.count) }?;
    Some(GridView { rects, cols: a.cols, rows: a.rows, pages: a.pages, seen: a.seen != 0, is_bag: a.is_bag != 0 })
}

unsafe fn group<'a>(ptr: *mut GroupItem, count: usize) -> Option<&'a mut [GroupItem]> {
    if ptr.is_null() || !ptr.is_aligned() || count == 0 || count > GROUP_MAX {
        return None;
    }
    let items = unsafe { slice::from_raw_parts_mut(ptr, count) };
    let sane = |it: &GroupItem| {
        (0..=64).contains(&it.x)
            && (0..=100_000).contains(&it.y)
            && (-64..=64).contains(&it.to_x)
            && (-100_000..=100_000).contains(&it.to_y)
            && (1..=64).contains(&it.w)
            && (1..=64).contains(&it.h)
    };
    items.iter().all(sane).then_some(items)
}

/// `place_group`: where the held items land; `over_x` negative when the drop names no cell. Returns how many land.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_group_place(
    items: *mut GroupItem,
    count: usize,
    hold: *const GroupHold,
    over_x: i32,
    over_y: i32,
    dest: *const GridArg,
    page: i32,
    same: u8,
) -> i32 {
    let (Some(items), Some(dest)) = (unsafe { group(items, count) }, unsafe { grid(dest) }) else {
        return 0;
    };
    if hold.is_null() || !hold.is_aligned() {
        return 0;
    }
    let hold = unsafe { *hold };
    if !(0..=255).contains(&hold.from_page)
        || !(1..=64).contains(&hold.from_cols)
        || !(1..=64).contains(&hold.from_rows)
        || !(-64..=64).contains(&hold.grab_x)
        || !(-64..=64).contains(&hold.grab_y)
    {
        return 0;
    }
    let over = (over_x >= 0).then_some((over_x.min(64), over_y.clamp(0, 64)));
    place_group(items, &hold, over, &dest, page, same != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_group_start(run: *mut GroupRun, hop: u8) {
    if let Some(run) = unsafe { run.as_mut() } {
        run.start(hop != 0);
    }
}

/// `GroupRun::halt`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_group_halt(run: *mut GroupRun, items: *mut GroupItem, count: usize) {
    if let (Some(run), Some(items)) = (unsafe { run.as_mut() }, unsafe { group(items, count) }) {
        run.halt(items);
    }
}

/// `GroupRun::step`; `out_index` is the item to send, -1 when there is none.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_group_step(
    run: *mut GroupRun,
    items: *mut GroupItem,
    count: usize,
    src: *const GridArg,
    dst: *const GridArg,
    same: u8,
    answer: u8,
    now_ms: i64,
    pace_ms: i64,
    out_index: *mut i32,
) -> u8 {
    if let Some(out) = unsafe { out_index.as_mut() } {
        *out = -1;
    }
    let (Some(items), Some(src), Some(dst)) = (unsafe { group(items, count) }, unsafe { grid(src) }, unsafe { grid(dst) }) else {
        return STEP_WAIT;
    };
    let Some(run) = (unsafe { run.as_mut() }) else {
        return STEP_WAIT;
    };
    let (act, index) = run.step(items, &src, &dst, same != 0, answer, now_ms, pace_ms);
    if let Some(out) = unsafe { out_index.as_mut() } {
        *out = index;
    }
    act
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_move_watch(oid: u32) {
    host::watch_move(oid);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_move_answer() -> u8 {
    host::move_answer()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_move_pace_ms(asked_ms: i64) -> i64 {
    host::move_pace_ms(asked_ms)
}

#[cfg(test)]
mod tests {
    use core::mem::{align_of, size_of};
    use core::ptr;

    use cx_core::services::transfer::{ITEM_LANDS, STEP_DONE, STEP_LIFT, STEP_SEND};

    use super::*;

    #[test]
    fn abi_struct_sizes_and_alignments() {
        assert_eq!((size_of::<GroupItem>(), align_of::<GroupItem>()), (32, 4));
        assert_eq!((size_of::<GroupHold>(), align_of::<GroupHold>()), (24, 4));
        assert_eq!((size_of::<GroupRun>(), align_of::<GroupRun>()), (32, 8));
        assert_eq!((size_of::<GridArg>(), align_of::<GridArg>()), (32, 8));
    }

    #[test]
    fn a_group_is_placed_and_moved_through_the_exports() {
        let src = [InvRect { oid: 7, x: 2, y: 1, w: 1, h: 2 }];
        let grid = |rects: &[InvRect]| GridArg { rects: rects.as_ptr(), count: rects.len(), cols: 7, rows: 5, pages: 1, seen: 1, is_bag: 0, _pad: [0; 2] };
        let mut items = [GroupItem { oid: 7, x: 2, y: 1, w: 1, h: 2, ..GroupItem::default() }];
        let hold = GroupHold { from_cols: 7, from_rows: 5, whole_page: 1, ..GroupHold::default() };
        let (from, to, landed) = (grid(&src), grid(&[]), [InvRect { oid: 7, x: 2, y: 1, w: 1, h: 2 }]);
        let mut run = GroupRun::default();
        let mut index = 9;
        unsafe {
            assert_eq!(cxrs_inv_group_place(items.as_mut_ptr(), 1, &hold, -1, 0, &to, 0, 0), 1);
            assert_eq!((items[0].to_x, items[0].to_y, items[0].state), (2, 1, ITEM_LANDS));
            cxrs_inv_group_start(&mut run, 0);
            assert_eq!(cxrs_inv_group_step(&mut run, items.as_mut_ptr(), 1, &from, &to, 0, 0, 0, 0, &mut index), STEP_SEND);
            assert_eq!(index, 0);
            let (gone, shown) = (grid(&[]), grid(&landed));
            assert_eq!(cxrs_inv_group_step(&mut run, items.as_mut_ptr(), 1, &gone, &shown, 0, 0, 16, 0, &mut index), STEP_DONE);
            assert_eq!((index, run.moved), (-1, 1));

            items[0].state = ITEM_LANDS;
            cxrs_inv_group_start(&mut run, 1);
            assert_eq!(cxrs_inv_group_step(&mut run, items.as_mut_ptr(), 1, &from, &to, 0, 0, 0, 0, &mut index), STEP_LIFT);
            cxrs_inv_group_halt(&mut run, items.as_mut_ptr(), 1);
            assert_eq!(run.halted, 1);
        }
    }

    #[test]
    fn bad_arguments_move_nothing() {
        let good = GridArg { rects: ptr::null(), count: 0, cols: 7, rows: 5, pages: 1, seen: 1, is_bag: 0, _pad: [0; 2] };
        let hold = GroupHold { from_cols: 7, from_rows: 5, ..GroupHold::default() };
        let mut item = [GroupItem { oid: 1, w: 1, h: 1, ..GroupItem::default() }];
        let mut run = GroupRun::default();
        unsafe {
            cxrs_inv_group_start(ptr::null_mut(), 0);
            cxrs_inv_group_halt(ptr::null_mut(), item.as_mut_ptr(), 1);
            cxrs_inv_group_halt(&mut run, ptr::null_mut(), 1);
            assert_eq!(cxrs_inv_group_place(ptr::null_mut(), 1, &hold, 0, 0, &good, 0, 0), 0);
            assert_eq!(cxrs_inv_group_place(item.as_mut_ptr(), 1, ptr::null(), 0, 0, &good, 0, 0), 0);
            assert_eq!(cxrs_inv_group_place(item.as_mut_ptr(), 1, &hold, 0, 0, ptr::null(), 0, 0), 0);
            assert_eq!(cxrs_inv_group_place(item.as_mut_ptr(), GROUP_MAX + 1, &hold, 0, 0, &good, 0, 0), 0);
            for bad in [GridArg { cols: 0, ..good }, GridArg { rows: 65, ..good }, GridArg { pages: 256, ..good }, GridArg { count: 1, ..good }] {
                assert_eq!(cxrs_inv_group_place(item.as_mut_ptr(), 1, &hold, 0, 0, &bad, 0, 0), 0);
            }
            assert_eq!(cxrs_inv_group_place(item.as_mut_ptr(), 1, &GroupHold { from_rows: 0, ..hold }, 0, 0, &good, 0, 0), 0);
            item[0].w = 0;
            assert_eq!(cxrs_inv_group_place(item.as_mut_ptr(), 1, &hold, 0, 0, &good, 0, 0), 0);
            assert_eq!(cxrs_inv_group_step(&mut run, item.as_mut_ptr(), 1, &good, &good, 0, 0, 0, 0, ptr::null_mut()), STEP_WAIT);
        }
    }
}
