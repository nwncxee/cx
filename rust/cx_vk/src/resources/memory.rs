//! Memory queries: VMA budgets, heap sizes, block bytes, the largest owners, and
//! the placement every create goes through (device memory first, system RAM only when the overflow policy
//! and the no-room protocol allow it).

use alloc::string::String;
use alloc::vec::Vec;
use arrayvec::ArrayVec;
use ash::vk;
use core::fmt::Write as _;

use cx_core::graphics::vk::backend::{
    vk_is_no_room_result, vk_largest_device_local_heap, vk_normalize_owner_label, OVERFLOW_REFUSE,
};

use crate::backend::{Backend, Shared};
use crate::error::TextOut;
use crate::resources::images::Backing;
use crate::toolchain::vma::{AllocInfo, Allocation, HeapBudget, MemoryUse};
use crate::types::{DeviceLocalFfi, LargestHeapFfi, MemoryKind, NamedEntry};

/// The marker a refusal carries when no heap, device-local or system RAM, has room.
pub(crate) const NO_ROOM_TAG: &str = "[vram] no heap room";

/// The marker of the line that warns an allocation landed in system RAM.
pub(crate) const SYSTEM_RAM_TAG: &str = "[vram] in system RAM";

/// Memory priority of resources drawn every frame.
pub(crate) const HIGH_PRIORITY: f32 = 1.0;

/// Memory priority of resources that may leave device memory first.
pub(crate) const LOW_PRIORITY: f32 = 0.25;

/// Memory bookkeeping beyond VMA's own.
pub struct MemoryBook {
    /// Allocations and bytes behind the live ids the backend's creates handed out: buffers, images with their
    /// own memory, and alias groups' allocations. Staging blocks and the readback scratch are not counted
    /// (the staging rings report their own bytes), and an entry leaves at its destroy, though its memory is
    /// freed only at its retire, so the totals run under VMA's while something waits on a retire queue.
    pub(crate) count: i64,
    pub(crate) bytes: i64,
    /// Allocations [`system_ram_bytes`] found off the device at its last walk, and the ones the walk under way
    /// finds: each is warned about once, when it first appears.
    pub(crate) ram_seen: Vec<u64>,
    pub(crate) ram_now: Vec<u64>,
}

impl MemoryBook {
    /// Zero.
    pub const fn new() -> Self {
        Self { count: 0, bytes: 0, ram_seen: Vec::new(), ram_now: Vec::new() }
    }

    /// Counts an allocation of `bytes` made.
    pub(crate) fn took(&mut self, bytes: u64) {
        self.count = self.count.saturating_add(1);
        self.bytes = self.bytes.saturating_add(i64::try_from(bytes).unwrap_or(i64::MAX));
    }

    /// Counts `bytes` more behind an id already counted.
    pub(crate) fn gained(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_add(i64::try_from(bytes).unwrap_or(i64::MAX));
    }

    /// Counts an allocation of `bytes` given back (or handed to the retire queue).
    pub(crate) fn gave(&mut self, bytes: u64) {
        self.count = (self.count - 1).max(0);
        self.bytes = (self.bytes - i64::try_from(bytes).unwrap_or(i64::MAX)).max(0);
    }
}

impl Default for MemoryBook {
    fn default() -> Self {
        Self::new()
    }
}

/// Is heap `heap` of `mp` device-local?
fn heap_is_device_local(mp: &vk::PhysicalDeviceMemoryProperties, heap: usize) -> bool {
    heap < mp.memory_heap_count as usize && mp.memory_heaps[heap].flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL)
}

/// Does memory type `memory_type` sit on a device-local heap? False for an index out of range.
pub(crate) fn type_on_device(sh: &Shared, memory_type: u32) -> bool {
    let mp = &sh.gpu.props.memory;
    if memory_type >= mp.memory_type_count {
        return false;
    }
    heap_is_device_local(mp, mp.memory_types[memory_type as usize].heap_index as usize)
}

/// The allocation sits off the device-local heaps.
pub(crate) fn off_device(sh: &Shared, a: Allocation) -> bool {
    !type_on_device(sh, sh.gpu.vma.info(a).memory_type)
}

/// The queue families a resource reached from every queue is shared between, each once (two
/// queues can share a family, and Vulkan requires the list to be unique).
pub(crate) fn families(sh: &Shared, transfer: bool) -> ArrayVec<u32, 3> {
    let mut f: ArrayVec<u32, 3> = ArrayVec::new();
    f.push(sh.gpu.queues.graphics.family);
    if let Some(q) = sh.gpu.queues.async_compute {
        if !f.contains(&q.family) {
            f.push(q.family);
        }
    }
    if transfer {
        if let Some(q) = sh.gpu.queues.transfer {
            if !f.contains(&q.family) {
                f.push(q.family);
            }
        }
    }
    f
}

