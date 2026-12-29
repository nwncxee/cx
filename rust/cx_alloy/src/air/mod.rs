//! The air pass on Vulkan (C# `AlloyRenderer.VkAir.cs`): the ground dust marched at a quarter of the frame and lifted
//! onto the scene colour, then the wind ribbons and the air particles over it, in one render pass over the scene
//! colour, the reactive mask and the scene depth.
//!
//! The C# side keeps the field (`GroundMist`) and its upload, the records the ribbons and particles pack, the dust
//! images, the noise volume and the deferred block, compiles the march and hands its SPIR-V to
//! [`AirState::load_program`], builds the lift's and the draws' colour programs ([`crate::colour`]), writes every
//! block's terms ([`crate::frame::effect`]) and has the march's set resolved with its block. One call a frame hands that
//! over; this file owns the march's pipeline and the lift's and draws' pipeline states, resolves their bind sets and
//! records. The decisions are `cx_core::alloy::pass::air`'s.

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::air::{GROUP, STEP_DUST, STEP_PARTS, STEP_RIBBONS, reads, steps};
use cx_core::alloy::pass::light_grid::groups;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::{
    Access, AttachmentBlend, AttachmentFormats, BlendFactor, BlendOp, BufferBinding, ColorAttachment, ColorMask, CullMode,
    DepthAttachment, DepthState, Format, ImageId, LoadOp, PipelineId, RasterState, Rect, StoreOp, Topology, VertexLayoutId,
};

use crate::colour::{Arena, ColourState, Draw, FrameBinds, Own, PipeState, ProgHandle, Recorder, SetScratch, plan};
use crate::device::{PassDevice, Program, ProgramKind};
use crate::{encoded, status};

#[cfg(test)]
mod tests;

/// The march's program slot (`cxrs_prog_load`).
pub const SLOT_DUST: u8 = 0;

/// One list of instances drawn from a storage buffer (C# mirror `RustAlloyAirDraw`, 56 bytes): the wind ribbons or
/// the air particles.
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct AirDraw {
    /// Its colour program ([`crate::colour`]); 0 for none.
    pub prog: ProgHandle,
    /// The records, on the binding the stage reads them at.
    pub storage: BufferBinding,
    /// Its loose block in the arena (the shim staged it): offset and length; a negative offset is none staged.
    pub loose_at: i32,
    pub loose_len: i32,
    /// Vertices per instance (a strip) and instances; none when either is not positive.
    pub verts: i32,
    pub insts: i32,
    /// Whether the stage writes the reactive mask (`fragReact`).
    pub react: u8,
    pub _pad: [u8; 7],
}

/// The pass's frame (C# mirror `RustAlloyAirFrame`, 176 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct AirFrame {
    /// The scene colour (`Rgba16F`), the reactive mask (`R8`) and the scene depth (`D32F`), all loaded and kept.
    pub color: ImageId,
    pub react: ImageId,
    pub depth: ImageId,
    pub w: i32,
    pub h: i32,
    /// The march's images' size; 0 is no march this frame.
    pub dust_w: i32,
    pub dust_h: i32,
    /// The march's colour and depth, and the scene depth: handed over for sampling before the render pass after a
    /// march, the scene depth only when it was not copied out (`depth_copied`; the copy hands itself over).
    pub reads: [ImageId; 3],
    pub _pad0: u32,
    /// The window depth the scene depth was cleared to (`WorldDepth.Clear`).
    pub depth_clear: f32,
    /// The lift's colour program.
    pub up_prog: ProgHandle,
    pub ribbons: AirDraw,
    pub parts: AirDraw,
    /// The draws' depth test (`WorldDepth.NearerOrEqual`), a [`cx_vk::types::CompareOp`].
    pub compare: u8,
    /// Whether the lift writes the reactive mask.
    pub up_react: u8,
    pub depth_copied: u8,
    pub _pad: [u8; 5],
}

/// What a record answers (C# mirror `RustAlloyAirOut`, 12 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct AirOut {
    /// [`status::RECORDED`]; [`status::IDLE`] with nothing to record; [`status::NEED_PROGRAMS`]: the march is
    /// not loaded (load it, nothing was recorded); [`status::FAILED`]: the device refused the recording.
    pub status: u8,
    /// The march and its lift were recorded.
    pub dust: u8,
    pub _pad: [u8; 2],
    /// Draws in the render pass, the lift's among them: the pass opened when it is not 0.
    pub drawn: i32,
    /// The bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
}

/// The march's set, resolved, and what the lift binds of its own: the march's block and images, the scene depth.
#[derive(Clone, Copy, Debug)]
pub struct DustSets<'a> {
    pub march: Bindings<'a>,
    pub lift: Own<'a>,
}

/// The march's pipeline on one device.
pub struct AirState {
    /// [`PassDevice::key`] of the device the pipeline lives on; 0 = none.
    key: usize,
    prog: Program,
    /// Said LIVE (once per device and shader reload).
    live: bool,
}

