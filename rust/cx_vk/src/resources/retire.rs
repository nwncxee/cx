//! Retire queues (invariant 3): Vulkan objects and allocations freed only after the last submit that used
//! them completed. One queue per lane, each in non-decreasing stamp order (`cx_core` `RetireLane::admit`
//! clamps a late stamp up, which only frees later), so popping the front while its stamp `<= completed` is
//! exact. One queue for both lanes would not be: the stamps of different lanes are not ordered against each
//! other.

use alloc::collections::VecDeque;
use arrayvec::ArrayVec;
use ash::vk;
use ash::vk::Handle as _;
use cx_core::graphics::vk::retire::RetireLane;

use alloc::vec::Vec;

use crate::backend::{Backend, Shared};
use crate::device::interlude;
use crate::device::sync::{self, Lane, LANES};
use crate::resources::images::Bindless;
use crate::toolchain::vma::Allocation;
use crate::types::BufferId;

/// Bindless slots rewritten to the zero texel per `vkUpdateDescriptorSets` call.
const SLOT_CHUNK: usize = 64;

/// Something to free.
#[derive(Clone, Copy, Debug)]
pub enum Dead {
    Buffer(vk::Buffer, Allocation),
    /// An image with its own allocation, or (`None`) one bound into memory freed separately (an alias member).
    Image(vk::Image, Option<Allocation>),
    View(vk::ImageView),
    Memory(Allocation),
    Sampler(vk::Sampler),
    Pipeline(vk::Pipeline),
    Layout(vk::PipelineLayout),
    SetLayout(vk::DescriptorSetLayout),
    Pool(vk::DescriptorPool),
    Module(vk::ShaderModule),
    /// A bindless slot: rewritten to the zero texel, then handed out again.
    BindlessSlot(u32),
    /// A destroyed buffer still in its table, so a list recorded before the destroy can name it.
    /// [`bury`] takes it out and frees it.
    Doomed(BufferId),
}

/// The queues.
pub struct RetireQueues {
    pub(crate) lanes: [VecDeque<(u64, Dead)>; LANES],
    books: [RetireLane; LANES],
    /// Destroyed buffers whose stamp passed, until [`bury`] frees them (capacity kept).
    doomed: Vec<BufferId>,
}

impl RetireQueues {
    /// Empty.
    pub const fn new() -> Self {
        Self {
            lanes: [VecDeque::new(), VecDeque::new(), VecDeque::new()],
            books: [RetireLane::new(), RetireLane::new(), RetireLane::new()],
            doomed: Vec::new(),
        }
    }

    /// Frees `d` once `lane` completes `stamp`. A stamp below the lane's last pushed one is raised to it.
    pub fn push(&mut self, lane: Lane, stamp: u64, d: Dead) {
        let i = lane.index();
        let at = self.books[i].admit(stamp);
        self.lanes[i].push_back((at, d));
    }

    /// Entries not yet freed on `lane`.
    pub fn outstanding(&self, lane: Lane) -> usize {
        self.lanes[lane.index()].len()
    }
}

impl Default for RetireQueues {
    fn default() -> Self {
        Self::new()
    }
}

/// Frees everything on `lane` with stamp `<= completed`; returns how many. Bindless slots are rewritten to
/// the zero texel and go back to the free list.
pub(crate) fn retire(sh: &Shared, q: &mut RetireQueues, bindless: &mut Bindless, lane: Lane, completed: u64) -> usize {
    let i = lane.index();
    let mut slots: ArrayVec<u32, SLOT_CHUNK> = ArrayVec::new();
    let mut n = 0usize;
    while let Some(&(at, d)) = q.lanes[i].front() {
        if at > completed {
            break;
        }
        q.lanes[i].pop_front();
        n += 1;
        match d {
            Dead::BindlessSlot(slot) => {
                if slots.is_full() {
                    recycle_slots(sh, bindless, &slots);
                    slots.clear();
                }
                slots.push(slot);
            }
            Dead::Doomed(id) => q.doomed.push(id),
            other => {
                // a slot naming this view must stop naming it before the view goes
                if !slots.is_empty() {
                    recycle_slots(sh, bindless, &slots);
                    slots.clear();
                }
                free(sh, other);
            }
        }
    }
    if !slots.is_empty() {
        recycle_slots(sh, bindless, &slots);
    }
    let _ = q.books[i].note_freed(n as u64);
    n
}