/// What a placement ended in.
pub(crate) enum Placed<T> {
    /// Placed; `spilled` when it landed off the device-local heaps.
    Done { made: T, alloc: Allocation, info: AllocInfo, spilled: bool },
    /// Device memory had no room and the policy (or `last_try` unset) kept it off system RAM.
    NoRoom(vk::Result),
    /// VMA refused for another reason, or no heap at all had room.
    Refused(vk::Result),
}

/// Places a resource: device-local memory first; on a no-room result, system RAM
/// only when `last_try` and the overflow policy lets it. `make` does the VMA create with the given use.
/// Records the wanted bytes on a no-room refusal (the no-room protocol in [`crate::resources`]) and clears
/// them on success.
pub(crate) fn place<T>(
    sh: &Shared,
    b: &mut Backend,
    mem: &MemoryUse,
    bytes: i64,
    policy: u8,
    last_try: bool,
    mut make: impl FnMut(&MemoryUse) -> Result<(T, Allocation, AllocInfo), vk::Result>,
) -> Placed<T> {
    let mut device = *mem;
    device.required |= vk::MemoryPropertyFlags::DEVICE_LOCAL;
    let r = match make(&device) {
        Ok((made, alloc, info)) => {
            b.res.residency.wanted = 0;
            return Placed::Done { made, alloc, info, spilled: false };
        }
        Err(r) => r,
    };
    if !vk_is_no_room_result(r.as_raw()) {
        return Placed::Refused(r);
    }
    if policy == OVERFLOW_REFUSE || !last_try {
        b.res.residency.wanted = bytes.max(1);
        return Placed::NoRoom(r);
    }
    match make(mem) {
        Ok((made, alloc, info)) => {
            b.res.residency.wanted = 0;
            Placed::Done { made, alloc, info, spilled: !type_on_device(sh, info.memory_type) }
        }
        Err(r) => Placed::Refused(r),
    }
}

/// (count, bytes) of the allocations behind the backend's live ids (what [`MemoryBook`] counts and leaves out),
/// kept without a walk of VMA's blocks.
pub(crate) fn allocations(b: &Backend) -> (i64, i64) {
    (b.res.memory.count, b.res.memory.bytes)
}

/// The heap budgets and the heap count VMA reports.
fn budgets(sh: &Shared) -> ([HeapBudget; vk::MAX_MEMORY_HEAPS], usize) {
    let mut out = [HeapBudget::default(); vk::MAX_MEMORY_HEAPS];
    let n = sh.gpu.vma.budgets(&mut out).min(vk::MAX_MEMORY_HEAPS);
    (out, n)
}

