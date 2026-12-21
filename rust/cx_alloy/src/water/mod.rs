//! The water snapshot on Vulkan (C# `AlloyRenderer.VkWater.cs`): the one framebuffer copy, the scene colour and depth
//! copied into a pair of the pass's own between the blended pass and the water class, which reads them for its
//! screen-space refraction and reflection. The fluid water's drips, waterfalls and underwater view take the same
//! pair, each with the halves it reads.
//!
//! This pass owns the pair (made at the frame's size, the colour on the wide alias lane and the depth on the
//! record lane, as C# made them), the two samplers the water stages read the pair and the noise through, the
//! copies and the hand-over for sampling, and the class's gate: whether a frame's water takes the snapshot at all.
//! The shim keeps the water programs, the class's batches (gathered for [`crate::world`]) and the frame's
//! inputs. The decisions are `cx_core::alloy::pass::water`'s.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::water::{COPY_COLOUR, COPY_DEPTH, noise_missing, noise_ready, reads, remake, takes};
pub use cx_core::alloy::pass::water::{CLASS, READ};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::types::{
    Access, CopyImageCmd, Filter, Format, ImageDescFfi, ImageId, ImageKind, ImageRegion, ImageUse, MipMode, SAMPLER_UNSET,
    SamplerDescFfi, SamplerId, Wrap,
};

use crate::device::{Made, PassDevice};
use crate::{encoded, status};

#[cfg(test)]
mod tests;

/// What was said once per device: the class is LIVE, stock water sits out for want of `solid_noise`.
const SAID_LIVE: u8 = 1;
const SAID_NOISE: u8 = 2;

/// One snapshot's terms (C# mirror `RustAlloyWaterFrame`, 24 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct WaterFrame {
    /// The scene colour (`Rgba16F`) and depth (`D32F`) copied from.
    pub hdr: ImageId,
    pub depth: ImageId,
    /// The frame's size: the pair is made at it and the copies cover all of it (the reflection marches across the
    /// whole screen, and a part-copied aliased image would leave texels and their compression metadata undefined).
    pub w: i32,
    pub h: i32,
    /// What to do, `cx_core::alloy::pass::water`'s bits: `COPY_COLOUR`, `COPY_DEPTH`, `READ`.
    pub mode: u8,
    /// The water class's own snapshot: the gate below decides whether it is taken, and the LIVE line is said.
    pub class: u8,
    /// The class's gate: a hosted `sample_framebuffer 2` batch is in the frame, a stock water batch is (or a
    /// waterfall run), the stock program built, and `solid_noise` is mirrored.
    pub any_hosted: u8,
    pub any_stock: u8,
    pub stock_prog: u8,
    pub noise: u8,
    /// The frame's env map is on Vulkan (said in the LIVE line).
    pub env: u8,
    pub last_try: u8,
}

/// What a call answers (C# mirror `RustAlloyWaterOut`, 24 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct WaterOut {
    /// [`status::RECORDED`] (splice `bytes`; the pair holds the scene once they run); [`status::IDLE`]: no
    /// snapshot this frame; [`status::NEED_ROOM`]: make room and call again with `last_try`;
    /// [`status::FAILED`]: the pair or a sampler was refused (said once). [`status::READY`] from
    /// [`WaterState::samplers`].
    pub status: u8,
    /// Stock water draws this frame (the class's gate; 0 for another snapshot).
    pub noise_ready: u8,
    pub _pad: [u8; 2],
    /// The pair, and the samplers: linear and clamped for the pair and the env map, linear and repeating for the
    /// noise. The pair's depth is read nearest, through the colour pass's raw sampler (`D32F` need not filter).
    pub col: ImageId,
    pub dep: ImageId,
    pub snap: SamplerId,
    pub noise: SamplerId,
    pub bytes: i32,
}

/// The pair and the samplers on one device.
pub struct WaterState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    col: ImageId,
    dep: ImageId,
    w: i32,
    h: i32,
    snap: SamplerId,
    noise: SamplerId,
    /// The size the pair was refused at for good: not asked again until the size changes.
    refused_at: (i32, i32),
    said: u8,
}

/// The pass's one owner.
pub static WATER: SpinMutex<WaterState> = SpinMutex::new(WaterState::fresh(0));

/// A linear sampler without mips, wrapping as `wrap`.
fn linear(wrap: Wrap) -> SamplerDescFfi {
    SamplerDescFfi {
        min: Filter::Linear as u8,
        mag: Filter::Linear as u8,
        mip: MipMode::None as u8,
        wrap: wrap as u8,
        compare: SAMPLER_UNSET,
        wrap_t: SAMPLER_UNSET,
        aniso: 1.0,
        ..SamplerDescFfi::default()
    }
}

