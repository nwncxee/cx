//! Background uploads on the transfer queue: image levels staged in the transfer
//! lane's own ring, sent as one transfer submit per [`submit`], handed to the graphics family once that submit
//! finished, and tagged so the shim learns which uploads finished or failed. The queue also makes the first
//! fill of a new buffer or image ([`ship`]), which the next graphics submit waits out.
//!
//! A tag moves exactly once: from the open batch into a submitted batch or the failed queue, from a finished
//! batch into the done queue, and out to the caller through [`submit`] (failed) or [`poll`] (done), never past
//! the caller's buffer; what does not fit waits for the next call.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use ash::vk;

use cx_core::graphics::rhi::handles::INDEX_MASK;
use cx_core::graphics::vk::backend::transfer::vk_first_fill_eligible;
use cx_core::graphics::vk::backend::{
    vk_async_upload_image_eligible, vk_handover_barrier_scope, vk_has_async_staging_room, vk_image_region_inside, vk_level_bytes,
    IMAGE_KIND_TEX3D, REGION_BAD_MIP, REGION_OK, UPLOAD_ALIGN,
};
use cx_core::graphics::vk::barriers as cb;
use cx_core::graphics::vk::staging::BLOCK_FILLING;

use crate::backend::{Backend, Shared};
use crate::device::sync::{self, Lane};
use crate::error::{Outcome, Refusal};
use crate::execute::update::PendingCopy;
use crate::execute::{barriers, update};
use crate::resources::copy::StagingRing;
use crate::resources::images::{Backing, VkImg};
use crate::types::{BufferId, Format, ImageDescFfi, ImageId, ImageUse};

/// The name a transfer submit's faults carry.
const NAME: &str = "async textures";

/// One staged level waiting for the next [`submit`].
#[derive(Clone, Copy, Debug)]
struct AsyncCopy {
    image: ImageId,
    mip: i32,
    layer: i32,
    src: vk::Buffer,
    src_offset: u64,
}

/// A tag of the open batch and the image uploaded last before it (`NULL` when none was).
#[derive(Clone, Copy, Debug)]
struct OpenTag {
    tag: u32,
    image: ImageId,
}

/// A submitted batch: the transfer stamp that signals it done, the images it released and its tags.
#[derive(Default)]
struct Batch {
    stamp: u64,
    images: Vec<ImageId>,
    tags: Vec<u32>,
}

/// Transfer-lane state: the open batch, the submitted ones (oldest first, stamps increasing) and the tags not yet
/// handed out.
pub struct Transfer {
    /// The lane's staging: blocks the transfer family reads, sealed with transfer stamps.
    pub(crate) ring: StagingRing,
    copies: Vec<AsyncCopy>,
    /// The open batch's images, each once.
    images: Vec<ImageId>,
    tags: Vec<OpenTag>,
    /// The image [`upload`] staged last: the one a following [`tag`] names.
    last: ImageId,
    flying: VecDeque<Batch>,
    /// Finished batches kept for reuse, so a steady stream allocates nothing.
    spare: Vec<Batch>,
    done: VecDeque<u32>,
    failed: VecDeque<u32>,
    bars: Vec<vk::ImageMemoryBarrier2<'static>>,
    /// Levels copied so far (a count, not bytes).
    pub(crate) shipped: i64,
    pub(crate) batches: i64,
    ship: ShipScratch,
    /// The transfer stamp of the newest first-fill submit ([`ship`]), or 0.
    ship_stamp: u64,
}

impl Transfer {
    /// Nothing staged or in flight.
    pub const fn new() -> Self {
        Self {
            ring: StagingRing::for_transfer(),
            copies: Vec::new(),
            images: Vec::new(),
            tags: Vec::new(),
            last: ImageId::NULL,
            flying: VecDeque::new(),
            spare: Vec::new(),
            done: VecDeque::new(),
            failed: VecDeque::new(),
            bars: Vec::new(),
            shipped: 0,
            batches: 0,
            ship: ShipScratch::new(),
            ship_stamp: 0,
        }
    }

    /// Adds `id` to the open batch's images unless it is there already.
    fn note_image(&mut self, id: ImageId) {
        self.last = id;
        if self.images.last() != Some(&id) && !self.images.contains(&id) {
            self.images.push(id);
        }
    }

    /// Takes `id` and its staged levels out of the open batch; its staging bytes stay cut until the batch seals
    /// or unwinds. True when it was in the batch.
    fn drop_image(&mut self, id: ImageId) -> bool {
        let Some(at) = self.images.iter().position(|&i| i == id) else {
            return false;
        };
        self.images.remove(at);
        self.copies.retain(|c| c.image != id);
        true
    }

    /// Moves the open tags naming `id` to the failed queue.
    fn fail_tags_of(&mut self, id: ImageId) {
        let failed = &mut self.failed;
        self.tags.retain(|t| {
            if t.image == id {
                failed.push_back(t.tag);
                false
            } else {
                true
            }
        });
    }

    /// Drops the open batch: its tags fail, its filling staging blocks turn spare (no submit reads them).
    fn abort_open(&mut self) {
        self.failed.extend(self.tags.drain(..).map(|t| t.tag));
        self.copies.clear();
        self.images.clear();
        self.last = ImageId::NULL;
        self.ring.model.unwind(self.ring.now);
    }

    /// Fails every submitted batch's tags (the device was lost: none will signal). Their staging blocks stay
    /// sealed until close.
    fn fail_flying(&mut self) {
        while let Some(mut batch) = self.flying.pop_front() {
            self.failed.extend(batch.tags.drain(..));
            self.recycle(batch);
        }
    }

