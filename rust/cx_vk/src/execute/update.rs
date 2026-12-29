//! In-stream buffer updates (the `UpdateBuffer` and `ZeroBuffer` ops) and the pending uploads flushed ahead of a
//! list.
//!
//! The upload queue is filled between submits by the resource module (`queue_*` below: staged copies into
//! images and buffers, mip chains, zero fills of new buffers, images the transfer queue handed over) and
//! recorded at the head of the next graphics list. Its entries leave only once that list reached the queue
//! ([`commit`]); a refused list leaves them to flush again into the next.

use alloc::vec::Vec;

use arrayvec::ArrayVec;
use ash::vk;
use cx_core::graphics::rhi::handles::INDEX_MASK;
use cx_core::graphics::vk::backend::transfer::vk_handover_barrier_scope;
use cx_core::graphics::vk::barriers::{
    self as cb, ImageBarrierRec, QUEUE_FAMILY_IGNORED, USE_FLAG_HAS_PENDING, USE_FLAG_ORDERED, WRITE_ACCESS,
};

use crate::backend::{Backend, Shared};
use crate::device::sync::{self, Lane};
use crate::execute::barriers;
use crate::types::{BufferId, Format, ImageId, ImageKind, ImageUse, UpdateBufferCmd, ZeroBufferCmd};
use crate::Refusal;

/// `vkCmdUpdateBuffer`'s ceiling on one write.
pub(crate) const MAX_INLINE_UPDATE: i32 = 65536;
/// Disjoint ranges one run of back-to-back updates remembers.
pub(crate) const MAX_UP_RUN_RANGES: usize = 256;

/// A copy waiting for the next graphics list's head: staged bytes into a buffer range, into one mip and layer (or
/// a rectangle of it) of an image, or (`mips`) an image's chain blitted down from its base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PendingCopy {
    pub(crate) image: ImageId,
    pub(crate) buffer: BufferId,
    pub(crate) mip: i32,
    pub(crate) layer: i32,
    pub(crate) dst_offset: i64,
    pub(crate) src: vk::Buffer,
    pub(crate) src_offset: u64,
    pub(crate) bytes: u64,
    pub(crate) mips: bool,
    /// A rectangle of mip 0 (`w > 0`), with rows `row_texels` long (0: tight).
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) row_texels: i32,
}

/// Per buffer slot: the up-run that last wrote it and the furthest end it wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BufRun {
    pub(crate) id: u32,
    pub(crate) run: u64,
    pub(crate) max_end: i64,
}

/// One range an up-run wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RunRange {
    pub(crate) buffer: u32,
    pub(crate) start: i64,
    pub(crate) end: i64,
}

/// Bytes of a buffer no one has written yet: a new buffer, or what a growing one was just given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ZeroRange {
    pub(crate) buffer: BufferId,
    pub(crate) offset: u64,
    /// `vk::WHOLE_SIZE` for all from `offset` on.
    pub(crate) bytes: u64,
}

/// Uploads waiting for the next submit, and the in-stream update run.
pub struct Updates {
    /// Images a flushed copy wrote; each settles into its readable layout after the copies.
    pub(crate) images: Vec<ImageId>,
    /// Bytes the queued copies carry.
    pub(crate) pending_bytes: u64,
    pub(crate) copies: Vec<PendingCopy>,
    /// What was made since the last submit, zero-filled ahead of every copy.
    pub(crate) zero: Vec<ZeroRange>,
    /// Images the transfer queue filled and released, acquired at the next graphics list's head.
    pub(crate) acquire: Vec<ImageId>,
    /// Buffers a copy in the current batch wrote, by slot: `seen[slot] == (id, seen_gen)`.
    pub(crate) seen: Vec<(u32, u32)>,
    pub(crate) seen_gen: u32,
    /// The queue was recorded into the open list (cleared by commit and unwind).
    pub(crate) flushed: bool,
    /// Buffers the flush being recorded writes, on either queue: each is in use until the submit that carries
    /// the flush passes, though no command of the list names it (capacity kept).
    pub(crate) wrote: Vec<BufferId>,
    /// Inside a run of back-to-back UpdateBuffer/ZeroBuffer ops.
    pub(crate) in_run: bool,
    pub(crate) run: u64,
    pub(crate) ranges: ArrayVec<RunRange, MAX_UP_RUN_RANGES>,
    pub(crate) buf_runs: Vec<BufRun>,
}

impl Updates {
    /// None.
    pub const fn new() -> Self {
        Self {
            images: Vec::new(),
            pending_bytes: 0,
            copies: Vec::new(),
            zero: Vec::new(),
            acquire: Vec::new(),
            seen: Vec::new(),
            seen_gen: 0,
            flushed: false,
            wrote: Vec::new(),
            in_run: false,
            run: 0,
            ranges: ArrayVec::new_const(),
            buf_runs: Vec::new(),
        }
    }

