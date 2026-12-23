//! The lightmap bake's C ABI (`cx_alloy::lightmap`), for the shim's `LightmapBake.Vk` and
//! `AlloyRenderer.VkLightmap`: the pages, the scratch and the readback buffer made and freed, and each bake, encode,
//! cell copy, carry-over, clear and readback recorded into the shared encoder. Every call writes the pass's ids
//! back into `*view`, the shim's copy, so a read of them is no call.
//!
//! **Thread:** every export is the game thread's. Cold: a few calls a baking frame, none on a frame that bakes
//! nothing.

use cx_alloy::colour::{Arena, COLOUR, FrameBinds};
use cx_alloy::frame::arena::ARENAS;
use cx_alloy::lightmap::{
    LIGHTMAP, LightmapBakeFrame, LightmapBakeInputs, LightmapCell, LightmapDraw, LightmapEncodeFrame, LightmapOut,
    LightmapState, LightmapView,
};
use cx_vk::Device;
use cx_vk::types::{BufferBinding, ImageBinding, VertexLayoutId};

use super::pass::{dev_in, out_ok};

const FAILED: u8 = cx_alloy::status::FAILED;

/// A bake's lists (C# mirror `RustAlloyLightmapLists`, 32 bytes): its draws, the step's own sampled images,
/// and its loose block in the arena, at a negative offset for none.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct LightmapLists {
    pub draws: *const LightmapDraw,
    pub own: *const ImageBinding,
    pub n_draws: i32,
    pub n_own: i32,
    pub loose_at: i32,
    pub loose_len: i32,
}

/// `n` aligned items at `p`, `None` when not (`n` 0 accepts null).
///
/// # Safety
/// When accepted, `p` is valid for reads of `n` items for `'a`.
unsafe fn items<'a, T>(p: *const T, n: i32) -> Option<&'a [T]> {
    let n = usize::try_from(n).ok()?;
    if n == 0 {
        return Some(&[]);
    }
    if p.is_null() || !p.is_aligned() || n > (isize::MAX as usize) / size_of::<T>() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(p, n) })
}

/// Runs `op` on the pass with the device, then writes the view and the answer back. FAILED for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `view` and `out` writable and aligned.
unsafe fn with(
    dev: *const Device,
    view: *mut LightmapView,
    out: *mut LightmapOut,
    op: impl FnOnce(&Device, &mut LightmapState, &mut LightmapOut),
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if !out_ok(view) || !out_ok(out) {
        return FAILED;
    }
    let mut o = LightmapOut::default();
    let mut all = LIGHTMAP.lock();
    let s = all.on(cx_alloy::device::PassDevice::key(d));
    op(d, s, &mut o);
    unsafe {
        view.write(s.view());
        out.write(o);
    }
    o.status
}

/// A new frame: the arrays superseded last frame go.
///
/// # Safety
/// As [`with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_frame(dev: *const Device, view: *mut LightmapView, out: *mut LightmapOut) -> u8 {
    unsafe {
        with(dev, view, out, |d, s, o| {
            s.frame(d);
            o.status = cx_alloy::status::READY;
        })
    }
}

/// The pages' sampler and the record buffer of `chart_bytes` (`LightmapState::ensure`).
///
/// # Safety
/// As [`with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_ensure(
    dev: *const Device,
    chart_bytes: i64,
    last_try: u8,
    view: *mut LightmapView,
    out: *mut LightmapOut,
) -> u8 {
    unsafe { with(dev, view, out, |d, s, o| s.ensure(d, chart_bytes, last_try != 0, o)) }
}

/// The scratch at `cols` columns (`LightmapState::scratch`).
///
/// # Safety
/// As [`with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_scratch(
    dev: *const Device,
    cols: i32,
    last_try: u8,
    view: *mut LightmapView,
    out: *mut LightmapOut,
) -> u8 {
    unsafe { with(dev, view, out, |d, s, o| s.scratch(d, cols, last_try != 0, o)) }
}

/// The scratch and the readback buffer freed.
///
/// # Safety
/// As [`with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_free_scratch(dev: *const Device, view: *mut LightmapView, out: *mut LightmapOut) -> u8 {
    unsafe {
        with(dev, view, out, |d, s, o| {
            s.free_scratch(d);
            o.status = cx_alloy::status::READY;
        })
    }
}

/// The page arrays grown to `target` layers (`LightmapState::grow`).
///
/// # Safety
/// As [`with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_grow(
    dev: *const Device,
    target: i32,
    record: u8,
    clear_due: u8,
    last_try: u8,
    view: *mut LightmapView,
    out: *mut LightmapOut,
) -> u8 {
    unsafe { with(dev, view, out, |d, s, o| s.grow(d, target, record != 0, clear_due != 0, last_try != 0, o)) }
}

/// Plane C's every layer cleared.
///
/// # Safety
/// As [`with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_clear(dev: *const Device, view: *mut LightmapView, out: *mut LightmapOut) -> u8 {
    unsafe { with(dev, view, out, |d, s, o| s.clear(d, o)) }
}

/// The page arrays freed, held to the next frame when `defer`.
///
/// # Safety
/// As [`with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_free_pages(
    dev: *const Device,
    defer: u8,
    view: *mut LightmapView,
    out: *mut LightmapOut,
) -> u8 {
    unsafe {
        with(dev, view, out, |d, s, o| {
            s.free_pages(d, defer != 0);
            o.status = cx_alloy::status::READY;
        })
    }
}

