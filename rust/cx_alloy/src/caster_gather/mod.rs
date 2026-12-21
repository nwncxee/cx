//! The caster cull on Vulkan (`CasterGather`, ADR 0018's shape): per frame the staged caster records, their
//! geometric bounds and the dynamic subset go up as deltas into persistent buffers; per view one compute dispatch
//! tests each caster against the light and compacts the survivors into an indirect command buffer, and a layered
//! dispatch does every queued view of a chunk at once. No count comes back to the CPU.
//!
//! The C# side (`managed/Alloy/Pass/CasterGatherVk.cs`) compiles the two embedded stages and hands them to
//! [`CasterGatherState::load_program`], calls [`CasterGatherState::record`] once per operation, splices what it
//! encodes into the shadow bracket's list, and reads the command and count pairs back out for its draws. The colour
//! cull's published bounds generation is the caller's (`CullPassVk`, another pass) and comes in with each call.
//!
//! Integer rules live in `cx_core::alloy::pass::caster_gather` (Verus); this file owns the buffers, the two
//! pipelines and the recording.

use cx_core::alloy::pass::caster_gather::{
    CAST_GAP, SRC_GAP, count_bytes, groups, held_cap, next_span, say_no_bounds,
};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{BufferBinding, BufferDescFfi, BufferId, BufferUse, MemoryKind, PipelineId};

use bytemuck::{Pod, Zeroable};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// The program slots: the per-view cull and the layered one; [`GatherOut::need`] sets `1 << slot`.
pub const SLOT_VIEW: u8 = 0;
pub const SLOT_LAYER: u8 = 1;

/// The operations [`CasterGatherState::record`] runs ([`GatherArgs::op`]).
pub const OP_SPHERES: u8 = 0;
pub const OP_BEGIN: u8 = 1;
pub const OP_DYNAMIC: u8 = 2;
pub const OP_VIEW: u8 = 3;
pub const OP_LAYER: u8 = 4;

/// [`GatherArgs::flags`]: upload everything; the view is a point light's; the view rejects casters outside the
/// receiver frustum (the dial already folded in); the dispatch reads the dynamic source when one stands.
pub const FLAG_FULL: u8 = 1;
pub const FLAG_POINT: u8 = 2;
pub const FLAG_RX: u8 = 4;
pub const FLAG_DYN: u8 = 8;

/// [`GatherOut::upload`]: what a begin did with the source, for the shim's period counters.
pub const UPLOAD_NONE: u8 = 0;
pub const UPLOAD_SENT: u8 = 1;
pub const UPLOAD_SKIPPED: u8 = 2;

/// Record sizes: a bound (`Sphere`), a staged caster (`CasterSrcRec`, 11 words), a view (`CasterViewRec`, 32
/// floats), an indirect command (five words).
pub const SPHERE_BYTES: usize = 16;
pub const SRC_BYTES: usize = 44;
pub const VIEW_BYTES: usize = 128;
pub const CMD_BYTES: i64 = 20;

/// Set-0 bindings, the shim's `UboSlots.Gather` and `SsboSlots` (checked by `cxrs_alloy_caster_gather_abi`).
pub const SLOT_BLOCK: u32 = 3;
pub const SLOT_SRC: u32 = 8;
pub const SLOT_SPHERE: u32 = 9;
pub const SLOT_CMD: u32 = 10;
pub const SLOT_COUNT: u32 = 11;
pub const SLOT_CAST: u32 = 12;
pub const SLOT_VIEWS: u32 = 6;

/// Command/count pairs rotated per view against a write-after-read (C# `CasterGather.Rotation`).
pub const ROTATION: usize = 3;
/// Changed indices one call sorts in place; more and the call sends everything.
const SCRATCH: usize = 512;
/// The block's bytes on the device: [`GatherBlock`] rounded to std140's 16.
const BLOCK_BYTES: usize = 176;
const LABELS: [&str; 2] = ["CasterGatherVk caster cull", "CasterGatherVk layered caster cull"];
const OUT_USE: BufferUse = BufferUse::STORAGE.union(BufferUse::INDIRECT).union(BufferUse::COPY_SRC);