    /// Copies or zero fills or acquires wait for a graphics list's head.
    pub(crate) fn pending(&self) -> bool {
        !self.copies.is_empty() || !self.zero.is_empty() || !self.acquire.is_empty()
    }

    /// Queues the acquire of image `id` once: two acquires of one image in a batch would not match its one
    /// release.
    fn queue_acquire(&mut self, id: ImageId) {
        if !self.acquire.contains(&id) {
            self.acquire.push(id);
        }
    }

    /// Drops image `id` from the acquires waiting.
    fn forget_acquire(&mut self, id: ImageId) {
        self.acquire.retain(|x| *x != id);
    }

    /// Notes every buffer the queued zero fills and copies write. Runs before the transfer queue takes its
    /// share out of the queue, so a buffer it fills is noted too.
    fn note_writes(&mut self) {
        let Self { wrote, zero, copies, .. } = self;
        for &id in zero.iter().map(|z| &z.buffer).chain(copies.iter().filter(|p| p.buffer.0 != 0).map(|p| &p.buffer)) {
            if wrote.last() != Some(&id) {
                wrote.push(id);
            }
        }
    }
}

impl Default for Updates {
    fn default() -> Self {
        Self::new()
    }
}

/// Queues a staged copy (the resource module's image and buffer uploads).
pub(crate) fn queue_copy(b: &mut Backend, c: PendingCopy) {
    let u = &mut b.exec.update;
    u.pending_bytes = u.pending_bytes.saturating_add(c.bytes);
    u.copies.push(c);
}

/// Queues the blit of `id`'s mip chain from its base.
pub(crate) fn queue_mips(b: &mut Backend, id: ImageId) {
    b.exec.update.copies.push(PendingCopy {
        image: id,
        buffer: BufferId(0),
        mip: 0,
        layer: 0,
        dst_offset: 0,
        src: vk::Buffer::null(),
        src_offset: 0,
        bytes: 0,
        mips: true,
        x: 0,
        y: 0,
        w: 0,
        h: 0,
        row_texels: 0,
    });
}

/// Queues the zero fill of `bytes` of buffer `id` from `offset` on, new since the last submit.
pub(crate) fn queue_zero(b: &mut Backend, id: BufferId, offset: u64, bytes: u64) {
    b.exec.update.zero.push(ZeroRange { buffer: id, offset, bytes });
}

/// Queues the acquire of an image the transfer queue released (once, however often it is asked).
pub(crate) fn queue_acquire(b: &mut Backend, id: ImageId) {
    b.exec.update.queue_acquire(id);
}

/// Image `id` is no longer the one the transfer queue released (its `vk::Image` was remade under the same
/// id): the acquire queued for it must not reach the new image, which was never released.
pub(crate) fn forget_acquire(b: &mut Backend, id: ImageId) {
    b.exec.update.forget_acquire(id);
}

/// The layout a filled image settles in: shader-readable where anything samples it, else the transfer destination
/// it was filled in.
pub(crate) const fn settled(usage: ImageUse) -> vk::ImageLayout {
    if usage.intersects(ImageUse::SAMPLED.union(ImageUse::GREY)) {
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    } else {
        vk::ImageLayout::TRANSFER_DST_OPTIMAL
    }
}

/// Why an image made for `usage` cannot be a copy's source (`src`) or destination, or `None`.
pub(crate) const fn image_copy_missing(usage: ImageUse, src: bool) -> Option<&'static str> {
    if src {
        if usage.contains(ImageUse::COPY_SRC) { None } else { Some("was not created as a copy source") }
    } else if usage.contains(ImageUse::COPY_DST) {
        None
    } else {
        Some("was not created as a copy destination")
    }
}

/// Why an image's chain cannot be blitted down from its base.
pub(crate) const fn mips_missing(usage: ImageUse) -> Option<&'static str> {
    match image_copy_missing(usage, true) {
        Some(w) => Some(w),
        None => image_copy_missing(usage, false),
    }
}

/// `[offset, offset + bytes)` lies inside `size`, without overflow.
pub(crate) const fn inside(offset: i64, bytes: i64, size: i64) -> bool {
    offset >= 0 && bytes >= 0 && offset <= size && bytes <= size - offset
}

/// [`inside`] with offset and length in whole 4-byte words.
pub(crate) const fn in_words(offset: i64, bytes: i64, size: i64) -> bool {
    inside(offset, bytes, size) && offset % 4 == 0 && bytes % 4 == 0
}

