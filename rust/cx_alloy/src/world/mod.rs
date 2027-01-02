//! The world's geometry on Vulkan: every render pass of the frame that draws the world's batches (C#
//! `AlloyRenderer.VkPasses.cs` and the passes it calls, [`kind`]) -- the depth prepass, the G-buffer pass, the
//! decal layer, the coverage tail, the blended class (its OIT accumulation, its front depth, what sat the pair
//! out and the depth it lays), water, glow, a probe face and the planar mirror; then the mover sweep and the grass
//! (its colour, its sun cascade casts and its velocity). Each is one render pass of indexed batches over the mesh
//! arena, drawn by the shim's colour programs ([`crate::colour`]), or of plain batches (the grass's): non-indexed
//! commands the shim's own buffer holds, with no vertex input.
//!
//! The shim still decides everything per batch, as its issue loop always has: which program, the depth rule, the
//! cut, the blend pair, which batches sit out, and each program's loose block (filled and staged in the frame's
//! arena where the old bind did it). It hands the pass's batches and binds over in one call; the pass makes the
//! pipelines, resolves each bind set, and records the render pass with the state each batch changes, and answers
//! which batches drew.

use alloc::vec::Vec;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::fsr::pixel_jitter;
use cx_core::alloy::renderer_batches::types::CullSrcRecPod;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::types::{
    AttachmentBlend, AttachmentFormats, BlendFactor, BlendOp, BufferBinding, BufferId, ColorAttachment, ColorMask, CullMode,
    DepthAttachment, DepthState, Format, ImageBinding, IndexBufferCmd, IndexType, IndirectCmd, MAX_COLORS, PipelineId,
    RasterState, Rect, Topology, VertexLayoutId,
};

use crate::colour::{self, Ahead, Arena, ColourState, Draw, FrameBinds, Names, Own, PipeState, ProgHandle, Recorder, SetScratch, plan};
use crate::device::PassDevice;
use crate::{encoded, status};

#[cfg(test)]
mod tests;

/// The attachment sets a batch draws into (C# `VkTargets`, by value).
pub mod targets {
    pub const PREPASS: u8 = 0;
    pub const COLOUR: u8 = 1;
    pub const FORWARD: u8 = 2;
    pub const DECAL: u8 = 3;
    pub const MASK: u8 = 4;
    pub const VELOCITY: u8 = 5;
    pub const COLOUR_REFL: u8 = 6;
    pub const PROBE: u8 = 7;
    pub const OIT: u8 = 8;
    pub const FORWARD_DEPTH: u8 = 9;
    pub const COVER: u8 = 10;
    pub const GLOW: u8 = 11;
    pub const OIT_DEPTH: u8 = 12;
    pub const COVER_DEPTH: u8 = 13;
    pub const COLOUR_DRY: u8 = 14;
    pub const COLOUR_REFL_DRY: u8 = 15;
    pub const OIT_FOLIAGE: u8 = 16;
    /// A sun cascade layer's depth: no colour, both faces, the depth clamp a directional view needs (the grass casts).
    pub const CAST: u8 = 17;
    /// The particles' scene layer: the HDR target and the reactive mask (the light shafts draw into it too).
    pub const PARTICLES: u8 = 18;
    /// The additive particles' display-space glow layer and the reactive mask.
    pub const PARTICLES_GLOW: u8 = 19;
    /// The particles' scene layer with no depth attachment: the halos, occluded by a depth copy they sample.
    pub const HALOS: u8 = 20;
    /// The finished screen after the post stack, in the frame's [`WorldFrame::screen`] format, with no depth: the
    /// highlight glow.
    pub const SCREEN: u8 = 21;
    /// The precipitation after the temporal resolve: the display frame alone, with no mask and no depth.
    pub const WEATHER_LATE: u8 = 22;
    /// The storm clouds over the bare sky: the scene colour alone over the scene depth, its alpha kept.
    pub const STORM_SKY: u8 = 23;
    /// The storm's flash scatter and bolts: the scene colour (its alpha kept) and the mask, over the scene depth.
    pub const STORM: u8 = 24;
    /// The waterfalls: [`PARTICLES`]'s layer over the scene depth, alpha-blended over a separate alpha (one over
    /// one minus source alpha).
    pub const FALLS: u8 = 25;
}

/// What a bind's program writes, for the variants that depend on it ([`WorldBind::flags`]).
pub mod flags {
    /// Writes the G-buffer (the deferred lit program, a deferred twin): its G-buffer lanes are written.
    pub const DEFERRED: u8 = 1;
    /// Writes the reflection record: its two lanes are written.
    pub const REFL: u8 = 2;
    /// The stock lit program, which alone writes a probe face's alpha.
    pub const PROBE_ALPHA: u8 = 4;
    /// The OIT foliage writer (`LitOitFoliage`): of [`targets::OIT_FOLIAGE`]'s four lanes it writes the foliage
    /// pair and the revealage, where every other writer writes the accumulation and the revealage.
    pub const OIT_FOLIAGE: u8 = 8;
    /// Writes the reactive mask (declares `fragReact`): the mask lane of [`targets::PARTICLES`] and
    /// [`targets::PARTICLES_GLOW`] takes coverage over coverage, where a program that does not has it masked.
    pub const REACT: u8 = 16;
}

