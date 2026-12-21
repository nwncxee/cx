//! The colour cull on Vulkan (`CullPass`'s compute stages): per frame the staged draw list and its bounds go up into
//! persistent buffers; one dispatch per phase tests each draw against the frustum, its detail, the fog and the hi-Z
//! pyramid and compacts the survivors into that phase's indirect commands, a second rank-sorts the blended batches
//! back to front, and the pyramid is reduced off the prepass depth for the retest, the colour set and the next frame.
//!
//! The C# side (`managed/Alloy/Pass/CullPassVk.cs`) reads the knobs, compiles the four embedded stages and hands
//! them to [`CullState::load_program`], calls [`CullState::record`] once per operation and splices what it encodes,
//! and keeps the staged block [`stage`] made for its per-draw mirror of the detail choice. The on-device check's
//! fixtures stay C# (their oracles are hand-worked there) and drive the same operations.
//!
//! Integer rules live in `cx_core::alloy::pass::cull` (Verus); this file owns the buffers, the pyramid, the four
//! pipelines and the recording.

use alloc::vec::Vec;

use cx_core::alloy::pass::cull::{
    BOUNDS_GAP, DIRTY_SCRATCH, PHASE_MIRROR, PHASE_PREPASS, PHASE_RETEST, PHASES,
    SortSpans, groups, has_sorted_batches, hiz_groups, level_side, non_negative, phase_hiz, phase_rej, phases_held,
    pyramid_levels, sort_spans, src_from,
};
use cx_core::alloy::async_jobs::mesh_lod_cull_thresholds;
use cx_core::alloy::pass::lighting::{fog_bank_for, fog_cull_reach};
use cx_core::alloy::tails::cull_stage::cull_extract_frustum_planes;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{
    BufferBinding, BufferId, BufferUse, Format, ImageBinding, ImageDescFfi, ImageId, ImageKind, ImageUse, MemoryKind,
    PipelineId,
};

use bytemuck::{Pod, Zeroable};

use crate::caster_gather::{Held, Stop};
use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// The program slots: the cull, the rank sort, the pyramid's first level and every next one; [`CullOut::need`]
/// sets `1 << slot`.
pub const SLOT_CULL: u8 = 0;
pub const SLOT_SORT: u8 = 1;
pub const SLOT_HIZ_FIRST: u8 = 2;
pub const SLOT_HIZ: u8 = 3;

/// The operations [`CullState::record`] runs ([`CullArgs::op`]).
/// The constant resources, made once per device; [`status::NEED_PROGRAMS`] until the four stages are loaded.
pub const OP_ENSURE: u8 = 0;
/// A frame: the staged bounds published, the draw list sent, and the prepass set.
pub const OP_FRAME: u8 = 1;
pub const OP_RETEST: u8 = 2;
pub const OP_COLOUR: u8 = 3;
/// The planar mirror's own set, against [`CullArgs::vp`] from [`CullArgs::eye`].
pub const OP_MIRROR: u8 = 4;
/// The pyramid off [`CullArgs::depth`] ([`CullArgs::w`] x [`CullArgs::h`]).
pub const OP_HIZ: u8 = 5;
/// A full publish of the bounds alone (the caster cull's check, and the fixtures).
pub const OP_PUBLISH: u8 = 6;
/// The fixtures' steps: an unversioned upload, one phase against [`CullArgs::block`], a reduce of a fixture depth,
/// a pyramid of a given size, the mirror's ask set to [`CullArgs::phase`], and the pyramid's flags cleared.
pub const OP_FIX_UPLOAD: u8 = 7;
pub const OP_FIX_PHASE: u8 = 8;
pub const OP_FIX_REDUCE: u8 = 9;
pub const OP_FIX_PYRAMID: u8 = 10;
pub const OP_FIX_ASK: u8 = 11;
pub const OP_FIX_CLEAR: u8 = 12;

/// [`CullArgs::flags`]: `alloy.cull` asks for the occlusion test; `alloy.retest`; this frame publishes its
/// bounds; the dirty bound list overflowed (scan the table instead); the first try of an operation (only then do
/// the replaced buffers a prior recording named go); the fixture's pyramid is a prior frame's; drop the mirror's set.
pub const FLAG_OCCLUDE: u8 = 1;
pub const FLAG_RETEST: u8 = 2;
pub const FLAG_PUBLISH: u8 = 4;
pub const FLAG_FULL: u8 = 8;
pub const FLAG_FIRST: u8 = 16;
pub const FLAG_STALE: u8 = 32;
pub const FLAG_DROP_MIRROR: u8 = 64;

/// Record sizes: a staged draw (`CullSrcRec`, ten words), a bound (`Sphere`), a tight box (`CullBox`), an
/// indirect command (five words).
pub const SRC_BYTES: usize = 40;
pub const SPHERE_BYTES: usize = 16;
pub const BOX_BYTES: usize = 32;
pub const CMD_BYTES: i64 = 20;
/// The block's bytes on the device: [`CullBlock`] rounded to std140's 16.
pub const BLOCK_BYTES: usize = 368;

/// Set-0 bindings, the shim's `UboSlots.Cull`, `SsboSlots.Cull*` and `TextureSlots.HiZ` (checked by
/// `cxrs_alloy_cull_abi`).
pub const SLOT_BLOCK: u32 = 3;
pub const SLOT_SRC: u32 = 8;
pub const SLOT_SPHERE: u32 = 9;
pub const SLOT_CMD: u32 = 10;
pub const SLOT_OUT: u32 = 11;
pub const SLOT_COUNT: u32 = 12;
pub const SLOT_KEY: u32 = 13;
pub const SLOT_REJ: u32 = 14;
pub const SLOT_BOX: u32 = 15;
pub const TEX_PYRAMID: u32 = 12;

/// The mirror-plane height that clips nothing: only the planar reflection's dispatch sets one.
pub const NO_CLIP_PLANE: f32 = -1e30;

const LABELS: [&str; 4] =
    ["CullPassVk frustum cull", "CullPassVk back-to-front rank sort", "CullPassVk hi-Z first level", "CullPassVk hi-Z level"];
const OUT_USE: BufferUse = BufferUse::STORAGE.union(BufferUse::INDIRECT).union(BufferUse::COPY_SRC);
const NO_PHASE: [Held; PHASES as usize] = [Held::NONE; PHASES as usize];

