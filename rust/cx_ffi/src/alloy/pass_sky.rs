//! The sky dome's C ABI (`cx_alloy::sky`), for the shim's `AlloyRenderer.VkRecordSky`: one record per sky pass, and the
//! pipelines of a sky that is to take over from another, made before its first.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::colour::{Ahead, COLOUR, FrameBinds};
use cx_alloy::device::PassDevice as _;
use cx_alloy::frame::arena::ARENAS;
use cx_alloy::sky::{self, SKY, SkyDome, SkyFrame, SkyInputs, SkyOut};
use cx_vk::Device;
use cx_vk::types::ImageBinding;

use super::pass::{bytes_in, dev_in, out_ok};

/// The lists one record reads (C# mirror `RustAlloySkyPassLists`, 48 bytes): the domes, their loose blocks back
/// to back, and their own sampled and storage images, which each dome names by range.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SkyLists {
    pub domes: *const SkyDome,
    pub blocks: *const u8,
    pub sampled: *const ImageBinding,
    pub images: *const ImageBinding,
    pub n_domes: i32,
    pub n_blocks: i32,
    pub n_sampled: i32,
    pub n_images: i32,
}

/// `n` aligned items at `p`, `None` when not (`n` 0 accepts null).
///
/// # Safety
/// When accepted, `p` is valid for reads of `n` items for `'a`.
unsafe fn items<'a, T>(p: *const T, n: i32) -> Option<&'a [T]> {
    let n = usize::try_from(n).ok()?;
    if n == 0 {
        return Some(&[]);
    }
    if p.is_null() || !p.is_aligned() || n > (isize::MAX as usize) / size_of::<T>() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(p, n) })
}

/// Records the sky pass into the shared encoder; `*out` says what happened (its status is returned too) and
/// The upload starts at `arena_from`, the arena's end before the caller staged for this call. `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame`, `lists`, `binds` readable and `out` writable, all aligned; the lists valid
/// for their counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_sky_record(
    dev: *const Device,
    frame: *const SkyFrame,
    lists: *const SkyLists,
    binds: *const FrameBinds,
    arena_from: i32,
    out: *mut SkyOut,
) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if frame.is_null()
        || !frame.is_aligned()
        || lists.is_null()
        || !lists.is_aligned()
        || binds.is_null()
        || !binds.is_aligned()
        || !out_ok(out)
    {
        return FAILED;
    }
    let (f, l) = unsafe { (frame.read(), lists.read()) };
    let binds = unsafe { &*binds };
    let (Some(domes), Some(blocks), Some(sampled), Some(images)) = (
        unsafe { items(l.domes, l.n_domes) },
        unsafe { bytes_in(l.blocks, usize::try_from(l.n_blocks).unwrap_or(usize::MAX)) },
        unsafe { items(l.sampled, l.n_sampled) },
        unsafe { items(l.images, l.n_images) },
    ) else {
        return FAILED;
    };
    let input = SkyInputs { domes, blocks, sampled, images, binds };
    let mut o = SkyOut::default();
    let lent = ARENAS.lock().lend(d.key(), arena_from, |a| {
        let mut colours = COLOUR.lock();
        SKY.lock().record(&mut colours, d, &f, &input, a, &mut o);
    });
    if lent.is_none() {
        return FAILED;
    }
    unsafe { out.write(o) };
    o.status
}

/// Has a worker make the pipelines `dome` will draw with under depth test `compare` ([`SkyFrame::compare`]):
/// a `cx_alloy::colour::Ahead`, refused for a bad argument. The shim wakes the pipeline workers after.
///
/// # Safety
/// `dev` as [`dev_in`]; `dome` readable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_sky_ahead(dev: *const Device, dome: *const SkyDome, compare: u8) -> u8 {
    let (Some(d), true) = (unsafe { dev_in(dev) }, out_ok(dome.cast_mut())) else { return Ahead::Refused.code() };
    sky::ahead(&mut COLOUR.lock(), d, &unsafe { dome.read() }, compare).code()
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `SkyFrame`, 1 `SkyDome`, 2 `SkyOut`,
/// 3 `SkyLists`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_sky_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<SkyFrame>(),
        1 => size_of::<SkyDome>(),
        2 => size_of::<SkyOut>(),
        3 => size_of::<SkyLists>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = SkyFrame::default();
        let l = SkyLists {
            domes: core::ptr::null(),
            blocks: core::ptr::null(),
            sampled: core::ptr::null(),
            images: core::ptr::null(),
            n_domes: 1,
            n_blocks: 0,
            n_sampled: 0,
            n_images: 0,
        };
        let b = FrameBinds::default();
        let mut o = SkyOut::default();
        assert_eq!(unsafe { cxrs_alloy_sky_record(core::ptr::null(), &f, &l, &b, 0, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_sky_ahead(core::ptr::null(), &SkyDome::default(), 0) }, Ahead::Refused.code());
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!(cxrs_alloy_sky_abi_size(0), 32);
        assert_eq!(cxrs_alloy_sky_abi_size(1), 104);
        assert_eq!(cxrs_alloy_sky_abi_size(2), 16);
        assert_eq!(cxrs_alloy_sky_abi_size(3), 48);
        assert_eq!(cxrs_alloy_sky_abi_size(4), 0);
    }
}
