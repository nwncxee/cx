//! The layered shadow caster bake's draw loop (C# `CasterPass.Vk.cs`: `VkDrawLayered` and `VkCastBind`): one
//! depth-only layered render pass per chunk of a target's queued views, each batch one indirect-count draw over the
//! gather's commands for every view of the chunk, its stages routing to their layer out of the chunk's view table.
//!
//! The shim keeps what its own state knows: the gather's dispatch, the stale layers' clears, the content twins'
//! pipelines (made, or linked off the frame thread, by the shim) and their loose and engine blocks, staged in the
//! colour arena. It hands one chunk's batches over in one call; the pass makes the solid and masked programs'
//! pipelines, resolves each bind set, and records the render pass with the state each batch changes.

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::tails::caster_stage_batch_idle;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::types::{
    AttachmentFormats, BufferBinding, BufferId, CompareOp, CullMode, DepthAttachment, DepthState, Format, ImageBinding,
    IndexBufferCmd, IndexType, IndirectCmd, PipelineId, RasterState, Rect, Topology, VertexLayoutId,
};

use crate::caster_gather::CMD_BYTES;
use crate::colour::{Ahead, ColourState, Draw, FrameBinds, Own, PipeState, ProgHandle, Recorder, SetScratch, plan};
use crate::device::PassDevice;
use crate::world::WorldPush;
use crate::{encoded, status};

pub mod layers;
#[cfg(test)]
mod tests;

/// The mesh arena's vertex formats (C# `MeshArena.Formats`).
pub const FORMATS: usize = 4;

/// The cut kinds a masked stage is bound at (C# `CutKinds`): the cut block holds one loose block per kind.
pub const CUT_KINDS: u8 = 3;

/// A batch's stage (C# `CasterPass.StageSolid` ... `StageContentBlend`).
pub mod stage {
    pub const SOLID: u8 = 0;
    pub const MASK: u8 = 1;
    pub const CONTENT: u8 = 2;
    pub const CONTENT_BLEND: u8 = 3;
}

/// One chunk's inputs (C# mirror `RustAlloyCasterFrame`, 136 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct CasterFrame {
    /// The target's depth array, every layer (layer -1), loaded and stored.
    pub depth: DepthAttachment,
    /// The array's side, the viewport.
    pub size: i32,
    /// The chunk's view count, and a bit per caster set its views take (`1 << CasterGather.Set*`).
    pub views: i32,
    pub sets: i32,
    /// The mesh arena's 16-bit index buffer; null and nothing draws.
    pub index: BufferId,
    /// The gather's layered commands and counts for the chunk, and its view table on its storage slot.
    pub commands: BufferId,
    pub counts: BufferId,
    pub view_tbl: BufferId,
    pub view_slot: u32,
    /// The cut kinds' loose blocks, `cut_stride` apart.
    pub cuts: BufferId,
    pub cut_stride: i32,
    /// Where the solid and masked stages' cut sits in the push block.
    pub cut_push_at: i32,
    /// The solid and the masked depth programs (0: not held, and their batches sit out), and their loose blocks' sizes.
    pub plain: ProgHandle,
    pub mask: ProgHandle,
    pub plain_bytes: i32,
    pub mask_bytes: i32,
    /// The colour arena, where the shim staged each twin's loose and engine blocks, and the engine block's size.
    pub arena: BufferId,
    pub engine_bytes: i32,
    /// Each arena format's vertex layout and buffer (null: its batches sit out).
    pub layouts: [VertexLayoutId; FORMATS],
    pub vertices: [BufferId; FORMATS],
    /// The device clamps depth for this target (a directional view's).
    pub clamp: u8,
    pub _pad: [u8; 7],
}

/// One batch, a group of the gather (C# mirror `RustAlloyCasterBatch`, 28 bytes). Its index is its group: its
/// count's.
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct CasterBatch {
    /// A content twin's pipeline, when [`Self::twin`]; null sits the batch out.
    pub pipe: PipelineId,
    /// Its run of the gather's commands per view, and how many of them are moving casters.
    pub start: i32,
    pub len: i32,
    pub dyn_n: i32,
    /// A content twin's bind in the call's binds.
    pub bind: i32,
    /// Its cut's threshold (C# `Threshold`).
    pub alpha_cut: f32,
    /// Its arena format; -1 (or past [`FORMATS`]) sits it out.
    pub fmt: i8,
    /// [`stage`]
    pub stage: u8,
    /// Its cut kind (C# `CasterCut`).
    pub cut: u8,
    /// A content batch whose twin answered (its pipeline is [`Self::pipe`]); 0 takes the solid stage, or sits a
    /// blended one out.
    pub twin: u8,
}

