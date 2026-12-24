//! The post stack's stages on Vulkan (C# `PostStack.Vk.cs`'s stage loop and `SmaaStage.Vk.cs`): gamma, toon,
//! sharpen, vibrance and the two fused, the taa stage's copy-out, the aa stage's blend, and SMAA's edge and weight
//! passes ahead of it. Each stage is content-overridable, so it is a reflected program (`crate::reflect`) in a slot
//! the C# side picks: it reads the override, checks it against the stack's display-space contract, compiles it and
//! hands it over, then hands in each draw's terms ([`StageFrame`]) and splices what this pass records. The hosted
//! chain (`fbpost`, [`hosted`]) is one more slot whose draw also takes the engine's feature terms, the camera and,
//! built from a native stage, that stage's frame terms and its own images ([`StackState::record_with`]).

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::types::{BufferBinding, BufferId, ImageId, LoadOp, Rect};

use crate::device::{Made, PassDevice};
use crate::post::{PostImages, role_of};
use crate::reflect::{Blend, ENGINE_SLOT, IMPULSES_SLOT, Inputs, Loc, Reflected, SKIP_STANDS, Skip, Slot, Source, UniformArena};
use crate::resolve::ResolveOut;
use crate::{encoded, status};

mod hosted;
pub use hosted::{HostTerms, Hosted};
use hosted::HostLocs;

/// [`StackState::host_slot`] with no hosted program's names resolved.
const NO_HOST: u8 = 0xFF;

/// The slots the C# side fills: its stages by place, the fused sharpen and vibrance, then SMAA's edge and weight
/// passes by preset.
pub const SLOTS: usize = 16;
/// The hosted chain's stage (`fbpost`).
pub const SLOT_HOSTED: u8 = 4;
/// Sharpen and vibrance in one, past the stages' own slots.
pub const SLOT_FUSED: u8 = 7;
/// SMAA's edge and weight passes, one slot a preset.
pub const SLOT_SMAA_EDGE: u8 = 8;
pub const SLOT_SMAA_WEIGHT: u8 = 12;

/// [`StageFrame::terms`]: which of the stage-specific terms the draw writes.
pub mod terms {
    /// `uDepthLin` and `uSharpAa`: the sharpen stage, alone or fused.
    pub const SHARPEN: u8 = 1;
    /// `uProj`, `uBands`, `uInk`, `uEdge`, `uDepthThresh`, `uColorThresh`, `uHardness`.
    pub const TOON: u8 = 2;
    /// `uWxOn` and the grade the precipitation takes (`uMode`, `uKnee`, `uExposure`, `uAcesMix`).
    pub const WX: u8 = 4;
    /// `uRt`: SMAA's (1/w, 1/h, w, h).
    pub const RT: u8 = 8;
}

/// The names [`StageFrame::param`] goes to, by [`StageFrame::param_at`] (0: none).
const PARAMS: [&str; 3] = ["uGamma", "uVibrance", "uSharp"];

/// One stage draw (C# mirror `RustAlloyStageFrame`, 304 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct StageFrame {
    /// `uProj`: the frame's projection, raw engine bytes.
    pub proj: [f32; 16],
    /// The engine block staged this frame; a null buffer for none (a program that reads it then sits out).
    pub engine: BufferBinding,
    pub mode: i32,
    pub knee: f32,
    pub exposure: f32,
    pub aces_mix: f32,
    /// `uRt`.
    pub rt: [f32; 4],
    /// The toon terms: bands, ink, edge, depth threshold, colour threshold, hardness.
    pub toon: [f32; 6],
    pub depth_lin: [f32; 2],
    /// `uDither`: one LSB of the target where this stage writes the frame's last image, else 0.
    pub dither: f32,
    /// The stage's one float, into `PARAMS[param_at - 1]`.
    pub param: f32,
    pub sharp_aa: f32,
    pub wx_on: i32,
    /// The frame's number: the uniform arena starts over on a new one.
    pub seq: u32,
    /// Where in `into` the draw goes: x, y, w, h.
    pub rect: [i32; 4],
    pub images: PostImages,
    /// The frame's `CxImpulses` block; null for none.
    pub impulses: BufferId,
    pub into: ImageId,
    pub slot: u8,
    /// `into`'s [`cx_vk::types::Format`].
    pub fmt: u8,
    /// `into`'s [`LoadOp`].
    pub load: u8,
    pub last_try: u8,
    pub param_at: u8,
    /// A [`terms`] mask.
    pub terms: u8,
    pub _pad: [u8; 6],
}

