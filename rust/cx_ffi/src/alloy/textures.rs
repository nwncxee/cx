//! C ABI of the texture registry's slots (`cx_core::graphics::tex_slots`), C# side `managed/Alloy/Db/TexRegistry.Native.cs`.
//!
//! # Safety, for every call here
//! Every call locks the slots for itself, so none is made from inside another. All are the game thread's but the two at the
//! end, which are a decode worker's. A slot number is below the table's size, and a pointer has room for what its call writes.

use alloc::boxed::Box;

use cx_core::graphics::tex_motion::{Held, Ripple, Sheet};
use cx_core::graphics::tex_slots::shared::{Head, SharedView};
use cx_core::graphics::tex_slots::{
    Acquired, BusyDue, FlipbookGrid, Image, Place, Sampler, SamplerWish, SetAside, WorkerTxi,
};
use cx_host::services::alloy::textures::{mark_part, slots};

/// `len` elements at `at`, or none.
pub(super) unsafe fn of<'a, T>(at: *const T, len: i32) -> &'a [T] {
    if at.is_null() || len <= 0 {
        return &[];
    }
    // SAFETY: the caller's.
    unsafe { core::slice::from_raw_parts(at, len as usize) }
}

/// As [`of`], to write.
pub(super) unsafe fn room<'a, T>(at: *mut T, len: i32) -> &'a mut [T] {
    if at.is_null() || len <= 0 {
        return &mut [];
    }
    // SAFETY: the caller's.
    unsafe { core::slice::from_raw_parts_mut(at, len as usize) }
}

/// Writes `v` when there is one, and says whether.
pub(super) unsafe fn give<T>(out: *mut T, v: Option<T>) -> i32 {
    let some = v.is_some();
    if let Some(v) = v {
        // SAFETY: the caller's.
        unsafe { out.write(v) };
    }
    i32::from(some)
}

/// A located file as C# lays it out. No path is no place.
#[repr(C)]
pub struct SlotPlace {
    offset: i64,
    stamp: i64,
    path: *const u16,
    path_len: i32,
    table: u32,
    stored: i32,
    plain: i32,
    res_type: u16,
    kind: u8,
}

/// The place at `at`, or none.
unsafe fn place<'a>(at: *const SlotPlace) -> Option<Place<'a>> {
    // SAFETY: the caller's: null, or a place whose path is as long as it says and outlives the call.
    unsafe {
        let p = at.as_ref().filter(|p| !p.path.is_null())?;
        Some(Place {
            kind: p.kind,
            res_type: p.res_type,
            table: p.table,
            offset: p.offset,
            stored: p.stored,
            plain: p.plain,
            path: of(p.path, p.path_len),
            stamp: p.stamp,
        })
    }
}

