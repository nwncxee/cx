//! The post chain's own full-screen programs on Vulkan, the ones content cannot override (C# `PostStack.Vk.cs`):
//! TAA's accumulator, FSR's sky coverage, the bare-sky fog, the DoF-blurred sky coverage, a movie's frame, the alpha frame
//! generation starts from and the depth held still for a stage after FSR. Each is built
//! from its embedded text (`cx_fullscreen_v` over its fragment stage) by `crate::programs::slots`, asked for once per device
//! and shader reload; the C# side hands in each draw's terms ([`AuxFrame`]) and splices what this pass records.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::types::{ImageId, LoadOp, Rect};

use crate::device::{Made, PassDevice};
use crate::post::{PostImages, role_of};
use crate::reflect::{Blend, Inputs, Loc, Reflected, SKIP_STANDS, Skip, Slot, Source, UniformArena};
use crate::resolve::ResolveOut;
use crate::{encoded, status};

/// TAA's accumulator (`cx_taa_f`): this frame against the reprojected, clipped history.
pub const SLOT_TAA: u8 = 0;
/// The sky coverage under FSR (`cx_skycov_f`).
pub const SLOT_COVER: u8 = 1;
/// The volumetric fog laid on bare sky ahead of the blended passes (`cx_skyfog_f`); it blends onto its target.
pub const SLOT_SKY_FOG: u8 = 2;
/// The sky coverage blurred by depth of field (`cx_dofsky_f`).
pub const SLOT_DOF_SKY: u8 = 3;
/// A movie's frame on its plate (`cx_movie_vk_f`).
pub const SLOT_MOVIE: u8 = 4;
/// The finished world's alpha set to 1, its colour kept (`cx_opaque_f`).
pub const SLOT_OPAQUE: u8 = 5;
/// The world depth held still under FSR's jitter, for a stage that reads it after (`cx_steadydepth_f`).
pub const SLOT_STEADY_DEPTH: u8 = 6;
const SLOTS: usize = 7;

/// One draw's terms (C# mirror `RustAlloyPostAuxFrame`, 272 bytes). A program writes the ones it declares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct AuxFrame {
    /// `uVFogVp`; read only where `vfog.x` is not 0.
    pub vfog_vp: [f32; 16],
    /// `uVFog`: the fog volume's mode (0 none), depth, near and the inverse of its log spacing.
    pub vfog: [f32; 4],
    /// `uFocus`: the near and far focus planes, then the depth range.
    pub focus: [f32; 4],
    /// `uCoc`: the circle-of-confusion scale, its limit in pixels, 1 where the sky input is a coverage, 0.
    pub coc: [f32; 4],
    /// `uRenderSize` and `uSize`: the size the draw's inputs were rendered at.
    pub size: [f32; 2],
    /// `uJitterPx` (in pixels) and `uJitterUv` (in uv): this frame's projection jitter.
    pub jitter: [f32; 2],
    /// `uDepthLin`: the terms that turn stored depth into view distance.
    pub depth_lin: [f32; 2],
    /// `uBlend`: the share this frame takes of the history; 1 starts it over.
    pub blend: f32,
    /// `uUpsample`: 1 where the history is larger than this frame.
    pub upsample: i32,
    /// The frame's number: the uniform arena starts over on a new one.
    pub seq: u32,
    /// Where in `into` the draw goes: x, y, w, h.
    pub rect: [i32; 4],
    pub images: PostImages,
    pub into: ImageId,
    /// Which program: a `SLOT_*`.
    pub slot: u8,
    /// `into`'s [`cx_vk::types::Format`].
    pub fmt: u8,
    /// `into`'s [`LoadOp`].
    pub load: u8,
    pub last_try: u8,
    pub _pad: [u8; 4],
}

/// Where a program's loose terms sit, resolved once per load; a program declares a few of them.
#[derive(Clone, Copy)]
struct Locs {
    vfog_vp: Loc,
    vfog: Loc,
    focus: Loc,
    coc: Loc,
    render_size: Loc,
    size: Loc,
    jitter_px: Loc,
    jitter_uv: Loc,
    depth_lin: Loc,
    blend: Loc,
    upsample: Loc,
}

impl Locs {
    const NONE: Self = Self {
        vfog_vp: Loc::NONE,
        vfog: Loc::NONE,
        focus: Loc::NONE,
        coc: Loc::NONE,
        render_size: Loc::NONE,
        size: Loc::NONE,
        jitter_px: Loc::NONE,
        jitter_uv: Loc::NONE,
        depth_lin: Loc::NONE,
        blend: Loc::NONE,
        upsample: Loc::NONE,
    };

    fn of(p: &Reflected) -> Self {
        Self {
            vfog_vp: p.loc("uVFogVp"),
            vfog: p.loc("uVFog"),
            focus: p.loc("uFocus"),
            coc: p.loc("uCoc"),
            render_size: p.loc("uRenderSize"),
            size: p.loc("uSize"),
            jitter_px: p.loc("uJitterPx"),
            jitter_uv: p.loc("uJitterUv"),
            depth_lin: p.loc("uDepthLin"),
            blend: p.loc("uBlend"),
            upsample: p.loc("uUpsample"),
        }
    }
}

