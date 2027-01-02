//! The deferred path's C ABI (`cx_alloy::deferred`), for the shim's `AlloyRenderer.VkDeferred`: make the stages
//! and buffers, upload the light records, begin a frame, make its targets, record the head (block, sun, counters)
//! and the tail (visibility record, debt, walk, film, counters' copy) over the bindings the shim filled, hand a
//! sample back, and the path's pure rules for the other passes that share its records.
//!
//! **Thread:** every export is the game thread's.

use core::mem::offset_of;

use cx_alloy::deferred::{
    DEFERRED, DeferredBegin, DeferredBlock, DeferredFrame, DeferredIds, DeferredOut, DeferredPlan, DeferredTargets,
    DeferredView, STATS_BYTES,
};
use cx_core::alloy::pass::deferred::{
    MAX_CUBES, SLOTS, STATS_WORDS, WALK_WORD, WAVE_NOTE, debt_owed, full_light_record, needs_surface_records,
    slot_lights, tiles, wave_note_due,
};
use cx_core::alloy::shader::surfaces::{Frame, Surfaces};
use cx_vk::Device;
use cx_vk::api::buf_read_mapped;
use cx_vk::execute::encode::Bindings;

use super::pass::{bytes_in, bytes_out, dev_in, out_ok};
use super::pass_fog::{FogBindSet, set_in};

/// A stage's bindings: null for a stage the frame skips, else as [`set_in`]. `Err` for a set that is not readable.
///
/// # Safety
/// As [`set_in`] when not null.
unsafe fn opt_set<'a>(s: *const FogBindSet) -> Result<Option<Bindings<'a>>, ()> {
    if s.is_null() {
        return Ok(None);
    }
    unsafe { set_in(s) }.map(Some).ok_or(())
}

/// `n` floats at `p`: 0 accepts null; else non-null and aligned.
///
/// # Safety
/// When accepted, `p` is valid for reads of `n` floats for `'a`.
unsafe fn floats<'a>(p: *const f32, n: usize) -> Option<&'a [f32]> {
    if n == 0 {
        return Some(&[]);
    }
    if p.is_null() || !p.is_aligned() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(p, n) })
}

/// The answer a bad argument gets.
fn bad() -> DeferredOut {
    DeferredOut { status: cx_alloy::status::FAILED, ..DeferredOut::default() }
}

fn failed<T>(out: *mut T, v: T) -> u8 {
    if out_ok(out) {
        unsafe { out.write(v) };
    }
    cx_alloy::status::FAILED
}

/// The base stages (and the optional ones in `want`'s bits) loaded, and the counters and block made: `READY` with
/// `out.ready`, load the `out.need` slots, make room and ask again with `last_try`, or `FAILED` (stood down).
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_ensure(dev: *const Device, want: u16, wave_ops: u8, last_try: u8, out: *mut DeferredOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return failed(out, bad()) };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let o = DEFERRED.lock().ensure(d, want, wave_ops != 0, last_try != 0);
    unsafe { out.write(o) };
    o.status
}

/// The block alone (the blended foliage's walk with the deferred path off): `READY`, room, or `FAILED`.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_block(dev: *const Device, last_try: u8, out: *mut DeferredOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return failed(out, bad()) };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let o = DEFERRED.lock().block(d, last_try != 0);
    unsafe { out.write(o) };
    o.status
}

/// This frame's `len` staged light record bytes at `rig` (generation `generation`) into the device's copy:
/// `RECORDED` with the bytes for `cxrs_alloy_take` (0 when nothing was owed), room, or `FAILED`.
///
/// # Safety
/// `dev` as [`dev_in`]; `rig` as [`bytes_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_light_rig(
    dev: *const Device,
    rig: *const u8,
    len: usize,
    generation: i32,
    last_try: u8,
    out: *mut DeferredOut,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return failed(out, bad()) };
    let Some(r) = (unsafe { bytes_in(rig, len) }) else { return failed(out, bad()) };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let o = DEFERRED.lock().light_rig(d, r, generation, last_try != 0);
    unsafe { out.write(o) };
    o.status
}

