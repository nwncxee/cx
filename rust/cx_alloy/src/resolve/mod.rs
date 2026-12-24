//! The post chain's resolve on Vulkan (C# `PostChainVk.Record`'s last draw): the HDR scene, the bloom added at
//! its strength, the sky told from the scene, the volumetric fog, the additive glow layer and the colour grade
//! (exposure, tonemap, LUT, gamma, vibrance, dither) in one full-screen draw into the frame's target. Its stage
//! (`cx_resolve_fs` over `cx_post_vs`) is content-overridable, so it is a reflected program (`crate::reflect`):
//! the C# side (`managed/Alloy/Pass/PostChainVk.cs`) reads the override, compiles it and hands it over, then hands
//! in each frame's terms ([`ResolveFrame`]) and splices what this pass records.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::types::{BufferBinding, BufferId, ImageId, LoadOp, Rect};

use crate::device::{Made, PassDevice};
use crate::post::{PostImages, role_of};
use crate::reflect::{Blend, ENGINE_SLOT, IMPULSES_SLOT, Inputs, Loc, Reflected, Skip, Slot, Source, UniformArena, push_tail};
use crate::{encoded, status};

/// The one program slot, the bit it sets in [`ResolveOut::need`].
pub const SLOT_RESOLVE: u8 = 0;

/// The resolve's per-draw scalars, pushed rather than staged (C# `PostChainVk.ResolvePush`, the members its push
/// tail declares in this order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ResolvePush {
    /// 1: a sky pixel skips exposure and the tonemap.
    pub sky_raw: i32,
    /// 1: no dome was drawn this frame.
    pub sky_bare: i32,
    /// 1: the depth input holds the sky's coverage of the pixel.
    pub sky_cover: i32,
    /// 1: the volumetric fog already lies on bare sky.
    pub sky_fogged: i32,
    /// The bloom's strength; 0 adds none.
    pub strength: f32,
    pub mode: i32,
    pub knee: f32,
    pub exposure: f32,
    pub aces_mix: f32,
    /// One LSB of the output target, or 0.
    pub dither: f32,
    pub viz: i32,
    pub overlay_on: i32,
    pub glow_on: i32,
    pub gamma: f32,
    pub vibrance: f32,
}

/// One frame's resolve (C# mirror `RustAlloyResolveFrame`, 448 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ResolveFrame {
    /// The main view's inverse view-projection (the sky's where a dome was drawn): each pixel's world ray.
    pub inv_vp: [f32; 16],
    /// The fog volume's view-projection (`uVFogVp`); read only where `vfog.x` is not 0.
    pub vfog_vp: [f32; 16],
    /// The LUT terms: the current one's scale (its weight in w) and bias, then the previous one's.
    pub lut: [[f32; 4]; 4],
    /// `uVFog`: the fog volume's mode (0 none), depth, near and the inverse of its log spacing.
    pub vfog: [f32; 4],
    pub eye: [f32; 3],
    /// The sky's fog band; 0 with the fog off or no dome.
    pub sky_band: f32,
    /// Where the glow layer holds a pixel, ahead of the frame's own uv.
    pub glow_uv: [f32; 2],
    pub push: ResolvePush,
    /// The frame's number: the uniform arena starts over on a new one.
    pub seq: u32,
    /// Where in `into` the frame goes: x, y, w, h.
    pub rect: [i32; 4],
    /// The engine block staged this frame, for an override that reads it; a null buffer for none.
    pub engine: BufferBinding,
    /// What the stage samples: the scene as `SRC`, the bloom (or the velocity under `/post viz 4`), the sky's
    /// depth, the glow layer, both LUTs, the fog volume, the overlay and the noise.
    pub images: PostImages,
    /// The frame's `CxImpulses` block; null for none.
    pub impulses: BufferId,
    pub into: ImageId,
    /// `into`'s [`cx_vk::types::Format`].
    pub fmt: u8,
    /// `into`'s [`LoadOp`]: `DontCare` only where `rect` is all of it.
    pub load: u8,
    pub last_try: u8,
    pub _pad: [u8; 5],
}

/// What [`ResolveState::record`] answers (C# mirror `RustAlloyResolveOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ResolveOut {
    /// A [`crate::status`] code. [`status::RECORDED`]: splice `bytes`; [`status::FAILED`]: the stage was refused
    /// for good (or the frame was malformed), and nothing reaches the target.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: the slots to load, a bit each.
    pub need: u8,
    /// Not 0: the draw sat out, for one of [`crate::reflect`]'s `SKIP_*` reasons.
    pub skipped: u8,
    pub _pad: u8,
    pub bytes: i32,
    pub binds: i32,
}

/// Where the resolve's loose terms sit, resolved once per load.
#[derive(Clone, Copy)]
struct Locs {
    sky_band: Loc,
    inv_vp: Loc,
    eye: Loc,
    vfog: Loc,
    vfog_vp: Loc,
    glow_uv: Loc,
    lut: [Loc; 4],
}

impl Locs {
    const NONE: Self = Self {
        sky_band: Loc::NONE,
        inv_vp: Loc::NONE,
        eye: Loc::NONE,
        vfog: Loc::NONE,
        vfog_vp: Loc::NONE,
        glow_uv: Loc::NONE,
        lut: [Loc::NONE; 4],
    };