    /// The oldest submitted batch when its stamp is `<= completed`.
    fn take_finished(&mut self, completed: u64) -> Option<Batch> {
        match self.flying.front() {
            Some(batch) if batch.stamp <= completed => self.flying.pop_front(),
            _ => None,
        }
    }

    fn recycle(&mut self, mut batch: Batch) {
        batch.stamp = 0;
        batch.images.clear();
        batch.tags.clear();
        self.spare.push(batch);
    }

    /// Takes `id` out of every submitted batch's images: its image was remade, so what those batches released
    /// is gone and nothing is left to acquire. Their tags still finish with them.
    fn forget_flying(&mut self, id: ImageId) {
        for batch in self.flying.iter_mut() {
            batch.images.retain(|&i| i != id);
        }
    }

    /// The newest submitted batch's stamp that writes `id`, or 0.
    fn newest_hold(&self, id: ImageId) -> u64 {
        self.flying.iter().rev().find(|b| b.images.contains(&id)).map_or(0, |b| b.stamp)
    }
}

impl Default for Transfer {
    fn default() -> Self {
        Self::new()
    }
}

/// Does the device have a transfer queue?
pub(crate) fn has_transfer(sh: &Shared) -> bool {
    sh.gpu.queues.transfer.is_some()
}

/// The transfer lane is open: a queue and its timeline.
fn has_lane(b: &Backend) -> bool {
    b.dev.sync.sems[Lane::Transfer.index()] != vk::Semaphore::null()
}

/// Has the async staging room for `bytes` more?
pub(crate) fn has_room(b: &Backend, bytes: i64) -> bool {
    let t = &b.res.transfer;
    let (open_blocks, open_bytes) = t.ring.model.tally(BLOCK_FILLING);
    vk_has_async_staging_room(has_lane(b), t.flying.len(), open_blocks, t.ring.model.in_flight, open_bytes, bytes)
}

/// Why a level cannot be uploaded (see [`check_level`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LevelFault {
    /// No such mip, or the bytes are not its size; `holds` is the clamped mip's size.
    Mip { holds: i64 },
    /// No such layer of `layers`.
    Layer { layers: i32 },
    /// The image's size is past what a level's size is computed for.
    Size,
}

/// Can `len` bytes fill mip `mip` of layer `layer` of an image made as `d`, whole?
pub(crate) fn check_level(d: &ImageDescFfi, mip: i32, layer: i32, len: usize) -> Result<(), LevelFault> {
    if !(0..=65_536).contains(&d.w) || !(0..=65_536).contains(&d.h) || !(0..=4_096).contains(&d.d) {
        return Err(LevelFault::Size);
    }
    if !(0..=i32::MAX / 6).contains(&d.layers) {
        return Err(LevelFault::Size);
    }
    let holds = |m: i32| vk_level_bytes(d.kind, d.fmt, d.w, d.h, d.d, m.clamp(0, (d.mips - 1).max(0)));
    let vol = d.kind == IMAGE_KIND_TEX3D;
    // a volume has one layer: check its whole first slice; anything else one layer, as one slice
    let r = vk_image_region_inside(d.kind, d.w, d.h, d.d, d.mips, d.layers, mip, 0, 0, if vol { 0 } else { layer }, 1, 1, 1);
    if r.code == REGION_BAD_MIP {
        return Err(LevelFault::Mip { holds: holds(mip) });
    }
    if r.code != REGION_OK || (vol && layer != 0) {
        return Err(LevelFault::Layer { layers: if vol { 1 } else { r.eff_layers } });
    }
    if i64::try_from(len).unwrap_or(i64::MAX) != holds(mip) {
        return Err(LevelFault::Mip { holds: holds(mip) });
    }
    Ok(())
}

/// May `img` take async uploads now (no alias group, not refused async, not depth, never filled)?
fn async_ok(img: &VkImg) -> bool {
    let alias = matches!(img.backing, Backing::Alias { .. });
    vk_async_upload_image_eligible(alias, img.desc.usage, img.desc.fmt, img.layout.as_raw() as u32)
}

/// Stages one mip of one layer for the next [`submit`]. `Unsupported` (unlogged) when there is
/// no transfer lane or the image cannot take async uploads, `NoRoom` (unlogged) when staging is full: the caller
/// uploads another way or later.
pub(crate) fn upload(sh: &Shared, b: &mut Backend, id: ImageId, mip: i32, layer: i32, bytes: &[u8]) -> Outcome<()> {
    if !has_lane(b) {
        return Err(Refusal::Unsupported);
    }
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let Some(img) = b.res.images.get(id.0) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("UploadAsync: stale image")));
    };
    if !async_ok(img) {
        return Err(Refusal::Unsupported);
    }
    if let Some(why) = update::image_copy_missing(ImageUse::from_bits_truncate(img.desc.usage), false) {
        return Err(b.faults.note(Refusal::BadArg, format_args!("UploadAsync into {}: it {why}", img.label)));
    }
    match check_level(&img.desc, mip, layer, bytes.len()) {
        Ok(()) => {}
        Err(LevelFault::Mip { holds }) => {
            return Err(b.faults.note(
                Refusal::BadArg,
                format_args!("UploadAsync into {}: {} bytes for mip {mip}, which holds {holds}", img.label, bytes.len()),
            ));
        }
        Err(LevelFault::Layer { layers }) => {
            return Err(b.faults.note(
                Refusal::BadArg,
                format_args!("UploadAsync into {}: layer {layer} is not one of its {layers}", img.label),
            ));
        }
        Err(LevelFault::Size) => {
            return Err(b.faults.note(
                Refusal::BadArg,
                format_args!("UploadAsync into {}: its size is past what a level is uploaded for", img.label),
            ));
        }
    }
    let t = &mut b.res.transfer;
    let Some(s) = t.ring.alloc(sh, bytes.len() as u64, UPLOAD_ALIGN) else {
        return Err(Refusal::NoRoom);
    };
    // SAFETY: `s.mapped` points at `s.len == bytes.len()` bytes of a persistently mapped, host-coherent staging
    // block, freshly cut from the filling block, which no submit reads; `bytes` is caller memory, not the mapping.
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), s.mapped, bytes.len()) };
    t.copies.push(AsyncCopy { image: id, mip, layer, src: s.buffer, src_offset: s.offset });
    t.note_image(id);
    Ok(())
}