/// Starts the frame over the `n_rig` staged light record floats at `rig` and the cubes' `n_dyn` dynamic pages at
/// `dyn_page`: `READY` (the prologue's bytes for `cxrs_alloy_take`, the walk and film slots, the debt, the sample, the
/// slot table), load the `out.out.need` slots, make room and begin again with `last_try`, or `FAILED`.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned; `rig` and `dyn_page` as [`floats`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_begin(
    dev: *const Device,
    frame: *const DeferredFrame,
    rig: *const f32,
    n_rig: usize,
    dyn_page: *const f32,
    n_dyn: usize,
    out: *mut DeferredBegin,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return failed(out, DeferredBegin { out: bad(), ..DeferredBegin::default() }) };
    let (Some(r), Some(p)) = (unsafe { floats(rig, n_rig) }, unsafe { floats(dyn_page, n_dyn) }) else {
        return failed(out, DeferredBegin { out: bad(), ..DeferredBegin::default() });
    };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return failed(out, DeferredBegin { out: bad(), ..DeferredBegin::default() });
    }
    let f = unsafe { frame.read() };
    let mut o = DeferredBegin::default();
    DEFERRED.lock().begin(d, &f, r, p, &mut o);
    unsafe { out.write(o) };
    o.out.status
}

/// The begun frame's targets: `READY` with the plan, `IDLE` when nothing deferred runs, room (again with
/// `last_try`), or `FAILED`.
///
/// # Safety
/// `dev` as [`dev_in`]; `t` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_targets(dev: *const Device, t: *const DeferredTargets, out: *mut DeferredPlan) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return failed(out, DeferredPlan { out: bad(), ..DeferredPlan::default() }) };
    if t.is_null() || !t.is_aligned() || !out_ok(out) {
        return failed(out, DeferredPlan { out: bad(), ..DeferredPlan::default() });
    }
    let a = unsafe { t.read() };
    let mut o = DeferredPlan::default();
    DEFERRED.lock().targets(d, &a, &mut o);
    unsafe { out.write(o) };
    o.out.status
}

/// The block, the sun over `sun` (null while the sun does not run) and the counters' zero: `RECORDED` with the
/// bytes, or `FAILED`.
///
/// # Safety
/// `view` readable, `out` writable, both aligned; `sun` as [`opt_set`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_head(view: *const DeferredView, sun: *const FogBindSet, out: *mut DeferredOut) -> u8 {
    if view.is_null() || !view.is_aligned() || !out_ok(out) {
        return failed(out, bad());
    }
    let Ok(s) = (unsafe { opt_set(sun) }) else { return failed(out, bad()) };
    let v = unsafe { view.read() };
    let mut o = DeferredOut::default();
    DEFERRED.lock().head(&v, s.as_ref(), &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The point lights' dispatches over the four stages' bindings (null for a stage the plan skips): `RECORDED`
/// with the bytes, whether the light record was written and the sample to hand back; `IDLE`; or `FAILED`.
///
/// # Safety
/// The sets as [`opt_set`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_tail(
    shadow: *const FogBindSet,
    debt: *const FogBindSet,
    walk: *const FogBindSet,
    film: *const FogBindSet,
    out: *mut DeferredOut,
) -> u8 {
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let (Ok(s), Ok(d), Ok(w), Ok(f)) =
        (unsafe { opt_set(shadow) }, unsafe { opt_set(debt) }, unsafe { opt_set(walk) }, unsafe { opt_set(film) })
    else {
        return failed(out, bad());
    };
    let mut o = DeferredOut::default();
    DEFERRED.lock().tail(s.as_ref(), d.as_ref(), w.as_ref(), f.as_ref(), &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Sample `generation`'s submit finished (`ran`: it ran): its counters are read off the host copy.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_stats_landed(dev: *const Device, generation: u32, ran: u8) {
    let d = unsafe { dev_in(dev) };
    DEFERRED.lock().stats_landed(generation, ran != 0, |id, dst| match d {
        Some(d) => buf_read_mapped(d, id, 0, dst).is_ok(),
        None => false,
    });
}

/// The last sample's walk into `out`: pixels lit, list entries walked, the most one pixel walked.
///
/// # Safety
/// `out` writable for three words and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_walked(out: *mut [u32; 3]) {
    if out_ok(out) {
        unsafe { out.write(DEFERRED.lock().walked()) };
    }
}

/// The walk's list source (`cx_core::alloy::pass::deferred::tiles`).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_deferred_tiles(knob: u8, table: u8, lights: i32) -> i32 {
    tiles(knob != 0, table != 0, lights)
}

/// 1 when a consumer of the three surface records runs this frame.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_deferred_needs_records(lights: i32, debt: u8, film: u8, vol: u8, sun: u8) -> u8 {
    u8::from(needs_surface_records(lights, debt != 0, film != 0, vol != 0, sun != 0))
}