/// How a batch draws with no vertex input ([`WorldBatch::plain`]).
pub mod plain {
    /// Indexed, from the arena's vertices and the draw table or the cull's commands.
    pub const NO: u8 = 0;
    /// Its `len` non-indexed commands (16 bytes each) from [`super::WorldFrame::commands`] at its `start`.
    pub const COMMANDS: u8 = 1;
    /// `len` vertices from vertex `start`, one instance, read by the vertex index alone.
    pub const DIRECT: u8 = 2;
    /// `len` instances from instance `start` (read as the base instance), of `group` vertices each.
    pub const INSTANCED: u8 = 3;
    /// `len` vertices from vertex `start` of the batch's own `vertices` laid out by its `layout`, one instance.
    pub const VERTICES: u8 = 4;
    /// `len` task workgroups of a mesh program.
    pub const MESH: u8 = 5;
}

/// Which of the frame's world passes a record is ([`WorldFrame::kind`]): named in its LIVE line, said once each.
pub mod kind {
    pub const GBUF: u8 = 0;
    pub const PREPASS: u8 = 1;
    pub const DECAL: u8 = 2;
    pub const COVER: u8 = 3;
    pub const OIT_FRONT: u8 = 4;
    pub const OIT: u8 = 5;
    pub const BLENDED: u8 = 6;
    pub const WATER: u8 = 7;
    pub const GLOW: u8 = 8;
    pub const PROBE: u8 = 9;
    pub const MIRROR: u8 = 10;
    pub const MOVER: u8 = 11;
    pub const GRASS: u8 = 12;
    pub const GRASS_CAST: u8 = 13;
    pub const GRASS_MOTION: u8 = 14;
    pub const PARTICLES: u8 = 15;
    pub const PARTICLES_GLOW: u8 = 16;
    pub const PARTICLE_MOTION: u8 = 17;
    pub const BEAMS: u8 = 18;
    pub const HALOS: u8 = 19;
    pub const HIGHLIGHT_GLOW: u8 = 20;
    /// The highlight's outline mask and the glow's occluder mask: the highlighted draws again, biased toward the eye.
    pub const HIGHLIGHT_MASK: u8 = 21;
    pub const WEATHER: u8 = 22;
    pub const WEATHER_LATE: u8 = 23;
    pub const WEATHER_MOTION: u8 = 24;
    pub const STORM_SKY: u8 = 25;
    pub const STORM: u8 = 26;
    /// One past the last.
    pub const COUNT: u8 = 27;
    /// The water planes stamped into a cover layer (`weather.waterroof`), past the run the colour pass numbers.
    pub const WATER_COVER: u8 = 30;
    pub const FLUID_WATER: u8 = 31;
    pub const FLUID_FALLS: u8 = 32;
    /// The water's height, then the ground's and the hulls', from above: what the fluid's obstacle map is made of.
    pub const FLUID_OBSTACLES: u8 = 33;
    /// One layer of glass panes, against the pass's own depth.
    pub const GLASS: u8 = 34;
    /// The colour of the ground from above, for the grass that takes its own from there.
    pub const GROUND_COLOUR: u8 = 35;
    /// The near snow surface's depth, over what the prepass laid.
    pub const SNOW_SHEET: u8 = 36;

    /// Does pass `k` draw the world's own surfaces, which the depth test sets against each other? These draw through the
    /// unjittered camera, the frame's jitter moving their viewport ([`super::WorldFrame::jitter`]): a camera that holds the
    /// jitter rounds every corner anew each frame, and two surfaces of one plane then take turns in front.
    pub const fn surfaces(k: u8) -> bool {
        matches!(
            k,
            GBUF | PREPASS | DECAL | COVER | OIT_FRONT | OIT | BLENDED | WATER | GLOW | MOVER | HIGHLIGHT_MASK | GLASS | SNOW_SHEET
        )
    }

    /// Is pass `k`'s picture kept until what it shows changes? The others are drawn each frame, or, a probe's faces, anew as
    /// the player moves on.
    pub const fn kept(k: u8) -> bool {
        matches!(k, GRASS_CAST | WATER_COVER | FLUID_OBSTACLES | GROUND_COLOUR)
    }

    /// `k`'s name in a LIVE line.
    pub const fn name(k: u8) -> &'static str {
        match k {
            GBUF => "the G-buffer pass",
            PREPASS => "the depth prepass",
            DECAL => "the decal layer",
            COVER => "the coverage tail",
            OIT_FRONT => "the OIT front depth",
            OIT => "the OIT accumulation",
            BLENDED => "the blended pass (hosted, laid depth)",
            WATER => "the water pass",
            GLOW => "the glow layer",
            PROBE => "a probe face",
            MIRROR => "the planar mirror",
            MOVER => "the mover sweep",
            GRASS => "the grass",
            GRASS_CAST => "the grass cascade casts",
            GRASS_MOTION => "the grass velocity",
            PARTICLES => "the particles",
            PARTICLES_GLOW => "the additive particles",
            PARTICLE_MOTION => "the particle velocity",
            BEAMS => "the light shafts",
            HALOS => "the light halos",
            HIGHLIGHT_GLOW => "the highlight glow",
            HIGHLIGHT_MASK => "the highlight mask",
            WEATHER => "the precipitation",
            WEATHER_LATE => "the precipitation after the resolve",
            WEATHER_MOTION => "the precipitation velocity",
            STORM_SKY => "the storm clouds",
            STORM => "the storm flash and bolts",
            WATER_COVER => "the water cover",
            FLUID_WATER => "the fluid water",
            FLUID_FALLS => "the waterfalls",
            FLUID_OBSTACLES => "the fluid's obstacles",
            GLASS => "the glass",
            GROUND_COLOUR => "the ground's colour",
            SNOW_SHEET => "the near snow surface's depth",
            _ => "a world pass",
        }
    }
}

