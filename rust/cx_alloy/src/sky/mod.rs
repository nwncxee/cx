//! The sky dome (C# `AlloyRenderer.VkSky.cs`): the staged sky draws in their own render pass over the scene colour,
//! the window-depth range collapsed onto the clear depth, so a dome parked at the camera survives only where
//! nothing wrote depth. Or one face of a probe capture: a layer of the probe's colour over its depth. The CX sky engine
//! has no dome: it covers the view with one triangle of its own ([`SkyDome::cover`]), under the same depth test.
//!
//! The shim keeps what it still owns per dome (see [`crate::colour`]): which program draws it (the stock dome, or a
//! hosted content stage it translated), the program's loose block filled with the dome's terms, the dome's own
//! images (engine units, a hosted stage's), and the frame's resources. One call hands every dome over; the pass
//! makes the pipelines, stages the blocks, resolves each bind set and records the pass.

use alloc::vec::Vec;

use bytemuck::{Pod, Zeroable};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_host::services::alloy::load_builds;
use cx_vk::types::{
    AttachmentBlend, AttachmentFormats, BlendFactor, BufferBinding, BufferId, ColorAttachment, CullMode, DepthAttachment,
    DepthState, DrawIndexedCmd, Format, ImageBinding, ImageId, IndexBufferCmd, IndexType, LoadOp, PipelineId, RasterState,
    Rect, StoreOp, Topology, VertexLayoutId,
};

use crate::colour::{
    self, Ahead, Arena, ColourState, Draw, FrameBinds, Names, Own, PipeState, ProgHandle, Recorder, SetScratch, plan,
};
use crate::device::PassDevice;
use crate::{encoded, status};

#[cfg(test)]
mod tests;

/// The pass's frame inputs (C# mirror `RustAlloySkyPassFrame`, 32 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct SkyFrame {
    /// The colour target (`Rgba16F`) and its layer: the scene colour at 0, or a probe face.
    pub color: ImageId,
    pub layer: i32,
    /// The depth (`D32F`) the domes test against, written by nothing here.
    pub depth: ImageId,
    pub viewport_w: i32,
    pub viewport_h: i32,
    /// The mesh arena's 16-bit index buffer.
    pub index: BufferId,
    /// The window depth the range collapses onto (`WorldDepth.Clear`).
    pub depth_clear: f32,
    /// The depth test that keeps a dome only where nothing was drawn (`WorldDepth.NearerOrEqual`), a
    /// [`cx_vk::types::CompareOp`].
    pub compare: u8,
    /// Whether anything after reads the depth (a [`StoreOp`]).
    pub depth_store: u8,
    /// A probe face: its alpha (the capture's distance) is kept, which the dome leaves at the clear.
    pub probe: u8,
    /// Nobody sees this frame: a dome whose pipeline is not made sits it out while a worker makes it.
    pub ahead: u8,
}

/// One staged dome (C# mirror `RustAlloySkyDome`, 104 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct SkyDome {
    /// Its program (`VkProg.Rust`); 0 when the shim has none for it (a hosted stage that did not build).
    pub prog: ProgHandle,
    /// The arena format's vertex layout and buffer; null when the format is not on Vulkan, and for a cover.
    pub layout: VertexLayoutId,
    pub vertices: BufferId,
    /// The engine's blend-mode indices (clamped to 7).
    pub src: u8,
    pub dst: u8,
    /// 1: no mesh, one triangle over the whole view, which its program makes from the vertex's number (the sky engine's).
    /// The layout, the vertices and the draw below are then unread.
    pub cover: u8,
    pub _pad: u8,
    /// Its draw-table slot, which the push carries.
    pub draw_base: i32,
    pub count: i32,
    pub first_index: i32,
    pub base_vertex: i32,
    /// Its loose block in the call's blocks, and its own images in the call's lists.
    pub block_at: i32,
    pub block_len: i32,
    pub own_at: i32,
    pub own_n: i32,
    pub images_at: i32,
    pub images_n: i32,
    /// The engine's names of its textures: the diffuse, then units 1 to 10; 0 for none.
    pub tex: [i32; UNITS],
}

/// The texture units a dome's material may name.
const UNITS: usize = 11;

/// What a record answers (C# mirror `RustAlloySkyPassOut`, 16 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct SkyOut {
    pub status: u8,
    pub _pad: [u8; 3],
    pub drawn: i32,
    /// Domes this call that did not draw: no program, a format not on Vulkan, a pipeline refused or still being built, a full
    /// arena, a block the frame could not stage.
    pub sat_out: i32,
    /// The bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
}

/// Everything one call hands over besides the frame and the arena.
#[derive(Clone, Copy, Debug)]
pub struct SkyInputs<'a> {
    pub domes: &'a [SkyDome],
    /// The domes' loose blocks, back to back.
    pub blocks: &'a [u8],
    pub sampled: &'a [ImageBinding],
    pub images: &'a [ImageBinding],
    pub binds: &'a FrameBinds,
}

