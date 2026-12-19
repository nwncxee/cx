//! The opaque world's C ABI (`cx_alloy::world`), for the shim's `AlloyRenderer.VkWorldFlush`: one record per depth
//! prepass and per colour pass.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::colour::{Arena, ArenaView, COLOUR, FrameBinds};
use cx_alloy::world::{WORLD, WorldBatch, WorldBind, WorldFrame, WorldInputs, WorldOut, WorldPush, prewarm};
use cx_vk::Device;
use cx_vk::types::{BufferBinding, ImageBinding};

use super::pass::{bytes_out, dev_in, out_ok};

/// The lists one record reads (C# mirror `RustAlloyWorldLists`, 88 bytes): the batches (written back: each one's
/// `drawn`), the binds they name, the binds' own sampled and storage images and storage buffers, and the draw
/// table's index counts, index byte offsets and base vertices.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct WorldLists {
    pub batches: *mut WorldBatch,
    pub binds: *const WorldBind,
    pub sampled: *const ImageBinding,
    pub images: *const ImageBinding,
    pub storage: *const BufferBinding,
    pub counts: *const i32,
    pub offsets: *const isize,
    pub bases: *const i32,
    pub n_batches: i32,
    pub n_binds: i32,
    pub n_sampled: i32,
    pub n_images: i32,
    /// The draw table's length, the count of each of `counts`, `offsets` and `bases`.
    pub n_draws: i32,
    pub n_storage: i32,
}

/// `n` aligned items at `p`, `None` when not (`n` 0 accepts null).
fn fits<T>(p: *const T, n: i32) -> Option<usize> {
    let n = usize::try_from(n).ok()?;
    (n == 0 || (!p.is_null() && p.is_aligned() && n <= (isize::MAX as usize) / size_of::<T>())).then_some(n)
}

/// # Safety
/// When accepted, `p` is valid for reads of `n` items for `'a`.
unsafe fn items<'a, T>(p: *const T, n: i32) -> Option<&'a [T]> {
    match fits(p, n)? {
        0 => Some(&[]),
        n => Some(unsafe { core::slice::from_raw_parts(p, n) }),
    }
}

/// # Safety
/// When accepted, `p` is valid for reads and writes of `n` items for `'a`, aliasing nothing else.
unsafe fn items_mut<'a, T>(p: *mut T, n: i32) -> Option<&'a mut [T]> {
    match fits(p, n)? {
        0 => Some(&mut []),
        n => Some(unsafe { core::slice::from_raw_parts_mut(p, n) }),
    }
}

/// Records one world pass into the shared encoder; `*out` says what happened (its status is returned too), each
/// batch's `drawn` whether it drew, and `arena.used` comes back as it was (the shim staged every block).
/// `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame`, `lists`, `binds` readable and `arena`, `out` writable, all aligned; the lists
/// valid for their counts, the batches writable; `arena.bytes` valid for writes of `arena.cap` bytes and aliasing
/// nothing else passed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_world_record(
    dev: *const Device,
    frame: *const WorldFrame,
    lists: *const WorldLists,
    binds: *const FrameBinds,
    arena: *mut ArenaView,
    out: *mut WorldOut,
) -> u8 {
    const FAILED: u8 = cx_alloy::status::FAILED;
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if frame.is_null()
        || !frame.is_aligned()
        || lists.is_null()
        || !lists.is_aligned()
        || binds.is_null()
        || !binds.is_aligned()
        || !out_ok(arena)
        || !out_ok(out)
    {
        return FAILED;
    }
    let (f, l, mut view) = unsafe { (frame.read(), lists.read(), arena.read()) };
    let frame_binds = unsafe { &*binds };
    let (Some(batches), Some(binds), Some(sampled), Some(images), Some(storage), Some(counts), Some(offsets), Some(bases)) = (
        unsafe { items_mut(l.batches, l.n_batches) },
        unsafe { items(l.binds, l.n_binds) },
        unsafe { items(l.sampled, l.n_sampled) },
        unsafe { items(l.images, l.n_images) },
        unsafe { items(l.storage, l.n_storage) },
        unsafe { items(l.counts, l.n_draws) },
        unsafe { items(l.offsets, l.n_draws) },
        unsafe { items(l.bases, l.n_draws) },
    ) else {
        return FAILED;
    };
    let Some(bytes) = (unsafe { bytes_out(view.bytes, usize::try_from(view.cap).unwrap_or(usize::MAX)) }) else {
        return FAILED;
    };
    let Some(a) = Arena::new(bytes, view.from, view.used, view.align, view.buffer) else { return FAILED };
    let mut input = WorldInputs { batches, binds, sampled, images, storage, counts, offsets, bases, frame_binds };
    let mut o = WorldOut::default();
    let mut colours = COLOUR.lock();
    WORLD.lock().record(&mut colours, d, &f, &mut input, &a, &mut o);
    view.used = o.used;
    unsafe {
        arena.write(view);
        out.write(o);
    }
    o.status
}

