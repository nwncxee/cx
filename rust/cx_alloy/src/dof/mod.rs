//! Depth of field on Vulkan (C# `DepthOfField`): AMD's effect on the HDR image, ahead of bloom and the resolve, so a lamp
//! blurs at its real brightness and the interface stays sharp. The focus follows the stock `inc_postpr_dof`'s rules
//! (`cx_core::alloy::pass::dof`), eased once a frame here, and the blur grows in metres past the sharp band.
//!
//! This pass owns the output image, the eased band and the focus reads: three depth texels copied into a read-back
//! buffer, landing a frame or more later through the shim's `WhenDone` work, which reads the buffer and hands the
//! values to [`DofState::landed`]. The shim keeps the setting, the session's refusal (said once, on the panel), and
//! the device's readiness check (`VkBackend.DofReady`), which it asks before [`DofState::record`].

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::dof::{
    Band, HELD_MIN, Knobs, MAX_DISTANCE, MIN_DISTANCE, READS, Scene, coc_scale, ease, focus, held, metres, read_points,
    reads_depths,
};
use cx_core::camera::film::{PIC_BLUR, PIC_FOCUS, PIC_RANGE};
use cx_core::alloy::tails::core_math::world_depth_decode;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::knobs::KnobRef;
use cx_vk::types::{
    BufferDescFfi, BufferId, BufferUse, CopyToBufferCmd, DofCmd, Format, ImageDescFfi, ImageId, ImageKind, ImageRegion,
    ImageUse, MemoryKind,
};

use crate::device::{Made, PassDevice};
use crate::{encoded, status};

/// [`DofOut::why`]: what a FAILED answer refused.
pub mod why {
    /// The output image (the shim says "its WxH output image was refused").
    pub const OUTPUT: u8 = 1;
    /// The focus read-back buffer.
    pub const READ: u8 = 2;
}

/// One frame's terms (C# mirror `RustAlloyDofFrame`, 92 bytes): the record's and the focus read's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct DofFrame {
    /// The HDR colour the effect reads, and the frame's world depth (reversed).
    pub color: ImageId,
    pub depth: ImageId,
    /// The colour's size, which the output takes.
    pub w: i32,
    pub h: i32,
    pub near: f32,
    pub far: f32,
    /// Seconds since the last frame, for the focus's ease.
    pub dt: f32,
    /// The depth's sub-pixel offset from the colour, in UV, under FSR.
    pub jitter_uv: [f32; 2],
    /// The camera and the depths the focus reads.
    pub scene: Scene,
    /// The mouse on the display, rows from the bottom.
    pub mouse: [i32; 2],
    /// The display, and the depth's size, for the focus read.
    pub display: [i32; 2],
    pub depth_size: [i32; 2],
    /// 1: the scene's mouse and ahead depths are the last read's that landed (the live frame); 0: the scene's own.
    pub landed: u8,
    pub last_try: u8,
    pub _pad: [u8; 2],
}

/// What a record or a focus read answers (C# mirror `RustAlloyDofOut`, 64 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DofOut {
    /// [`crate::status`]
    pub status: u8,
    /// [`why`], with FAILED.
    pub why: u8,
    pub _pad: [u8; 2],
    /// The bytes pending for the shim's `CommandList.AppendRust`.
    pub bytes: i32,
    /// A focus read's callback word for `WhenDone`, and the buffer it lands in.
    pub ticket: i32,
    pub read: BufferId,
    /// A record's dispatch, as recorded (its output is the image the frame goes on with).
    pub cmd: DofCmd,
}

/// The pass on one device: its output, the eased band and the focus reads.
pub struct DofState {
    key: usize,
    out: ImageId,
    w: i32,
    h: i32,
    band: Band,
    has_band: bool,
    read: BufferId,
    reading: bool,
    read_gen: i32,
    /// The depth decode the read in flight was asked with.
    a: f32,
    b: f32,
    /// The metres last read: under the mouse (or ahead, up), ahead left, ahead right.
    ahead: [f32; 3],
}

static K_FOCUS: KnobRef = KnobRef::new(b"dof.focus");
static K_AMOUNT: KnobRef = KnobRef::new(b"dof.amount");
static K_DEAD_ZONE: KnobRef = KnobRef::new(b"dof.deadzone");
static K_NEVER_BLUR: KnobRef = KnobRef::new(b"dof.neverblur");

/// The `dof` group's focus terms now (the settings' defaults before the shim bound them).
pub fn knobs() -> Knobs {
    Knobs {
        focus: K_FOCUS.i32_or(cx_core::alloy::pass::dof::FOCUS_PITCH),
        dead_zone: K_DEAD_ZONE.f32_or(3.0),
        never_blur: K_NEVER_BLUR.bool_or(true),
    }
}

