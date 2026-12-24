//! The post stack's stages' C ABI (`cx_alloy::stack`), for the shim's `PostStack` and `SmaaStage`: one stage
//! draw recorded into the shared encoder, the hosted chain's (`fbpost`) with its terms and images. The stages load
//! through `cxrs_prog_load` (pass `cx_alloy::PASS_STACK`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::resolve::ResolveOut;
use cx_alloy::frame::feat::FeatTerms;
use cx_alloy::stack::{HostTerms, Hosted, STACK, StageFrame};
use cx_vk::Device;
use cx_vk::types::ImageBinding;

use super::pass::{dev_in, out_ok};

/// Records the stage draw `*frame` names into the shared encoder; answers what the shim does next in `*out` (a
/// `cx_alloy::status` code, also returned): splice `out.bytes` with `cxrs_alloy_take`, load the stage, or make room
/// and record again with `last_try`. `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_stack_record(dev: *const Device, frame: *const StageFrame, out: *mut ResolveOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = ResolveOut::default();
    STACK.lock().record(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// `n` items at `p`; null is fine when `n` is 0.
///
/// # Safety
/// `p` readable for `n` items when `n` is not 0.
unsafe fn items<'a, T>(p: *const T, n: u32) -> Option<&'a [T]> {
    if n == 0 {
        return Some(&[]);
    }
    if p.is_null() || !p.is_aligned() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(p, n as usize) })
}

/// [`cxrs_alloy_stack_record`] for the hosted chain's stage: `*host` its terms, `own` (`own_n` items) the native
/// stage's sampled images by binding, `storage` (`storage_n`) its storage images.
///
/// # Safety
/// As [`cxrs_alloy_stack_record`]; `host` readable and aligned; each array as [`items`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_alloy_stack_record_hosted(
    dev: *const Device,
    frame: *const StageFrame,
    host: *const HostTerms,
    own: *const ImageBinding,
    own_n: u32,
    storage: *const ImageBinding,
    storage_n: u32,
    out: *mut ResolveOut,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || host.is_null() || !host.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let (Some(own), Some(storage_images)) = (unsafe { items(own, own_n) }, unsafe { items(storage, storage_n) }) else {
        return cx_alloy::status::FAILED;
    };
    let f = unsafe { frame.read() };
    let terms = unsafe { &*host };
    let mut o = ResolveOut::default();
    STACK.lock().record_with(d, &f, Some(Hosted { terms, own, storage_images }), &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Whether the stage in `slot` can draw into one `fmt` target now (`cx_alloy::stack::StackState::ready`): 0, 1 when its
/// refusal stands, 2 when the device builds its pipeline again; plus 4 when its program reads the engine block.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_stack_ready(dev: *const Device, slot: u8, fmt: u8) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::reflect::SKIP_STANDS };
    STACK.lock().ready(d, slot, fmt)
}

/// 1 when the program in stage slot `slot` declares the loose member `name` (`len` UTF-8 bytes), else 0. Cold: once
/// per load.
///
/// # Safety
/// `dev` as [`dev_in`]; `name` readable for `len` bytes, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_stack_declares(dev: *const Device, slot: u8, name: *const u8, len: usize) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if name.is_null() {
        return 0;
    }
    let Ok(n) = core::str::from_utf8(unsafe { core::slice::from_raw_parts(name, len) }) else { return 0 };
    u8::from(STACK.lock().declares(cx_alloy::device::PassDevice::key(d), slot, n))
}

/// The byte size of `StageFrame`, for the shim's mirror check.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_stack_abi_size() -> usize {
    size_of::<StageFrame>()
}

/// The byte size of the hosted terms, for the shim's mirror checks: 0 `FeatTerms`, 1 `HostTerms`, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_stack_hosted_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<FeatTerms>(),
        1 => size_of::<HostTerms>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = StageFrame::default();
        let mut o = ResolveOut::default();
        assert_eq!(unsafe { cxrs_alloy_stack_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(cxrs_alloy_stack_abi_size(), 304);
        assert_eq!(unsafe { cxrs_alloy_stack_ready(core::ptr::null(), 0, 1) }, cx_alloy::reflect::SKIP_STANDS);
        let h = HostTerms::default();
        let none = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_stack_record_hosted(none, &f, &h, none.cast(), 0, none.cast(), 0, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!((cxrs_alloy_stack_hosted_abi_size(0), cxrs_alloy_stack_hosted_abi_size(1), cxrs_alloy_stack_hosted_abi_size(2)), (760, 1084, 0));
    }
}