/// [`StackState::ready`]: the program reads the engine block, so the frame must stage it.
pub const READS_ENGINE: u8 = 4;

#[derive(Clone, Copy)]
struct Locs {
    dither: Loc,
    params: [Loc; 3],
    depth_lin: Loc,
    sharp_aa: Loc,
    proj: Loc,
    toon: [Loc; 6],
    wx_on: Loc,
    grade: [Loc; 4],
    rt: Loc,
}

impl Locs {
    const NONE: Self = Self {
        dither: Loc::NONE,
        params: [Loc::NONE; 3],
        depth_lin: Loc::NONE,
        sharp_aa: Loc::NONE,
        proj: Loc::NONE,
        toon: [Loc::NONE; 6],
        wx_on: Loc::NONE,
        grade: [Loc::NONE; 4],
        rt: Loc::NONE,
    };

    fn of(p: &Reflected) -> Self {
        Self {
            dither: p.loc("uDither"),
            params: PARAMS.map(|n| p.loc(n)),
            depth_lin: p.loc("uDepthLin"),
            sharp_aa: p.loc("uSharpAa"),
            proj: p.loc("uProj"),
            toon: ["uBands", "uInk", "uEdge", "uDepthThresh", "uColorThresh", "uHardness"].map(|n| p.loc(n)),
            wx_on: p.loc("uWxOn"),
            grade: ["uMode", "uKnee", "uExposure", "uAcesMix"].map(|n| p.loc(n)),
            rt: p.loc("uRt"),
        }
    }
}

/// The stages on one device.
pub struct StackState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    progs: [Slot; SLOTS],
    at: [Locs; SLOTS],
    arena: UniformArena,
    /// A skipped draw was said, a bit per slot.
    skip_said: u16,
    /// The slot [`StackState::host`] was resolved on, or [`NO_HOST`].
    host_slot: u8,
    host: HostLocs,
}

