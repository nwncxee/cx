//! Buffers.

use alloc::string::String;
use ash::vk;
use cx_core::graphics::vk::backend::{
    vk_buffer_is_high_priority, vk_buffer_overflow_policy, vk_is_no_room_result, vk_readback_next_ask, vk_upload_evict_wanted,
    OVERFLOW_SYSTEM_RAM,
};
use cx_core::graphics::vk::staging::STAGING_BLOCK_BYTES;

use crate::backend::{Backend, Shared};
use crate::device::labels::{self, NAME_CAP};
use crate::device::sync::{self, Lane};
use crate::error::{Outcome, Refusal};
use crate::execute::{barriers, update};
use crate::pipeline::set_cache;
use crate::resources::{copy, growing};
use crate::resources::memory::{self, Placed, HIGH_PRIORITY, LOW_PRIORITY, NO_ROOM_TAG};
use crate::resources::retire::Dead;
use crate::toolchain::vma::{self, AllocInfo, Allocation, MemoryUse};
use crate::types::{BufferDescFfi, BufferId, BufferUse, ImageId, MemoryKind};

/// A live buffer.
pub struct VkBuf {
    pub(crate) buffer: vk::Buffer,
    pub(crate) memory: Memory,
    /// Where its memory is and how much: of a growing buffer, the bytes backed so far and no one address.
    pub(crate) info: AllocInfo,
    pub(crate) desc: BufferDescFfi,
    pub(crate) label: String,
    /// The graphics stamp of the last submit that used it (retire waits for this).
    pub(crate) last_use: u64,
    /// The transfer stamp of the last first-fill submit that wrote it (`transfer::ship`), or 0: its retire
    /// waits for that lane too, since no graphics stamp covers a write made on the transfer queue.
    pub(crate) shipped_at: u64,
    /// Destroyed, and in the table only until its retire (`retire::bury`): a list recorded before the destroy
    /// still names it.
    pub(crate) doomed: bool,
}

/// What backs a buffer.
pub(crate) enum Memory {
    /// One allocation, the buffer's own.
    Own(Allocation),
    /// A growing buffer's pieces ([`growing`]).
    Pieces(growing::Pieces),
}

impl VkBuf {
    /// The bytes that may be written: all of it, or what a growing buffer has memory for.
    pub(crate) fn reach(&self) -> i64 {
        match &self.memory {
            Memory::Own(_) => self.desc.bytes,
            Memory::Pieces(p) => p.backed(),
        }
    }

    /// Destroys the buffer and frees its memory. Precondition: nothing on the GPU can reach it.
    pub(crate) fn free(self, sh: &Shared) {
        match self.memory {
            Memory::Own(a) => sh.gpu.vma.destroy_buffer(self.buffer, a),
            Memory::Pieces(p) => p.free(sh, self.buffer),
        }
    }
}

/// The Vulkan usage a buffer of `use_` is made with: always a copy target (uploads and the zero fill).
pub(crate) const fn usage_of(use_: BufferUse) -> vk::BufferUsageFlags {
    let mut u = vk::BufferUsageFlags::TRANSFER_DST.as_raw();
    if use_.contains(BufferUse::UNIFORM) {
        u |= vk::BufferUsageFlags::UNIFORM_BUFFER.as_raw();
    }
    if use_.contains(BufferUse::STORAGE) {
        u |= vk::BufferUsageFlags::STORAGE_BUFFER.as_raw();
    }
    if use_.contains(BufferUse::VERTEX) {
        u |= vk::BufferUsageFlags::VERTEX_BUFFER.as_raw();
    }
    if use_.contains(BufferUse::INDEX) {
        u |= vk::BufferUsageFlags::INDEX_BUFFER.as_raw();
    }
    if use_.contains(BufferUse::INDIRECT) {
        u |= vk::BufferUsageFlags::INDIRECT_BUFFER.as_raw();
    }
    if use_.contains(BufferUse::COPY_SRC) {
        u |= vk::BufferUsageFlags::TRANSFER_SRC.as_raw();
    }
    vk::BufferUsageFlags::from_raw(u)
}

