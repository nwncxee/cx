//! Growing buffers: one `VkBuffer` that reserves the whole size it may ever need and is given memory a piece at a time,
//! from the front (sparse residency).
//!
//! A buffer that grows by being remade needs one free run as large as all of it, while the old one still holds its
//! own. On a full card there is none, and evicting textures makes none: they leave holes in the allocator's blocks, and
//! a block goes back to the driver only once it is empty. A piece here is no larger than those holes, so memory freed
//! anywhere is memory the buffer can take. Nothing is copied, and the buffer's id and handle never change.
//!
//! What it holds to:
//! - Memory is only added, and all of it goes when the buffer does.
//! - Every submit made after a bind waits for it ([`sync::bind_sparse`]).
//! - A piece is zeroed before anything reads it, as a new buffer is.
//! - Past the backed bytes nothing is written: [`super::buffers::upload`] refuses it. A draw that reads there gets
//!   undefined values, and reaches no other resource: sparse residency makes such a read safe.

use alloc::vec::Vec;
use ash::vk;
use cx_core::graphics::vk::backend::{vk_growing_aim, vk_is_no_room_result, GROWING_LEAST, GROWING_PIECE, OVERFLOW_REFUSE};

use crate::backend::{Backend, Shared};
use crate::device::labels;
use crate::device::sync;
use crate::error::{Outcome, Refusal};
use crate::execute::update;
use crate::resources::buffers::{self, Memory};
use crate::resources::memory::{self, Placed, HIGH_PRIORITY};
use crate::toolchain::vma::{AllocInfo, Allocation, MemoryUse};
use crate::types::{BufferDescFfi, BufferId, BufferUse, MemoryKind};

/// A growing buffer's memory.
pub(crate) struct Pieces {
    held: Vec<Allocation>,
    /// Bytes backed, from the buffer's start; a multiple of [`GROWING_LEAST`], as `size` is.
    backed: i64,
    size: i64,
    align: u64,
    type_bits: u32,
}

impl Pieces {
    pub(crate) fn backed(&self) -> i64 {
        self.backed
    }

    /// Precondition: nothing on the GPU can reach the buffer.
    pub(crate) fn free(self, sh: &Shared, buffer: vk::Buffer) {
        // SAFETY: the caller's precondition; the handle left its table and is destroyed once, before its memory.
        unsafe { sh.gpu.device.destroy_buffer(buffer, None) };
        for a in self.held {
            sh.gpu.vma.free(a);
        }
    }
}

/// A buffer that may grow to `desc.bytes` and has no memory yet ([`back`] gives it some). `Unsupported`, not logged,
/// where the device has no sparse residency or not for this size: the caller makes a whole buffer instead.
pub(crate) fn reserve(sh: &Shared, b: &mut Backend, desc: &BufferDescFfi, label: &str) -> Outcome<BufferId> {
    let (Some(use_), true) = (BufferUse::from_bits(desc.usage), desc.memory == MemoryKind::Device as u8 && desc.bytes > 0) else {
        return Err(b.faults.note(Refusal::BadArg, format_args!("growing buffer {label}: {} bytes", desc.bytes)));
    };
    let most = i64::try_from(sh.gpu.props.growing_most).unwrap_or(i64::MAX);
    if desc.bytes > most - GROWING_LEAST {
        return Err(Refusal::Unsupported);
    }
    let size = (desc.bytes + GROWING_LEAST - 1) / GROWING_LEAST * GROWING_LEAST;
    let fams = memory::families(sh, true);
    let bci = vk::BufferCreateInfo::default()
        .flags(vk::BufferCreateFlags::SPARSE_BINDING | vk::BufferCreateFlags::SPARSE_RESIDENCY)
        .size(size as u64)
        .usage(buffers::usage_of(use_));
    let bci = buffers::share(bci, &fams);
    // SAFETY: `bci` and the families it names live across the call; the device was opened with both sparse features.
    let buffer = match unsafe { sh.gpu.device.create_buffer(&bci, None) } {
        Ok(x) => x,
        Err(r) => return Err(b.faults.note(Refusal::Driver, format_args!("growing buffer {label}: vkCreateBuffer returned {r:?}"))),
    };
    // SAFETY: the buffer was just made on this device.
    let req = unsafe { sh.gpu.device.get_buffer_memory_requirements(buffer) };
    let on_device = (0..vk::MAX_MEMORY_TYPES as u32).find(|t| req.memory_type_bits >> t & 1 != 0 && memory::type_on_device(sh, *t));
    let (Some(memory_type), true) = (on_device, req.alignment > 0 && GROWING_LEAST as u64 % req.alignment == 0) else {
        // SAFETY: nothing else has seen the handle.
        unsafe { sh.gpu.device.destroy_buffer(buffer, None) };
        return Err(Refusal::Unsupported);
    };
    labels::name_object(sh, buffer, label);
    let pieces = Pieces { held: Vec::new(), backed: 0, size, align: req.alignment, type_bits: req.memory_type_bits };
    let info = AllocInfo { memory_type, memory: vk::DeviceMemory::null(), offset: 0, size: 0, mapped: core::ptr::null_mut() };
    buffers::add(sh, b, buffer, Memory::Pieces(pieces), info, desc, label)
}