/// One content twin's bind: its program and the blocks the shim staged for it (C# mirror `RustAlloyCasterBind`,
/// 40 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct CasterBind {
    pub prog: ProgHandle,
    /// Its loose and engine blocks in the arena; -1 binds the zero buffer.
    pub loose_at: i32,
    pub loose_len: i32,
    pub engine_at: i32,
    /// Its hosted stage's own images in the call's lists.
    pub own_at: i32,
    pub own_n: i32,
    pub images_at: i32,
    pub images_n: i32,
    pub _pad: i32,
}

/// What a chunk's record answers (C# mirror `RustAlloyCasterOut`, 20 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct CasterOut {
    pub status: u8,
    /// The depth pipelines batches sat out for that the device tries again, a bit each: the arena format, plus
    /// [`FORMATS`] for the masked program's. A layer the shim keeps is baked anew once they are made.
    pub waits: u8,
    pub _pad: [u8; 2],
    /// Batches drawn (C# `_mdiCalls`) and sat out (`_mdiSkipped`), and sets bound (`VkBindTally`'s casters).
    pub drawn: i32,
    pub skipped: i32,
    pub binds: i32,
    /// The bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
}

/// Everything one call hands over besides the frame.
pub struct CasterInputs<'a> {
    pub batches: &'a [CasterBatch],
    pub binds: &'a [CasterBind],
    pub sampled: &'a [ImageBinding],
    pub images: &'a [ImageBinding],
    pub frame_binds: &'a FrameBinds,
}

/// The set bound, by what it was resolved for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    None,
    /// The solid or masked program at a cut.
    Depth { mask: bool, cut: u8 },
    /// A content twin's bind.
    Content(i32),
}

/// The caster loop's lifetime owner. Its pipelines belong to the programs ([`crate::colour::COLOUR`]).
pub struct CasterState {
    key: usize,
    /// Said LIVE (once per device and shader reload).
    live: bool,
}