/// A tightly packed image block's bytes at `offset` fit `size`: the offset is on a word, the length is any. The
/// smallest mips of a one- or two-byte format hold one, two or six bytes, and Vulkan copies them as they are.
pub(crate) const fn image_block_fits(offset: i64, bytes: i64, size: i64) -> bool {
    inside(offset, bytes, size) && offset % 4 == 0
}

/// `[a_start, a_end)` overlaps `[b_start, b_start + b_bytes)` without adding offsets.
pub(crate) const fn overlaps(a_start: i64, a_end: i64, b_start: i64, b_bytes: i64) -> bool {
    if b_bytes <= 0 || a_end <= b_start {
        return false;
    }
    b_start >= a_start || b_bytes > a_start - b_start
}

/// Every transfer write before it ordered before every transfer access after it.
fn copy_order(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    let mb = [vk::MemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .dst_access_mask(vk::AccessFlags2::TRANSFER_READ | vk::AccessFlags2::TRANSFER_WRITE)];
    let di = vk::DependencyInfo::default().memory_barriers(&mb);
    // SAFETY: `cmd` records outside a render pass (uploads flush at the list's head); `mb` outlives the call.
    unsafe { sh.gpu.device.cmd_pipeline_barrier2(cmd, &di) };
    crate::device::timing::note_barrier(b);
}

/// A barrier record over every mip and layer of an image, nothing else named.
fn whole(handle: u64, aspect: u32) -> ImageBarrierRec {
    ImageBarrierRec {
        image_handle: handle,
        src_stage: 0,
        src_access: 0,
        dst_stage: 0,
        dst_access: 0,
        old_layout: 0,
        new_layout: 0,
        src_queue_family: QUEUE_FAMILY_IGNORED,
        dst_queue_family: QUEUE_FAMILY_IGNORED,
        aspect_mask: aspect,
        base_mip: 0,
        level_count: cb::REMAINING_MIPS,
        base_layer: 0,
        layer_count: cb::REMAINING_LAYERS,
    }
}

/// Records every pending upload into `cmd` ahead of a graphics list: the acquires of what the transfer queue
/// released, the zero fills, then every copy, each image left readable. An image or buffer destroyed since it was
/// queued is skipped. The queue empties only at [`commit`].
pub(crate) fn flush(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    if !b.exec.update.pending() {
        return;
    }
    b.exec.update.note_writes();
    // the first fills go out on the transfer queue: what it took leaves the queue, its images join the acquires
    crate::resources::transfer::ship(sh, b);
    b.exec.update.flushed = true;
    b.exec.update.images.clear();
    flush_acquires(sh, b, cmd);
    flush_zero(sh, b, cmd);
    flush_copies(sh, b, cmd);
}

/// The acquire half of each handover, in a batch of its own (a transition merged into an acquire would no
/// longer match the release).
fn flush_acquires(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    if b.exec.update.acquire.is_empty() {
        return;
    }
    let Some(tq) = sh.gpu.queues.transfer else {
        return;
    };
    let family = sh.gpu.queues.graphics.family;
    for i in 0..b.exec.update.acquire.len() {
        let id = b.exec.update.acquire[i];
        let Some(img) = b.res.images.get(id.0) else {
            continue;
        };
        let usage = ImageUse::from_bits_truncate(img.desc.usage);
        let to = settled(usage);
        let fmt = Format::from_u8(img.desc.fmt).unwrap_or(Format::Unknown);
        let mut rec = whole(vk::Handle::as_raw(img.image), crate::convert::aspect(fmt).as_raw());
        rec.old_layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL.as_raw() as u32;
        rec.new_layout = to.as_raw() as u32;
        rec.src_queue_family = tq.family;
        rec.dst_queue_family = family;
        let s = vk_handover_barrier_scope(true, rec.new_layout, cb::SHADER_STAGES, sh.gpu.mesh_stages);
        rec.src_stage = s.src_stage;
        rec.src_access = s.src_access;
        rec.dst_stage = s.dst_stage;
        rec.dst_access = s.dst_access;
        barriers::remember(b, id);
        barriers::queue_raw(b, rec);
        barriers::settle(b, id, to);
    }
    barriers::flush(sh, b, cmd);
}

/// Zero fills of the buffers made since the last submit.
fn flush_zero(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    if b.exec.update.zero.is_empty() {
        return;
    }
    for i in 0..b.exec.update.zero.len() {
        let z = b.exec.update.zero[i];
        if b.res.buffers.get(z.buffer.0).is_some() {
            barriers::use_buffer_raw(b, z.buffer, cb::STAGE_ALL_TRANSFER, cb::ACCESS_TRANSFER_WRITE);
        }
    }
    barriers::flush(sh, b, cmd);
    for i in 0..b.exec.update.zero.len() {
        let z = b.exec.update.zero[i];
        if let Some(buf) = b.res.buffers.get(z.buffer.0) {
            // SAFETY: `cmd` records outside a render pass; the buffer is live and was made a copy destination.
            unsafe { sh.gpu.device.cmd_fill_buffer(cmd, buf.buffer, z.offset, z.bytes, 0) };
        }
    }
}

