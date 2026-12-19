//! FSR 3.1 upscale on Vulkan (C# `Fsr` and `PostStack.FsrVk`): the world renders at `post.scale`, FSR rebuilds it at the
//! display size before the resolve, and the resolve and the post stack then run at the display size.
//!
//! This pass owns FSR's output image, its one-texel exposure image (`post.exposure`, written when it changes or its
//! contents were lost to a move), and the history's reset latch: the first dispatch in each area (the shim's
//! `AreaClock` epoch) or after a revoke starts FSR's history over. Two calls: [`FsrState::begin`] makes the
//! images, then the shim records the velocity pass, then [`FsrState::record`] records the upscale. The shim keeps
//! the setting, the session's refusal (said once, on the panel, back to TAA), the device's readiness check
//! (`VkBackend.FsrReady`, which waits for its prewarm thread) and the jitter sequence.

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::fsr::{exposure_due, frame_ms, pixel_jitter, resets};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::knobs::KnobRef;
use cx_vk::types::{Format, ImageDescFfi, ImageId, ImageKind, ImageUse, UpscaleCmd};

use crate::device::{Made, PassDevice};
use crate::{encoded, status};

/// [`FsrOut::why`]: what a FAILED begin refused.
pub mod why {
    /// The output image (the shim says "its WxH output image was refused").
    pub const OUTPUT: u8 = 1;
    /// The exposure image.
    pub const EXPOSURE: u8 = 2;
}

/// One frame's terms (C# mirror `RustAlloyFsrFrame`, 80 bytes), the same for both calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct FsrFrame {
    /// The render-size colour and depth, the velocity target, and the reactive mask (none: 0).
    pub color: ImageId,
    pub depth: ImageId,
    pub motion: ImageId,
    pub reactive: ImageId,
    pub render: [i32; 2],
    pub display: [i32; 2],
    /// The swapchain's size: FSR draws only the full-window view.
    pub frame: [i32; 2],
    /// The frame's jitter, in NDC.
    pub jitter_ndc: [f32; 2],
    pub near: f32,
    pub far: f32,
    /// The vertical field of view in radians; 0 for an orthographic view, which FSR does not draw.
    pub fov_y: f32,
    /// The game's frame delta in seconds, read when `clock_ready`.
    pub delta_s: f32,
    /// The shim's `AreaClock.Epoch` (never 0).
    pub epoch: u64,
    pub clock_ready: u8,
    pub last_try: u8,
    pub _pad: [u8; 6],
}

/// What a begin or a record answers (C# mirror `RustAlloyFsrOut`, 12 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct FsrOut {
    /// [`crate::status`]
    pub status: u8,
    /// [`why`], with FAILED.
    pub why: u8,
    /// A record: this dispatch started the history over.
    pub reset: u8,
    pub _pad: u8,
    /// The bytes pending for the shim's `CommandList.AppendRust`.
    pub bytes: i32,
    /// The display-size image FSR writes, which the frame goes on with.
    pub output: ImageId,
}

/// The pass on one device: its images and the history's reset latch.
pub struct FsrState {
    key: usize,
    out: ImageId,
    exposure: ImageId,
    w: i32,
    h: i32,
    /// The exposure last written; NaN before the first, or after a write was refused.
    exposure_set: f32,
    /// The exposure image's move-back count last seen.
    moves: i32,
    /// The area epoch whose reset was taken; 0 (no epoch) after a revoke.
    taken: u64,
}

static K_EXPOSURE: KnobRef = KnobRef::new(b"post.exposure");

/// `post.exposure` now.
pub fn exposure() -> f32 {
    K_EXPOSURE.f32_or(1.0)
}

/// One dispatch in FSR's terms from Alloy's (C# `Fsr.Command`): the jitter in render pixels, and the velocity target
/// (render pixels, `prev - cur`, the same rows) as FSR's motion as it stands.
#[allow(clippy::too_many_arguments)]
pub fn command(
    images: [ImageId; 6],
    render: [i32; 2],
    jitter_ndc: [f32; 2],
    frame_ms: f32,
    near: f32,
    far: f32,
    fov_y: f32,
    reset: bool,
) -> UpscaleCmd {
    let [color, depth, motion, exposure, reactive, output] = images;
    UpscaleCmd {
        color,
        depth,
        motion,
        exposure,
        reactive,
        output,
        jitter_x: pixel_jitter(jitter_ndc[0], render[0]),
        jitter_y: pixel_jitter(jitter_ndc[1], render[1]),
        mv_scale_x: 1.0,
        mv_scale_y: 1.0,
        render_w: render[0],
        render_h: render[1],
        frame_ms,
        near,
        far,
        fov_y,
        reset: reset as u8,
        _pad: [0; 3],
    }
}