/// What the G-buffer pass may take the frame's surfaces for (`cx_core::alloy::shader::surfaces`): `Surfaces`, off the four
/// parts of `uWeather` and whether the decal layer has pages of fluid in it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_surfaces(wet: f32, snow: f32, puddles: f32, view: f32, spills: u8) -> u8 {
    Surfaces::on(&Frame { weather: [wet, snow, puddles, view], spills: spills != 0 }) as u8
}

/// 1 when the walk writes the full light record rather than its 1x1 stand-in.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_deferred_full_record(reader: u8, ext_walk: u8, ext_film: u8, w: i32, h: i32) -> u8 {
    u8::from(full_light_record(reader != 0, ext_walk != 0, ext_film != 0, w, h))
}

/// The wave note into `buf` (UTF-8, truncated at `cap`) the first time a device without wave operations asks,
/// marking `*noted`; returns its full length, 0 when nothing is due or for a bad argument.
///
/// # Safety
/// `noted` readable and writable; `buf` as [`bytes_out`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_wave_note(wave_ops: u8, noted: *mut u8, buf: *mut u8, cap: usize) -> usize {
    if !out_ok(noted) || !wave_note_due(wave_ops != 0, unsafe { noted.read() } != 0) {
        return 0;
    }
    let Some(dst) = (unsafe { bytes_out(buf, cap) }) else { return 0 };
    unsafe { noted.write(1) };
    let src = WAVE_NOTE.as_bytes();
    let n = src.len().min(dst.len());
    dst[..n].copy_from_slice(&src[..n]);
    src.len()
}

/// 1 when this frame's mover debt dispatches, off the `n_rig` staged light record floats at `rig`: the G-buffer
/// pass asks ahead of the deferred path's own begin.
///
/// # Safety
/// `rig` and `dyn_page` as [`floats`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_deferred_debt_owed(
    rig: *const f32,
    n_rig: usize,
    cubes: i32,
    dyn_page: *const f32,
    n_dyn: usize,
    mover_mode: i32,
    cubes_fresh: u8,
) -> u8 {
    let (Some(r), Some(p)) = (unsafe { floats(rig, n_rig) }, unsafe { floats(dyn_page, n_dyn) }) else { return 0 };
    let mut table = [-1.0; MAX_CUBES];
    slot_lights(r, &mut table);
    u8::from(debt_owed(&table, cubes, p, mover_mode, cubes_fresh != 0))
}