impl StackState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: [const { Slot::Wanted }; SLOTS],
            at: [Locs::NONE; SLOTS],
            arena: UniformArena::new(),
            skip_said: 0,
            host_slot: NO_HOST,
            host: HostLocs::NONE,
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

    /// Loads one stage from the shim's reflected text: 0 or the refusal code.
    pub fn load_reflected(&mut self, dev: &impl PassDevice, slot: u8, src: &Source<'_>, last: bool) -> u8 {
        self.adopt(dev.key());
        let i = slot as usize;
        if i >= SLOTS {
            return status::BAD_SLOT;
        }
        let code = self.progs[i].load(dev, src, role_of, last);
        self.at[i] = self.progs[i].get().map_or(Locs::NONE, |p| Locs::of(p));
        self.skip_said &= !(1 << slot);
        if self.host_slot == slot {
            self.host_slot = NO_HOST;
        }
        code
    }

    /// Does the program in `slot` declare the loose member `name`? False for a slot without a program. Cold: the shim
    /// asks once per load (the taa stage's `uWxOn`, whether it composites the precipitation at all).
    pub fn declares(&mut self, key: usize, slot: u8, name: &str) -> bool {
        if self.key != key {
            return false;
        }
        self.progs.get_mut(slot as usize).and_then(Slot::get).is_some_and(|p| p.loc(name) != Loc::NONE)
    }

    /// Can the stage in `slot` draw into one `fmt` target now? 0, or the [`crate::reflect`] `SKIP_*` code its draw would
    /// answer, plus [`READS_ENGINE`]. A slot never loaded is ready: its draw asks for the program. The shim asks before
    /// it picks the stage that draws to the screen, since a stage that sits out there leaves the frame no way to it.
    pub fn ready(&mut self, dev: &impl PassDevice, slot: u8, fmt: u8) -> u8 {
        if self.key != dev.key() || fmt == 0 {
            return 0;
        }
        match self.progs.get_mut(slot as usize) {
            Some(Slot::Ready(p)) => {
                let code = p.pipe(dev, fmt, Blend::None).map_or_else(Skip::code, |_| 0);
                code | if p.reads_engine() { READS_ENGINE } else { 0 }
            }
            Some(s) if s.is_wanted() => 0,
            _ => SKIP_STANDS,
        }
    }

    /// A shader reload or a new module: every stage is wanted again. The arena stays.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.at = [Locs::NONE; SLOTS];
        self.host_slot = NO_HOST;
    }

    /// Records one stage draw into the shared encoder. [`status::NEED_PROGRAMS`] (`need` 1) when its slot was never
    /// loaded; [`status::FAILED`] when it was refused, the arena was, or the frame is malformed; `skipped` when the
    /// draw sat out (its pipeline or its block refused).
    pub fn record(&mut self, dev: &impl PassDevice, f: &StageFrame, out: &mut ResolveOut) {
        self.record_with(dev, f, None, out);
    }

    /// [`StackState::record`], and for the hosted chain's stage its terms and images too. Its block's names are
    /// resolved on its first draw after a load. A program that reads the engine block when the frame staged none sits
    /// out (`skipped`).
    pub fn record_with(&mut self, dev: &impl PassDevice, f: &StageFrame, host: Option<Hosted<'_>>, out: &mut ResolveOut) {
        *out = ResolveOut::default();
        self.adopt(dev.key());
        let i = f.slot as usize;
        let Some(load) = LoadOp::from_u8(f.load) else {
            out.status = status::FAILED;
            return;
        };
        if i >= SLOTS || f.into.is_null() || f.fmt == 0 || f.rect[2] <= 0 || f.rect[3] <= 0 || f.param_at as usize > PARAMS.len() {
            out.status = status::FAILED;
            return;
        }
        if self.progs[i].is_wanted() {
            out.status = status::NEED_PROGRAMS;
            out.need = 1;
            return;
        }
        match self.arena.ensure(dev, "vk post stack blocks", f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                global_always("PostStack: the stages' uniform block was REFUSED (logged above) -- the stages sit out");
                out.status = status::FAILED;
                return;
            }
        }
        let Slot::Ready(p) = &mut self.progs[i] else {
            // refused for good: said when it was
            out.status = status::FAILED;
            return;
        };
        if host.is_some() && self.host_slot != f.slot {
            self.host = HostLocs::of(p);
            self.host_slot = f.slot;
        }
        self.arena.begin(f.seq);
        let (arena, at, hl) = (&mut self.arena, self.at[i], &self.host);
        let mut drew = Ok(0);
        let recorded = encoded::record(|e| {
            let Ok(block) = p.fill(e, arena, |b| {
                b.f32(at.dither, f.dither);
                if f.param_at != 0 {
                    b.f32(at.params[f.param_at as usize - 1], f.param);
                }
                if f.terms & terms::SHARPEN != 0 {
                    b.vec2(at.depth_lin, f.depth_lin);
                    b.f32(at.sharp_aa, f.sharp_aa);
                }
                if f.terms & terms::TOON != 0 {
                    b.mat4(at.proj, &f.proj);
                    for (l, v) in at.toon.iter().zip(f.toon) {
                        b.f32(*l, v);
                    }
                }
                if f.terms & terms::WX != 0 {
                    b.i32(at.wx_on, f.wx_on);
                    b.i32(at.grade[0], f.mode);
                    b.f32(at.grade[1], f.knee);
                    b.f32(at.grade[2], f.exposure);
                    b.f32(at.grade[3], f.aces_mix);
                }
                if f.terms & terms::RT != 0 {
                    b.vec4(at.rt, f.rt);
                }
                if let Some(h) = host {
                    hl.write(b, h.terms);
                }
            }) else {
                drew = Err(Skip::NoPipeline);
                return;
            };
            let roles = f.images.roles();
            let mut t = Inputs {
                roles: &roles,
                stand_in: f.images.stand_in,
                fallback: f.images.linear,
                engine: (!f.engine.buffer.is_null()).then_some(BufferBinding { slot: ENGINE_SLOT, ..f.engine }),
                impulses: (!f.impulses.is_null()).then_some(BufferBinding { slot: IMPULSES_SLOT, buffer: f.impulses, offset: 0, bytes: 0 }),
                ..Inputs::default()
            };
            if let Some(h) = host {
                t.own = h.own;
                t.storage_images = h.storage_images;
            }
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
                if why != Skip::NotYet && self.skip_said & (1 << f.slot) == 0 {
                    self.skip_said |= 1 << f.slot;
                    global_always(&match why {
                        Skip::NoEngine => format!(
                            "PostStack: the stage in slot {} NOT DRAWN -- it reads the engine block, which the frame could not stage",
                            f.slot
                        ),
                        _ => format!("PostStack: the stage in slot {} NOT DRAWN -- its pipeline or its uniform block was refused", f.slot),
                    });
                }
            }
        }
        out.bytes = bytes as i32;
    }
}

pub static STACK: SpinMutex<StackState> = SpinMutex::new(StackState::fresh(0));

#[cfg(test)]
mod tests;
