//! Barriers (invariant 5): image layout and buffer hazard tracking over `cx_core`'s verified `BarrierBatch`,
//! flushed as one `vkCmdPipelineBarrier2` before each render pass, dispatch or copy, with an undo log for an
//! aborted recording.
//!
//! The image layout itself lives on the image (`VkImg::layout`, which the present also moves); the rest of the
//! per-image barrier state lives in [`Barriers::track`], one [`ImgTrack`] per table slot, reset whenever the slot
//! holds a different id. An alias member's id inside its group is `Backing::Alias::member` (the id
//! `AliasGroupState::add_member` handed out).

use alloc::vec::Vec;
use core::fmt::Write;

use arrayvec::ArrayVec;
use ash::vk;
use cx_core::graphics::rhi::handles::INDEX_MASK;
use cx_core::graphics::vk::alias::{CLAIM_FAULT_DISCARD_UNREAD, CLAIM_FAULT_NONE, CLAIM_FAULT_READ_AFTER_LOST};
use cx_core::graphics::vk::barriers::{
    self as cb, BarrierBatch, LayoutUndo, UndoEntry, NO_ALIAS_GROUP, USE_FLAG_HAS_PENDING,
};

use crate::backend::{Backend, Shared};
use crate::error::LineBuf;
use crate::pipeline::layout::{IMAGE_SLOTS, STORAGE_SLOTS, UNIFORM_SLOTS};
use crate::resources::images::Backing;
use crate::types::{Access, BufferId, Format, ImageId, ImageUse};
use crate::Refusal;

/// The barrier state of one image beside its layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ImgTrack {
    /// The full id this entry describes; another id in the slot resets it.
    pub(crate) id: u32,
    /// Written since its last barrier: the next use needs one even in the same layout.
    pub(crate) written: bool,
    /// The writes recorded into it so far (wrapping): while this stands still, so do its contents.
    pub(crate) writes: u32,
    /// The batch and index of its queued barrier (merged into while the batch is open), or -1.
    pub(crate) bar_batch: i64,
    pub(crate) bar_at: i32,
    /// The recording that last logged its layout for undo.
    pub(crate) undo_at: u64,
    /// The recording that last reached it on the async queue.
    pub(crate) async_rec: u64,
}

impl ImgTrack {
    /// A fresh image: nothing written, no barrier queued.
    pub(crate) const fn fresh(id: u32) -> Self {
        Self { id, written: false, writes: 0, bar_batch: -1, bar_at: -1, undo_at: 0, async_rec: 0 }
    }

    /// A write was recorded into it.
    pub(crate) fn wrote(&mut self) {
        self.written = true;
        self.writes = self.writes.wrapping_add(1);
    }
}

/// A buffer a compute bind named, used at the dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ComputeBuf {
    pub(crate) buffer: BufferId,
    /// The set-0 binding it sits at (its bit in the compute shader's storage write mask).
    pub(crate) binding: u32,
    pub(crate) storage: bool,
}

/// Buffers one compute bind can name.
pub(crate) const COMPUTE_BUFS: usize = UNIFORM_SLOTS as usize + STORAGE_SLOTS as usize;

/// Barrier state.
pub struct Barriers {
    pub(crate) batch: Option<BarrierBatch>,
    /// Built per flush, reused (capacity kept).
    pub(crate) images: Vec<vk::ImageMemoryBarrier2<'static>>,
    pub(crate) buffers: Vec<vk::BufferMemoryBarrier2<'static>>,
    /// Per image slot (see the module docs).
    pub(crate) track: Vec<ImgTrack>,
    /// The layouts this recording moved, for an aborted recording.
    pub(crate) undo: LayoutUndo,
    /// The recording is on the async compute queue.
    pub(crate) on_async: bool,
    /// Dynamic rendering is open: no barrier may be recorded, buffer uses only stamp.
    pub(crate) rendering: bool,
    /// The recording goes beside the unjoined async work.
    pub(crate) beside_now: bool,
    /// The recording number of the last async list that reached the queue; 0 none.
    pub(crate) async_rec: u64,
    /// Why the recording crossed queues unsafely; faulted once the body recorded.
    pub(crate) crossed: LineBuf,
    pub(crate) has_crossed: bool,
    /// Compute binds.
    pub(crate) compute_bufs: ArrayVec<ComputeBuf, COMPUTE_BUFS>,
    pub(crate) compute_images: ArrayVec<ImageId, { IMAGE_SLOTS as usize }>,
}