/// The `CxCull` block in the GLSL's member order (`cx_cullblk.glsl`; C# mirror `CullBlock`, which
/// `CullBlock.Pin` holds against the GLSL and `cxrs_alloy_cull_abi` against this).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct CullBlock {
    pub vp: [f32; 16],
    pub pyr_vp: [f32; 16],
    /// Six (normal, offset) frustum planes.
    pub planes: [f32; 24],
    pub fog_origin: [f32; 4],
    pub eye: [f32; 4],
    /// The volumetric fog's cull terms (`uFogBank`): the wall's reach base and span, the bank's floor and scale;
    /// zero where the ramp draws the fog, where no player is measured from, or where no wall stands.
    pub fog_bank: [f32; 4],
    pub pyr_size: [f32; 2],
    pub max_lod: f32,
    pub lod_px: f32,
    pub lod_scale: f32,
    pub fog_cull: f32,
    pub clip_z: f32,
    pub draw_n: i32,
    pub hiz: i32,
    pub rej: i32,
    pub compact_below: i32,
    pub no_sort_from: i32,
    pub no_sort_to: i32,
    pub sort_end: i32,
    pub lod_px1: f32,
    pub lod_px2: f32,
    pub hlod_dist: f32,
    pub small_px: f32,
    /// The character thresholds (`lod.charpx1`/`lod.charpx2` under the bias, zero with `lod.chars` off) and
    /// `lod.playerfull`, read against a box's `CULL_BOX_FLAG_*` bits.
    pub char_lod_px1: f32,
    pub char_lod_px2: f32,
    pub player_full: i32,
}

impl CullBlock {
    const ZERO: Self = Self {
        vp: [0.0; 16],
        pyr_vp: [0.0; 16],
        planes: [0.0; 24],
        fog_origin: [0.0; 4],
        eye: [0.0; 4],
        fog_bank: [0.0; 4],
        pyr_size: [0.0; 2],
        max_lod: 0.0,
        lod_px: 0.0,
        lod_scale: 0.0,
        fog_cull: 0.0,
        clip_z: 0.0,
        draw_n: 0,
        hiz: 0,
        rej: 0,
        compact_below: 0,
        no_sort_from: 0,
        no_sort_to: 0,
        sort_end: 0,
        lod_px1: 0.0,
        lod_px2: 0.0,
        hlod_dist: 0.0,
        small_px: 0.0,
        char_lod_px1: 0.0,
        char_lod_px2: 0.0,
        player_full: 0,
    };

    fn spans(&self) -> SortSpans {
        SortSpans {
            compact_below: self.compact_below,
            sort_end: self.sort_end,
            no_sort_from: self.no_sort_from,
            no_sort_to: self.no_sort_to,
        }
    }
}

/// What the cull site stages for a frame (C# mirror `RustAlloyCullStage`): the knob values as the shim read
/// them, so a server's override holds, and the frame's view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct StageArgs {
    pub vp: [f32; 16],
    pub eye: [f32; 3],
    pub lod_scale: f32,
    pub fog_origin: [f32; 3],
    /// The fog's opaque distance; ignored unless [`Self::fog_cull`], and an infinite one culls nothing.
    pub fog_opaque: f32,
    /// `alloy.lod`, `lod.px1`, `lod.px2`, `lod.bias`, `lod.smallpx`, `lod.hlod_dist`.
    pub lod_px: f32,
    pub px1: f32,
    pub px2: f32,
    pub bias: f32,
    pub small_px: f32,
    pub hlod_dist: f32,
    pub draw_n: i32,
    pub groups: i32,
    pub compact_below: i32,
    pub no_sort_from: i32,
    pub no_sort_to: i32,
    /// -1: every batch from [`Self::compact_below`] on sorts.
    pub sort_end: i32,
    /// `lod.charpx1`, `lod.charpx2`.
    pub char_px1: f32,
    pub char_px2: f32,
    /// The fog bank's inputs: the area fog's start (radial) and end, `vfog.haze`, the eye's distance from the
    /// player (negative where the fog is not measured from one), the area's fog intensity and `vfog.top`.
    pub fog_start: f32,
    pub fog_end: f32,
    pub haze: f32,
    pub to_player: f32,
    pub intensity: f32,
    pub top: f32,
    /// Mesh detail is on (`lod`'s master), `lod.hlod`, the fog is radial, the fog culls (`SceneFog.Cull`).
    pub lod_on: u8,
    pub hlod: u8,
    pub radial: u8,
    pub fog_cull: u8,
    /// `lod.chars`, `lod.playerfull`, the volumetric fog draws (`FogVolume.On`), the area has fog.
    pub chars_on: u8,
    pub player_full: u8,
    pub vfog_on: u8,
    pub fog_on: u8,
}

/// The block a frame stages (C# `CullPassVk.Stage`): the spans clamped into the frame, the detail thresholds
/// under the bias, and the planes and fog horizon of the view. No device: the shim keeps a copy for its per-draw
/// detail mirror and hands it back with the frame.
pub fn stage(a: &StageArgs) -> CullBlock {
    let s = sort_spans(a.groups, a.compact_below, a.no_sort_from, a.no_sort_to, a.sort_end);
    let t = mesh_lod_cull_thresholds(
        a.lod_on != 0,
        a.px1,
        a.px2,
        a.chars_on != 0,
        a.player_full != 0,
        a.char_px1,
        a.char_px2,
        a.bias,
    );
    let fog = if a.fog_cull != 0 && a.fog_opaque.is_finite() { a.fog_opaque } else { 0.0 };
    CullBlock {
        vp: a.vp,
        pyr_vp: a.vp,
        planes: planes(&a.vp),
        fog_origin: [a.fog_origin[0], a.fog_origin[1], a.fog_origin[2], if a.radial != 0 { 1.0 } else { 0.0 }],
        eye: [a.eye[0], a.eye[1], a.eye[2], 0.0],
        fog_bank: fog_bank(a),
        lod_px: non_negative(a.lod_px),
        lod_scale: a.lod_scale,
        fog_cull: fog,
        clip_z: NO_CLIP_PLANE,
        draw_n: a.draw_n,
        compact_below: s.compact_below,
        no_sort_from: s.no_sort_from,
        no_sort_to: s.no_sort_to,
        sort_end: s.sort_end,
        lod_px1: t.lod_px1,
        lod_px2: t.lod_px2,
        hlod_dist: if a.hlod != 0 { non_negative(a.hlod_dist) } else { 0.0 },
        small_px: non_negative(a.small_px),
        char_lod_px1: t.char_lod_px1,
        char_lod_px2: t.char_lod_px2,
        player_full: t.player_full,
        ..CullBlock::ZERO
    }
}

/// The cull's height terms under the volumetric fog (`uFogBank`, C# `SceneFog.CullBank` before the port): the
/// wall's reach base and span and the bank's floor and scale, so a draw standing out of the bank is kept as far as it
/// shows. Zero where the volume is off (the ramp draws the fog), where no player is measured from (a NaN distance
/// too), or where no wall stands.
fn fog_bank(a: &StageArgs) -> [f32; 4] {
    if a.vfog_on == 0 || !(a.to_player >= 0.0) {
        return [0.0; 4];
    }
    let on = a.fog_on != 0;
    let r = fog_cull_reach(on, a.fog_start, a.fog_end, a.haze, a.to_player, a.intensity);
    if !(r.span > 0.0) {
        return [0.0; 4];
    }
    let b = fog_bank_for(a.top, on, a.fog_end);
    [r.base, r.span, b.floor, b.scale]
}

fn planes(vp: &[f32; 16]) -> [f32; 24] {
    let mut out = [0.0; 24];
    for (i, p) in cull_extract_frustum_planes(vp).iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&[p.nx, p.ny, p.nz, p.offset]);
    }
    out
}

