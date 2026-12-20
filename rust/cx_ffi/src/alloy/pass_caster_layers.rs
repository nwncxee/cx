//! The layered caster bake's per-flush recordings' C ABI (`cx_alloy::caster::layers`), for the shim's
//! `CasterPass.VkFlushLayered`, `VkFlushTarget` and `VkClearLayer`: the cut blocks, a target's stale layers' clears,
//! and the cut blocks' stride.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::caster::layers::{CasterCuts, LayersOut, record_clears, record_cuts};
use cx_alloy::status::FAILED;
use cx_core::alloy::pass::caster_layers::cut_stride;
use cx_vk::types::ImageId;

use super::pass::out_ok;

/// Records the cut kinds' loose blocks (`*cuts`) into the shared encoder; `*out` says what happened (its
/// status is returned too). `FAILED` for a bad argument.
///
/// # Safety
/// `cuts` readable and `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_caster_cuts(cuts: *const CasterCuts, out: *mut LayersOut) -> u8 {
    if cuts.is_null() || !cuts.is_aligned() || !out_ok(out) {
        return FAILED;
    }
    let c = unsafe { cuts.read() };
    let mut o = LayersOut::default();
    record_cuts(&c, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Records image `image`'s `n` queued layers at `layers` (sorted in place) cleared to `depth`, one clear per
/// contiguous run; `*out` says what happened (its status is returned too). `FAILED` for a bad argument.
///
/// # Safety
/// `layers` readable and writable for `n` aligned items (null when `n` is 0); `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_caster_clears(image: u32, layers: *mut i32, n: i32, depth: f32, out: *mut LayersOut) -> u8 {
    if !out_ok(out) {
        return FAILED;
    }
    let Ok(n) = usize::try_from(n) else { return FAILED };
    let span: &mut [i32] = if n == 0 {
        &mut []
    } else if layers.is_null() || !layers.is_aligned() || n > (isize::MAX as usize) / size_of::<i32>() {
        return FAILED;
    } else {
        unsafe { core::slice::from_raw_parts_mut(layers, n) }
    };
    let mut o = LayersOut::default();
    record_clears(ImageId(image), span, depth, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The cut blocks' stride for the solid and masked programs' loose blocks of `plain` and `mask` bytes at the
/// device's uniform offset alignment `align` (`cx_core`'s `cut_stride`); 0 when refused. Cold: once per program build.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_caster_cut_stride(plain: i32, mask: i32, align: i32) -> i32 {
    cut_stride(plain, mask, align).unwrap_or(0)
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `CasterCuts`, 1 `LayersOut`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_caster_layers_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<CasterCuts>(),
        1 => size_of::<LayersOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_arguments_fail_and_the_sizes_match_the_mirrors() {
        let mut o = LayersOut::default();
        assert_eq!(unsafe { cxrs_alloy_caster_cuts(core::ptr::null(), &mut o) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_caster_clears(3, core::ptr::null_mut(), 2, 1.0, &mut o) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_caster_clears(3, core::ptr::null_mut(), -1, 1.0, &mut o) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_caster_clears(3, core::ptr::null_mut(), 0, 1.0, core::ptr::null_mut()) }, FAILED);
        assert_eq!([cxrs_alloy_caster_layers_abi_size(0), cxrs_alloy_caster_layers_abi_size(1), cxrs_alloy_caster_layers_abi_size(2)], [28, 12, 0]);
        assert_eq!(cxrs_alloy_caster_cut_stride(20, 36, 256), 256);
        assert_eq!(cxrs_alloy_caster_cut_stride(-1, 36, 256), 0);
    }
}
