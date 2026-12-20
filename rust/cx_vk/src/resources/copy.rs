//! The staging ring (invariant 7): host-visible blocks uploads are copied through ahead of a submit, each
//! block owned by the submit that reads it until its stamp passes. Over `cx_core`'s verified staging model,
//! which places every cut in the one filling block past what was already cut.

use alloc::vec::Vec;
use ash::vk;
use core::fmt::Write as _;

use cx_core::graphics::vk::backend::UPLOAD_ALIGN;
use cx_core::graphics::vk::staging::{
    new_staging_model, StagingModel, NO_BLOCK, STAGING_BLOCK_BYTES, STAGING_BUDGET_BYTES, STAGING_TRIM_PER_SUBMIT,
};
use cx_host::runtime::log::{global_always, global_info};

use crate::backend::{Backend, Shared};
use crate::device::sync::{self, GraphicsSubmit, Lane};
use crate::device::timing;
use crate::error::{LineBuf, Outcome, Refusal, TextOut};
use crate::execute::{barriers, update};
use crate::resources::{buffers, images, memory, readback};
use crate::toolchain::vma::{self, Allocation, MemoryUse};
use crate::types::{BufferDescFfi, BufferId, BufferUse, Format, ImageDescFfi, ImageId, ImageKind, ImageUse, MemoryKind};

/// One staging block.
pub struct StagingBlock {
    pub(crate) buffer: vk::Buffer,
    pub(crate) alloc: Allocation,
    pub(crate) mapped: *mut u8,
    pub(crate) bytes: u64,
}

/// A range handed out by [`StagingRing::alloc`].
#[derive(Clone, Copy, Debug)]
pub struct StagingSlice {
    pub buffer: vk::Buffer,
    pub offset: u64,
    pub mapped: *mut u8,
    pub len: u64,
}

/// The ring: the verified model and, index for index, the Vulkan block behind each model block.
pub struct StagingRing {
    pub(crate) model: StagingModel,
    pub(crate) blocks: Vec<StagingBlock>,
    /// Seals so far: the clock the idle trim measures a spare block's rest against.
    pub(crate) now: i64,
    /// The transfer lane's ring: its blocks stage copies only, never a draw's indirect commands.
    pub(crate) transfer: bool,
    /// The floor block was refused once: not asked for again (each refusal logs).
    pub(crate) no_floor: bool,
    /// The ring went past its budget once ([`Self::alloc_past_budget`]): said, and not said again.
    pub(crate) said_past_budget: bool,
}

impl StagingRing {
    /// Empty.
    pub const fn new() -> Self {
        Self {
            model: new_staging_model(STAGING_BUDGET_BYTES),
            blocks: Vec::new(),
            now: 0,
            transfer: false,
            no_floor: false,
            said_past_budget: false,
        }
    }

    /// Empty, for the transfer lane, whose blocks are sealed with transfer stamps.
    pub const fn for_transfer() -> Self {
        let mut r = Self::new();
        r.transfer = true;
        r
    }

    /// `len` bytes at `align` (a power of two), cut from the filling block, else from the newest spare block that
    /// holds them, else from a new block inside the budget; `None` when none of those has room. A cut never
    /// overlaps a range a sealed (possibly in-flight) block holds.
    pub fn alloc(&mut self, sh: &Shared, len: u64, align: u64) -> Option<StagingSlice> {
        if len == 0 || !align.is_power_of_two() {
            return None;
        }
        // the model hands out UPLOAD_ALIGN-aligned offsets; a wider alignment pads the cut
        let pad = align.saturating_sub(UPLOAD_ALIGN);
        let want = len.checked_add(pad)?;
        let at = match self.model.place(want) {
            Some(at) => at,
            None => {
                self.open_for(sh, want)?;
                self.model.place(want)?
            }
        };
        let offset = at.checked_add(align - 1)? & !(align - 1);
        let blk = self.blocks.get(self.model.current)?;
        if offset.checked_add(len)? > blk.bytes || blk.mapped.is_null() {
            return None;
        }
        // SAFETY: `offset + len <= bytes`, the block's persistently mapped size, so the pointer stays inside it.
        let mapped = unsafe { blk.mapped.add(offset as usize) };
        Some(StagingSlice { buffer: blk.buffer, offset, mapped, len })
    }

    /// [`Self::alloc`] with the budget raised by the one block the cut needs, for a cut that found no room
    /// under it and has nothing to wait out. [`Self::trim`] takes the ring back under its budget. `None` when
    /// the device refuses the block.
    pub(crate) fn alloc_past_budget(&mut self, sh: &Shared, len: u64, align: u64) -> Option<StagingSlice> {
        let want = len.checked_add(align.saturating_sub(UPLOAD_ALIGN))?;
        let raised = self.model.held.checked_add(want.max(STAGING_BLOCK_BYTES))?;
        self.model.set_budget(raised);
        let s = self.alloc(sh, len, align);
        if s.is_none() {
            self.model.set_budget(STAGING_BUDGET_BYTES);
        }
        s
    }