/// Tags the uploads staged since the last tag: [`poll`] hands it back once their batch
/// finished, [`submit`] when it failed.
pub(crate) fn tag(b: &mut Backend, tag: u32) {
    let t = &mut b.res.transfer;
    t.tags.push(OpenTag { tag, image: t.last });
}

/// Drops the unsubmitted uploads to `id`: a chain that failed midway, or an image being
/// destroyed.
pub(crate) fn cancel_image(b: &mut Backend, id: ImageId) {
    b.res.transfer.drop_image(id);
}

/// The transfer stamp of the newest submitted batch that writes `id`, or 0: an image is not freed before the
/// transfer lane passed it (#753). An image a first fill released and no graphics list acquired yet is held by
/// the newest first-fill submit.
pub(crate) fn held_until(b: &Backend, id: ImageId) -> u64 {
    let t = &b.res.transfer;
    let hold = t.newest_hold(id);
    if hold == 0 && !sync::passed(b, Lane::Transfer, t.ship_stamp) && b.exec.update.acquire.contains(&id) {
        return t.ship_stamp;
    }
    hold
}

/// Image `id` was remade under the same id (a move back): the image the transfer queue filled and released is
/// retired, so its acquire is dropped, queued or still to be queued by [`poll`]. An acquire of the new image
/// would name a release that never happened and a layout it was never in. Call once the transfer lane has
/// passed every write to the old image ([`crate::resources::residency::quiet_transfer`]).
pub(crate) fn forget_handover(b: &mut Backend, id: ImageId) {
    update::forget_acquire(b, id);
    b.res.transfer.forget_flying(id);
}

/// Queues the graphics acquire of `id`, once: two acquires of one image in a list would be two identical
/// barriers for one release.
fn acquire_once(b: &mut Backend, id: ImageId) {
    update::queue_acquire(b, id);
}

/// The name a first-fill submit's faults carry.
const FILLS: &str = "first fills";

/// What [`ship`] sorted the queued copies into, kept between calls so a steady stream of fills allocates nothing.
#[derive(Default)]
struct ShipScratch {
    /// The first fills, in queue order.
    sent: Vec<PendingCopy>,
    /// Every other copy, in queue order: the graphics list records these.
    left: Vec<PendingCopy>,
    /// Images whose chain is blitted in this batch: their base fill stays beside the blits that read it.
    mipped: Vec<ImageId>,
    /// The images `sent` fills, each once.
    images: Vec<ImageId>,
}

impl ShipScratch {
    const fn new() -> Self {
        Self { sent: Vec::new(), left: Vec::new(), mipped: Vec::new(), images: Vec::new() }
    }

    fn clear(&mut self) {
        self.sent.clear();
        self.left.clear();
        self.mipped.clear();
        self.images.clear();
    }
}

/// Sends the queued first fills on the transfer queue ahead of the graphics list being recorded: the
/// zero fills of new buffers, then every copy into a buffer no recording used yet or an image never written.
/// The next graphics submit that records commands waits the fills out and acquires the images; the copies left
/// in the queue ride that list. Without a transfer queue, or when the transfer submit is refused, the graphics
/// list makes every fill. Called at the head of a graphics recording, before the queue is flushed into it.
pub(crate) fn ship(sh: &Shared, b: &mut Backend) {
    if sh.is_lost() || !has_transfer(sh) || !has_lane(b) {
        return;
    }
    if b.exec.update.copies.is_empty() && b.exec.update.zero.is_empty() {
        return;
    }
    let mut s = core::mem::take(&mut b.res.transfer.ship);
    s.clear();
    sort_fills(b, &mut s);
    if !s.sent.is_empty() || !b.exec.update.zero.is_empty() {
        send_fills(sh, b, &s);
    }
    b.res.transfer.ship = s;
}

/// Splits the queued copies into the first fills and the rest.
fn sort_fills(b: &Backend, s: &mut ShipScratch) {
    let copies = &b.exec.update.copies;
    for p in copies.iter() {
        if p.mips && !s.mipped.contains(&p.image) {
            s.mipped.push(p.image);
        }
    }
    for p in copies.iter() {
        if !first_fill(b, p, &s.mipped) {
            s.left.push(*p);
            continue;
        }
        s.sent.push(*p);
        if p.buffer.0 == 0 && !s.images.contains(&p.image) {
            s.images.push(p.image);
        }
    }
}

/// Is `p` a first fill the transfer queue may make? An alias member's fill stays on the
/// graphics queue, whose barriers claim the group's memory for it.
fn first_fill(b: &Backend, p: &PendingCopy, mipped: &[ImageId]) -> bool {
    if p.mips {
        return false;
    }
    if p.buffer.0 != 0 {
        let buf = b.res.buffers.get(p.buffer.0);
        let slot = (p.buffer.0 & INDEX_MASK) as usize;
        let epoch = b.exec.barriers.batch.as_ref().map_or(-1, |x| x.buf_epoch_of(slot));
        let memory = buf.map_or(0, |x| x.desc.memory);
        return vk_first_fill_eligible(false, true, buf.is_some(), epoch, memory, false, false, 0, 0, 0);
    }
    let img_mipped = mipped.contains(&p.image);
    let img = if img_mipped { None } else { b.res.images.get(p.image.0) };
    let img = img.filter(|i| matches!(i.backing, Backing::Own(_)));
    let (layout, usage, fmt) = img.map_or((0, 0, 0), |i| (i.layout.as_raw() as u32, i.desc.usage, i.desc.fmt));
    vk_first_fill_eligible(false, false, false, 0, 0, img_mipped, img.is_some(), layout, usage, fmt)
}