impl Barriers {
    /// No batch until the first recording (needs the mesh stage bits).
    pub const fn new() -> Self {
        Self {
            batch: None,
            images: Vec::new(),
            buffers: Vec::new(),
            track: Vec::new(),
            undo: LayoutUndo { entries: Vec::new(), recording: 0 },
            on_async: false,
            rendering: false,
            beside_now: false,
            async_rec: 0,
            crossed: LineBuf::new(),
            has_crossed: false,
            compute_bufs: ArrayVec::new_const(),
            compute_images: ArrayVec::new_const(),
        }
    }
}

impl Default for Barriers {
    fn default() -> Self {
        Self::new()
    }
}

/// The tracking entry for `id`, reset when its slot held another id. Grows the table only when a new
/// slot index appears (amortised, as the image table itself grows).
pub(crate) fn track_of(track: &mut Vec<ImgTrack>, id: u32) -> &mut ImgTrack {
    let slot = (id & INDEX_MASK) as usize;
    if slot >= track.len() {
        track.resize(slot + 1, ImgTrack::fresh(0));
    }
    let t = &mut track[slot];
    if t.id != id {
        *t = ImgTrack::fresh(id);
    }
    t
}

/// The pipeline stages and access mask a buffer use waits on (`None`: a host read).
pub(crate) const fn buffer_scope(access: Access) -> Option<(u64, u64)> {
    Some(match access {
        Access::IndirectRead => (cb::STAGE_DRAW_INDIRECT, cb::ACCESS_INDIRECT_COMMAND_READ),
        Access::VertexRead => (cb::STAGE_VERTEX_ATTRIBUTE_INPUT, cb::ACCESS_VERTEX_ATTRIBUTE_READ),
        Access::IndexRead => (cb::STAGE_INDEX_INPUT, cb::ACCESS_INDEX_READ),
        Access::UniformRead => (cb::SHADER_STAGES, cb::ACCESS_UNIFORM_READ),
        Access::StorageRead | Access::SampledRead => (cb::SHADER_STAGES, cb::ACCESS_SHADER_STORAGE_READ),
        Access::StorageWrite => (cb::SHADER_STAGES, cb::ACCESS_SHADER_STORAGE_READ | cb::ACCESS_SHADER_STORAGE_WRITE),
        Access::CopySrc => (cb::STAGE_ALL_TRANSFER, cb::ACCESS_TRANSFER_READ),
        Access::CopyDst => (cb::STAGE_ALL_TRANSFER, cb::ACCESS_TRANSFER_WRITE),
        Access::HostRead => return None,
        _ => (cb::STAGE_ALL_COMMANDS, cb::ACCESS_MEMORY_READ),
    })
}

/// Opens the barrier state for a recording: the unrecorded batch dropped, the undo log opened, the queue flags
/// set.
pub(crate) fn begin(sh: &Shared, b: &mut Backend, on_async: bool, beside_now: bool) {
    let bar = &mut b.exec.barriers;
    let batch = bar.batch.get_or_insert_with(|| BarrierBatch::new(sh.gpu.mesh_stages));
    batch.drop_batch();
    bar.undo.begin();
    bar.on_async = on_async;
    bar.rendering = false;
    bar.beside_now = beside_now;
    bar.crossed = LineBuf::new();
    bar.has_crossed = false;
    bar.compute_bufs.clear();
    bar.compute_images.clear();
}

/// Records the full barrier a lane owes after an aborted recording, when it owes one.
pub(crate) fn resync(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    let bar = &mut b.exec.barriers;
    let Some(batch) = bar.batch.as_mut() else {
        return;
    };
    let owed = if bar.on_async { &mut batch.resync_async } else { &mut batch.resync };
    if !*owed {
        return;
    }
    *owed = false;
    full_barrier(sh, cmd);
    crate::device::timing::note_barrier(b);
}

