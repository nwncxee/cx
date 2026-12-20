//! The colour cull's C ABI (`cx_alloy::cull`), for the shim's `CullPassVk`: stage a frame's block, record one
//! operation, follow a pyramid's move-backs, fail the cull after its on-device check, and the mirror sizes, slots
//! and block offsets. Every answer carries the pass's published [`CullView`], so the shim reads it once per
//! operation.
//!
//! **Thread:** every export is the game thread's.

use core::mem::offset_of;

use cx_alloy::cull::{
    BLOCK_BYTES, BOX_BYTES, CMD_BYTES, CULL, CullArgs, CullBlock, CullOut, CullView, Inputs, SLOT_BLOCK, SLOT_BOX,
    SLOT_CMD, SLOT_COUNT, SLOT_KEY, SLOT_OUT, SLOT_REJ, SLOT_SPHERE, SLOT_SRC, SPHERE_BYTES, SRC_BYTES, StageArgs,
    TEX_PYRAMID, follow, stage,
};
use cx_vk::Device;
use cx_vk::types::ImageId;

use super::pass::{bytes_in, dev_in, out_ok};

/// The records an operation reads (C# mirror `RustAlloyCullData`): the staged draws, the bounds and tight boxes,
/// and the bound slots that moved since each ring slot was published. A pointer may be null when its length is 0.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct CullData {
    pub src: *const u8,
    pub src_len: usize,
    pub sph: *const u8,
    pub sph_len: usize,
    pub boxes: *const u8,
    pub boxes_len: usize,
    pub prev: *const i32,
    pub prev_n: usize,
    pub curr: *const i32,
    pub curr_n: usize,
}

/// # Safety
/// `p` valid for `n` aligned ints, or `n` 0.
unsafe fn ints_in<'a>(p: *const i32, n: usize) -> Option<&'a [i32]> {
    if n == 0 {
        Some(&[])
    } else if p.is_null() || !p.is_aligned() {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts(p, n) })
    }
}

/// Stages a frame's block from the knob values and the view (no device). `*out` is left alone on a bad pointer.
///
/// # Safety
/// `args` readable and aligned; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_cull_stage(args: *const StageArgs, out: *mut CullBlock) {
    if args.is_null() || !args.is_aligned() || !out_ok(out) {
        return;
    }
    unsafe { out.write(stage(&args.read())) };
}

/// Records one operation (`args.op`) over `data` into the shared encoder; `*out` says what the shim does next
/// (its `cx_alloy::status` code, also returned). `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `args` readable and aligned; `data` null (no records) or readable and aligned, each of
/// its spans as [`CullData`] says; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_cull_record(
    dev: *const Device,
    args: *const CullArgs,
    data: *const CullData,
    out: *mut CullOut,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if args.is_null() || !args.is_aligned() || !out_ok(out) || (!data.is_null() && !data.is_aligned()) {
        return cx_alloy::status::FAILED;
    }
    let inp = if data.is_null() {
        Some(Inputs::default())
    } else {
        let c = unsafe { data.read() };
        (|| {
            Some(Inputs {
                src: unsafe { bytes_in(c.src, c.src_len) }?,
                sph: unsafe { bytes_in(c.sph, c.sph_len) }?,
                boxes: unsafe { bytes_in(c.boxes, c.boxes_len) }?,
                prev: unsafe { ints_in(c.prev, c.prev_n) }?,
                curr: unsafe { ints_in(c.curr, c.curr_n) }?,
            })
        })()
    };
    let Some(inp) = inp else { return cx_alloy::status::FAILED };
    let a = unsafe { args.read() };
    let mut o = CullOut::default();
    CULL.lock().record(d, &a, &inp, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// One move-back follow of `pyr` on the caller's counter `*seen`: 1 when it moved back (the prior frame's
/// pyramid is then no longer tested against), else 0. The live cull is left alone: the on-device check follows
/// its own pyramid on its own counter.
///
/// # Safety
/// `dev` as [`dev_in`]; `seen` readable, writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_cull_follow(dev: *const Device, pyr: ImageId, seen: *mut i32) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if !out_ok(seen) {
        return 0;
    }
    let mut n = unsafe { seen.read() };
    let moved = follow(d, &mut n, pyr, &mut true);
    unsafe { seen.write(n) };
    u8::from(moved)
}

/// The shim's on-device check disagreed with its reference list: the cull fails on `dev`. Writes the published
/// state to `*view` when it is not null.
///
/// # Safety
/// `dev` as [`dev_in`]; `view` null, or writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_cull_fail(dev: *const Device, view: *mut CullView) {
    let Some(d) = (unsafe { dev_in(dev) }) else { return };
    let mut s = CULL.lock();
    s.fail(d);
    if out_ok(view) {
        unsafe { view.write(s.published()) };
    }
}