/// The `CxGather` block in the GLSL's member order (`cx_gatherblk.glsl`; C# mirror `GatherBlock`, which
/// `UboSlots.SelfCheck` pins against the GLSL and `CasterGatherVk.SelfCheck` against this).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GatherBlock {
    /// The receiver frustum: six (normal, offset) planes.
    pub planes: [f32; 24],
    pub focus: [f32; 3],
    pub reach: f32,
    pub dir: [f32; 3],
    pub along: f32,
    pub lod_r1: f32,
    pub lod_r2: f32,
    pub draw_n: i32,
    pub view_n: i32,
    pub point: i32,
    pub cull: i32,
    pub set: i32,
    pub rx: i32,
    pub groups: i32,
    pub sph_n: i32,
}

/// One operation's inputs (C# mirror `RustAlloyGatherArgs`). The records themselves come beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GatherArgs {
    pub planes: [f32; 24],
    pub focus: [f32; 3],
    pub reach: f32,
    pub dir: [f32; 3],
    pub along: f32,
    pub lod_r1: f32,
    pub lod_r2: f32,
    /// Records: bound slots ([`OP_SPHERES`]), staged casters ([`OP_BEGIN`], [`OP_DYNAMIC`]), views
    /// ([`OP_LAYER`]).
    pub n: i32,
    /// [`OP_BEGIN`]: the batches the staged casters fall in.
    pub groups: i32,
    /// [`OP_BEGIN`]: the first record of an appended tail, -1 for none.
    pub append_from: i32,
    /// [`OP_LAYER`]: the frame's widest chunk, so a chunk's outputs are not remade under an earlier one.
    pub max_views: i32,
    /// 1 = the dispatch culls, 0 = it admits every staged caster (`/shadow gather`, or the check's override).
    pub cull: i32,
    /// [`OP_VIEW`]: the set filter (static, dynamic, all).
    pub set: i32,
    /// The colour cull's published bounds generation and its slot count.
    pub sph_n: i32,
    pub sph: BufferId,
    pub op: u8,
    pub last_try: u8,
    pub flags: u8,
    pub _pad: u8,
}

/// What an operation answers (C# mirror `RustAlloyGatherOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct GatherOut {
    /// A [`crate::status`] code: [`status::IDLE`] when nothing was recorded (`ok` then says why).
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: the slots wanted, a bit each.
    pub need: u8,
    /// The operation's answer: the begin armed the dispatches, the dynamic source stands, the dispatch ran.
    pub ok: u8,
    pub upload: u8,
    /// The dispatch read the dynamic source.
    pub dyn_used: u8,
    pub _pad: [u8; 3],
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
    pub binds: i32,
    /// [`status::NEED_ROOM`]: the size of the buffer refused.
    pub room: i64,
    /// What the pass publishes after the operation, so the shim serves its readers from one copy.
    pub view: GatherView,
}

/// The pass's published state (C# mirror `RustAlloyGatherView`): the buffers the caster draws read and the
/// flags its callers branch on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct GatherView {
    pub commands: BufferId,
    pub counts: BufferId,
    pub layer_commands: BufferId,
    pub layer_counts: BufferId,
    pub views: BufferId,
    pub active: u8,
    pub dynamic_ready: u8,
    pub failed: u8,
    pub _pad: u8,
}

/// One persistent buffer and its own size. `fresh`: made and not yet zeroed or filled by a landed recording, so
/// a retry after an eviction still zeroes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) id: BufferId,
    pub(crate) cap: i64,
    pub(crate) fresh: bool,
}

impl Held {
    pub(crate) const NONE: Self = Self { id: BufferId(0), cap: 0, fresh: false };

