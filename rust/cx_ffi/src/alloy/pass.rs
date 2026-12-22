//! The C ABI every Rust Alloy pass shares (`cx_alloy`): splicing a recorded pass into the shim's command list
//! (`cxrs_alloy_take`), and loading or dropping a pass's programs by pass and slot. One pass's own exports live
//! beside this file (`pass_ssao.rs`); the helpers here are theirs too.
//!
//! **Thread:** every export is the game thread's, as the `VkBackend` calls it wraps.

use cx_alloy::programs::dispatch::{Layout, Offer};
use cx_core::graphics::vk::glsl::GlslProgramOut;
use cx_vk::Device;

/// The device behind `p`, or `None` for null or misaligned.
///
/// # Safety
/// A non-null `p` came from `cxrs_vk_dev_create` and was not destroyed.
#[inline]
pub(crate) unsafe fn dev_in<'a>(p: *const Device) -> Option<&'a Device> {
    if p.is_null() || !p.is_aligned() { None } else { Some(unsafe { &*p }) }
}

/// Bytes in: `len` 0 accepts null; else non-null and no size overflow.
///
/// # Safety
/// When accepted, `ptr` is valid for reads of `len` bytes for `'a`.
#[inline]
pub(crate) unsafe fn bytes_in<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || len > isize::MAX as usize {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

/// `n` elements at `p`: 0 accepts null; else non-null, aligned, no size overflow.
///
/// # Safety
/// When accepted, `p` is valid for reads of `n` elements for `'a`.
pub(super) unsafe fn slice_in<'a, T>(p: *const T, n: usize) -> Option<&'a [T]> {
    if n == 0 {
        return Some(&[]);
    }
    if p.is_null() || !p.is_aligned() || n.checked_mul(size_of::<T>())? > isize::MAX as usize {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(p, n) })
}

/// Bytes out, as [`bytes_in`].
///
/// # Safety
/// When accepted, `ptr` is valid for writes of `len` bytes for `'a` and aliases nothing else passed.
#[inline]
pub(crate) unsafe fn bytes_out<'a>(ptr: *mut u8, len: usize) -> Option<&'a mut [u8]> {
    if len == 0 {
        return Some(&mut []);
    }
    if ptr.is_null() || len > isize::MAX as usize {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

/// A single value out: non-null and aligned.
#[inline]
pub(crate) fn out_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

/// Copies the pass recorded last into `dst` (`len` bytes, the count its record answered) and clears it.
/// 1 when copied; 0 when nothing of that length was pending (nothing is written then). **Thread:** game.
///
/// # Safety
/// `dst` is valid for writes of `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_take(dst: *mut u8, len: usize) -> u8 {
    let Some(d) = (unsafe { bytes_out(dst, len) }) else { return 0 };
    u8::from(cx_alloy::encoded::take(d))
}

/// Loads slot `slot` of pass `pass` (`cx_alloy::PASS_*`) from SPIR-V: `a` the vertex stage (or the compute
/// stage, `b` empty), `b` the fragment. `last` 1: the shim has no other text for the slot, so a refusal is
/// final. 0, a refusal code, or `cx_alloy::status::BAD_SLOT`. The shim wakes the pipeline linker after.
/// **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `a` and `b` valid for their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_program_load(
    dev: *const Device,
    pass: u8,
    slot: u8,
    a: *const u8,
    a_len: usize,
    b: *const u8,
    b_len: usize,
    last: u8,
) -> u8 {
    const BAD: u8 = cx_vk::error::Refusal::BadArg.code();
    let (Some(d), Some(a), Some(b)) = (unsafe { dev_in(dev) }, unsafe { bytes_in(a, a_len) }, unsafe { bytes_in(b, b_len) })
    else {
        return BAD;
    };
    let (declares, layout) = (GlslProgramOut::default(), Layout::default());
    cx_alloy::load_program(d, pass, slot, &Offer { label: "", a, b, declares: &declares, layout: &layout, last: last != 0 })
}

/// Drops pass `pass`'s pipelines on `dev` (a shader reload), keeping its targets. 1 for a known pass.
/// **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_programs_drop(dev: *const Device, pass: u8) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    u8::from(cx_alloy::drop_programs(d, pass))
}

#[cfg(test)]
pub(crate) static ENCODER_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_writes_nothing_without_a_pending_record() {
        let _s = ENCODER_SERIAL.lock();
        let mut w = [0xAAu8; 16];
        assert_eq!(unsafe { cxrs_alloy_take(w.as_mut_ptr(), w.len()) }, 0);
        assert_eq!(w, [0xAA; 16]);
        assert_eq!(unsafe { cxrs_alloy_take(core::ptr::null_mut(), 8) }, 0);
        assert_eq!(unsafe { cxrs_alloy_take(core::ptr::null_mut(), 0) }, 0);
    }

    #[test]
    fn a_null_device_is_refused() {
        let a = [0u8; 4];
        let bad = cx_vk::error::Refusal::BadArg.code();
        assert_eq!(unsafe { cxrs_alloy_program_load(core::ptr::null(), 1, 0, a.as_ptr(), 4, a.as_ptr(), 4, 1) }, bad);
        assert_eq!(unsafe { cxrs_alloy_programs_drop(core::ptr::null(), 1) }, 0);
    }
}