/// Records and submits the fills `s` holds; on success they leave the upload queue and their images wait for
/// the graphics acquire.
fn send_fills(sh: &Shared, b: &mut Backend, s: &ShipScratch) {
    // a refused slot was logged by `take_slot`; the graphics list makes the fills
    let Ok((slot, sc)) = sync::take_slot(sh, b, Lane::Transfer) else {
        return;
    };
    let dev = &sh.gpu.device;
    // SAFETY: `take_slot` hands out a slot whose last submit finished, so no pending work uses its pool.
    if let Err(r) = unsafe { dev.reset_command_pool(sc.pool, vk::CommandPoolResetFlags::empty()) } {
        b.faults.note(Refusal::Driver, format_args!("{FILLS}: vkResetCommandPool returned {r:?}"));
        return;
    }
    let bi = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    // SAFETY: the pool was just reset, so `sc.cmd` is in the initial state; `bi` lives across the call.
    if let Err(r) = unsafe { dev.begin_command_buffer(sc.cmd, &bi) } {
        b.faults.note(Refusal::Driver, format_args!("{FILLS}: vkBeginCommandBuffer returned {r:?}"));
        return;
    }
    record_fills(sh, b, sc.cmd, s);
    // SAFETY: `sc.cmd` is recording (begun above) and outside any render pass.
    if let Err(r) = unsafe { dev.end_command_buffer(sc.cmd) } {
        b.faults.note(Refusal::Driver, format_args!("{FILLS}: vkEndCommandBuffer returned {r:?}"));
        return;
    }
    let stamp = match sync::submit_transfer(sh, b, sc.cmd, Some(slot), true, FILLS) {
        Ok(stamp) => stamp,
        Err(e) => {
            b.faults.note(e, format_args!("the transfer queue refused its fills ({e:?}): the graphics queue makes them"));
            return;
        }
    };
    let t = &mut b.res.transfer;
    t.shipped = t.shipped.saturating_add(s.sent.len() as i64);
    t.ship_stamp = stamp;
    for &id in s.images.iter() {
        barriers::settle(b, id, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
        acquire_once(b, id);
    }
    // the buffers this submit fills: no graphics stamp covers a write made here, so a destroyed one's retire
    // waits for this lane too
    for i in 0..b.exec.update.zero.len() {
        let z = b.exec.update.zero[i];
        note_shipped(b, z.buffer, stamp);
    }
    for p in s.sent.iter() {
        if p.buffer.0 != 0 {
            note_shipped(b, p.buffer, stamp);
        }
    }
    let u = &mut b.exec.update;
    u.copies.clear();
    u.copies.extend_from_slice(&s.left);
    u.zero.clear();
    u.pending_bytes = s.left.iter().fold(0u64, |n, p| n.saturating_add(p.bytes));
}

/// Buffer `id` is written by the first-fill submit signalling transfer stamp `stamp`.
fn note_shipped(b: &mut Backend, id: BufferId, stamp: u64) {
    if let Some(buf) = b.res.buffers.get_mut(id.0) {
        buf.shipped_at = buf.shipped_at.max(stamp);
    }
}

/// The fills' commands: the zero fills, every image to a transfer destination, the copies, then each image
/// released to the graphics family in the layout it settles in (acquired by `update::flush_acquires`).
fn record_fills(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, s: &ShipScratch) {
    let dev = &sh.gpu.device;
    let gfam = sh.gpu.queues.graphics.family;
    let tfam = sh.gpu.queues.transfer.map_or(gfam, |q| q.family);
    let imgs = &b.res.images;
    let bufs = &b.res.buffers;
    let zero = &b.exec.update.zero;
    let bars = &mut b.res.transfer.bars;
    write_order(sh, cmd);
    let mut zeroed = false;
    for z in zero.iter() {
        if let Some(buf) = bufs.get(z.buffer.0) {
            // SAFETY: `cmd` is recording outside a render pass; the buffer is live and a copy destination.
            unsafe { dev.cmd_fill_buffer(cmd, buf.buffer, z.offset, z.bytes, 0) };
            zeroed = true;
        }
    }
    if zeroed {
        write_order(sh, cmd);
    }
    bars.clear();
    for &id in s.images.iter() {
        let Some(img) = imgs.get(id.0) else {
            continue;
        };
        // explicit IGNORED: ash's default queue family indices are 0, which would ask for an ownership transfer
        bars.push(
            vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::NONE)
                .src_access_mask(vk::AccessFlags2::NONE)
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
                .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(img.image)
                .subresource_range(whole(img)),
        );
    }
    barrier(sh, cmd, bars);
    // where the run of buffer copies no write-ordering barrier splits began
    let mut run = 0;
    for (i, p) in s.sent.iter().enumerate() {
        if p.buffer.0 != 0 {
            let Some(dst) = bufs.get(p.buffer.0) else {
                continue;
            };
            if s.sent[run..i].iter().any(|q| q.buffer == p.buffer) {
                // a second copy into the same buffer: ordered after the first
                write_order(sh, cmd);
                run = i;
            }
            let region = [vk::BufferCopy { src_offset: p.src_offset, dst_offset: p.dst_offset as u64, size: p.bytes }];
            // SAFETY: `cmd` is recording outside a render pass; `p.src` is staging the next graphics submit
            // seals, and that submit waits this one; the destination is live and its range was checked when
            // the copy was queued.
            unsafe { dev.cmd_copy_buffer(cmd, p.src, dst.buffer, &region) };
            continue;
        }
        let Some(img) = imgs.get(p.image.0) else {
            continue;
        };
        let d = &img.desc;
        let region = [update::region_of(p, d.w, d.h, d.d, d.kind, d.fmt)];
        // SAFETY: `cmd` is recording outside a render pass; `p.src` is live staging holding the level at
        // the region's offset and `img.image` was just moved to TRANSFER_DST_OPTIMAL.
        unsafe { dev.cmd_copy_buffer_to_image(cmd, p.src, img.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &region) };
    }
    // one family: no ownership to hand over; the graphics side's transition and the timeline join order it
    if tfam == gfam {
        return;
    }
    bars.clear();
    for &id in s.images.iter() {
        let Some(img) = imgs.get(id.0) else {
            continue;
        };
        let to = update::settled(ImageUse::from_bits_truncate(img.desc.usage));
        let scope = vk_handover_barrier_scope(false, to.as_raw() as u32, cb::SHADER_STAGES, sh.gpu.mesh_stages);
        bars.push(
            vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::from_raw(scope.src_stage))
                .src_access_mask(vk::AccessFlags2::from_raw(scope.src_access))
                .dst_stage_mask(vk::PipelineStageFlags2::from_raw(scope.dst_stage))
                .dst_access_mask(vk::AccessFlags2::from_raw(scope.dst_access))
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(to)
                .src_queue_family_index(tfam)
                .dst_queue_family_index(gfam)
                .image(img.image)
                .subresource_range(whole(img)),
        );
    }
    barrier(sh, cmd, bars);
}

