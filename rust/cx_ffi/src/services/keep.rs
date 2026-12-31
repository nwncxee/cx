//! FFI exports of the locked places' items (`cx_core::services::keep`, `cx_host::services::hud::keep`) for
//! `managed/Framework/RustHost.Keep.cs`.

use alloc::boxed::Box;
use alloc::string::String;
use core::ffi::c_void;
use core::{mem, ptr, slice};

use cx_core::services::arrange::{HOME_MAX, Home};
use cx_core::services::inventory::InvRect;
use cx_core::services::keep::{self as core_keep, Ghost, Keep, Pack};
use cx_core::services::transfer::STEP_WAIT;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::hud::keep::{self as host, ItemGainedCb, RefusesSaleCb};

use super::inventory::checked_inv_rects;
use crate::bytes_from_raw;
use crate::host::services::with_ffi_host_ctx;

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || mem::size_of::<T>() != mem::size_of::<usize>() {
        return None;
    }
    let p = ptr::with_exposed_provenance::<c_void>(addr);
    Some(unsafe { mem::transmute_copy::<*const c_void, T>(&p) })
}

unsafe fn all<'a, T>(at: *const T, count: usize) -> &'a [T] {
    if at.is_null() || !at.is_aligned() || count == 0 || count > HOME_MAX {
        return &[];
    }
    unsafe { slice::from_raw_parts(at, count) }
}

/// `host::init` with its two callbacks; returns which hooks are in.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_init(hooks: *mut HookManager, frames: *mut FrameHost, refuses: usize, gained: usize) -> u8 {
    let (refuses, gained) = unsafe { (opt_fn::<RefusesSaleCb>(refuses), opt_fn::<ItemGainedCb>(gained)) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| host::init(ctx, refuses, gained)) }.unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_trading() -> u8 {
    u8::from(host::trading())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_trading_forget() {
    host::forget();
}

/// The base item and the properties' number of `oid`; 0 when it is no item.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_item_facts(oid: u32, base: *mut u32, props: *mut u64) -> u8 {
    let (Some(facts), Some(base), Some(props)) = (host::item_facts(oid), unsafe { base.as_mut() }, unsafe { props.as_mut() }) else {
        return 0;
    };
    (*base, *props) = facts;
    1
}

/// `kept`; `here` holds a byte for each place.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_kept(home: *const Home, count: usize, here: *const u8, oid: u32, base: u32, name_hash: u32) -> u8 {
    u8::from(core_keep::kept(unsafe { all(home, count) }, unsafe { all(here, count) }, oid, base, name_hash))
}

/// What a window keeps for as long as it lives; `cxrs_inv_keep_free` gives it back.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_keep_new() -> *mut Keep {
    Box::into_raw(Box::default())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_free(keep: *mut Keep) {
    if !keep.is_null() {
        drop(unsafe { Box::from_raw(keep) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_forget(keep: *mut Keep) {
    if let Some(k) = unsafe { keep.as_mut() } {
        k.forget();
    }
}

/// Take the ghosts of a saved text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_load(keep: *mut Keep, saved: *const u8, len: usize) {
    if let Some(k) = unsafe { keep.as_mut() } {
        k.forget();
        k.ghosts = core_keep::decode_ghosts(core::str::from_utf8(unsafe { bytes_from_raw(saved, len) }).unwrap_or(""));
    }
}

/// The ghosts as `cx.cfg` holds them; returns the text's length, which is over `cap` when it did not fit.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_save(keep: *const Keep, dst: *mut u8, cap: usize) -> usize {
    let text = unsafe { keep.as_ref() }.map_or_else(String::new, |k| core_keep::encode_ghosts(&k.ghosts));
    if !dst.is_null() && text.len() <= cap {
        unsafe { ptr::copy_nonoverlapping(text.as_ptr(), dst, text.len()) };
    }
    text.len()
}

/// One ghost for each of the `count` places at `home`; 0 when they were like that already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_align(keep: *mut Keep, home: *const Home, count: usize) -> u8 {
    unsafe { keep.as_mut() }.map_or(0, |k| u8::from(core_keep::align(&mut k.ghosts, unsafe { all(home, count) })))
}

/// The ghost of place `index`, null for none; good until the next call that takes `keep` to change it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_ghost(keep: *const Keep, index: usize) -> *const Ghost {
    unsafe { keep.as_ref() }.and_then(|k| k.ghosts.get(index)).map_or(ptr::null(), ptr::from_ref)
}