impl CasterState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, live: false }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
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
        self.live = false;
    }

    /// Records one chunk's layered render pass into the shared encoder, every batch that can draw one indirect-count
    /// draw. The render pass is recorded with no batch too (it loads and stores). `FAILED` when the device refused
    /// the recording.
    pub fn record(&mut self, colours: &mut ColourState, dev: &impl PassDevice, f: &CasterFrame, input: &CasterInputs<'_>, out: &mut CasterOut) {
        self.adopt(dev.key());
        *out = CasterOut::default();
        // each depth program's pipeline per format, asked once per record: [solid, masked][format]
        let mut pipes: [[Option<PipelineId>; FORMATS]; 2] = [[None; FORMATS]; 2];
        let mut fb = *input.frame_binds;
        let zero = BufferBinding { slot: 0, buffer: fb.ubo[plan::ubo::ZERO as usize].buffer, offset: 0, bytes: 0 };
        // no caster stage reads the pass block: a declared one takes the zero buffer, as the old binds gave it
        fb.ubo[plan::ubo::PASS as usize] = zero;
        let views = [BufferBinding { slot: f.view_slot, buffer: f.view_tbl, offset: 0, bytes: 0 }];
        let mut set = SetScratch::default();
        let (mut drawn, mut skipped, mut binds, mut waits) = (0i32, 0i32, 0i32, 0u8);
        let bytes = encoded::record(|e| {
            let viewport = Rect { x: 0, y: 0, w: f.size, h: f.size };
            let mut r = Recorder::open(e, &[], Some(f.depth), viewport, (0.0, 1.0));
            if f.index.is_null() {
                skipped = input.batches.len() as i32;
                r.close();
                return;
            }
            r.index_buffer(IndexBufferCmd { buffer: f.index, index_type: IndexType::U16 as u8, ..IndexBufferCmd::default() });
            let mut bound = Bound::None;
            for (g, b) in input.batches.iter().enumerate() {
                let fmt = usize::try_from(b.fmt).ok().filter(|&k| k < FORMATS && !f.vertices[k].is_null() && !f.layouts[k].is_null());
                let draw = indirect(f, g, b);
                let (Some(fmt), Some(draw)) = (fmt, draw) else {
                    skipped += 1;
                    continue;
                };
                if caster_stage_batch_idle(b.dyn_n, b.len, f.sets) {
                    skipped += 1;
                    continue;
                }
                let mut mode = b.stage;
                if mode >= stage::CONTENT {
                    if b.twin != 0 {
                        if b.pipe.is_null() {
                            skipped += 1;
                            continue;
                        }
                        // a twin that cannot bind takes the solid stage below: drawn over the set an earlier batch
                        // bound, its stage would read that set's records and bones, not its own
                        let key = Bound::Content(b.bind);
                        let ok = bound == key
                            || input.binds.get(usize::try_from(b.bind).unwrap_or(usize::MAX)).is_some_and(|bind| {
                                let ok = colours.prog(dev, bind.prog).is_some_and(|p| {
                                    fb.ubo[plan::ubo::ENGINE as usize] = staged(f.arena, bind.engine_at, f.engine_bytes).unwrap_or(zero);
                                    let own = Own {
                                        sampled: slice(input.sampled, bind.own_at, bind.own_n),
                                        images: slice(input.images, bind.images_at, bind.images_n),
                                        storage: &views,
                                        ..Own::default()
                                    };
                                    let loose = staged(f.arena, bind.loose_at, bind.loose_len);
                                    plan::resolve(p.plan(), &fb, loose, &own, &mut set).is_ok()
                                });
                                if ok {
                                    r.bind(&set);
                                    binds += 1;
                                    bound = key;
                                }
                                ok
                            });
                        if ok {
                            r.pipeline(b.pipe);
                            r.vertex_buffer(f.vertices[fmt], 0);
                            // the whole push block, so the members no caster writes are zero rather than inherited
                            let push = WorldPush { alpha_cut: b.alpha_cut, ..WorldPush::default() };
                            r.push(0, bytemuck::bytes_of(&push));
                            r.draw(draw);
                            drawn += 1;
                            continue;
                        }
                    }
                    if mode == stage::CONTENT_BLEND {
                        skipped += 1;
                        continue;
                    }
                    mode = stage::SOLID;
                }
                let mask = mode == stage::MASK;
                let (prog, loose_bytes) = if mask { (f.mask, f.mask_bytes) } else { (f.plain, f.plain_bytes) };
                let pipe = *pipes[usize::from(mask)][fmt].get_or_insert_with(|| {
                    let st = pipe_state(f.layouts[fmt], f.clamp);
                    let got = colours.try_pipeline(dev, prog, &st, label(fmt, f.clamp != 0));
                    if got == Err(Ahead::Building) {
                        waits |= 1 << (fmt + usize::from(mask) * FORMATS);
                    }
                    got.unwrap_or(PipelineId::NULL)
                });
                // a masked stage outside the cut block has no loose block to read
                let cut = if mask { b.cut } else { 0 };
                if pipe.is_null() || cut >= CUT_KINDS {
                    skipped += 1;
                    continue;
                }
                let key = Bound::Depth { mask, cut };
                if bound != key {
                    fb.ubo[plan::ubo::ENGINE as usize] = zero;
                    let loose = (loose_bytes > 0).then(|| BufferBinding {
                        slot: 0,
                        buffer: f.cuts,
                        offset: i64::from(cut) * i64::from(f.cut_stride),
                        bytes: i64::from(loose_bytes),
                    });
                    let own = Own { storage: &views, ..Own::default() };
                    if !colours.prog(dev, prog).is_some_and(|p| plan::resolve(p.plan(), &fb, loose, &own, &mut set).is_ok()) {
                        skipped += 1;
                        continue;
                    }
                    r.bind(&set);
                    binds += 1;
                    bound = key;
                }
                r.pipeline(pipe);
                r.vertex_buffer(f.vertices[fmt], 0);
                let cut_at = if mask { b.alpha_cut } else { -1.0 };
                r.push(f.cut_push_at, bytemuck::bytes_of(&cut_at));
                r.draw(draw);
                drawn += 1;
            }
            r.close();
        });
        out.waits = waits;
        out.status = match bytes {
            None => {
                global_always("CasterPass: the Vulkan caster bake's recording was refused (logged above) -- the chunk's views are NOT BAKED");
                out.skipped = input.batches.len() as i32;
                status::FAILED
            }
            Some(n) => {
                out.bytes = n as i32;
                (out.drawn, out.skipped, out.binds) = (drawn, skipped, binds);
                status::RECORDED
            }
        };
        if drawn > 0 && out.status == status::RECORDED && !self.live {
            self.live = true;
            global_always(&alloc::format!(
                "CasterPass: the Vulkan caster loop is LIVE (Rust) -- its first drawing chunk drew {drawn} of its {} batches over {} view(s), {skipped} sat out",
                input.batches.len(),
                f.views
            ));
        }
    }
}

