//! The fluid effects on Vulkan (C# `AlloyRenderer.VkFluidWater.cs`): the splash and drip particles, drawn indirect
//! over the scene colour after the water from the strips the particle stage counts, and the underwater lens, one
//! fullscreen triangle over the scene colour late in the frame. Each is its own render pass at its own point of the
//! frame; one call records one of them.
//!
//! The shim keeps the particle stage and its buffers, the fluid block, the water snapshot both steps read, builds the
//! two colour programs ([`crate::colour`]) and writes their loose blocks into the arena. This file owns the two
//! pipeline states, resolves the bind set and records the pass. The decisions are
//! `cx_core::alloy::pass::fluid_fx`'s.

use bytemuck::{Pod, Zeroable};
pub use cx_core::alloy::pass::fluid_fx::{STEP_LATE, STEP_LENS, STEP_MOVES, STEP_SPLASH};
use cx_core::alloy::pass::fluid_fx::{LENS_VERTS, SPLASH_DRAWS, depth_tested, draws, known, loads_colour, masks, moves, strips};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::types::{
    AttachmentBlend, AttachmentFormats, BlendFactor, BlendOp, BufferBinding, BufferId, ColorAttachment, ColorMask, CompareOp, CullMode,
    DepthAttachment, DepthState, Format, ImageId, LoadOp, RasterState, Rect, StoreOp, Topology, VertexLayoutId,
};

use crate::colour::{Ahead, Arena, ColourState, Draw, FrameBinds, Own, PipeState, ProgHandle, Recorder, SetScratch, plan};
use crate::device::PassDevice;
use crate::{encoded, status};

#[cfg(test)]
mod tests;

/// One step's terms (C# mirror `RustAlloyFluidFxFrame`, 96 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct FluidFxFrame {
    /// The scene colour (`Rgba16F`; the velocity, `Rg16F`, for `STEP_MOVES`), the reactive mask (`R8`) and, for the splash and
    /// the velocity, the scene depth (`D32F`).
    pub color: ImageId,
    pub react: ImageId,
    pub depth: ImageId,
    pub w: i32,
    pub h: i32,
    /// The window depth the scene depth was cleared to (`WorldDepth.Clear`).
    pub depth_clear: f32,
    /// The step's colour program; 0 for none.
    pub prog: ProgHandle,
    /// The splash's particle records and command buffer, on the bindings the stage reads them at.
    pub storage: [BufferBinding; 2],
    /// The splash's indirect commands, at the head of its command buffer.
    pub commands: BufferId,
    /// The step's loose block in the arena (the shim staged it): offset and length; a negative offset is none staged.
    pub loose_at: i32,
    pub loose_len: i32,
    /// `cx_core::alloy::pass::fluid_fx`'s `STEP_SPLASH`, `STEP_LENS`, `STEP_LATE` or `STEP_MOVES`.
    pub step: u8,
    /// The splash's depth test (`WorldDepth.NearerOrEqual`), a [`cx_vk::types::CompareOp`].
    pub compare: u8,
    /// Whether the stage writes the reactive mask (`fragReact`).
    pub writes_react: u8,
    /// Make the step's pipeline and record nothing: 1 now, under the loading hold, [`WARM_AHEAD`] on a worker.
    pub warm: u8,
}

/// [`FluidFxFrame::warm`]: a worker builds it while the game goes on.
pub const WARM_AHEAD: u8 = 2;

/// What a record answers (C# mirror `RustAlloyFluidFxOut`, 12 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct FluidFxOut {
    /// [`status::RECORDED`]; [`status::IDLE`] when the step sits out (an empty frame, no program or block, a
    /// pipeline the device refused, a frame block its plan reads missing) or after a prewarm; [`status::FAILED`] for
    /// an unknown step or a refused recording.
    pub status: u8,
    pub _pad: [u8; 3],
    /// Draws recorded: 1 when the pass opened.
    pub drawn: i32,
    /// The bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
}

/// What the pass said on one device.
pub struct FluidFxState {
    /// [`PassDevice::key`] of the device; 0 = none.
    key: usize,
    /// The steps said LIVE (a bit per step; once per device and shader reload).
    live: u8,
}