/// The colour pass's lanes (C# `GbufFirst`, `SsrRecFirst`, `ColourTargets`, `PrepassTargets`).
const GBUF_FIRST: usize = 4;
const SSR_REC_FIRST: usize = 2;
const COLOUR_TARGETS: i32 = 8;
const PREPASS_TARGETS: i32 = 2;

/// The pass's frame inputs (C# mirror `RustAlloyWorldFrame`, 368 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct WorldFrame {
    /// The render pass: `n_colors` colour attachments and the scene depth.
    pub colors: [ColorAttachment; MAX_COLORS],
    pub depth: DepthAttachment,
    pub n_colors: i32,
    pub viewport_w: i32,
    pub viewport_h: i32,
    /// The mesh arena's 16-bit index buffer; null and nothing draws.
    pub index: BufferId,
    /// The cull's command and count buffers for this phase, when `indirect`; a command is `cmd_stride` bytes.
    pub commands: BufferId,
    pub counts: BufferId,
    pub cmd_stride: i32,
    /// The pass and engine blocks' sizes, the range a bind's staged copy is bound with.
    pub pass_bytes: i32,
    pub engine_bytes: i32,
    /// The deferred walk's surface record, for a bind that inherits it ([`WorldBind::light_rec`]); a null image
    /// leaves such a bind the stand-in.
    pub light_rec: ImageBinding,
    /// The coverage layer's sample count (for [`targets::COVER`]).
    pub samples: u8,
    /// The reflection record's second lane (a [`Format`]).
    pub ssr_rec_w: u8,
    /// The device clamps depth (for [`targets::COVER_DEPTH`]).
    pub depth_clamp: u8,
    /// Draw each batch from the cull's commands, rather than from the draw table's lists.
    pub indirect: u8,
    /// The depth compare a pipeline is made with (`WorldDepth.NearerOrEqual`); each batch sets its own.
    pub compare: u8,
    /// The pass is the depth prepass (or its retest).
    pub prepass: u8,
    /// Which pass it is ([`kind`]).
    pub kind: u8,
    /// Record into the render pass the shim opened around the bytes (its attachments, viewport and scissor, and
    /// the arena already uploaded), rather than opening one: the coverage tail draws after the shim's seed.
    pub inside: u8,
    /// The viewport's origin in the attachments (the display's, for a pass over the screen).
    pub viewport_x: i32,
    pub viewport_y: i32,
    /// The screen's [`Format`] (for [`targets::SCREEN`]).
    pub screen: u8,
    pub _pad: [u8; 3],
    /// The depth bias a batch whose raster enables it draws under: its slope factor and its constant, set once as
    /// the pass opens; both 0 sets none.
    pub bias: [f32; 2],
    /// The frame's jitter in NDC, which moves the viewport of a pass over the world's surfaces ([`kind::surfaces`]); 0
    /// when the frame has none, or its camera holds it.
    pub jitter: [f32; 2],
    pub _pad2: [u8; 4],
}

/// One program bind: what the shim's issue loop bound when the program or the diffuse changed (C# mirror
/// `RustAlloyWorldBind`, 56 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct WorldBind {
    /// Its program (`VkProg.Rust`).
    pub prog: ProgHandle,
    /// Its loose block, staged in the arena by the shim; `loose_at` -1 is none (the zero buffer).
    pub loose_at: i32,
    pub loose_len: i32,
    /// The pass and engine blocks it reads, staged in the arena; -1 binds the zero buffer.
    pub pass_at: i32,
    pub engine_at: i32,
    /// Its own images in the call's lists.
    pub own_at: i32,
    pub own_n: i32,
    pub images_at: i32,
    pub images_n: i32,
    /// Its own storage buffers in the call's lists (the mover sweep's previous palettes and dangly positions).
    pub storage_at: i32,
    pub storage_n: i32,
    /// Reads the deferred walk's surface record ([`WorldFrame::light_rec`]) rather than the stand-in.
    pub light_rec: u8,
    /// [`flags`]
    pub flags: u8,
    pub _pad: [u8; 2],
    /// The engine's name of its draws' diffuse, for a program that samples it bound; 0 for none.
    pub tex: i32,
}

/// The per-batch push the colour programs read (C# `VkBatchPush`, in the order of the translator's push block).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct WorldPush {
    /// The batch's first draw-table slot; the pass writes it from [`WorldBatch::start`].
    pub draw_base: i32,
    pub alpha_cut: f32,
    pub ssao_on: i32,
    pub ao_direct: f32,
    pub decal: i32,
    pub solid: i32,
    pub oit_gob: i32,
    pub pull: f32,
}