impl FsrState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, out: ImageId(0), exposure: ImageId(0), w: 0, h: 0, exposure_set: f32::NAN, moves: 0, taken: 0 }
    }

    /// A different device: the ids held belong to the old one, so start over without destroying them.
    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: nothing held on it is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// World edge, a camera cut or context loss: the next dispatch starts FSR's history over.
    pub fn revoke(&mut self) {
        self.taken = 0;
    }

    /// Does a dispatch in area `epoch` start the history over: once per area, and once after a revoke.
    pub fn take_reset(&mut self, epoch: u64) -> bool {
        let r = resets(self.taken, epoch);
        self.taken = epoch;
        r
    }

    /// The images for this frame, the device being ready for these sizes: READY; IDLE for an orthographic or
    /// partial-window view; NEED_ROOM; FAILED with [`why`] when an image was refused for good.
    pub fn begin(&mut self, dev: &impl PassDevice, f: &FsrFrame, exposure: f32, out: &mut FsrOut) {
        self.adopt(dev.key());
        *out = FsrOut { status: status::IDLE, output: self.out, ..FsrOut::default() };
        let [dw, dh] = f.display;
        if f.fov_y <= 0.0 || f.frame != f.display || dw <= 0 || dh <= 0 || f.render[0] <= 0 || f.render[1] <= 0 {
            return;
        }
        let last = f.last_try != 0;
        let fail = |r, w| match Made::of(r, last) {
            Made::Room => (status::NEED_ROOM, 0),
            Made::Refused => (status::FAILED, w),
        };
        if self.out.is_null() || (self.w, self.h) != (dw, dh) {
            dev.drop_image(self.out);
            self.out = ImageId::NULL;
            let d = image(Format::Rgba16F, dw, dh, ImageUse::SAMPLED | ImageUse::STORAGE | ImageUse::COLOR_TARGET);
            match dev.image(&d, "vk fsr output", "", last) {
                Ok(id) => (self.out, self.w, self.h) = (id, dw, dh),
                Err(r) => return (out.status, out.why) = fail(r, why::OUTPUT),
            }
        }
        if self.exposure.is_null() {
            let d = image(Format::R32F, 1, 1, ImageUse::SAMPLED | ImageUse::COPY_DST);
            match dev.image(&d, "vk fsr exposure", "", last) {
                Ok(id) => (self.exposure, self.exposure_set, self.moves) = (id, f32::NAN, 0),
                Err(r) => return (out.status, out.why) = fail(r, why::EXPOSURE),
            }
        }
        let moved = dev.moved_back(&mut self.moves, &[self.exposure]);
        if exposure_due(self.exposure_set, exposure, moved) {
            self.exposure_set = if dev.upload(self.exposure, &exposure.to_ne_bytes()) { exposure } else { f32::NAN };
        }
        *out = FsrOut { status: status::READY, output: self.out, ..FsrOut::default() };
    }

    /// The upscale into the output [`FsrState::begin`] made: RECORDED with the bytes, whether it started the history
    /// over, and the output; FAILED when begin did not make the images on this device or the recording was refused.
    pub fn record(&mut self, dev: &impl PassDevice, f: &FsrFrame, out: &mut FsrOut) {
        *out = FsrOut { status: status::FAILED, output: self.out, ..FsrOut::default() };
        if self.key != dev.key() || self.out.is_null() || self.exposure.is_null() {
            return;
        }
        let reset = resets(self.taken, f.epoch);
        let images = [f.color, f.depth, f.motion, self.exposure, f.reactive, self.out];
        let ms = frame_ms(f.clock_ready != 0, f.delta_s);
        let cmd = command(images, f.render, f.jitter_ndc, ms, f.near, f.far, f.fov_y, reset);
        let made = encoded::record(|e| {
            e.begin_label("fsr");
            e.upscale(cmd);
            e.end_label();
        });
        if let Some(n) = made {
            self.taken = f.epoch;
            let (reset, bytes) = (reset as u8, n as i32);
            *out = FsrOut { status: status::RECORDED, reset, bytes, output: self.out, ..FsrOut::default() };
        }
    }
}

fn image(fmt: Format, w: i32, h: i32, usage: ImageUse) -> ImageDescFfi {
    ImageDescFfi {
        kind: ImageKind::Tex2D as u8,
        fmt: fmt as u8,
        usage: usage.bits(),
        w,
        h,
        d: 1,
        mips: 1,
        layers: 1,
        samples: 1,
    }
}

/// The lifetime owner: one pass per process, keyed by device.
pub static FSR: SpinMutex<FsrState> = SpinMutex::new(FsrState::fresh(0));

#[cfg(test)]
mod tests;
