//! The fluid effects' C ABI (`cx_alloy::fluid_fx`), for the shim's `AlloyRenderer.VkFluidWater`: one record per
//! step, the splash after the water and the underwater lens late in the frame.
//!
//! **Thread:** every export is the game thread's. At most two calls a frame, none per draw.

use cx_alloy::colour::{Arena, ArenaView, COLOUR, FrameBinds};
use cx_alloy::fluid_fx::{FLUID_FX, FluidFxFrame, FluidFxOut};
use cx_vk::Device;

use super::pass::{bytes_out, dev_in, out_ok};

/// Records one step of the fluid effects into the shared encoder (`FluidFxState::record`). `*out` says what
/// happened (its status is returned too) and `arena.used` comes back as the record left it.
/// `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame`, `binds` readable and `arena`, `out` writable, all aligned; `arena.bytes` valid
/// for writes of `arena.cap` bytes and aliasing nothing else passed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fluid_fx_record(
    dev: *const Device,
    frame: *const FluidFxFrame,
    binds: *const FrameBinds,
    arena: *mut ArenaView,
    out: *mut FluidFxOut,
) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if frame.is_null() || !frame.is_aligned() || binds.is_null() || !binds.is_aligned() || !out_ok(arena) || !out_ok(out) {
        return FAILED;
    }
    let (f, mut view) = unsafe { (frame.read(), arena.read()) };
    let binds = unsafe { &*binds };
    let Some(bytes) = (unsafe { bytes_out(view.bytes, usize::try_from(view.cap).unwrap_or(usize::MAX)) }) else {
        return FAILED;
    };
    let Some(mut a) = Arena::new(bytes, view.from, view.used, view.align, view.buffer) else { return FAILED };
    let mut o = FluidFxOut::default();
    let mut colours = COLOUR.lock();
    FLUID_FX.lock().record(&mut colours, d, &f, binds, &mut a, &mut o);
    view.used = o.used;
    unsafe {
        arena.write(view);
        out.write(o);
    }
    o.status
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `FluidFxFrame`, 1 `FluidFxOut`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fluid_fx_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<FluidFxFrame>(),
        1 => size_of::<FluidFxOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = FluidFxFrame::default();
        let b = FrameBinds::default();
        let mut bytes = [0u8; 64];
        let mut v = ArenaView { bytes: bytes.as_mut_ptr(), cap: 64, from: 0, used: 0, align: 16, buffer: cx_vk::types::BufferId(1), _pad: 0 };
        let mut o = FluidFxOut::default();
        let failed = cx_alloy::status::FAILED;
        assert_eq!(unsafe { cxrs_alloy_fluid_fx_record(core::ptr::null(), &f, &b, &mut v, &mut o) }, failed);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!([0u8, 1, 2].map(|w| cxrs_alloy_fluid_fx_abi_size(w)), [96, 16, 0]);
    }
}