    /// At least `bytes` long, by [`held_cap`]; `Ok(true)` when made anew this call. The old buffer goes first:
    /// a refused remake leaves none, as the C# did.
    pub(crate) fn grow(
        &mut self,
        dev: &impl PassDevice,
        bytes: i64,
        usage: BufferUse,
        memory: MemoryKind,
        label: &str,
        last_try: bool,
    ) -> Result<bool, (Made, i64)> {
        if !self.id.is_null() && bytes <= self.cap {
            return Ok(false);
        }
        let Some(cap) = held_cap(self.cap, bytes.max(4)) else {
            return Err((Made::Refused, bytes));
        };
        if !self.id.is_null() {
            dev.drop_buffer(self.id);
        }
        self.id = BufferId::NULL;
        self.fresh = false;
        let d = BufferDescFfi { bytes: cap, usage: usage.bits(), memory: memory as u8, ..BufferDescFfi::default() };
        let id = dev.buffer(&d, label, last_try).map_err(|r| (Made::of(r, last_try), cap))?;
        *self = Self { id, cap, fresh: true };
        Ok(true)
    }

    /// Zeroes the whole buffer when it is new (an indirect command or count read out of uninitialised memory can
    /// hang the GPU).
    pub(crate) fn zero_if_fresh(&self, e: &mut Encoder) {
        if self.fresh {
            e.zero_buffer(self.id, 0, self.cap);
        }
    }
}

/// How an operation stopped short of recording.
pub(crate) enum Stop {
    /// Nothing to record; the operation's answer.
    Idle(bool),
    Room(i64),
    Programs(u8),
    Failed,
}

impl From<(Made, i64)> for Stop {
    fn from((m, bytes): (Made, i64)) -> Self {
        match m {
            Made::Room => Stop::Room(bytes),
            Made::Refused => Stop::Idle(false),
        }
    }
}

/// Everything the cull holds on one device; replaced whole when the device is.
pub struct CasterGatherState {
    key: usize,
    prog: [Program; 2],
    /// The pipelines were refused or the on-device check disagreed: the bake stands down, said.
    failed: bool,
    ubo: Held,
    src: Held,
    dyn_src: Held,
    views: Held,
    cast: Held,
    cmd: [Held; ROTATION],
    cnt: [Held; ROTATION],
    ly_cmd: [Held; ROTATION],
    ly_cnt: [Held; ROTATION],
    at: usize,
    ly_at: usize,
    draw_n: i32,
    groups: i32,
    dyn_draw_n: i32,
    src_count: i32,
    /// A caller reported changed source records that have not reached the buffer.
    src_dirty: bool,
    cast_slots: i32,
    no_bounds: i64,
    no_bounds_said: i64,
    scratch: [i32; SCRATCH],
    block: GatherBlock,
}