impl AirState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, prog: Program::Wanted, live: false }
    }

    /// A different device: the pipeline held belongs to the old one; start over without destroying it.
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

    /// Loads the march from the shim's SPIR-V; a refusal leaves it unloaded for the shim's next text (the shim says
    /// a final one).
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], _last: bool) -> u8 {
        self.adopt(dev.key());
        if slot != SLOT_DUST {
            return status::BAD_SLOT;
        }
        let code = crate::device::load_program(dev, &mut self.prog, ProgramKind::Compute, a, b, "vk air dust");
        if code != 0 {
            self.prog = Program::Wanted;
        }
        code
    }

    /// Drops the march's pipeline (a shader reload); the next drawing record says LIVE again.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.prog.drop_on(dev);
        self.live = false;
    }

    /// The frame's air into the shared encoder: the arena range staged for the call, the march (`dust`: its
    /// bindings and the lift's; `None` is no dust this frame), then one render pass holding the lift, the ribbons
    /// and the particles. A list whose pipeline is being built or was refused, or whose blocks were not staged, sits
    /// out; so does the dust without the lift's.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        colours: &mut ColourState,
        dev: &impl PassDevice,
        f: &AirFrame,
        dust: Option<&DustSets<'_>>,
        binds: &FrameBinds,
        arena: &mut Arena<'_>,
        out: &mut AirOut,
    ) {
        self.adopt(dev.key());
        *out = AirOut::default();
        let dust = dust.filter(|_| f.dust_w > 0 && f.dust_h > 0);
        let march = match dust {
            Some(_) => match self.prog.id() {
                Some(p) => Some(p),
                None => {
                    out.status = status::NEED_PROGRAMS;
                    return;
                }
            },
            None => None,
        };
        let lift = march.and_then(|_| colours.try_pipeline(dev, f.up_prog, &lift_state(f), "air dust up").ok());
        let dust = dust.zip(march).zip(lift).map(|((s, m), l)| (s, m, l));
        let ribbons = ready(colours, dev, f, &f.ribbons, binds, arena);
        let parts = ready(colours, dev, f, &f.parts, binds, arena);
        let each = |r: &Option<_>, d: &AirDraw| if r.is_some() { d.insts } else { 0 };
        let st = steps(dust.is_some(), each(&ribbons, &f.ribbons), each(&parts, &f.parts));
        if st == 0 {
            out.status = status::IDLE;
            return;
        }
        let n_reads = reads(st & STEP_DUST != 0, f.depth_copied != 0) as usize;
        let colours = &*colours;
        let mut set = SetScratch::default();
        let mut drawn = 0i32;
        let bytes = encoded::record(|e| {
            arena.upload(e);
            if let Some((s, m, _)) = dust {
                e.begin_label("air dust");
                e.set_pipeline(m);
                e.bind_set(0, &s.march);
                e.dispatch(groups(f.dust_w, GROUP), groups(f.dust_h, GROUP), 1);
                e.end_label();
            }
            e.begin_label("air gfx");
            e.read_images(&f.reads[..n_reads], Access::SampledRead);
            let colors = [attach(f.color), attach(f.react)];
            let depth = DepthAttachment {
                image: f.depth,
                load: LoadOp::Load as u8,
                store: StoreOp::Store as u8,
                depth: f.depth_clear,
                ..DepthAttachment::default()
            };
            let mut r = Recorder::open(e, &colors, Some(depth), Rect { x: 0, y: 0, w: f.w, h: f.h }, (0.0, 1.0));
            if let Some((s, _, l)) = dust {
                if let Some(p) = colours.prog(dev, f.up_prog)
                    && plan::resolve(p.plan(), binds, None, &s.lift, &mut set).is_ok()
                {
                    r.pipeline(l);
                    r.bind(&set);
                    r.draw(Draw::Plain { verts: 3, insts: 1, first_vert: 0, first_inst: 0 });
                    drawn += 1;
                }
            }
            for (step, d, ready) in [(STEP_RIBBONS, &f.ribbons, ribbons), (STEP_PARTS, &f.parts, parts)] {
                let Some((pipe, loose)) = ready.filter(|_| st & step != 0) else { continue };
                let Some(p) = colours.prog(dev, d.prog) else { continue };
                let own = Own { storage: core::slice::from_ref(&d.storage), ..Own::default() };
                if plan::resolve(p.plan(), binds, Some(loose), &own, &mut set).is_err() {
                    continue;
                }
                r.pipeline(pipe);
                r.bind(&set);
                r.draw(Draw::Plain { verts: d.verts, insts: d.insts, first_vert: 0, first_inst: 0 });
                drawn += 1;
            }
            r.close();
            e.end_label();
        });
        out.status = match bytes {
            None => {
                global_always("AlloyRenderer: the Vulkan air pass's recording was refused (logged above) -- no air this frame");
                drawn = 0;
                status::FAILED
            }
            Some(n) => {
                out.bytes = n as i32;
                status::RECORDED
            }
        };
        out.drawn = drawn;
        out.dust = u8::from(dust.is_some() && out.status == status::RECORDED);
        if drawn > 0 && !self.live {
            self.live = true;
            global_always(&alloc::format!(
                "AlloyRenderer: the Vulkan air pass is LIVE (Rust) -- dust {}, {} ribbons, {} particles",
                if out.dust != 0 { "on" } else { "off" },
                each(&ribbons, &f.ribbons),
                each(&parts, &f.parts),
            ));
        }
    }
}