    /// A ring [`Self::alloc_past_budget`] took past its budget gives up spares, oldest first, until it is back
    /// under, and the budget returns. Blocks a submit still reads keep it over until they come back.
    fn settle_budget(&mut self, sh: &Shared) {
        if self.model.budget <= STAGING_BUDGET_BYTES {
            return;
        }
        while self.model.held > STAGING_BUDGET_BYTES {
            let Some(i) = self.model.oldest_spare() else {
                break;
            };
            if !self.drop_block(sh, i) {
                break;
            }
        }
        self.model.set_budget(STAGING_BUDGET_BYTES);
    }

    /// Makes a block with room for `want` the filling one: the newest spare that holds it, else a new one.
    fn open_for(&mut self, sh: &Shared, want: u64) -> Option<()> {
        if let Some(i) = self.model.newest_spare_fitting(want) {
            return self.model.open(i).then_some(());
        }
        let size = want.max(STAGING_BLOCK_BYTES);
        if size > self.model.budget - self.model.held {
            return None;
        }
        let blk = make_block(sh, size, self.transfer)?;
        // the model appends at its end, as `blocks` does, so the two stay index for index
        if self.model.add_block(size).is_none() {
            sh.gpu.vma.destroy_buffer(blk.buffer, blk.alloc);
            return None;
        }
        self.blocks.push(blk);
        Some(())
    }

    /// Ties every filling block to the submit signalling `stamp` (graphics lane).
    pub fn seal(&mut self, stamp: u64) {
        self.model.seal(stamp);
        self.now = self.now.saturating_add(1);
    }

    /// Hands blocks whose stamp `<= completed` back as spares.
    pub fn release(&mut self, completed: u64) {
        let _ = self.model.release(completed, self.now);
    }

    /// The submit the filling blocks were cut for was refused. They stay filling, not spare: the uploads
    /// queued into them stay pending and flush into the next submit, which seals them: turned back
    /// into spares, the next cut would overwrite bytes a pending copy still reads.
    pub fn unwind(&mut self) {}

    /// (held, in flight) bytes: every block, and the sealed ones.
    pub fn bytes(&self) -> (u64, u64) {
        (self.model.held, self.model.in_flight)
    }

    /// Frees spare blocks idle for a while, at most [`STAGING_TRIM_PER_SUBMIT`] a call so a burst of unmaps
    /// cannot hitch one frame. With `floor` the ring's last block of the standard size stays. A ring past its
    /// budget is taken back under it first.
    pub(crate) fn trim(&mut self, sh: &Shared, floor: bool) {
        self.settle_budget(sh);
        for _ in 0..STAGING_TRIM_PER_SUBMIT {
            let Some(i) = self.idle_victim(floor) else {
                return;
            };
            self.drop_block(sh, i);
        }
    }

    /// The first idle spare block [`Self::trim`] may free.
    fn idle_victim(&self, floor: bool) -> Option<usize> {
        if !floor || self.standard_blocks() != 1 {
            return self.model.idle_spare(self.now);
        }
        self.model.idle_spare_except(self.now, STAGING_BLOCK_BYTES)
    }

    /// Blocks of the standard size, in any state.
    pub(crate) fn standard_blocks(&self) -> usize {
        self.model.count_sized(STAGING_BLOCK_BYTES)
    }

    /// Makes the floor block when the ring holds no block of the standard size, nothing is filling and the budget
    /// has room. A refusal (logged) is not asked again.
    fn add_floor(&mut self, sh: &Shared) {
        if self.no_floor || self.model.current != NO_BLOCK || self.standard_blocks() != 0 {
            return;
        }
        if STAGING_BLOCK_BYTES > self.model.budget.saturating_sub(self.model.held) {
            return;
        }
        let Some(blk) = make_block(sh, STAGING_BLOCK_BYTES, self.transfer) else {
            self.no_floor = true;
            return;
        };
        if self.model.add_block(STAGING_BLOCK_BYTES).is_none() {
            sh.gpu.vma.destroy_buffer(blk.buffer, blk.alloc);
            return;
        }
        self.blocks.push(blk);
    }

    /// Frees spare block `i` now (a spare is read by no submit).
    pub(crate) fn drop_block(&mut self, sh: &Shared, i: usize) -> bool {
        if self.model.remove(i).is_none() || i >= self.blocks.len() {
            return false;
        }
        let blk = self.blocks.remove(i);
        sh.gpu.vma.destroy_buffer(blk.buffer, blk.alloc);
        true
    }

    /// Frees every block. Precondition: the device is idle (close).
    pub(crate) fn destroy_all(&mut self, sh: &Shared) {
        for blk in self.blocks.drain(..) {
            sh.gpu.vma.destroy_buffer(blk.buffer, blk.alloc);
        }
        self.model.clear();
    }
}

