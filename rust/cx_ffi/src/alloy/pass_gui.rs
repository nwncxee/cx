//! The GUI pass's C ABI (`cx_alloy::gui`), for the shim's `GuiPassVk`: its programs by the id the shim gives, a
//! flush's begin over the frame's terms and the views' targets, then one call per step -- the frame's clear, a run
//! of captured layers, the window list, the theme reveal -- each recording into the shared encoder over arrays the
//! shim filled.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::frame::engine::EngineTerms;
use cx_alloy::gui::{GUI, GuiBind, GuiDraw, GuiFrame, GuiLayer, GuiOut, GuiSwap, GuiTheme, GuiView, GuiWin, GuiWinBind, UiCmd};
use cx_vk::Device;
use cx_vk::types::VertexLayoutId;

use super::pass::{dev_in, out_ok, slice_in};

/// `n` elements at `p`, writable: 0 accepts null; else non-null, aligned, no size overflow.
///
/// # Safety
/// When accepted, `p` is valid for reads and writes of `n` elements for `'a`, and nothing else reaches them.
unsafe fn slice_mut_in<'a, T>(p: *mut T, n: usize) -> Option<&'a mut [T]> {
    if n == 0 {
        return Some(&mut []);
    }
    if p.is_null() || !p.is_aligned() || n.checked_mul(size_of::<T>())? > isize::MAX as usize {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(p, n) })
}

/// `*p`, when readable.
///
/// # Safety
/// `p` null or valid for a read.
pub(super) unsafe fn read_in<T: Copy>(p: *const T) -> Option<T> {
    (!p.is_null() && p.is_aligned()).then(|| unsafe { p.read() })
}

/// Writes `o` to `out` and answers its status.
///
/// # Safety
/// `out` passed [`out_ok`].
unsafe fn answer(out: *mut GuiOut, o: GuiOut) -> u8 {
    unsafe { out.write(o) };
    o.status
}

/// Program `id` and its pipelines go (the shim let its program go).
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_gui_drop(dev: *const Device, id: u32) {
    if let Some(d) = unsafe { dev_in(dev) } {
        GUI.lock().drop_one(d, id);
    }
}

/// Is program `id` loaded (1), refused for good (2), or neither (0)?
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_gui_has(id: u32) -> u8 {
    GUI.lock().has(id)
}

/// Window program `kind`'s pipeline over `layout` into format `fmt`, made now (the loading hold's prewarm).
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_gui_prewarm(dev: *const Device, kind: u32, layout: u32, fmt: u8) {
    if let Some(d) = unsafe { dev_in(dev) } {
        GUI.lock().prewarm(d, kind, VertexLayoutId(layout), fmt);
    }
}

/// Every target the pass made goes (the GUI's state is let go).
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_gui_release(dev: *const Device) {
    if let Some(d) = unsafe { dev_in(dev) } {
        GUI.lock().release(d);
    }
}