/// A host-visible buffer of `bytes` for the CPU to read: mapped, random access, shared
/// across every queue family that may write it.
pub(crate) fn host_buffer(
    sh: &Shared,
    bytes: u64,
    usage: vk::BufferUsageFlags,
) -> Result<(vk::Buffer, Allocation, AllocInfo), vk::Result> {
    let fams = memory::families(sh, true);
    let mut bci = vk::BufferCreateInfo::default().size(bytes).usage(usage);
    bci = share(bci, &fams);
    let mem = MemoryUse {
        required: vk::MemoryPropertyFlags::HOST_VISIBLE,
        flags: vma::ALLOC_HOST_RANDOM | vma::ALLOC_MAPPED,
        priority: LOW_PRIORITY,
        ..MemoryUse::default()
    };
    sh.gpu.vma.create_buffer(&bci, &mem)
}

/// CONCURRENT over `fams` when more than one family may reach the buffer, else EXCLUSIVE.
pub(crate) fn share<'a>(bci: vk::BufferCreateInfo<'a>, fams: &'a [u32]) -> vk::BufferCreateInfo<'a> {
    if fams.len() > 1 {
        bci.sharing_mode(vk::SharingMode::CONCURRENT).queue_family_indices(fams)
    } else {
        bci.sharing_mode(vk::SharingMode::EXCLUSIVE)
    }
}

/// Creates a buffer. `last_try` lets the overflow policy spill to system RAM (see the no-room protocol in
/// [`crate::resources`]). Refusals: `BadArg` (size <= 0, unknown usage or memory kind), `NoRoom`, `Driver`.
pub(crate) fn create(sh: &Shared, b: &mut Backend, desc: &BufferDescFfi, label: &str, last_try: bool) -> Outcome<BufferId> {
    let bytes = desc.bytes;
    let (Some(use_), Some(kind)) = (BufferUse::from_bits(desc.usage), MemoryKind::from_u8(desc.memory)) else {
        return Err(b.faults.note(Refusal::BadArg, format_args!("buffer {label}: {bytes} bytes")));
    };
    if bytes <= 0 {
        return Err(b.faults.note(Refusal::BadArg, format_args!("buffer {label}: {bytes} bytes")));
    }
    let size = bytes as u64;
    let mut usage = usage_of(use_);
    let fams = memory::families(sh, true);
    let made = if kind == MemoryKind::Readback {
        // ReadBack copies out of it into its own scratch, so a readback buffer is a copy source whatever it declared
        usage |= vk::BufferUsageFlags::TRANSFER_SRC;
        match host_buffer(sh, size, usage) {
            Ok(m) => m,
            // not the last try: a smaller one may be asked for next ([`create_readback`])
            Err(r) if !last_try && vk_is_no_room_result(r.as_raw()) => return Err(Refusal::NoRoom),
            Err(r) => {
                let k = if vk_is_no_room_result(r.as_raw()) { Refusal::NoRoom } else { Refusal::Driver };
                return Err(b.faults.note(k, format_args!("readback buffer {label}: VMA refused {bytes} bytes")));
            }
        }
    } else {
        // any queue may reach any device buffer, and a buffer has no compression for concurrent sharing to cost
        let bci = share(vk::BufferCreateInfo::default().size(size).usage(usage), &fams);
        let priority = if vk_buffer_is_high_priority(desc.memory) { HIGH_PRIORITY } else { LOW_PRIORITY };
        let mem = MemoryUse { priority, ..MemoryUse::default() };
        let policy = if kind == MemoryKind::Device { vk_buffer_overflow_policy(desc.usage) } else { OVERFLOW_SYSTEM_RAM };
        let placed = if kind == MemoryKind::Device {
            memory::place(sh, b, &mem, bytes, policy, last_try, |m| sh.gpu.vma.create_buffer(&bci, m))
        } else {
            match sh.gpu.vma.create_buffer(&bci, &mem) {
                Ok((made, alloc, info)) => {
                    b.res.residency.wanted = 0;
                    Placed::Done { made, alloc, info, spilled: false }
                }
                // VMA has tried all the memory the CPU sees by now: idle textures make room only where they share it
                Err(r) if !last_try && vk_is_no_room_result(r.as_raw()) => {
                    b.res.residency.wanted = vk_upload_evict_wanted(bytes, sh.gpu.features.host_shares_device != 0);
                    Placed::NoRoom(r)
                }
                Err(r) => {
                    b.res.residency.wanted = 0;
                    Placed::Refused(r)
                }
            }
        };
        match placed {
            Placed::Done { made, alloc, info, .. } => (made, alloc, info),
            // not the last try: the shim evicts and asks again, so this is no refusal to log or count;
            // `Device::game` still records it as the last refusal, which is what the
            // shim reads
            Placed::NoRoom(_) if !last_try => return Err(Refusal::NoRoom),
            Placed::NoRoom(r) if policy == OVERFLOW_SYSTEM_RAM => {
                return Err(b.faults.note(
                    Refusal::NoRoom,
                    format_args!("buffer {label}: {NO_ROOM_TAG}: VMA refused {bytes} bytes ({r:?})"),
                ));
            }
            // counted, no line: the owner names it with its size
            Placed::NoRoom(_) => return Err(b.faults.count_only(Refusal::NoRoom)),
            Placed::Refused(r) if vk_is_no_room_result(r.as_raw()) => {
                return Err(b.faults.note(
                    Refusal::NoRoom,
                    format_args!("buffer {label}: {NO_ROOM_TAG}: VMA refused {bytes} bytes ({r:?})"),
                ));
            }
            Placed::Refused(r) => {
                return Err(b.faults.note(Refusal::Driver, format_args!("buffer {label}: VMA refused {bytes} bytes ({r:?})")));
            }
        }
    };
    let (buffer, alloc, info) = made;
    labels::name_object(sh, buffer, label);
    let mut name = [0u8; NAME_CAP];
    sh.gpu.vma.set_name(alloc, labels::cstr_in(&mut name, label));
    let id = add(sh, b, buffer, Memory::Own(alloc), info, desc, label)?;
    if kind != MemoryKind::Readback {
        update::queue_zero(b, id, 0, vk::WHOLE_SIZE);
    }
    Ok(id)
}