impl Default for StagingRing {
    fn default() -> Self {
        Self::new()
    }
}

/// A host-visible, host-coherent, persistently mapped block of `size` bytes every queue may copy from: the
/// transfer queue reads the graphics ring too, for the first fills (`transfer::ship`). Coherence is required,
/// not branched on, so the plain copy into the mapping is the write.
fn make_block(sh: &Shared, size: u64, transfer: bool) -> Option<StagingBlock> {
    let fams = memory::families(sh, true);
    // The graphics ring also stages multi-draw commands the execute slice draws from directly.
    let usage = if transfer {
        vk::BufferUsageFlags::TRANSFER_SRC
    } else {
        vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::INDIRECT_BUFFER
    };
    let mut bci = vk::BufferCreateInfo::default().size(size).usage(usage);
    bci = if fams.len() > 1 {
        bci.sharing_mode(vk::SharingMode::CONCURRENT).queue_family_indices(&fams)
    } else {
        bci.sharing_mode(vk::SharingMode::EXCLUSIVE)
    };
    let mem = MemoryUse {
        required: vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        flags: vma::ALLOC_MAPPED | vma::ALLOC_HOST_SEQUENTIAL_WRITE,
        priority: memory::LOW_PRIORITY,
        ..MemoryUse::default()
    };
    match sh.gpu.vma.create_buffer(&bci, &mem) {
        Ok((buffer, alloc, info)) if !info.mapped.is_null() => {
            sh.gpu.vma.set_name(alloc, c"upload staging");
            Some(StagingBlock { buffer, alloc, mapped: info.mapped, bytes: size })
        }
        Ok((buffer, alloc, _)) => {
            sh.gpu.vma.destroy_buffer(buffer, alloc);
            refused(size, vk::Result::ERROR_MEMORY_MAP_FAILED);
            None
        }
        Err(r) => {
            refused(size, r);
            None
        }
    }
}

fn refused(size: u64, r: vk::Result) {
    let mut l = LineBuf::new();
    let _ = write!(l, "VkBackend: REFUSED upload staging: VMA refused {} MiB ({r:?})", size >> 20);
    global_always(l.as_str());
}

/// Hands back every block the graphics lane has finished with and trims idle spares. Each frame's end runs
/// it (through [`crate::resources::alias::end_frame`]), as does a stage that found no room.
pub(crate) fn settle(sh: &Shared, b: &mut Backend) {
    let done = sync::refresh_lane(sh, b, Lane::Graphics);
    b.res.staging.release(done);
    let floor = b.res.transfer.ring.standard_blocks() == 0;
    b.res.staging.trim(sh, floor);
}

/// The graphics submit signalling `stamp` reached the queue: the blocks it read are sealed
/// to it, the blocks of submits the lane was last seen past return as spares, one idle spare is freed, and the
/// floor block is made if the rings hold none. Runs on every graphics submit, frame or not, so a run of submits
/// with no frame end between them cannot fill the budget with blocks nothing reads any more.
pub(crate) fn sealed(sh: &Shared, b: &mut Backend, stamp: u64) {
    b.res.staging.seal(stamp);
    let done = b.dev.sync.completed[Lane::Graphics.index()];
    b.res.staging.release(done);
    let floor = b.res.transfer.ring.standard_blocks() == 0;
    b.res.staging.trim(sh, floor);
    if floor {
        b.res.staging.add_floor(sh);
    }
}

/// Copies `bytes` into staging for an upload the next submit carries. With no block free it
/// first takes back finished ones, then sends the uploads queued so far in a submit of their own and waits
/// the oldest sealed block that fits out, then gives up spares too small to make room for a larger one.
pub(crate) fn stage(sh: &Shared, b: &mut Backend, bytes: &[u8]) -> Outcome<StagingSlice> {
    let s = reserve(sh, b, bytes.len() as u64, UPLOAD_ALIGN)?;
    // SAFETY: `s.mapped` points at `s.len == bytes.len()` bytes of a mapped, host-coherent block no submit reads
    // (the block is filling); the source is host memory, so the two never overlap.
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), s.mapped, bytes.len()) };
    Ok(s)
}