/// Memory for the first `bytes` of growing buffer `id`, and to the end of the last piece where there is room: the bytes
/// backed now. Pieces halve from [`GROWING_PIECE`] down to [`GROWING_LEAST`] before there is no room. What was found is
/// kept either way: short of `bytes` it is `NoRoom`, for the caller to evict and ask again, or with `last_try` the
/// bytes there are. Never system RAM.
pub(crate) fn back(sh: &Shared, b: &mut Backend, id: BufferId, bytes: i64, last_try: bool) -> Outcome<i64> {
    let found = b.res.buffers.get(id.0).filter(|x| !x.doomed).and_then(|x| match &x.memory {
        Memory::Pieces(p) => Some((x.buffer, p.backed, p.size, p.align, p.type_bits)),
        Memory::Own(_) => None,
    });
    let Some((buffer, was, size, align, type_bits)) = found else {
        return Err(b.faults.note(Refusal::Stale, format_args!("Back: no growing buffer")));
    };
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let (want, aim) = (bytes.min(size), vk_growing_aim(bytes, size));
    let mut held: Vec<Allocation> = Vec::new();
    let mut binds: Vec<vk::SparseMemoryBind> = Vec::new();
    let mut end = was;
    let mut most = GROWING_PIECE;
    let mem = MemoryUse { priority: HIGH_PRIORITY, ..MemoryUse::default() };
    let mut refused = None;
    while end < aim {
        let piece = most.min(aim - end);
        let req = vk::MemoryRequirements { size: piece as u64, alignment: align, memory_type_bits: type_bits };
        let placed = memory::place(sh, b, &mem, piece, OVERFLOW_REFUSE, false, |m| sh.gpu.vma.allocate(&req, m).map(|(a, info)| ((), a, info)));
        match placed {
            Placed::Done { alloc, info, .. } => {
                let bind = vk::SparseMemoryBind::default().resource_offset(end as u64).size(piece as u64);
                binds.push(bind.memory(info.memory).memory_offset(info.offset));
                held.push(alloc);
                end += piece;
            }
            // past what was asked for, a hole that is not there is not looked for
            Placed::NoRoom(_) if most > GROWING_LEAST && end < want => most /= 2,
            Placed::NoRoom(_) => break,
            Placed::Refused(r) => {
                refused = (!vk_is_no_room_result(r.as_raw())).then_some(r);
                break;
            }
        }
    }
    b.res.residency.wanted = 0;
    if !held.is_empty() {
        if let Err(e) = sync::bind_sparse(sh, b, buffer, &binds) {
            for a in held {
                sh.gpu.vma.free(a);
            }
            return Err(e);
        }
        if let Some(x) = b.res.buffers.get_mut(id.0) {
            x.info.size = end as u64;
            if let Memory::Pieces(p) = &mut x.memory {
                p.held.append(&mut held);
                p.backed = end;
            }
        }
        b.res.memory.gained((end - was) as u64);
        update::queue_zero(b, id, was as u64, (end - was) as u64);
    }
    if let Some(r) = refused {
        return Err(b.faults.note(Refusal::Driver, format_args!("growing buffer: VMA refused a piece ({r:?})")));
    }
    if end < want && !last_try {
        b.res.residency.wanted = want - end;
        return Err(Refusal::NoRoom);
    }
    Ok(end)
}

/// The bytes growing buffer `id` has memory for; a whole buffer's size, 0 for a stale id.
pub(crate) fn backed(b: &Backend, id: BufferId) -> i64 {
    b.res.buffers.get(id.0).map_or(0, |x| match &x.memory {
        Memory::Pieces(p) => p.backed,
        Memory::Own(_) => x.desc.bytes,
    })
}