/// Files a buffer just made under an id; frees it when there is none left.
pub(crate) fn add(sh: &Shared, b: &mut Backend, buffer: vk::Buffer, memory: Memory, info: AllocInfo, desc: &BufferDescFfi, label: &str) -> Outcome<BufferId> {
    let v = VkBuf { buffer, memory, info, desc: *desc, label: String::from(label), last_use: 0, shipped_at: 0, doomed: false };
    let id = match b.res.buffers.try_add(v) {
        Ok(id) => BufferId(id),
        Err(v) => {
            // a full table: the new buffer is freed here, or its memory leaks
            v.free(sh);
            return Err(b.faults.note(Refusal::NoRoom, format_args!("buffer {label}: every buffer id is in use")));
        }
    };
    b.res.memory.took(info.size);
    barriers::forget_buffer(b, id);
    Ok(id)
}

/// A copy-target readback buffer of `want` bytes, or the largest of its halves down to `least` that has room, and
/// the bytes it holds. `NoRoom`, not logged, when `least` was refused too: the caller goes on without the read.
pub(crate) fn create_readback(sh: &Shared, b: &mut Backend, want: i64, least: i64, label: &str) -> Outcome<(BufferId, i64)> {
    let mut bytes = want;
    loop {
        let desc = BufferDescFfi { bytes, usage: BufferUse::COPY_DST.bits(), memory: MemoryKind::Readback as u8, _pad: [0; 6] };
        match create(sh, b, &desc, label, false) {
            Ok(id) => return Ok((id, bytes)),
            Err(Refusal::NoRoom) => {
                bytes = vk_readback_next_ask(bytes, least);
                if bytes == 0 {
                    return Err(Refusal::NoRoom);
                }
            }
            Err(e) => return Err(e),
        }
    }
}

