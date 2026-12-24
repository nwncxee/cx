//! C ABI of the texture registry's slots (`cx_core::graphics::tex_slots`), C# side `managed/Alloy/Db/TexRegistry.Native.cs`.
//!
//! # Safety, for every call here
//! The caller holds the registry's lock; a call that marks parts is made on the game thread. A slot number is below the
//! table's size, and a pointer has room for what its call writes.

use alloc::boxed::Box;

use cx_core::graphics::tex_motion::{Held, Ripple, Sheet};
use cx_core::graphics::tex_slots::shared::{Head, SharedView};
use cx_core::graphics::tex_slots::{
    Acquired, BusyDue, FlipbookGrid, FlipbookStep, Image, RippleDue, Sampler, SamplerWish, SetAside,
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

/// Each export is a call on one owner, `$on`; its lock is the caller's, which is the whole of its safety.
macro_rules! exports {
    ($on:path; $($(#[$doc:meta])* fn $name:ident($t:ident $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)? $body:block)*) => {$(
        $(#[$doc])*
        ///
        /// # Safety
        /// The module's.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the caller's.
            unsafe {
                let $t = $on();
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
    fn cxrs_slots_txi_words(t, i: i32, sampler: u8) { t.txi_words(i as usize, Sampler(sampler)); }
    fn cxrs_slots_txi_material(t, i: i32, blend: u8, decal: i32) { t.txi_material(i as usize, blend, decal != 0); }
    fn cxrs_slots_worker_txi(t, i: i32, sampler: u8, blend: u8, decal: i32) {
        t.worker_txi(i as usize, Sampler(sampler), blend, decal != 0);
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
    fn cxrs_slots_fail(t, i: i32, retry_at: i64) { t.fail(i as usize, retry_at, &mut mark_part); }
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
    fn cxrs_slots_next_flipbook(t, at: *mut i32, dt: f32, out: *mut FlipbookStep) -> i32 { give(out, t.next_flipbook(&mut *at, dt)) }
    fn cxrs_slots_flipbooks_running(t) -> i32 { t.flipbooks_running() }
    /// Takes `ripple` over, whatever the answer.
    fn cxrs_slots_file_ripple(t, id: u32, revision: u32, ripple: *mut Ripple) -> i32 {
        i32::from(Held::from_raw(ripple).is_some_and(|r| t.file_ripple(id, revision, r)))
    }
    fn cxrs_slots_rippling(t) -> i32 { t.rippling() }
    fn cxrs_slots_next_ripple(t, at: *mut i32, dt: f32, out: *mut RippleDue) -> i32 { give(out, t.next_ripple(&mut *at, dt)) }
    fn cxrs_slots_ripples_running(t) -> i32 { t.ripples_running() }
    fn cxrs_slots_ripple_at(t, i: i32) -> *mut Ripple { t.ripple_at(i as usize) }

    fn cxrs_slots_take_coverage(t, out: *mut i32, cap: i32) -> i32 { t.take_coverage(room(out, cap)) }
    fn cxrs_slots_take_stream(t, out: *mut u32, cap: i32) -> i32 { t.take_stream(room(out, cap)) as i32 }
    fn cxrs_slots_next_grave(t) -> u32 { t.next_grave().unwrap_or(0) }
    fn cxrs_slots_take_dying(t, out: *mut u64, cap: i32) -> i32 { t.take_dying(room(out, cap)) as i32 }
    fn cxrs_slots_next_emptied(t) -> i32 { t.next_emptied().unwrap_or(0) }

    /// Takes the parts C# left in the inbox, as every call here does first.
    fn cxrs_slots_take_inbox(_t) {}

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
            let mut wish = SamplerWish::default();
            assert_eq!(cxrs_slots_next_wish(&mut 5, &mut wish), 0);
            cxrs_slots_release(1);
            assert_eq!((cxrs_slots_trim_idle(), cxrs_slots_next_grave(), cxrs_slots_next_grave()), (4, 7, 0));
            let mut gone = [0u64; 2];
            assert_eq!((cxrs_slots_listed(1, gone.as_mut_ptr(), 0), cxrs_slots_take_dying(gone.as_mut_ptr(), 2), gone[0]), (1, 1, 9));
            assert_eq!((cxrs_slots_next_emptied(), cxrs_slots_forget(name.as_ptr(), 3, 0)), (1, 0));
            cxrs_slots_put_back(had);
        }
    }
}
