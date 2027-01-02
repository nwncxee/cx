//! What a shading dispatch binds each of its declarations to. The declarations are walked once, for every program
//! ([`crate::colour::declared`]); a dispatch reads some of them otherwise than a draw does: the G-buffer, the shadow and
//! light records and the baked volume go by their slot or their name ([`kind`]), the light tables are its own whatever
//! the view, and what is left is bound as a draw would.
//!
//! **Tolerance.** A block on a slot no dispatch knows is the zero buffer; an image that is not there this frame falls
//! back to what a draw reads by that name, then to the stand-in of its type.

use alloc::vec::Vec;

use bytemuck::{Pod, Zeroable};
use cx_core::graphics::vk::glsl::GLSL_LOOSE_BINDING;
use cx_vk::types::{BufferBinding, BufferId, ImageBinding, ImageId, SamplerId};

use crate::colour::plan::{FrameBinds, Names, Own, PlanEntry, SetScratch, class, own_sampled, sampled_of, ssbo, ubo, usable};
use crate::frame::dispatch::SetIn;

/// What an entry of a dispatch's plan is, within its class.
pub mod kind {
    /// A uniform block, by its slot.
    pub mod uniform {
        pub const ZERO: u8 = 0;
        pub const LOOSE: u8 = 1;
        pub const PASS: u8 = 2;
        /// The pass's own block, `CxDeferred`.
        pub const DEFERRED: u8 = 3;
        pub const IMPULSES: u8 = 4;
        pub const PROBE_SH: u8 = 5;
    }
    /// A storage block, by its slot.
    pub mod storage {
        pub const ZERO: u8 = 0;
        pub const DRAW: u8 = 1;
        pub const DRAW_IDX: u8 = 2;
        pub const LIGHTS: u8 = 3;
        /// The counters the walk adds to.
        pub const STATS: u8 = 4;
        pub const CLUSTER_COUNT: u8 = 5;
        pub const CLUSTER_IDX: u8 = 6;
        pub const MOVERS: u8 = 7;
        pub const CHART: u8 = 8;
    }
    /// A sampler: the blended foliage's and the mover occlusion by name, the G-buffer and the records by slot.
    pub mod sampled {
        /// As a draw reads it.
        pub const COLOUR: u8 = 0;
        pub const MOVER_OCC: u8 = 1;
        pub const GBUF0: u8 = 2;
        pub const GBUF1: u8 = 3;
        pub const GBUF2: u8 = 4;
        pub const GBUF_DEPTH: u8 = 5;
        pub const SHADOW_VIS: u8 = 6;
        pub const SHADOW_KEY: u8 = 7;
        pub const VF_HIST: u8 = 8;
        pub const LIGHT_VOL: u8 = 9;
        pub const FOL_ALBEDO: u8 = 10;
        pub const FOL_NORMAL: u8 = 11;
        pub const GBUF3: u8 = 12;
    }
    /// A storage image: the first target, or the second on any slot but 0.
    pub mod image {
        pub const FIRST: u8 = 0;
        pub const SECOND: u8 = 1;
    }
}

/// What every dispatch of a frame may read (C# mirror `RustAlloyDispatchFrame`, 1224 bytes).
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct DispatchFrame {
    /// The frame's by a draw's kinds. The light tables here are the dispatch's: as they stand, whatever the view.
    pub binds: FrameBinds,
    /// `CxDeferred` and the counters.
    pub deferred: BufferId,
    pub stats: BufferId,
    /// The G-buffer.
    pub g0: ImageId,
    pub g1: ImageId,
    pub g2: ImageId,
    /// The samplers a dispatch names itself: nearest, and linear on the edge.
    pub raw: SamplerId,
    pub linear: SamplerId,
    /// The G-buffer's last target, null on a frame whose surfaces all keep their draw's layers.
    pub g3: ImageId,
}

