//! The glass pass's C ABI (`cx_alloy::glass`): the frame's panes sorted into layers, and one layer's copies.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::glass::{GLASS, GlassFrame, GlassOut, MAX_LAYERS, Pane};
use cx_vk::Device;

use super::pass::{dev_in, out_ok, slice_in};

/// Sorts the `n` panes at `panes` under the row-major view-projection `vp` (16 floats): their batches far to near into
/// `order` (`n` long), and where each layer ends in it into `ends` (`MAX_LAYERS` long). Answers how many layers there
/// are, at most `layers`; 0 for a bad argument.
///
/// # Safety
/// `panes` readable for `n`, `vp` for 16 floats, `order` writable for `n` and `ends` for 8, all aligned and apart.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_glass_plan(
    panes: *const Pane,
    n: usize,
    vp: *const [f32; 16],
    layers: usize,
    order: *mut i32,
    ends: *mut [i32; MAX_LAYERS],
) -> usize {
    if n == 0 || vp.is_null() || !vp.is_aligned() || !out_ok(order) || !out_ok(ends) {
        return 0;
    }
    let Some(panes) = (unsafe { slice_in(panes, n) }) else { return 0 };
    let order = unsafe { core::slice::from_raw_parts_mut(order, n) };
    GLASS.lock().plan.plan(panes, unsafe { &*vp }, layers, order, unsafe { &mut *ends })
}

/// Records the copies `*frame` asks for into the shared encoder and answers in `*out` (a `cx_alloy::status` code, also
/// returned). `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_glass_record(dev: *const Device, frame: *const GlassFrame, out: *mut GlassOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = GlassOut::default();
    GLASS.lock().record(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `GlassFrame`, 1 `GlassOut`, 2 `Pane`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_glass_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<GlassFrame>(),
        1 => size_of::<GlassOut>(),
        2 => size_of::<Pane>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let (f, mut o) = (GlassFrame::default(), GlassOut::default());
        assert_eq!(unsafe { cxrs_alloy_glass_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        let (vp, mut order, mut ends) = ([0.0; 16], 0, [0; MAX_LAYERS]);
        assert_eq!(unsafe { cxrs_alloy_glass_plan(core::ptr::null(), 1, &vp, 2, &mut order, &mut ends) }, 0);
        assert_eq!(unsafe { cxrs_alloy_glass_plan(&Pane::default(), 0, &vp, 2, &mut order, &mut ends) }, 0);
        assert_eq!(unsafe { cxrs_alloy_glass_plan(&Pane::default(), 1, core::ptr::null(), 2, &mut order, &mut ends) }, 0);
        assert_eq!(unsafe { cxrs_alloy_glass_plan(&Pane::default(), 1, &vp, 2, &mut order, &mut ends) }, 1);
        assert_eq!([0, 1, 2, 3].map(|k| cxrs_alloy_glass_abi_size(k)), [20, 20, 32, 0]);
    }
}