/// One batch: a run of the draw table drawn by one bind under one state (C# mirror `RustAlloyWorldBatch`, 72
/// bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct WorldBatch {
    pub push: WorldPush,
    /// Its bind in the call's binds.
    pub bind: i32,
    /// Its arena format's vertex layout and buffer.
    pub layout: VertexLayoutId,
    pub vertices: BufferId,
    /// Its run of the draw table (and of the cull's commands), and its group (its count's index; an instanced plain
    /// batch's vertices per instance).
    pub start: i32,
    pub len: i32,
    pub group: i32,
    pub depth: DepthState,
    pub raster: RasterState,
    /// [`targets`]
    pub targets: u8,
    /// 0 for none, else `1 + src * 8 + dst` over the engine's blend-mode indices.
    pub blend: u8,
    /// A sorted batch draws all of its commands, with no count.
    pub sorted: u8,
    /// Written by the pass: 1 when it drew.
    pub drawn: u8,
    /// The shim's own (what to undo for a batch that sat out); not read here.
    pub tag: u8,
    /// A plain batch ([`plain`]) reads no index, and no vertices but [`plain::VERTICES`]'s own, and pushes its
    /// `push` as it is: [`plain::COMMANDS`] draws its commands with no count, [`plain::DIRECT`] and
    /// [`plain::VERTICES`] their vertices, [`plain::INSTANCED`] its instances, [`plain::MESH`] its workgroups.
    pub plain: u8,
    /// Its triangles are a strip.
    pub strip: u8,
    pub _pad: [u8; 2],
}

/// What a record answers (C# mirror `RustAlloyWorldOut`, 20 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct WorldOut {
    pub status: u8,
    pub _pad: [u8; 3],
    /// Batches drawn, and the draws they hold.
    pub drawn: i32,
    pub draws: i32,
    /// Batches that did not draw: a program Rust does not hold, a refused pipeline, a bind with a block the frame
    /// lacks, a run outside the lists, no index buffer.
    pub sat_out: i32,
    /// The bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
}

/// Everything one call hands over besides the frame and the arena.
pub struct WorldInputs<'a> {
    pub batches: &'a mut [WorldBatch],
    pub binds: &'a [WorldBind],
    pub sampled: &'a [ImageBinding],
    pub images: &'a [ImageBinding],
    pub storage: &'a [BufferBinding],
    /// The draw table's index counts, index byte offsets and base vertices (for a direct draw).
    pub counts: &'a [i32],
    pub offsets: &'a [isize],
    pub bases: &'a [i32],
    /// The frame's own draws, which take the place of the three when they are not empty.
    pub sources: &'a [CullSrcRecPod],
    pub frame_binds: &'a FrameBinds,
}

/// The world's lifetime owner. Its pipelines belong to the programs ([`colour::COLOUR`]).
pub struct WorldState {
    key: usize,
    /// The kinds said LIVE ([`live_bit`]; once per device and shader reload).
    live: u64,
    /// Batches that sat out since the device came up, named in the LIVE line.
    sat_out: u64,
    /// Each batch's pipeline for the record under way (null: sits out), kept for its capacity.
    pipes: Vec<PipelineId>,
    /// The refused pipelines that a picture of a [`kind::kept`] pass was drawn without and that the device tries again.
    missed: Vec<(u8, ProgHandle, PipeState)>,
    /// A direct batch's first indices, kept for its capacity.
    firsts: Vec<i32>,
    counts: Vec<i32>,
    bases: Vec<i32>,
}