/// Every transfer write before it ordered before every transfer access after it.
fn write_order(sh: &Shared, cmd: vk::CommandBuffer) {
    let mb = [vk::MemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .dst_access_mask(vk::AccessFlags2::TRANSFER_READ | vk::AccessFlags2::TRANSFER_WRITE)];
    let di = vk::DependencyInfo::default().memory_barriers(&mb);
    // SAFETY: `cmd` is recording outside a render pass; `mb` and `di` live across the call.
    unsafe { sh.gpu.device.cmd_pipeline_barrier2(cmd, &di) };
}

/// Sends the open batch on the transfer queue without waiting. Writes the tags that
/// failed, this call's and those an earlier call had no room for, into `failed` (at most its length) and returns
/// how many; a refused batch is noted as a fault and its tags fail, so this is `Ok` either way.
pub(crate) fn submit(sh: &Shared, b: &mut Backend, failed: &mut [u32]) -> Outcome<usize> {
    if sh.is_lost() {
        let t = &mut b.res.transfer;
        t.fail_flying();
        t.abort_open();
        return Ok(drain_into(&mut t.failed, failed));
    }
    if !has_lane(b) || b.res.transfer.copies.is_empty() {
        return Ok(abort(b, failed));
    }
    recheck(b);
    if b.res.transfer.copies.is_empty() {
        return Ok(abort(b, failed));
    }
    let Ok((slot, sc)) = sync::take_slot(sh, b, Lane::Transfer) else {
        return Ok(abort(b, failed));
    };
    let dev = &sh.gpu.device;
    // SAFETY: `take_slot` hands out a slot whose last submit finished, so no pending work uses its pool.
    if let Err(r) = unsafe { dev.reset_command_pool(sc.pool, vk::CommandPoolResetFlags::empty()) } {
        b.faults.note(Refusal::Driver, format_args!("{NAME}: vkResetCommandPool returned {r:?}"));
        return Ok(abort(b, failed));
    }
    let bi = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    // SAFETY: the pool was just reset, so `sc.cmd` is in the initial state; `bi` lives across the call.
    if let Err(r) = unsafe { dev.begin_command_buffer(sc.cmd, &bi) } {
        b.faults.note(Refusal::Driver, format_args!("{NAME}: vkBeginCommandBuffer returned {r:?}"));
        return Ok(abort(b, failed));
    }
    record(sh, b, sc.cmd);
    // SAFETY: `sc.cmd` is recording (begun above) and outside any render pass.
    if let Err(r) = unsafe { dev.end_command_buffer(sc.cmd) } {
        b.faults.note(Refusal::Driver, format_args!("{NAME}: vkEndCommandBuffer returned {r:?}"));
        return Ok(abort(b, failed));
    }
    match sync::submit_transfer(sh, b, sc.cmd, Some(slot), false, NAME) {
        Ok(stamp) => commit(b, stamp),
        Err(e) => {
            b.faults.note(e, format_args!("the transfer queue refused an async texture batch ({e:?})"));
            return Ok(abort(b, failed));
        }
    }
    Ok(drain_into(&mut b.res.transfer.failed, failed))
}

/// Drops the open batch (its tags fail) and hands out the failed tags.
fn abort(b: &mut Backend, failed: &mut [u32]) -> usize {
    let t = &mut b.res.transfer;
    t.abort_open();
    drain_into(&mut t.failed, failed)
}