/// What one dispatch reads and writes of its own (C# mirror `RustAlloyDispatchImages`, 40 bytes); a null one is not there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct DispatchImages {
    /// The storage images.
    pub first: ImageId,
    pub second: ImageId,
    /// The fog's last volume.
    pub hist: ImageId,
    /// The scene's depth.
    pub depth: ImageId,
    pub shadow_vis: ImageId,
    pub shadow_key: ImageId,
    pub mover_occ: ImageId,
    pub light_vol: ImageId,
    pub fol_albedo: ImageId,
    pub fol_normal: ImageId,
}

fn uniform_at(binding: u32) -> u8 {
    match binding {
        GLSL_LOOSE_BINDING => kind::uniform::LOOSE,
        0 => kind::uniform::PASS,
        1 => kind::uniform::PROBE_SH,
        3 => kind::uniform::DEFERRED,
        5 => kind::uniform::IMPULSES,
        _ => kind::uniform::ZERO,
    }
}

fn storage_at(binding: u32) -> u8 {
    match binding {
        0 => kind::storage::DRAW,
        1 => kind::storage::DRAW_IDX,
        8 => kind::storage::LIGHTS,
        9 => kind::storage::CLUSTER_COUNT,
        10 => kind::storage::CLUSTER_IDX,
        11 => kind::storage::MOVERS,
        13 => kind::storage::CHART,
        14 => kind::storage::STATS,
        _ => kind::storage::ZERO,
    }
}

fn sampled_at(binding: u32, name: &str) -> u8 {
    match (name, binding) {
        ("uMoverOcc", _) => kind::sampled::MOVER_OCC,
        ("uFolAlbedo", _) => kind::sampled::FOL_ALBEDO,
        ("uFolNormal", _) => kind::sampled::FOL_NORMAL,
        ("uGb3", _) => kind::sampled::GBUF3,
        (_, 3) => kind::sampled::GBUF0,
        (_, 4) => kind::sampled::GBUF1,
        (_, 5) => kind::sampled::GBUF2,
        (_, 7) => kind::sampled::GBUF_DEPTH,
        (_, 8) => kind::sampled::SHADOW_VIS,
        (_, 9) => kind::sampled::SHADOW_KEY,
        ("uLightVol", 28) => kind::sampled::LIGHT_VOL,
        ("uVfHist", _) => kind::sampled::VF_HIST,
        _ => kind::sampled::COLOUR,
    }
}

/// A dispatch's plan: the program's, with what each entry is to a dispatch beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DispatchPlan {
    plan: Vec<PlanEntry>,
    kinds: Vec<u8>,
}

impl DispatchPlan {
    /// The plan of a stage whose declarations were walked into `plan`; `name` answers an entry's name, asked of samplers
    /// alone. `None` for entries no set holds. Cold: once per stage.
    pub fn of<'n>(plan: &[PlanEntry], name: impl Fn(usize) -> &'n str) -> Option<Self> {
        usable(plan).then(|| Self {
            plan: plan.into(),
            kinds: plan
                .iter()
                .enumerate()
                .map(|(i, e)| match e.class {
                    class::UBO => uniform_at(e.binding),
                    class::SSBO => storage_at(e.binding),
                    class::STORAGE_IMAGE => u8::from(e.binding != 0),
                    _ => sampled_at(e.binding, name(i)),
                })
                .collect(),
        })
    }

    /// The program's own plan, which an effect's dispatch is bound by ([`crate::frame::dispatch::DispatchState::effect`]).
    pub fn entries(&self) -> &[PlanEntry] {
        &self.plan
    }

    /// The [`kind`] of each entry, in the plan's order.
    pub fn kinds(&self) -> &[u8] {
        &self.kinds
    }

    /// Set 0 into `out`: `loose` is the stage's own block, `pass` the pass block where one was staged. Hot: allocates
    /// nothing.
    pub fn resolve(&self, s: &SetIn<'_>, loose: BufferBinding, pass: Option<BufferBinding>, out: &mut SetScratch) {
        out.clear();
        let own = Own { sampled: s.named, names: Some(Names { units: &[], frame: s.now }), ..Own::default() };
        for (e, &k) in self.plan.iter().zip(&self.kinds) {
            match e.class {
                class::UBO => out.uniform(uniform(e, k, s.frame, loose, pass)),
                class::SSBO => out.storage(storage(e, k, s.frame)),
                class::STORAGE_IMAGE => {
                    let image = if k == kind::image::FIRST { s.images.first } else { s.images.second };
                    out.image(ImageBinding { slot: e.binding, image, ..ImageBinding::default() });
                }
                _ => {
                    let b = image(e.binding, k, s).or_else(|| own_sampled(e, &own)).unwrap_or_else(|| sampled_of(e, &s.frame.binds));
                    out.sampled(b);
                }
            }
        }
    }
}