impl WaterState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            col: ImageId(0),
            dep: ImageId(0),
            w: 0,
            h: 0,
            snap: SamplerId(0),
            noise: SamplerId(0),
            refused_at: (0, 0),
            said: 0,
        }
    }

    /// A different device: the ids held belong to the old one; start over without destroying them.
    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: nothing held is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// Says `line` once per device under `bit`.
    fn say(&mut self, bit: u8, line: &str) {
        if self.said & bit == 0 {
            self.said |= bit;
            global_always(line);
        }
    }

    /// Both samplers, made on first use and again after a refusal; false while one is refused.
    fn ensure_samplers(&mut self, dev: &impl PassDevice) -> bool {
        if self.snap.is_null() {
            self.snap = dev.sampler(&linear(Wrap::Clamp)).unwrap_or(SamplerId(0));
        }
        if self.noise.is_null() {
            self.noise = dev.sampler(&linear(Wrap::Repeat)).unwrap_or(SamplerId(0));
        }
        !self.snap.is_null() && !self.noise.is_null()
    }

    fn answer(&self, out: &mut WaterOut, code: u8) {
        out.status = code;
        (out.snap, out.noise) = (self.snap, self.noise);
    }

    /// The samplers alone, for a stage built before any snapshot (the water programs and the fluid passes check
    /// them): `READY` with both, `FAILED` while one is refused.
    pub fn samplers(&mut self, dev: &impl PassDevice, out: &mut WaterOut) {
        *out = WaterOut::default();
        self.adopt(dev.key());
        let code = if self.ensure_samplers(dev) { status::READY } else { status::FAILED };
        self.answer(out, code);
    }

    /// The pair at `w` x `h`; a refusal destroys the half made.
    fn ensure(&mut self, dev: &impl PassDevice, w: i32, h: i32, last_try: bool) -> Result<(), Made> {
        if !remake(!self.col.is_null() && !self.dep.is_null(), self.w, self.h, w, h) {
            return Ok(());
        }
        dev.drop_image(self.col);
        dev.drop_image(self.dep);
        (self.col, self.dep) = (ImageId::NULL, ImageId::NULL);
        let desc = |fmt: Format| ImageDescFfi {
            kind: ImageKind::Tex2D as u8,
            fmt: fmt as u8,
            usage: (ImageUse::SAMPLED | ImageUse::COPY_DST).bits(),
            w,
            h,
            d: 1,
            mips: 1,
            layers: 1,
            samples: 1,
        };
        let col = dev.image(&desc(Format::Rgba16F), "vk water colour copy", "lane wide", last_try).map_err(|r| Made::of(r, last_try))?;
        let dep = match dev.image(&desc(Format::D32F), "vk water depth copy", "lane record", last_try) {
            Ok(d) => d,
            Err(r) => {
                dev.drop_image(col);
                return Err(Made::of(r, last_try));
            }
        };
        (self.col, self.dep, self.w, self.h) = (col, dep, w, h);
        Ok(())
    }

    /// One snapshot into the shared encoder: the class's gate first when `f.class` says it is the class's, then the
    /// pair at the frame's size, the copies `f.mode` asks for over the whole frame, and their hand-over.
    pub fn record(&mut self, dev: &impl PassDevice, f: &WaterFrame, out: &mut WaterOut) {
        *out = WaterOut::default();
        self.adopt(dev.key());
        if f.class != 0 {
            if noise_missing(f.any_stock != 0, f.noise != 0) {
                self.say(
                    SAID_NOISE,
                    "AlloyRenderer: the Vulkan water class sits out -- neither the engine's solid_noise nor CX's own \
                     copy of it is mirrored on Vulkan, and without one the wave field has no amplitude",
                );
            }
            let ready = noise_ready(f.stock_prog != 0, f.noise != 0);
            out.noise_ready = u8::from(ready);
            if !takes(f.any_hosted != 0, ready) {
                return self.answer(out, status::IDLE);
            }
        }
        let colour = f.mode & COPY_COLOUR != 0;
        let depth = f.mode & COPY_DEPTH != 0;
        if f.w <= 0 || f.h <= 0 || !(colour || depth) || (colour && f.hdr.is_null()) || (depth && f.depth.is_null()) {
            return self.answer(out, status::IDLE);
        }
        if !self.ensure_samplers(dev) {
            return self.answer(out, status::FAILED);
        }
        if self.refused_at == (f.w, f.h) {
            return self.answer(out, status::FAILED);
        }
        match self.ensure(dev, f.w, f.h, f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => return self.answer(out, status::NEED_ROOM),
            Err(Made::Refused) => {
                self.refused_at = (f.w, f.h);
                global_always(&format!(
                    "AlloyRenderer: the Vulkan water snapshot at {}x{} was REFUSED (logged above) -- the water class \
                     is not drawn at this size",
                    f.w, f.h
                ));
                return self.answer(out, status::FAILED);
            }
        }
        let (col, dep) = (self.col, self.dep);
        let at = ImageRegion::default();
        let recorded = encoded::record(|e| {
            if colour {
                e.copy_image(CopyImageCmd { src: f.hdr, from: at, dst: col, to: at, w: f.w, h: f.h, d: 1 });
            }
            if depth {
                e.copy_image(CopyImageCmd { src: f.depth, from: at, dst: dep, to: at, w: f.w, h: f.h, d: 1 });
            }
            let n = reads(f.mode) as usize;
            if n > 0 {
                let both = [col, dep];
                let ids = if colour && depth { &both[..] } else if colour { &both[..1] } else { &both[1..] };
                e.read_images(&ids[..n], Access::SampledRead);
            }
        });
        let Some(bytes) = recorded else {
            return self.answer(out, status::FAILED);
        };
        self.answer(out, status::RECORDED);
        (out.col, out.dep, out.bytes) = (col, dep, bytes as i32);
        if f.class != 0 && self.said & SAID_LIVE == 0 {
            self.say(
                SAID_LIVE,
                &format!(
                    "AlloyRenderer: the Vulkan water class is LIVE at {}x{} -- the one framebuffer copy, then \
                     screen-space refraction and reflection off it{}",
                    f.w,
                    f.h,
                    if f.env != 0 { "" } else { " (the scene has no env map)" }
                ),
            );
        }
    }
}