impl WorldState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, live: 0, sat_out: 0, pipes: Vec::new(), missed: Vec::new(), firsts: Vec::new(), counts: Vec::new(), bases: Vec::new() }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            let (pipes, firsts) = (core::mem::take(&mut self.pipes), core::mem::take(&mut self.firsts));
            *self = Self::fresh(key);
            (self.pipes, self.firsts) = (pipes, firsts);
        }
    }

    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// A shader reload: the shim frees the programs (and so their pipelines); the next draw says LIVE again.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        self.adopt(dev.key());
        self.live = 0;
    }

    /// Is a pipeline made that a picture of pass `kind` was drawn without, as the device had refused it for now? That picture is
    /// then to be drawn anew. Asked once a frame, since the device tries such a pipeline again only where one asks for it.
    pub fn made_since(&mut self, colours: &mut ColourState, dev: &impl PassDevice, kind: u8) -> bool {
        self.adopt(dev.key());
        let mut made = false;
        self.missed.retain(|(k, prog, st)| {
            if *k != kind {
                return true;
            }
            let at = colours.pipeline_ahead(dev, *prog, st, "world");
            made |= at == Ahead::Made;
            at.ask_again()
        });
        made
    }

    /// Records the pass into the shared encoder: the arena's range uploaded, then the render pass with every batch
    /// that can draw. The render pass is recorded with no batch too: it clears. `FAILED` when the device refused
    /// the recording; each batch's `drawn` says whether it drew.
    pub fn record(
        &mut self,
        colours: &mut ColourState,
        dev: &impl PassDevice,
        f: &WorldFrame,
        input: &mut WorldInputs<'_>,
        arena: &Arena<'_>,
        out: &mut WorldOut,
    ) {
        self.adopt(dev.key());
        *out = WorldOut::default();
        self.pipes.clear();
        let mut memo: Option<(ProgHandle, PipeState, PipelineId)> = None;
        // the opaque world has nothing to stand in for it; every other pass can go a frame without a batch
        let bare = matches!(f.kind, kind::GBUF | kind::PREPASS | kind::COVER);
        for b in input.batches.iter_mut() {
            b.drawn = 0;
            let pipe = input
                .binds
                .get(usize::try_from(b.bind).unwrap_or(usize::MAX))
                .filter(|_| {
                    match b.plain {
                        plain::NO => !f.index.is_null() && !b.layout.is_null() && !b.vertices.is_null(),
                        plain::COMMANDS => !f.commands.is_null(),
                        plain::VERTICES => !b.layout.is_null() && !b.vertices.is_null(),
                        _ => matches!(b.plain, plain::DIRECT | plain::INSTANCED | plain::MESH),
                    }
                })
                .and_then(|bind| Some((bind.prog, pipe_state(f, b, bind.flags)?)))
                .and_then(|(prog, st)| match memo {
                    Some((p, s, id)) if p == prog && s == st => Some(id),
                    _ => {
                        let id = if bare {
                            colours.pipeline(dev, prog, &st, "world")
                        } else {
                            let got = colours.try_pipeline(dev, prog, &st, "world");
                            let miss = (f.kind, prog, st);
                            if got == Err(Ahead::Later) && kind::kept(f.kind) && !self.missed.contains(&miss) {
                                self.missed.push(miss);
                            }
                            got.ok()
                        };
                        let id = id.unwrap_or(PipelineId::NULL);
                        memo = Some((prog, st, id));
                        Some(id)
                    }
                })
                .unwrap_or(PipelineId::NULL);
            self.pipes.push(pipe);
        }
        let (pipes, firsts, counts, bases) = (&self.pipes, &mut self.firsts, &mut self.counts, &mut self.bases);
        let colours = &*colours;
        let frame = dev.frame();
        let mut fb = *input.frame_binds;
        let mut set = SetScratch::default();
        let (mut drawn, mut draws) = (0i32, 0i32);
        let batches = &mut *input.batches;
        let bytes = encoded::record(|e| {
            let mut r = if f.inside != 0 {
                Recorder::inside(e)
            } else {
                arena.upload(e);
                let n = usize::try_from(f.n_colors).unwrap_or(0).min(MAX_COLORS);
                let viewport = Rect { x: f.viewport_x, y: f.viewport_y, w: f.viewport_w, h: f.viewport_h };
                let depth = (!f.depth.image.is_null()).then_some(f.depth);
                Recorder::open(e, &f.colors[..n], depth, viewport, (0.0, 1.0))
            };
            if f.bias != [0.0; 2] {
                r.depth_bias(f.bias[0], f.bias[1]);
            }
            if f.jitter != [0.0; 2] && kind::surfaces(f.kind) {
                r.viewport_shift(pixel_jitter(f.jitter[0], f.viewport_w), pixel_jitter(f.jitter[1], f.viewport_h));
            }
            if !f.index.is_null() {
                r.index_buffer(IndexBufferCmd { buffer: f.index, index_type: IndexType::U16 as u8, ..IndexBufferCmd::default() });
            }
            // the bind set bound, by its index in the binds; a bind that cannot resolve sits its batches out
            let mut bound: Option<(i32, bool)> = None;
            for (b, &pipe) in batches.iter_mut().zip(pipes) {
                if pipe.is_null() {
                    continue;
                }
                if b.len <= 0 {
                    b.drawn = 1;
                    continue;
                }
                let at = usize::try_from(b.start).unwrap_or(usize::MAX);
                let len = b.len as usize;
                let direct = f.indirect == 0 && b.plain == plain::NO;
                let table = if input.sources.is_empty() { input.counts.len().min(input.offsets.len()).min(input.bases.len()) } else { input.sources.len() };
                if direct && at.checked_add(len).is_none_or(|end| end > table) {
                    continue;
                }
                if bound.is_none_or(|(i, _)| i != b.bind) {
                    let bind = &input.binds[b.bind as usize];
                    let lists = BindLists { sampled: input.sampled, images: input.images, storage: input.storage };
                    let ok = colours
                        .prog(dev, bind.prog)
                        .is_some_and(|p| bind_set(p.plan(), f, bind, &lists, &mut fb, arena.buffer(), frame, &mut set));
                    if ok {
                        r.bind(&set);
                    }
                    bound = Some((b.bind, ok));
                }
                if bound.is_some_and(|(_, ok)| !ok) {
                    continue;
                }
                r.pipeline(pipe);
                r.depth_state(b.depth);
                r.raster_state(b.raster);
                if b.plain != plain::NO {
                    if b.plain == plain::VERTICES {
                        r.vertex_buffer(b.vertices, 0);
                    }
                    r.push(0, bytemuck::bytes_of(&b.push));
                    r.draw(if matches!(b.plain, plain::DIRECT | plain::VERTICES) {
                        Draw::Plain { verts: b.len, insts: 1, first_vert: b.start, first_inst: 0 }
                    } else if b.plain == plain::MESH {
                        Draw::Mesh { groups: b.len }
                    } else if b.plain == plain::INSTANCED {
                        Draw::Plain { verts: b.group, insts: b.len, first_vert: 0, first_inst: b.start }
                    } else {
                        Draw::PlainIndirect { commands: f.commands, offset: i64::from(b.start) * PLAIN_CMD_BYTES, max_draws: b.len }
                    });
                } else if direct {
                    r.vertex_buffer(b.vertices, 0);
                    r.push(0, bytemuck::bytes_of(&WorldPush { draw_base: b.start, ..b.push }));
                    firsts.clear();
                    if input.sources.is_empty() {
                        firsts.extend(input.offsets[at..at + len].iter().map(|&o| (o / 2) as i32));
                        r.draw_multi(&input.counts[at..at + len], firsts, &input.bases[at..at + len]);
                    } else {
                        let draws = &input.sources[at..at + len];
                        (counts.clear(), bases.clear());
                        firsts.extend(draws.iter().map(|d| d.first_index as i32));
                        counts.extend(draws.iter().map(|d| d.index_count as i32));
                        bases.extend(draws.iter().map(|d| d.base_vertex as i32));
                        r.draw_multi(counts, firsts, bases);
                    }
                } else {
                    r.vertex_buffer(b.vertices, 0);
                    r.push(0, bytemuck::bytes_of(&WorldPush { draw_base: b.start, ..b.push }));
                    r.draw(Draw::Indirect(IndirectCmd {
                        commands: f.commands,
                        offset: i64::from(b.start) * i64::from(f.cmd_stride),
                        max_draws: b.len,
                        count: if b.sorted != 0 { BufferId::NULL } else { f.counts },
                        count_offset: i64::from(b.group) * 4,
                        ..IndirectCmd::default()
                    }));
                }
                b.drawn = 1;
                drawn += 1;
                draws += if matches!(b.plain, plain::DIRECT | plain::INSTANCED | plain::VERTICES | plain::MESH) { 1 } else { b.len };
            }
            r.close();
        });
        let sat = batches.len() as i32 - batches.iter().filter(|b| b.drawn != 0).count() as i32;
        self.sat_out += sat as u64;
        out.sat_out = sat;
        out.status = match bytes {
            None => {
                global_always("AlloyRenderer: the Vulkan world pass's recording was refused (logged above) -- the frame is NOT DRAWN");
                batches.iter_mut().for_each(|b| b.drawn = 0);
                out.sat_out = batches.len() as i32;
                status::FAILED
            }
            Some(n) => {
                out.bytes = n as i32;
                (out.drawn, out.draws) = (drawn, draws);
                status::RECORDED
            }
        };
        let bit = live_bit(f.kind);
        if drawn > 0 && out.status == status::RECORDED && self.live & bit == 0 {
            self.live |= bit;
            let said = if self.sat_out > 0 { alloc::format!(", {} sat out", self.sat_out) } else { alloc::string::String::new() };
            // one record's count, not the frame's: the prepass records first, and only the batches it takes
            let which = kind::name(if f.prepass != 0 { kind::PREPASS } else { f.kind });
            global_always(&alloc::format!(
                "AlloyRenderer: the Vulkan world pass is LIVE (Rust) for {which} -- its first drawing record drew {drawn} of its {} batches{said} (the frame's totals are on the [alloy] stats line)",
                batches.len()
            ));
        }
    }
}