/// Every queued copy: each destination's barrier first (one call), then the copies.
fn flush_copies(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    if b.exec.update.copies.is_empty() {
        return;
    }
    for i in 0..b.exec.update.copies.len() {
        let p = b.exec.update.copies[i];
        if p.buffer.0 != 0 {
            if b.res.buffers.get(p.buffer.0).is_some() {
                barriers::use_buffer_raw(b, p.buffer, cb::STAGE_ALL_TRANSFER, cb::ACCESS_TRANSFER_WRITE);
            }
        } else if !p.mips {
            barriers::transition(b, p.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true);
        }
    }
    barriers::flush(sh, b, cmd);
    next_seen(&mut b.exec.update);
    for i in 0..b.exec.update.copies.len() {
        let p = b.exec.update.copies[i];
        if p.buffer.0 != 0 {
            let Some(dst) = b.res.buffers.get(p.buffer.0).map(|x| x.buffer) else {
                continue;
            };
            if !mark_seen(&mut b.exec.update, p.buffer.0) {
                // a second copy into the same buffer in one batch: order it after the first
                copy_order(sh, b, cmd);
                next_seen(&mut b.exec.update);
                mark_seen(&mut b.exec.update, p.buffer.0);
            }
            let region = [vk::BufferCopy { src_offset: p.src_offset, dst_offset: p.dst_offset as u64, size: p.bytes }];
            // SAFETY: `cmd` records outside a render pass; `p.src` is staging this submit keeps alive until
            // its stamp passes; the destination is live, and its range was checked when the copy was queued.
            unsafe { sh.gpu.device.cmd_copy_buffer(cmd, p.src, dst, &region) };
            continue;
        }
        if b.res.images.get(p.image.0).is_none() {
            continue;
        }
        if p.mips {
            blit_mips(sh, b, cmd, p.image);
            continue;
        }
        let Some(img) = b.res.images.get(p.image.0) else {
            continue;
        };
        if img.layout != vk::ImageLayout::TRANSFER_DST_OPTIMAL {
            barriers::transition(b, p.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true);
            barriers::flush(sh, b, cmd);
        }
        let Some(img) = b.res.images.get(p.image.0) else {
            continue;
        };
        let region = [region_of(&p, img.desc.w, img.desc.h, img.desc.d, img.desc.kind, img.desc.fmt)];
        let image = img.image;
        // SAFETY: `cmd` records outside a render pass; the image is live and in TRANSFER_DST_OPTIMAL (just
        // moved there); `p.src` is staging kept alive until this submit's stamp passes.
        unsafe {
            sh.gpu.device.cmd_copy_buffer_to_image(cmd, p.src, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &region)
        };
        barriers::mark_written(b, p.image);
        b.exec.update.images.push(p.image);
    }
    for i in 0..b.exec.update.images.len() {
        let id = b.exec.update.images[i];
        if let Some(img) = b.res.images.get(id.0) {
            let to = settled(ImageUse::from_bits_truncate(img.desc.usage));
            barriers::transition(b, id, to, false);
        }
    }
}

/// Starts a new batch of "buffers seen".
fn next_seen(u: &mut Updates) {
    u.seen_gen = u.seen_gen.wrapping_add(1);
    if u.seen_gen == 0 {
        // a wrapped generation could match a stale entry: start over
        u.seen.iter_mut().for_each(|s| *s = (0, 0));
        u.seen_gen = 1;
    }
}

/// Marks buffer `id` seen in this batch; false when it already was.
fn mark_seen(u: &mut Updates, id: u32) -> bool {
    let slot = (id & INDEX_MASK) as usize;
    if slot >= u.seen.len() {
        u.seen.resize(slot + 1, (0, 0));
    }
    if u.seen[slot] == (id, u.seen_gen) {
        return false;
    }
    u.seen[slot] = (id, u.seen_gen);
    true
}