/// `len` bytes of staging at `align` (a power of two) for the next graphics submit, or the one being recorded:
/// what [`stage`] does short of the copy. A recording cannot send the queued uploads ahead of itself, so it
/// only waits earlier submits out, and when that makes no room the budget gives way for it: a refusal there
/// refuses the command, and one refused command drops the whole list -- a frame, with every write it carried
/// that the caller makes once and never again. Refusals are logged here.
pub(crate) fn reserve(sh: &Shared, b: &mut Backend, len: u64, align: u64) -> Outcome<StagingSlice> {
    if len == 0 || !align.is_power_of_two() {
        return Err(b.faults.note(Refusal::BadArg, format_args!("upload staging: {len} bytes at alignment {align}")));
    }
    if let Some(s) = b.res.staging.alloc(sh, len, align) {
        return Ok(s);
    }
    settle(sh, b);
    if let Some(s) = b.res.staging.alloc(sh, len, align) {
        return Ok(s);
    }
    // the uploads so far go out now, so the blocks they fill turn sealed and can be waited out
    if b.exec.update.pending() && !b.exec.record.recording {
        one_shot(sh, b, "upload staging", |_, _, _| true)?;
    }
    for _ in 0..=b.res.staging.blocks.len() {
        if let Some(s) = b.res.staging.alloc(sh, len, align) {
            return Ok(s);
        }
        let Some((_, stamp)) = b.res.staging.model.oldest_sealed_fitting(len) else {
            break;
        };
        if let Err(e) = sync::wait_lane(sh, b, Lane::Graphics, stamp) {
            return Err(b.faults.note(e, format_args!("upload staging: waiting out a staging block's submit returned {e:?}")));
        }
        // The wait was on the semaphore itself, so the submit is over whatever the lane's reading says: inside a
        // frame's recording that reading is held at the frame's start, for what the frame destroyed, and a block
        // released against it would never come back. Only its own submit read the block.
        b.res.staging.release(stamp);
        settle(sh, b);
    }
    while let Some(i) = b.res.staging.model.oldest_spare() {
        if !b.res.staging.drop_block(sh, i) {
            break;
        }
        if let Some(s) = b.res.staging.alloc(sh, len, align) {
            return Ok(s);
        }
    }
    // Every block left is filling for the list being recorded (the uploads queued ahead of it, flushed at its
    // head, can fill the budget on their own), so no wait and no spare makes room.
    if b.exec.record.recording {
        if let Some(s) = b.res.staging.alloc_past_budget(sh, len, align) {
            said_past_budget(&mut b.res.staging);
            return Ok(s);
        }
    }
    let budget = b.res.staging.model.budget;
    Err(b.faults.note(
        Refusal::NoRoom,
        format_args!("upload staging: no block for {} MiB inside the {} MiB budget", len >> 20, budget >> 20),
    ))
}

/// Says, once a session, that the ring went past its budget for a list being recorded.
fn said_past_budget(ring: &mut StagingRing) {
    if ring.said_past_budget {
        return;
    }
    ring.said_past_budget = true;
    let mut l = LineBuf::new();
    let _ = write!(
        l,
        "VkBackend: upload staging holds {} MiB, past its {} MiB budget -- the list being recorded found every block \
         filling for its own submit, so the budget gave way instead of refusing the list (logged once; the ring comes \
         back under as its blocks are freed)",
        ring.model.held >> 20,
        STAGING_BUDGET_BYTES >> 20,
    );
    global_always(l.as_str());
}

/// Records and submits one graphics list outside the frame: the queued uploads, then `record` (which returns
/// false, having logged why, to abandon it). On success the barriers and uploads commit and the staging it
/// read is sealed to its stamp, returned; on failure the layouts it moved are undone and the uploads stay
/// queued for the next submit. A list held
/// for the present goes first so the two land in recording order.
pub(crate) fn one_shot<F>(sh: &Shared, b: &mut Backend, name: &str, record: F) -> Outcome<u64>
where
    F: FnOnce(&Shared, &mut Backend, vk::CommandBuffer) -> bool,
{
    if b.exec.record.recording {
        return Err(b.faults.note(Refusal::Reentered, format_args!("{name}: a list is being recorded")));
    }
    crate::execute::record::submit_held(sh, b, None)?;
    let (slot, sc) = sync::take_slot(sh, b, Lane::Graphics)?;
    let dev = &sh.gpu.device;
    // SAFETY: take_slot hands out a slot whose last submit has finished, so nothing in its pool is pending.
    if let Err(r) = unsafe { dev.reset_command_pool(sc.pool, vk::CommandPoolResetFlags::empty()) } {
        return Err(b.faults.note(Refusal::Driver, format_args!("{name}: vkResetCommandPool returned {r:?}")));
    }
    let bi = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    // SAFETY: the buffer was just reset with its pool; `bi` lives across the call.
    if let Err(r) = unsafe { dev.begin_command_buffer(sc.cmd, &bi) } {
        return Err(b.faults.note(Refusal::Driver, format_args!("{name}: vkBeginCommandBuffer returned {r:?}")));
    }
    let _ = sync::begin_recording(b, Lane::Graphics, false);
    barriers::begin(sh, b, false, false);
    barriers::resync(sh, b, sc.cmd);
    timing::time_begin(sh, b, slot, sc.cmd);
    update::flush(sh, b, sc.cmd);
    let ok = record(sh, b, sc.cmd);
    barriers::flush(sh, b, sc.cmd);
    timing::time_end(sh, b, slot, sc.cmd, ok);
    // SAFETY: `sc.cmd` is recording, outside any render pass.
    let ended = unsafe { dev.end_command_buffer(sc.cmd) };
    let sent = if !ok {
        Err(Refusal::BadArg)
    } else if let Err(r) = ended {
        Err(b.faults.note(Refusal::Driver, format_args!("{name}: vkEndCommandBuffer returned {r:?}")))
    } else {
        sync::submit_graphics(sh, b, &GraphicsSubmit::plain(sc.cmd, Some(slot), name))
    };
    match sent {
        Ok(stamp) => {
            barriers::commit(b);
            update::commit(b);
            sealed(sh, b, stamp);
            sync::note_mid_frame_submit(b, name);
        }
        Err(_) => {
            timing::submit_failed(b, slot);
            barriers::undo(b);
            update::unwind(b);
            b.res.staging.unwind();
        }
    }
    sync::end_recording(b);
    sent
}