impl CasterGatherState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            prog: [Program::Wanted, Program::Wanted],
            failed: false,
            ubo: Held::NONE,
            src: Held::NONE,
            dyn_src: Held::NONE,
            views: Held::NONE,
            cast: Held::NONE,
            cmd: [Held::NONE; ROTATION],
            cnt: [Held::NONE; ROTATION],
            ly_cmd: [Held::NONE; ROTATION],
            ly_cnt: [Held::NONE; ROTATION],
            at: 0,
            ly_at: 0,
            draw_n: 0,
            groups: 0,
            dyn_draw_n: 0,
            src_count: 0,
            src_dirty: true,
            cast_slots: 0,
            no_bounds: 0,
            no_bounds_said: 0,
            scratch: [0; SCRATCH],
            block: GatherBlock {
                planes: [0.0; 24],
                focus: [0.0; 3],
                reach: 0.0,
                dir: [0.0; 3],
                along: 0.0,
                lod_r1: 0.0,
                lod_r2: 0.0,
                draw_n: 0,
                view_n: 0,
                point: 0,
                cull: 0,
                set: 0,
                rx: 0,
                groups: 0,
                sph_n: 0,
            },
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

    /// Loads one stage from the shim's SPIR-V. The stages are embedded (no override), so every load is the last:
    /// a refusal stands the bake down, said once.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, spirv: &[u8]) -> u8 {
        self.adopt(dev.key());
        let Some(prog) = self.prog.get_mut(slot as usize) else { return status::BAD_SLOT };
        let code = crate::device::load_program(dev, prog, ProgramKind::Compute, spirv, &[], LABELS[slot as usize]);
        if code != 0 && !self.failed {
            self.failed = true;
            global_always(
                "CasterGatherVk: the device REFUSED the caster cull's pipelines (logged above) -- the bake stands down \
                 on this device",
            );
        }
        code
    }

    /// Both stages are loaded on `dev`.
    pub fn ready(&self, dev: &impl PassDevice) -> bool {
        self.key == dev.key() && self.prog.iter().all(|p| p.id().is_some())
    }

    /// The shim's on-device check disagreed with its reference list: the bake stands down on this device.
    pub fn fail(&mut self, dev: &impl PassDevice) {
        self.adopt(dev.key());
        self.failed = true;
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    /// The staged source is non-empty and the dispatches are armed.
    pub fn active(&self) -> bool {
        self.prog[SLOT_VIEW as usize].id().is_some() && self.draw_n > 0
    }

    /// The dynamic source stands for this frame.
    pub fn dynamic_ready(&self) -> bool {
        self.dyn_draw_n > 0 && !self.dyn_src.id.is_null()
    }

    /// Forgets the frame's staging (`dynamic_only`: just the dynamic source): a frame that stages nothing bakes
    /// empty views rather than the previous frame's world.
    pub fn stand(&mut self, dynamic_only: bool) {
        if !dynamic_only {
            self.draw_n = 0;
        }
        self.dyn_draw_n = 0;
    }

    /// The per-view pair the last view dispatch wrote, the layered pair the last layered one wrote, and the view
    /// table.
    pub fn commands(&self) -> BufferId {
        self.cmd[self.at].id
    }
    pub fn counts(&self) -> BufferId {
        self.cnt[self.at].id
    }
    pub fn layer_commands(&self) -> BufferId {
        self.ly_cmd[self.ly_at].id
    }
    pub fn layer_counts(&self) -> BufferId {
        self.ly_cnt[self.ly_at].id
    }
    pub fn views(&self) -> BufferId {
        self.views.id
    }

    /// Counts a bake that sat out for want of any published bounds: the count to say, or 0 to say nothing.
    pub fn note_no_bounds(&mut self) -> i64 {
        self.no_bounds += 1;
        if !say_no_bounds(self.no_bounds, self.no_bounds_said) {
            return 0;
        }
        self.no_bounds_said = self.no_bounds;
        self.no_bounds
    }

    /// Runs one operation, recording into the shared encoder for the shim to splice in. `data` holds the
    /// operation's records, `dirty` the changed record indices of a delta.
    pub fn record(&mut self, dev: &impl PassDevice, a: &GatherArgs, data: &[u8], dirty: &[i32], out: &mut GatherOut) {
        *out = GatherOut::default();
        self.adopt(dev.key());
        if self.failed {
            out.status = status::FAILED;
            out.view = self.published();
            return;
        }
        let last_try = a.last_try != 0;
        let r = match a.op {
            OP_SPHERES => self.spheres(dev, a, data, dirty, last_try),
            OP_BEGIN => self.begin(dev, a, data, dirty, last_try, out),
            OP_DYNAMIC => self.dynamic(dev, a, data, last_try),
            OP_VIEW => self.view(dev, a, last_try, out),
            OP_LAYER => self.layer(dev, a, data, last_try, out),
            _ => Err(Stop::Failed),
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
    pub fn published(&self) -> GatherView {
        GatherView {
            commands: self.commands(),
            counts: self.counts(),
            layer_commands: self.layer_commands(),
            layer_counts: self.layer_counts(),
            views: self.views(),
            active: u8::from(self.active()),
            dynamic_ready: u8::from(self.dynamic_ready()),
            failed: u8::from(self.failed),
            _pad: 0,
        }
    }

    /// The frame's geometric caster bounds into the persistent buffer: they stand in wherever the colour cull
    /// exempted a bound. A delta sends the changed slots, coalesced, and any grown tail.
    fn spheres(&mut self, dev: &impl PassDevice, a: &GatherArgs, data: &[u8], dirty: &[i32], last_try: bool) -> Result<usize, Stop> {
        let slots = a.n;
        if slots <= 0 {
            return Err(Stop::Idle(true));
        }
        let bytes = slots as usize * SPHERE_BYTES;
        let Some(cast) = data.get(..bytes) else { return Err(Stop::Failed) };
        let made = match self.cast.grow(dev, bytes as i64, BufferUse::STORAGE, MemoryKind::Upload, "gather caster bounds", last_try) {
            Ok(m) => m,
            Err(e) => {
                self.cast_slots = 0;
                return Err(e.into());
            }
        };
        if made {
            self.cast_slots = 0;
        }
        let buf = self.cast.id;
        let had = self.cast_slots;
        let whole = a.flags & FLAG_FULL != 0 || had == 0 || dirty.len() > SCRATCH;
        let idx = &mut self.scratch[..if whole { 0 } else { dirty.len() }];
        idx.copy_from_slice(&dirty[..idx.len()]);
        idx.sort_unstable();
        let idx = &*idx;
        let recorded = encoded::record(|e| {
            if whole {
                e.update_buffer(buf, 0, cast);
                return;
            }
            send_spans(e, buf, cast, idx, had.min(slots), CAST_GAP, SPHERE_BYTES);
            if slots > had {
                let from = had as usize * SPHERE_BYTES;
                e.update_buffer(buf, from as i64, &cast[from..]);
            }
        });
        let n = recorded.ok_or(Stop::Failed)?;
        self.cast.fresh = false;
        // a delta over fewer slots keeps the tail it already sent: those bounds still stand
        self.cast_slots = if whole && a.flags & FLAG_FULL != 0 || had == 0 { slots } else { had.max(slots) };
        Ok(n)
    }

    /// One frame's staging: the source, sent whole or as coalesced changes and an appended tail (nothing when the
    /// caller reports none), and every rotated output pair sized for it.
    fn begin(
        &mut self,
        dev: &impl PassDevice,
        a: &GatherArgs,
        data: &[u8],
        dirty: &[i32],
        last_try: bool,
        out: &mut GatherOut,
    ) -> Result<usize, Stop> {
        let (draw_n, groups_n, append) = (a.n, a.groups, a.append_from);
        self.draw_n = 0;
        let tail = append >= 0 && append < draw_n;
        let any = a.flags & FLAG_FULL != 0 || !dirty.is_empty() || tail;
        let counts = count_bytes(groups_n);
        let src_bytes = draw_n.max(0) as usize * SRC_BYTES;
        if draw_n <= 0 || groups_n <= 0 || counts.is_none() || a.sph.is_null() || self.cast.id.is_null() {
            self.src_dirty |= any;
            return Err(Stop::Idle(false));
        }
        let Some(src) = data.get(..src_bytes) else { return Err(Stop::Failed) };
        let counts = counts.unwrap_or(0);
        let stood = |s: &mut Self, e: (Made, i64)| {
            s.src_dirty |= any;
            Stop::from(e)
        };
        match self.src.grow(dev, src_bytes as i64, BufferUse::STORAGE, MemoryKind::Upload, "gather source", last_try) {
            Ok(true) => self.src_dirty = true,
            Ok(false) => {}
            Err(e) => {
                self.src_count = 0;
                return Err(stood(self, e));
            }
        }
        let cmd_bytes = draw_n as i64 * CMD_BYTES;
        for i in 0..ROTATION {
            let r = self.cmd[i]
                .grow(dev, cmd_bytes, OUT_USE, MemoryKind::Device, "gather commands", last_try)
                .and_then(|_| self.cnt[i].grow(dev, counts, OUT_USE, MemoryKind::Device, "gather counts", last_try));
            if let Err(e) = r {
                return Err(stood(self, e));
            }
        }
        let full = a.flags & FLAG_FULL != 0
            || self.src_dirty
            || self.src_count == 0
            || (append < 0 && self.src_count != draw_n)
            || (append >= 0 && (self.src_count < append || append > draw_n))
            || dirty.len() > SCRATCH;
        let skip = !full && !any && self.src_count == draw_n;
        let limit = if append >= 0 { append.min(self.src_count) } else { self.src_count };
        let idx = &mut self.scratch[..if full || skip { 0 } else { dirty.len() }];
        idx.copy_from_slice(&dirty[..idx.len()]);
        idx.sort_unstable();
        let idx = &*idx;
        let buf = self.src.id;
        let (cmd, cnt) = (self.cmd, self.cnt);
        let n = encoded::record(|e| {
            if full {
                e.update_buffer(buf, 0, src);
            } else if !skip {
                send_spans(e, buf, src, idx, limit, SRC_GAP, SRC_BYTES);
                if tail {
                    let from = append as usize * SRC_BYTES;
                    e.update_buffer(buf, from as i64, &src[from..]);
                }
            }
            for h in cmd.iter().chain(&cnt) {
                h.zero_if_fresh(e);
            }
        })
        .ok_or(Stop::Failed)?;
        for h in self.cmd.iter_mut().chain(&mut self.cnt) {
            h.fresh = false;
        }
        self.src.fresh = false;
        if skip {
            out.upload = UPLOAD_SKIPPED;
        } else {
            out.upload = UPLOAD_SENT;
            self.src_dirty = false;
            self.src_count = draw_n;
        }
        self.draw_n = draw_n;
        self.groups = groups_n;
        Ok(n)
    }

    /// This frame's dynamic source, sent whole: a few hundred records whose membership moves every frame.
    fn dynamic(&mut self, dev: &impl PassDevice, a: &GatherArgs, data: &[u8], last_try: bool) -> Result<usize, Stop> {
        self.dyn_draw_n = 0;
        let draw_n = a.n;
        if self.prog[SLOT_VIEW as usize].id().is_none() || draw_n <= 0 {
            return Err(Stop::Idle(false));
        }
        let bytes = draw_n as usize * SRC_BYTES;
        let Some(src) = data.get(..bytes) else { return Err(Stop::Failed) };
        self.dyn_src.grow(dev, bytes as i64, BufferUse::STORAGE, MemoryKind::Upload, "gather dynamic source", last_try)?;
        let buf = self.dyn_src.id;
        let n = encoded::record(|e| e.update_buffer(buf, 0, src)).ok_or(Stop::Failed)?;
        self.dyn_src.fresh = false;
        self.dyn_draw_n = draw_n;
        Ok(n)
    }

    /// The block buffer, made once per device.
    fn block_buffer(&mut self, dev: &impl PassDevice, last_try: bool) -> Result<BufferId, Stop> {
        match self.ubo.grow(dev, BLOCK_BYTES as i64, BufferUse::UNIFORM, MemoryKind::Upload, "gather block", last_try) {
            Ok(_) => Ok(self.ubo.id),
            Err((Made::Room, b)) => Err(Stop::Room(b)),
            Err((Made::Refused, _)) => {
                self.failed = true;
                global_always("CasterGatherVk: the device REFUSED the caster cull's block buffer (logged above) -- the bake stands down");
                Err(Stop::Failed)
            }
        }
    }

    /// A stage's pipeline, or the slots to load.
    fn program(&self, slot: u8) -> Result<PipelineId, Stop> {
        match self.prog[slot as usize] {
            Program::Ready(p) => Ok(p),
            Program::Wanted => Err(Stop::Programs(self.wanted())),
            Program::Refused => Err(Stop::Failed),
        }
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

    /// The source a dispatch reads and its length: the dynamic one when asked for and standing.
    fn source(&self, a: &GatherArgs, out: &mut GatherOut) -> (BufferId, i32) {
        if a.flags & FLAG_DYN != 0 && self.dynamic_ready() {
            out.dyn_used = 1;
            (self.dyn_src.id, self.dyn_draw_n)
        } else {
            (self.src.id, self.draw_n)
        }
    }

    fn fill_block(&mut self, a: &GatherArgs, draw_n: i32, view_n: i32, per_view: bool) {
        let b = &mut self.block;
        *b = GatherBlock { planes: a.planes, draw_n, view_n, groups: self.groups, sph_n: a.sph_n, cull: a.cull, ..GatherBlock::default() };
        b.rx = i32::from(a.flags & FLAG_RX != 0);
        if per_view {
            b.focus = a.focus;
            b.reach = a.reach;
            b.dir = a.dir;
            b.along = a.along;
            b.lod_r1 = a.lod_r1;
            b.lod_r2 = a.lod_r2;
            b.point = i32::from(a.flags & FLAG_POINT != 0);
            b.set = a.set;
        }
    }

    /// One view's casters into the next rotated pair. The caller checked [`Self::active`].
    fn view(&mut self, dev: &impl PassDevice, a: &GatherArgs, last_try: bool, out: &mut GatherOut) -> Result<usize, Stop> {
        let prog = self.program(SLOT_VIEW)?;
        if self.draw_n <= 0 || a.sph.is_null() || self.cast.id.is_null() {
            return Err(Stop::Idle(false));
        }
        let ubo = self.block_buffer(dev, last_try)?;
        let at = (self.at + 1) % ROTATION;
        let (src, draw_n) = self.source(a, out);
        self.fill_block(a, draw_n, 0, true);
        let (cmd, cnt, cast, block) = (self.cmd[at].id, self.cnt[at].id, self.cast.id, self.block);
        let count = count_bytes(self.groups).unwrap_or(0);
        let n = encoded::record(|e| {
            e.zero_buffer(cnt, 0, count);
            e.update_buffer(ubo, 0, &padded(&block));
            e.set_pipeline(prog);
            bind(e, ubo, src, a.sph, cast, cmd, cnt, BufferId::NULL);
            e.dispatch(groups(draw_n), 1, 1);
        })
        .ok_or(Stop::Failed)?;
        self.at = at;
        out.binds = 1;
        Ok(n)
    }

    /// Every queued view of a chunk in one dispatch: the view table goes up, the command buffer holds draws x
    /// views, and a survivor's base instance packs its view above the ownership slot.
    fn layer(&mut self, dev: &impl PassDevice, a: &GatherArgs, data: &[u8], last_try: bool, out: &mut GatherOut) -> Result<usize, Stop> {
        let prog = self.program(SLOT_LAYER)?;
        let view_n = a.n;
        if self.draw_n <= 0 || view_n <= 0 || a.sph.is_null() || self.cast.id.is_null() {
            return Err(Stop::Idle(false));
        }
        let Some(views) = data.get(..view_n as usize * VIEW_BYTES) else { return Err(Stop::Failed) };
        // sized for the FRAME's widest chunk: remaking a buffer a chunk already dispatched against would leave
        // that dispatch naming a dead id in the same recording
        let wide = a.max_views.max(view_n) as i64;
        let tbl_use = BufferUse::STORAGE.union(BufferUse::COPY_SRC);
        self.views.grow(dev, wide * VIEW_BYTES as i64, tbl_use, MemoryKind::Upload, "gather view table", last_try)?;
        let ubo = self.block_buffer(dev, last_try)?;
        let cmds = self.draw_n as i64 * wide * CMD_BYTES;
        let counts = count_bytes(self.groups).unwrap_or(0);
        for i in 0..ROTATION {
            self.ly_cmd[i].grow(dev, cmds, OUT_USE, MemoryKind::Device, "gather layered commands", last_try)?;
            self.ly_cnt[i].grow(dev, counts, OUT_USE, MemoryKind::Device, "gather layered counts", last_try)?;
        }
        let at = (self.ly_at + 1) % ROTATION;
        let (src, src_n) = self.source(a, out);
        self.fill_block(a, src_n, view_n, false);
        let (tbl, cast, block) = (self.views.id, self.cast.id, self.block);
        let (ly_cmd, ly_cnt) = (self.ly_cmd, self.ly_cnt);
        let n = encoded::record(|e| {
            e.update_buffer(tbl, 0, views);
            for h in ly_cmd.iter().chain(&ly_cnt) {
                h.zero_if_fresh(e);
            }
            e.zero_buffer(ly_cnt[at].id, 0, counts);
            e.update_buffer(ubo, 0, &padded(&block));
            e.set_pipeline(prog);
            bind(e, ubo, src, a.sph, cast, ly_cmd[at].id, ly_cnt[at].id, tbl);
            e.dispatch(groups(src_n), view_n, 1);
        })
        .ok_or(Stop::Failed)?;
        for h in self.ly_cmd.iter_mut().chain(&mut self.ly_cnt) {
            h.fresh = false;
        }
        self.views.fresh = false;
        self.ly_at = at;
        out.binds = 1;
        Ok(n)
    }
}

/// Sends the coalesced spans of the sorted changed indices `idx` below `limit`, `stride` bytes a record.
fn send_spans(e: &mut Encoder, buf: BufferId, all: &[u8], idx: &[i32], limit: i32, gap: i32, stride: usize) {
    let mut k = 0;
    loop {
        let (start, end, next) = next_span(idx, k, limit, gap);
        if start >= end {
            return;
        }
        let (from, to) = (start as usize * stride, end as usize * stride);
        e.update_buffer(buf, from as i64, &all[from..to]);
        k = next;
    }
}

/// The block in its std140 size, the tail zeroed.
fn padded(b: &GatherBlock) -> [u8; BLOCK_BYTES] {
    let mut out = [0u8; BLOCK_BYTES];
    let raw = bytemuck::bytes_of(b);
    out[..raw.len()].copy_from_slice(raw);
    out
}

/// One dispatch's set: the block, the source, the colour cull's bounds and the geometric ones, the output pair, and
/// for the layered stage the view table.
#[allow(clippy::too_many_arguments)]
fn bind(e: &mut Encoder, ubo: BufferId, src: BufferId, sph: BufferId, cast: BufferId, cmd: BufferId, cnt: BufferId, views: BufferId) {
    let at = |slot, buffer| BufferBinding { slot, buffer, offset: 0, bytes: 0 };
    let uniforms = [at(SLOT_BLOCK, ubo)];
    let storage = [
        at(SLOT_SRC, src),
        at(SLOT_SPHERE, sph),
        at(SLOT_CAST, cast),
        at(SLOT_CMD, cmd),
        at(SLOT_COUNT, cnt),
        at(SLOT_VIEWS, views),
    ];
    let n = if views.is_null() { 5 } else { 6 };
    e.bind_set(0, &Bindings { uniforms: &uniforms, storage: &storage[..n], ..Bindings::default() });
}

/// The lifetime owner: one caster cull per process, keyed by device.
pub static CASTER_GATHER: SpinMutex<CasterGatherState> = SpinMutex::new(CasterGatherState::fresh(0));

#[cfg(test)]
mod tests;