/// Each export is a call on one owner, which `$on` answers.
macro_rules! exports {
    ($on:path; $($(#[$doc:meta])* fn $name:ident($t:ident $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)? $body:block)*) => {$(
        $(#[$doc])*
        ///
        /// # Safety
        /// The module's.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? {
            #[allow(unused_unsafe, reason = "not every body reads a pointer")]
            // SAFETY: the caller's.
            unsafe {
                let mut on = $on();
                let $t = &mut *on;
                $body
            }
        }
    )*};
}
pub(super) use exports;

exports! {
    slots;

    /// Where the columns are read. 0 when C# lays the head or the view out otherwise.
    fn cxrs_slots_view(t, view: *mut SharedView, view_bytes: i32, head_bytes: i32) -> i32 {
        let fits = view_bytes as usize == size_of::<SharedView>() && head_bytes as usize == size_of::<Head>();
        if fits {
            view.write(t.lent().view());
        }
        i32::from(fits)
    }

    fn cxrs_slots_acquire(t, name: *const u16, len: i32, cell: i32, kind: u8, cuts: i32, now_ms: i64, out: *mut Acquired) {
        out.write(t.acquire(of(name, len), cell, kind, cuts != 0, now_ms));
    }
    fn cxrs_slots_forget(t, name: *const u16, len: i32, cell: i32) -> i32 { i32::from(t.forget(of(name, len), cell)) }
    fn cxrs_slots_release(t, id: u32) { t.release(id); }
    fn cxrs_slots_retire(t, i: i32) { t.retire(i as usize); }
    fn cxrs_slots_detach(t, i: i32) { t.detach(i as usize); }
    fn cxrs_slots_module_edge(t, detached: *mut i32) -> i32 {
        let (retired, held) = t.module_edge();
        detached.write(held);
        retired
    }
    /// What the reset did, as `Reset` numbers it.
    fn cxrs_slots_reset(t, i: i32) -> u8 { t.reset(i as usize, &mut mark_part) as u8 }
    fn cxrs_slots_short(t, want: i32) -> i32 { i32::from(t.slots_short(want)) }

    fn cxrs_slots_located(t, i: i32, kind: u8, flight: i32) { t.located(i as usize, kind, flight != 0); }
    fn cxrs_slots_set_pend(t, i: i32, pend: u8) { t.set_pend(i as usize, pend); }
    /// The sampler's axes of `which` as a `.txi` names them.
    fn cxrs_slots_txi_words(t, i: i32, which: u8, sampler: u8) { t.txi_words(i as usize, which, Sampler(sampler)); }
    fn cxrs_slots_txi_material(t, i: i32, blend: u8, decal: i32) { t.txi_material(i as usize, blend, decal != 0); }
    /// Slot `i` loads from `from`; with `raw` its `.txi` sent it down the uncompressed path.
    fn cxrs_slots_set_source(t, i: i32, from: *const SlotPlace, raw: i32) {
        if let Some(p) = place(from) {
            t.set_source(i as usize, p, raw != 0);
        }
    }
    /// Whether slot `i` went the uncompressed path, or -1 when it loaded nothing yet.
    fn cxrs_slots_source_raw(t, i: i32) -> i32 { t.source_raw(i as usize).map_or(-1, i32::from) }
    fn cxrs_slots_same_source(t, i: i32, now: *const SlotPlace) -> i32 {
        i32::from(place(now).is_some_and(|p| t.same_source(i as usize, &p)))
    }
    /// The image's mean colour, three floats, or null for none.
    fn cxrs_slots_set_mean(t, id: u32, revision: u32, mean: *const f32) {
        t.set_mean(id, revision, of(mean, 3).try_into().ok());
    }
    fn cxrs_slots_retry_failed(t, id: u32, now_ms: i64) -> i32 { i32::from(t.retry_failed(id, now_ms)) }
    fn cxrs_slots_promote(t, id: u32, now_ms: i64) -> i32 { i32::from(t.promote(id, now_ms)) }

    /// The slot's urgent job is not coming.
    fn cxrs_slots_urgent_done(t, i: i32) { t.urgent_done(i as usize); }

    /// What to do with the result, as `Arrival` numbers it.
    fn cxrs_slots_arrive(t, id: u32, revision: u32, name: u32, handle: u64, failed: i32, preview: i32) -> u8 {
        t.arrive(id, revision, name, handle, failed != 0, preview != 0) as u8
    }
    fn cxrs_slots_arrive_now(t, id: u32, revision: u32, name: u32, handle: u64, sampler: u8) -> i32 {
        i32::from(t.arrive_now(id, revision, name, handle, Sampler(sampler)))
    }
    fn cxrs_slots_land(t, id: u32, image: *const Image) { t.land(id, &*image, &mut mark_part); }
    fn cxrs_slots_land_preview(t, id: u32, image: *const Image) { t.land_preview(id, &*image, &mut mark_part); }
    /// With `retry` the load is asked for again after a wait from `now_ms` on.
    fn cxrs_slots_fail(t, i: i32, retry: i32, now_ms: i64) { t.fail(i as usize, (retry != 0).then_some(now_ms), &mut mark_part); }
    fn cxrs_slots_refused_anew(t) { t.refused_anew(); }
    /// Writes up to `len` ids of held textures to load again now.
    fn cxrs_slots_next_again(t, now_ms: i64, out: *mut u32, len: i32) -> i32 { t.next_again(now_ms, room(out, len)) as i32 }
    fn cxrs_slots_comes_back(t, id: u32) -> i32 { i32::from(t.comes_back(id)) }
    fn cxrs_slots_tell(t, i: i32) { t.tell(i as usize, &mut mark_part); }
    fn cxrs_slots_drop_handle(t, i: i32) { t.drop_handle(i as usize); }

    fn cxrs_slots_end_busy(t, i: i32) { t.end_busy(i as usize); }
    fn cxrs_slots_wait_busy(t, id: u32, revision: u32, urgent: i32, now_ms: i64) -> i32 {
        i32::from(t.wait_busy(id, revision, urgent != 0, now_ms))
    }
    fn cxrs_slots_busy_waiting(t) -> i32 { t.busy_waiting() }
    fn cxrs_slots_next_busy(t, at: *mut i32, now_ms: i64, out: *mut BusyDue) -> i32 { give(out, t.next_busy(&mut *at, now_ms)) }

    fn cxrs_slots_request_sampler(t, id: u32, which: u8, sampler: u8) -> i32 {
        i32::from(t.request_sampler(id, which, Sampler(sampler)))
    }
    fn cxrs_slots_next_wish(t, left: *mut i32, out: *mut SamplerWish) -> i32 { give(out, t.next_wish(&mut *left)) }
    fn cxrs_slots_wish_again(t, i: i32, name: u32) { t.wish_again(i as usize, name); }
    fn cxrs_slots_take_copy(t, i: i32, name: u32, copy: u32, handle: u64, old: u64) -> i32 {
        i32::from(t.take_copy(i as usize, name, copy, handle, old))
    }

    /// Takes `sheet` over, whatever the answer.
    fn cxrs_slots_file_flipbook(t, id: u32, revision: u32, grid: FlipbookGrid, sheet: *mut Sheet) -> i32 {
        i32::from(Held::from_raw(sheet).is_some_and(|s| t.file_flipbook(id, revision, grid, s)))
    }
    fn cxrs_slots_flipbooks_running(t) -> i32 { t.flipbooks_running() }
    /// Takes `ripple` over, whatever the answer.
    fn cxrs_slots_file_ripple(t, id: u32, revision: u32, ripple: *mut Ripple) -> i32 {
        i32::from(Held::from_raw(ripple).is_some_and(|r| t.file_ripple(id, revision, r)))
    }
    fn cxrs_slots_ripples_running(t) -> i32 { t.ripples_running() }
    fn cxrs_slots_ripple_at(t, i: i32) -> *mut Ripple { t.ripple_at(i as usize) }

    fn cxrs_slots_take_coverage(t, out: *mut i32, cap: i32) -> i32 { t.take_coverage(room(out, cap)) }
    fn cxrs_slots_take_stream(t, out: *mut u32, cap: i32) -> i32 { t.take_stream(room(out, cap)) as i32 }
    fn cxrs_slots_next_grave(t) -> u32 { t.next_grave().unwrap_or(0) }
    fn cxrs_slots_take_dying(t, out: *mut u64, cap: i32) -> i32 { t.take_dying(room(out, cap)) as i32 }

    /// Takes the parts C# left in the inbox, as whatever ends a slot's list does first.
    fn cxrs_slots_take_inbox(t) { t.take_inbox(); }

    /// Retires idle textures until what is held fits.
    fn cxrs_slots_trim(t, bytes: i64) { t.trim(bytes); }
    fn cxrs_slots_trim_idle(t) -> i64 { t.trim_idle() }
    /// The slots that load again go into `out`, which has room for every slot; how many.
    fn cxrs_slots_context_lost(t, out: *mut i32, cap: i32) -> i32 {
        let (out, mut n) = (room(out, cap), 0);
        t.context_lost(|i| {
            out[n] = i;
            n += 1;
        });
        n as i32
    }

    /// Leaves the registry empty for a check.
    fn cxrs_slots_set_aside(t) -> *mut SetAside { Box::into_raw(Box::new(t.set_aside())) }
    /// `had` came from the call above and is not used again.
    fn cxrs_slots_put_back(t, had: *mut SetAside) { t.put_back(*Box::from_raw(had)); }
    fn cxrs_slots_rewind_to(t, mark: i32) -> i32 { i32::from(t.rewind_to(mark as usize)) }
    fn cxrs_slots_plant(t, i: i32, name: u32, handle: u64) { t.plant(i as usize, name, handle); }
    /// Slot `i` reads as landed with this colour, or as free without one.
    fn cxrs_slots_show(t, i: i32, mean: *const f32) { t.show(i as usize, of(mean, 3).try_into().ok()); }
    fn cxrs_slots_agrees(t, i: i32) -> i32 { i32::from(t.agrees(i as usize)) }
    /// A queue by number into `out`; how many it holds.
    fn cxrs_slots_listed(t, which: i32, out: *mut u64, cap: i32) -> i32 {
        let (out, mut n) = (room(out, cap), 0);
        t.listed(which as usize, |v| {
            if let Some(to) = out.get_mut(n) {
                *to = v;
            }
            n += 1;
        });
        n as i32
    }
    /// The parts that wait for slot `i`, as above.
    fn cxrs_slots_waits_for(t, i: i32, out: *mut u32, cap: i32) -> i32 {
        let out = room(out, cap);
        t.waits_for(i as usize).enumerate().map(|(k, p)| out.get_mut(k).map(|to| *to = p)).count() as i32
    }
    /// Slot `i`'s cell and clock; 0 when it runs none.
    fn cxrs_slots_flipbook_at(t, i: i32, frame: *mut i32, acc: *mut f32) -> i32 {
        t.flipbook_at(i as usize).map_or(0, |(f, a)| {
            frame.write(f);
            acc.write(a);
            1
        })
    }
    /// Where slot `i`'s image came from, but for its path; 0 when it loaded nothing.
    fn cxrs_slots_source_at(t, i: i32, out: *mut SlotPlace) -> i32 {
        give(out, t.source_at(i as usize).map(|p| SlotPlace {
            offset: p.offset,
            stamp: p.stamp,
            path: core::ptr::null(),
            path_len: p.path.len() as i32,
            table: p.table,
            stored: p.stored,
            plain: p.plain,
            res_type: p.res_type,
            kind: p.kind,
        }))
    }

    // ---- a decode worker's ----

    /// Does the slot still want this image?
    fn cxrs_slots_wants(t, id: u32, revision: u32) -> i32 { i32::from(t.wants(id, revision)) }
    /// A `.txi`'s words, and with `raw` the file to load instead: the sampler's axes to load with, or -1 for an image the slot
    /// no longer wants.
    fn cxrs_slots_worker_txi(t, id: u32, revision: u32, which: u8, sampler: u8, blend: u8, decal: i32, raw: *const SlotPlace) -> i32 {
        let txi = WorkerTxi { which, sampler: Sampler(sampler), blend, decal: decal != 0 };
        t.worker_txi(id, revision, txi, place(raw)).map_or(-1, |s| i32::from(s.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_texture_goes_through_the_c_calls() {
        // SAFETY: the one test of the process that touches the registry, on one thread.
        unsafe {
            let mut view = core::mem::MaybeUninit::<SharedView>::uninit();
            let (bytes, head) = (size_of::<SharedView>() as i32, size_of::<Head>() as i32);
            assert_eq!(cxrs_slots_view(view.as_mut_ptr(), bytes - 8, head), 0);
            assert_eq!((cxrs_slots_view(view.as_mut_ptr(), bytes, head), head), (1, 256));
            let v = view.assume_init();
            let had = cxrs_slots_set_aside();
            let name: [u16; 3] = [97, 98, 99];
            let mut got = Acquired::default();
            cxrs_slots_acquire(name.as_ptr(), 3, 0, 1, 0, 0, &mut got);
            assert_eq!((got.id, got.offer & got.fresh, (*v.kind.add(1)).load(core::sync::atomic::Ordering::Relaxed)), (1, 1, 1));
            cxrs_slots_acquire(core::ptr::null(), 0, 0, 0, 0, 0, &mut got);
            assert_eq!((got.id, got.refused), (0, 1));
            cxrs_slots_land(1, &Image { name: 7, handle: 9, bytes: 4, ..Image::default() });
            cxrs_slots_set_mean(1, 0, [1.0f32, 0.5, 0.25].as_ptr());
            let mut from = SlotPlace {
                offset: 1, stamp: 2, path: name.as_ptr(), path_len: 3, table: 4, stored: 5, plain: 6, res_type: 7, kind: 3,
            };
            assert_eq!((cxrs_slots_source_raw(1), cxrs_slots_wants(1, 0)), (-1, 0));
            cxrs_slots_set_source(1, &from, 1);
            assert_eq!((cxrs_slots_source_raw(1), cxrs_slots_same_source(1, &from), cxrs_slots_same_source(1, core::ptr::null())), (1, 1, 0));
            from.path_len = 2;
            assert_eq!((cxrs_slots_same_source(1, &from), cxrs_slots_worker_txi(1, 0, 7, 1, 0, 0, &from)), (0, -1));
            assert_eq!((cxrs_slots_source_at(1, &mut from), from.path_len, from.path.is_null()), (1, 3, true));
            let mut wish = SamplerWish::default();
            assert_eq!(cxrs_slots_next_wish(&mut 5, &mut wish), 0);
            cxrs_slots_release(1);
            assert_eq!((cxrs_slots_trim_idle(), cxrs_slots_next_grave(), cxrs_slots_next_grave()), (4, 7, 0));
            let mut gone = [0u64; 2];
            assert_eq!((cxrs_slots_listed(1, gone.as_mut_ptr(), 0), cxrs_slots_take_dying(gone.as_mut_ptr(), 2), gone[0]), (1, 1, 9));
            assert_eq!(cxrs_slots_forget(name.as_ptr(), 3, 0), 0);
            cxrs_slots_put_back(had);
        }
    }
}