/// Takes out of the open batch every image destroyed since its upload or no longer async-eligible (filled or
/// bound on the graphics queue meanwhile); their tags fail: copied regardless, a level lands over
/// that fill or in whatever holds a destroyed image's id.
fn recheck(b: &mut Backend) {
    let mut i = 0;
    while i < b.res.transfer.images.len() {
        let id = b.res.transfer.images[i];
        let keep = match b.res.images.get(id.0) {
            None => {
                b.faults.note(
                    Refusal::Stale,
                    format_args!("SubmitAsyncTransfers: an image was destroyed with its uploads still staged"),
                );
                false
            }
            Some(img) if !async_ok(img) => {
                b.faults.note(
                    Refusal::BadArg,
                    format_args!("SubmitAsyncTransfers: {} was used elsewhere after UploadAsync; its uploads were dropped", img.label),
                );
                false
            }
            Some(_) => true,
        };
        if keep {
            i += 1;
        } else {
            let t = &mut b.res.transfer;
            t.drop_image(id);
            t.fail_tags_of(id);
        }
    }
}

/// The open batch's commands: every image to a transfer destination, the copies, then each image released to
/// the graphics family in the layout it settles in (acquired by `update::flush_acquires` with the same range).
fn record(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    let gfam = sh.gpu.queues.graphics.family;
    let tfam = sh.gpu.queues.transfer.map_or(gfam, |q| q.family);
    let imgs = &b.res.images;
    let Transfer { bars, images, copies, .. } = &mut b.res.transfer;
    bars.clear();
    for &id in images.iter() {
        let Some(img) = imgs.get(id.0) else {
            continue;
        };
        // explicit IGNORED: ash's default queue family indices are 0, which would ask for an ownership transfer
        bars.push(
            vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::NONE)
                .src_access_mask(vk::AccessFlags2::NONE)
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
                .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(img.image)
                .subresource_range(whole(img)),
        );
    }
    barrier(sh, cmd, bars);
    for c in copies.iter() {
        let Some(img) = imgs.get(c.image.0) else {
            continue;
        };
        let r = copy_region(c, &img.desc);
        // SAFETY: `cmd` is recording outside a render pass; `c.src` is a live staging buffer holding the level at
        // `r.buffer_offset` and `img.image` was just moved to TRANSFER_DST_OPTIMAL; `r` lives across the call.
        unsafe {
            sh.gpu.device.cmd_copy_buffer_to_image(
                cmd,
                c.src,
                img.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                core::slice::from_ref(&r),
            )
        };
    }
    // one family: no ownership to hand over; the graphics side's transition and the timeline join order it
    if tfam == gfam {
        return;
    }
    bars.clear();
    for &id in images.iter() {
        let Some(img) = imgs.get(id.0) else {
            continue;
        };
        let to = update::settled(ImageUse::from_bits_truncate(img.desc.usage));
        let s = vk_handover_barrier_scope(false, to.as_raw() as u32, cb::SHADER_STAGES, sh.gpu.mesh_stages);
        bars.push(
            vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::from_raw(s.src_stage))
                .src_access_mask(vk::AccessFlags2::from_raw(s.src_access))
                .dst_stage_mask(vk::PipelineStageFlags2::from_raw(s.dst_stage))
                .dst_access_mask(vk::AccessFlags2::from_raw(s.dst_access))
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(to)
                .src_queue_family_index(tfam)
                .dst_queue_family_index(gfam)
                .image(img.image)
                .subresource_range(whole(img)),
        );
    }
    barrier(sh, cmd, bars);
}

/// One `vkCmdPipelineBarrier2` with `bars`, if any.
fn barrier(sh: &Shared, cmd: vk::CommandBuffer, bars: &[vk::ImageMemoryBarrier2<'_>]) {
    if bars.is_empty() {
        return;
    }
    let dep = vk::DependencyInfo::default().image_memory_barriers(bars);
    // SAFETY: `cmd` is recording outside a render pass; `dep` and the barriers it points at live across the call
    // and name live images.
    unsafe { sh.gpu.device.cmd_pipeline_barrier2(cmd, &dep) };
}

/// Every mip and layer of `img`.
fn whole(img: &VkImg) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: crate::convert::aspect(Format::from_u8(img.desc.fmt).unwrap_or(Format::Unknown)),
        base_mip_level: 0,
        level_count: vk::REMAINING_MIP_LEVELS,
        base_array_layer: 0,
        layer_count: vk::REMAINING_ARRAY_LAYERS,
    }
}

/// The copy of one whole level, tightly packed at the staging offset.
fn copy_region(c: &AsyncCopy, d: &ImageDescFfi) -> vk::BufferImageCopy {
    let mip = c.mip.clamp(0, 31) as u32;
    let vol = d.kind == IMAGE_KIND_TEX3D;
    vk::BufferImageCopy {
        buffer_offset: c.src_offset,
        buffer_row_length: 0,
        buffer_image_height: 0,
        image_subresource: vk::ImageSubresourceLayers {
            aspect_mask: crate::convert::aspect(Format::from_u8(d.fmt).unwrap_or(Format::Unknown)),
            mip_level: mip,
            base_array_layer: if vol { 0 } else { c.layer.max(0) as u32 },
            layer_count: 1,
        },
        image_offset: vk::Offset3D::default(),
        image_extent: vk::Extent3D {
            width: (d.w >> mip).max(1) as u32,
            height: (d.h >> mip).max(1) as u32,
            depth: if vol { (d.d >> mip).max(1) as u32 } else { 1 },
        },
    }
}