/// The bit of [`WorldState::live`] a kind is said under: its own up to the word's last, which any later kind shares.
/// Every kind [`kind`] names, the ones past the run included (the fluid's at 31 to 33),
/// has a bit of its own.
const fn live_bit(kind: u8) -> u64 {
    1u64 << if kind < 63 { kind } else { 63 }
}

/// A call's lists a bind's own bindings are runs of.
#[derive(Clone, Copy, Debug)]
pub struct BindLists<'a> {
    pub sampled: &'a [ImageBinding],
    pub images: &'a [ImageBinding],
    pub storage: &'a [BufferBinding],
}

/// Set 0 of `bind`, whose program binds as `plan` says, into `set`: over the frame's resources `fb`, which take the bind's
/// blocks staged in `arena` and its light record, a texture it names marked drawn in frame `now`. False when a block it reads
/// is missing.
#[allow(clippy::too_many_arguments)]
pub fn bind_set(
    plan: &[plan::PlanEntry],
    f: &WorldFrame,
    bind: &WorldBind,
    lists: &BindLists<'_>,
    fb: &mut FrameBinds,
    arena: BufferId,
    now: i64,
    set: &mut SetScratch,
) -> bool {
    let staged = |at: i32, bytes: i32| {
        (at >= 0).then(|| BufferBinding { slot: 0, buffer: arena, offset: i64::from(at), bytes: i64::from(bytes.max(0)) })
    };
    let zero = BufferBinding { buffer: fb.ubo[plan::ubo::ZERO as usize].buffer, ..BufferBinding::default() };
    fb.ubo[plan::ubo::PASS as usize] = staged(bind.pass_at, f.pass_bytes).unwrap_or(zero);
    fb.ubo[plan::ubo::ENGINE as usize] = staged(bind.engine_at, f.engine_bytes).unwrap_or(zero);
    fb.sampled[plan::sampled::LIGHT_REC as usize] = if bind.light_rec != 0 { f.light_rec } else { ImageBinding::default() };
    let own = Own {
        sampled: slice(lists.sampled, bind.own_at, bind.own_n),
        images: slice(lists.images, bind.images_at, bind.images_n),
        storage: slice(lists.storage, bind.storage_at, bind.storage_n),
        names: Some(Names { units: core::slice::from_ref(&bind.tex), frame: now }),
        ..Own::default()
    };
    plan::resolve(plan, fb, staged(bind.loose_at, bind.loose_len), &own, set).is_ok()
}

