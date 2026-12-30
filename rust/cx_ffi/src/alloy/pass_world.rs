//! The opaque world's C ABI (`cx_alloy::world`), for the shim's `AlloyRenderer.VkWorldFlush`: one record per depth
//! prepass and per colour pass.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::colour::plan::usable;
use cx_alloy::colour::{COLOUR, FrameBinds, PlanEntry, SetScratch};
use cx_alloy::device::PassDevice as _;
use cx_alloy::frame::arena::ARENAS;
use cx_alloy::programs::source::on_game_thread;
use cx_alloy::world::{BindLists, WORLD, WorldBatch, WorldBind, WorldFrame, WorldInputs, WorldOut, WorldPush, bind_set, prewarm};
use cx_core::alloy::renderer_batches::types::CullSrcRecPod;
use cx_vk::Device;
use cx_vk::types::{BufferBinding, BufferId, ImageBinding};

use super::frame_dispatch::put_set;
use super::pass::{dev_in, out_ok, slice_in};
use super::pass_fog::FogBindSet;
use super::pass_gui::read_in;

/// The lists one record reads (C# mirror `RustAlloyWorldLists`, 104 bytes): the batches (written back: each one's
/// `drawn`), the binds they name, the binds' own sampled and storage images and storage buffers, and the draw
/// table's index counts, index byte offsets and base vertices, or the frame's own draws in place of the three.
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
    pub sources: *const CullSrcRecPod,
    pub n_batches: i32,
    pub n_binds: i32,
    pub n_sampled: i32,
    pub n_images: i32,
    /// The draw table's length, the count of each of `counts`, `offsets` and `bases`.
    pub n_draws: i32,
    pub n_storage: i32,
    pub n_sources: i32,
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
/// batch's `drawn` whether it drew, and the upload starts at `arena_from` (the shim staged every block).
/// `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame`, `lists`, `binds` readable and `out` writable, all aligned; the lists valid
/// for their counts, the batches writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_world_record(
    dev: *const Device,
    frame: *const WorldFrame,
    lists: *const WorldLists,
    binds: *const FrameBinds,
    arena_from: i32,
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
        || !out_ok(out)
    {
        return FAILED;
    }
    let (f, l) = unsafe { (frame.read(), lists.read()) };
    let frame_binds = unsafe { &*binds };
    let (Some(batches), Some(binds), Some(sampled), Some(images), Some(storage), Some(counts), Some(offsets), Some(bases), Some(sources)) = (
        unsafe { items_mut(l.batches, l.n_batches) },
        unsafe { items(l.binds, l.n_binds) },
        unsafe { items(l.sampled, l.n_sampled) },
        unsafe { items(l.images, l.n_images) },
        unsafe { items(l.storage, l.n_storage) },
        unsafe { items(l.counts, l.n_draws) },
        unsafe { items(l.offsets, l.n_draws) },
        unsafe { items(l.bases, l.n_draws) },
        unsafe { items(l.sources, l.n_sources) },
    ) else {
        return FAILED;
    };
    let mut input = WorldInputs { batches, binds, sampled, images, storage, counts, offsets, bases, sources, frame_binds };
    let mut o = WorldOut::default();
    let lent = ARENAS.lock().lend(d.key(), arena_from, |a| {
        let mut colours = COLOUR.lock();
        WORLD.lock().record(&mut colours, d, &f, &mut input, a, &mut o);
    });
    if lent.is_none() {
        return FAILED;
    }
    unsafe { out.write(o) };
    o.status
}

/// Has a worker build the pipeline `*batch` of program `prog` (its bind's flags `flags`) draws with under `*frame`, ahead of
/// its first record (a prewarm step): a `cx_alloy::colour::Ahead`, refused for a bad argument. With `wait` a check has it built
/// here.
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
    wait: u8,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if frame.is_null() || !frame.is_aligned() || batch.is_null() || !batch.is_aligned() {
        return 0;
    }
    let (f, b) = unsafe { (*frame, *batch) };
    let mut colours = COLOUR.lock();
    prewarm(&mut colours, d, prog, &f, &b, flags, wait != 0).code()
}

/// Is a pipeline made that a kept picture of pass `kind` was drawn without (`cx_alloy::world::WorldState::made_since`)? 1 has the
/// shim draw it anew. Asked once a frame.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_world_made_since(dev: *const Device, kind: u8) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    let mut colours = COLOUR.lock();
    WORLD.lock().made_since(&mut colours, d, kind).into()
}