/// Destroys a buffer: it retires behind the next submit (which may carry a list recorded before this call) and
/// its own last use, and its id resolves until then, so such a list still records.
/// A second destroy of the same id does nothing. `Stale` for an unknown id.
pub(crate) fn destroy(sh: &Shared, b: &mut Backend, id: BufferId) -> Outcome<()> {
    let _ = sh;
    let Some(buf) = b.res.buffers.get_mut(id.0) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("Destroy: stale buffer")));
    };
    if buf.doomed {
        return Ok(());
    }
    buf.doomed = true;
    let (handle, size, last_use) = (buf.buffer, buf.info.size, buf.last_use);
    set_cache::invalidate_object(b, vk::Handle::as_raw(handle));
    b.res.memory.gave(size);
    let at = sync::free_stamp(b).max(last_use);
    b.res.retire.push(Lane::Graphics, at, Dead::Doomed(id));
    Ok(())
}

/// Writes `bytes` at `offset` at the head of the next submit: a large, cold write a recorded update would
/// carry inline. Staged a block at a time, so a write past the staging budget waits out its earlier pieces
/// rather than being refused; a refusal part-way (staging, or the wait) therefore leaves the pieces before it
/// queued or already sent, and the buffer holds that prefix of the write. `BadArg` when the range leaves the
/// buffer (checked, no overflow). `Stale` for a destroyed buffer too: its id resolves only for lists recorded
/// before the destroy, and a write queued now would reach a later submit than the one its retire waits for.
pub(crate) fn upload(sh: &Shared, b: &mut Backend, id: BufferId, offset: i64, bytes: &[u8]) -> Outcome<()> {
    let Some(buf) = b.res.buffers.get(id.0).filter(|x| !x.doomed) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("Upload: stale buffer")));
    };
    let size = buf.reach();
    let len = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
    if !inside(offset, len, size) {
        let label = buf.label.as_str();
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("Upload of {} bytes at {offset} into {label}'s {size}", bytes.len()),
        ));
    }
    for (i, piece) in bytes.chunks(STAGING_BLOCK_BYTES as usize).enumerate() {
        let s = copy::stage(sh, b, piece)?;
        let at = offset + (i as i64) * (STAGING_BLOCK_BYTES as i64);
        update::queue_copy(
            b,
            update::PendingCopy {
                image: ImageId::NULL,
                buffer: id,
                mip: 0,
                layer: 0,
                dst_offset: at,
                src: s.buffer,
                src_offset: s.offset,
                bytes: s.len,
                mips: false,
                x: 0,
                y: 0,
                w: 0,
                h: 0,
                row_texels: 0,
            },
        );
    }
    Ok(())
}

/// `[offset, offset + len)` inside `[0, size)`, without overflow.
const fn inside(offset: i64, len: i64, size: i64) -> bool {
    offset >= 0 && len >= 0 && offset <= size && len <= size - offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_rejects_overflow_and_negatives() {
        assert!(inside(0, 16, 16));
        assert!(inside(16, 0, 16));
        assert!(!inside(1, 16, 16));
        assert!(!inside(-1, 1, 16));
        assert!(!inside(0, -1, 16));
        assert!(!inside(i64::MAX, i64::MAX, 16));
        assert!(!inside(8, i64::MAX, 16));
    }

    #[test]
    fn every_buffer_is_a_copy_target() {
        assert_eq!(usage_of(BufferUse::empty()), vk::BufferUsageFlags::TRANSFER_DST);
        let u = usage_of(BufferUse::VERTEX | BufferUse::INDEX | BufferUse::COPY_SRC);
        assert!(u.contains(
            vk::BufferUsageFlags::VERTEX_BUFFER
                | vk::BufferUsageFlags::INDEX_BUFFER
                | vk::BufferUsageFlags::TRANSFER_SRC
                | vk::BufferUsageFlags::TRANSFER_DST
        ));
        assert!(!u.contains(vk::BufferUsageFlags::UNIFORM_BUFFER));
    }
}
