//! The SSAO pass's C ABI (`cx_alloy::ssao`), for the shim's `SsaoPassVk`: record a frame, read what the lit
//! stage samples, revoke the history, the period stats, and the golden's hand-driven stages.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::ssao::{self, HistoryTrack, Knobs, SSAO, SsaoFrame, SsaoOut, SsaoView};
use cx_vk::Device;
use cx_vk::error::TextOut;
use cx_vk::types::{BufferId, ImageId, PipelineId, Rect, SamplerId};

use super::pass::{bytes_in, bytes_out, dev_in, out_ok};

/// Records the frame's estimate into the shared encoder with the live knobs, and answers what the shim does
/// next in `*out` (a `cx_alloy::status` code, also returned): splice `out.bytes` with `cxrs_alloy_take`, load
/// the `out.need` slots, or make room and record again with `last_try`. `cx_alloy::status::FAILED` for a bad
/// argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_ssao_record(dev: *const Device, frame: *const SsaoFrame, out: *mut SsaoOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = SsaoOut::default();
    SSAO.lock().record(d, &f, &Knobs::live(), &mut o);
    unsafe { out.write(o) };
    o.status
}

/// What the lit stage samples for frame `seq`.
///
/// # Safety
/// `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_ssao_view(seq: i32, out: *mut SsaoView) {
    if out_ok(out) {
        let v = SSAO.lock().view(seq);
        unsafe { out.write(v) };
    }
}

/// An area transition or a camera cut: the next estimate stands alone.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_ssao_revoke() {
    SSAO.lock().revoke();
}

/// 1 when the device refused the pass (the SSAO option is inert until a shader reload).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_ssao_failed() -> u8 {
    u8::from(SSAO.lock().failed())
}

/// The `[alloy]` period term over `frames` into `buf` (UTF-8, truncated at `cap`); returns the full length.
/// Starts the counts over.
///
/// # Safety
/// `buf` valid for writes of `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_ssao_stats(frames: i32, buf: *mut u8, cap: usize) -> usize {
    let Some(b) = (unsafe { bytes_out(buf, cap) }) else { return 0 };
    let mut t = TextOut::new(b);
    SSAO.lock().stats(frames, &mut t);
    t.total()
}

/// Is a record of frame `seq` the first world view of its present, after one of `prev`?
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_ssao_first_view(prev: i32, seq: i32) -> u8 {
    u8::from(cx_core::alloy::pass::ssao::first_view_of_frame(prev, seq))
}

/// One history-pair follow over `h0`/`h1` on caller-held state (`*seen`, `*valid`): the move-back golden
/// drives the pass's own check with it.
///
/// # Safety
/// `dev` as [`dev_in`]; `seen` and `valid` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_ssao_history_follow(dev: *const Device, h0: u32, h1: u32, seen: *mut i32, valid: *mut u8) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if !out_ok(seen) || !out_ok(valid) {
        return 0;
    }
    let mut t = HistoryTrack { seen: unsafe { seen.read() }, valid: unsafe { valid.read() } != 0 };
    t.follow(d, ImageId(h0), ImageId(h1));
    unsafe {
        seen.write(t.seen);
        valid.write(u8::from(t.valid));
    }
    1
}

/// A pipeline for slot `slot` (`cx_alloy::ssao::SLOT_*`) the caller owns and destroys: the golden's. 0 when refused.
///
/// # Safety
/// `dev` as [`dev_in`]; `a` and `b` valid for their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_ssao_build(dev: *const Device, slot: u8, a: *const u8, a_len: usize, b: *const u8, b_len: usize) -> u32 {
    let (Some(d), Some(a), Some(b)) = (unsafe { dev_in(dev) }, unsafe { bytes_in(a, a_len) }, unsafe { bytes_in(b, b_len) })
    else {
        return 0;
    };
    ssao::build(d, slot, a, b).map_or(0, |p| p.0)
}

/// The raw stage (and the blur, when `blur` is not 0) into `target` over `depth`, as the frame records them,
/// into the shared encoder; returns the bytes for `cxrs_alloy_take`, 0 when refused.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_ssao_encode_stages(
    vis: u32,
    blur: u32,
    raw: u32,
    target: u32,
    depth: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    ubo: u32,
) -> usize {
    ssao::encode_stages_shared(
        PipelineId(vis),
        PipelineId(blur),
        ImageId(raw),
        ImageId(target),
        ImageId(depth),
        Rect { x, y, w, h },
        BufferId(ubo),
    )
}

/// The accumulator alone, as the frame records it, into the shared encoder; as
/// [`cxrs_alloy_ssao_encode_stages`].
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_ssao_encode_accum(
    accum: u32,
    write: u32,
    src: u32,
    hist: u32,
    depth: u32,
    linear: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    ubo: u32,
) -> usize {
    ssao::encode_accum_shared(
        PipelineId(accum),
        ImageId(write),
        ImageId(src),
        ImageId(hist),
        ImageId(depth),
        SamplerId(linear),
        Rect { x, y, w, h },
        BufferId(ubo),
    )
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `SsaoFrame`, 1 `SsaoOut`, 2 `SsaoView`,
/// 3 the block's GLSL-side `SsaoBlock`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_ssao_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<SsaoFrame>(),
        1 => size_of::<SsaoOut>(),
        2 => size_of::<SsaoView>(),
        3 => size_of::<ssao::SsaoBlock>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloy::pass::{ENCODER_SERIAL, cxrs_alloy_take};

    #[test]
    fn the_golden_stages_splice_once() {
        let _s = ENCODER_SERIAL.lock();
        let n = cxrs_alloy_ssao_encode_stages(1, 2, 3, 4, 5, 0, 0, 8, 8, 6);
        assert!(n > 0 && n % 8 == 0);
        let mut w = std::vec![0u64; n / 8];
        let p = w.as_mut_ptr().cast::<u8>();
        assert_eq!(unsafe { cxrs_alloy_take(p, n) }, 1);
        assert_eq!(unsafe { cxrs_alloy_take(p, n) }, 0, "taken once");
        let n2 = cxrs_alloy_ssao_encode_accum(1, 2, 3, 4, 5, 6, 0, 0, 8, 8, 7);
        assert!(n2 > 0 && n2 < n, "one stage, against two");
        assert_eq!(unsafe { cxrs_alloy_take(p, n2 + 8) }, 0, "a wrong length takes nothing...");
        assert_eq!(unsafe { cxrs_alloy_take(p, n2) }, 0, "...and drops the record");
    }

    #[test]
    fn bad_pointers_are_refused() {
        let f = SsaoFrame::default();
        let mut o = SsaoOut::default();
        assert_eq!(unsafe { cxrs_alloy_ssao_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        unsafe { cxrs_alloy_ssao_view(0, core::ptr::null_mut()) };
        assert_eq!(unsafe { cxrs_alloy_ssao_stats(1, core::ptr::null_mut(), 4) }, 0);
        assert_eq!(unsafe { cxrs_alloy_ssao_history_follow(core::ptr::null(), 1, 2, core::ptr::null_mut(), core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_alloy_ssao_build(core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0) }, 0);
        assert_eq!(cxrs_alloy_ssao_abi_size(0), 232);
        assert_eq!(cxrs_alloy_ssao_abi_size(1), 12);
        assert_eq!(cxrs_alloy_ssao_abi_size(2), 8);
        assert_eq!(cxrs_alloy_ssao_abi_size(3), 180);
        assert_eq!(cxrs_alloy_ssao_first_view(3, 3), 0);
        assert_eq!(cxrs_alloy_ssao_first_view(3, 4), 1);
    }
}