/// Set 0 of bind `at` of the lists, as the record resolves it (`cx_alloy::world::bind_set`), into `*set`'s arrays; its program
/// binds as `plan` says, and `arena` is the buffer its blocks are staged in. 1 when it resolved. For the self-checks, whose
/// device records nothing.
///
/// # Safety
/// `plan` null or valid for `n_plan`; the others null or readable, their pointers null or valid for their counts; `set`
/// writable, its arrays for theirs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_world_set(
    plan: *const PlanEntry,
    n_plan: usize,
    frame: *const WorldFrame,
    lists: *const WorldLists,
    binds: *const FrameBinds,
    arena: u32,
    at: usize,
    set: *mut FogBindSet,
) -> u8 {
    if !on_game_thread() {
        return 0;
    }
    let one = || unsafe {
        let (f, l, mut fb) = (read_in(frame)?, read_in(lists)?, read_in(binds)?);
        let plan = slice_in(plan, n_plan).filter(|p| usable(p))?;
        let bind = items(l.binds, l.n_binds)?.get(at)?;
        let own = BindLists { sampled: items(l.sampled, l.n_sampled)?, images: items(l.images, l.n_images)?, storage: items(l.storage, l.n_storage)? };
        let mut scratch = SetScratch::default();
        bind_set(plan, &f, bind, &own, &mut fb, BufferId(arena), 0, &mut scratch).then(|| put_set(&scratch, set))?
    };
    u8::from(one().is_some())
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
            sources: core::ptr::null(),
            n_batches,
            n_binds: 0,
            n_sampled: 0,
            n_images: 0,
            n_draws,
            n_storage: 0,
            n_sources: 0,
        }
    }

    #[test]
    fn bad_pointers_are_refused() {
        let f = WorldFrame::default();
        let b = FrameBinds::default();
        let mut o = WorldOut::default();
        for l in [lists(0, 0), lists(1, 0), lists(0, 2), lists(-1, 0), WorldLists { n_storage: 1, ..lists(0, 0) }, WorldLists { n_sources: 1, ..lists(0, 0) }] {
            assert_eq!(unsafe { cxrs_alloy_world_record(core::ptr::null(), &f, &l, &b, 0, &mut o) }, cx_alloy::status::FAILED);
        }
        assert!(unsafe { items_mut::<WorldBatch>(core::ptr::null_mut(), 1) }.is_none());
        assert!(unsafe { items::<i32>(core::ptr::null(), -1) }.is_none());
        assert_eq!(unsafe { items::<i32>(core::ptr::null(), 0) }.map(<[i32]>::len), Some(0));
    }

    #[test]
    fn a_bad_prewarm_is_refused() {
        let (f, b) = (WorldFrame::default(), WorldBatch::default());
        assert_eq!(unsafe { cxrs_alloy_world_pipeline(core::ptr::null(), 1, &f, &b, 0, 1) }, 0);
        assert_eq!(unsafe { cxrs_alloy_world_made_since(core::ptr::null(), cx_alloy::world::kind::GRASS_CAST) }, 0);
    }

    #[test]
    fn a_set_is_resolved_for_a_check_and_a_bad_one_refused() {
        use cx_alloy::colour::plan::{class, ubo};
        let plan = [PlanEntry { binding: 5, class: class::UBO, kind: ubo::LOOSE, ..PlanEntry::default() }];
        let (f, b) = (WorldFrame::default(), FrameBinds::default());
        let bind = WorldBind { loose_at: 256, loose_len: 64, pass_at: -1, engine_at: -1, ..WorldBind::default() };
        let l = WorldLists { binds: &bind, n_binds: 1, ..lists(0, 0) };
        let mut to = [BufferBinding::default(); 1];
        let none = core::ptr::null();
        let mut set =
            FogBindSet { uniforms: to.as_mut_ptr(), storage: core::ptr::null(), sampled: none, storage_images: none, nu: 1, ns: 0, nt: 0, ni: 0 };
        let mut ask = |plan: &[PlanEntry], l: *const WorldLists, at| unsafe {
            cxrs_alloy_world_set(plan.as_ptr(), plan.len(), &f, l, &b, 77, at, &mut set)
        };
        assert_eq!(ask(&plan, &l, 0), 1);
        assert_eq!([ask(&plan, &l, 1), ask(&plan, core::ptr::null(), 0)], [0, 0]);
        assert_eq!(ask(&[PlanEntry { class: 9, ..plan[0] }], &l, 0), 0, "a plan no set holds");
        assert_eq!(ask(&plan, &lists(0, 0), 0), 0);
        assert_eq!((to[0].slot, to[0].buffer, to[0].offset, to[0].bytes), (5, BufferId(77), 256, 64));
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!(cxrs_alloy_world_abi_size(0), 368);
        assert_eq!(cxrs_alloy_world_abi_size(1), 56);
        assert_eq!(cxrs_alloy_world_abi_size(2), 72);
        assert_eq!(cxrs_alloy_world_abi_size(3), 20);
        assert_eq!(cxrs_alloy_world_abi_size(4), 104);
        assert_eq!(cxrs_alloy_world_abi_size(5), 32);
        assert_eq!(cxrs_alloy_world_abi_size(6), 0);
    }
}