/// A flush begins over `*frame`, the `view_n` views' targets and the engine block's terms a twin
/// binds: READY, or BAD_SLOT (no loose arena; nothing records until the next begin).
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` and `engine` readable and aligned; `views` valid for its count (0 accepts null).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_gui_begin(
    dev: *const Device,
    frame: *const GuiFrame,
    views: *const GuiView,
    view_n: usize,
    engine: *const EngineTerms,
) -> u8 {
    const BAD: u8 = cx_alloy::status::BAD_SLOT;
    let Some(d) = (unsafe { dev_in(dev) }) else { return BAD };
    let parts = unsafe { (read_in(frame), slice_in(views, view_n), read_in(engine)) };
    let (Some(f), Some(v), Some(e)) = parts else { return BAD };
    GUI.lock().begin(d, &f, v, &e)
}

/// Records the frame's clear (the screen to `*rgba`, its depth to the far plane). The status, also in `out`.
///
/// # Safety
/// `dev` as [`dev_in`]; `rgba` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_gui_clear(dev: *const Device, rgba: *const [f32; 4], out: *mut GuiOut) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    let Some(c) = (unsafe { read_in(rgba) }) else { return FAILED };
    if !out_ok(out) {
        return FAILED;
    }
    let mut o = GuiOut::default();
    GUI.lock().clear(d, c, &mut o);
    unsafe { answer(out, o) }
}

/// The captured layers' arrays (C# mirror `RustAlloyGuiArrays`): each pointer valid for its count for the call
/// only, a count of 0 accepting null; `draws` also written (each draw's weighted bit and trace routes).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct GuiArrays {
    pub layers: *const GuiLayer,
    pub layer_n: usize,
    pub draws: *mut GuiDraw,
    pub draw_n: usize,
    pub maps: *const GuiBind,
    pub map_n: usize,
    /// The flush's draw records, in floats.
    pub recs: *const f32,
    pub rec_n: usize,
}

/// Records layers `from`..`to` of `*a` (C# `Record`): RECORDED (splice `out.bytes`), FAILED (the loose arena is
/// full: the flush refuses), or BAD_SLOT (no flush begun). Also in `out`.
///
/// # Safety
/// `dev` as [`dev_in`]; `a` readable and aligned, its pointers as [`GuiArrays`] says; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_gui_record(dev: *const Device, a: *const GuiArrays, from: u32, to: u32, out: *mut GuiOut) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    let Some(a) = (unsafe { read_in(a) }) else { return FAILED };
    if !out_ok(out) {
        return FAILED;
    }
    let parts = unsafe {
        (slice_in(a.layers, a.layer_n), slice_mut_in(a.draws, a.draw_n), slice_in(a.maps, a.map_n), slice_in(a.recs, a.rec_n))
    };
    let (Some(layers), Some(draws), Some(maps), Some(recs)) = parts else { return FAILED };
    let mut o = GuiOut::default();
    GUI.lock().record(d, layers, draws, maps, recs, from as usize, to as usize, &mut o);
    unsafe { answer(out, o) }
}

/// Records CX's window list over `*win`: `cmds` (C#'s `UiCmd` list, read in place), each command's binds (its
/// texture, its palette) and the palette icons' PLT rows. As [`cxrs_alloy_gui_record`] answers.
///
/// # Safety
/// `dev` as [`dev_in`]; `win` readable and aligned; the arrays valid for their counts (0 accepts null); `out`
/// writable and aligned.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_alloy_gui_windows(
    dev: *const Device,
    win: *const GuiWin,
    cmds: *const UiCmd,
    cmd_n: usize,
    binds: *const GuiWinBind,
    bind_n: usize,
    rows: *const i32,
    row_n: usize,
    out: *mut GuiOut,
) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if !out_ok(out) {
        return FAILED;
    }
    let parts = unsafe { (read_in(win), slice_in(cmds, cmd_n), slice_in(binds, bind_n), slice_in(rows, row_n)) };
    let (Some(w), Some(c), Some(b), Some(r)) = parts else { return FAILED };
    let mut o = GuiOut::default();
    GUI.lock().windows(d, &w, c, b, r, &mut o);
    unsafe { answer(out, o) }
}

/// Records the theme reveal over `*theme`. As [`cxrs_alloy_gui_record`] answers.
///
/// # Safety
/// `dev` as [`dev_in`]; `theme` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_gui_theme(dev: *const Device, theme: *const GuiTheme, out: *mut GuiOut) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    let Some(t) = (unsafe { read_in(theme) }) else { return FAILED };
    if !out_ok(out) {
        return FAILED;
    }
    let mut o = GuiOut::default();
    GUI.lock().theme(d, &t, &mut o);
    unsafe { answer(out, o) }
}

/// Records the area-change effect over `*swap`. As [`cxrs_alloy_gui_record`] answers.
///
/// # Safety
/// `dev` as [`dev_in`]; `swap` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_gui_swap(dev: *const Device, swap: *const GuiSwap, out: *mut GuiOut) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    let Some(t) = (unsafe { read_in(swap) }) else { return FAILED };
    if !out_ok(out) {
        return FAILED;
    }
    let mut o = GuiOut::default();
    GUI.lock().swap(d, &t, &mut o);
    unsafe { answer(out, o) }
}

/// 1 when the area-change effect can draw into format `fmt` at once, its pipeline made by this call when it was not.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_gui_swap_ready(dev: *const Device, fmt: u8) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    GUI.lock().swap_ready(d, fmt) as u8
}

/// The byte size of the mirrored struct `which` names, for the shim's mirror check: 0 `GuiBind`, 1 `GuiLayer`,
/// 2 `GuiDraw`, 3 `GuiView`, 4 `GuiFrame`, 5 `UiCmd`, 6 `GuiWin`, 7 `GuiTheme`, 8 `GuiOut`, 9 `GuiArrays`,
/// 10 `GuiWinBind`, 11 `GuiSwap`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_gui_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<GuiBind>(),
        1 => size_of::<GuiLayer>(),
        2 => size_of::<GuiDraw>(),
        3 => size_of::<GuiView>(),
        4 => size_of::<GuiFrame>(),
        5 => size_of::<UiCmd>(),
        6 => size_of::<GuiWin>(),
        7 => size_of::<GuiTheme>(),
        8 => size_of::<GuiOut>(),
        9 => size_of::<GuiArrays>(),
        10 => size_of::<GuiWinBind>(),
        11 => size_of::<GuiSwap>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let null = core::ptr::null();
        let mut o = GuiOut::default();
        let failed = cx_alloy::status::FAILED;
        assert_eq!(unsafe { cxrs_alloy_gui_begin(null, &GuiFrame::default(), core::ptr::null(), 0, core::ptr::null()) }, cx_alloy::status::BAD_SLOT);
        assert_eq!(unsafe { cxrs_alloy_gui_clear(null, &[0.0; 4], &mut o) }, failed);
        let a = GuiArrays {
            layers: core::ptr::null(),
            layer_n: 1,
            draws: core::ptr::null_mut(),
            draw_n: 0,
            maps: core::ptr::null(),
            map_n: 0,
            recs: core::ptr::null(),
            rec_n: 0,
        };
        assert_eq!(unsafe { cxrs_alloy_gui_record(null, &a, 0, 1, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_gui_windows(null, &GuiWin::default(), core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_gui_theme(null, &GuiTheme::default(), &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_gui_swap(null, &GuiSwap::default(), &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_gui_swap_ready(null, 0) }, 0);
        assert_eq!(unsafe { slice_mut_in::<GuiDraw>(core::ptr::null_mut(), 2) }.map(|s| s.len()), None);
        assert_eq!(unsafe { slice_mut_in::<GuiDraw>(core::ptr::null_mut(), 0) }.map(|s| s.len()), Some(0));
        assert_eq!(unsafe { read_in::<GuiFrame>(core::ptr::null()) }, None);
        let sizes: [usize; 12] = core::array::from_fn(|i| cxrs_alloy_gui_abi_size(i as u8));
        assert_eq!(sizes, [8, 60, 120, 48, 96, 104, 180, 56, 24, 64, 16, 220]);
        assert_eq!(cxrs_alloy_gui_abi_size(12), 0);
    }
}