/// The shim's mirror check: 0 `CullArgs`, 1 `CullOut`, 2 `CullView`, 3 `CullBlock`, 4 `StageArgs` and 5
/// `CullData` sizes; 6 the block's device bytes; 7 to 10 a staged draw's, a bound's, a box's and a command's
/// bytes; 11 to 20 the block, source, bounds, commands, slots, counts, sort keys, verdicts and boxes bindings and
/// the pyramid's texture slot; then 32 + i the offset of the block's i-th member in the GLSL's order.
/// `usize::MAX` for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_cull_abi(which: u8) -> usize {
    match which {
        0 => size_of::<CullArgs>(),
        1 => size_of::<CullOut>(),
        2 => size_of::<CullView>(),
        3 => size_of::<CullBlock>(),
        4 => size_of::<StageArgs>(),
        5 => size_of::<CullData>(),
        6 => BLOCK_BYTES,
        7 => SRC_BYTES,
        8 => SPHERE_BYTES,
        9 => BOX_BYTES,
        10 => CMD_BYTES as usize,
        11 => SLOT_BLOCK as usize,
        12 => SLOT_SRC as usize,
        13 => SLOT_SPHERE as usize,
        14 => SLOT_CMD as usize,
        15 => SLOT_OUT as usize,
        16 => SLOT_COUNT as usize,
        17 => SLOT_KEY as usize,
        18 => SLOT_REJ as usize,
        19 => SLOT_BOX as usize,
        20 => TEX_PYRAMID as usize,
        32 => offset_of!(CullBlock, vp),
        33 => offset_of!(CullBlock, pyr_vp),
        34 => offset_of!(CullBlock, planes),
        35 => offset_of!(CullBlock, fog_origin),
        36 => offset_of!(CullBlock, eye),
        37 => offset_of!(CullBlock, fog_bank),
        38 => offset_of!(CullBlock, pyr_size),
        39 => offset_of!(CullBlock, max_lod),
        40 => offset_of!(CullBlock, lod_px),
        41 => offset_of!(CullBlock, lod_scale),
        42 => offset_of!(CullBlock, fog_cull),
        43 => offset_of!(CullBlock, clip_z),
        44 => offset_of!(CullBlock, draw_n),
        45 => offset_of!(CullBlock, hiz),
        46 => offset_of!(CullBlock, rej),
        47 => offset_of!(CullBlock, compact_below),
        48 => offset_of!(CullBlock, no_sort_from),
        49 => offset_of!(CullBlock, no_sort_to),
        50 => offset_of!(CullBlock, sort_end),
        51 => offset_of!(CullBlock, lod_px1),
        52 => offset_of!(CullBlock, lod_px2),
        53 => offset_of!(CullBlock, hlod_dist),
        54 => offset_of!(CullBlock, small_px),
        55 => offset_of!(CullBlock, char_lod_px1),
        56 => offset_of!(CullBlock, char_lod_px2),
        57 => offset_of!(CullBlock, player_full),
        _ => usize::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let a = CullArgs::default();
        let mut o = CullOut::default();
        let rec = |d: *const Device, a: *const CullArgs, o: *mut CullOut| unsafe {
            cxrs_alloy_cull_record(d, a, core::ptr::null(), o)
        };
        assert_eq!(rec(core::ptr::null(), &a, &mut o), cx_alloy::status::FAILED);
        unsafe { cxrs_alloy_cull_fail(core::ptr::null(), core::ptr::null_mut()) };
        let mut seen = 0;
        assert_eq!(unsafe { cxrs_alloy_cull_follow(core::ptr::null(), ImageId::NULL, &mut seen) }, 0);
        unsafe { cxrs_alloy_cull_stage(core::ptr::null(), core::ptr::null_mut()) };
    }

    #[test]
    fn stage_writes_the_block() {
        let a = StageArgs { groups: 4, draw_n: 9, sort_end: -1, ..StageArgs::default() };
        let mut b = CullBlock::default();
        unsafe { cxrs_alloy_cull_stage(&a, &mut b) };
        assert_eq!((b.draw_n, b.sort_end), (9, 4));
    }

    #[test]
    fn the_mirrors_have_their_sizes_and_the_block_its_glsl_offsets() {
        let sizes: Vec<_> = (0u8..11).map(|w| cxrs_alloy_cull_abi(w)).collect();
        assert_eq!(sizes, [484, 96, 72, 356, 184, 80, 368, 40, 16, 32, 20]);
        let slots: Vec<_> = (11u8..21).map(|w| cxrs_alloy_cull_abi(w)).collect();
        assert_eq!(slots, [3, 8, 9, 10, 11, 12, 13, 14, 15, 12]);
        let at: Vec<_> = (32u8..58).map(|w| cxrs_alloy_cull_abi(w)).collect();
        assert_eq!(
            at,
            [
                0, 64, 128, 224, 240, 256, 272, 280, 284, 288, 292, 296, 300, 304, 308, 312, 316, 320, 324, 328, 332,
                336, 340, 344, 348, 352
            ]
        );
        assert_eq!(cxrs_alloy_cull_abi(58), usize::MAX);
    }
}