/// `dof.amount` now.
pub fn amount() -> f32 {
    K_AMOUNT.f32_or(1.0)
}

/// Photo mode's focus while its picture has one: the sharp band the player set and how much is blurred past it.
pub fn photo_focus() -> Option<(Band, f32)> {
    let (pic, true) = cx_host::services::alloy::sky_engine::photo_picture()? else { return None };
    Some((held(pic.0[PIC_FOCUS], pic.0[PIC_RANGE]), pic.0[PIC_BLUR]))
}

/// One dispatch in AMD's terms from Alloy's: the blur per metre past the band at this `height`, the band, and the
/// depth decode the near and far planes give.
#[allow(clippy::too_many_arguments)]
pub fn command(
    color: ImageId,
    depth: ImageId,
    output: ImageId,
    band: &Band,
    height: i32,
    near: f32,
    far: f32,
    jitter_uv: [f32; 2],
    amount: f32,
) -> DofCmd {
    let d = world_depth_decode(near, far);
    DofCmd {
        color,
        depth,
        output,
        coc_scale: coc_scale(amount, band.reference, height),
        focus_near: band.near,
        focus_far: band.far,
        depth_a: d.a,
        depth_b: d.b,
        depth_min: MIN_DISTANCE,
        depth_max: MAX_DISTANCE,
        jitter_uv_x: jitter_uv[0],
        jitter_uv_y: jitter_uv[1],
    }
}

