//! The weather surface maps' C ABI (`cx_alloy::wx_surface`), for the shim's `AlloyRenderer.VkWxSurface`: the stages
//! begun, the frame's copy and dispatches recorded in one call, and the ripple tile's pacing.
//!
//! **Thread:** every export is the game thread's. Three calls a frame at most, none per dispatch.

use cx_alloy::wx_surface::{Step, SurfaceBegin, SurfaceOut, WX_SURFACE};
use cx_core::alloy::pass::wx_surface::MAX_STEPS;
use cx_vk::Device;
use cx_vk::types::{CopyImageCmd, ImageId};

use super::pass::{dev_in, out_ok};
use super::pass_fog::{FogBindSet, set_in};

const FAILED: u8 = cx_alloy::status::FAILED;

/// One dispatch as the shim hands it (C# mirror `RustAlloyWxStep`, 64 bytes): its bindings, its stage's slot, the
/// texels it covers and the map it writes.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct WxStep {
    pub set: FogBindSet,
    pub slot: u8,
    pub _pad: [u8; 3],
    pub w: i32,
    pub h: i32,
    pub target: u32,
}

/// Whether every stage stands on `dev` (`SurfaceState::begin`), answered in `*out` (its status also returned):
/// `READY`, load the `out.need` slots, or nothing is written until a shader reload. `FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_wx_surface_begin(dev: *const Device, out: *mut SurfaceBegin) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if !out_ok(out) {
        return FAILED;
    }
    let mut o = SurfaceBegin::default();
    WX_SURFACE.lock().begin(d, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Records `copy` (null: none) and the `n` dispatches at `steps` into the shared encoder; `RECORDED` with the
/// bytes for `cxrs_alloy_take`. `FAILED` for a bad argument or more than `MAX_STEPS` dispatches.
///
/// # Safety
/// `copy` null or readable and aligned; `steps` valid for `n` reads and aligned (null at 0), each step's set as
/// [`set_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_wx_surface_record(
    copy: *const CopyImageCmd,
    steps: *const WxStep,
    n: u32,
    out: *mut SurfaceOut,
) -> u8 {
    if !out_ok(out) || n > MAX_STEPS || (!copy.is_null() && !copy.is_aligned()) {
        return FAILED;
    }
    if n > 0 && (steps.is_null() || !steps.is_aligned()) {
        return FAILED;
    }
    let c = if copy.is_null() { None } else { Some(unsafe { copy.read() }) };
    let mut buf = [Step::EMPTY; MAX_STEPS as usize];
    for (i, b) in buf.iter_mut().enumerate().take(n as usize) {
        let s = unsafe { steps.add(i).read() };
        let Some(set) = (unsafe { set_in(&s.set) }) else { return FAILED };
        *b = Step { set, slot: s.slot, w: s.w, h: s.h, target: ImageId(s.target) };
    }
    let mut o = SurfaceOut::default();
    WX_SURFACE.lock().record(c.as_ref(), &buf[..n as usize], &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Whether this frame writes the ripple tile, at timestamp `now` of a `freq`-tick clock (1) or not (0).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_wx_surface_ripple_due(now: i64, freq: i64) -> u8 {
    WX_SURFACE.lock().ripple_due(now, freq) as u8
}

/// The ripple tile holds nothing (no rain, a new or moved tile): the next ask writes it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_wx_surface_ripple_reset() {
    WX_SURFACE.lock().ripple_reset();
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `SurfaceBegin`, 1 `SurfaceOut`, 2 [`WxStep`];
/// 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_wx_surface_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<SurfaceBegin>(),
        1 => size_of::<SurfaceOut>(),
        2 => size_of::<WxStep>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let mut b = SurfaceBegin::default();
        let mut o = SurfaceOut::default();
        assert_eq!(unsafe { cxrs_alloy_wx_surface_begin(core::ptr::null(), &mut b) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_wx_surface_record(core::ptr::null(), core::ptr::null(), 1, &mut o) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_wx_surface_record(core::ptr::null(), core::ptr::null(), 9, &mut o) }, FAILED);
        let sizes = [0u8, 1, 2, 3].map(|w| cxrs_alloy_wx_surface_abi_size(w));
        assert_eq!(sizes, [4, 12, 64, 0]);
    }
}
