//! FFI exports of the player's own groups of items (`cx_host::services::hud::item_groups`) for
//! `managed/Framework/RustHost.ItemGroups.cs`.

use alloc::boxed::Box;

use cx_host::services::hud::chat_filter::FilterKind;
use cx_host::services::hud::item_groups::ItemGroups;

use super::arrange::{give, text};

/// The groups of a saved text (`ItemGroups::load`), for `cxrs_item_groups_free` to free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_load(saved: *const u8, len: usize) -> *mut ItemGroups {
    Box::into_raw(Box::new(ItemGroups::load(unsafe { text(saved, len) })))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_free(h: *mut ItemGroups) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

/// The groups as `cx.cfg` holds them; returns the text's length, which is over `cap` when it did not fit.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_save(h: *const ItemGroups, dst: *mut u8, cap: usize) -> usize {
    unsafe { h.as_ref().map_or(0, |all| give(&all.save(), dst, cap)) }
}

/// The new group's number, -1 when there is no room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_add(h: *mut ItemGroups) -> i32 {
    unsafe { h.as_mut() }.and_then(ItemGroups::add).map_or(-1, |n| n as i32)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_remove(h: *mut ItemGroups, group: usize) {
    if let Some(all) = unsafe { h.as_mut() } {
        all.remove(group);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_rename(h: *mut ItemGroups, group: usize, name: *const u8, len: usize) {
    if let Some(all) = unsafe { h.as_mut() } {
        all.rename(group, unsafe { text(name, len) });
    }
}

/// The group's name; returns its length, 0 when there is no such group.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_name(h: *const ItemGroups, group: usize, dst: *mut u8, cap: usize) -> usize {
    unsafe { h.as_ref().map_or(0, |all| give(all.name(group), dst, cap)) }
}

/// The group's `nth` text of `kind` (a `FilterKind`), or with `wrong` what is wrong with it; returns the length, 0 past the last
/// text, and when nothing is wrong.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_rule(
    h: *const ItemGroups,
    group: usize,
    kind: i32,
    nth: usize,
    wrong: u8,
    dst: *mut u8,
    cap: usize,
) -> usize {
    let rule = unsafe { h.as_ref() }.zip(FilterKind::from_i32(kind)).and_then(|(all, kind)| all.rule(group, kind, nth));
    rule.map_or(0, |(is, why)| unsafe { give(if wrong != 0 { why } else { is }, dst, cap) })
}

/// `ItemGroups::set_rule`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_set_rule(h: *mut ItemGroups, group: usize, kind: i32, nth: usize, to: *const u8, len: usize) {
    if let (Some(all), Some(kind)) = (unsafe { h.as_mut() }, FilterKind::from_i32(kind)) {
        all.set_rule(group, kind, nth, unsafe { text(to, len) });
    }
}

/// `ItemGroups::bits` of an item's name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_item_groups_bits(h: *const ItemGroups, name: *const u8, len: usize) -> u32 {
    unsafe { h.as_ref().map_or(0, |all| all.bits(text(name, len))) }
}

#[cfg(test)]
mod tests {
    use core::ptr::{null, null_mut};

    use super::*;

    #[test]
    fn groups_are_made_matched_and_saved_through_the_exports() {
        let mut out = [0u8; 128];
        unsafe {
            let h = cxrs_item_groups_load(null(), 0);
            assert_eq!((cxrs_item_groups_add(h), cxrs_item_groups_add(h)), (0, 1));
            cxrs_item_groups_rename(h, 0, b"Heal".as_ptr(), 4);
            assert_eq!((cxrs_item_groups_name(h, 0, out.as_mut_ptr(), 128), &out[..4]), (4, &b"Heal"[..]));
            cxrs_item_groups_set_rule(h, 0, 4, 0, b"rope".as_ptr(), 4);
            cxrs_item_groups_set_rule(h, 0, 0, 0, b"(".as_ptr(), 1);
            cxrs_item_groups_set_rule(h, 0, 9, 0, b"x".as_ptr(), 1);
            assert_eq!((cxrs_item_groups_bits(h, b"ROPE".as_ptr(), 4), cxrs_item_groups_bits(h, b"(".as_ptr(), 1)), (1 << 8, 0));
            assert_eq!((cxrs_item_groups_rule(h, 0, 4, 0, 0, out.as_mut_ptr(), 128), &out[..4]), (4, &b"rope"[..]));
            assert_eq!([(4, 0, 1), (4, 1, 0), (9, 0, 0)].map(|(k, n, w)| cxrs_item_groups_rule(h, 0, k, n, w, out.as_mut_ptr(), 128)), [0; 3]);
            assert_ne!(cxrs_item_groups_rule(h, 0, 0, 0, 1, out.as_mut_ptr(), 128), 0, "not a regular expression");
            cxrs_item_groups_remove(h, 1);
            let len = cxrs_item_groups_save(h, null_mut(), 0);
            assert_eq!(cxrs_item_groups_save(h, out.as_mut_ptr(), 128), len);
            assert_eq!(&out[..len], b"0.name=Heal\n0.0=is:rope\n0.1=regex:(\n");
            cxrs_item_groups_free(h);
            let h = cxrs_item_groups_load(out.as_ptr(), len);
            assert_eq!(cxrs_item_groups_bits(h, b"rope".as_ptr(), 4), 1 << 8);
            cxrs_item_groups_free(h);
        }
    }

    #[test]
    fn no_groups_are_no_groups() {
        unsafe {
            cxrs_item_groups_free(null_mut());
            cxrs_item_groups_remove(null_mut(), 0);
            cxrs_item_groups_rename(null_mut(), 0, null(), 0);
            cxrs_item_groups_set_rule(null_mut(), 0, 0, 0, null(), 0);
            assert_eq!(cxrs_item_groups_add(null_mut()), -1);
            assert_eq!(cxrs_item_groups_save(null(), null_mut(), 0), 0);
            assert_eq!(cxrs_item_groups_name(null(), 0, null_mut(), 0), 0);
            assert_eq!(cxrs_item_groups_rule(null(), 0, 0, 0, 0, null_mut(), 0), 0);
            assert_eq!(cxrs_item_groups_bits(null(), null(), 0), 0);
        }
    }
}