/// Everything before waits for everything after.
pub(crate) fn full_barrier(sh: &Shared, cmd: vk::CommandBuffer) {
    let mb = [vk::MemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)];
    let di = vk::DependencyInfo::default().memory_barriers(&mb);
    // SAFETY: `cmd` is recording outside a render pass; `mb` lives across the call.
    unsafe { sh.gpu.device.cmd_pipeline_barrier2(cmd, &di) };
}

/// Notes why the recording crossed queues unsafely; the first reason wins.
fn cross(bar: &mut Barriers, why: core::fmt::Arguments<'_>) {
    if bar.has_crossed {
        return;
    }
    bar.has_crossed = true;
    bar.crossed = LineBuf::new();
    let _ = core::fmt::Write::write_fmt(&mut bar.crossed, why);
}

/// Moves image `id` to `to` for a use that `writes`: logs the old layout for undo on first touch, claims an alias
/// group's memory, and queues (or merges into) a barrier. False when `id` is stale or no recording is open.
pub(crate) fn transition(b: &mut Backend, id: ImageId, to: vk::ImageLayout, writes: bool) -> bool {
    let Backend { res, exec, faults, dev, .. } = b;
    let bar = &mut exec.barriers;
    let Some(img) = res.images.get(id.0) else {
        return false;
    };
    let to_raw = to.as_raw() as u32;
    let mut layout = img.layout.as_raw() as u32;
    let handle = vk::Handle::as_raw(img.image);
    let fmt = Format::from_u8(img.desc.fmt).unwrap_or(Format::Unknown);
    let aspect = crate::convert::aspect(fmt).as_raw();
    let usage = ImageUse::from_bits_truncate(img.desc.usage);
    let window = matches!(img.backing, Backing::Swapchain);
    let alias = match img.backing {
        Backing::Alias { group, member } => Some((group, member)),
        _ => None,
    };
    let recording = bar.undo.recording;
    let t = *track_of(&mut bar.track, id.0);
    if alias.is_none() && t.undo_at == recording && !bar.on_async && layout == to_raw && !t.written {
        return true;
    }
    let Some(batch) = bar.batch.as_mut() else {
        return false;
    };
    let mut t = t;
    // remember the layout this recording found, once
    if bar.undo.first_touch(t.undo_at) {
        t.undo_at = recording;
        let group = alias.map_or(NO_ALIAS_GROUP, |(g, _)| g as i32);
        bar.undo.note(UndoEntry { image: id.0, layout, group });
        if bar.on_async && !usage.contains(ImageUse::ASYNC) {
            let label = res.images.get(id.0).map_or("", |i| i.label.as_str());
            if !bar.has_crossed {
                bar.has_crossed = true;
                bar.crossed = LineBuf::new();
                let _ = write!(bar.crossed, "reached {label} on the async queue, which was not made ImageUse.Async");
            }
        }
    }
    if bar.on_async {
        t.async_rec = recording;
    }
    let mut claimed = false;
    if let Some((group, member)) = alias {
        if let Some(g) = res.alias.groups.get_mut(group as usize) {
            let r = g.state.claim(member, to_raw, writes);
            claimed = r.claimed != 0;
            if r.fault != cx_core::graphics::vk::alias::CLAIM_FAULT_NONE {
                claim_fault(res, faults, group, id, r.fault, r.prev_owner);
            }
        }
    }
    if claimed {
        layout = vk::ImageLayout::UNDEFINED.as_raw() as u32;
        t.written = false;
        if to_raw == layout {
            store(res, bar, id, t, layout);
            return true;
        }
    }
    let r = batch.transition_image(handle, aspect, layout, to_raw, t.written, window, claimed, t.bar_batch, t.bar_at);
    if r.queued == 0 {
        store(res, bar, id, t, layout);
        return true;
    }
    if r.acquired != 0 {
        dev.sync.timeline.acquire_touched = true;
    }
    if bar.beside_now && bar.async_rec != 0 && t.async_rec == bar.async_rec {
        let label = res.images.get(id.0).map_or("", |i| i.label.as_str());
        let mut l = LineBuf::new();
        let _ = write!(l, "moved {label}, which the async submit it runs beside reached -- hand it over ahead of both");
        cross(bar, format_args!("{}", l.as_str()));
    }
    t.bar_batch = r.new_bar_batch;
    t.bar_at = r.new_bar_at;
    t.written = false;
    store(res, bar, id, t, r.new_layout);
    true
}

