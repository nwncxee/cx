//! FFI exports of the backpack sort (`cx_core::services::arrange`, `cx_host::services::hud::arrange`) for
//! `managed/Framework/RustHost.Arrange.cs`.

use core::{ptr, slice};

use cx_core::services::arrange::{self as core_sort, HOME_MAX, Home, PAGES, SORT_END_CHANGED, SORT_MAX, SORT_OFF, SortFacts, SortHow, SortItem, SortRun};
use cx_core::services::inventory::InvRect;
use cx_core::services::transfer::STEP_DONE;
use cx_host::services::hud::arrange as host;

use super::inventory::checked_inv_rects;
use crate::bytes_from_raw;

unsafe fn items<'a>(at: *mut SortItem, count: usize) -> Option<&'a mut [SortItem]> {
    if count == 0 {
        return Some(&mut []);
    }
    if at.is_null() || !at.is_aligned() || count > SORT_MAX {
        return None;
    }
    Some(unsafe { slice::from_raw_parts_mut(at, count) })
}

unsafe fn homes<'a>(at: *mut Home, count: usize) -> &'a mut [Home] {
    if at.is_null() || !at.is_aligned() || count == 0 || count > HOME_MAX {
        return &mut [];
    }
    unsafe { slice::from_raw_parts_mut(at, count) }
}

pub(super) unsafe fn text<'a>(at: *const u8, len: usize) -> &'a str {
    core::str::from_utf8(unsafe { bytes_from_raw(at, len) }).unwrap_or("")
}

/// Copy `text` to `dst` when it fits `cap` bytes; returns its length either way.
pub(super) unsafe fn give(text: &str, dst: *mut u8, cap: usize) -> usize {
    if !dst.is_null() && text.len() <= cap {
        unsafe { ptr::copy_nonoverlapping(text.as_ptr(), dst, text.len()) };
    }
    text.len()
}

/// `all` into `home`, an array of `HOME_MAX`; returns how many.
unsafe fn store(all: &[Home], home: *mut Home) -> usize {
    if home.is_null() || !home.is_aligned() || all.len() > HOME_MAX {
        return 0;
    }
    unsafe { ptr::copy_nonoverlapping(all.as_ptr(), home, all.len()) };
    all.len()
}

/// `PAGES` numbers at `roles`.
unsafe fn page_roles(roles: *const u32) -> Option<[u32; PAGES]> {
    (!roles.is_null() && roles.is_aligned()).then(|| core::array::from_fn(|p| unsafe { *roles.add(p) }))
}

/// `name_key` into the item at `at`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_sort_name(at: *mut SortItem, name: *const u8, len: usize) {
    if let Some(item) = unsafe { at.as_mut() } {
        (item.name, item.name_hash) = core_sort::name_key(unsafe { bytes_from_raw(name, len) });
    }
}

/// The facts of each of `count` items, into `out`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_sort_facts(oids: *const u32, count: usize, out: *mut SortFacts) {
    if oids.is_null() || !oids.is_aligned() || out.is_null() || !out.is_aligned() || count == 0 || count > SORT_MAX {
        return;
    }
    host::item_facts(unsafe { slice::from_raw_parts(oids, count) }, unsafe { slice::from_raw_parts_mut(out, count) });
}