/// Frees everything (close, GPU idle or lost). Bindless slots return to the free list unwritten: nothing
/// samples them again before the set is destroyed or rewritten.
pub(crate) fn retire_all(sh: &Shared, q: &mut RetireQueues, bindless: &mut Bindless) {
    for i in 0..LANES {
        let mut n = 0u64;
        while let Some((_, d)) = q.lanes[i].pop_front() {
            n += 1;
            match d {
                Dead::BindlessSlot(slot) => bindless.free.push(slot),
                // still in the buffer table, which [`close_buffers`] empties
                Dead::Doomed(_) => {}
                other => free(sh, other),
            }
        }
        let _ = q.books[i].note_freed(n);
    }
}

/// Rewrites `slots` to the zero texel with the nearest sampler (update-after-bind: legal while the set is bound
/// by pending work that no longer samples them) and frees them.
fn recycle_slots(sh: &Shared, bindless: &mut Bindless, slots: &[u32]) {
    if bindless.set != vk::DescriptorSet::null() && bindless.zero_view != vk::ImageView::null() {
        let info = [vk::DescriptorImageInfo {
            sampler: bindless.nearest,
            image_view: bindless.zero_view,
            image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        }];
        let mut writes: ArrayVec<vk::WriteDescriptorSet<'_>, SLOT_CHUNK> = ArrayVec::new();
        for &s in slots {
            writes.push(
                vk::WriteDescriptorSet::default()
                    .dst_set(bindless.set)
                    .dst_binding(0)
                    .dst_array_element(s)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&info),
            );
        }
        // SAFETY: every write names the live bindless set and slots below its capacity (checked at unbind); `info`
        // outlives the call.
        unsafe { sh.gpu.device.update_descriptor_sets(&writes, &[]) };
    }
    bindless.free.extend_from_slice(slots);
}

/// Frees one object now. Precondition: no pending or recorded submit reaches it.
pub(crate) fn free(sh: &Shared, d: Dead) {
    interlude::let_go(sh, match d {
        Dead::Image(i, _) => i.as_raw(),
        Dead::View(v) => v.as_raw(),
        Dead::Sampler(s) => s.as_raw(),
        Dead::Pipeline(p) => p.as_raw(),
        _ => 0,
    });
    let dev = &sh.gpu.device;
    // SAFETY (every arm): the caller guarantees the object is unreachable from the GPU, and each handle is freed
    // once (a `Dead` entry is pushed once, by the owner that removed it from its table).
    unsafe {
        match d {
            Dead::Buffer(b, a) => sh.gpu.vma.destroy_buffer(b, a),
            Dead::Image(img, Some(a)) => sh.gpu.vma.destroy_image(img, a),
            Dead::Image(img, None) => dev.destroy_image(img, None),
            Dead::View(v) => dev.destroy_image_view(v, None),
            Dead::Memory(a) => sh.gpu.vma.free(a),
            Dead::Sampler(s) => dev.destroy_sampler(s, None),
            Dead::Pipeline(p) => dev.destroy_pipeline(p, None),
            Dead::Layout(l) => dev.destroy_pipeline_layout(l, None),
            Dead::SetLayout(l) => dev.destroy_descriptor_set_layout(l, None),
            Dead::Pool(p) => dev.destroy_descriptor_pool(p, None),
            Dead::Module(m) => dev.destroy_shader_module(m, None),
            Dead::BindlessSlot(_) | Dead::Doomed(_) => {}
        }
    }
}