/// The prewarm's build of program `prog`'s depth pipeline for arena format `fmt` (C# `VkPrewarm`): the one a record
/// asks for, so the record finds it made. [`Ahead::Building`] for one the device tries again.
pub fn prewarm(colours: &mut ColourState, dev: &impl PassDevice, prog: ProgHandle, layout: VertexLayoutId, fmt: usize, clamp: u8) -> Ahead {
    if fmt >= FORMATS || layout.is_null() {
        return Ahead::Refused;
    }
    colours.try_pipeline(dev, prog, &pipe_state(layout, clamp), label(fmt, clamp != 0)).map_or_else(|a| a, |_| Ahead::Made)
}

/// Batch `g`'s indirect-count draw over the chunk's commands: its run for every view, its group's count. `None`
/// for a run outside the command buffer's addressing.
fn indirect(f: &CasterFrame, g: usize, b: &CasterBatch) -> Option<Draw> {
    let views = i64::from(f.views);
    let max_draws = i32::try_from(i64::from(b.len) * views).ok().filter(|&n| n > 0)?;
    let offset = i64::from(b.start).checked_mul(views)?.checked_mul(CMD_BYTES).filter(|&o| o >= 0)?;
    Some(Draw::Indirect(IndirectCmd {
        commands: f.commands,
        offset,
        max_draws,
        count: f.counts,
        count_offset: i64::try_from(g).ok()? * 4,
        ..IndirectCmd::default()
    }))
}

/// A depth program's pipeline for one arena format (C# `VkCastPipeline`'s description): depth only, written and
/// tested nearer-or-equal, the clamp a directional view needs. Cull is off, deliberately unlike the colour pass
/// (#292): which face is the front one is the light's question here, and culling would let the light through a
/// single-sided wall it stands behind.
pub fn pipe_state(layout: VertexLayoutId, clamp: u8) -> PipeState {
    PipeState {
        layout,
        topo: Topology::Triangles as u8,
        raster: RasterState { cull: CullMode::None as u8, depth_clamp: clamp, ..RasterState::default() },
        depth: DepthState { test: 1, write: 1, compare: CompareOp::LessEqual as u8 },
        targets: AttachmentFormats { depth: Format::D32F as u8, samples: 1, ..AttachmentFormats::default() },
        ..PipeState::default()
    }
}

/// A depth pipeline's label past its program's: the arena format (C# `MeshArena.Fmt`) and the clamp.
fn label(fmt: usize, clamp: bool) -> &'static str {
    const NAMES: [&str; FORMATS * 2] =
        ["Static", "Static clamped", "Skinned", "Skinned clamped", "StaticUv", "StaticUv clamped", "SkinnedUv", "SkinnedUv clamped"];
    NAMES.get(fmt * 2 + usize::from(clamp)).copied().unwrap_or("caster")
}

/// The arena range `[at, at + bytes)`, `None` for `at` -1 (or any negative).
fn staged(arena: BufferId, at: i32, bytes: i32) -> Option<BufferBinding> {
    (at >= 0).then(|| BufferBinding { slot: 0, buffer: arena, offset: i64::from(at), bytes: i64::from(bytes.max(0)) })
}

/// `items[at..at + n]`, empty when that is not inside.
fn slice<T>(items: &[T], at: i32, n: i32) -> &[T] {
    match (usize::try_from(at), usize::try_from(n)) {
        (Ok(a), Ok(n)) => a.checked_add(n).and_then(|e| items.get(a..e)).unwrap_or(&[]),
        _ => &[],
    }
}

/// The lifetime owner. Lock order: [`crate::colour::COLOUR`], this, then [`crate::encoded`].
pub static CASTER: SpinMutex<CasterState> = SpinMutex::new(CasterState::fresh(0));