/// `SortRun::start`; `roles` points at `PAGES` numbers. No `how` is the default one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_sort_start(
    run: *mut SortRun,
    only: i32,
    pages: i32,
    roles: *const u32,
    homes_only: u8,
    how: *const SortHow,
) {
    if let (Some(run), Some(roles)) = (unsafe { run.as_mut() }, unsafe { page_roles(roles) }) {
        run.start(only, pages, roles, homes_only != 0, unsafe { how.as_ref() }.copied().unwrap_or_default());
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_sort_halt(run: *mut SortRun) {
    if let Some(run) = unsafe { run.as_mut() } {
        run.halt();
    }
}

/// `SortRun::plan`; it writes to the places what it learned of their items.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_sort_plan(run: *mut SortRun, at: *mut SortItem, count: usize, home: *mut Home, home_count: usize) -> i32 {
    let (Some(run), Some(items)) = (unsafe { run.as_mut() }, unsafe { items(at, count) }) else {
        return 0;
    };
    run.plan(items, unsafe { homes(home, home_count) })
}

/// `SortRun::step`; `out` takes the item's index and the cell, the page as its row, or the other item's index as its column. Lists
/// it cannot take end the run.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_sort_step(
    run: *mut SortRun,
    at: *mut SortItem,
    count: usize,
    rects: *const InvRect,
    rect_count: usize,
    streamed: i32,
    seen: u8,
    answer: u8,
    stack: i32,
    now_ms: i64,
    pace_ms: i64,
    out: *mut [i32; 3],
) -> u8 {
    let Some(run) = (unsafe { run.as_mut() }) else {
        return STEP_DONE;
    };
    let (Some(items), Some(now)) = (unsafe { items(at, count) }, unsafe { checked_inv_rects(rects, rect_count) }) else {
        (run.phase, run.end) = (SORT_OFF, SORT_END_CHANGED);
        return STEP_DONE;
    };
    let (act, index, x, row) = run.step(items, now, streamed, seen, answer, stack, now_ms, pace_ms);
    if let Some(out) = unsafe { out.as_mut() } {
        *out = [index, x, row];
    }
    act
}

/// `meet`: the `count` places at `home` learn the ids of the items that are in them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_homes_meet(home: *mut Home, count: usize, at: *mut SortItem, item_count: usize) {
    if let Some(items) = unsafe { items(at, item_count) } {
        core_sort::meet(unsafe { homes(home, count) }, items);
    }
}

/// `lock` over the `count` places at `home`, an array of `HOME_MAX`; returns how many there are then.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_homes_lock(home: *mut Home, count: usize, at: *mut SortItem, item_count: usize) -> usize {
    let mut all = unsafe { homes(home, count) }.to_vec();
    if let Some(items) = unsafe { items(at, item_count) } {
        core_sort::lock(&mut all, items);
    }
    unsafe { store(&all, home) }
}

/// `toggle` of the one item at `at` over the `count` places at `home`, an array of `HOME_MAX`; returns how many there are then.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_homes_toggle(home: *mut Home, count: usize, at: *const SortItem) -> usize {
    let mut all = unsafe { homes(home, count) }.to_vec();
    if let Some(item) = unsafe { at.as_ref() } {
        core_sort::toggle(&mut all, item);
    }
    unsafe { store(&all, home) }
}

/// `unlock_at` over the `count` places at `home`; returns how many are left.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_homes_unlock_at(home: *mut Home, count: usize, x: i32, y: i32) -> usize {
    let mut all = unsafe { homes(home, count) }.to_vec();
    core_sort::unlock_at(&mut all, x, y);
    unsafe { store(&all, home) }
}

/// `unlock` over the `count` places at `home`; returns how many are left.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_homes_unlock(home: *mut Home, count: usize, page: i32) -> usize {
    let mut all = unsafe { homes(home, count) }.to_vec();
    core_sort::unlock(&mut all, page);
    unsafe { store(&all, home) }
}

/// The places as `cx.cfg` holds them; returns the text's length, which is over `cap` when it did not fit.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_homes_encode(home: *mut Home, count: usize, dst: *mut u8, cap: usize) -> usize {
    unsafe { give(&core_sort::encode_homes(homes(home, count)), dst, cap) }
}