    fn of(p: &Reflected) -> Self {
        Self {
            sky_band: p.loc("uSkyBand"),
            inv_vp: p.loc("uInvVP"),
            eye: p.loc("uEyePos"),
            vfog: p.loc("uVFog"),
            vfog_vp: p.loc("uVFogVp"),
            glow_uv: p.loc("uGlowUv"),
            lut: [p.loc("uLutScale"), p.loc("uLutBias"), p.loc("uLutPrevScale"), p.loc("uLutPrevBias")],
        }
    }
}

/// The resolve on one device.
pub struct ResolveState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    prog: Slot,
    at: Locs,
    arena: UniformArena,
    /// A skipped draw was said.
    skip_said: bool,
}

impl ResolveState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, prog: Slot::Wanted, at: Locs::NONE, arena: UniformArena::new(), skip_said: false }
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

    /// Loads the resolve stage from the shim's reflected text: 0 or the refusal code.
    pub fn load_reflected(&mut self, dev: &impl PassDevice, slot: u8, src: &Source<'_>, last: bool) -> u8 {
        self.adopt(dev.key());
        if slot != SLOT_RESOLVE {
            return status::BAD_SLOT;
        }
        let code = self.prog.load(dev, src, role_of, last);
        self.at = self.prog.get().map_or(Locs::NONE, |p| Locs::of(p));
        self.skip_said = false;
        code
    }

    /// A shader reload: the stage is wanted again. The arena stays.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.prog.drop_on(dev);
        self.at = Locs::NONE;
    }

    /// Records the resolve into the shared encoder.
    pub fn record(&mut self, dev: &impl PassDevice, f: &ResolveFrame, out: &mut ResolveOut) {
        *out = ResolveOut::default();
        self.adopt(dev.key());
        let Some(load) = LoadOp::from_u8(f.load) else {
            out.status = status::FAILED;
            return;
        };
        if f.into.is_null() || f.fmt == 0 || f.rect[2] <= 0 || f.rect[3] <= 0 {
            out.status = status::FAILED;
            return;
        }
        if self.prog.is_wanted() {
            out.status = status::NEED_PROGRAMS;
            out.need = 1 << SLOT_RESOLVE;
            return;
        }
        match self.arena.ensure(dev, "vk post blocks", f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                global_always("PostChainVk: the resolve's uniform block was REFUSED (logged above) -- the Vulkan frame cannot reach the screen");
                out.status = status::FAILED;
                return;
            }
        }
        let Slot::Ready(p) = &mut self.prog else {
            // refused for good: said when it was
            out.status = status::FAILED;
            return;
        };
        self.arena.begin(f.seq);
        let (arena, at) = (&mut self.arena, self.at);
        let mut drew = Ok(0);
        let recorded = encoded::record(|e| {
            let Ok(block) = p.fill(e, arena, |b| {
                b.f32(at.sky_band, f.sky_band);
                b.mat4(at.inv_vp, &f.inv_vp);
                b.vec3(at.eye, f.eye);
                b.vec4(at.vfog, f.vfog);
                if f.vfog[0] != 0.0 {
                    b.mat4(at.vfog_vp, &f.vfog_vp);
                }
                b.vec2(at.glow_uv, f.glow_uv);
                for (l, v) in at.lut.iter().zip(f.lut) {
                    b.vec4(*l, v);
                }
            }) else {
                drew = Err(Skip::NoPipeline);
                return;
            };
            // push constants are command-buffer state the render pass the draw opens does not reset
            push_tail(e, &f.push);
            let roles = f.images.roles();
            let t = Inputs {
                roles: &roles,
                stand_in: f.images.stand_in,
                fallback: f.images.linear,
                engine: (!f.engine.buffer.is_null()).then_some(BufferBinding { slot: ENGINE_SLOT, ..f.engine }),
                impulses: (!f.impulses.is_null()).then_some(BufferBinding { slot: IMPULSES_SLOT, buffer: f.impulses, offset: 0, bytes: 0 }),
                ..Inputs::default()
            };
            let rect = Rect { x: f.rect[0], y: f.rect[1], w: f.rect[2], h: f.rect[3] };
            drew = p.draw(dev, e, f.into, f.fmt, Blend::None, load, rect, block, &t);
        });
        let Some(bytes) = recorded else {
            out.status = status::FAILED;
            return;
        };
        match drew {
            Ok(binds) => out.binds = binds,
            Err(why) => {
                out.skipped = why.code();
                // the device said it builds this one again
                if why != Skip::NotYet && !self.skip_said {
                    self.skip_said = true;
                    let what = match why {
                        Skip::NoEngine => "it reads the engine block, which the frame could not stage",
                        _ => "its pipeline or its uniform block was refused",
                    };
                    global_always(&format!("PostChainVk: the resolve NOT DRAWN -- {what}"));
                }
            }
        }
        out.bytes = bytes as i32;
    }
}

pub static RESOLVE: SpinMutex<ResolveState> = SpinMutex::new(ResolveState::fresh(0));

#[cfg(test)]
mod tests;