fn uniform(e: &PlanEntry, k: u8, f: &DispatchFrame, loose: BufferBinding, pass: Option<BufferBinding>) -> BufferBinding {
    let t = &f.binds;
    let there = |b: BufferBinding| (!b.buffer.is_null()).then_some(b);
    let b = match k {
        kind::uniform::LOOSE => Some(loose),
        kind::uniform::PASS => pass,
        kind::uniform::DEFERRED => Some(BufferBinding { buffer: f.deferred, ..BufferBinding::default() }),
        kind::uniform::IMPULSES => there(t.ubo[ubo::IMPULSES as usize]),
        kind::uniform::PROBE_SH => there(t.ubo[ubo::PROBE_SH as usize]),
        _ => None,
    };
    let zero = BufferBinding { buffer: t.ubo[ubo::ZERO as usize].buffer, ..BufferBinding::default() };
    BufferBinding { slot: e.binding, ..b.unwrap_or(zero) }
}

fn storage(e: &PlanEntry, k: u8, f: &DispatchFrame) -> BufferBinding {
    let of = |k: u8| f.binds.ssbo[k as usize].buffer;
    let buffer = match k {
        kind::storage::DRAW => of(ssbo::DRAW),
        kind::storage::DRAW_IDX => of(ssbo::DRAW_IDX),
        kind::storage::LIGHTS => of(ssbo::LIGHTS),
        kind::storage::STATS => f.stats,
        kind::storage::CLUSTER_COUNT => of(ssbo::CLUSTER_COUNT),
        kind::storage::CLUSTER_IDX => of(ssbo::CLUSTER_IDX),
        kind::storage::MOVERS => of(ssbo::MOVERS),
        kind::storage::CHART => of(ssbo::CHART),
        _ => BufferId::NULL,
    };
    let buffer = if buffer.is_null() { of(ssbo::ZERO) } else { buffer };
    BufferBinding { slot: e.binding, buffer, ..BufferBinding::default() }
}

/// A sampler's image when it is one of the dispatch's own and there. The G-buffer and the records are fetched, not
/// filtered: they carry no sampler.
fn image(slot: u32, k: u8, s: &SetIn<'_>) -> Option<ImageBinding> {
    let (f, i) = (s.frame, s.images);
    let plain = SamplerId::default();
    let (image, sampler) = match k {
        kind::sampled::MOVER_OCC => (i.mover_occ, f.raw),
        kind::sampled::GBUF0 => (f.g0, plain),
        kind::sampled::GBUF1 => (f.g1, plain),
        kind::sampled::GBUF2 => (f.g2, plain),
        kind::sampled::GBUF3 => (f.g3, plain),
        kind::sampled::GBUF_DEPTH => (i.depth, plain),
        kind::sampled::SHADOW_VIS => (i.shadow_vis, plain),
        kind::sampled::SHADOW_KEY => (i.shadow_key, plain),
        kind::sampled::VF_HIST => (i.hist, f.linear),
        kind::sampled::LIGHT_VOL => (i.light_vol, f.linear),
        kind::sampled::FOL_ALBEDO => (i.fol_albedo, f.raw),
        kind::sampled::FOL_NORMAL => (i.fol_normal, f.raw),
        _ => return None,
    };
    (!image.is_null()).then_some(ImageBinding { slot, image, sampler, mip: 0 })
}

#[cfg(test)]
mod tests;