/// Writes back an image's layout and tracking entry.
fn store(res: &mut crate::resources::ResourceState, bar: &mut Barriers, id: ImageId, t: ImgTrack, layout: u32) {
    if let Some(img) = res.images.get_mut(id.0) {
        img.layout = vk::ImageLayout::from_raw(layout as i32);
    }
    *track_of(&mut bar.track, id.0) = t;
}

/// Logs an alias claim fault; counted only once the fault log is full.
fn claim_fault(
    res: &crate::resources::ResourceState,
    faults: &mut crate::error::FaultLog,
    group: u32,
    id: ImageId,
    fault: u8,
    prev_owner: u32,
) {
    if !faults.logging() {
        faults.count_only(Refusal::BadArg);
        return;
    }
    let name = res.alias.groups.get(group as usize).map_or("", |g| g.name.as_str());
    let label = res.images.get(id.0).map_or("", |i| i.label.as_str());
    // the member id the group names belongs to one of its images (cold: a fault path)
    let mut other: Option<&str> = None;
    if prev_owner != 0 {
        for slot in res.images.slots.iter().flatten() {
            if let Backing::Alias { group: g, member } = slot.backing {
                if g == group && member == prev_owner {
                    other = Some(slot.label.as_str());
                    break;
                }
            }
        }
    }
    let other = other.unwrap_or("a move of the group's memory");
    if fault == CLAIM_FAULT_READ_AFTER_LOST {
        faults.note(
            Refusal::BadArg,
            format_args!("alias group {name}: {label} is read after its memory went to {other} -- the two are live at once"),
        );
    } else if fault == CLAIM_FAULT_DISCARD_UNREAD {
        faults.note(Refusal::BadArg, format_args!("alias group {name}: {label} discards the unread write of {other}"));
    }
}

/// Logs `id`'s layout for undo when this recording has not moved it yet.
pub(crate) fn remember(b: &mut Backend, id: ImageId) {
    let Backend { res, exec, .. } = b;
    let bar = &mut exec.barriers;
    let Some(img) = res.images.get(id.0) else {
        return;
    };
    let layout = img.layout.as_raw() as u32;
    let group = match img.backing {
        Backing::Alias { group, .. } => group as i32,
        _ => NO_ALIAS_GROUP,
    };
    let recording = bar.undo.recording;
    let t = track_of(&mut bar.track, id.0);
    if bar.undo.first_touch(t.undo_at) {
        t.undo_at = recording;
        bar.undo.note(UndoEntry { image: id.0, layout, group });
    }
}

/// Queues a barrier built by hand into the open batch; its image's tracked layout is the caller's.
pub(crate) fn queue_raw(b: &mut Backend, rec: cb::ImageBarrierRec) {
    if let Some(batch) = b.exec.barriers.batch.as_mut() {
        batch.queue_raw(rec);
    }
}

/// Sets `id`'s tracked layout after a hand-built barrier: nothing written since, no batch entry to merge into.
pub(crate) fn settle(b: &mut Backend, id: ImageId, layout: vk::ImageLayout) {
    let Backend { res, exec, .. } = b;
    if let Some(img) = res.images.get_mut(id.0) {
        img.layout = layout;
        let t = track_of(&mut exec.barriers.track, id.0);
        t.written = false;
        t.bar_batch = -1;
        t.bar_at = -1;
    }
}