/// Where a destroyed buffer past its stamp waits next, or `None` when nothing can reach it any more. While a
/// list is being recorded or held for the present (`unstamped`: either may name it and has no stamp yet) it
/// waits for the next graphics submit, `free`; one a later list used (`last`) waits for that list; one a first
/// fill wrote on the transfer queue (`shipped`) waits for that lane, which no graphics stamp stands for.
fn doomed_wait(unstamped: bool, free: u64, last: u64, graphics_done: u64, shipped: u64, transfer_done: u64) -> Option<(Lane, u64)> {
    if unstamped {
        return Some((Lane::Graphics, free.max(last)));
    }
    if last > graphics_done {
        return Some((Lane::Graphics, last));
    }
    if shipped > transfer_done {
        return Some((Lane::Transfer, shipped));
    }
    None
}

/// Frees the destroyed buffers [`retire`] found past their stamp, each leaving its table only now; one a list
/// or a transfer-queue fill may still reach goes back on the queue it waits for ([`doomed_wait`]). `completed`
/// is the graphics lane's.
pub(crate) fn bury(sh: &Shared, b: &mut Backend, completed: u64) {
    while let Some(id) = b.res.retire.doomed.pop() {
        let Some((last, shipped)) = b.res.buffers.get(id.0).map(|x| (x.last_use, x.shipped_at)) else {
            continue;
        };
        let unstamped = b.exec.record.recording || b.exec.record.holds();
        let transfer_done = b.dev.sync.completed[Lane::Transfer.index()];
        if let Some((lane, at)) = doomed_wait(unstamped, sync::free_stamp(b), last, completed, shipped, transfer_done) {
            b.res.retire.push(lane, at, Dead::Doomed(id));
            continue;
        }
        let Some(buf) = b.res.buffers.remove(id.0) else {
            continue;
        };
        // sets made for lists that named it after the destroy go with it
        crate::pipeline::set_cache::invalidate_object(b, vk::Handle::as_raw(buf.buffer));
        crate::execute::barriers::forget_buffer(b, id);
        sh.gpu.vma.destroy_buffer(buf.buffer, buf.alloc);
    }
}

/// Frees every buffer still in its table, destroyed or not (close; the GPU is idle or lost).
pub(crate) fn close_buffers(sh: &Shared, b: &mut Backend) {
    b.res.retire.doomed.clear();
    let mut ids = Vec::new();
    b.res.buffers.ids_into(&mut ids);
    for id in ids {
        if let Some(buf) = b.res.buffers.remove(id) {
            sh.gpu.vma.destroy_buffer(buf.buffer, buf.alloc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_stamp_is_raised_so_each_lane_stays_ordered() {
        let mut q = RetireQueues::new();
        q.push(Lane::Graphics, 5, Dead::BindlessSlot(1));
        q.push(Lane::Graphics, 3, Dead::BindlessSlot(2));
        q.push(Lane::Transfer, 1, Dead::BindlessSlot(3));
        let g: alloc::vec::Vec<u64> = q.lanes[Lane::Graphics.index()].iter().map(|e| e.0).collect();
        assert_eq!(g, [5, 5]);
        assert_eq!(q.outstanding(Lane::Transfer), 1);
        assert_eq!(q.outstanding(Lane::Async), 0);
    }

    #[test]
    fn a_destroyed_buffer_waits_for_whatever_may_still_reach_it() {
        // nothing names it and both lanes are past it: freed
        assert_eq!(doomed_wait(false, 9, 4, 4, 0, 0), None);
        assert_eq!(doomed_wait(false, 9, 4, 6, 3, 3), None);
        // a list being recorded or held has no stamp yet: behind the next submit, or its own later use
        assert_eq!(doomed_wait(true, 9, 4, 6, 0, 0), Some((Lane::Graphics, 9)));
        assert_eq!(doomed_wait(true, 9, 12, 6, 0, 0), Some((Lane::Graphics, 12)));
        // a later list used it
        assert_eq!(doomed_wait(false, 9, 7, 6, 0, 0), Some((Lane::Graphics, 7)));
        // a first fill on the transfer queue still writes it, though every graphics list is done
        assert_eq!(doomed_wait(false, 9, 4, 6, 5, 4), Some((Lane::Transfer, 5)));
        // the graphics wait comes first; the transfer one is asked again once it passed
        assert_eq!(doomed_wait(false, 9, 7, 6, 5, 4), Some((Lane::Graphics, 7)));
    }
}