/// A dome that will draw.
#[derive(Clone, Copy, Debug)]
struct Ready {
    dome: usize,
    pipe: PipelineId,
    loose: Option<BufferBinding>,
}

/// The per-batch push the colour programs read (C# `VkBatchPush`): the draw slot and no alpha cut.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct BatchPush {
    draw_base: i32,
    alpha_cut: f32,
    rest: [u32; 6],
}

/// The sky's lifetime owner. Its pipelines belong to its programs ([`colour::COLOUR`]).
pub struct SkyState {
    key: usize,
    /// Said LIVE (once per device and shader reload).
    live: bool,
    /// Domes that sat out since the device came up, named in the LIVE line.
    sat_out: u64,
    /// The domes of the record under way, kept for its capacity.
    ready: Vec<Ready>,
}

impl SkyState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, live: false, sat_out: 0, ready: Vec::new() }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            let ready = core::mem::take(&mut self.ready);
            *self = Self::fresh(key);
            self.ready = ready;
        }
    }

    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// A shader reload: the shim frees the sky's programs (and so their pipelines); the next draw says LIVE again.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        self.adopt(dev.key());
        self.live = false;
    }

    /// Records every dome that can draw into the shared encoder: the arena range staged for the call, then one
    /// render pass. `IDLE` when nothing was recorded, `FAILED` when the device refused the recording.
    pub fn record(
        &mut self,
        colours: &mut ColourState,
        dev: &impl PassDevice,
        f: &SkyFrame,
        input: &SkyInputs<'_>,
        arena: &mut Arena<'_>,
        out: &mut SkyOut,
    ) {
        self.adopt(dev.key());
        *out = SkyOut::default();
        self.ready.clear();
        let mut sat_out = 0i32;
        let has_index = !f.index.is_null();
        for (i, d) in input.domes.iter().enumerate() {
            match ready(colours, dev, f, input, d, has_index, arena) {
                Some((pipe, loose)) => self.ready.push(Ready { dome: i, pipe, loose }),
                None => sat_out += 1,
            }
        }
        let ready = &self.ready;
        let colours = &*colours;
        let frame = dev.frame();
        let mut set = SetScratch::default();
        let mut drawn = 0i32;
        let bytes = encoded::record(|e| {
            arena.upload(e);
            if ready.is_empty() {
                return;
            }
            let colors = [ColorAttachment {
                image: f.color,
                layer: f.layer,
                load: LoadOp::Load as u8,
                store: StoreOp::Store as u8,
                ..ColorAttachment::default()
            }];
            let depth = DepthAttachment {
                image: f.depth,
                load: LoadOp::Load as u8,
                store: f.depth_store,
                depth: f.depth_clear,
                ..DepthAttachment::default()
            };
            let viewport = Rect { x: 0, y: 0, w: f.viewport_w, h: f.viewport_h };
            let mut r = Recorder::open(e, &colors, Some(depth), viewport, (f.depth_clear, f.depth_clear));
            r.index_buffer(IndexBufferCmd { buffer: f.index, index_type: IndexType::U16 as u8, ..IndexBufferCmd::default() });
            for rd in ready {
                let d = &input.domes[rd.dome];
                let Some(p) = colours.prog(dev, d.prog) else { continue };
                let own = Own {
                    sampled: slice(input.sampled, d.own_at, d.own_n),
                    images: slice(input.images, d.images_at, d.images_n),
                    names: Some(Names { units: &d.tex, frame }),
                    ..Own::default()
                };
                if plan::resolve(p.plan(), input.binds, rd.loose, &own, &mut set).is_err() {
                    continue;
                }
                r.pipeline(rd.pipe);
                if d.cover == 0 {
                    r.vertex_buffer(d.vertices, 0);
                }
                r.bind(&set);
                let push = BatchPush { draw_base: d.draw_base, alpha_cut: -1.0, rest: [0; 6] };
                r.push(0, bytemuck::bytes_of(&push));
                r.draw(if d.cover != 0 {
                    Draw::Plain { verts: 3, insts: 1, first_vert: 0, first_inst: 0 }
                } else {
                    Draw::Indexed(DrawIndexedCmd {
                        indices: d.count,
                        insts: 1,
                        first_index: d.first_index,
                        base_vertex: d.base_vertex,
                        first_inst: 0,
                    })
                });
                drawn += 1;
            }
            r.close();
        });
        let sat = sat_out + self.ready.len() as i32 - drawn;
        self.sat_out += sat as u64;
        out.sat_out = sat;
        out.status = match bytes {
            None => {
                global_always("AlloyRenderer: the Vulkan sky's recording was refused (logged above) -- the sky is NOT DRAWN");
                out.drawn = 0;
                status::FAILED
            }
            Some(0) => status::IDLE,
            Some(n) => {
                out.bytes = n as i32;
                out.drawn = drawn;
                status::RECORDED
            }
        };
        if drawn > 0 && out.status == status::RECORDED && !self.live {
            self.live = true;
            let said = if self.sat_out > 0 { alloc::format!(", {} sat out", self.sat_out) } else { alloc::string::String::new() };
            global_always(&alloc::format!(
                "AlloyRenderer: the Vulkan sky is LIVE (Rust) -- {drawn} of {} staged domes drawn{said}",
                input.domes.len()
            ));
        }
    }
}