// ---- the copy self-check ----

const CHECK: &str = "VkBackend.CopyDeviceCheck";
const N: i32 = 4;
const HALF: i32 = N / 2;
const TEXELS: usize = (N * N) as usize;

struct Checker<'a, 'b> {
    ok: bool,
    out: &'a mut TextOut<'b>,
}

impl Checker<'_, '_> {
    fn expect(&mut self, cond: bool, what: core::fmt::Arguments<'_>) {
        if cond {
            return;
        }
        let mut l = LineBuf::new();
        let _ = write!(l, "{CHECK} FAIL: {what}");
        global_info(l.as_str());
        if self.ok {
            let _ = self.out.write_fmt(what);
        }
        self.ok = false;
    }
}

/// The copy self-check: an image copy, a stretching blit and a converting blit
/// round-trip on this device. Each image is read back by a copy into a host buffer. Writes the first failure to `out`; true when every
/// check passed. Game thread.
pub(crate) fn device_check(sh: &Shared, b: &mut Backend, out: &mut TextOut<'_>) -> Outcome<bool> {
    let mut c = Checker { ok: true, out };
    let use_ = ImageUse::SAMPLED | ImageUse::COPY_SRC | ImageUse::COPY_DST;
    let src = fixture(sh, b, Format::R32F, use_, "copy check source");
    let dst = fixture(sh, b, Format::R32F, use_, "copy check destination");
    let big = fixture(sh, b, Format::R32F, use_, "copy check blit target");
    let desc = BufferDescFfi {
        bytes: (TEXELS * 4) as i64,
        usage: BufferUse::COPY_DST.bits(),
        memory: MemoryKind::Readback as u8,
        _pad: [0; 6],
    };
    let out_buf = buffers::create(sh, b, &desc, "copy check read-back", false).unwrap_or(BufferId::NULL);
    let made = !src.is_null() && !dst.is_null() && !big.is_null() && !out_buf.is_null();
    c.expect(made, format_args!("the fixture's three images and read-back buffer exist"));
    if made {
        let mut ramp = [0u8; TEXELS * 4];
        for i in 0..TEXELS {
            ramp[i * 4..i * 4 + 4].copy_from_slice(&((i + 1) as f32).to_le_bytes());
        }
        let up = images::upload(sh, b, src, 0, 0, &ramp).is_ok() && images::upload(sh, b, dst, 0, 0, &[0u8; TEXELS * 4]).is_ok();
        c.expect(up, format_args!("the 4x4 ramp uploads into the source and the destination is zeroed"));

        // the source's bottom-right 2x2 -- 11, 12 over 15, 16 -- into the destination's top-left
        let mut got = [0f32; TEXELS];
        let ran = run(sh, b, "vk copy check", out_buf, &mut got, |sh, b, cmd| {
            copy_image(sh, b, cmd, src, [HALF, HALF], dst, HALF) && read_into(sh, b, cmd, dst, out_buf)
        });
        c.expect(ran, format_args!("the copy submits and the destination reads back"));
        let n = N as usize;
        let h = HALF as usize;
        c.expect(
            got[0] == 11.0 && got[1] == 12.0 && got[n] == 15.0 && got[n + 1] == 16.0,
            format_args!("the copied 2x2 lands as 11, 12 over 15, 16 (got {}, {}, {}, {})", got[0], got[1], got[n], got[n + 1]),
        );
        c.expect(
            got[h] == 0.0 && got[n * h] == 0.0,
            format_args!("...and nothing outside the block is touched (got {}, {})", got[h], got[n * h]),
        );

        // the source's top-left 2x2 stretched over the whole 4x4: each destination centre sits at a quarter or
        // three quarters of a source texel, so NEAREST doubles every one
        let mut grown = [0f32; TEXELS];
        let ran = run(sh, b, "vk copy check", out_buf, &mut grown, |sh, b, cmd| {
            blit(sh, b, cmd, src, [0, 0, HALF, HALF], big, [0, 0, N, N]) && read_into(sh, b, cmd, big, out_buf)
        });
        c.expect(ran, format_args!("the blit submits and its target reads back"));
        c.expect(
            grown[0] == 1.0 && grown[1] == 1.0 && grown[2] == 2.0 && grown[3] == 2.0,
            format_args!("the 1:2 blit's first row is 1, 1, 2, 2 (got {}, {}, {}, {})", grown[0], grown[1], grown[2], grown[3]),
        );
        c.expect(
            grown[n] == 1.0 && grown[n * 2] == 5.0 && grown[n * 3 + 3] == 6.0,
            format_args!(
                "...its second row repeats the first, and its lower half doubles 5 and 6 (got {}, {}, {})",
                grown[n],
                grown[n * 2],
                grown[n * 3 + 3]
            ),
        );
        packed_blit_check(sh, b, &mut c, out_buf);
        retry_check(sh, b, &mut c);
    }
    for id in [src, dst, big] {
        if !id.is_null() {
            let _ = images::destroy(sh, b, id);
        }
    }
    if !out_buf.is_null() {
        let _ = buffers::destroy(sh, b, out_buf);
    }
    let ok = c.ok;
    global_info(if ok { "VkBackend.CopyDeviceCheck: passed" } else { "VkBackend.CopyDeviceCheck: FAILED -- see above" });
    Ok(ok)
}