/// `Keep::see`; 0 when nothing changed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_see(keep: *mut Keep, index: usize, look: *const Ghost, base: u32, props: u64) -> u8 {
    match (unsafe { keep.as_mut() }, unsafe { look.as_ref() }) {
        (Some(k), Some(look)) => u8::from(k.see(index, look, base, props)),
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_print(keep: *mut Keep, oid: u32, look: *const Ghost, base: u32, props: u64) {
    if let (Some(k), Some(look)) = (unsafe { keep.as_mut() }, unsafe { look.as_ref() }) {
        k.set_print(oid, look, base, props);
    }
}

/// `name_cell`; with `quiet_ms` items that are new in that time were not gained either.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_named(keep: *mut Keep, oid: u32, now_ms: i64, quiet_ms: i64) {
    if let Some(k) = unsafe { keep.as_mut() } {
        core_keep::name_cell(&mut k.tracks, oid, now_ms);
        if quiet_ms > 0 {
            k.run.quiet_ms = now_ms + quiet_ms;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_note(keep: *mut Keep, rects: *const InvRect, count: usize, met: u8, now_ms: i64) {
    if let (Some(k), Some(items)) = (unsafe { keep.as_mut() }, unsafe { checked_inv_rects(rects, count) }) {
        let quiet = now_ms < k.run.quiet_ms;
        core_keep::note(&mut k.tracks, items, met, quiet, now_ms);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_announce(keep: *mut Keep, name_hash: u32, now_ms: i64) {
    if let Some(k) = unsafe { keep.as_mut() } {
        core_keep::announce(&mut k.run, &mut k.ghosts, name_hash, now_ms);
    }
}

/// A move back is in flight.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_moving(keep: *const Keep) -> u32 {
    unsafe { keep.as_ref() }.map_or(0, |k| k.run.oid)
}

/// The backpack for `cxrs_inv_keep_step`: `Pack` with the server's answer and the pace.
#[repr(C)]
pub struct KeepView {
    pub rects: *const InvRect,
    pub worn: *const u32,
    pub now_ms: i64,
    pub pace_ms: i64,
    pub rect_count: u32,
    pub worn_count: u32,
    pub pages: i32,
    pub streamed: i32,
    pub known: u8,
    pub fresh: u8,
    pub busy: u8,
    pub answer: u8,
    pub _pad: u32,
}

/// `step`; it writes to the places which item is theirs now, and to `out` the item and the cell, or the page as its row.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_keep_step(keep: *mut Keep, home: *mut Home, count: usize, view: *const KeepView, out: *mut [i32; 3]) -> u8 {
    let (Some(k), Some(v)) = (unsafe { keep.as_mut() }, unsafe { view.as_ref() }) else {
        return STEP_WAIT;
    };
    let Some(items) = (unsafe { checked_inv_rects(v.rects, v.rect_count as usize) }) else {
        return STEP_WAIT;
    };
    if home.is_null() || !home.is_aligned() || count > HOME_MAX {
        return STEP_WAIT;
    }
    let homes = unsafe { slice::from_raw_parts_mut(home, count) };
    let pack = Pack {
        items,
        worn: unsafe { all(v.worn, v.worn_count as usize) },
        pages: v.pages,
        known: v.known,
        fresh: v.fresh,
        streamed: v.streamed,
        busy: v.busy != 0,
    };
    let (act, oid, x, y) = core_keep::step(&mut k.run, homes, &mut k.ghosts, &mut k.tracks, &pack, v.answer, v.now_ms, v.pace_ms);
    if let Some(out) = unsafe { out.as_mut() } {
        *out = [oid as i32, x, y];
    }
    act
}

#[cfg(test)]
mod tests {
    use core::mem::{align_of, size_of};

    use cx_core::services::transfer::STEP_SEND;

    use super::*;

    #[test]
    fn the_records_are_as_the_managed_side_lays_them_out() {
        assert_eq!((size_of::<Ghost>(), align_of::<Ghost>()), (336, 8));
        assert_eq!((size_of::<KeepView>(), align_of::<KeepView>()), (56, 8));
        assert_eq!((mem::offset_of!(Ghost, tries), mem::offset_of!(Ghost, res), mem::offset_of!(Ghost, dye), mem::offset_of!(Ghost, name)), (32, 40, 136, 256));
        assert_eq!((mem::offset_of!(KeepView, rect_count), mem::offset_of!(KeepView, known)), (32, 48));
    }

    #[test]
    fn a_dropped_item_is_sent_back_through_the_exports() {
        let mut homes = [Home { x: 0, y: 0, w: 1, h: 1, base: 3, name_hash: 9, oid: 77 }];
        let rect = |x| [InvRect { oid: 77, x, y: 0, w: 1, h: 1 }];
        let mut out = [0i32; 3];
        let look = Ghost { kind: 0, ..Ghost::default() };
        unsafe {
            let keep = cxrs_inv_keep_new();
            assert_eq!(cxrs_inv_keep_align(keep, homes.as_ptr(), 1), 1);
            assert_eq!(cxrs_inv_keep_align(keep, homes.as_ptr(), 1), 0);
            assert_eq!((cxrs_inv_keep_see(keep, 0, &look, 3, 1), cxrs_inv_keep_see(keep, 0, &look, 3, 1)), (1, 0));
            assert!((*cxrs_inv_keep_ghost(keep, 0)).print != 0 && cxrs_inv_keep_ghost(keep, 1).is_null());
            let mut text = vec![0u8; cxrs_inv_keep_save(keep, ptr::null_mut(), 0)];
            assert!(!text.is_empty() && cxrs_inv_keep_save(keep, text.as_mut_ptr(), text.len()) == text.len());
            cxrs_inv_keep_load(keep, text.as_ptr(), text.len());
            cxrs_inv_keep_align(keep, homes.as_ptr(), 1);
            assert_eq!(cxrs_inv_keep_see(keep, 0, &look, 3, 1), 0, "as it was saved");
            for (x, now) in [(Some(0), 1), (None, 2), (Some(5), 3)] {
                let r = x.map(rect);
                cxrs_inv_keep_note(keep, r.as_ref().map_or(ptr::null(), |r| r.as_ptr()), usize::from(r.is_some()), 1, now);
            }
            let now = rect(5);
            let view = KeepView {
                rects: now.as_ptr(),
                worn: ptr::null(),
                now_ms: 4,
                pace_ms: 500,
                rect_count: 1,
                worn_count: 0,
                pages: 6,
                streamed: 0,
                known: 1,
                fresh: 1,
                busy: 0,
                answer: 0,
                _pad: 0,
            };
            assert_eq!(cxrs_inv_keep_step(keep, homes.as_mut_ptr(), 1, &view, &mut out), STEP_SEND);
            assert_eq!((out, cxrs_inv_keep_moving(keep)), ([77, 0, 0], 77));
            assert_eq!(cxrs_inv_keep_step(ptr::null_mut(), homes.as_mut_ptr(), 1, &view, &mut out), STEP_WAIT);
            assert_eq!(cxrs_inv_keep_step(keep, ptr::null_mut(), 1, &view, &mut out), STEP_WAIT);
            cxrs_inv_keep_free(keep);
            cxrs_inv_keep_free(ptr::null_mut());
        }
    }

    #[test]
    fn the_sale_rule_reads_its_lists() {
        let homes = [Home { base: 3, name_hash: 9, oid: 77, ..Home::default() }];
        unsafe {
            assert_eq!(cxrs_inv_kept(homes.as_ptr(), 1, [1u8].as_ptr(), 77, 0, 0), 1);
            assert_eq!(cxrs_inv_kept(homes.as_ptr(), 1, [1u8].as_ptr(), 78, 3, 9), 0);
            assert_eq!(cxrs_inv_kept(homes.as_ptr(), 1, [0u8].as_ptr(), 78, 3, 9), 1);
            assert_eq!(cxrs_inv_kept(ptr::null(), 1, ptr::null(), 77, 3, 9), 0);
            let (mut base, mut props) = (0, 0);
            assert_eq!(cxrs_inv_item_facts(77, &mut base, &mut props), 0, "no game");
        }
    }
}
