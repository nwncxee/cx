//! Reading GPU data back.

use ash::vk;
use cx_core::graphics::vk::backend::vk_read_mapped_valid;

use crate::backend::{Backend, Shared};
use crate::device::sync::{self, Lane};
use crate::error::{Outcome, Refusal};
use crate::resources::buffers::Memory;
use crate::resources::retire::Dead;
use crate::resources::{buffers, copy};
use crate::types::BufferId;

/// Readback state.
pub struct Readback {
    pub(crate) reads: u64,
}

impl Readback {
    /// None.
    pub const fn new() -> Self {
        Self { reads: 0 }
    }
}

impl Default for Readback {
    fn default() -> Self {
        Self::new()
    }
}

/// Copies a readback buffer's bytes at `offset` into `dst`, without a wait. The caller reads once the list that
/// wrote them has finished (from its WhenDone work, or after a wait). A later list that names the buffer may
/// already be queued by then -- a ring of slots written one a frame, a pass that rewrites it every bake -- so a
/// submit still in flight on the buffer is no reason to refuse the read.
pub(crate) fn read_mapped(sh: &Shared, b: &mut Backend, id: BufferId, offset: i64, dst: &mut [u8]) -> Outcome<()> {
    let len = i64::try_from(dst.len()).unwrap_or(i64::MAX);
    let Some(alloc) = b
        .res
        .buffers
        .get(id.0)
        .filter(|x| vk_read_mapped_valid(x.desc.memory, offset, len, x.desc.bytes))
        .and_then(|x| match x.memory {
            Memory::Own(a) => Some(a),
            Memory::Pieces(_) => None,
        })
    else {
        return Err(b.faults.note(Refusal::BadArg, format_args!("ReadMapped: stale, short or not a readback buffer")));
    };
    if dst.is_empty() {
        return Ok(());
    }
    // vmaCopyAllocationToMemory invalidates a non-coherent range first, so the GPU's writes are visible
    if sh.gpu.vma.read(alloc, offset as u64, dst) != vk::Result::SUCCESS {
        return Err(b.faults.note(Refusal::Driver, format_args!("ReadMapped: the copy out of the mapped allocation was refused")));
    }
    b.res.readback.reads = b.res.readback.reads.wrapping_add(1);
    Ok(())
}

/// Copies the first `dst.len()` bytes of any buffer out through a host scratch buffer, waiting for the copy.
/// The copy rides a one-shot graphics submit behind the uploads still queued (ahead of them it reads the bytes
/// from before) and a list held for the present.
pub(crate) fn read_back(sh: &Shared, b: &mut Backend, id: BufferId, dst: &mut [u8]) -> Outcome<()> {
    let fits = b.res.buffers.get(id.0).is_some_and(|x| u64::try_from(x.reach()).is_ok_and(|n| dst.len() as u64 <= n));
    if !fits {
        return Err(b.faults.note(Refusal::Stale, format_args!("ReadBack: stale or short buffer")));
    }
    if dst.is_empty() {
        return Ok(());
    }
    let n = dst.len() as u64;
    let (scratch, alloc, _) = match buffers::host_buffer(sh, n.max(4), vk::BufferUsageFlags::TRANSFER_DST) {
        Ok(m) => m,
        Err(_) => return Err(b.faults.note(Refusal::NoRoom, format_args!("ReadBack: VMA refused {n} bytes"))),
    };
    let stamp = copy::one_shot(sh, b, "ReadBack", |sh, b, cmd| {
        // resolved here, after the held list went ahead: that submit may have retired a destroyed buffer
        let Some(src) = b.res.buffers.get(id.0).map(|x| x.buffer) else {
            b.faults.note(Refusal::Stale, format_args!("ReadBack: stale or short buffer"));
            return false;
        };
        record(sh, cmd, src, scratch, n);
        true
    });
    let stamp = match stamp {
        Ok(s) => s,
        Err(e) => {
            // nothing may be in flight, but a refused submit is not proof of that: free it behind the next one
            let at = sync::free_stamp(b);
            b.res.retire.push(Lane::Graphics, at, Dead::Buffer(scratch, alloc));
            return Err(e);
        }
    };
    if let Some(buf) = b.res.buffers.get_mut(id.0) {
        buf.last_use = buf.last_use.max(stamp);
    }
    if let Err(e) = sync::wait_lane(sh, b, Lane::Graphics, stamp) {
        // the scratch frees once the copy's stamp does pass (or at close), never under the GPU
        b.res.retire.push(Lane::Graphics, stamp, Dead::Buffer(scratch, alloc));
        return Err(b.faults.note(e, format_args!("ReadBack: the copy never finished -- its scratch waits for it, not freed under the GPU")));
    }
    let r = sh.gpu.vma.read(alloc, 0, dst);
    sh.gpu.vma.destroy_buffer(scratch, alloc);
    if r != vk::Result::SUCCESS {
        return Err(b.faults.note(Refusal::Driver, format_args!("ReadBack: the copy was refused")));
    }
    b.res.readback.reads = b.res.readback.reads.wrapping_add(1);
    Ok(())
}

/// The copy of `n` bytes from `src` into `scratch`, ordered after every earlier write and before the host's read.
fn record(sh: &Shared, cmd: vk::CommandBuffer, src: vk::Buffer, scratch: vk::Buffer, n: u64) {
    // the frame leaves its last writes unordered until a use asks; this copy is one
    let pre = [vk::MemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .dst_access_mask(vk::AccessFlags2::TRANSFER_READ)];
    let post = [vk::MemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::HOST)
        .dst_access_mask(vk::AccessFlags2::HOST_READ)];
    let region = [vk::BufferCopy { src_offset: 0, dst_offset: 0, size: n }];
    // SAFETY: `cmd` is recording outside a render pass (one_shot's own list); both buffers are live, `src` holds at
    // least `n` bytes (checked against its descriptor) and the scratch was made with `n` or more; the barrier arrays
    // live across the calls.
    unsafe {
        sh.gpu.device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&pre));
        sh.gpu.device.cmd_copy_buffer(cmd, src, scratch, &region);
        sh.gpu.device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&post));
    }
}