/// A list whose recording is refused for a reason that can pass is recorded again and reaches the queue; one
/// refused for a reason that cannot is not tried twice. Oracle: the submit's own answer and the retry count.
fn retry_check(sh: &Shared, b: &mut Backend, c: &mut Checker<'_, '_>) {
    use crate::execute::record;
    use crate::types::SubmitFlags;
    // no commands: a list is its commands up to the end of its bytes
    let none: [u64; 0] = [];
    let list: &[u8] = bytemuck::cast_slice(&none);
    let before = b.exec.record.retried;
    b.exec.record.refuse_once = Some(Refusal::NoRoom);
    let sent = record::submit(sh, b, list, "vk retry check", &[], SubmitFlags::empty());
    let after = b.exec.record.retried;
    c.expect(
        sent.is_ok() && after == before.saturating_add(1),
        format_args!("a list refused once for want of room is recorded again and sent (answer {sent:?}, {} retried)", after - before),
    );
    if let Ok(stamp) = sent {
        let _ = sync::wait_lane(sh, b, Lane::Graphics, stamp);
    }
    b.exec.record.refuse_once = Some(Refusal::BadArg);
    let sent = record::submit(sh, b, list, "vk retry check", &[], SubmitFlags::empty());
    c.expect(
        sent == Err(Refusal::BadArg) && b.exec.record.retried == after,
        format_args!("a list refused for a bad argument is not tried twice (answer {sent:?}, {} retried)", b.exec.record.retried - after),
    );
    b.exec.record.refuse_once = None;
}

/// The converting blit: RGBA16F into R11G11B10F, every red read back as its 1..16 ramp.
fn packed_blit_check(sh: &Shared, b: &mut Backend, c: &mut Checker<'_, '_>, out_buf: BufferId) {
    const GREEN: f32 = 100.0;
    const BLUE: f32 = 200.0;
    let packed_use = ImageUse::SAMPLED | ImageUse::COPY_SRC | ImageUse::COPY_DST;
    let mut why_buf = [0u8; 256];
    let missing = {
        let mut why = TextOut::new(&mut why_buf);
        // the target is read back by a copy, never blitted from: only the blit into it is what the check needs
        images::format_missing(sh, Format::R11G11B10F, packed_use, vk::FormatFeatureFlags::BLIT_SRC, &mut why).then(|| why.total())
    };
    if let Some(total) = missing {
        let n = total.min(why_buf.len());
        let text = match core::str::from_utf8(&why_buf[..n]) {
            Ok(t) => t,
            // cut inside a character: keep the whole ones
            Err(e) => core::str::from_utf8(&why_buf[..e.valid_up_to()]).unwrap_or(""),
        };
        let mut l = LineBuf::new();
        let _ = write!(l, "{CHECK}: no converting blit to check -- {text}, so no target takes it");
        global_info(l.as_str());
        return;
    }
    let wide = fixture(sh, b, Format::Rgba16F, ImageUse::SAMPLED | ImageUse::COPY_SRC | ImageUse::COPY_DST, "copy check half source");
    let packed = fixture(sh, b, Format::R11G11B10F, packed_use, "copy check packed target");
    let mut texels = [0u8; TEXELS * 8];
    for i in 0..TEXELS {
        let px = [half_bits((i + 1) as f32), half_bits(GREEN + i as f32), half_bits(BLUE), half_bits(1.0)];
        for (k, v) in px.iter().enumerate() {
            texels[i * 8 + k * 2..i * 8 + k * 2 + 2].copy_from_slice(&v.to_le_bytes());
        }
    }
    let made = !wide.is_null() && !packed.is_null() && images::upload(sh, b, wide, 0, 0, &texels).is_ok();
    c.expect(made, format_args!("the converting blit's half-float source and packed target exist and the ramp uploads"));
    if made {
        let mut words = [0f32; TEXELS];
        let ran = run(sh, b, "vk packed blit check", out_buf, &mut words, |sh, b, cmd| {
            blit(sh, b, cmd, wide, [0, 0, N, N], packed, [0, 0, N, N]) && read_into(sh, b, cmd, packed, out_buf)
        });
        c.expect(ran, format_args!("the converting blit submits and the packed target reads back"));
        let mut bad = None;
        for (i, w) in words.iter().enumerate() {
            if packed_red(w.to_bits()) != (i + 1) as f32 {
                bad = Some((i, packed_red(w.to_bits())));
                break;
            }
        }
        let (bi, bv) = bad.map_or((-1i64, 0.0), |(i, v)| (i as i64, v));
        c.expect(
            bad.is_none(),
            format_args!("every packed red comes back as its 1..16 ramp (texel {bi} came back {bv}, not {}; green was {GREEN} up and blue {BLUE})", bi + 1),
        );
    }
    for id in [wide, packed] {
        if !id.is_null() {
            let _ = images::destroy(sh, b, id);
        }
    }
}