/// One operation's inputs (C# mirror `RustAlloyCullArgs`). The records come beside it in [`Inputs`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct CullArgs {
    /// [`OP_FRAME`]: the staged block; [`OP_FIX_PHASE`], [`OP_FIX_REDUCE`]: the fixture's.
    pub block: CullBlock,
    /// [`OP_MIRROR`]: the mirrored view, its eye, the plane height and the target's detail scale.
    pub vp: [f32; 16],
    pub eye: [f32; 3],
    pub clip_z: f32,
    pub lod_scale: f32,
    /// Batches and draws of the staged list (zero groups: nothing to cut).
    pub groups: i32,
    pub draw_n: i32,
    /// Bound slots the publish sends, and the tight boxes beside them (0: the cull falls back to the spheres).
    pub sphere_slots: i32,
    pub box_n: i32,
    /// [`OP_FRAME`]: the list's version (-1: unversioned) and the first record of a changed tail.
    pub src_ver: i32,
    pub dirty_from: i32,
    /// [`OP_FIX_PHASE`]: the phase; [`OP_FIX_ASK`]: the ask, 0 or 1.
    pub phase: i32,
    /// [`OP_HIZ`]: the depth's size; [`OP_FIX_PYRAMID`]: the pyramid's.
    pub w: i32,
    pub h: i32,
    pub depth: ImageId,
    pub op: u8,
    pub last_try: u8,
    pub flags: u8,
    pub _pad: u8,
}

/// The records an operation reads: the staged draws, their bounds and tight boxes, and the bound slots that moved
/// since each ring slot was last published.
#[derive(Clone, Copy, Debug, Default)]
pub struct Inputs<'a> {
    pub src: &'a [u8],
    pub sph: &'a [u8],
    pub boxes: &'a [u8],
    pub prev: &'a [i32],
    pub curr: &'a [i32],
}

/// What an operation answers (C# mirror `RustAlloyCullOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct CullOut {
    /// A [`crate::status`] code: [`status::IDLE`] when nothing was recorded (`ok` then says why).
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: the slots wanted, a bit each.
    pub need: u8,
    /// The operation's answer: it ran (a frame or publish false means the device refused a buffer).
    pub ok: u8,
    pub _pad: u8,
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
    pub binds: i32,
    pub _pad2: i32,
    /// [`status::NEED_ROOM`]: the size of the object refused.
    pub room: i64,
    pub view: CullView,
}

/// The pass's published state (C# mirror `RustAlloyCullView`): the buffers the passes draw from and the flags
/// the frame branches on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct CullView {
    /// The bounds generation most recently published, and its slot count.
    pub sph: BufferId,
    pub boxes: BufferId,
    pub sph_slots: i32,
    /// Per phase: the five-word draw commands, the compacted draw-to-record order, the survivors per batch.
    pub cmd: [BufferId; 4],
    pub slot: [BufferId; 4],
    pub cnt: [BufferId; 4],
    pub ran: u8,
    pub retest_pending: u8,
    pub failed: u8,
    pub mirror_asked: u8,
    /// The four stages and the constant resources stand.
    pub ready: u8,
    pub _pad: [u8; 7],
}

/// One phase's dispatches, resolved before the recording.
#[derive(Clone, Copy)]
struct PhaseCmds {
    block: [u8; BLOCK_BYTES],
    hiz: bool,
    sph: BufferId,
    boxes: BufferId,
    cull: PipelineId,
    sort: Option<PipelineId>,
    count_bytes: i64,
    groups1d: i32,
    cmd: BufferId,
    slot: BufferId,
    cnt: BufferId,
    pyramid: ImageId,
}

/// What a publish sends to ring slot `at`: each table whole or by what moved.
#[derive(Clone, Copy)]
struct Publish {
    at: usize,
    n: usize,
    /// The caller's tight boxes sent; the slots past them go up zeroed.
    copied: usize,
    full_sph: bool,
    full_box: bool,
    /// The caller's boxes cover every slot (else the box table goes up zeroed past them).
    boxed: bool,
    /// The moved slots sit sorted in the scratch, this many; none: scan every slot against the mirror.
    listed: Option<usize>,
    /// A delta publish keeps the ring slot's mirrors; a full one leaves them unseeded, as the C# did.
    mirror: bool,
}

/// Everything the cull holds on one device; replaced whole when the device is.
pub struct CullState {
    key: usize,
    prog: [Program; 4],
    /// The pipelines or constants were refused, or the on-device check disagreed: Alloy has failed, loudly.
    failed: bool,
    live: bool,
    ubo: Held,
    stand: ImageId,
    src: Held,
    sort_key: Held,
    rej: Held,
    /// The bounds as a two-generation ring: a build publishes into `sph_at` and the shadow bake, recorded ahead of
    /// the next build, reads the slot as it stands then. `slots` is each slot's published count.
    sph: [Held; 2],
    boxes: [Held; 2],
    slots: [i32; 2],
    /// Per ring slot, what the device holds, so an overflowed dirty list still sends only the runs that moved.
    sph_mirror: [Vec<u8>; 2],
    box_mirror: [Vec<u8>; 2],
    sph_valid: [bool; 2],
    box_valid: [bool; 2],
    sph_at: usize,
    /// Bounds buffers a growth replaced: a recording earlier in the frame named them. Dropped at the next publish.
    sph_retired: BufferId,
    box_retired: BufferId,
    cmd: [Held; PHASES as usize],
    slot: [Held; PHASES as usize],
    cnt: [Held; PHASES as usize],
    /// A mirror asked for its set: a session with no planar reflection never buys one.
    mirror_asked: bool,
    /// The max-depth pyramid (R32F, half the depth, down to 1x1), the one a resize replaced, and its terms.
    pyr: ImageId,
    pyr_retired: ImageId,
    pyr_w: i32,
    pyr_h: i32,
    pyr_levels: i32,
    src_half: [f32; 2],
    pyr_vp: [f32; 16],
    /// The pyramid is this frame's (`fresh`) or a prior frame's (`stale`).
    stale: bool,
    fresh: bool,
    retest_pending: bool,
    pyr_moves: i32,
    last_src_ver: i32,
    last_src_n: i32,
    run_groups: i32,
    ran: bool,
    block: CullBlock,
    scratch: [i32; DIRTY_SCRATCH as usize],
}