/// Claims an alias member's memory for a use without a barrier of its own (as `update::mips_settled` closes a chain's
/// write).
pub(crate) fn claim_only(b: &mut Backend, id: ImageId, to: vk::ImageLayout, writes: bool) {
    let Backend { res, faults, .. } = b;
    let Some((group, member)) = res.images.get(id.0).and_then(|i| match i.backing {
        Backing::Alias { group, member } => Some((group, member)),
        _ => None,
    }) else {
        return;
    };
    if let Some(g) = res.alias.groups.get_mut(group as usize) {
        let r = g.state.claim(member, to.as_raw() as u32, writes);
        if r.fault != CLAIM_FAULT_NONE {
            claim_fault(res, faults, group, id, r.fault, r.prev_owner);
        }
    }
}

/// Image `id` was written by the GPU work just recorded.
pub(crate) fn mark_written(b: &mut Backend, id: ImageId) {
    if b.res.images.get(id.0).is_some() {
        track_of(&mut b.exec.barriers.track, id.0).wrote();
    }
}

/// [`ImgTrack::writes`] of image `id`.
pub(crate) fn writes_of(b: &mut Backend, id: ImageId) -> u32 {
    track_of(&mut b.exec.barriers.track, id.0).writes
}

/// Orders every buffer use so far before what follows.
pub(crate) fn order(b: &mut Backend) {
    if let Some(batch) = b.exec.barriers.batch.as_mut() {
        batch.order();
    }
}

/// Stamps a buffer use at `stages`/`access`; true when a barrier is pending afterwards.
pub(crate) fn use_buffer_raw(b: &mut Backend, id: BufferId, stages: u64, access: u64) -> bool {
    let bar = &mut b.exec.barriers;
    let Some(batch) = bar.batch.as_mut() else {
        return false;
    };
    let slot = (id.0 & INDEX_MASK) as usize;
    let (s, a) = cb::mesh_scope(stages, access, batch.mesh_stages);
    batch.use_buffer_checked(slot, s, a, bar.rendering) & USE_FLAG_HAS_PENDING != 0
}

/// Declares a buffer use.
pub(crate) fn use_buffer(b: &mut Backend, id: BufferId, access: Access) {
    match buffer_scope(access) {
        Some((stages, acc)) => {
            use_buffer_raw(b, id, stages, acc);
        }
        None => {
            if let Some(batch) = b.exec.barriers.batch.as_mut() {
                batch.host_read();
            }
        }
    }
}

/// Records the pending barriers into `cmd`. Never inside dynamic rendering.
pub(crate) fn flush(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    let bar = &mut b.exec.barriers;
    if bar.rendering {
        return;
    }
    let Some(batch) = bar.batch.as_mut() else {
        return;
    };
    let s = batch.prepare_flush(bar.on_async);
    if s.has_any == 0 {
        return;
    }
    bar.images.clear();
    bar.buffers.clear();
    for r in batch.img_bars.iter().take(s.img_count as usize) {
        bar.images.push(
            vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::from_raw(r.src_stage))
                .src_access_mask(vk::AccessFlags2::from_raw(r.src_access))
                .dst_stage_mask(vk::PipelineStageFlags2::from_raw(r.dst_stage))
                .dst_access_mask(vk::AccessFlags2::from_raw(r.dst_access))
                .old_layout(vk::ImageLayout::from_raw(r.old_layout as i32))
                .new_layout(vk::ImageLayout::from_raw(r.new_layout as i32))
                .src_queue_family_index(r.src_queue_family)
                .dst_queue_family_index(r.dst_queue_family)
                .image(vk::Handle::from_raw(r.image_handle))
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::from_raw(r.aspect_mask),
                    base_mip_level: r.base_mip,
                    level_count: r.level_count,
                    base_array_layer: r.base_layer,
                    layer_count: r.layer_count,
                }),
        );
    }
    let mem = [vk::MemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::from_raw(s.mem_src))
        .src_access_mask(vk::AccessFlags2::from_raw(s.mem_src_access))
        .dst_stage_mask(vk::PipelineStageFlags2::from_raw(s.mem_dst))
        .dst_access_mask(vk::AccessFlags2::from_raw(s.mem_dst_access))];
    let mems: &[vk::MemoryBarrier2<'_>] = if s.has_mem != 0 { &mem } else { &[] };
    let di = vk::DependencyInfo::default()
        .memory_barriers(mems)
        .buffer_memory_barriers(&bar.buffers)
        .image_memory_barriers(&bar.images);
    // SAFETY: `cmd` is recording outside dynamic rendering (`rendering` is false); every image named is
    // live (a destroyed one is retired after this recording's stamp); the arrays outlive the call.
    unsafe { sh.gpu.device.cmd_pipeline_barrier2(cmd, &di) };
    batch.drop_batch();
    crate::device::timing::note_barrier(b);
}