/// The staged bytes of `p` as one copy into its mip and layer.
pub(crate) fn region_of(p: &PendingCopy, w: i32, h: i32, d: i32, kind: u8, fmt: u8) -> vk::BufferImageCopy {
    let fmt = Format::from_u8(fmt).unwrap_or(Format::Unknown);
    let mip = p.mip.clamp(0, 31) as u32;
    let extent = if p.w > 0 {
        vk::Extent3D { width: p.w as u32, height: p.h.max(0) as u32, depth: 1 }
    } else {
        let vol = ImageKind::from_u8(kind) == Some(ImageKind::Tex3D);
        vk::Extent3D {
            width: (w >> mip).max(1) as u32,
            height: (h >> mip).max(1) as u32,
            depth: if vol { (d >> mip).max(1) as u32 } else { 1 },
        }
    };
    vk::BufferImageCopy {
        buffer_offset: p.src_offset,
        buffer_row_length: p.row_texels.max(0) as u32,
        buffer_image_height: 0,
        image_subresource: vk::ImageSubresourceLayers {
            aspect_mask: crate::convert::aspect(fmt),
            mip_level: mip,
            base_array_layer: p.layer.max(0) as u32,
            layer_count: 1,
        },
        image_offset: vk::Offset3D { x: p.x, y: p.y, z: 0 },
        image_extent: extent,
    }
}

/// Each mip from the one above it by a linear blit, every layer at once. False (logged) when the image was not
/// made both ends of a copy.
pub(crate) fn blit_mips(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, id: ImageId) -> bool {
    let Some(img) = b.res.images.get(id.0) else {
        return false;
    };
    let usage = ImageUse::from_bits_truncate(img.desc.usage);
    if let Some(why) = mips_missing(usage) {
        let label = img.label.as_str();
        b.faults.note(Refusal::BadArg, format_args!("GenerateMips: {label} {why}"));
        return false;
    }
    barriers::transition(b, id, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true);
    barriers::flush(sh, b, cmd);
    let Some(img) = b.res.images.get(id.0) else {
        return false;
    };
    let desc = img.desc;
    let image = img.image;
    let kind = ImageKind::from_u8(desc.kind);
    let layers = if matches!(kind, Some(ImageKind::Cube | ImageKind::CubeArray)) { desc.layers * 6 } else { desc.layers };
    let layers = layers.max(1) as u32;
    let vol = kind == Some(ImageKind::Tex3D);
    let ext = |m: i32| -> vk::Offset3D {
        vk::Offset3D {
            x: (desc.w >> m).max(1),
            y: (desc.h >> m).max(1),
            z: if vol { (desc.d >> m).max(1) } else { 1 },
        }
    };
    for m in 1..desc.mips.clamp(1, 32) {
        mip_barrier(sh, b, cmd, image, (m - 1) as u32);
        let blit = [vk::ImageBlit {
            src_subresource: vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: (m - 1) as u32,
                base_array_layer: 0,
                layer_count: layers,
            },
            src_offsets: [vk::Offset3D::default(), ext(m - 1)],
            dst_subresource: vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: m as u32,
                base_array_layer: 0,
                layer_count: layers,
            },
            dst_offsets: [vk::Offset3D::default(), ext(m)],
        }];
        // SAFETY: `cmd` records outside a render pass; level m-1 is in TRANSFER_SRC (the barrier above) and
        // level m in TRANSFER_DST (the whole image's transition); the image is live and both ends of a copy.
        unsafe {
            sh.gpu.device.cmd_blit_image(
                cmd,
                image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &blit,
                vk::Filter::LINEAR,
            )
        };
    }
    mips_settled(sh, b, cmd, id);
    true
}

/// One mip, every layer, from the fill or blit that wrote it into the source of the blit that reads it next.
fn mip_barrier(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, image: vk::Image, mip: u32) {
    let from = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
    let to = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
    let (ss, sa) = cb::layout_scope(from.as_raw() as u32);
    let (ss, sa) = cb::mesh_scope(ss, sa, sh.gpu.mesh_stages);
    let (ds, da) = cb::layout_scope(to.as_raw() as u32);
    let (ds, da) = cb::mesh_scope(ds, da, sh.gpu.mesh_stages);
    let bar = [vk::ImageMemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::from_raw(ss))
        .src_access_mask(vk::AccessFlags2::from_raw(sa & WRITE_ACCESS))
        .dst_stage_mask(vk::PipelineStageFlags2::from_raw(ds))
        .dst_access_mask(vk::AccessFlags2::from_raw(da))
        .old_layout(from)
        .new_layout(to)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: mip,
            level_count: 1,
            base_array_layer: 0,
            layer_count: vk::REMAINING_ARRAY_LAYERS,
        })];
    let di = vk::DependencyInfo::default().image_memory_barriers(&bar);
    // SAFETY: `cmd` records outside a render pass; the image is live; `bar` outlives the call.
    unsafe { sh.gpu.device.cmd_pipeline_barrier2(cmd, &di) };
    crate::device::timing::note_barrier(b);
}