/// `dome`'s pipeline and staged block, or `None` when it sits out.
fn ready(
    colours: &mut ColourState,
    dev: &impl PassDevice,
    f: &SkyFrame,
    input: &SkyInputs<'_>,
    d: &SkyDome,
    has_index: bool,
    arena: &mut Arena<'_>,
) -> Option<(PipelineId, Option<BufferBinding>)> {
    if d.cover == 0 && (!has_index || d.vertices.is_null() || d.layout.is_null() || d.count <= 0) {
        return None;
    }
    let st = pipe_state(f, d);
    if f.ahead != 0 && colours.pipeline_ahead(dev, d.prog, &st, LABEL) == Ahead::Building {
        load_builds::waits(format_args!("a pipeline of the sky's"));
        return None;
    }
    let pipe = colours.pipeline(dev, d.prog, &st, LABEL)?;
    plan::check(colours.prog(dev, d.prog)?.plan(), input.binds).ok()?;
    let block = slice(input.blocks, d.block_at, d.block_len);
    let loose = if block.is_empty() { None } else { Some(arena.stage(block)?) };
    Some((pipe, loose))
}

/// What the device's log calls the sky's pipelines, after their program.
const LABEL: &str = "sky";

/// Has a worker make the pipelines `d` will draw with, on the frame and on a probe's face, so that the frame it first draws in
/// waits for neither. `compare` as [`SkyFrame::compare`]. [`Ahead::Refused`] when the frame's own is; a face whose own is
/// refused goes without.
pub fn ahead(colours: &mut ColourState, dev: &impl PassDevice, d: &SkyDome, compare: u8) -> Ahead {
    let [frame, face] = [0, 1].map(|probe| {
        let f = SkyFrame { compare, probe, ..SkyFrame::default() };
        colours.pipeline_ahead(dev, d.prog, &pipe_state(&f, d), LABEL)
    });
    if frame == Ahead::Made && face == Ahead::Building { face } else { frame }
}

/// The pipeline state a dome draws with: blended over the scene by its material's modes, depth tested and not
/// written, back faces culled, and depth clamped (without it a composed sky matrix clips the dome into a hole at
/// the horizon). A cover has no layout and no back: a mirrored view turns its one triangle round.
pub fn pipe_state(f: &SkyFrame, d: &SkyDome) -> PipeState {
    let (src, dst) = (colour::engine_factor(d.src.min(7)), colour::engine_factor(d.dst.min(7)));
    let mut blend = [AttachmentBlend::default(); cx_vk::types::MAX_COLORS];
    blend[0] = if f.probe != 0 {
        AttachmentBlend { enable: 1, src_rgb: src, dst_rgb: dst, src_a: BlendFactor::Zero as u8, dst_a: BlendFactor::One as u8, ..AttachmentBlend::default() }
    } else {
        AttachmentBlend { enable: 1, src_rgb: src, dst_rgb: dst, src_a: src, dst_a: dst, ..AttachmentBlend::default() }
    };
    let mut targets = AttachmentFormats { color_count: 1, depth: Format::D32F as u8, samples: 1, ..AttachmentFormats::default() };
    targets.colors[0] = Format::Rgba16F as u8;
    let (layout, cull) = if d.cover != 0 { (VertexLayoutId::NULL, CullMode::None) } else { (d.layout, CullMode::Back) };
    PipeState {
        layout,
        topo: Topology::Triangles as u8,
        raster: RasterState { cull: cull as u8, depth_clamp: 1, ..RasterState::default() },
        depth: DepthState { test: 1, write: 0, compare: f.compare },
        blend,
        targets,
        alpha_to_coverage: 0,
        prewarmed: 0,
    }
}

/// `items[at..at + n]`, empty when that is not inside.
fn slice<T>(items: &[T], at: i32, n: i32) -> &[T] {
    match (usize::try_from(at), usize::try_from(n)) {
        (Ok(a), Ok(n)) => a.checked_add(n).and_then(|e| items.get(a..e)).unwrap_or(&[]),
        _ => &[],
    }
}

/// The lifetime owner. Lock order: [`colour::COLOUR`], this, then [`crate::encoded`].
pub static SKY: SpinMutex<SkyState> = SpinMutex::new(SkyState::fresh(0));