fn fixture(sh: &Shared, b: &mut Backend, fmt: Format, usage: ImageUse, label: &str) -> ImageId {
    let desc = ImageDescFfi {
        kind: ImageKind::Tex2D as u8,
        fmt: fmt as u8,
        usage: usage.bits(),
        w: N,
        h: N,
        d: 1,
        mips: 1,
        layers: 1,
        samples: 1,
    };
    images::create(sh, b, &desc, label, "", false).unwrap_or(ImageId::NULL)
}

/// Submits `record`, waits it out, and reads the 16 words it left in `out_buf` into `into`.
fn run<F>(sh: &Shared, b: &mut Backend, name: &str, out_buf: BufferId, into: &mut [f32; TEXELS], record: F) -> bool
where
    F: FnOnce(&Shared, &mut Backend, vk::CommandBuffer) -> bool,
{
    let Ok(stamp) = one_shot(sh, b, name, record) else {
        return false;
    };
    if let Some(buf) = b.res.buffers.get_mut(out_buf.0) {
        buf.last_use = buf.last_use.max(stamp);
    }
    if sync::wait_lane(sh, b, Lane::Graphics, stamp).is_err() {
        return false;
    }
    let mut bytes = [0u8; TEXELS * 4];
    if readback::read_mapped(sh, b, out_buf, 0, &mut bytes).is_err() {
        return false;
    }
    for (i, w) in into.iter_mut().enumerate() {
        *w = f32::from_le_bytes([bytes[i * 4], bytes[i * 4 + 1], bytes[i * 4 + 2], bytes[i * 4 + 3]]);
    }
    true
}

fn raw(b: &Backend, id: ImageId) -> Option<(vk::Image, vk::ImageAspectFlags)> {
    b.res.images.get(id.0).map(|i| (i.image, crate::convert::aspect(Format::from_u8(i.desc.fmt).unwrap_or(Format::Unknown))))
}

fn layers(aspect: vk::ImageAspectFlags) -> vk::ImageSubresourceLayers {
    vk::ImageSubresourceLayers { aspect_mask: aspect, mip_level: 0, base_array_layer: 0, layer_count: 1 }
}

/// `HALF`x`HALF` texels of `src` at `from` into the top-left of `dst`.
fn copy_image(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, src: ImageId, from: [i32; 2], dst: ImageId, wh: i32) -> bool {
    if !barriers::transition(b, src, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, false)
        || !barriers::transition(b, dst, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true)
    {
        return false;
    }
    barriers::flush(sh, b, cmd);
    let (Some((s, sa)), Some((d, da))) = (raw(b, src), raw(b, dst)) else {
        return false;
    };
    let region = [vk::ImageCopy {
        src_subresource: layers(sa),
        src_offset: vk::Offset3D { x: from[0], y: from[1], z: 0 },
        dst_subresource: layers(da),
        dst_offset: vk::Offset3D::default(),
        extent: vk::Extent3D { width: wh as u32, height: wh as u32, depth: 1 },
    }];
    // SAFETY: `cmd` records outside a render pass; both images are live and in the layouts just flushed; the
    // region lies inside both.
    unsafe {
        sh.gpu.device.cmd_copy_image(
            cmd,
            s,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            d,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &region,
        )
    };
    barriers::mark_written(b, dst);
    true
}

