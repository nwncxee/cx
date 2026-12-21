//! The caster cull's C ABI (`cx_alloy::caster_gather`), for the shim's `CasterGatherVk`: record one operation, stand
//! the frame's staging down, fail the bake after its on-device check, and the mirror sizes and block offsets.
//! Every answer carries the pass's published [`GatherView`], so the shim reads it once per operation.
//!
//! **Thread:** every export is the game thread's.

use core::mem::offset_of;

use cx_alloy::caster_gather::{
    CASTER_GATHER, CMD_BYTES, GatherArgs, GatherBlock, GatherOut, GatherView, ROTATION, SLOT_BLOCK, SLOT_CAST, SLOT_CMD, SLOT_COUNT,
    SLOT_SPHERE, SLOT_SRC, SLOT_VIEWS,
};
use cx_core::alloy::pass::caster_gather::COUNT_EXTRA;
use cx_vk::Device;

use super::pass::{bytes_in, dev_in, out_ok};

/// Records one operation (`args.op`) over `data` (its records) and `dirty` (changed record indices) into the
/// shared encoder; `*out` says what the shim does next (its `cx_alloy::status` code, also returned).
/// `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `args` readable and aligned; `data` valid for `data_len` bytes and `dirty` for
/// `dirty_n` aligned ints (either may be null when its length is 0); `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_caster_gather_record(
    dev: *const Device,
    args: *const GatherArgs,
    data: *const u8,
    data_len: usize,
    dirty: *const i32,
    dirty_n: usize,
    out: *mut GatherOut,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    let Some(bytes) = (unsafe { bytes_in(data, data_len) }) else { return cx_alloy::status::FAILED };
    if args.is_null() || !args.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let idx: &[i32] = if dirty_n == 0 {
        &[]
    } else if dirty.is_null() || !dirty.is_aligned() {
        return cx_alloy::status::FAILED;
    } else {
        unsafe { core::slice::from_raw_parts(dirty, dirty_n) }
    };
    let a = unsafe { args.read() };
    let mut o = GatherOut::default();
    CASTER_GATHER.lock().record(d, &a, bytes, idx, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Forgets the frame's staging (`dynamic_only` 1: just the dynamic source) and writes the published state to
/// `*view` when it is not null.
///
/// # Safety
/// `view` null, or writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_caster_gather_stand(dynamic_only: u8, view: *mut GatherView) {
    let mut s = CASTER_GATHER.lock();
    s.stand(dynamic_only != 0);
    if out_ok(view) {
        unsafe { view.write(s.published()) };
    }
}

/// The shim's on-device check disagreed with its reference: the bake stands down on `dev`. Writes the published
/// state to `*view` when it is not null.
///
/// # Safety
/// `dev` as [`dev_in`]; `view` null, or writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_caster_gather_fail(dev: *const Device, view: *mut GatherView) {
    let Some(d) = (unsafe { dev_in(dev) }) else { return };
    let mut s = CASTER_GATHER.lock();
    s.fail(d);
    if out_ok(view) {
        unsafe { view.write(s.published()) };
    }
}

/// Counts a bake that sat out for want of any published bounds: the count to say, or 0 to say nothing.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_caster_gather_note_no_bounds() -> i64 {
    CASTER_GATHER.lock().note_no_bounds()
}

/// The shim's mirror check: 0 `GatherArgs`, 1 `GatherOut`, 2 `GatherView` and 3 `GatherBlock` sizes; 4 the
/// output rotation, 5 a command's bytes, 6 the count buffer's words past the batches; 8 to 14 the bindings of
/// the source, the colour-cull bounds, the commands, the counts, the caster bounds, the view table and the block;
/// then 16 + i the offset of the block's i-th member in the GLSL's order. `usize::MAX` for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_caster_gather_abi(which: u8) -> usize {
    match which {
        0 => size_of::<GatherArgs>(),
        1 => size_of::<GatherOut>(),
        2 => size_of::<GatherView>(),
        3 => size_of::<GatherBlock>(),
        4 => ROTATION,
        5 => CMD_BYTES as usize,
        6 => COUNT_EXTRA as usize,
        8 => SLOT_SRC as usize,
        9 => SLOT_SPHERE as usize,
        10 => SLOT_CMD as usize,
        11 => SLOT_COUNT as usize,
        12 => SLOT_CAST as usize,
        13 => SLOT_VIEWS as usize,
        14 => SLOT_BLOCK as usize,
        16 => offset_of!(GatherBlock, planes),
        17 => offset_of!(GatherBlock, focus),
        18 => offset_of!(GatherBlock, reach),
        19 => offset_of!(GatherBlock, dir),
        20 => offset_of!(GatherBlock, along),
        21 => offset_of!(GatherBlock, lod_r1),
        22 => offset_of!(GatherBlock, lod_r2),
        23 => offset_of!(GatherBlock, draw_n),
        24 => offset_of!(GatherBlock, view_n),
        25 => offset_of!(GatherBlock, point),
        26 => offset_of!(GatherBlock, cull),
        27 => offset_of!(GatherBlock, set),
        28 => offset_of!(GatherBlock, rx),
        29 => offset_of!(GatherBlock, groups),
        30 => offset_of!(GatherBlock, sph_n),
        _ => usize::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let a = GatherArgs::default();
        let mut o = GatherOut::default();
        let rec = |d: *const Device, a: *const GatherArgs, o: *mut GatherOut| unsafe {
            cxrs_alloy_caster_gather_record(d, a, core::ptr::null(), 0, core::ptr::null(), 0, o)
        };
        assert_eq!(rec(core::ptr::null(), &a, &mut o), cx_alloy::status::FAILED);
        unsafe { cxrs_alloy_caster_gather_fail(core::ptr::null(), core::ptr::null_mut()) };
    }

    #[test]
    fn the_mirrors_have_their_sizes_and_the_block_its_glsl_offsets() {
        assert_eq!((0u8..4).map(|w| cxrs_alloy_caster_gather_abi(w)).collect::<Vec<_>>(), [172, 48, 24, 168]);
        let at: Vec<_> = (16u8..31).map(|w| cxrs_alloy_caster_gather_abi(w)).collect();
        assert_eq!(at, [0, 96, 108, 112, 124, 128, 132, 136, 140, 144, 148, 152, 156, 160, 164]);
        assert_eq!(cxrs_alloy_caster_gather_abi(31), usize::MAX);
        assert_eq!((4u8..7).map(|w| cxrs_alloy_caster_gather_abi(w)).collect::<Vec<_>>(), [3, 20, 4]);
        assert_eq!((8u8..15).map(|w| cxrs_alloy_caster_gather_abi(w)).collect::<Vec<_>>(), [8, 9, 10, 11, 12, 6, 3]);
    }
}