/// The open batch went out as transfer stamp `stamp`: its staging is sealed with that stamp, its images are
/// tracked in the transfer destination layout until acquired, and it joins the submitted batches.
fn commit(b: &mut Backend, stamp: u64) {
    let t = &mut b.res.transfer;
    t.ring.seal(stamp);
    t.shipped = t.shipped.saturating_add(t.copies.len() as i64);
    t.batches = t.batches.saturating_add(1);
    let mut batch = t.spare.pop().unwrap_or_default();
    batch.stamp = stamp;
    batch.images.extend_from_slice(&t.images);
    batch.tags.extend(t.tags.iter().map(|o| o.tag));
    t.copies.clear();
    t.tags.clear();
    t.last = ImageId::NULL;
    for i in 0..b.res.transfer.images.len() {
        let id = b.res.transfer.images[i];
        barriers::settle(b, id, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
    }
    let t = &mut b.res.transfer;
    t.images.clear();
    t.flying.push_back(batch);
}

/// Hands out the tags of uploads that finished into `done` (at most its length) and returns how many.
/// Each finished batch's live images are queued for the graphics acquire, and the next
/// graphics submit waits its stamp; its staging returns to the ring. Never waits.
pub(crate) fn poll(sh: &Shared, b: &mut Backend, done: &mut [u32]) -> usize {
    if !has_lane(b) {
        return 0;
    }
    if !b.res.transfer.flying.is_empty() {
        let completed = sync::refresh_lane(sh, b, Lane::Transfer);
        while let Some(batch) = b.res.transfer.take_finished(completed) {
            let mut live = false;
            for &id in &batch.images {
                if b.res.images.get(id.0).is_some() {
                    acquire_once(b, id);
                    live = true;
                }
            }
            if live {
                b.dev.sync.timeline.request_transfer_join(i64::try_from(batch.stamp).unwrap_or(i64::MAX));
            }
            let t = &mut b.res.transfer;
            t.done.extend(batch.tags.iter().copied());
            t.recycle(batch);
        }
        b.res.transfer.ring.release(completed);
    }
    let t = &mut b.res.transfer;
    // polls (about one a frame) also age idle spares, so staging left from a burst is trimmed once streaming stops
    t.ring.now = t.ring.now.saturating_add(1);
    t.ring.trim(sh, false);
    drain_into(&mut t.done, done)
}

/// Drops every open and submitted upload and frees the lane's staging. Precondition: the device is idle (close).
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let t = &mut b.res.transfer;
    t.copies.clear();
    t.images.clear();
    t.tags.clear();
    t.last = ImageId::NULL;
    t.flying.clear();
    t.spare.clear();
    t.done.clear();
    t.failed.clear();
    t.bars.clear();
    t.ship.clear();
    t.ship_stamp = 0;
    t.ring.destroy_all(sh);
}

