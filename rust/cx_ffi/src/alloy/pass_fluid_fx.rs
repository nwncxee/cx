//! The fluid effects' C ABI (`cx_alloy::fluid_fx`), for the shim's `AlloyRenderer.VkFluidWater`: one record per
//! step, the splash after the water and the underwater lens late in the frame.
//!
//! **Thread:** every export is the game thread's. At most two calls a frame, none per draw.

use cx_alloy::colour::{COLOUR, FrameBinds};
use cx_alloy::device::PassDevice as _;
use cx_alloy::frame::arena::ARENAS;
use cx_alloy::fluid_fx::{FLUID_FX, FluidFxFrame, FluidFxOut};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// Records one step of the fluid effects into the shared encoder (`FluidFxState::record`). `*out` says what
/// happened (its status is returned too). The upload starts at `arena_from`, the arena's end before the
/// caller staged for this call.
/// `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame`, `binds` readable and `out` writable, all aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fluid_fx_record(
    dev: *const Device,
    frame: *const FluidFxFrame,
    binds: *const FrameBinds,
    arena_from: i32,
    out: *mut FluidFxOut,
) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if frame.is_null() || !frame.is_aligned() || binds.is_null() || !binds.is_aligned() || !out_ok(out) {
        return FAILED;
    }
    let f = unsafe { frame.read() };
    let binds = unsafe { &*binds };
    let mut o = FluidFxOut::default();
    let lent = ARENAS.lock().lend(d.key(), arena_from, |a| {
        let mut colours = COLOUR.lock();
        FLUID_FX.lock().record(&mut colours, d, &f, binds, a, &mut o);
    });
    if lent.is_none() {
        return FAILED;
    }
    unsafe { out.write(o) };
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
        let mut o = FluidFxOut::default();
        let failed = cx_alloy::status::FAILED;
        assert_eq!(unsafe { cxrs_alloy_fluid_fx_record(core::ptr::null(), &f, &b, 0, &mut o) }, failed);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!([0u8, 1, 2].map(|w| cxrs_alloy_fluid_fx_abi_size(w)), [96, 12, 0]);
    }
}