/// Restores every tracked layout this recording changed, newest first, tells the alias groups, drops the
/// unrecorded batch and owes the lane a full barrier at its next recording.
pub(crate) fn undo(b: &mut Backend) {
    let Backend { res, exec, .. } = b;
    let bar = &mut exec.barriers;
    while let Some(e) = bar.undo.pop() {
        let mut member = None;
        if let Some(img) = res.images.get_mut(e.image) {
            img.layout = vk::ImageLayout::from_raw(e.layout as i32);
            if let Backing::Alias { member: m, .. } = img.backing {
                member = Some(m);
            }
            // what the aborted list wrote is unknown: the next use barriers in any layout
            let t = track_of(&mut bar.track, e.image);
            t.written = true;
            t.bar_batch = -1;
            t.bar_at = -1;
        }
        if e.group != NO_ALIAS_GROUP {
            if let (Some(g), Some(m)) = (res.alias.groups.get_mut(e.group as usize), member) {
                g.state.on_undo(m);
            }
        }
    }
    if let Some(batch) = bar.batch.as_mut() {
        batch.drop_batch();
        if bar.on_async {
            batch.resync_async = true;
        } else {
            batch.resync = true;
        }
    }
    bar.rendering = false;
}

/// Forgets the undo log (the submit reached the queue); an async list becomes the one a beside submit
/// must not cross.
pub(crate) fn commit(b: &mut Backend) {
    let bar = &mut b.exec.barriers;
    if bar.on_async {
        bar.async_rec = bar.undo.recording;
    }
    bar.undo.commit();
}

/// A buffer was created or destroyed in `id`'s slot: its hazard history starts over.
pub(crate) fn forget_buffer(b: &mut Backend, id: BufferId) {
    if let Some(batch) = b.exec.barriers.batch.as_mut() {
        batch.reset_buf((id.0 & INDEX_MASK) as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_slot_starts_fresh() {
        let mut v = Vec::new();
        let a = 3 | (1 << 20);
        track_of(&mut v, a).written = true;
        assert!(track_of(&mut v, a).written);
        let b2 = 3 | (2 << 20);
        let t = track_of(&mut v, b2);
        assert!(!t.written);
        assert_eq!(t.bar_at, -1);
        assert_eq!(v.len(), 4);
    }

    #[test]
    fn every_write_counts_and_a_barrier_forgets_none() {
        let mut t = ImgTrack::fresh(1);
        t.wrote();
        t.written = false; // as its barrier leaves it
        assert_eq!(t.writes, 1);
        t.wrote();
        t.wrote();
        assert_eq!((t.written, t.writes), (true, 3));
    }

    #[test]
    fn buffer_uses_pick_their_scope() {
        assert_eq!(buffer_scope(Access::IndexRead), Some((cb::STAGE_INDEX_INPUT, cb::ACCESS_INDEX_READ)));
        assert_eq!(buffer_scope(Access::CopyDst), Some((cb::STAGE_ALL_TRANSFER, cb::ACCESS_TRANSFER_WRITE)));
        assert_eq!(buffer_scope(Access::HostRead), None);
    }

    #[test]
    fn the_first_crossing_reason_wins() {
        let mut bar = Barriers::new();
        cross(&mut bar, format_args!("one"));
        cross(&mut bar, format_args!("two"));
        assert_eq!(bar.crossed.as_str(), "one");
    }
}