impl FluidFxState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, live: 0 }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// A shader reload: the pipelines are the colour programs' (dropped with them); the next drawing record says LIVE
    /// again.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key == dev.key() {
            self.live = 0;
        }
    }

    /// One step into the shared encoder: the arena range staged for the call, then one render pass holding the step's
    /// draw -- the splash's strips drawn indirect over the scene colour, the mask and the scene depth, or the lens's
    /// triangle over the scene colour and the mask.
    pub fn record(
        &mut self,
        colours: &mut ColourState,
        dev: &impl PassDevice,
        f: &FluidFxFrame,
        binds: &FrameBinds,
        arena: &mut Arena<'_>,
        out: &mut FluidFxOut,
    ) {
        self.adopt(dev.key());
        *out = FluidFxOut::default();
        if !known(f.step) {
            out.status = status::FAILED;
            return;
        }
        out.status = status::IDLE;
        let what = match f.step {
            STEP_SPLASH => "fluid splash",
            STEP_LATE => "fluid splash after the upscale",
            STEP_MOVES => "spill velocity",
            _ => "fluid underwater",
        };
        if f.warm != 0 {
            if f.prog != 0 {
                if f.warm == WARM_AHEAD {
                    let _ = colours.pipeline_ahead(dev, f.prog, &state(f), what);
                } else {
                    let _ = colours.pipeline(dev, f.prog, &state(f), what);
                }
            }
            return;
        }
        if !draws(f.step, f.w, f.h, f.prog, f.loose_at) {
            return;
        }
        // the game does not stand still for a splash: it shows once a worker has built what draws it
        if (f.step == STEP_LATE || moves(f.step)) && colours.pipeline_ahead(dev, f.prog, &state(f), what) != Ahead::Made {
            return;
        }
        let Some(pipe) = colours.pipeline(dev, f.prog, &state(f), what) else { return };
        let colours = &*colours;
        let Some(p) = colours.prog(dev, f.prog) else { return };
        if plan::check(p.plan(), binds).is_err() {
            return;
        }
        let loose = BufferBinding { slot: 0, buffer: arena.buffer(), offset: i64::from(f.loose_at), bytes: i64::from(f.loose_len.max(0)) };
        let splash = strips(f.step);
        let n = if splash { f.storage.len() } else { 0 };
        let own = Own { storage: &f.storage[..n], ..Own::default() };
        let mut set = SetScratch::default();
        if plan::resolve(p.plan(), binds, Some(loose), &own, &mut set).is_err() {
            return;
        }
        let bytes = encoded::record(|e| {
            arena.upload(e);
            let load = if loads_colour(f.step) { LoadOp::Load } else { LoadOp::DontCare };
            let colors = [
                ColorAttachment { image: f.color, load: load as u8, store: StoreOp::Store as u8, ..ColorAttachment::default() },
                ColorAttachment { image: f.react, load: LoadOp::Load as u8, store: StoreOp::Store as u8, ..ColorAttachment::default() },
            ];
            let depth = depth_tested(f.step).then(|| DepthAttachment {
                image: f.depth,
                load: LoadOp::Load as u8,
                store: StoreOp::Store as u8,
                depth: f.depth_clear,
                ..DepthAttachment::default()
            });
            let mut r = Recorder::open(e, &colors[..if masks(f.step) { 2 } else { 1 }], depth, Rect { x: 0, y: 0, w: f.w, h: f.h }, (0.0, 1.0));
            r.pipeline(pipe);
            r.bind(&set);
            r.draw(if splash {
                Draw::PlainIndirect { commands: f.commands, offset: 0, max_draws: SPLASH_DRAWS }
            } else {
                Draw::Plain { verts: LENS_VERTS, insts: 1, first_vert: 0, first_inst: 0 }
            });
            r.close();
        });
        match bytes {
            None => {
                global_always(&alloc::format!(
                    "AlloyRenderer: the Vulkan {what} pass's recording was refused (logged above) -- none this frame"
                ));
                out.status = status::FAILED;
            }
            Some(n) => {
                out.status = status::RECORDED;
                out.bytes = n as i32;
                out.drawn = 1;
                if self.live & f.step == 0 {
                    self.live |= f.step;
                    global_always(&alloc::format!("AlloyRenderer: the Vulkan {what} pass is LIVE (Rust)"));
                }
            }
        }
    }
}

const fn blend(src_rgb: BlendFactor, dst_rgb: BlendFactor, src_a: BlendFactor, dst_a: BlendFactor) -> AttachmentBlend {
    AttachmentBlend {
        enable: 1,
        src_rgb: src_rgb as u8,
        dst_rgb: dst_rgb as u8,
        src_a: src_a as u8,
        dst_a: dst_a as u8,
        op: BlendOp::Add as u8,
        masked: 0,
    }
}

/// A step's state (C# `VkFluidSplashEnsure`'s and `VkFluidUnderwaterEnsure`'s): the splash's strips depth tested
/// and not written, premultiplied over the scene; the lens's triangle untested and unblended, over targets with no
/// depth. The velocity is written with its depth, unblended. The others blend the mask coverage over coverage when the stage writes it (C# `ReactiveBlend`), and mask it
/// whole when it does not.
pub fn state(f: &FluidFxFrame) -> PipeState {
    let (splash, depth) = (strips(f.step), depth_tested(f.step));
    let mut b = [AttachmentBlend::default(); cx_vk::types::MAX_COLORS];
    if splash && !moves(f.step) {
        b[0] = blend(BlendFactor::One, BlendFactor::OneMinusSrcAlpha, BlendFactor::One, BlendFactor::OneMinusSrcAlpha);
    }
    b[1] = if !masks(f.step) {
        AttachmentBlend::default()
    } else if f.writes_react != 0 {
        blend(BlendFactor::One, BlendFactor::OneMinusSrcColor, BlendFactor::One, BlendFactor::OneMinusSrcColor)
    } else {
        AttachmentBlend {
            src_rgb: BlendFactor::One as u8,
            src_a: BlendFactor::One as u8,
            masked: ColorMask::all().bits(),
            ..AttachmentBlend::default()
        }
    };
    let mut targets = AttachmentFormats { color_count: if masks(f.step) { 2 } else { 1 }, samples: 1, ..AttachmentFormats::default() };
    targets.colors[0] = if moves(f.step) { Format::Rg16F } else { Format::Rgba16F } as u8;
    if masks(f.step) {
        targets.colors[1] = Format::R8 as u8;
    }
    if depth {
        targets.depth = Format::D32F as u8;
    }
    PipeState {
        layout: VertexLayoutId::NULL,
        topo: if splash { Topology::TriangleStrip } else { Topology::Triangles } as u8,
        raster: RasterState { cull: CullMode::None as u8, ..RasterState::default() },
        depth: DepthState { test: u8::from(depth), write: u8::from(moves(f.step)), compare: if depth { f.compare } else { CompareOp::LessEqual as u8 } },
        blend: b,
        targets,
        alpha_to_coverage: 0,
        prewarmed: 0,
    }
}

/// The lifetime owner. Lock order: after [`crate::colour::COLOUR`], before [`crate::encoded`].
pub static FLUID_FX: SpinMutex<FluidFxState> = SpinMutex::new(FluidFxState::fresh(0));
