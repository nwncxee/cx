//! The glass pass's images on Vulkan (C# `AlloyRenderer.VkGlass.cs`): the scene colour copied ahead of each layer of
//! panes, with a mip chain the frosted ones blur through, and the depth the panes are drawn against.
//!
//! The panes write depth, so that a bottle's near side hides its far one, but into a copy: the scene's own stays what
//! it was, and the air, the beams and the particles after the pass still see what stands behind the glass.
//!
//! The shim keeps the program and the batches (gathered for [`crate::world`]); the order and the layers are
//! `cx_core::alloy::pass::glass`'s.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::glass::mips;
pub use cx_core::alloy::pass::glass::{MAX_LAYERS, Pane, PlanState};
use cx_core::alloy::pass::water::remake;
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

/// One layer's terms (C# mirror `RustAlloyGlassFrame`, 20 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct GlassFrame {
    /// The scene colour (`Rgba16F`) and depth (`D32F`) copied from.
    pub hdr: ImageId,
    pub depth: ImageId,
    pub w: i32,
    pub h: i32,
    /// The frame's first layer, which takes the depth too: the later ones draw on over what the first left.
    pub first: u8,
    pub last_try: u8,
    pub _pad: [u8; 2],
}

/// What a layer's copy answers (C# mirror `RustAlloyGlassOut`, 20 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct GlassOut {
    /// [`status::RECORDED`]: splice `bytes`; [`status::IDLE`]: nothing to copy; [`status::NEED_ROOM`]: make room and
    /// call again with `last_try`; [`status::FAILED`]: refused (said once), and the panes are not drawn.
    pub status: u8,
    /// The colour's mips.
    pub mips: u8,
    pub _pad: [u8; 2],
    pub col: ImageId,
    pub depth: ImageId,
    /// Linear between texels and mips, clamped.
    pub snap: SamplerId,
    pub bytes: i32,
}

/// The images and the sampler on one device.
pub struct GlassState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    col: ImageId,
    depth: ImageId,
    w: i32,
    h: i32,
    snap: SamplerId,
    /// The size refused for good: not asked again until the size changes.
    refused_at: (i32, i32),
    live: bool,
    pub plan: PlanState,
}

/// The pass's one owner.
pub static GLASS: SpinMutex<GlassState> = SpinMutex::new(GlassState::fresh(0));

impl GlassState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            col: ImageId(0),
            depth: ImageId(0),
            w: 0,
            h: 0,
            snap: SamplerId(0),
            refused_at: (0, 0),
            live: false,
            plan: PlanState::new(),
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

    /// The images at `w` x `h`; a refusal destroys the half made.
    fn ensure(&mut self, dev: &impl PassDevice, w: i32, h: i32, last_try: bool) -> Result<(), Made> {
        if !remake(!self.col.is_null() && !self.depth.is_null(), self.w, self.h, w, h) {
            return Ok(());
        }
        dev.drop_image(self.col);
        dev.drop_image(self.depth);
        (self.col, self.depth) = (ImageId::NULL, ImageId::NULL);
        let desc = |fmt: Format, usage: ImageUse, mips: i32| ImageDescFfi {
            kind: ImageKind::Tex2D as u8,
            fmt: fmt as u8,
            usage: (usage | ImageUse::COPY_DST).bits(),
            w,
            h,
            d: 1,
            mips,
            layers: 1,
            samples: 1,
        };
        let chain = desc(Format::Rgba16F, ImageUse::SAMPLED | ImageUse::COPY_SRC, mips(w, h));
        let col = dev.image(&chain, "vk glass colour copy", "lane wide", last_try).map_err(|r| Made::of(r, last_try))?;
        // no lane: the last read of a depth buffer is a test inside its own pass, which the lanes do not see
        let depth = match dev.image(&desc(Format::D32F, ImageUse::DEPTH_TARGET, 1), "vk glass depth", "", last_try) {
            Ok(d) => d,
            Err(r) => {
                dev.drop_image(col);
                return Err(Made::of(r, last_try));
            }
        };
        (self.col, self.depth, self.w, self.h) = (col, depth, w, h);
        Ok(())
    }

    /// One layer's copies into the shared encoder: the scene colour as it stands and its mips, and for the first layer
    /// the depth.
    pub fn record(&mut self, dev: &impl PassDevice, f: &GlassFrame, out: &mut GlassOut) {
        *out = GlassOut { status: status::FAILED, ..GlassOut::default() };
        self.adopt(dev.key());
        if f.w <= 0 || f.h <= 0 || f.hdr.is_null() || f.depth.is_null() {
            out.status = status::IDLE;
            return;
        }
        if self.snap.is_null() {
            let trilinear = SamplerDescFfi {
                min: Filter::Linear as u8,
                mag: Filter::Linear as u8,
                mip: MipMode::Linear as u8,
                wrap: Wrap::Clamp as u8,
                compare: SAMPLER_UNSET,
                wrap_t: SAMPLER_UNSET,
                aniso: 1.0,
                ..SamplerDescFfi::default()
            };
            self.snap = dev.sampler(&trilinear).unwrap_or(SamplerId(0));
        }
        if self.snap.is_null() || self.refused_at == (f.w, f.h) {
            return;
        }
        match self.ensure(dev, f.w, f.h, f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                self.refused_at = (f.w, f.h);
                global_always(&format!(
                    "AlloyRenderer: the Vulkan glass copy at {}x{} was REFUSED (logged above) -- glass is not drawn at this size",
                    f.w, f.h
                ));
                return;
            }
        }
        let (col, depth) = (self.col, self.depth);
        let whole = |src, dst| {
            let at = ImageRegion::default();
            CopyImageCmd { src, from: at, dst, to: at, w: f.w, h: f.h, d: 1 }
        };
        let recorded = encoded::record(|e| {
            e.copy_image(whole(f.hdr, col));
            e.generate_mips(col);
            if f.first != 0 {
                e.copy_image(whole(f.depth, depth));
            }
            e.read_images(&[col], Access::SampledRead);
        });
        let Some(bytes) = recorded else {
            return;
        };
        *out = GlassOut {
            status: status::RECORDED,
            mips: mips(f.w, f.h) as u8,
            col,
            depth,
            snap: self.snap,
            bytes: bytes as i32,
            ..GlassOut::default()
        };
        if !self.live {
            self.live = true;
            global_always(&format!("AlloyRenderer: the Vulkan glass pass is LIVE at {}x{}", f.w, f.h));
        }
    }
}