impl CullState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            prog: [Program::Wanted, Program::Wanted, Program::Wanted, Program::Wanted],
            failed: false,
            live: false,
            ubo: Held::NONE,
            stand: ImageId::NULL,
            src: Held::NONE,
            sort_key: Held::NONE,
            rej: Held::NONE,
            sph: [Held::NONE; 2],
            boxes: [Held::NONE; 2],
            slots: [0; 2],
            sph_mirror: [Vec::new(), Vec::new()],
            box_mirror: [Vec::new(), Vec::new()],
            sph_valid: [false; 2],
            box_valid: [false; 2],
            sph_at: 0,
            sph_retired: BufferId::NULL,
            box_retired: BufferId::NULL,
            cmd: NO_PHASE,
            slot: NO_PHASE,
            cnt: NO_PHASE,
            mirror_asked: false,
            pyr: ImageId::NULL,
            pyr_retired: ImageId::NULL,
            pyr_w: 0,
            pyr_h: 0,
            pyr_levels: 0,
            src_half: [0.0; 2],
            pyr_vp: [0.0; 16],
            stale: false,
            fresh: false,
            retest_pending: false,
            pyr_moves: 0,
            last_src_ver: -1,
            last_src_n: 0,
            run_groups: 0,
            ran: false,
            block: CullBlock::ZERO,
            scratch: [0; DIRTY_SCRATCH as usize],
        }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: nothing held is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            *self = Self::fresh(0);
        }
    }

    /// Loads one stage from the shim's SPIR-V. The stages are embedded (no override), so every load is the last: a
    /// refusal fails the cull, said once.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, spirv: &[u8]) -> u8 {
        self.adopt(dev.key());
        let Some(prog) = self.prog.get_mut(slot as usize) else { return status::BAD_SLOT };
        let code = crate::device::load_program(dev, prog, ProgramKind::Compute, spirv, &[], LABELS[slot as usize]);
        if code != 0 {
            self.refused();
        }
        code
    }

    fn refused(&mut self) {
        if !self.failed {
            self.failed = true;
            global_always("CullPassVk: the device REFUSED the cull's pipelines or constants (logged above)");
        }
    }

    /// The shim's on-device check disagreed with its reference list: the cull fails on this device.
    pub fn fail(&mut self, dev: &impl PassDevice) {
        self.adopt(dev.key());
        self.failed = true;
    }

    /// Runs one operation, recording into the shared encoder for the shim to splice in.
    pub fn record(&mut self, dev: &impl PassDevice, a: &CullArgs, inp: &Inputs, out: &mut CullOut) {
        *out = CullOut::default();
        self.adopt(dev.key());
        let last_try = a.last_try != 0;
        let r = if self.failed {
            Err(Stop::Failed)
        } else {
            match a.op {
                OP_ENSURE => self.ensure(dev, last_try).map(|_| 0),
                OP_FRAME => self.frame(dev, a, inp, last_try, out),
                OP_RETEST => self.retest(a, out),
                OP_COLOUR => self.colour(a, out),
                OP_MIRROR => self.mirror(a, out),
                OP_HIZ => self.hiz(dev, a, last_try, out),
                OP_PUBLISH => self.publish_alone(dev, a, inp, last_try),
                OP_FIX_UPLOAD => self.fix_upload(dev, a, inp, last_try),
                OP_FIX_PHASE => self.fix_phase(a, out),
                OP_FIX_REDUCE => self.fix_reduce(a, out),
                OP_FIX_PYRAMID => match self.ensure_pyramid(dev, a.w, a.h, last_try) {
                    Ok(true) => Ok(0),
                    Ok(false) => Err(Stop::Idle(false)),
                    Err(s) => Err(s),
                },
                OP_FIX_ASK => {
                    self.ask(dev, a);
                    Ok(0)
                }
                OP_FIX_CLEAR => {
                    (self.fresh, self.stale, self.retest_pending) = (false, false, false);
                    Ok(0)
                }
                _ => Err(Stop::Failed),
            }
        };
        match r {
            Ok(bytes) => {
                out.ok = 1;
                if bytes == 0 {
                    out.status = status::IDLE;
                } else {
                    out.status = status::RECORDED;
                    out.bytes = bytes as i32;
                }
            }
            Err(Stop::Idle(ok)) => {
                out.status = status::IDLE;
                out.ok = u8::from(ok);
            }
            Err(Stop::Room(bytes)) => {
                out.status = status::NEED_ROOM;
                out.room = bytes;
            }
            Err(Stop::Programs(need)) => {
                out.status = status::NEED_PROGRAMS;
                out.need = need;
            }
            Err(Stop::Failed) => out.status = status::FAILED,
        }
        out.view = self.published();
    }

    /// The published state, read once per operation by the shim.
    pub fn published(&self) -> CullView {
        let ids = |h: &[Held; PHASES as usize]| [h[0].id, h[1].id, h[2].id, h[3].id];
        CullView {
            sph: self.sph[self.sph_at].id,
            boxes: self.boxes[self.sph_at].id,
            sph_slots: self.slots[self.sph_at],
            cmd: ids(&self.cmd),
            slot: ids(&self.slot),
            cnt: ids(&self.cnt),
            ran: u8::from(self.ran),
            retest_pending: u8::from(self.retest_pending),
            failed: u8::from(self.failed),
            mirror_asked: u8::from(self.mirror_asked),
            ready: u8::from(self.prog.iter().all(|p| p.id().is_some()) && !self.ubo.id.is_null() && !self.stand.is_null()),
            _pad: [0; 7],
        }
    }

    /// The block buffer and the pyramid's 1x1 stand-in (the cull names the sampler whether or not it tests
    /// occlusion, and Vulkan wants every descriptor written), then the stages.
    fn ensure(&mut self, dev: &impl PassDevice, last_try: bool) -> Result<(), Stop> {
        match self.ubo.grow(dev, BLOCK_BYTES as i64, BufferUse::UNIFORM, MemoryKind::Upload, "cull block", last_try) {
            Ok(_) => {}
            Err((Made::Room, b)) => return Err(Stop::Room(b)),
            Err((Made::Refused, _)) => {
                self.refused();
                return Err(Stop::Failed);
            }
        }
        if self.stand.is_null() {
            let d = r32f(1, 1, 1, ImageUse::SAMPLED);
            match dev.image(&d, "cull pyramid stand-in", "", last_try) {
                Ok(id) => self.stand = id,
                Err(r) => {
                    if let Made::Room = Made::of(r, last_try) {
                        return Err(Stop::Room(4));
                    }
                    self.refused();
                    return Err(Stop::Failed);
                }
            }
        }
        let need = self.wanted();
        if need != 0 {
            return Err(Stop::Programs(need));
        }
        Ok(())
    }

    fn wanted(&self) -> u8 {
        let mut need = 0;
        for (i, p) in self.prog.iter().enumerate() {
            if matches!(p, Program::Wanted) {
                need |= 1 << i;
            }
        }
        need
    }

    fn program(&self, slot: u8) -> Result<PipelineId, Stop> {
        match self.prog[slot as usize] {
            Program::Ready(p) => Ok(p),
            Program::Wanted => Err(Stop::Programs(self.wanted())),
            Program::Refused => Err(Stop::Failed),
        }
    }

    /// A frame (C# `CullPassVk.Record`): the pyramid's move-backs followed, the staged bounds published, the list
    /// sent, and the prepass set against last frame's pyramid. Not ok when the device refused a buffer: the frame
    /// has no other visibility test.
    fn frame(&mut self, dev: &impl PassDevice, a: &CullArgs, inp: &Inputs, last_try: bool, out: &mut CullOut) -> Result<usize, Stop> {
        self.ensure(dev, last_try)?;
        (self.ran, self.fresh, self.retest_pending) = (false, false, false);
        follow(dev, &mut self.pyr_moves, self.pyr, &mut self.stale);
        let first = a.flags & FLAG_FIRST != 0;
        let publish = if a.flags & FLAG_PUBLISH != 0 {
            let full = a.flags & FLAG_FULL != 0;
            match self.plan_publish(dev, a, inp, first, Some(full), last_try) {
                Ok(p) => Some(p),
                Err(Stop::Idle(_)) => {
                    global_always("CullPassVk: the device REFUSED the cull bounds buffer -- no visibility test and no shadow bounds");
                    return Err(Stop::Idle(false));
                }
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        let (groups_n, draw_n) = (a.groups, a.draw_n);
        let cull = if groups_n > 0 && draw_n > 0 { Some(self.program(SLOT_CULL)?) } else { None };
        let src = if cull.is_some() { inp.src.get(..draw_n as usize * SRC_BYTES).ok_or(Stop::Failed)? } else { &[][..] };
        let upload = match cull {
            Some(_) => Some(self.grow_lists(dev, groups_n, draw_n, last_try)?),
            None => None,
        };
        let from = upload.map(|_| src_from(a.src_ver, self.src.fresh, self.last_src_ver, self.last_src_n, draw_n, a.dirty_from));
        let mut prepass = None;
        let mut block = a.block;
        if cull.is_some() {
            let occlude = a.flags & FLAG_OCCLUDE != 0;
            let mut p = self.phase_cmds(PHASE_PREPASS, groups_n, &mut block, occlude && a.flags & FLAG_RETEST != 0)?;
            // the set reads the generation this frame publishes, as the C# flipped the ring before it
            if let Some(publish) = publish {
                (p.sph, p.boxes) = (self.sph[publish.at].id, self.boxes[publish.at].id);
            }
            prepass = Some(p);
        }
        let n = encoded::record(|e| {
            if let Some(p) = publish {
                self.send_publish(e, &p, inp);
            }
            if let Some(from) = from {
                self.send_lists(e, src, from);
            }
            if let Some(p) = &prepass {
                emit_phase(e, self, p);
            }
        });
        let Some(n) = n else {
            self.sph_valid = [false; 2];
            self.box_valid = [false; 2];
            return Err(Stop::Failed);
        };
        if let Some(p) = publish {
            self.commit_publish(&p);
        }
        if upload.is_some() {
            self.lists_landed(a.src_ver, draw_n);
        }
        if let Some(p) = &prepass {
            self.retest_pending = p.hiz;
            self.block = block;
            self.run_groups = groups_n;
            self.ran = true;
            out.binds = binds(p);
            if !self.live {
                self.live = true;
                say_live(draw_n, groups_n, a.flags & FLAG_OCCLUDE != 0);
            }
        }
        Ok(n)
    }

    fn retest(&mut self, a: &CullArgs, out: &mut CullOut) -> Result<usize, Stop> {
        if !self.ran || !self.retest_pending {
            return Err(Stop::Idle(false));
        }
        let mut b = self.block;
        let p = self.phase_cmds(PHASE_RETEST, self.run_groups, &mut b, a.flags & FLAG_OCCLUDE != 0)?;
        self.block = b;
        self.send_phase(&p, out)
    }

    fn colour(&mut self, a: &CullArgs, out: &mut CullOut) -> Result<usize, Stop> {
        if !self.ran {
            return Err(Stop::Idle(false));
        }
        let mut b = self.block;
        let p = self.phase_cmds(cx_core::alloy::pass::cull::PHASE_COLOUR, self.run_groups, &mut b, a.flags & FLAG_OCCLUDE != 0)?;
        self.block = b;
        self.send_phase(&p, out)
    }

    /// The mirror's set: this frame's list against the mirrored view from its own eye, everything wholly below the
    /// plane dropped, the sub-pixel test at the target's scale, and no fog horizon (the real camera's would be
    /// measured from the wrong side). Not ok: draw the staged list -- also the first mirror frame of a session, the
    /// one whose ask buys the set the next upload makes.
    fn mirror(&mut self, a: &CullArgs, out: &mut CullOut) -> Result<usize, Stop> {
        if !self.ran {
            return Err(Stop::Idle(false));
        }
        self.mirror_asked = true;
        if self.cmd[PHASE_MIRROR as usize].id.is_null() {
            return Err(Stop::Idle(false));
        }
        let mut b = self.block;
        b.vp = a.vp;
        b.pyr_vp = a.vp;
        b.eye = [a.eye[0], a.eye[1], a.eye[2], 0.0];
        b.clip_z = a.clip_z;
        b.lod_scale = non_negative(a.lod_scale);
        b.fog_cull = 0.0;
        b.planes = planes(&a.vp);
        let p = self.phase_cmds(PHASE_MIRROR, self.run_groups, &mut b, false)?;
        self.send_phase(&p, out)
    }

    /// The pyramid off this frame's prepass depth: this frame's for the retest and colour sets, next frame's stale
    /// one for its prepass. Nothing when the cull did not run or the occlusion test is off.
    fn hiz(&mut self, dev: &impl PassDevice, a: &CullArgs, last_try: bool, out: &mut CullOut) -> Result<usize, Stop> {
        if a.flags & FLAG_FIRST != 0 && !self.pyr_retired.is_null() {
            dev.drop_image(self.pyr_retired);
            self.pyr_retired = ImageId::NULL;
        }
        if !self.ran || a.flags & FLAG_OCCLUDE == 0 {
            return Err(Stop::Idle(false));
        }
        let (first, next) = (self.program(SLOT_HIZ_FIRST)?, self.program(SLOT_HIZ)?);
        if !self.ensure_pyramid(dev, a.w / 2, a.h / 2, last_try)? {
            return Err(Stop::Idle(false));
        }
        let n = self.send_reduce(a.depth, first, next).ok_or(Stop::Failed)?;
        self.src_half = [a.w as f32 * 0.5, a.h as f32 * 0.5];
        (self.fresh, self.stale) = (true, true);
        self.pyr_vp = self.block.vp;
        out.binds = self.pyr_levels;
        Ok(n)
    }

    fn publish_alone(&mut self, dev: &impl PassDevice, a: &CullArgs, inp: &Inputs, last_try: bool) -> Result<usize, Stop> {
        let p = self.plan_publish(dev, a, inp, a.flags & FLAG_FIRST != 0, None, last_try)?;
        let n = encoded::record(|e| self.send_publish(e, &p, inp)).ok_or(Stop::Failed)?;
        self.commit_publish(&p);
        Ok(n)
    }

    fn fix_upload(&mut self, dev: &impl PassDevice, a: &CullArgs, inp: &Inputs, last_try: bool) -> Result<usize, Stop> {
        let Some(src) = inp.src.get(..a.draw_n.max(0) as usize * SRC_BYTES) else { return Err(Stop::Failed) };
        self.grow_lists(dev, a.groups, a.draw_n, last_try)?;
        let n = encoded::record(|e| self.send_lists(e, src, 0)).ok_or(Stop::Failed)?;
        self.lists_landed(-1, a.draw_n);
        Ok(n)
    }

    fn fix_phase(&mut self, a: &CullArgs, out: &mut CullOut) -> Result<usize, Stop> {
        if !(0..PHASES).contains(&a.phase) {
            return Err(Stop::Failed);
        }
        let mut b = a.block;
        let p = self.phase_cmds(a.phase, a.groups, &mut b, a.flags & FLAG_OCCLUDE != 0)?;
        if a.phase == PHASE_PREPASS {
            self.retest_pending = p.hiz;
        }
        self.send_phase(&p, out)
    }

    fn fix_reduce(&mut self, a: &CullArgs, out: &mut CullOut) -> Result<usize, Stop> {
        let (first, next) = (self.program(SLOT_HIZ_FIRST)?, self.program(SLOT_HIZ)?);
        if self.pyr.is_null() {
            return Err(Stop::Idle(false));
        }
        let n = self.send_reduce(a.depth, first, next).ok_or(Stop::Failed)?;
        let stale = a.flags & FLAG_STALE != 0;
        (self.fresh, self.stale) = (!stale, stale);
        self.pyr_vp = a.block.vp;
        out.binds = self.pyr_levels;
        Ok(n)
    }

    /// The fixture's mirror ask: set to `a.phase`, and the mirror's set dropped when asked to.
    fn ask(&mut self, dev: &impl PassDevice, a: &CullArgs) {
        self.mirror_asked = a.phase != 0;
        if a.flags & FLAG_DROP_MIRROR != 0 {
            let m = PHASE_MIRROR as usize;
            for h in [&mut self.cmd[m], &mut self.slot[m], &mut self.cnt[m]] {
                if !h.id.is_null() {
                    dev.drop_buffer(h.id);
                }
                *h = Held::NONE;
            }
        }
    }

    /// The pyramid at `w` x `h` (each at least 1), remade (and no longer stale) on a resize; the old one is
    /// retired, since this frame's prepass bound it. False when the device refused it.
    fn ensure_pyramid(&mut self, dev: &impl PassDevice, w: i32, h: i32, last_try: bool) -> Result<bool, Stop> {
        let (w, h) = (w.max(1), h.max(1));
        if !self.pyr.is_null() && w == self.pyr_w && h == self.pyr_h {
            return Ok(true);
        }
        if !self.pyr.is_null() {
            if !self.pyr_retired.is_null() {
                dev.drop_image(self.pyr_retired);
            }
            self.pyr_retired = self.pyr;
        }
        self.pyr = ImageId::NULL;
        (self.pyr_w, self.pyr_h, self.pyr_levels) = (0, 0, 0);
        self.stale = false;
        self.src_half = [0.0; 2];
        let levels = pyramid_levels(w, h);
        let d = r32f(w, h, levels, ImageUse::SAMPLED.union(ImageUse::STORAGE));
        match dev.image(&d, "cull hi-Z pyramid", "", last_try) {
            Ok(id) => {
                self.pyr = id;
                (self.pyr_w, self.pyr_h, self.pyr_levels) = (w, h, levels);
                Ok(true)
            }
            Err(r) => match Made::of(r, last_try) {
                Made::Room => Err(Stop::Room(w as i64 * h as i64 * 4)),
                Made::Refused => Ok(false),
            },
        }
    }

    /// Every level of the pyramid from `depth`: level 0 off its sampled view, each next one off the one above.
    fn send_reduce(&self, depth: ImageId, first: PipelineId, next: PipelineId) -> Option<usize> {
        let (pyr, levels, w, h) = (self.pyr, self.pyr_levels, self.pyr_w, self.pyr_h);
        encoded::record(|e| {
            for i in 0..levels {
                let (lw, lh) = (level_side(w, i), level_side(h, i));
                let at = |slot, mip| ImageBinding { slot, image: pyr, mip, ..ImageBinding::default() };
                let src = [ImageBinding { slot: 0, image: depth, ..ImageBinding::default() }];
                let (sampled, images): (&[ImageBinding], [ImageBinding; 2]) =
                    if i == 0 { (&src, [at(0, 0), at(0, 0)]) } else { (&[], [at(0, i), at(1, i - 1)]) };
                e.set_pipeline(if i == 0 { first } else { next });
                let n = if i == 0 { 1 } else { 2 };
                e.bind_set(0, &Bindings { uniforms: &[], storage: &[], sampled, storage_images: &images[..n] });
                e.dispatch(hiz_groups(lw), hiz_groups(lh), 1);
            }
        })
    }

    /// Every phase's set and the shared buffers sized for `draw_n` draws in `groups_n` batches; the mirror's
    /// only once asked for. A refused buffer forgets the last upload.
    fn grow_lists(&mut self, dev: &impl PassDevice, groups_n: i32, draw_n: i32, last_try: bool) -> Result<(), Stop> {
        let r = self.try_grow_lists(dev, groups_n, draw_n, last_try);
        if let Err((Made::Refused, _)) = r {
            (self.last_src_ver, self.last_src_n) = (-1, 0);
        }
        r.map_err(Stop::from)
    }

    fn try_grow_lists(&mut self, dev: &impl PassDevice, groups_n: i32, draw_n: i32, last_try: bool) -> Result<(), (Made, i64)> {
        let (draws, words) = (draw_n.max(0) as i64, groups_n.max(0) as i64 * 4);
        self.src.grow(dev, draws * SRC_BYTES as i64, BufferUse::STORAGE, MemoryKind::Upload, "cull source", last_try)?;
        for p in 0..phases_held(self.mirror_asked) as usize {
            self.cmd[p].grow(dev, draws * CMD_BYTES, OUT_USE, MemoryKind::Device, "cull commands", last_try)?;
            self.slot[p].grow(dev, draws * 4, OUT_USE, MemoryKind::Device, "cull slots", last_try)?;
            self.cnt[p].grow(dev, words, OUT_USE, MemoryKind::Device, "cull counts", last_try)?;
        }
        self.sort_key.grow(dev, draws * 4, BufferUse::STORAGE, MemoryKind::Device, "cull sort keys", last_try)?;
        self.rej.grow(dev, draws * 4, BufferUse::STORAGE, MemoryKind::Device, "cull hi-Z verdicts", last_try)?;
        Ok(())
    }

    /// The list from record `from` on (nothing at `src`'s end), and every new set zeroed.
    fn send_lists(&self, e: &mut Encoder, src: &[u8], from: i32) {
        let at = from as usize * SRC_BYTES;
        if at < src.len() {
            e.update_buffer(self.src.id, at as i64, &src[at..]);
        }
        for h in self.cmd.iter().chain(&self.slot).chain(&self.cnt).chain([&self.sort_key, &self.rej]) {
            if !h.id.is_null() {
                h.zero_if_fresh(e);
            }
        }
    }

    fn lists_landed(&mut self, ver: i32, draw_n: i32) {
        for h in self.cmd.iter_mut().chain(&mut self.slot).chain(&mut self.cnt).chain([&mut self.sort_key, &mut self.rej, &mut self.src]) {
            h.fresh = false;
        }
        (self.last_src_ver, self.last_src_n) = (ver, draw_n);
    }

    /// One phase's dispatches, resolved (C# `CullPassVk.Phase`): the prepass tests the prior pyramid in its own
    /// clip space and marks its rejects, the retest reads those marks, and the later sets test this frame's
    /// pyramid when there is one and `occlude`. `b` takes the phase's terms.
    fn phase_cmds(&self, p: i32, groups_n: i32, b: &mut CullBlock, occlude: bool) -> Result<PhaseCmds, Stop> {
        let cull = self.program(SLOT_CULL)?;
        let sort = self.program(SLOT_SORT)?;
        let at = p as usize;
        if self.cmd[at].id.is_null() || self.src.id.is_null() {
            return Err(Stop::Idle(false));
        }
        let hiz = phase_hiz(p, occlude, !self.pyr.is_null(), self.stale, self.fresh);
        b.rej = phase_rej(p);
        b.hiz = i32::from(hiz);
        b.pyr_vp = if hiz && p == PHASE_PREPASS { self.pyr_vp } else { b.vp };
        b.pyr_size = [
            if self.src_half[0] > 0.0 { self.src_half[0] } else { self.pyr_w as f32 },
            if self.src_half[1] > 0.0 { self.src_half[1] } else { self.pyr_h as f32 },
        ];
        b.max_lod = (self.pyr_levels - 1).max(0) as f32;
        let sorts = p != PHASE_RETEST && has_sorted_batches(&b.spans(), groups_n);
        Ok(PhaseCmds {
            block: padded(b),
            hiz,
            sph: self.sph[self.sph_at].id,
            boxes: self.boxes[self.sph_at].id,
            cull,
            sort: if sorts { Some(sort) } else { None },
            count_bytes: groups_n.max(0) as i64 * 4,
            groups1d: groups(b.draw_n.max(0)),
            cmd: self.cmd[at].id,
            slot: self.slot[at].id,
            cnt: self.cnt[at].id,
            pyramid: if hiz { self.pyr } else { self.stand },
        })
    }

    fn send_phase(&self, p: &PhaseCmds, out: &mut CullOut) -> Result<usize, Stop> {
        let n = encoded::record(|e| emit_phase(e, self, p)).ok_or(Stop::Failed)?;
        out.binds = binds(p);
        Ok(n)
    }

    /// The bounds' ring slot for this publish, grown; the replaced buffers retired (the bake recorded earlier this
    /// frame names them), and the last publish's retired ones dropped on an operation's first try. `delta`:
    /// whether the caller's moved slots overflowed, or None for a full publish. Idle(false) when refused.
    fn plan_publish(
        &mut self,
        dev: &impl PassDevice,
        a: &CullArgs,
        inp: &Inputs,
        first: bool,
        delta: Option<bool>,
        last_try: bool,
    ) -> Result<Publish, Stop> {
        if first {
            for id in [&mut self.sph_retired, &mut self.box_retired] {
                if !id.is_null() {
                    dev.drop_buffer(*id);
                    *id = BufferId::NULL;
                }
            }
        }
        let n = a.sphere_slots.max(0) as usize;
        if inp.sph.len() < n * SPHERE_BYTES {
            return Err(Stop::Failed);
        }
        let copied = (a.box_n.max(0) as usize).min(n).min(inp.boxes.len() / BOX_BYTES);
        let boxed = n > 0 && copied == n;
        let at = self.sph_at ^ 1;
        let sph_bytes = (n * SPHERE_BYTES) as i64;
        let box_bytes = (n.max(1) * BOX_BYTES) as i64;
        let sph = retiring(&mut self.sph[at], &mut self.sph_retired, dev, sph_bytes, "cull bounds", last_try);
        let boxes = sph.and_then(|_| retiring(&mut self.boxes[at], &mut self.box_retired, dev, box_bytes, "cull boxes", last_try));
        if let Err((m, bytes)) = boxes {
            self.slots[at] = 0;
            self.sph_valid[at] = false;
            self.box_valid[at] = false;
            return Err(match m {
                Made::Room => Stop::Room(bytes),
                Made::Refused => Stop::Idle(false),
            });
        }
        let ni = n as i32;
        let Some(overflow) = delta else {
            return Ok(Publish { at, n, copied, full_sph: true, full_box: true, boxed, listed: Some(0), mirror: false });
        };
        let full_sph = self.sph[at].fresh || self.slots[at] < ni || !self.sph_valid[at] || self.sph_mirror[at].len() < n * SPHERE_BYTES;
        let full_box = !boxed
            || self.boxes[at].fresh
            || self.slots[at] < ni
            || !self.box_valid[at]
            || self.box_mirror[at].len() < n * BOX_BYTES;
        let total = inp.prev.len() + inp.curr.len();
        let listed = if !overflow && total <= DIRTY_SCRATCH as usize {
            let idx = &mut self.scratch[..total];
            idx[..inp.prev.len()].copy_from_slice(inp.prev);
            idx[inp.prev.len()..].copy_from_slice(inp.curr);
            idx.sort_unstable();
            Some(total)
        } else {
            None
        };
        // the mirrors grow only with the table, never per frame
        for (m, stride, full) in [(&mut self.sph_mirror[at], SPHERE_BYTES, full_sph), (&mut self.box_mirror[at], BOX_BYTES, full_box && boxed)] {
            if full && m.len() < n * stride {
                let want = n.max(256).max(m.len() / stride * 2) * stride;
                m.resize(want, 0);
            }
        }
        Ok(Publish { at, n, copied, full_sph, full_box, boxed, listed, mirror: true })
    }

    fn send_publish(&mut self, e: &mut Encoder, p: &Publish, inp: &Inputs) {
        let (sb, bb) = (p.n * SPHERE_BYTES, p.n * BOX_BYTES);
        let (sph, boxes) = (&inp.sph[..sb], &inp.boxes[..p.copied * BOX_BYTES]);
        let (sbuf, bbuf) = (self.sph[p.at].id, self.boxes[p.at].id);
        if p.full_sph {
            if sb > 0 {
                e.update_buffer(sbuf, 0, sph);
            }
            if p.mirror {
                self.sph_mirror[p.at][..sb].copy_from_slice(sph);
            }
        }
        if p.full_box {
            if p.copied == 0 {
                // no tight boxes from the caller: zeroed, and the cull falls back to the spheres
                e.zero_buffer(bbuf, 0, bb.max(BOX_BYTES) as i64);
            } else {
                e.update_buffer(bbuf, 0, boxes);
                if p.copied < p.n {
                    e.zero_buffer(bbuf, boxes.len() as i64, (bb - boxes.len()) as i64);
                }
            }
            if p.boxed && p.mirror {
                self.box_mirror[p.at][..bb].copy_from_slice(boxes);
            }
        }
        if p.full_sph && p.full_box {
            return;
        }
        let listed = p.listed.map(|k| &self.scratch[..k]);
        if !p.full_sph {
            upload_moved(e, sbuf, sph, &mut self.sph_mirror[p.at][..sb], SPHERE_BYTES, listed);
        }
        if !p.full_box {
            upload_moved(e, bbuf, boxes, &mut self.box_mirror[p.at][..bb], BOX_BYTES, listed);
        }
    }

    fn commit_publish(&mut self, p: &Publish) {
        self.sph[p.at].fresh = false;
        self.boxes[p.at].fresh = false;
        self.sph_valid[p.at] = p.mirror;
        self.box_valid[p.at] = p.mirror && p.boxed;
        self.slots[p.at] = p.n as i32;
        self.sph_at = p.at;
    }
}

/// One move-back follow of `pyr` on the counter `seen`: a pyramid moved back to device memory holds nothing, so
/// the prior frame's is no longer `stale` (tested against). The frame's own and, on a caller's pyramid and counter,
/// the move-back golden's. True when it moved back.
pub fn follow(dev: &impl PassDevice, seen: &mut i32, pyr: ImageId, stale: &mut bool) -> bool {
    if pyr.is_null() || !dev.moved_back(seen, &[pyr]) {
        return false;
    }
    *stale = false;
    true
}

/// Grows a ring slot's buffer, retiring rather than dropping what it held: the bake recorded earlier this frame
/// names it. A retry after a refused remake finds nothing to retire.
fn retiring(
    h: &mut Held,
    retired: &mut BufferId,
    dev: &impl PassDevice,
    bytes: i64,
    label: &str,
    last_try: bool,
) -> Result<(), (Made, i64)> {
    if !h.id.is_null() && bytes <= h.cap {
        return Ok(());
    }
    if !h.id.is_null() {
        if !retired.is_null() {
            dev.drop_buffer(*retired);
        }
        *retired = h.id;
        h.id = BufferId::NULL;
    }
    h.grow(dev, bytes, BufferUse::STORAGE, MemoryKind::Upload, label, last_try).map(|_| ())
}

/// Sends the records of `now` that differ from `was`, in runs that bridge up to [`BOUNDS_GAP`] unchanged ones,
/// and brings `was` level. `listed` (ascending, repeats and strays allowed) are the only slots looked at; None
/// scans every slot. The gap alone bounds the runs: a busy frame sends what moved, never the rest of the table.
/// Returns the records sent.
pub fn upload_moved(e: &mut Encoder, dst: BufferId, now: &[u8], was: &mut [u8], stride: usize, listed: Option<&[i32]>) -> usize {
    let n = now.len() / stride;
    let gap = BOUNDS_GAP as usize;
    let same = |was: &[u8], s: usize| now[s * stride..(s + 1) * stride] == was[s * stride..(s + 1) * stride];
    let (mut first, mut last): (Option<usize>, Option<usize>) = (None, None);
    let (mut k, mut sent) = (0usize, 0usize);
    loop {
        let slot = match listed {
            None => {
                let mut s = k;
                while s < n && same(was, s) {
                    s += 1;
                }
                k = s + 1;
                s
            }
            Some(l) if k < l.len() => {
                let s = l[k];
                k += 1;
                if s < 0 || last == Some(s as usize) {
                    continue;
                }
                let s = s as usize;
                if s < n && same(was, s) {
                    continue;
                }
                s.min(n)
            }
            Some(_) => n,
        };
        if let (Some(f), Some(l)) = (first, last) {
            if slot >= n || slot > l + 1 + gap {
                let (a, b) = (f * stride, (l + 1) * stride);
                was[a..b].copy_from_slice(&now[a..b]);
                e.update_buffer(dst, a as i64, &now[a..b]);
                sent += l + 1 - f;
                first = None;
            }
        }
        if slot >= n {
            return sent;
        }
        if first.is_none() {
            first = Some(slot);
        }
        last = Some(slot);
    }
}

/// One phase's set: the counts zeroed, the block sent, the cull over every draw, then the rank sort when a batch
/// in the set sorts (the backend's barrier after a dispatch orders the keys it reads).
fn emit_phase(e: &mut Encoder, s: &CullState, p: &PhaseCmds) {
    let at = |slot, buffer| BufferBinding { slot, buffer, offset: 0, bytes: 0 };
    let ubo = [at(SLOT_BLOCK, s.ubo.id)];
    e.zero_buffer(p.cnt, 0, p.count_bytes);
    e.update_buffer(s.ubo.id, 0, &p.block);
    e.set_pipeline(p.cull);
    let storage = [
        at(SLOT_SRC, s.src.id),
        at(SLOT_SPHERE, p.sph),
        at(SLOT_CMD, p.cmd),
        at(SLOT_OUT, p.slot),
        at(SLOT_COUNT, p.cnt),
        at(SLOT_KEY, s.sort_key.id),
        at(SLOT_REJ, s.rej.id),
        at(SLOT_BOX, p.boxes),
    ];
    let pyr = [ImageBinding { slot: TEX_PYRAMID, image: p.pyramid, ..ImageBinding::default() }];
    e.bind_set(0, &Bindings { uniforms: &ubo, storage: &storage, sampled: &pyr, storage_images: &[] });
    e.dispatch(p.groups1d, 1, 1);
    if let Some(sort) = p.sort {
        let storage = [at(SLOT_SRC, s.src.id), at(SLOT_CMD, p.cmd), at(SLOT_OUT, p.slot), at(SLOT_KEY, s.sort_key.id)];
        e.set_pipeline(sort);
        e.bind_set(0, &Bindings { uniforms: &ubo, storage: &storage, sampled: &[], storage_images: &[] });
        e.dispatch(p.groups1d, 1, 1);
    }
}

fn binds(p: &PhaseCmds) -> i32 {
    1 + i32::from(p.sort.is_some())
}

/// The block in its std140 size, the tail zeroed.
fn padded(b: &CullBlock) -> [u8; BLOCK_BYTES] {
    let mut out = [0u8; BLOCK_BYTES];
    let raw = bytemuck::bytes_of(b);
    out[..raw.len()].copy_from_slice(raw);
    out
}

fn r32f(w: i32, h: i32, mips: i32, usage: ImageUse) -> ImageDescFfi {
    ImageDescFfi {
        kind: ImageKind::Tex2D as u8,
        fmt: Format::R32F as u8,
        usage: usage.bits(),
        w,
        h,
        d: 1,
        mips,
        layers: 1,
        samples: 1,
    }
}

/// Said once per device, at the first frame the cull runs.
fn say_live(draw_n: i32, groups_n: i32, occlude: bool) {
    let hiz = if occlude { "hi-Z off the Vulkan prepass depth with the retest)" } else { "hi-Z off by alloy.cull)" };
    global_always(&alloc::format!(
        "CullPassVk: LIVE -- {draw_n} draws in {groups_n} batches culled on Vulkan (frustum, LOD, fog, {hiz}"
    ));
}

/// The cull on every device: one owner, replaced whole when the device is.
pub static CULL: SpinMutex<CullState> = SpinMutex::new(CullState::fresh(0));

#[cfg(test)]
mod tests;
