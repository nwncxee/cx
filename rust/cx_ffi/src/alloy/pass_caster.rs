//! The layered shadow caster loop's C ABI (`cx_alloy::caster`), for the shim's `CasterPass.VkFlushTarget`: one
//! record per chunk of a target's views, and the prewarm's pipeline builds.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::caster::{CASTER, CasterBatch, CasterBind, CasterFrame, CasterInputs, CasterOut, prewarm};
use cx_alloy::colour::{COLOUR, FrameBinds};
use cx_vk::Device;
use cx_vk::types::{ImageBinding, VertexLayoutId};

use super::pass::{dev_in, out_ok};

/// The lists one record reads (C# mirror `RustAlloyCasterLists`, 48 bytes): the batches, the content twins' binds
/// they name, and the binds' own sampled and storage images.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct CasterLists {
    pub batches: *const CasterBatch,
    pub binds: *const CasterBind,
    pub sampled: *const ImageBinding,
    pub images: *const ImageBinding,
    pub n_batches: i32,
    pub n_binds: i32,
    pub n_sampled: i32,
    pub n_images: i32,
}

/// `n` aligned items at `p` for `'a`, `None` when not (`n` 0 accepts null).
///
/// # Safety
/// When accepted, `p` is valid for reads of `n` items for `'a`.
unsafe fn items<'a, T>(p: *const T, n: i32) -> Option<&'a [T]> {
    let n = usize::try_from(n).ok()?;
    if n == 0 {
        return Some(&[]);
    }
    (!p.is_null() && p.is_aligned() && n <= (isize::MAX as usize) / size_of::<T>()).then(|| unsafe { core::slice::from_raw_parts(p, n) })
}

/// Records one chunk's layered caster pass into the shared encoder; `*out` says what happened (its status is
/// returned too). `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame`, `lists`, `binds` readable and `out` writable, all aligned; the lists valid for
/// their counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_caster_record(
    dev: *const Device,
    frame: *const CasterFrame,
    lists: *const CasterLists,
    binds: *const FrameBinds,
    out: *mut CasterOut,
) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if frame.is_null() || !frame.is_aligned() || lists.is_null() || !lists.is_aligned() || binds.is_null() || !binds.is_aligned() || !out_ok(out) {
        return FAILED;
    }
    let (f, l) = unsafe { (frame.read(), lists.read()) };
    let frame_binds = unsafe { &*binds };
    let (Some(batches), Some(binds), Some(sampled), Some(images)) = (
        unsafe { items(l.batches, l.n_batches) },
        unsafe { items(l.binds, l.n_binds) },
        unsafe { items(l.sampled, l.n_sampled) },
        unsafe { items(l.images, l.n_images) },
    ) else {
        return FAILED;
    };
    let input = CasterInputs { batches, binds, sampled, images, frame_binds };
    let mut o = CasterOut::default();
    let mut colours = COLOUR.lock();
    CASTER.lock().record(&mut colours, d, &f, &input, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Builds program `prog`'s depth pipeline for arena format `fmt` over vertex layout `layout` (the prewarm's,
/// C# `VkPrewarm`): 1 when made (or already), 0 when refused or for a bad argument, 2 for one
/// refused that the device tries again.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_caster_pipeline(dev: *const Device, prog: u64, layout: u32, fmt: i32, clamp: u8) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    let Ok(fmt) = usize::try_from(fmt) else { return 0 };
    let mut colours = COLOUR.lock();
    prewarm(&mut colours, d, prog, VertexLayoutId(layout), fmt, clamp).code()
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `CasterFrame`, 1 `CasterBatch`, 2
/// `CasterBind`, 3 `CasterOut`, 4 `CasterLists`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_caster_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<CasterFrame>(),
        1 => size_of::<CasterBatch>(),
        2 => size_of::<CasterBind>(),
        3 => size_of::<CasterOut>(),
        4 => size_of::<CasterLists>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists(n_batches: i32, n_binds: i32) -> CasterLists {
        CasterLists {
            batches: core::ptr::null(),
            binds: core::ptr::null(),
            sampled: core::ptr::null(),
            images: core::ptr::null(),
            n_batches,
            n_binds,
            n_sampled: 0,
            n_images: 0,
        }
    }

    #[test]
    fn bad_pointers_are_refused() {
        let f = CasterFrame::default();
        let b = FrameBinds::default();
        let mut o = CasterOut::default();
        for l in [lists(0, 0), lists(1, 0), lists(0, 2), lists(-1, 0)] {
            assert_eq!(unsafe { cxrs_alloy_caster_record(core::ptr::null(), &f, &l, &b, &mut o) }, cx_alloy::status::FAILED);
        }
        assert_eq!(unsafe { cxrs_alloy_caster_pipeline(core::ptr::null(), 1, 1, 0, 0) }, 0);
        assert!(unsafe { items::<CasterBatch>(core::ptr::null(), 1) }.is_none());
        assert!(unsafe { items::<i32>(core::ptr::null(), -1) }.is_none());
        assert_eq!(unsafe { items::<i32>(core::ptr::null(), 0) }.map(<[i32]>::len), Some(0));
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!(cxrs_alloy_caster_abi_size(0), 136);
        assert_eq!(cxrs_alloy_caster_abi_size(1), 28);
        assert_eq!(cxrs_alloy_caster_abi_size(2), 40);
        assert_eq!(cxrs_alloy_caster_abi_size(3), 20);
        assert_eq!(cxrs_alloy_caster_abi_size(4), 48);
        assert_eq!(cxrs_alloy_caster_abi_size(5), 0);
    }
}