/// The places of a saved text, into `home`, an array of `HOME_MAX`; returns how many.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_homes_decode(saved: *const u8, len: usize, home: *mut Home) -> usize {
    unsafe { store(&core_sort::decode_homes(text(saved, len)), home) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_role_toggle(role: u32, bit: u32) -> u32 {
    core_sort::toggle_role(role, bit)
}

/// What the pages are for (`PAGES` numbers at `roles`) as `cx.cfg` holds it; returns the text's length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_roles_encode(roles: *const u32, dst: *mut u8, cap: usize) -> usize {
    unsafe { page_roles(roles) }.map_or(0, |roles| unsafe { give(&core_sort::encode_roles(&roles), dst, cap) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_roles_decode(saved: *const u8, len: usize, roles: *mut u32) {
    if roles.is_null() || !roles.is_aligned() {
        return;
    }
    for (p, role) in core_sort::decode_roles(unsafe { text(saved, len) }).into_iter().enumerate() {
        unsafe { *roles.add(p) = role };
    }
}

#[cfg(test)]
mod tests {
    use core::mem::{align_of, size_of};

    use cx_core::services::transfer::{STEP_PLAN, STEP_SEND, STEP_WAIT};

    use super::*;

    #[test]
    fn abi_struct_sizes_and_alignments() {
        assert_eq!((size_of::<SortItem>(), align_of::<SortItem>()), (96, 8));
        assert_eq!((size_of::<SortRun>(), align_of::<SortRun>()), (104, 8));
        assert_eq!((size_of::<Home>(), align_of::<Home>()), (28, 4));
        assert_eq!((size_of::<SortFacts>(), align_of::<SortFacts>()), (20, 4));
        assert_eq!((size_of::<SortHow>(), align_of::<SortHow>()), (3, 1));
    }

    #[test]
    fn a_page_is_locked_sorted_and_saved_through_the_exports() {
        let mut home = [Home::default(); HOME_MAX];
        let mut all = [
            SortItem { oid: 1, base: 4, x: 2, y: 0, w: 1, h: 1, ..SortItem::default() },
            SortItem { oid: 2, x: 6, y: 3, w: 1, h: 1, ..SortItem::default() },
        ];
        let (roles, mut run, mut out) = ([0u32; PAGES], SortRun::default(), [0i32; 3]);
        let mut saved = [0u8; 64];
        unsafe {
            let n = cxrs_inv_homes_lock(home.as_mut_ptr(), 0, all.as_mut_ptr(), 1);
            assert_eq!((n, home[0].x, home[0].base), (1, 2, 4));
            let len = cxrs_inv_homes_encode(home.as_mut_ptr(), n, saved.as_mut_ptr(), saved.len());
            assert_eq!(&saved[..len], b"2.0.1.1.4.0");
            assert_eq!(cxrs_inv_homes_encode(home.as_mut_ptr(), n, saved.as_mut_ptr(), 3), len, "too small: the length it needs");
            assert_eq!(cxrs_inv_homes_decode(saved.as_ptr(), len, home.as_mut_ptr()), 1);

            assert_eq!(home[0].oid, 0);
            cxrs_inv_homes_meet(home.as_mut_ptr(), 1, all.as_mut_ptr(), 2);
            assert_eq!(home[0].oid, 1);

            let mut now = [InvRect { oid: 1, x: 2, y: 0, w: 1, h: 1 }, InvRect { oid: 2, x: 6, y: 3, w: 1, h: 1 }];
            let step = |run: &mut SortRun, all: &mut [SortItem], now: &[InvRect], answer, ms, out: &mut [i32; 3]| {
                cxrs_inv_sort_step(run, all.as_mut_ptr(), all.len(), now.as_ptr(), now.len(), 0, 1, answer, 0, ms, 0, out)
            };
            cxrs_inv_sort_start(&mut run, 0, 6, roles.as_ptr(), 0, &SortHow { order: 3, pack: 5, opts: 3 });
            assert_eq!(run.how, SortHow { order: 3, pack: 5, opts: 3 });
            run = SortRun::default();
            cxrs_inv_sort_start(&mut run, 0, 6, roles.as_ptr(), 0, ptr::null());
            assert_eq!(step(&mut run, &mut all, &now, 0, 0, &mut out), STEP_PLAN);
            assert_eq!(cxrs_inv_sort_plan(&mut run, all.as_mut_ptr(), 2, home.as_mut_ptr(), 1), 1, "the locked one stays");
            assert_eq!((all[1].to_x, all[1].to_y, home[0].oid), (0, 0, 1));
            assert_eq!(step(&mut run, &mut all, &now, 0, 1, &mut out), STEP_SEND);
            assert_eq!(out, [1, 0, 0]);
            (now[1].x, now[1].y) = (0, 0);
            assert_eq!(step(&mut run, &mut all, &now, 1, 9, &mut out), STEP_DONE);
            assert_eq!(cxrs_inv_homes_unlock(home.as_mut_ptr(), 1, 0), 0);

            assert_eq!(cxrs_inv_role_toggle(1, 1 << 8), 0x101);
            let mut read = [9u32; PAGES];
            let len = cxrs_inv_roles_encode([1, 0, 128, 3 << 22, 0, 0].as_ptr(), saved.as_mut_ptr(), saved.len());
            cxrs_inv_roles_decode(saved.as_ptr(), len, read.as_mut_ptr());
            assert_eq!(read, [1, 0, 128, 3 << 22, 0, 0]);
            cxrs_inv_sort_name(&mut all[0], b"a".as_ptr(), 1);
            assert_eq!((all[0].name, all[0].name_hash), ([0x61 << 56, 0, 0, 0], 0xe40c_292c));
        }
    }

    #[test]
    fn bad_arguments_sort_nothing() {
        let mut one = [SortItem { oid: 1, w: 1, h: 1, x: 3, ..SortItem::default() }];
        let (roles, mut run) = ([0u32; PAGES], SortRun::default());
        unsafe {
            cxrs_inv_sort_start(ptr::null_mut(), 0, 6, roles.as_ptr(), 0, ptr::null());
            cxrs_inv_sort_name(ptr::null_mut(), ptr::null(), 0);
            cxrs_inv_sort_start(&mut run, 0, 6, ptr::null(), 0, ptr::null());
            assert_eq!(run.phase, SORT_OFF);
            cxrs_inv_sort_halt(ptr::null_mut());
            cxrs_inv_sort_facts(ptr::null(), 1, ptr::null_mut());
            cxrs_inv_roles_decode(ptr::null(), 0, ptr::null_mut());
            assert_eq!(cxrs_inv_sort_plan(ptr::null_mut(), one.as_mut_ptr(), 1, ptr::null_mut(), 0), 0);
            cxrs_inv_sort_start(&mut run, 0, 6, roles.as_ptr(), 0, ptr::null());
            assert_eq!(cxrs_inv_sort_plan(&mut run, one.as_mut_ptr(), SORT_MAX + 1, ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_inv_sort_plan(&mut run, one.as_mut_ptr(), 1, ptr::null_mut(), 5), 1, "no places");
            assert_eq!(cxrs_inv_sort_step(&mut run, one.as_mut_ptr(), 1, ptr::null(), 1, 0, 1, 0, 0, 0, 0, ptr::null_mut()), STEP_DONE);
            assert_eq!((run.phase, run.end), (SORT_OFF, SORT_END_CHANGED), "it does not hang");
            assert_eq!(cxrs_inv_sort_step(&mut run, one.as_mut_ptr(), 0, ptr::null(), 0, 0, 1, 0, 0, 0, 0, ptr::null_mut()), STEP_WAIT);
            assert_eq!(cxrs_inv_sort_step(ptr::null_mut(), one.as_mut_ptr(), 1, ptr::null(), 0, 0, 1, 0, 0, 0, 0, ptr::null_mut()), STEP_DONE);
            assert_eq!(cxrs_inv_homes_decode(ptr::null(), 0, ptr::null_mut()), 0);
            assert_eq!(cxrs_inv_homes_lock(ptr::null_mut(), 0, one.as_mut_ptr(), 1), 0);
            assert_eq!(cxrs_inv_homes_unlock(ptr::null_mut(), 3, 0), 0);
            cxrs_inv_homes_meet(ptr::null_mut(), 3, one.as_mut_ptr(), 1);
            assert_eq!(cxrs_inv_homes_toggle(ptr::null_mut(), 0, ptr::null()), 0);
            assert_eq!(cxrs_inv_homes_unlock_at(ptr::null_mut(), 3, 0, 0), 0);
            assert_eq!(cxrs_inv_roles_encode(ptr::null(), ptr::null_mut(), 0), 0);
        }
    }
}
