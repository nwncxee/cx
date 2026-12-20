//! NUI window styling exports (`RustHost.AlloyPass.NuiWindows`): the GUI pass's per-frame apply and finish round
//! nuklear's conversion, the probe text, and the drop shadow's chrome and alpha (`NuiHapticsService`).

use cx_host::services::nui::window_style::{self as ws, NkOffs};

/// Apply every window's properties to nuklear's queue (once per captured frame, before the conversion).
///
/// # Safety
/// `ctx` is zero or nuklear's live context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_windows_apply(ctx: isize, atlas: i32) {
    if ctx != 0 {
        unsafe { ws::apply(&NkOffs::live(), ctx, atlas) };
    }
}

/// Unlink the fade-out ghosts (after the conversion, before the clear).
///
/// # Safety
/// `ctx` is zero or the context [`cxrs_nui_windows_apply`] ran on.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_windows_finish(ctx: isize) {
    if ctx != 0 {
        unsafe { ws::finish(&NkOffs::live(), ctx) };
    }
}

/// The `nui.policyprobe` text (UTF-8), when it changes.
///
/// # Safety
/// `text` points to `len` readable bytes, or `len` is zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_windows_set_probe(text: *const u8, len: usize) {
    let bytes = if text.is_null() || len == 0 { &[][..] } else { unsafe { core::slice::from_raw_parts(text, len) } };
    ws::set_probe(bytes);
}

/// Does `win` draw engine chrome before its first clip? Writes the chrome's lowest bottom edge (NaN without boxes)
/// and the drop shadow's alpha (`capturing`: on a captured frame) — one call per framed window.
///
/// # Safety
/// `mem` is nuklear's queue base and `win` a live window in it; the out pointers are writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_windows_shadow(
    mem: isize,
    allocated: u64,
    win: isize,
    capturing: u8,
    bottom: *mut f32,
    alpha: *mut f32,
) -> u8 {
    if mem == 0 || win == 0 || bottom.is_null() || alpha.is_null() {
        return 0;
    }
    let o = &NkOffs::live();
    let (found, edge) = unsafe { ws::has_chrome(o, mem, allocated, win) };
    unsafe { bottom.write(edge) };
    unsafe { alpha.write(if found { ws::shadow_alpha(o, win, capturing != 0) } else { 0.0 }) };
    u8::from(found)
}

/// [`cxrs_nui_windows_shadow`] for a frame's framed windows at once: `out[i]` answers `wins[i]` for `n` windows,
/// under one lock — one call per frame, not one per window.
///
/// # Safety
/// `mem` is nuklear's queue base and each of `wins` a live window in it; `wins` and `out` hold `n` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_windows_shadows(
    mem: isize,
    allocated: u64,
    wins: *const isize,
    out: *mut ws::Shadow,
    n: usize,
    capturing: u8,
) {
    if mem == 0 || wins.is_null() || out.is_null() || n == 0 {
        return;
    }
    let (wins, out) = unsafe { (core::slice::from_raw_parts(wins, n), core::slice::from_raw_parts_mut(out, n)) };
    unsafe { ws::shadows(&NkOffs::live(), mem, allocated, wins, capturing != 0, out) };
}

/// The size of [`ws::Shadow`], for the managed mirror's check.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_windows_shadow_size() -> usize {
    core::mem::size_of::<ws::Shadow>()
}

/// A window's key: FNV-1a 64 over its 64-byte name up to the terminator.
///
/// # Safety
/// `name` points to 64 readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_windows_hash(name: *const u8) -> u64 {
    if name.is_null() {
        return 0;
    }
    let bytes = unsafe { core::slice::from_raw_parts(name, cx_core::alloy::pass::gui::NAME_BYTES) };
    cx_core::alloy::pass::gui::name_hash(bytes)
}