/// The programs' names, for what is said.
const NAMES: [&str; SLOTS] = ["TAA accumulate", "FSR sky coverage", "bare-sky fog", "DoF sky coverage", "movie frame", "world alpha", "steady depth"];

/// How the program in `slot` meets its target.
fn blend_of(slot: u8) -> Blend {
    match slot {
        SLOT_SKY_FOG => Blend::Fog,
        SLOT_OPAQUE => Blend::Alpha,
        _ => Blend::None,
    }
}

/// The programs on one device.
pub struct AuxState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    progs: [Slot; SLOTS],
    at: [Locs; SLOTS],
    arena: UniformArena,
    /// A skipped draw was said, a bit per slot.
    skip_said: u8,
}

impl AuxState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, progs: [const { Slot::Wanted }; SLOTS], at: [Locs::NONE; SLOTS], arena: UniformArena::new(), skip_said: 0 }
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

    /// Loads one program from the shim's reflected text: 0 or the refusal code.
    pub fn load_reflected(&mut self, dev: &impl PassDevice, slot: u8, src: &Source<'_>, last: bool) -> u8 {
        self.adopt(dev.key());
        let i = slot as usize;
        if i >= SLOTS {
            return status::BAD_SLOT;
        }
        let code = self.progs[i].load(dev, src, role_of, last);
        self.at[i] = self.progs[i].get().map_or(Locs::NONE, |p| Locs::of(p));
        self.skip_said &= !(1 << slot);
        code
    }

    /// A shader reload: every program is wanted again. The arena stays.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.at = [Locs::NONE; SLOTS];
    }

    /// Can the program in `slot` draw into one `fmt` target now? 0, or the [`crate::reflect`] `SKIP_*` code its draw would
    /// answer. A program never loaded is ready: its draw asks for it.
    pub fn ready(&mut self, dev: &impl PassDevice, slot: u8, fmt: u8) -> u8 {
        if self.key != dev.key() {
            return 0;
        }
        match self.progs.get_mut(slot as usize) {
            Some(Slot::Ready(p)) => p.pipe(dev, fmt, blend_of(slot)).map_or_else(Skip::code, |_| 0),
            Some(s) if s.is_wanted() => 0,
            _ => SKIP_STANDS,
        }
    }

    /// Records one draw into the shared encoder. [`status::FAILED`] when its program or the arena was refused for
    /// good, or the frame is malformed; `skipped` when the draw sat out (its pipeline or its block refused).
    pub fn record(&mut self, dev: &impl PassDevice, f: &AuxFrame, out: &mut ResolveOut) {
        *out = ResolveOut::default();
        self.adopt(dev.key());
        let i = f.slot as usize;
        let Some(load) = LoadOp::from_u8(f.load) else {
            out.status = status::FAILED;
            return;
        };
        if i >= SLOTS || f.into.is_null() || f.fmt == 0 || f.rect[2] <= 0 || f.rect[3] <= 0 {
            out.status = status::FAILED;
            return;
        }
        if self.progs[i].is_wanted() {
            out.status = status::NEED_PROGRAMS;
            out.need = 1 << f.slot;
            return;
        }
        match self.arena.ensure(dev, "vk post aux blocks", f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                global_always("PostStack: the post programs' uniform block was REFUSED (logged above) -- TAA, the sky coverage and the sky fog sit out");
                out.status = status::FAILED;
                return;
            }
        }
        let Slot::Ready(p) = &mut self.progs[i] else {
            // refused for good: said when it was
            out.status = status::FAILED;
            return;
        };
        self.arena.begin(f.seq);
        let (arena, at) = (&mut self.arena, self.at[i]);
        let blend = blend_of(f.slot);
        let mut drew = Ok(0);
        let recorded = encoded::record(|e| {
            let Ok(block) = p.fill(e, arena, |b| {
                b.vec4(at.vfog, f.vfog);
                if f.vfog[0] != 0.0 {
                    b.mat4(at.vfog_vp, &f.vfog_vp);
                }
                b.vec4(at.focus, f.focus);
                b.vec4(at.coc, f.coc);
                b.vec2(at.render_size, f.size);
                b.vec2(at.size, f.size);
                b.vec2(at.jitter_px, f.jitter);
                b.vec2(at.jitter_uv, f.jitter);
                b.vec2(at.depth_lin, f.depth_lin);
                b.f32(at.blend, f.blend);
                b.i32(at.upsample, f.upsample);
            }) else {
                drew = Err(Skip::NoPipeline);
                return;
            };
            let roles = f.images.roles();
            let t = Inputs { roles: &roles, stand_in: f.images.stand_in, fallback: f.images.linear, ..Inputs::default() };
            let rect = Rect { x: f.rect[0], y: f.rect[1], w: f.rect[2], h: f.rect[3] };
            drew = p.draw(dev, e, f.into, f.fmt, blend, load, rect, block, &t);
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
                if why != Skip::NotYet && self.skip_said & (1 << f.slot) == 0 {
                    self.skip_said |= 1 << f.slot;
                    global_always(&format!("PostStack: the {} NOT DRAWN -- its pipeline or its uniform block was refused", NAMES[i]));
                }
            }
        }
        out.bytes = bytes as i32;
    }
}

pub static POST_AUX: SpinMutex<AuxState> = SpinMutex::new(AuxState::fresh(0));

#[cfg(test)]
mod tests;