/// The whole chain into its settled layout as one call: every level but the last from the transfer source its
/// blit read it in, the last from the destination.
fn mips_settled(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, id: ImageId) {
    let Some(img) = b.res.images.get(id.0) else {
        return;
    };
    let to = settled(ImageUse::from_bits_truncate(img.desc.usage));
    let fmt = Format::from_u8(img.desc.fmt).unwrap_or(Format::Unknown);
    let mut rec = whole(vk::Handle::as_raw(img.image), crate::convert::aspect(fmt).as_raw());
    let last = (img.desc.mips.max(1) - 1) as u32;
    // the chain claimed an alias member at its first barrier; this closes that member's write, nothing more
    barriers::claim_only(b, id, to, false);
    let (ds, da) = cb::layout_scope(to.as_raw() as u32);
    let (ds, da) = cb::mesh_scope(ds, da, sh.gpu.mesh_stages);
    rec.src_stage = cb::STAGE_ALL_TRANSFER;
    rec.src_access = cb::ACCESS_TRANSFER_WRITE;
    rec.dst_stage = ds;
    rec.dst_access = da;
    rec.new_layout = to.as_raw() as u32;
    if last > 0 {
        rec.old_layout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL.as_raw() as u32;
        rec.base_mip = 0;
        rec.level_count = last;
        barriers::queue_raw(b, rec);
    }
    rec.old_layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL.as_raw() as u32;
    rec.base_mip = last;
    rec.level_count = 1;
    barriers::queue_raw(b, rec);
    barriers::flush(sh, b, cmd);
    barriers::settle(b, id, to);
}

/// The submit carrying the flushed uploads reached the queue: the queue empties, and every buffer the flush
/// wrote is in use until that submit passes (a destroyed one is not freed under it). Call right after the
/// graphics submit succeeded: its stamp is read as the lane's last. The staging it read is sealed to the same
/// stamp by the recorder.
pub(crate) fn commit(b: &mut Backend) {
    if !b.exec.update.flushed {
        return;
    }
    // fills the transfer queue made are covered too: this submit waits that lane
    let stamp = sync::submits(b, Lane::Graphics);
    stamp_writes(b, stamp);
    let u = &mut b.exec.update;
    u.flushed = false;
    u.copies.clear();
    u.zero.clear();
    u.acquire.clear();
    u.images.clear();
    u.pending_bytes = 0;
}

/// The submit failed: the flushed uploads stay pending and flush again into the next list; the run ends. What
/// the transfer queue already took is running there, so the buffers noted stay in use until the next graphics
/// submit, which waits that lane.
pub(crate) fn unwind(b: &mut Backend) {
    let next = sync::submits(b, Lane::Graphics).saturating_add(1);
    stamp_writes(b, next);
    let u = &mut b.exec.update;
    u.flushed = false;
    u.images.clear();
    u.in_run = false;
}

/// Raises the last use of every buffer the flush wrote to graphics `stamp`, and forgets the list.
fn stamp_writes(b: &mut Backend, stamp: u64) {
    for i in 0..b.exec.update.wrote.len() {
        let id = b.exec.update.wrote[i];
        if let Some(x) = b.res.buffers.get_mut(id.0) {
            x.last_use = x.last_use.max(stamp);
        }
    }
    b.exec.update.wrote.clear();
}

/// Ends a run of back-to-back updates (any other op, or a new recording).
pub(crate) fn end_run(b: &mut Backend) {
    b.exec.update.in_run = false;
}

/// The run entry for buffer `id`, reset when its slot holds another id.
fn buf_run(runs: &mut Vec<BufRun>, id: u32) -> &mut BufRun {
    let slot = (id & INDEX_MASK) as usize;
    if slot >= runs.len() {
        runs.resize(slot + 1, BufRun::default());
    }
    let r = &mut runs[slot];
    if r.id != id {
        *r = BufRun { id, run: 0, max_end: 0 };
    }
    r
}

/// Orders a transfer write into `id`: writes in one run of updates into ranges no earlier write in the run
/// touched need no barrier between them; an overlap barriers and starts a new run.
pub(crate) fn begin_transfer_write(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, id: BufferId, offset: i64, bytes: i64) {
    let u = &mut b.exec.update;
    if !u.in_run {
        u.in_run = true;
        u.run = u.run.wrapping_add(1);
        u.ranges.clear();
    }
    let run = u.run;
    let r = *buf_run(&mut u.buf_runs, id.0);
    let mut disjoint = false;
    if r.run == run {
        if offset >= r.max_end {
            disjoint = true;
        } else if !u.ranges.is_full() {
            disjoint = !u.ranges.iter().any(|x| x.buffer == id.0 && overlaps(x.start, x.end, offset, bytes));
        }
    }
    let end = offset.saturating_add(bytes);
    if disjoint {
        let e = buf_run(&mut u.buf_runs, id.0);
        e.max_end = e.max_end.max(end);
        let _ = u.ranges.try_push(RunRange { buffer: id.0, start: offset, end });
        return;
    }
    let flags = {
        let bar = &mut b.exec.barriers;
        match bar.batch.as_mut() {
            Some(batch) => {
                let slot = (id.0 & INDEX_MASK) as usize;
                batch.use_buffer_checked(slot, cb::STAGE_ALL_TRANSFER, cb::ACCESS_TRANSFER_WRITE, bar.rendering)
            }
            None => 0,
        }
    };
    if flags & USE_FLAG_HAS_PENDING != 0 {
        barriers::flush(sh, b, cmd);
    }
    let u = &mut b.exec.update;
    if flags & USE_FLAG_ORDERED != 0 {
        u.run = u.run.wrapping_add(1);
        u.ranges.clear();
    }
    let run = u.run;
    let e = buf_run(&mut u.buf_runs, id.0);
    e.run = run;
    e.max_end = end;
    let _ = u.ranges.try_push(RunRange { buffer: id.0, start: offset, end });
}