/// `n` landed cells copied from the blocks into the pages (`LightmapState::cells`).
///
/// # Safety
/// As [`with`]; `cells` valid for `n` aligned items.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_cells(
    dev: *const Device,
    cells: *const LightmapCell,
    n: i32,
    band_x: i32,
    view: *mut LightmapView,
    out: *mut LightmapOut,
) -> u8 {
    let Some(cells) = (unsafe { items(cells, n) }) else { return FAILED };
    unsafe { with(dev, view, out, |d, s, o| s.cells(d, cells, band_x, o)) }
}

/// A page region copied into the readback buffer (`LightmapState::readback`).
///
/// # Safety
/// As [`with`]; `region` readable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_readback(
    dev: *const Device,
    region: *const LightmapCell,
    last_try: u8,
    view: *mut LightmapView,
    out: *mut LightmapOut,
) -> u8 {
    if region.is_null() || !region.is_aligned() {
        return FAILED;
    }
    let r = unsafe { region.read() };
    unsafe { with(dev, view, out, |d, s, o| s.readback(d, &r, last_try != 0, o)) }
}

/// The bake program's `Static` pipelines made ahead (`LightmapState::ready`).
///
/// # Safety
/// As [`with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_ready(
    dev: *const Device,
    prog: u64,
    layout: u32,
    view: *mut LightmapView,
    out: *mut LightmapOut,
) -> u8 {
    let mut colours = COLOUR.lock();
    unsafe { with(dev, view, out, |d, s, o| s.ready(&mut colours, d, prog, VertexLayoutId(layout), o)) }
}

/// The arena's slice of `len` bytes at `at`; `None` for a negative offset.
fn slice_of(a: &Arena<'_>, at: i32, len: i32) -> Option<BufferBinding> {
    (at >= 0).then(|| BufferBinding { slot: 0, buffer: a.buffer(), offset: i64::from(at), bytes: i64::from(len.max(0)) })
}

/// One bake step recorded (`LightmapState::bake`); its upload starts at `arena_from`, the arena's
/// end before the caller staged for it.
///
/// # Safety
/// As [`with`] and [`lend`]; `frame`, `lists`, `binds` readable and aligned, the lists valid for their counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_bake(
    dev: *const Device,
    frame: *const LightmapBakeFrame,
    lists: *const LightmapLists,
    binds: *const FrameBinds,
    arena_from: i32,
    view: *mut LightmapView,
    out: *mut LightmapOut,
) -> u8 {
    if frame.is_null() || !frame.is_aligned() || lists.is_null() || !lists.is_aligned() || binds.is_null() || !binds.is_aligned() {
        return FAILED;
    }
    let (f, l, binds) = unsafe { (frame.read(), lists.read(), &*binds) };
    let (Some(draws), Some(own)) = (unsafe { items(l.draws, l.n_draws) }, unsafe { items(l.own, l.n_own) }) else {
        return FAILED;
    };
    let mut colours = COLOUR.lock();
    let mut status = FAILED;
    let lent = ARENAS.lock().lend(dev as usize, arena_from, |a| {
        let input = LightmapBakeInputs { draws, loose: slice_of(a, l.loose_at, l.loose_len), own, binds };
        status = unsafe { with(dev, view, out, |d, s, o| s.bake(&mut colours, d, &f, &input, a, o)) };
    });
    if lent.is_some() { status } else { FAILED }
}

/// One band encoded (`LightmapState::encode`), over its loose block in the arena.
///
/// # Safety
/// As [`with`] and [`lend`]; `frame` readable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lightmap_encode(
    dev: *const Device,
    frame: *const LightmapEncodeFrame,
    arena_from: i32,
    view: *mut LightmapView,
    out: *mut LightmapOut,
) -> u8 {
    if frame.is_null() || !frame.is_aligned() {
        return FAILED;
    }
    let f = unsafe { frame.read() };
    let mut status = FAILED;
    let lent = ARENAS.lock().lend(dev as usize, arena_from, |a| {
        let loose = slice_of(a, f.loose_at, f.loose_len);
        status = unsafe { with(dev, view, out, |d, s, o| s.encode(d, &f, loose, a, o)) };
    });
    if lent.is_some() { status } else { FAILED }
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `LightmapView`, 1 `LightmapOut`,
/// 2 `LightmapDraw`, 3 `LightmapBakeFrame`, 4 `LightmapEncodeFrame`, 5 `LightmapCell`, 6 `LightmapLists`; 0 for
/// another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_lightmap_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<LightmapView>(),
        1 => size_of::<LightmapOut>(),
        2 => size_of::<LightmapDraw>(),
        3 => size_of::<LightmapBakeFrame>(),
        4 => size_of::<LightmapEncodeFrame>(),
        5 => size_of::<LightmapCell>(),
        6 => size_of::<LightmapLists>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let (mut v, mut o) = (LightmapView::default(), LightmapOut::default());
        unsafe {
            assert_eq!(cxrs_alloy_lightmap_scratch(core::ptr::null(), 2064, 0, &mut v, &mut o), FAILED);
            assert_eq!(cxrs_alloy_lightmap_cells(core::ptr::null(), core::ptr::null(), 1, 0, &mut v, &mut o), FAILED);
            assert_eq!(cxrs_alloy_lightmap_readback(core::ptr::null(), core::ptr::null(), 0, &mut v, &mut o), FAILED);
            let f = LightmapEncodeFrame::default();
            assert_eq!(cxrs_alloy_lightmap_encode(core::ptr::null(), &f, 0, &mut v, &mut o), FAILED);
        }
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        let sizes: [usize; 8] = core::array::from_fn(|i| cxrs_alloy_lightmap_abi_size(i as u8));
        assert_eq!(sizes, [64, 16, 48, 56, 52, 20, 32, 0]);
    }
}