/// A NEAREST blit of rectangle `from` (x, y, w, h) of `src` onto `to` of `dst`.
fn blit(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, src: ImageId, from: [i32; 4], dst: ImageId, to: [i32; 4]) -> bool {
    if !barriers::transition(b, src, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, false)
        || !barriers::transition(b, dst, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true)
    {
        return false;
    }
    barriers::flush(sh, b, cmd);
    let (Some((s, sa)), Some((d, da))) = (raw(b, src), raw(b, dst)) else {
        return false;
    };
    let region = [vk::ImageBlit {
        src_subresource: layers(sa),
        src_offsets: [vk::Offset3D { x: from[0], y: from[1], z: 0 }, vk::Offset3D { x: from[0] + from[2], y: from[1] + from[3], z: 1 }],
        dst_subresource: layers(da),
        dst_offsets: [vk::Offset3D { x: to[0], y: to[1], z: 0 }, vk::Offset3D { x: to[0] + to[2], y: to[1] + to[3], z: 1 }],
    }];
    // SAFETY: as `copy_image`; both formats support blits (the fixtures are float colour formats, the packed one
    // checked by `format_missing`).
    unsafe {
        sh.gpu.device.cmd_blit_image(
            cmd,
            s,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            d,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &region,
            vk::Filter::NEAREST,
        )
    };
    barriers::mark_written(b, dst);
    true
}

/// Copies mip 0 of `img` into `buf` and makes the write visible to the host.
fn read_into(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, img: ImageId, buf: BufferId) -> bool {
    if !barriers::transition(b, img, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, false) {
        return false;
    }
    let _ = barriers::use_buffer_raw(
        b,
        buf,
        vk::PipelineStageFlags2::ALL_TRANSFER.as_raw(),
        vk::AccessFlags2::TRANSFER_WRITE.as_raw(),
    );
    barriers::flush(sh, b, cmd);
    let (Some((i, aspect)), Some(dst)) = (raw(b, img), b.res.buffers.get(buf.0).map(|x| x.buffer)) else {
        return false;
    };
    let region = [vk::BufferImageCopy {
        buffer_offset: 0,
        buffer_row_length: 0,
        buffer_image_height: 0,
        image_subresource: layers(aspect),
        image_offset: vk::Offset3D::default(),
        image_extent: vk::Extent3D { width: N as u32, height: N as u32, depth: 1 },
    }];
    let host = [vk::MemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::HOST)
        .dst_access_mask(vk::AccessFlags2::HOST_READ)];
    let di = vk::DependencyInfo::default().memory_barriers(&host);
    // SAFETY: `cmd` records outside a render pass; the image is in TRANSFER_SRC (flushed above) and the buffer
    // holds the 16 four-byte texels; `region`, `host` and `di` outlive the calls.
    unsafe {
        sh.gpu.device.cmd_copy_image_to_buffer(cmd, i, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, dst, &region);
        sh.gpu.device.cmd_pipeline_barrier2(cmd, &di);
    }
    true
}

/// IEEE half bits of `v`, exact for the small integers the check writes (normal range, mantissa truncated).
fn half_bits(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    if exp == 0 {
        return sign;
    }
    let e = exp - 127 + 15;
    if e <= 0 {
        return sign;
    }
    if e >= 31 {
        return sign | 0x7c00;
    }
    sign | ((e as u16) << 10) | ((bits >> 13) & 0x3ff) as u16
}

/// The red channel of an R11G11B10F texel (bits 0..11: a 5-bit exponent over a 6-bit mantissa, no sign).
fn packed_red(word: u32) -> f32 {
    let m = (word & 0x3f) as f32;
    let e = ((word >> 6) & 0x1f) as i32;
    match e {
        0 => m / 64.0 * pow2(-14),
        31 => f32::INFINITY,
        _ => (1.0 + m / 64.0) * pow2(e - 15),
    }
}

fn pow2(e: i32) -> f32 {
    f32::from_bits(((e + 127).clamp(1, 254) as u32) << 23)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_bits_are_exact_for_the_ramp() {
        assert_eq!(half_bits(1.0), 0x3c00);
        assert_eq!(half_bits(2.0), 0x4000);
        assert_eq!(half_bits(16.0), 0x4c00);
        assert_eq!(half_bits(100.0), 0x5640);
        assert_eq!(half_bits(0.0), 0);
    }

    #[test]
    fn packed_red_decodes_every_ramp_value() {
        for v in 1..=16u32 {
            // encode v as an 11-bit float: exponent and the top 6 mantissa bits
            let f = v as f32;
            let e = (f.to_bits() >> 23) as i32 - 127 + 15;
            let m = (f.to_bits() >> 17) & 0x3f;
            let word = ((e as u32) << 6) | m;
            assert_eq!(packed_red(word), f);
        }
        assert_eq!(packed_red(0), 0.0);
    }

    #[test]
    fn an_empty_ring_holds_nothing() {
        let r = StagingRing::new();
        assert_eq!(r.bytes(), (0, 0));
        assert_eq!(r.model.current, NO_BLOCK);
    }
}