/// Builds the pipeline `*batch` of program `prog` (its bind's flags `flags`) draws with under `*frame`, ahead of its
/// first record (the grass's prewarm steps): 1 when made (or already), 0 when refused or for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` and `batch` readable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_world_pipeline(
    dev: *const Device,
    prog: u64,
    frame: *const WorldFrame,
    batch: *const WorldBatch,
    flags: u8,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if frame.is_null() || !frame.is_aligned() || batch.is_null() || !batch.is_aligned() {
        return 0;
    }
    let (f, b) = unsafe { (*frame, *batch) };
    let mut colours = COLOUR.lock();
    u8::from(prewarm(&mut colours, d, prog, &f, &b, flags))
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `WorldFrame`, 1 `WorldBind`, 2 `WorldBatch`,
/// 3 `WorldOut`, 4 `WorldLists`, 5 `WorldPush`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_world_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<WorldFrame>(),
        1 => size_of::<WorldBind>(),
        2 => size_of::<WorldBatch>(),
        3 => size_of::<WorldOut>(),
        4 => size_of::<WorldLists>(),
        5 => size_of::<WorldPush>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists(n_batches: i32, n_draws: i32) -> WorldLists {
        WorldLists {
            batches: core::ptr::null_mut(),
            binds: core::ptr::null(),
            sampled: core::ptr::null(),
            images: core::ptr::null(),
            storage: core::ptr::null(),
            counts: core::ptr::null(),
            offsets: core::ptr::null(),
            bases: core::ptr::null(),
            n_batches,
            n_binds: 0,
            n_sampled: 0,
            n_images: 0,
            n_draws,
            n_storage: 0,
        }
    }

    #[test]
    fn bad_pointers_are_refused() {
        let f = WorldFrame::default();
        let b = FrameBinds::default();
        let mut bytes = [0u8; 64];
        let mut v = ArenaView { bytes: bytes.as_mut_ptr(), cap: 64, from: 0, used: 0, align: 16, buffer: cx_vk::types::BufferId(1), _pad: 0 };
        let mut o = WorldOut::default();
        for l in [lists(0, 0), lists(1, 0), lists(0, 2), lists(-1, 0), WorldLists { n_storage: 1, ..lists(0, 0) }] {
            assert_eq!(unsafe { cxrs_alloy_world_record(core::ptr::null(), &f, &l, &b, &mut v, &mut o) }, cx_alloy::status::FAILED);
        }
        assert!(unsafe { items_mut::<WorldBatch>(core::ptr::null_mut(), 1) }.is_none());
        assert!(unsafe { items::<i32>(core::ptr::null(), -1) }.is_none());
        assert_eq!(unsafe { items::<i32>(core::ptr::null(), 0) }.map(<[i32]>::len), Some(0));
    }

    #[test]
    fn a_bad_prewarm_is_refused() {
        let (f, b) = (WorldFrame::default(), WorldBatch::default());
        assert_eq!(unsafe { cxrs_alloy_world_pipeline(core::ptr::null(), 1, &f, &b, 0) }, 0);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!(cxrs_alloy_world_abi_size(0), 360);
        assert_eq!(cxrs_alloy_world_abi_size(1), 56);
        assert_eq!(cxrs_alloy_world_abi_size(2), 72);
        assert_eq!(cxrs_alloy_world_abi_size(3), 24);
        assert_eq!(cxrs_alloy_world_abi_size(4), 88);
        assert_eq!(cxrs_alloy_world_abi_size(5), 32);
        assert_eq!(cxrs_alloy_world_abi_size(6), 0);
    }
}