/// The UpdateBuffer op: inline up to [`MAX_INLINE_UPDATE`], staged past it.
pub(crate) fn update_buffer(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, in_pass: bool, c: &UpdateBufferCmd, bytes: &[u8]) -> bool {
    if in_pass {
        b.faults.note(Refusal::BadArg, format_args!("UpdateBuffer inside a render pass"));
        return false;
    }
    let Some(buf) = b.res.buffers.get(c.buffer.0) else {
        b.faults.note(Refusal::Stale, format_args!("UpdateBuffer: stale buffer"));
        return false;
    };
    let size = buf.reach();
    let n = c.bytes as i64;
    if !in_words(c.offset, n, size) || bytes.len() as i64 != n {
        let label = buf.label.as_str();
        let (cb_, off) = (c.bytes, c.offset);
        b.faults.note(
            Refusal::BadArg,
            format_args!("UpdateBuffer of {cb_} bytes at {off} into {label}'s {size}, in whole words"),
        );
        return false;
    }
    if n == 0 {
        return true;
    }
    let dst = buf.buffer;
    begin_transfer_write(sh, b, cmd, c.buffer, c.offset, n);
    let staged = c.bytes > MAX_INLINE_UPDATE;
    if !staged {
        // SAFETY: `cmd` records outside a render pass; the range is inside the live buffer, in whole words and
        // at most 65536 bytes, as vkCmdUpdateBuffer asks; `bytes` is read during the call only.
        unsafe { sh.gpu.device.cmd_update_buffer(cmd, dst, c.offset as u64, bytes) };
    } else {
        // the ring's own no-room steps (take back finished blocks, wait the oldest out, give up spares): a bare
        // cut finds no room once every block is sealed, though all have long finished
        let Ok(s) = crate::resources::copy::stage(sh, b, bytes) else {
            return false;
        };
        let region = [vk::BufferCopy { src_offset: s.offset, dst_offset: c.offset as u64, size: n as u64 }];
        // SAFETY: `cmd` records outside a render pass; both buffers are live; the ranges were checked.
        unsafe { sh.gpu.device.cmd_copy_buffer(cmd, s.buffer, dst, &region) };
    }
    note_upload(b, c.buffer, n, staged);
    true
}

/// Counts an update against its buffer's label (the label moves out and back, so nothing is allocated).
fn note_upload(b: &mut Backend, id: BufferId, n: i64, staged: bool) {
    let Some(buf) = b.res.buffers.get_mut(id.0) else {
        return;
    };
    let label = core::mem::take(&mut buf.label);
    crate::device::timing::note_upload(b, &label, n, staged);
    if let Some(buf) = b.res.buffers.get_mut(id.0) {
        buf.label = label;
    }
}