/// Blending on, `src` and `dst` for colour and alpha alike, added.
const fn blend_of(src: BlendFactor, dst: BlendFactor) -> AttachmentBlend {
    blend_raw(src as u8, dst as u8)
}

const fn blend_raw(src: u8, dst: u8) -> AttachmentBlend {
    AttachmentBlend { enable: 1, src_rgb: src, dst_rgb: dst, src_a: src, dst_a: dst, op: BlendOp::Add as u8, masked: 0 }
}

/// A disabled blend that masks `masked` (C# `new AttachmentBlend(Masked: ...)`: one and zero factors).
const fn masked(masked: ColorMask) -> AttachmentBlend {
    AttachmentBlend {
        enable: 0,
        src_rgb: BlendFactor::One as u8,
        dst_rgb: BlendFactor::Zero as u8,
        src_a: BlendFactor::One as u8,
        dst_a: BlendFactor::Zero as u8,
        op: BlendOp::Add as u8,
        masked: masked.bits(),
    }
}

/// The pipeline a batch draws with (C# `VkPipeline`'s description): its format, its targets' shape and
/// blend, with the depth and raster state each batch sets after it. `None` for targets no world pass draws.
pub fn pipe_state(f: &WorldFrame, b: &WorldBatch, prog_flags: u8) -> Option<PipeState> {
    let mut t = AttachmentFormats { depth: Format::D32F as u8, samples: 1, ..AttachmentFormats::default() };
    let mut blend = [AttachmentBlend::default(); MAX_COLORS];
    let mut raster = RasterState { cull: CullMode::Back as u8, ..RasterState::default() };
    let mut a2c = 0;
    let one = |t: &mut AttachmentFormats, fmt: Format| {
        t.color_count = 1;
        t.colors[0] = fmt as u8;
    };
    match b.targets {
        targets::PREPASS => {
            t.color_count = PREPASS_TARGETS;
            t.colors[1] = Format::R32Ui as u8;
        }
        targets::FORWARD => one(&mut t, Format::Rgba16F),
        targets::WEATHER_LATE => {
            one(&mut t, Format::Rgba16F);
            t.depth = Format::Unknown as u8;
        }
        targets::STORM_SKY => one(&mut t, Format::Rgba16F),
        targets::STORM => {
            t.color_count = 2;
            t.colors[0] = Format::Rgba16F as u8;
            t.colors[1] = Format::R8 as u8;
            let react = prog_flags & flags::REACT != 0;
            blend[1] = if react { blend_of(BlendFactor::One, BlendFactor::OneMinusSrcColor) } else { masked(ColorMask::all()) };
        }
        targets::GLOW | targets::MASK => one(&mut t, Format::Rgba8),
        targets::VELOCITY => one(&mut t, Format::Rg16F),
        targets::COVER => {
            one(&mut t, Format::Rgba16F);
            t.samples = i32::from(f.samples.max(1));
            a2c = 1;
        }
        targets::FORWARD_DEPTH => {
            one(&mut t, Format::Rgba16F);
            blend[0] = masked(ColorMask::all());
        }
        targets::OIT_DEPTH => t.color_count = 0,
        // the layer's four (VkDecalBlend): the albedo, normal and material blend premultiplied over, the depths take
        // a MIN (whose factors the equation ignores); no depth attachment
        targets::DECAL => {
            t.depth = Format::Unknown as u8;
            t.color_count = 4;
            t.colors[0] = Format::Rgba16F as u8;
            t.colors[1] = Format::Rg32F as u8;
            t.colors[2] = Format::Rgba16F as u8;
            t.colors[3] = Format::Rgba8 as u8;
            let over = AttachmentBlend { src_a: BlendFactor::Zero as u8, ..blend_of(BlendFactor::One, BlendFactor::OneMinusSrcAlpha) };
            blend[0] = over;
            blend[1] = AttachmentBlend { op: BlendOp::Min as u8, ..blend_of(BlendFactor::One, BlendFactor::One) };
            blend[2] = over;
            blend[3] = over;
        }
        // the weighted pair (OitPass.Attachments): accumulation adds, revealage multiplies by 1 - a
        targets::OIT => {
            t.color_count = 2;
            t.colors[0] = Format::Rgba16F as u8;
            t.colors[1] = Format::R16F as u8;
            blend[0] = blend_of(BlendFactor::One, BlendFactor::One);
            blend[1] = blend_of(BlendFactor::Zero, BlendFactor::OneMinusSrcColor);
        }
        // with the deferred foliage pair (OitPass.FoliageAttachments): the foliage writer adds into the pair and
        // not the accumulation, every other writer the other way round; both multiply the revealage
        targets::OIT_FOLIAGE => {
            t.color_count = 4;
            t.colors[0] = Format::Rgba16F as u8;
            t.colors[1] = Format::R16F as u8;
            t.colors[2] = Format::Rgba16F as u8;
            t.colors[3] = Format::Rgba16F as u8;
            let (add, off) = (blend_of(BlendFactor::One, BlendFactor::One), masked(ColorMask::all()));
            let foliage = prog_flags & flags::OIT_FOLIAGE != 0;
            blend[0] = if foliage { off } else { add };
            blend[1] = blend_of(BlendFactor::Zero, BlendFactor::OneMinusSrcColor);
            blend[2] = if foliage { add } else { off };
            blend[3] = blend[2];
        }
        // the particles' class blend over the layer (the batch's pair), the mask coverage over coverage
        targets::PARTICLES | targets::PARTICLES_GLOW | targets::HALOS | targets::FALLS => {
            if b.targets == targets::HALOS {
                t.depth = Format::Unknown as u8;
            }
            t.color_count = 2;
            t.colors[0] = if b.targets == targets::PARTICLES_GLOW { Format::Rgba8 as u8 } else { Format::Rgba16F as u8 };
            t.colors[1] = Format::R8 as u8;
            blend[1] = if prog_flags & flags::REACT != 0 {
                blend_of(BlendFactor::One, BlendFactor::OneMinusSrcColor)
            } else {
                masked(ColorMask::all())
            };
        }
        // the batch's pair into the screen
        targets::SCREEN => {
            t.depth = Format::Unknown as u8;
            t.color_count = 1;
            t.colors[0] = f.screen;
        }
        targets::COVER_DEPTH | targets::CAST => {
            t.color_count = 0;
            raster = RasterState { cull: CullMode::None as u8, depth_clamp: f.depth_clamp, ..RasterState::default() };
        }
        targets::PROBE => {
            one(&mut t, Format::Rgba16F);
            blend[0] = masked(if prog_flags & flags::PROBE_ALPHA != 0 { ColorMask::empty() } else { ColorMask::A });
        }
        targets::COLOUR | targets::COLOUR_REFL | targets::COLOUR_DRY | targets::COLOUR_REFL_DRY => {
            let g3 = matches!(b.targets, targets::COLOUR | targets::COLOUR_REFL);
            let refl = matches!(b.targets, targets::COLOUR_REFL | targets::COLOUR_REFL_DRY);
            t.color_count = if g3 { COLOUR_TARGETS } else { COLOUR_TARGETS - 1 };
            t.colors[0] = Format::Rgba16F as u8;
            t.colors[GBUF_FIRST] = Format::Rgba32Ui as u8;
            t.colors[GBUF_FIRST + 1] = Format::Rgba32Ui as u8;
            t.colors[GBUF_FIRST + 2] = Format::Rg32Ui as u8;
            if g3 {
                t.colors[GBUF_FIRST + 3] = Format::R32Ui as u8;
            }
            let gbuf = masked(if prog_flags & flags::DEFERRED != 0 { ColorMask::empty() } else { ColorMask::all() });
            blend[GBUF_FIRST..t.color_count as usize].fill(gbuf);
            if refl {
                t.colors[SSR_REC_FIRST] = Format::Rgba16F as u8;
                t.colors[SSR_REC_FIRST + 1] = f.ssr_rec_w;
                let rec = masked(if prog_flags & flags::REFL != 0 { ColorMask::empty() } else { ColorMask::all() });
                blend[SSR_REC_FIRST..SSR_REC_FIRST + 2].fill(rec);
            }
        }
        _ => return None,
    }
    if b.blend != 0 && b.targets != targets::PREPASS {
        let k = b.blend - 1;
        blend[0] = blend_raw(colour::engine_factor(k >> 3), colour::engine_factor(k & 7));
    }
    if b.targets == targets::FALLS {
        blend[0] = AttachmentBlend { src_a: BlendFactor::One as u8, ..blend_of(BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha) };
    }
    if matches!(b.targets, targets::STORM_SKY | targets::STORM) {
        blend[0].src_a = BlendFactor::Zero as u8;
        blend[0].dst_a = BlendFactor::One as u8;
    }
    Some(PipeState {
        layout: b.layout,
        topo: if b.strip != 0 { Topology::TriangleStrip as u8 } else { Topology::Triangles as u8 },
        raster,
        depth: DepthState { test: 1, write: 1, compare: f.compare },
        blend,
        targets: t,
        alpha_to_coverage: a2c,
        prewarmed: 1,
    })
}

