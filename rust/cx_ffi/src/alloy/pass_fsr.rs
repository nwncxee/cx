//! FSR upscale's C ABI (`cx_alloy::fsr`), for the shim's `Fsr` and `PostStack.FsrVk`: the images, the upscale, the
//! history's reset latch, and the dispatch terms the goldens call. The shim keeps the setting, the session's refusal,
//! the device's readiness check and the jitter sequence.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::fsr::{self, FSR, FsrFrame, FsrOut};
use cx_vk::Device;
use cx_vk::types::{ImageId, UpscaleCmd};

use super::pass::{dev_in, out_ok};

/// # Safety
/// `p` null, or valid and aligned for a read.
unsafe fn in_ref<'a, T>(p: *const T) -> Option<&'a T> {
    if p.is_null() || !p.is_aligned() { None } else { Some(unsafe { &*p }) }
}

/// The images for frame `f`, under `post.exposure` now: READY; IDLE; NEED_ROOM; FAILED with `out.why`
/// (`cx_alloy::fsr::why`). Also returned.
///
/// # Safety
/// `dev` as [`dev_in`]; `f` readable and aligned; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fsr_begin(dev: *const Device, f: *const FsrFrame, out: *mut FsrOut) -> u8 {
    let (Some(d), Some(f)) = (unsafe { dev_in(dev) }, unsafe { in_ref(f) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = FsrOut::default();
    FSR.lock().begin(d, f, fsr::exposure(), &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The upscale on frame `f` into the output the begin made: RECORDED with its bytes pending, `out.reset` and
/// `out.output`; FAILED. Also returned.
///
/// # Safety
/// As [`cxrs_alloy_fsr_begin`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fsr_record(dev: *const Device, f: *const FsrFrame, out: *mut FsrOut) -> u8 {
    let (Some(d), Some(f)) = (unsafe { dev_in(dev) }, unsafe { in_ref(f) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = FsrOut::default();
    FSR.lock().record(d, f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// 1 when a dispatch in area `epoch` starts FSR's history over (once an area, and once after a revoke), taking it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fsr_take_reset(epoch: u64) -> u8 {
    FSR.lock().take_reset(epoch) as u8
}

/// World edge, a camera cut or context loss: the next dispatch starts FSR's history over.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fsr_revoke() {
    FSR.lock().revoke();
}

/// The game's frame delta as FSR takes it, in milliseconds (`cx_core::alloy::pass::fsr::frame_ms`).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fsr_frame_ms(ready: u8, delta_s: f32) -> f32 {
    cx_core::alloy::pass::fsr::frame_ms(ready != 0, delta_s)
}

/// One dispatch in FSR's terms from Alloy's into `cmd`; `images` holds colour, depth, motion, exposure, reactive and
/// output. 0 for a bad pointer.
///
/// # Safety
/// `images` readable and aligned for six ids; `cmd` writable and aligned.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_alloy_fsr_command(
    images: *const [u32; 6],
    render_w: i32,
    render_h: i32,
    jitter_x: f32,
    jitter_y: f32,
    frame_ms: f32,
    near: f32,
    far: f32,
    fov_y: f32,
    reset: u8,
    cmd: *mut UpscaleCmd,
) -> u8 {
    let Some(i) = (unsafe { in_ref(images) }) else { return 0 };
    if !out_ok(cmd) {
        return 0;
    }
    let ids = i.map(ImageId);
    let c = fsr::command(ids, [render_w, render_h], [jitter_x, jitter_y], frame_ms, near, far, fov_y, reset != 0);
    unsafe { cmd.write(c) };
    1
}

/// The byte sizes of `FsrFrame` and `FsrOut` (`which` 0, 1), for the shim's mirror check; 0 past them.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fsr_abi_size(which: u32) -> usize {
    match which {
        0 => size_of::<FsrFrame>(),
        1 => size_of::<FsrOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let failed = cx_alloy::status::FAILED;
        let (f, mut o) = (FsrFrame::default(), FsrOut::default());
        assert_eq!(unsafe { cxrs_alloy_fsr_begin(core::ptr::null(), &f, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_fsr_record(core::ptr::null(), &f, &mut o) }, failed);
        let no = core::ptr::null_mut();
        let none = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_fsr_command(none, 8, 8, 0.0, 0.0, 16.0, 0.1, 100.0, 1.0, 1, no) }, 0);
        let mut c = UpscaleCmd::default();
        let ids = [1, 2, 3, 4, 5, 6];
        assert_eq!(unsafe { cxrs_alloy_fsr_command(&ids, 8, 8, 0.5, 0.0, 16.0, 0.1, 100.0, 1.0, 1, &mut c) }, 1);
        assert_eq!((c.output, c.jitter_x, c.reset), (ImageId(6), 2.0, 1));
        assert_eq!(cxrs_alloy_fsr_frame_ms(0, 0.5), 16.7);
        assert_eq!((cxrs_alloy_fsr_abi_size(0), cxrs_alloy_fsr_abi_size(1), cxrs_alloy_fsr_abi_size(2)), (80, 12, 0));
    }
}
