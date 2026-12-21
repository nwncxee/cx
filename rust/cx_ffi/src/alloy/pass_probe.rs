//! The environment probe's C ABI (`cx_alloy::probe`), for the shim's `AlloyRenderer.VkProbe`: load a stage with
//! its reflected layout, make the targets, record the filter, read what the capture and the readers bind, and
//! follow the cubes' move-backs.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::probe::{PROBE, ProbeFrame, ProbeLayout, ProbeOut, ProbeTrack, ProbeView};
use cx_core::alloy::pass::probe::mips_of;
use cx_vk::Device;
use cx_vk::types::ImageId;

use super::pass::{bytes_in, dev_in, out_ok};

/// Loads program `slot` (`cx_core::alloy::pass::probe::SLOT_*`) from `spirv` with the layout the shim
/// reflected out of it; `last` (1) when the shim has no other text to try. 0, a refusal code, or
/// `cx_alloy::status::BAD_SLOT`.
///
/// # Safety
/// `dev` as [`dev_in`]; `spirv` valid for `len` bytes; `layout` readable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_probe_load(
    dev: *const Device,
    slot: u8,
    spirv: *const u8,
    len: usize,
    layout: *const ProbeLayout,
    last: u8,
) -> u8 {
    let (Some(d), Some(a)) = (unsafe { dev_in(dev) }, unsafe { bytes_in(spirv, len) }) else {
        return cx_vk::error::Refusal::BadArg.code();
    };
    if layout.is_null() || !layout.is_aligned() {
        return cx_vk::error::Refusal::BadArg.code();
    }
    let l = unsafe { layout.read() };
    PROBE.lock().load_program(d, slot, a, &l, last != 0)
}

/// The stages, then the cubes of `size`, the face depth and the blocks: the answer in `*out` (a
/// `cx_alloy::status` code, also returned). `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_probe_ensure(
    dev: *const Device,
    size: i32,
    last_try: u8,
    out: *mut ProbeOut,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = ProbeOut::default();
    PROBE.lock().ensure(d, size, last_try != 0, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Records the filter over the capture into the shared encoder: the answer in `*out` (a `cx_alloy::status`
/// code, also returned). `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_probe_filter(
    dev: *const Device,
    frame: *const ProbeFrame,
    out: *mut ProbeOut,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = ProbeOut::default();
    PROBE.lock().filter(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// What the capture and the probe's readers bind on `dev`, into `*out`; 0 for a bad argument, 1 otherwise.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_probe_view(dev: *const Device, out: *mut ProbeView) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if !out_ok(out) {
        return 0;
    }
    let v = PROBE.lock().view(d);
    unsafe { out.write(v) };
    1
}

/// The cubes' move-back follow on `dev`: `cx_alloy::probe::FOLLOW_*` bits.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_probe_follow(dev: *const Device) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    PROBE.lock().follow(d)
}

/// One follow of caller-held cubes on caller-held `*tex_seen` and `*cap_seen`: the move-back golden drives the
/// pass's own check with it. `cx_alloy::probe::FOLLOW_*` bits; 0 for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `tex_seen` and `cap_seen` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_probe_track_follow(
    dev: *const Device,
    tex: u32,
    cap: u32,
    tex_seen: *mut i32,
    cap_seen: *mut i32,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if !out_ok(tex_seen) || !out_ok(cap_seen) {
        return 0;
    }
    let mut t = ProbeTrack { tex_seen: unsafe { tex_seen.read() }, cap_seen: unsafe { cap_seen.read() } };
    let bits = t.follow(d, ImageId(tex), ImageId(cap));
    unsafe {
        tex_seen.write(t.tex_seen);
        cap_seen.write(t.cap_seen);
    }
    bits
}

/// Levels in a `size`-square chain down to one texel (C# `EnvProbe.MipsOf`).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_probe_mips_of(size: i32) -> i32 {
    mips_of(size)
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `ProbeLayout`, 1 `ProbeFrame`, 2
/// `ProbeOut`, 3 `ProbeView`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_probe_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<ProbeLayout>(),
        1 => size_of::<ProbeFrame>(),
        2 => size_of::<ProbeOut>(),
        3 => size_of::<ProbeView>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = ProbeFrame::default();
        let mut o = ProbeOut::default();
        let null = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_probe_filter(null, &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_probe_ensure(null, 128, 0, &mut o) }, cx_alloy::status::FAILED);
        let l = ProbeLayout::default();
        assert_ne!(unsafe { cxrs_alloy_probe_load(null, 0, [1u8].as_ptr(), 1, &l, 1) }, 0);
        let mut v = ProbeView::default();
        assert_eq!(unsafe { cxrs_alloy_probe_view(null, &mut v) }, 0);
        assert_eq!(unsafe { cxrs_alloy_probe_follow(null) }, 0);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!(cxrs_alloy_probe_abi_size(0), 68);
        assert_eq!(cxrs_alloy_probe_abi_size(1), 16);
        assert_eq!(cxrs_alloy_probe_abi_size(2), 12);
        assert_eq!(cxrs_alloy_probe_abi_size(3), 32);
        assert_eq!(cxrs_alloy_probe_abi_size(4), 0);
        assert_eq!(cxrs_alloy_probe_mips_of(128), 8);
    }
}