/// Moves the oldest tags of `q` into `out`, as many as fit; returns how many.
fn drain_into(q: &mut VecDeque<u32>, out: &mut [u32]) -> usize {
    let n = q.len().min(out.len());
    for (slot, tag) in out.iter_mut().zip(q.drain(..n)) {
        *slot = tag;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ImageKind, Format};

    fn desc(kind: ImageKind, w: i32, h: i32, d: i32, mips: i32, layers: i32) -> ImageDescFfi {
        ImageDescFfi { kind: kind as u8, fmt: Format::Rgba8 as u8, usage: 0, w, h, d, mips, layers, samples: 1 }
    }

    fn copy(image: u32, mip: i32, layer: i32) -> AsyncCopy {
        AsyncCopy { image: ImageId(image), mip, layer, src: vk::Buffer::null(), src_offset: 0 }
    }

    fn batch(stamp: u64, images: &[u32], tags: &[u32]) -> Batch {
        Batch { stamp, images: images.iter().map(|&i| ImageId(i)).collect(), tags: tags.to_vec() }
    }

    #[test]
    fn drain_never_writes_past_the_buffer_and_keeps_the_rest() {
        let mut q: VecDeque<u32> = [1, 2, 3].into_iter().collect();
        let mut out = [0u32; 2];
        assert_eq!(drain_into(&mut q, &mut out), 2);
        assert_eq!(out, [1, 2]);
        assert_eq!(drain_into(&mut q, &mut []), 0);
        let mut more = [0u32; 4];
        assert_eq!(drain_into(&mut q, &mut more), 1);
        assert_eq!(more[0], 3);
        assert_eq!(drain_into(&mut q, &mut more), 0);
    }

    #[test]
    fn an_aborted_batch_fails_each_tag_once() {
        let mut t = Transfer::new();
        t.copies.push(copy(7, 0, 0));
        t.note_image(ImageId(7));
        t.tags.push(OpenTag { tag: 10, image: ImageId(7) });
        t.tags.push(OpenTag { tag: 11, image: ImageId(7) });
        t.abort_open();
        assert!(t.copies.is_empty() && t.images.is_empty() && t.tags.is_empty());
        let mut out = [0u32; 1];
        assert_eq!(drain_into(&mut t.failed, &mut out), 1);
        assert_eq!(out[0], 10);
        assert_eq!(drain_into(&mut t.failed, &mut out), 1);
        assert_eq!(out[0], 11);
        assert_eq!(drain_into(&mut t.failed, &mut out), 0);
    }

    #[test]
    fn images_are_noted_once_and_dropped_with_their_copies() {
        let mut t = Transfer::new();
        for (img, mip) in [(1, 0), (1, 1), (2, 0), (1, 2)] {
            t.copies.push(copy(img, mip, 0));
            t.note_image(ImageId(img));
        }
        assert_eq!(t.images, [ImageId(1), ImageId(2)]);
        assert_eq!(t.last, ImageId(1));
        assert!(t.drop_image(ImageId(1)));
        assert!(!t.drop_image(ImageId(1)));
        assert_eq!(t.images, [ImageId(2)]);
        assert_eq!(t.copies.len(), 1);
        assert_eq!(t.copies[0].image, ImageId(2));
    }

    #[test]
    fn only_a_dropped_images_tags_fail() {
        let mut t = Transfer::new();
        t.tags.push(OpenTag { tag: 1, image: ImageId(4) });
        t.tags.push(OpenTag { tag: 2, image: ImageId(5) });
        t.tags.push(OpenTag { tag: 3, image: ImageId(4) });
        t.fail_tags_of(ImageId(4));
        assert_eq!(t.failed.iter().copied().collect::<Vec<_>>(), [1, 3]);
        assert_eq!(t.tags.len(), 1);
        assert_eq!(t.tags[0].tag, 2);
    }

    #[test]
    fn batches_finish_in_stamp_order_and_are_reused() {
        let mut t = Transfer::new();
        t.flying.push_back(batch(3, &[1], &[30]));
        t.flying.push_back(batch(5, &[1, 2], &[50]));
        assert_eq!(t.newest_hold(ImageId(1)), 5);
        assert_eq!(t.newest_hold(ImageId(2)), 5);
        assert_eq!(t.newest_hold(ImageId(9)), 0);
        let b = t.take_finished(4).expect("stamp 3 passed");
        assert_eq!(b.stamp, 3);
        assert!(t.take_finished(4).is_none());
        t.recycle(b);
        assert_eq!(t.spare.len(), 1);
        assert!(t.spare[0].images.is_empty() && t.spare[0].tags.is_empty());
        assert_eq!(t.newest_hold(ImageId(1)), 5);
    }

    #[test]
    fn a_remade_image_leaves_every_submitted_batch_but_its_tags_stay() {
        let mut t = Transfer::new();
        t.flying.push_back(batch(3, &[1, 2], &[30]));
        t.flying.push_back(batch(5, &[2, 1, 4], &[50]));
        t.forget_flying(ImageId(1));
        assert_eq!(t.newest_hold(ImageId(1)), 0);
        assert_eq!(t.flying[0].images, [ImageId(2)]);
        assert_eq!(t.flying[1].images, [ImageId(2), ImageId(4)]);
        assert_eq!((t.flying[0].tags.as_slice(), t.flying[1].tags.as_slice()), (&[30u32][..], &[50u32][..]));
        t.forget_flying(ImageId(9));
        assert_eq!(t.newest_hold(ImageId(2)), 5);
    }

    #[test]
    fn a_lost_device_fails_every_submitted_tag() {
        let mut t = Transfer::new();
        t.flying.push_back(batch(3, &[1], &[30, 31]));
        t.flying.push_back(batch(5, &[2], &[50]));
        t.fail_flying();
        assert!(t.flying.is_empty());
        assert_eq!(t.spare.len(), 2);
        assert_eq!(t.failed.iter().copied().collect::<Vec<_>>(), [30, 31, 50]);
    }

    #[test]
    fn levels_are_checked_by_mip_layer_and_size() {
        let d = desc(ImageKind::Tex2D, 4, 4, 1, 3, 1);
        assert_eq!(check_level(&d, 0, 0, 64), Ok(()));
        assert_eq!(check_level(&d, 1, 0, 16), Ok(()));
        assert_eq!(check_level(&d, 2, 0, 4), Ok(()));
        assert_eq!(check_level(&d, 0, 0, 63), Err(LevelFault::Mip { holds: 64 }));
        assert_eq!(check_level(&d, 3, 0, 4), Err(LevelFault::Mip { holds: 4 }));
        assert_eq!(check_level(&d, -1, 0, 64), Err(LevelFault::Mip { holds: 64 }));
        assert_eq!(check_level(&d, 0, 1, 64), Err(LevelFault::Layer { layers: 1 }));
        assert_eq!(check_level(&d, 0, -1, 64), Err(LevelFault::Layer { layers: 1 }));
        let cube = desc(ImageKind::Cube, 4, 4, 1, 1, 1);
        assert_eq!(check_level(&cube, 0, 5, 64), Ok(()));
        assert_eq!(check_level(&cube, 0, 6, 64), Err(LevelFault::Layer { layers: 6 }));
        let vol = desc(ImageKind::Tex3D, 4, 4, 4, 2, 1);
        assert_eq!(check_level(&vol, 0, 0, 256), Ok(()));
        assert_eq!(check_level(&vol, 1, 0, 32), Ok(()));
        assert_eq!(check_level(&vol, 0, 1, 256), Err(LevelFault::Layer { layers: 1 }));
        assert_eq!(check_level(&desc(ImageKind::Tex2D, 70_000, 4, 1, 1, 1), 0, 0, 4), Err(LevelFault::Size));
        assert_eq!(check_level(&desc(ImageKind::Tex2D, 4, 4, 1, 0, 1), 0, 0, 64), Err(LevelFault::Mip { holds: 64 }));
    }

    #[test]
    fn a_region_covers_one_whole_level() {
        let arr = desc(ImageKind::Tex2DArray, 8, 4, 1, 4, 3);
        let r = copy_region(&AsyncCopy { src_offset: 48, ..copy(1, 1, 2) }, &arr);
        assert_eq!(r.buffer_offset, 48);
        assert_eq!((r.buffer_row_length, r.buffer_image_height), (0, 0));
        assert_eq!((r.image_extent.width, r.image_extent.height, r.image_extent.depth), (4, 2, 1));
        assert_eq!((r.image_subresource.mip_level, r.image_subresource.base_array_layer), (1, 2));
        assert_eq!(r.image_subresource.layer_count, 1);
        assert_eq!(r.image_subresource.aspect_mask, vk::ImageAspectFlags::COLOR);
        let vol = desc(ImageKind::Tex3D, 8, 8, 8, 4, 1);
        let r = copy_region(&copy(1, 2, 0), &vol);
        assert_eq!((r.image_extent.width, r.image_extent.height, r.image_extent.depth), (2, 2, 2));
        assert_eq!(r.image_subresource.base_array_layer, 0);
        let r = copy_region(&copy(1, 3, 0), &arr);
        assert_eq!((r.image_extent.width, r.image_extent.height), (1, 1));
    }
}
