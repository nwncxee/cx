//! Recording colour draws: the state a run of draws shares set once, each draw's own state only when it changes.
//!
//! A [`Recorder`] wraps the encoder a pass records into. It opens the render pass itself ([`Recorder::open`]) or
//! records into one the shim opened around the spliced bytes ([`Recorder::inside`]); either way it knows nothing
//! of the state before it, so its first pipeline, vertex buffer and push are always recorded.
//!
//! The same recorder serves a depth-only layered target (a caster pass: no colours, the depth at layer -1, one
//! indirect-count draw per group) and a colour target with indexed draws.

use cx_vk::execute::encode::Encoder;
use cx_vk::types::{
    PUSH_CONSTANT_BYTES, BufferId, ColorAttachment, DepthAttachment, DepthState, DrawIndexedCmd, IndexBufferCmd, IndirectCmd, PipelineId,
    RasterState, Rect,
};

use super::plan::SetScratch;

/// One draw: indexed from the bound index buffer, or a run of indexed commands read from a buffer (and, when
/// [`IndirectCmd::count`] is not null, how many of them from another); or, with no index buffer, `verts`
/// vertices of `insts` instances, or a run of such commands read from a buffer (16 bytes each); or, of a mesh program,
/// `groups` task workgroups.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Draw {
    Indexed(DrawIndexedCmd),
    Indirect(IndirectCmd),
    Plain { verts: i32, insts: i32, first_vert: i32, first_inst: i32 },
    PlainIndirect { commands: BufferId, offset: i64, max_draws: i32 },
    Mesh { groups: i32 },
}

/// The encoder of one recording with the draw state it last set (see the module docs).
pub struct Recorder<'e> {
    e: &'e mut Encoder,
    open: bool,
    pipe: PipelineId,
    /// The dynamic depth and raster state set since the pipeline was; `None` is the pipeline's own, which setting
    /// a pipeline restates.
    depth: Option<DepthState>,
    raster: Option<RasterState>,
    vbo: Option<(BufferId, i64)>,
    push: [u8; PUSH_CONSTANT_BYTES],
    /// The pushed range `[at, at + n)` that `push` holds; `n` 0 is none known.
    push_at: usize,
    push_n: usize,
}

impl<'e> Recorder<'e> {
    /// Records into the render pass the shim opens around these bytes.
    pub fn inside(e: &'e mut Encoder) -> Self {
        Self {
            e,
            open: false,
            pipe: PipelineId::NULL,
            depth: None,
            raster: None,
            vbo: None,
            push: [0; PUSH_CONSTANT_BYTES],
            push_at: 0,
            push_n: 0,
        }
    }

    /// Opens a render pass on `colors` and `depth` (layer -1: every layer, for a layered target), with the
    /// viewport and depth range every draw of it shares; [`Self::close`] ends it.
    pub fn open(
        e: &'e mut Encoder,
        colors: &[ColorAttachment],
        depth: Option<DepthAttachment>,
        viewport: Rect,
        depth_range: (f32, f32),
    ) -> Self {
        e.begin_render_pass(colors, depth);
        e.set_viewport(viewport);
        e.set_depth_range(depth_range.0, depth_range.1);
        let mut r = Self::inside(e);
        r.open = true;
        r
    }

    /// Binds the index buffer every following draw reads.
    pub fn index_buffer(&mut self, c: IndexBufferCmd) {
        self.e.bind_index_buffer(c);
    }

    /// Sets the pipeline when it is not the one set. The push constants are restated after a change: they are
    /// laid out per pipeline. So is the dynamic depth and raster state, which the pipeline's own replaces.
    pub fn pipeline(&mut self, p: PipelineId) {
        if p != self.pipe {
            self.e.set_pipeline(p);
            self.pipe = p;
            self.push_n = 0;
            (self.depth, self.raster) = (None, None);
        }
    }

    /// Sets the depth test and write for the following draws, when they differ from what the pipeline's draws have.
    pub fn depth_state(&mut self, d: DepthState) {
        if self.depth != Some(d) {
            self.e.set_depth_state(d);
            self.depth = Some(d);
        }
    }

    /// Sets the depth bias the following draws whose raster enables it take.
    pub fn depth_bias(&mut self, factor: f32, units: f32) {
        self.e.set_depth_bias(factor, units);
    }

    /// Moves the viewport by a part of a pixel, right and up, for the rest of the render pass.
    pub fn viewport_shift(&mut self, x: f32, y: f32) {
        self.e.set_viewport_shift(x, y);
    }

    /// Sets the cull, winding and bias for the following draws, when they differ from what the pipeline's draws have.
    pub fn raster_state(&mut self, r: RasterState) {
        if self.raster != Some(r) {
            self.e.set_raster_state(r);
            self.raster = Some(r);
        }
    }

    /// Clips the following draws to `r` (the render area until a pass sets one).
    pub fn scissor(&mut self, r: Rect) {
        self.e.set_scissor(r);
    }

    pub fn vertex_buffer(&mut self, buffer: BufferId, offset: i64) {
        if self.vbo != Some((buffer, offset)) {
            self.e.bind_vertex_buffer(buffer, offset);
            self.vbo = Some((buffer, offset));
        }
    }

    /// Binds set 0 (the executor skips a set equal to the bound one).
    pub fn bind(&mut self, s: &SetScratch) {
        self.e.bind_set(0, &s.bindings());
    }

    /// Pushes `data` at `offset` unless those exact bytes are what was pushed last at that offset.
    pub fn push(&mut self, offset: i32, data: &[u8]) {
        let at = usize::try_from(offset).unwrap_or(usize::MAX);
        if self.push_n == data.len() && self.push_at == at && self.push[..data.len()] == *data {
            return;
        }
        self.e.push_constants(offset, data);
        if data.len() <= PUSH_CONSTANT_BYTES {
            self.push[..data.len()].copy_from_slice(data);
            (self.push_at, self.push_n) = (at, data.len());
        } else {
            self.push_n = 0;
        }
    }

    pub fn draw(&mut self, d: Draw) {
        match d {
            Draw::Indexed(c) => self.e.draw_indexed(c),
            Draw::Indirect(c) => self.e.draw_indexed_indirect(c),
            Draw::Plain { verts, insts, first_vert, first_inst } => self.e.draw(verts, insts, first_vert, first_inst),
            Draw::PlainIndirect { commands, offset, max_draws } => self.e.draw_indirect(commands, offset, max_draws),
            Draw::Mesh { groups } => self.e.draw_mesh_tasks(groups),
        }
    }

    /// One indexed draw per entry of the three lists, which are as long as each other: index count, first index and
    /// base vertex. Nothing for empty lists.
    pub fn draw_multi(&mut self, counts: &[i32], first_indices: &[i32], base_vertices: &[i32]) {
        self.e.draw_indexed_multi(counts, first_indices, base_vertices);
    }

    /// Ends the render pass [`Self::open`] began; nothing for one the shim opened.
    pub fn close(self) {
        if self.open {
            self.e.end_render_pass();
        }
    }
}
