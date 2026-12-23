//! The air pass's C ABI (`cx_alloy::air`), for the shim's `AlloyRenderer.VkAir`: one record a frame.
//!
//! **Thread:** every export is the game thread's. One call a frame, none per draw.

use cx_alloy::air::{AIR, AirDraw, AirFrame, AirOut, DustSets};
use cx_alloy::colour::{COLOUR, FrameBinds};
use cx_alloy::device::PassDevice as _;
use cx_alloy::frame::arena::ARENAS;
use cx_vk::Device;

use super::pass::{dev_in, out_ok};
use super::pass_colour::own_of;
use super::pass_fog::{FogBindSet, set_in};

/// Records the frame's air into the shared encoder (`AirState::record`): `march` the dust's set and `lift` what its lift
/// binds of its own, by slot, both null for no dust this frame. `*out` says what happened (its status is returned too). The upload
/// starts at `arena_from`, the arena's end before the caller staged for this call.
/// `cx_alloy::status::FAILED` for a bad argument, a device with no arena, or one of the two sets alone.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame`, `binds` readable and `out` writable, all aligned; `march` and `lift` null or
/// as [`set_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_air_record(
    dev: *const Device,
    frame: *const AirFrame,
    march: *const FogBindSet,
    lift: *const FogBindSet,
    binds: *const FrameBinds,
    arena_from: i32,
    out: *mut AirOut,
) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if frame.is_null() || !frame.is_aligned() || binds.is_null() || !binds.is_aligned() || !out_ok(out) {
        return FAILED;
    }
    let sets = match (march.is_null(), lift.is_null()) {
        (true, true) => None,
        (false, false) => match unsafe { (set_in(march), set_in(lift)) } {
            (Some(march), Some(lift)) => Some(DustSets { march, lift: own_of(&lift) }),
            _ => return FAILED,
        },
        _ => return FAILED,
    };
    let f = unsafe { frame.read() };
    let binds = unsafe { &*binds };
    let mut o = AirOut::default();
    let lent = ARENAS.lock().lend(d.key(), arena_from, |a| {
        let mut colours = COLOUR.lock();
        AIR.lock().record(&mut colours, d, &f, sets.as_ref(), binds, a, &mut o);
    });
    if lent.is_none() {
        return FAILED;
    }
    unsafe { out.write(o) };
    o.status
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `AirFrame`, 1 `AirDraw`, 2 `AirOut`; 0 for
/// another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_air_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<AirFrame>(),
        1 => size_of::<AirDraw>(),
        2 => size_of::<AirOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = AirFrame::default();
        let b = FrameBinds::default();
        let mut o = AirOut::default();
        let none = core::ptr::null();
        let failed = cx_alloy::status::FAILED;
        assert_eq!(unsafe { cxrs_alloy_air_record(core::ptr::null(), &f, none, none, &b, 0, &mut o) }, failed);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!([0u8, 1, 2, 3].map(|w| cxrs_alloy_air_abi_size(w)), [176, 56, 12, 0]);
    }
}