/// The ZeroBuffer op: `bytes == 0` means to the end.
pub(crate) fn zero_buffer(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, in_pass: bool, c: &ZeroBufferCmd) -> bool {
    if in_pass {
        b.faults.note(Refusal::BadArg, format_args!("ZeroBuffer inside a render pass"));
        return false;
    }
    let Some(buf) = b.res.buffers.get(c.buffer.0) else {
        b.faults.note(Refusal::Stale, format_args!("ZeroBuffer: stale buffer"));
        return false;
    };
    let size = buf.reach();
    let n = if c.bytes == 0 { size.saturating_sub(c.offset) } else { c.bytes };
    if !in_words(c.offset, n, size) {
        let label = buf.label.as_str();
        let off = c.offset;
        b.faults.note(Refusal::BadArg, format_args!("ZeroBuffer: {n} bytes at {off} of {label}'s {size}, in whole words"));
        return false;
    }
    if n == 0 {
        return true;
    }
    let dst = buf.buffer;
    begin_transfer_write(sh, b, cmd, c.buffer, c.offset, n);
    // SAFETY: `cmd` records outside a render pass; the range is inside the live buffer, in whole words.
    unsafe { sh.gpu.device.cmd_fill_buffer(cmd, dst, c.offset as u64, n as u64, 0) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_needs_shared_bytes() {
        assert!(overlaps(0, 16, 8, 16));
        assert!(overlaps(8, 16, 0, 16));
        assert!(!overlaps(0, 16, 16, 4));
        assert!(!overlaps(16, 32, 0, 16));
        assert!(!overlaps(0, 16, 4, 0));
        // far offsets never overflow
        assert!(!overlaps(i64::MAX - 4, i64::MAX, 0, 8));
        assert!(overlaps(0, i64::MAX, i64::MAX - 8, 8));
    }

    #[test]
    fn words_and_bounds() {
        assert!(in_words(0, 16, 16));
        assert!(!in_words(2, 4, 16));
        assert!(!in_words(0, 6, 16));
        assert!(!in_words(12, 8, 16));
        assert!(!in_words(-4, 4, 16));
        assert!(!in_words(i64::MAX - 3, 8, i64::MAX));
        assert!(inside(16, 0, 16));
    }

    #[test]
    fn an_image_block_is_any_length_on_a_word() {
        // R8 1x1, Rg8 1x1, Rg8 3x1, R8 3x3
        for bytes in [1, 2, 6, 9] {
            assert!(image_block_fits(16, bytes, 32));
        }
        assert!(image_block_fits(28, 2, 30));
        assert!(!image_block_fits(28, 4, 30));
        assert!(!image_block_fits(2, 2, 16));
        assert!(!image_block_fits(-4, 2, 16));
        assert!(!image_block_fits(i64::MAX - 3, 8, i64::MAX));
    }

    #[test]
    fn sampled_images_settle_readable() {
        assert_eq!(settled(ImageUse::SAMPLED), vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        assert_eq!(settled(ImageUse::GREY), vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        assert_eq!(settled(ImageUse::COPY_DST), vk::ImageLayout::TRANSFER_DST_OPTIMAL);
    }

    #[test]
    fn mips_need_both_copy_ends() {
        assert_eq!(mips_missing(ImageUse::COPY_DST), Some("was not created as a copy source"));
        assert_eq!(mips_missing(ImageUse::COPY_SRC), Some("was not created as a copy destination"));
        assert_eq!(mips_missing(ImageUse::COPY_SRC | ImageUse::COPY_DST), None);
    }

    #[test]
    fn an_image_is_queued_for_acquire_once_and_can_be_forgotten() {
        let mut u = Updates::new();
        u.queue_acquire(ImageId(7));
        u.queue_acquire(ImageId(9));
        u.queue_acquire(ImageId(7));
        assert_eq!(u.acquire, [ImageId(7), ImageId(9)]);
        u.forget_acquire(ImageId(7));
        assert_eq!(u.acquire, [ImageId(9)]);
        u.forget_acquire(ImageId(7));
        assert_eq!(u.acquire, [ImageId(9)]);
        assert!(u.pending());
        u.forget_acquire(ImageId(9));
        assert!(!u.pending());
    }

    #[test]
    fn a_flush_notes_every_buffer_it_writes() {
        let copy = |buffer: u32, image: u32| PendingCopy {
            image: ImageId(image),
            buffer: BufferId(buffer),
            mip: 0,
            layer: 0,
            dst_offset: 0,
            src: vk::Buffer::null(),
            src_offset: 0,
            bytes: 4,
            mips: false,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            row_texels: 0,
        };
        let mut u = Updates::new();
        u.zero.push(ZeroRange { buffer: BufferId(3), offset: 0, bytes: vk::WHOLE_SIZE });
        u.copies.extend_from_slice(&[copy(3, 0), copy(0, 11), copy(5, 0), copy(5, 0)]);
        u.note_writes();
        // the zero fill and the copy into the same buffer note it once; an image copy notes nothing
        assert_eq!(u.wrote, [BufferId(3), BufferId(5)]);
    }

    #[test]
    fn seen_marks_once_per_batch() {
        let mut u = Updates::new();
        next_seen(&mut u);
        assert!(mark_seen(&mut u, 5));
        assert!(!mark_seen(&mut u, 5));
        assert!(mark_seen(&mut u, 5 | (1 << 20)));
        next_seen(&mut u);
        assert!(mark_seen(&mut u, 5 | (1 << 20)));
    }

    #[test]
    fn a_reused_buffer_slot_runs_fresh() {
        let mut v = Vec::new();
        buf_run(&mut v, 2).max_end = 64;
        assert_eq!(buf_run(&mut v, 2).max_end, 64);
        assert_eq!(buf_run(&mut v, 2 | (3 << 20)).max_end, 0);
    }
}