/// The ABI the shim pins against: 0 to 7 the sizes of `DeferredOut`, `DeferredBegin`, `DeferredFrame`,
/// `DeferredTargets`, `DeferredPlan`, `DeferredView`, `DeferredIds` and `DeferredBlock`; 8 the counters' bytes,
/// 9 their words, 10 the walk's first word, 11 the slot count; then 32 + i the offset of the block's i-th member
/// in the GLSL's order. `usize::MAX` for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_deferred_abi(which: u8) -> usize {
    match which {
        0 => size_of::<DeferredOut>(),
        1 => size_of::<DeferredBegin>(),
        2 => size_of::<DeferredFrame>(),
        3 => size_of::<DeferredTargets>(),
        4 => size_of::<DeferredPlan>(),
        5 => size_of::<DeferredView>(),
        6 => size_of::<DeferredIds>(),
        7 => size_of::<DeferredBlock>(),
        8 => STATS_BYTES as usize,
        9 => STATS_WORDS,
        10 => WALK_WORD,
        11 => SLOTS,
        32 => offset_of!(DeferredBlock, inv_vp),
        33 => offset_of!(DeferredBlock, proj),
        34 => offset_of!(DeferredBlock, view),
        35 => offset_of!(DeferredBlock, eye),
        36 => offset_of!(DeferredBlock, tiles),
        37 => offset_of!(DeferredBlock, rect),
        38 => offset_of!(DeferredBlock, sh_size),
        39 => offset_of!(DeferredBlock, light_count),
        40 => offset_of!(DeferredBlock, sh_res),
        41 => offset_of!(DeferredBlock, layers),
        _ => usize::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let mut o = DeferredOut::default();
        let fail = cx_alloy::status::FAILED;
        assert_eq!(unsafe { cxrs_alloy_deferred_ensure(core::ptr::null(), 0, 0, 1, &mut o) }, fail);
        assert_eq!(unsafe { cxrs_alloy_deferred_block(core::ptr::null(), 1, &mut o) }, fail);
        assert_eq!(unsafe { cxrs_alloy_deferred_light_rig(core::ptr::null(), core::ptr::null(), 0, 1, 1, &mut o) }, fail);
        let f = DeferredFrame::default();
        let mut b = DeferredBegin::default();
        let begin = unsafe { cxrs_alloy_deferred_begin(core::ptr::null(), &f, core::ptr::null(), 0, core::ptr::null(), 0, &mut b) };
        assert_eq!((begin, b.out.status), (fail, fail));
        let t = DeferredTargets::default();
        let mut p = DeferredPlan::default();
        assert_eq!(unsafe { cxrs_alloy_deferred_targets(core::ptr::null(), &t, &mut p) }, fail);
        let bad = FogBindSet {
            uniforms: core::ptr::null(),
            storage: core::ptr::null(),
            sampled: core::ptr::null(),
            storage_images: core::ptr::null(),
            nu: 1,
            ns: 0,
            nt: 0,
            ni: 0,
        };
        let v = DeferredView::default();
        assert_eq!(unsafe { cxrs_alloy_deferred_head(&v, &bad, &mut o) }, fail, "a count over null");
        assert_eq!(unsafe { cxrs_alloy_deferred_head(core::ptr::null(), core::ptr::null(), &mut o) }, fail);
        let n = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_deferred_tail(n, n, &bad, n, &mut o) }, fail);
        unsafe { cxrs_alloy_deferred_stats_landed(core::ptr::null(), 7, 1) };
        unsafe { cxrs_alloy_deferred_walked(core::ptr::null_mut()) };
        assert_eq!(unsafe { cxrs_alloy_deferred_wave_note(0, core::ptr::null_mut(), core::ptr::null_mut(), 0) }, 0);
        assert_eq!(unsafe { cxrs_alloy_deferred_debt_owed(core::ptr::null(), 8, 1, core::ptr::null(), 0, 1, 1) }, 0);
    }

    #[test]
    fn the_wave_note_is_said_once() {
        let mut noted = 0u8;
        let mut buf = [0u8; 256];
        let n = unsafe { cxrs_alloy_deferred_wave_note(0, &mut noted, buf.as_mut_ptr(), buf.len()) };
        assert_eq!(n, WAVE_NOTE.len());
        assert!(core::str::from_utf8(&buf[..n]).unwrap().contains("without wave lockstep"));
        assert_eq!(noted, 1);
        assert_eq!(unsafe { cxrs_alloy_deferred_wave_note(0, &mut noted, buf.as_mut_ptr(), buf.len()) }, 0);
        let mut fresh = 0u8;
        assert_eq!(unsafe { cxrs_alloy_deferred_wave_note(1, &mut fresh, buf.as_mut_ptr(), buf.len()) }, 0);
    }

    #[test]
    fn the_rules_forward() {
        assert_eq!(cxrs_alloy_deferred_tiles(1, 1, 3), 1);
        assert_eq!(cxrs_alloy_deferred_tiles(1, 0, 3), 2);
        assert_eq!(cxrs_alloy_deferred_needs_records(0, 0, 0, 0, 1), 1);
        assert_eq!(cxrs_alloy_deferred_full_record(0, 0, 0, 1, 1), 1);
        let on = |[wet, snow, puddles, view]: [f32; 4], spills| cxrs_alloy_surfaces(wet, snow, puddles, view, spills);
        let one = |at| core::array::from_fn(|i| if i == at { 0.5 } else { 0.0 });
        assert_eq!([on([0.0; 4], 0), on(one(0), 0), on(one(1), 0), on(one(2), 0)], [1, 2, 3, 2]);
        assert_eq!([on(one(3), 0), on([0.0; 4], 1)], [0, 0], "a view, a pool");
        let rig = [0.0, 0.0, 0.0, 5.0, 1.0, 1.0, 1.0, 258.0];
        let dyn_page = [0.0, 0.0, 1.0];
        let owed = |cubes, mode| unsafe { cxrs_alloy_deferred_debt_owed(rig.as_ptr(), 8, cubes, dyn_page.as_ptr(), 3, mode, 1) };
        assert_eq!((owed(3, 1), owed(2, 1), owed(3, 0)), (1, 0, 0));
    }

    #[test]
    fn the_abi_holds() {
        let sizes: std::vec::Vec<usize> = (0..8u8).map(|w| cxrs_alloy_deferred_abi(w)).collect();
        assert_eq!(sizes, [52, 312, 20, 32, 84, 224, 32, 256]);
        assert_eq!((cxrs_alloy_deferred_abi(8), cxrs_alloy_deferred_abi(9), cxrs_alloy_deferred_abi(10)), (48, 12, 8));
        assert_eq!(cxrs_alloy_deferred_abi(40), 236);
        assert_eq!(cxrs_alloy_deferred_abi(12), usize::MAX);
    }
}