/// `d`'s pipeline and loose block, or `None` when it sits out: nothing to draw, no block staged, a program
/// Rust does not hold, a pipeline being built or refused, or a frame block its plan reads missing.
fn ready(
    colours: &mut ColourState,
    dev: &impl PassDevice,
    f: &AirFrame,
    d: &AirDraw,
    binds: &FrameBinds,
    arena: &Arena<'_>,
) -> Option<(PipelineId, BufferBinding)> {
    if d.verts <= 0 || d.insts <= 0 || d.loose_at < 0 || d.prog == 0 {
        return None;
    }
    let pipe = colours.try_pipeline(dev, d.prog, &draw_state(f, d.react != 0), "air").ok()?;
    plan::check(colours.prog(dev, d.prog)?.plan(), binds).ok()?;
    let loose = BufferBinding { slot: 0, buffer: arena.buffer(), offset: i64::from(d.loose_at), bytes: i64::from(d.loose_len.max(0)) };
    Some((pipe, loose))
}

fn attach(image: ImageId) -> ColorAttachment {
    ColorAttachment { image, load: LoadOp::Load as u8, store: StoreOp::Store as u8, ..ColorAttachment::default() }
}

/// The scene colour, the mask and the scene depth.
fn targets() -> AttachmentFormats {
    let mut t = AttachmentFormats { color_count: 2, depth: Format::D32F as u8, samples: 1, ..AttachmentFormats::default() };
    t.colors[0] = Format::Rgba16F as u8;
    t.colors[1] = Format::R8 as u8;
    t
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

/// The mask's blend (C# `ReactiveBlend`): coverage over coverage for a stage that writes it, every channel masked
/// for one that does not.
fn react_blend(react: bool) -> AttachmentBlend {
    if react {
        blend(BlendFactor::One, BlendFactor::OneMinusSrcColor, BlendFactor::One, BlendFactor::OneMinusSrcColor)
    } else {
        AttachmentBlend {
            enable: 0,
            src_rgb: BlendFactor::One as u8,
            dst_rgb: BlendFactor::Zero as u8,
            src_a: BlendFactor::One as u8,
            dst_a: BlendFactor::Zero as u8,
            op: BlendOp::Add as u8,
            masked: ColorMask::all().bits(),
        }
    }
}

/// The lift's state: a fullscreen triangle, untested, the dust's colour added under its transmittance and the
/// scene's alpha kept.
pub fn lift_state(f: &AirFrame) -> PipeState {
    let mut b = [AttachmentBlend::default(); cx_vk::types::MAX_COLORS];
    b[0] = blend(BlendFactor::One, BlendFactor::SrcAlpha, BlendFactor::Zero, BlendFactor::One);
    b[1] = react_blend(f.up_react != 0);
    PipeState {
        layout: VertexLayoutId::NULL,
        topo: Topology::Triangles as u8,
        raster: RasterState { cull: CullMode::None as u8, ..RasterState::default() },
        depth: DepthState::default(),
        blend: b,
        targets: targets(),
        alpha_to_coverage: 0,
        prewarmed: 0,
    }
}

/// A list's state: strips pulled from the records, depth tested and not written, premultiplied over the scene.
pub fn draw_state(f: &AirFrame, react: bool) -> PipeState {
    let mut b = [AttachmentBlend::default(); cx_vk::types::MAX_COLORS];
    b[0] = blend(BlendFactor::One, BlendFactor::OneMinusSrcAlpha, BlendFactor::One, BlendFactor::OneMinusSrcAlpha);
    b[1] = react_blend(react);
    PipeState {
        layout: VertexLayoutId::NULL,
        topo: Topology::TriangleStrip as u8,
        raster: RasterState { cull: CullMode::None as u8, ..RasterState::default() },
        depth: DepthState { test: 1, write: 0, compare: f.compare },
        blend: b,
        targets: targets(),
        alpha_to_coverage: 0,
        prewarmed: 0,
    }
}

/// The lifetime owner. Lock order: after [`crate::colour::COLOUR`], before [`crate::encoded`].
pub static AIR: SpinMutex<AirState> = SpinMutex::new(AirState::fresh(0));