impl DofState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            out: ImageId(0),
            w: 0,
            h: 0,
            band: Band { near: 0.0, far: 0.0, reference: 0.0 },
            has_band: false,
            read: BufferId(0),
            reading: false,
            read_gen: 0,
            a: 0.0,
            b: 0.0,
            ahead: [0.0; 3],
        }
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

    /// Context loss (C# `DepthOfField.Forget`): the focus and its reads start over. The output and the read buffer are
    /// the device's and stay with it ([`DofState::forget`] drops them with it); a read still in flight lands unheard.
    pub fn reset(&mut self) {
        self.band = Band { near: 0.0, far: 0.0, reference: 0.0 };
        (self.has_band, self.reading, self.ahead) = (false, false, [0.0; 3]);
        self.read_gen = self.read_gen.wrapping_add(1);
    }

    /// Destroys what the pass made on `dev`, and forgets it.
    pub fn drop_on(&mut self, dev: &impl PassDevice) {
        if self.key == dev.key() {
            dev.drop_image(self.out);
            dev.drop_buffer(self.read);
        }
        *self = Self::fresh(0);
    }

    /// World edge, or a camera cut: the next frame takes its focus whole.
    pub fn revoke(&mut self) {
        self.has_band = false;
    }

    /// The metres under the mouse, as last read: a Mouse focus reads the one texel three times.
    pub fn mouse_depth(&self) -> f32 {
        self.ahead[0]
    }

    /// The effect on this frame, the device being ready for its size: RECORDED with the dispatch in `out.cmd` (its
    /// output the image the frame goes on with); IDLE for no colour, depth or size; NEED_ROOM; FAILED with
    /// [`why::OUTPUT`] when the output image was refused for good. `photo`: the band photo mode holds in place of the
    /// rules' focus ([`photo_focus`]); it is the player's own move, so nothing eases it.
    pub fn record(&mut self, dev: &impl PassDevice, f: &DofFrame, k: &Knobs, amount: f32, photo: Option<Band>, out: &mut DofOut) {
        self.adopt(dev.key());
        *out = DofOut { status: status::IDLE, ticket: self.read_gen, read: self.read, ..DofOut::default() };
        if f.color.is_null() || f.depth.is_null() || f.w <= 0 || f.h <= 0 {
            return;
        }
        if self.out.is_null() || (self.w, self.h) != (f.w, f.h) {
            dev.drop_image(self.out);
            self.out = ImageId::NULL;
            let d = ImageDescFfi {
                kind: ImageKind::Tex2D as u8,
                fmt: Format::Rgba16F as u8,
                usage: (ImageUse::SAMPLED | ImageUse::STORAGE | ImageUse::COLOR_TARGET | ImageUse::COPY_SRC).bits(),
                w: f.w,
                h: f.h,
                d: 1,
                mips: 1,
                layers: 1,
                samples: 1,
            };
            match dev.image(&d, "vk dof output", "", f.last_try != 0) {
                Ok(id) => (self.out, self.w, self.h) = (id, f.w, f.h),
                Err(r) => {
                    (out.status, out.why) = match Made::of(r, f.last_try != 0) {
                        Made::Room => (status::NEED_ROOM, 0),
                        Made::Refused => (status::FAILED, why::OUTPUT),
                    };
                    return;
                }
            }
        }
        let mut s = f.scene;
        if f.landed != 0 {
            s.mouse_depth = self.ahead[0];
            (s.ahead_u, s.ahead_l, s.ahead_r) = (self.ahead[0], self.ahead[1], self.ahead[2]);
        }
        self.band = match photo {
            Some(band) => band,
            None => {
                let target = focus(&s, k);
                if self.has_band { ease(&self.band, &target, f.dt) } else { target }
            }
        };
        self.has_band = true;
        let mut cmd = command(f.color, f.depth, self.out, &self.band, f.h, f.near, f.far, f.jitter_uv, amount);
        if photo.is_some() {
            cmd.depth_min = HELD_MIN;
        }
        let made = encoded::record(|e| {
            e.begin_label("depth of field");
            e.depth_of_field(cmd);
            e.end_label();
        });
        match made {
            Some(n) => {
                out.status = status::RECORDED;
                out.bytes = n as i32;
                out.cmd = cmd;
            }
            None => out.status = status::FAILED,
        }
    }

    /// Copies out the depths the Mouse or Dynamic focus reads, one read in flight at a time: RECORDED with the
    /// callback word and the buffer in `out` (the shim's `WhenDone` reads it and calls [`DofState::landed`]);
    /// IDLE off those focus types, in a conversation or a cutscene, or while a read is in flight; NEED_ROOM; FAILED
    /// with [`why::READ`] when the read-back buffer was refused for good.
    pub fn ask(&mut self, dev: &impl PassDevice, f: &DofFrame, focus_type: i32, out: &mut DofOut) {
        self.adopt(dev.key());
        *out = DofOut { status: status::IDLE, ticket: self.read_gen, read: self.read, ..DofOut::default() };
        let s = &f.scene;
        if !reads_depths(focus_type, s.dialog != 0, s.cutscene != 0) || self.reading || f.depth.is_null() {
            return;
        }
        let ([dw, dh], [rw, rh]) = (f.display, f.depth_size);
        if dw <= 0 || dh <= 0 || rw <= 0 || rh <= 0 {
            return;
        }
        if self.read.is_null() {
            let d = BufferDescFfi {
                bytes: READS as i64 * 4,
                usage: BufferUse::COPY_DST.bits(),
                memory: MemoryKind::Readback as u8,
                ..BufferDescFfi::default()
            };
            match dev.buffer(&d, "vk dof focus read", f.last_try != 0) {
                Ok(id) => self.read = id,
                Err(r) => {
                    (out.status, out.why) = match Made::of(r, f.last_try != 0) {
                        Made::Room => (status::NEED_ROOM, 0),
                        Made::Refused => (status::FAILED, why::READ),
                    };
                    return;
                }
            }
        }
        let at = read_points(focus_type, s, f.mouse[0], f.mouse[1], dw, dh, rw, rh);
        let (depth, read) = (f.depth, self.read);
        let made = encoded::record(|e| {
            for (i, &(x, y)) in at.iter().enumerate() {
                e.copy_image_to_buffer(CopyToBufferCmd {
                    src: depth,
                    from: ImageRegion { mip: 0, x, y, z: 0 },
                    w: 1,
                    h: 1,
                    dst: read,
                    offset: i as i64 * 4,
                });
            }
        });
        let Some(n) = made else {
            out.status = status::FAILED;
            return;
        };
        let d = world_depth_decode(f.near, f.far);
        (self.a, self.b) = (d.a, d.b);
        self.reading = true;
        self.read_gen = self.read_gen.wrapping_add(1);
        *out = DofOut { status: status::RECORDED, bytes: n as i32, ticket: self.read_gen, read, ..DofOut::default() };
    }

    /// A read landed (`ok`: the submit ran and the buffer was read into `got`): its depths as metres for the next
    /// frame's focus. A read with no distance keeps the last. False for a read the state no longer waits on.
    pub fn landed(&mut self, ticket: i32, ok: bool, got: [f32; 3]) -> bool {
        if ticket != self.read_gen || !self.reading {
            return false;
        }
        self.reading = false;
        if ok {
            for (m, g) in self.ahead.iter_mut().zip(got) {
                if let Some(v) = metres(self.a, self.b, g) {
                    *m = v;
                }
            }
        }
        true
    }
}

/// The lifetime owner: one pass per process, keyed by device.
pub static DOF: SpinMutex<DofState> = SpinMutex::new(DofState::fresh(0));

#[cfg(test)]
mod tests;