fn sat(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// Device-local usage, budget, size and held bytes, as the allocator sees them.
pub(crate) fn device_local(sh: &Shared, b: &Backend) -> DeviceLocalFfi {
    let _ = b;
    let mp = sh.gpu.vma.memory_properties();
    let (bud, n) = budgets(sh);
    let mut d = DeviceLocalFfi::default();
    for i in 0..n.min(mp.memory_heap_count as usize) {
        if !heap_is_device_local(&mp, i) {
            continue;
        }
        d.usage = d.usage.saturating_add(sat(bud[i].usage));
        d.budget = d.budget.saturating_add(sat(bud[i].budget));
        d.size = d.size.saturating_add(sat(mp.memory_heaps[i].size));
        d.held = d.held.saturating_add(sat(bud[i].allocation_bytes));
    }
    d
}

/// Device-local heap sizes into `out`, in heap order; returns the device-local heap count.
/// Entries past `out` are counted but not written.
pub(crate) fn heap_sizes(sh: &Shared, out: &mut [i64]) -> usize {
    let mp = sh.gpu.vma.memory_properties();
    let mut n = 0usize;
    for i in 0..(mp.memory_heap_count as usize).min(vk::MAX_MEMORY_HEAPS) {
        if !heap_is_device_local(&mp, i) {
            continue;
        }
        if let Some(slot) = out.get_mut(n) {
            *slot = sat(mp.memory_heaps[i].size);
        }
        n += 1;
    }
    n
}

/// The largest device-local heap: its size, VMA's block bytes on it and the bytes allocated in them.
pub(crate) fn largest_heap(sh: &Shared, b: &Backend) -> LargestHeapFfi {
    let _ = b;
    let mp = sh.gpu.vma.memory_properties();
    let n = (mp.memory_heap_count as usize).min(vk::MAX_MEMORY_HEAPS);
    let mut sizes = [0u64; vk::MAX_MEMORY_HEAPS];
    let mut flags = [0u32; vk::MAX_MEMORY_HEAPS];
    for i in 0..n {
        sizes[i] = mp.memory_heaps[i].size;
        flags[i] = mp.memory_heaps[i].flags.as_raw();
    }
    let best = vk_largest_device_local_heap(&sizes[..n], &flags[..n]);
    let Ok(best) = usize::try_from(best) else { return LargestHeapFfi::default() };
    if best >= n {
        return LargestHeapFfi::default();
    }
    let (bud, have) = budgets(sh);
    let (blocks, held) = if best < have { (bud[best].block_bytes, bud[best].allocation_bytes) } else { (0, 0) };
    LargestHeapFfi { size: sat(mp.memory_heaps[best].size), blocks: sat(blocks), held: sat(held) }
}

/// Block bytes VMA keeps on heaps that are (`device`) or are not device-local.
fn block_bytes(sh: &Shared, device: bool) -> i64 {
    let mp = sh.gpu.vma.memory_properties();
    let (bud, n) = budgets(sh);
    let mut sum = 0i64;
    for i in 0..n.min(mp.memory_heap_count as usize) {
        if heap_is_device_local(&mp, i) == device {
            sum = sum.saturating_add(sat(bud[i].block_bytes));
        }
    }
    sum
}

/// VMA block bytes in host memory.
pub(crate) fn host_held(sh: &Shared) -> i64 {
    block_bytes(sh, false)
}

/// VMA block bytes in device memory.
pub(crate) fn device_blocks(sh: &Shared) -> i64 {
    block_bytes(sh, true)
}

/// Calls `f(label, prefix, allocation, counted, owner)` for every allocation the backend owns by name: images
/// with memory of their own, alias groups (prefixed "alias "), buffers (`counted` only for device buffers).
/// Alias members and window images own none, and a destroyed buffer waiting for its retire is no owner.
/// `owner` names the image, group or buffer itself, whatever memory it sits in now.
fn each_owner(b: &Backend, mut f: impl FnMut(&str, &str, &AllocInfo, bool, u64)) {
    b.res.images.for_each(|id, img| {
        if let Backing::Own(_) = img.backing {
            f(&img.label, "", &img.info, true, u64::from(id));
        }
    });
    for g in &b.res.alias.groups {
        if g.memory.is_some() {
            f(&g.name, "alias ", &g.info, true, OWNER_GROUP | (g.serial & OWNER_ID));
        }
    }
    b.res.buffers.for_each(|id, buf| {
        if !buf.doomed {
            f(&buf.label, "", &buf.info, buf.desc.memory == MemoryKind::Device as u8, OWNER_BUFFER | u64::from(id));
        }
    });
}

/// The bits of an owner key that tell an alias group and a buffer from an image, and the bits its id takes.
const OWNER_GROUP: u64 = 1 << 62;
const OWNER_BUFFER: u64 = 1 << 63;
const OWNER_ID: u64 = OWNER_GROUP - 1;

/// Every live allocation summed by its label with the digits taken out, largest first, the rows past `n`
/// folded into one. Cold: a walk of every live resource.
pub(crate) fn owners(b: &Backend, n: i32, out: &mut TextOut<'_>) {
    let mut rows: Vec<(String, i64, i64)> = Vec::new();
    let mut key = [0u8; 256];
    let mut full = String::new();
    each_owner(b, |label, prefix, info, _, _| {
        full.clear();
        full.push_str(prefix);
        full.push_str(label);
        let len = vk_normalize_owner_label(full.as_bytes(), &mut key).min(key.len());
        let k = core::str::from_utf8(&key[..len]).unwrap_or("");
        let bytes = sat(info.size);
        match rows.iter_mut().find(|r| r.0 == k) {
            Some(r) => {
                r.1 += 1;
                r.2 = r.2.saturating_add(bytes);
            }
            None => rows.push((String::from(k), 1, bytes)),
        }
    });
    rows.sort_by(|x, y| y.2.cmp(&x.2));
    let keep = usize::try_from(n.max(0)).unwrap_or(0);
    let (mut rest, mut others) = (0i64, 0i64);
    for (i, r) in rows.iter().enumerate() {
        if i >= keep {
            rest = rest.saturating_add(r.2);
            others += r.1;
            continue;
        }
        let _ = write!(out, "{}{} x{} {}MiB", if i == 0 { "" } else { ", " }, r.0, r.1, r.2 >> 20);
    }
    if others > 0 {
        let _ = write!(out, ", {others} others {}MiB", rest >> 20);
    }
}

/// The `out.len()` largest allocations by bytes, largest first, each named by its label (an alias group as
/// "alias {name}") packed into `names`; returns entries written. A name that does not fit
/// `names` is written empty.
pub(crate) fn largest(b: &Backend, out: &mut [NamedEntry], names: &mut [u8]) -> usize {
    let cap = out.len();
    if cap == 0 {
        return 0;
    }
    // (bytes, owner kind, id or group index) of the top entries; names are packed once the top is known.
    let mut top: Vec<(i64, u8, u32)> = Vec::with_capacity(cap);
    let mut offer = |bytes: i64, kind: u8, id: u32| {
        if top.len() == cap && top.last().is_some_and(|l| bytes <= l.0) {
            return;
        }
        let at = top.iter().position(|t| t.0 < bytes).unwrap_or(top.len());
        if top.len() == cap {
            top.pop();
        }
        top.insert(at.min(top.len()), (bytes, kind, id));
    };
    b.res.images.for_each(|id, img| {
        if let Backing::Own(_) = img.backing {
            offer(sat(img.info.size), 0, id);
        }
    });
    for (i, g) in b.res.alias.groups.iter().enumerate() {
        if g.memory.is_some() {
            offer(sat(g.info.size), 1, i as u32);
        }
    }
    b.res.buffers.for_each(|id, buf| {
        if !buf.doomed {
            offer(sat(buf.info.size), 2, id);
        }
    });
    let mut at = 0usize;
    for (slot, &(bytes, kind, id)) in out.iter_mut().zip(top.iter()) {
        let (prefix, label): (&str, &str) = match kind {
            0 => ("", b.res.images.get(id).map_or("", |i| i.label.as_str())),
            1 => ("alias ", b.res.alias.groups.get(id as usize).map_or("", |g| g.name.as_str())),
            _ => ("", b.res.buffers.get(id).map_or("", |x| x.label.as_str())),
        };
        let len = prefix.len() + label.len();
        let (off, wrote) = match names.get_mut(at..at + len) {
            Some(dst) => {
                dst[..prefix.len()].copy_from_slice(prefix.as_bytes());
                dst[prefix.len()..].copy_from_slice(label.as_bytes());
                (at, len)
            }
            None => (at, 0),
        };
        at += wrote;
        *slot = NamedEntry { name_off: off as u32, name_len: wrote as u32, value: bytes as f64, count: 0 };
    }
    top.len()
}

/// Bytes of the backend's allocations in system RAM, upload and readback buffers left out; each one not
/// there at the last call is warned about once, by label and size. Cold.
pub(crate) fn system_ram_bytes(sh: &Shared, b: &mut Backend) -> i64 {
    let mut now = core::mem::take(&mut b.res.memory.ram_now);
    let seen = core::mem::take(&mut b.res.memory.ram_seen);
    now.clear();
    let mut sum = 0i64;
    each_owner(b, |label, prefix, info, counted, key| {
        if !counted || type_on_device(sh, info.memory_type) {
            return;
        }
        let bytes = sat(info.size);
        sum = sum.saturating_add(bytes);
        // keyed by the owner: the driver hands a freed allocation's memory
        // and offset to the next one, which would pass for the one already warned about, and a group that
        // moved within system RAM would be warned about twice
        now.push(key);
        if !seen.contains(&key) {
            let mut line = crate::error::LineBuf::new();
            let _ = write!(
                line,
                "VkBackend: {SYSTEM_RAM_TAG}: {prefix}{label} {}MiB -- device memory had no room, so the GPU reads it across the bus until it moves back",
                bytes >> 20
            );
            cx_host::runtime::log::global_always(line.as_str());
        }
    });
    b.res.memory.ram_seen = now;
    b.res.memory.ram_now = seen;
    sum
}

/// Staging bytes held and bytes in flight, both rings.
pub(crate) fn staging(b: &Backend) -> (i64, i64) {
    let (h1, f1) = b.res.staging.bytes();
    let (h2, f2) = b.res.transfer.ring.bytes();
    (sat(h1.saturating_add(h2)), sat(f1.saturating_add(f2)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(flags: &[vk::MemoryHeapFlags]) -> vk::PhysicalDeviceMemoryProperties {
        let mut mp = vk::PhysicalDeviceMemoryProperties::default();
        mp.memory_heap_count = flags.len() as u32;
        for (i, f) in flags.iter().enumerate() {
            mp.memory_heaps[i].flags = *f;
            mp.memory_heaps[i].size = 1 << (20 + i);
        }
        mp
    }

    #[test]
    fn device_local_heaps_are_told_apart() {
        let mp = props(&[vk::MemoryHeapFlags::DEVICE_LOCAL, vk::MemoryHeapFlags::empty()]);
        assert!(heap_is_device_local(&mp, 0));
        assert!(!heap_is_device_local(&mp, 1));
        assert!(!heap_is_device_local(&mp, 2), "past the heap count is no heap");
    }

    #[test]
    fn book_never_goes_negative() {
        let mut m = MemoryBook::new();
        m.took(10);
        m.gave(10);
        m.gave(10);
        assert_eq!((m.count, m.bytes), (0, 0));
        m.took(u64::MAX);
        assert_eq!(m.bytes, i64::MAX);
    }
}