/// Builds the pipeline batch `b` of program `prog` (its bind's [`flags`] `prog_flags`) draws with under frame `f`,
/// ahead of its first record (a prewarm step), by a worker unless `wait` in a check. A record finds it once it is
/// made, and sits its batches out till then. Cold.
pub fn prewarm(
    colours: &mut ColourState,
    dev: &impl PassDevice,
    prog: ProgHandle,
    f: &WorldFrame,
    b: &WorldBatch,
    prog_flags: u8,
    wait: bool,
) -> Ahead {
    match pipe_state(f, b, prog_flags) {
        Some(st) if !wait => colours.pipeline_ahead(dev, prog, &st, "world"),
        Some(st) => colours.prewarm(dev, prog, &st, "world"),
        None => Ahead::Refused,
    }
}

/// A plain batch's command: `VkDrawIndirectCommand`.
const PLAIN_CMD_BYTES: i64 = 16;

/// `items[at..at + n]`, empty when that is not inside.
fn slice<T>(items: &[T], at: i32, n: i32) -> &[T] {
    match (usize::try_from(at), usize::try_from(n)) {
        (Ok(a), Ok(n)) => a.checked_add(n).and_then(|e| items.get(a..e)).unwrap_or(&[]),
        _ => &[],
    }
}

/// The lifetime owner. Lock order: [`colour::COLOUR`], this, then [`crate::encoded`].
pub static WORLD: SpinMutex<WorldState> = SpinMutex::new(WorldState::fresh(0));
