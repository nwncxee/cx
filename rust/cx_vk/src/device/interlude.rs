//! The thread that keeps a waiting picture moving while the game thread is busy: a load stops the game's frames for up to
//! seconds, and the last one it drew would stand still that long.
//!
//! A frame that shows such a picture gives its [`Look`] ([`show`]): one fullscreen draw with a uniform block, four of whose
//! floats follow the clock. Once that frame is presented ([`presented`]) and no other follows within [`GAP_MS`], the thread
//! draws the look onto window images of its own, [`STEP_MS`] apart, until the game thread is back ([`rest`]).
//!
//! **The game thread never waits for the picture**, save for the one call the thread may be inside. The queues and the
//! swapchain take one caller at a time, under [`Shared::graphics`]: the thread takes the lock only when it is free, asks
//! the window for an image without waiting, and records and submits nothing it was not given one for.
//!
//! It draws with the game thread's images, samplers and pipeline. Whatever frees one of them asks [`let_go`] first.

use alloc::sync::Arc;
use arrayvec::ArrayVec;
use ash::vk;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use cx_core::graphics::vk::barriers::ACQUIRE_STAGES;
use cx_host::platform::clock::{Sleeper, monotonic_ticks, tick_frequency};
use cx_host::platform::thread::{Joinable, Wake, Worker};
use cx_host::platform::window_wait::WindowMutex;

use crate::backend::{Backend, Shared};
use crate::device::pacer::{self, Shown};
use crate::device::present;
use crate::error::LineBuf;
use crate::pipeline::layout::{set0_type, UNIFORM_FIRST, UNIFORM_SLOTS};
use crate::toolchain::vma::{Allocation, MemoryUse};
use crate::types::{ImageId, PipelineId, SamplerId};

/// How long after the last frame shown the game thread counts as busy: past a frame at 60 a second, short of two.
const GAP_MS: i64 = 25;
/// The time between the thread's own frames: a little over a refresh at 60 a second, so that they never queue up at the
/// window and leave the game thread's next acquire waiting for one to be shown.
const STEP_MS: i64 = 17;
/// Frames of the thread's the GPU may still be drawing; with this many it lets a turn go by.
const SLOTS: usize = 3;
/// Images a look samples at most, and the bytes its block holds at most.
pub const MAX_IMAGES: usize = 4;
pub const MAX_BLOCK: usize = 512;
/// Window images a chain has at most here; a chain of more gets no interlude.
const MAX_CHAIN: usize = 8;
/// Objects of the game thread's a look names: each image with its view and sampler, and the pipeline.
const NAMES: usize = MAX_IMAGES * 3 + 1;
/// The longest wait for the thread's last frames on the GPU.
const DRAIN_NS: u64 = 1_000_000_000;

/// The four terms that follow the clock: what they were, and the seconds since.
pub type Advance = fn([f32; 4], f32) -> [f32; 4];

/// What a frame shows while it waits.
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    /// Draws three vertices into one colour target in the screen's format, with no depth target.
    pub pipeline: PipelineId,
    /// Bindings 0 up.
    pub images: &'a [(ImageId, SamplerId)],
    /// The uniform slot the block is read at.
    pub slot: u32,
    pub block: &'a [u8],
    /// Where in the block the four moving terms are, what they are now, and how they go on.
    pub at: usize,
    pub terms: [f32; 4],
    pub advance: Advance,
}

/// A look the frame being drawn gave, until that frame is presented.
pub(crate) struct Pending {
    pipeline: PipelineId,
    images: ArrayVec<(ImageId, SamplerId), MAX_IMAGES>,
    slot: u32,
    block: ArrayVec<u8, MAX_BLOCK>,
    moving: Moving,
}

/// The terms at `since` ticks.
#[derive(Clone, Copy, Debug)]
struct Moving {
    at: usize,
    terms: [f32; 4],
    since: i64,
    advance: Advance,
}

impl Moving {
    /// Writes the terms as they are at `now` into `block`.
    fn put(&self, block: &mut [u8], now: i64) {
        let dt = (now.saturating_sub(self.since).max(0) as f64 / tick_frequency().max(1) as f64) as f32;
        if let Some(to) = block.get_mut(self.at..self.at + 16) {
            to.copy_from_slice(bytemuck::bytes_of(&(self.advance)(self.terms, dt)));
        }
    }
}

#[derive(Clone, Copy)]
struct WindowImage {
    image: vk::Image,
    view: vk::ImageView,
    /// What its present waits.
    ready: vk::Semaphore,
}

/// A look in the thread's hands: everything it draws with, as handles.
struct Showing {
    chain: vk::SwapchainKHR,
    /// Where the chain is presented.
    queue: vk::Queue,
    images: ArrayVec<WindowImage, MAX_CHAIN>,
    extent: vk::Extent2D,
    flip: bool,
    pipeline: vk::Pipeline,
    dyn_blend: bool,
    layout: vk::PipelineLayout,
    dyn_ubos: usize,
    block: ArrayVec<u8, MAX_BLOCK>,
    moving: Moving,
}

#[derive(Clone, Copy)]
struct Slot {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    acquired: vk::Semaphore,
    /// The value its last submit signals.
    done: u64,
}

/// The look's images as the set names them.
type Bound = ArrayVec<(vk::ImageView, vk::ImageLayout, vk::Sampler), MAX_IMAGES>;

/// The thread's own objects.
struct Made {
    slots: [Slot; SLOTS],
    next: usize,
    timeline: vk::Semaphore,
    sent: u64,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    /// What `set` names, and the uniform slot it has the buffer at.
    bound: Option<(Bound, u32)>,
    buffer: vk::Buffer,
    memory: Allocation,
}

/// What came of the thread's frames since the last report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tally {
    shown: u32,
    /// The longest the window went without a new frame, in ticks.
    gap: i64,
    /// How long its frames held the queue, in all and the longest, in ticks: the most the game thread can have waited there.
    held: i64,
    longest: i64,
}

#[derive(Default)]
struct Body {
    made: Option<Made>,
    showing: Option<Showing>,
    /// Ticks when a frame last reached the window, the game's or the thread's.
    last: i64,
    /// Ticks before which the thread leaves the window alone.
    due: i64,
    /// A window image was taken and never presented: the thread's semaphores are not to be used again.
    broken: bool,
    tally: Tally,
}

/// What the game thread and the interlude's share.
pub(crate) struct Interlude {
    dev: ash::Device,
    swapchain: Option<ash::khr::swapchain::Device>,
    eds3: Option<ash::ext::extended_dynamic_state3::Device>,
    /// The graphics queue, which draws its frames.
    queue: vk::Queue,
    mesh_stages: u64,
    graphics: Arc<WindowMutex<()>>,
    /// `showing` is set; read before the lock is taken.
    on: AtomicBool,
    quit: AtomicBool,
    /// Every object of the game thread's the set or the last look names.
    names: [AtomicU64; NAMES],
    /// Ticks the game thread has waited for the thread to leave a frame.
    waited: AtomicI64,
    /// The thread holds it across a present, which on Windows may wait for the game thread to answer the window.
    body: WindowMutex<Body>,
    work: Wake,
}

/// The game thread's side.
#[derive(Default)]
pub struct InterludeState {
    thread: Option<Joinable>,
    /// It cannot run on this device (said once), or lost a window image.
    refused: bool,
    /// A look was given since the last report.
    ran: bool,
    pending: Option<Pending>,
}

fn ticks(ms: i64) -> i64 {
    ms.saturating_mul(tick_frequency()) / 1000
}

fn ms(ticks: i64) -> f64 {
    ticks as f64 * 1000.0 / tick_frequency().max(1) as f64
}

/// When the thread may show its next frame after one that held the queue for `held` ticks: a window that makes a present
/// wait is asked less often, so that the game thread finds the queue free.
fn next_due(now: i64, step: i64, held: i64) -> i64 {
    now + step.max(held.saturating_mul(2))
}

impl Interlude {
    pub(crate) fn new(gpu: &crate::backend::Gpu, graphics: Arc<WindowMutex<()>>) -> Arc<Self> {
        let s = Arc::new(Self {
            dev: gpu.device.clone(),
            swapchain: gpu.ext.swapchain.clone(),
            eds3: gpu.ext.eds3.clone(),
            queue: gpu.queues.graphics.queue,
            mesh_stages: gpu.mesh_stages,
            graphics,
            on: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            names: [const { AtomicU64::new(0) }; NAMES],
            waited: AtomicI64::new(0),
            body: WindowMutex::new(Body::default()),
            work: Wake::new(),
        });
        s.work.init();
        s.body.init();
        s
    }

    /// Takes the look away; the thread is out of the queue and the chain when this returns.
    fn take_back(&self) {
        if !self.on.load(Ordering::Acquire) {
            return;
        }
        let t0 = monotonic_ticks();
        self.body.lock().showing = None;
        self.on.store(false, Ordering::Release);
        self.waited.fetch_add(monotonic_ticks() - t0, Ordering::Relaxed);
    }

    /// Waits until the GPU has drawn every frame of the thread's.
    fn drain(&self, m: &Made) {
        let (sems, values) = ([m.timeline], [m.sent]);
        let wi = vk::SemaphoreWaitInfo::default().semaphores(&sems).values(&values);
        // SAFETY: `wi` points at one live timeline semaphore and its value, both alive across the call. A loss or a timeout
        // leaves nothing better to wait for.
        let _ = unsafe { self.dev.wait_semaphores(&wi, DRAIN_NS) };
    }

    /// One frame, or none when the window, the queue or the GPU is not free for it. False when the look must go: the window
    /// changed under it, or a call was refused.
    fn frame(&self, b: &mut Body, now: i64) -> bool {
        let (Some(sc), Some(m), Some(s)) = (self.swapchain.as_ref(), b.made.as_mut(), b.showing.as_ref()) else { return false };
        // a turn that shows nothing asks again soon
        b.due = now + ticks(2);
        // SAFETY: a live timeline semaphore of this device.
        let Ok(done) = (unsafe { self.dev.get_semaphore_counter_value(m.timeline) }) else { return false };
        let slot = m.slots[m.next];
        if slot.done > done {
            return true;
        }
        let Some(one) = self.graphics.try_lock() else { return true };
        // SAFETY: the lock makes this the chain's only caller; the slot's semaphore is unsignalled, since the submit that
        // waited it has finished.
        let index = match unsafe { sc.acquire_next_image(s.chain, 0, slot.acquired, vk::Fence::null()) } {
            Ok((i, _)) => i,
            Err(vk::Result::NOT_READY | vk::Result::TIMEOUT) => {
                b.due = now + ticks(4);
                return true;
            }
            Err(_) => return false,
        };
        // from here on the image is owed a present
        b.broken = true;
        let Some(w) = s.images.get(index as usize) else { return false };
        let value = m.sent + 1;
        if self.record(&slot, s, m, w, now).is_err() || self.submit(&slot, w.ready, m.timeline, value).is_err() {
            return false;
        }
        b.broken = false;
        m.sent = value;
        m.slots[m.next].done = value;
        m.next = (m.next + 1) % SLOTS;
        let shown = Shown { image: index, ready: w.ready, present_id: 0 };
        // SAFETY: the lock makes this the queue's and the chain's only caller; the image was just acquired, and the submit
        // above signals its `ready`.
        let r = unsafe { present::queue_image(sc, s.queue, s.chain, &shown) };
        drop(one);
        let end = monotonic_ticks();
        b.tally.shown += 1;
        b.tally.gap = b.tally.gap.max(end - b.last);
        b.tally.held += end - now;
        b.tally.longest = b.tally.longest.max(end - now);
        b.last = end;
        b.due = next_due(now, ticks(STEP_MS), end - now);
        matches!(r, vk::Result::SUCCESS | vk::Result::SUBOPTIMAL_KHR)
    }

    fn record(&self, slot: &Slot, s: &Showing, m: &Made, w: &WindowImage, now: i64) -> Result<(), vk::Result> {
        let (dev, cmd) = (&self.dev, slot.cmd);
        let mut block = s.block.clone();
        s.moving.put(&mut block, now);
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent: s.extent };
        let (vw, vh) = (s.extent.width as f32, s.extent.height as f32);
        let viewport = vk::Viewport {
            x: 0.0,
            y: if s.flip { vh } else { 0.0 },
            width: vw,
            height: if s.flip { -vh } else { vh },
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let shaders = vk::PipelineStageFlags2::VERTEX_SHADER | vk::PipelineStageFlags2::FRAGMENT_SHADER;
        let on_buffer = |from: (vk::PipelineStageFlags2, vk::AccessFlags2), to: (vk::PipelineStageFlags2, vk::AccessFlags2)| {
            [vk::BufferMemoryBarrier2::default()
                .src_stage_mask(from.0)
                .src_access_mask(from.1)
                .dst_stage_mask(to.0)
                .dst_access_mask(to.1)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .buffer(m.buffer)
                .size(vk::WHOLE_SIZE)]
        };
        // the stage vkCmdUpdateBuffer runs in
        let fill = (vk::PipelineStageFlags2::CLEAR, vk::AccessFlags2::TRANSFER_WRITE);
        let read = on_buffer((shaders, vk::AccessFlags2::NONE), fill);
        let wrote = on_buffer(fill, (shaders, vk::AccessFlags2::UNIFORM_READ));
        let target = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        let open = [present::layout_barrier(self.mesh_stages, w.image, vk::ImageLayout::UNDEFINED, target, true)];
        let shut = [present::layout_barrier(self.mesh_stages, w.image, target, vk::ImageLayout::PRESENT_SRC_KHR, false)];
        let color = [vk::RenderingAttachmentInfo::default()
            .image_view(w.view)
            .image_layout(target)
            .load_op(vk::AttachmentLoadOp::DONT_CARE)
            .store_op(vk::AttachmentStoreOp::STORE)];
        let pass = vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&color);
        let offsets = [0u32; UNIFORM_SLOTS as usize];
        let begin = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: the slot's last submit has finished, so its pool is idle, and only this thread records into it. Every handle
        // of the look lives while it is shown (`let_go`), every array across its call. The block fits the buffer and is whole
        // words (`show`), and the pipeline takes exactly these states as dynamic.
        unsafe {
            dev.reset_command_pool(slot.pool, vk::CommandPoolResetFlags::empty())?;
            dev.begin_command_buffer(cmd, &begin)?;
            dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().buffer_memory_barriers(&read));
            dev.cmd_update_buffer(cmd, m.buffer, 0, &block);
            dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().buffer_memory_barriers(&wrote).image_memory_barriers(&open));
            dev.cmd_begin_rendering(cmd, &pass);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, s.pipeline);
            dev.cmd_set_viewport(cmd, 0, &[viewport]);
            dev.cmd_set_scissor(cmd, 0, &[area]);
            dev.cmd_set_depth_bias(cmd, 0.0, 0.0, 0.0);
            dev.cmd_set_depth_bias_enable(cmd, false);
            dev.cmd_set_cull_mode(cmd, vk::CullModeFlags::NONE);
            dev.cmd_set_front_face(cmd, vk::FrontFace::COUNTER_CLOCKWISE);
            dev.cmd_set_depth_test_enable(cmd, false);
            dev.cmd_set_depth_write_enable(cmd, false);
            dev.cmd_set_depth_compare_op(cmd, vk::CompareOp::ALWAYS);
            if let Some(e3) = self.eds3.as_ref().filter(|_| s.dyn_blend) {
                e3.cmd_set_color_blend_enable(cmd, 0, &[vk::FALSE]);
                e3.cmd_set_color_blend_equation(cmd, 0, &[vk::ColorBlendEquationEXT::default()]);
                e3.cmd_set_color_write_mask(cmd, 0, &[vk::ColorComponentFlags::RGBA]);
            }
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, s.layout, 0, &[m.set], &offsets[..s.dyn_ubos]);
            dev.cmd_draw(cmd, 3, 1, 0, 0);
            dev.cmd_end_rendering(cmd);
            dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&shut));
            dev.end_command_buffer(cmd)
        }
    }

    fn submit(&self, slot: &Slot, ready: vk::Semaphore, timeline: vk::Semaphore, value: u64) -> Result<(), vk::Result> {
        let waits = [vk::SemaphoreSubmitInfo::default().semaphore(slot.acquired).stage_mask(vk::PipelineStageFlags2::from_raw(ACQUIRE_STAGES))];
        let all = vk::PipelineStageFlags2::ALL_COMMANDS;
        let signals = [
            vk::SemaphoreSubmitInfo::default().semaphore(ready).stage_mask(all),
            vk::SemaphoreSubmitInfo::default().semaphore(timeline).value(value).stage_mask(all),
        ];
        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(slot.cmd)];
        let info = vk::SubmitInfo2::default().wait_semaphore_infos(&waits).command_buffer_infos(&cmds).signal_semaphore_infos(&signals);
        // SAFETY: the caller holds the queue's lock; the arrays live across the call, and the command buffer was just recorded.
        unsafe { self.dev.queue_submit2(self.queue, core::slice::from_ref(&info), vk::Fence::null()) }
    }
}

impl Worker for Interlude {
    fn run(&self) {
        let sleeper = Sleeper::new();
        while !self.quit.load(Ordering::Acquire) {
            if !self.on.load(Ordering::Acquire) {
                self.work.wait(1000);
                continue;
            }
            let due = {
                let mut b = self.body.lock_off_window();
                let now = monotonic_ticks();
                if b.showing.is_some() && now >= b.due && !self.frame(&mut b, now) {
                    b.showing = None;
                    self.on.store(false, Ordering::Release);
                }
                b.due
            };
            sleeper.until(due);
        }
    }
}

// ---- the game thread's side ----

/// The thread runs and has what it draws with, made on the first ask so that no load waits for it. False when this device
/// cannot have it.
pub(crate) fn ready(sh: &Shared, b: &mut Backend) -> bool {
    if b.dev.interlude.refused {
        return false;
    }
    if b.dev.interlude.thread.is_some() {
        return true;
    }
    if sh.interlude.swapchain.is_none() {
        return false;
    }
    let why = match make(sh, b) {
        Ok(m) => {
            sh.interlude.body.lock().made = Some(m);
            b.dev.interlude.thread = Joinable::spawn_worker(b"cx-interlude\0", sh.interlude.clone());
            if b.dev.interlude.thread.is_some() {
                return true;
            }
            destroy(sh);
            vk::Result::ERROR_UNKNOWN
        }
        Err(r) => r,
    };
    b.dev.interlude.refused = true;
    let mut l = LineBuf::new();
    let _ = write!(l, "VkBackend: no interlude thread ({why:?}) -- a waiting picture stands still while the game is busy");
    cx_host::runtime::log::global_always(l.as_str());
    false
}

fn make(sh: &Shared, b: &Backend) -> Result<Made, vk::Result> {
    let dev = &sh.gpu.device;
    let null = Slot { pool: vk::CommandPool::null(), cmd: vk::CommandBuffer::null(), acquired: vk::Semaphore::null(), done: 0 };
    let info = vk::BufferCreateInfo::default()
        .size(MAX_BLOCK as u64)
        .usage(vk::BufferUsageFlags::UNIFORM_BUFFER | vk::BufferUsageFlags::TRANSFER_DST);
    let (buffer, memory, _) = sh.gpu.vma.create_buffer(&info, &MemoryUse { preferred: vk::MemoryPropertyFlags::DEVICE_LOCAL, priority: 0.5, ..MemoryUse::default() })?;
    let mut m = Made {
        slots: [null; SLOTS],
        next: 0,
        timeline: vk::Semaphore::null(),
        sent: 0,
        pool: vk::DescriptorPool::null(),
        set: vk::DescriptorSet::null(),
        bound: None,
        buffer,
        memory,
    };
    let r = fill(dev, sh.gpu.queues.graphics.family, b, &mut m);
    if let Err(r) = r {
        unmake(sh, &m);
        return Err(r);
    }
    Ok(m)
}

fn fill(dev: &ash::Device, family: u32, b: &Backend, m: &mut Made) -> Result<(), vk::Result> {
    let sizes = crate::pipeline::set_cache::pool_sizes_for(b.pipe.layouts.dyn_ubos, 1);
    let layouts = [b.pipe.layouts.set0];
    let mut kind = vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
    // SAFETY: every create info and what it points at lives across its call; the pool holds one set of `set0`.
    unsafe {
        m.timeline = dev.create_semaphore(&vk::SemaphoreCreateInfo::default().push_next(&mut kind), None)?;
        m.pool = dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&sizes), None)?;
        let ai = vk::DescriptorSetAllocateInfo::default().descriptor_pool(m.pool).set_layouts(&layouts);
        m.set = dev.allocate_descriptor_sets(&ai)?.first().copied().unwrap_or_default();
        for s in &mut m.slots {
            let ci = vk::CommandPoolCreateInfo::default().flags(vk::CommandPoolCreateFlags::TRANSIENT).queue_family_index(family);
            s.pool = dev.create_command_pool(&ci, None)?;
            s.acquired = dev.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
            let ai = vk::CommandBufferAllocateInfo::default().command_pool(s.pool).command_buffer_count(1);
            s.cmd = dev.allocate_command_buffers(&ai)?.first().copied().unwrap_or_default();
        }
    }
    Ok(())
}

fn unmake(sh: &Shared, m: &Made) {
    let dev = &sh.gpu.device;
    // SAFETY: the GPU is done with all of it (the callers' precondition); a null handle is ignored.
    unsafe {
        for s in &m.slots {
            dev.destroy_command_pool(s.pool, None);
            dev.destroy_semaphore(s.acquired, None);
        }
        dev.destroy_semaphore(m.timeline, None);
        dev.destroy_descriptor_pool(m.pool, None);
    }
    sh.gpu.vma.destroy_buffer(m.buffer, m.memory);
}

/// The frame being drawn shows `look`, whole: should the next one be long in coming, the thread goes on with it. A look past
/// what the thread holds is left out.
pub(crate) fn show(b: &mut Backend, look: &Look<'_>) {
    b.dev.interlude.pending = None;
    if b.dev.interlude.refused || b.dev.interlude.thread.is_none() || look.block.len() % 4 != 0 || look.at + 16 > look.block.len() || look.slot >= UNIFORM_SLOTS {
        return;
    }
    let (mut images, mut block) = (ArrayVec::new(), ArrayVec::new());
    if images.try_extend_from_slice(look.images).is_err() || block.try_extend_from_slice(look.block).is_err() {
        return;
    }
    let moving = Moving { at: look.at, terms: look.terms, since: monotonic_ticks(), advance: look.advance };
    b.dev.interlude.pending = Some(Pending { pipeline: look.pipeline, images, slot: look.slot, block, moving });
}

/// The frame is at the window (`ok`) or was dropped: the thread may take over from one that gave a look, and what it did is
/// said at the first after it that gave none.
pub(crate) fn presented(sh: &Shared, b: &mut Backend, ok: bool) {
    let it = &sh.interlude;
    let now = monotonic_ticks();
    if b.dev.interlude.ran {
        let mut body = it.body.lock();
        if ok {
            body.tally.gap = body.tally.gap.max(now - body.last);
            body.last = now;
        }
        body.due = now + ticks(GAP_MS);
    }
    let Some(p) = b.dev.interlude.pending.take() else {
        if ok && core::mem::take(&mut b.dev.interlude.ran) {
            report(sh);
        }
        return;
    };
    if !ok || sh.is_lost() || pacer::busy(b) {
        return;
    }
    let Some((s, bound, names)) = resolve(sh, b, p.pipeline, &p) else { return };
    let mut guard = it.body.lock();
    let body = &mut *guard;
    let Some(m) = body.made.as_mut() else { return };
    let want = (bound, p.slot);
    if m.bound.as_ref() != Some(&want) {
        // the frames that read the set as it was are long drawn: a look changes with an area
        it.drain(m);
        write_set(sh, b, m, &want);
        m.bound = Some(want);
    }
    for (to, n) in it.names.iter().zip(names) {
        to.store(n, Ordering::Release);
    }
    (body.last, body.due) = (now, now + ticks(GAP_MS));
    body.showing = Some(s);
    b.dev.interlude.ran = true;
    it.on.store(true, Ordering::Release);
    it.work.post();
}

/// The look as handles, with what its set binds and every object it names. `None` when an object is gone, an image is not
/// readable where the frame left it, or the window is not one the thread can draw.
fn resolve(sh: &Shared, b: &Backend, pipeline: PipelineId, p: &Pending) -> Option<(Showing, Bound, [u64; NAMES])> {
    let (mut bound, mut names) = (Bound::new(), [0u64; NAMES]);
    for (k, &(id, sampler)) in p.images.iter().enumerate() {
        let i = b.res.images.get(id.0)?;
        if !readable(i.layout) || i.view == vk::ImageView::null() {
            return None;
        }
        let s = if sampler.is_null() { crate::pipeline::set_cache::nearest(b) } else { b.res.samplers.get(sampler.0)?.sampler };
        bound.push((i.view, i.layout, s));
        names[k * 3..k * 3 + 3].copy_from_slice(&[raw(i.image), raw(i.view), raw(s)]);
    }
    let made = b.pipe.pipelines.get(pipeline.0)?;
    let handle = crate::pipeline::pipeline::handle(b, pipeline)?;
    names[NAMES - 1] = raw(handle);
    let swap = &b.dev.swap;
    if swap.swapchain == vk::SwapchainKHR::null() || swap.stale || swap.ids.len() > MAX_CHAIN || made.desc.targets.colors[0] != swap.fmt as u8 {
        return None;
    }
    let mut images = ArrayVec::new();
    for (id, &ready) in swap.ids.iter().zip(&swap.present_sems) {
        let i = b.res.images.get(id.0)?;
        images.push(WindowImage { image: i.image, view: i.view, ready });
    }
    let flip = swap.ids.first().is_some_and(|id| crate::resources::images::flip_height(b, *id) != 0);
    let layouts = &b.pipe.layouts;
    let s = Showing {
        chain: swap.swapchain,
        queue: swap.queue(sh.gpu.queues.graphics).queue,
        images,
        extent: swap.extent,
        flip,
        pipeline: handle,
        dyn_blend: made.dyn_blend,
        layout: layouts.graphics,
        dyn_ubos: layouts.dyn_ubos.min(UNIFORM_SLOTS) as usize,
        block: p.block.clone(),
        moving: p.moving,
    };
    Some((s, bound, names))
}

fn readable(l: vk::ImageLayout) -> bool {
    use vk::ImageLayout as L;
    matches!(l, L::SHADER_READ_ONLY_OPTIMAL | L::DEPTH_READ_ONLY_OPTIMAL | L::DEPTH_STENCIL_READ_ONLY_OPTIMAL)
}

fn raw<T: vk::Handle>(h: T) -> u64 {
    h.as_raw()
}

fn write_set(sh: &Shared, b: &Backend, m: &Made, (bound, slot): &(Bound, u32)) {
    let images: ArrayVec<[vk::DescriptorImageInfo; 1], MAX_IMAGES> = bound
        .iter()
        .map(|&(image_view, image_layout, sampler)| [vk::DescriptorImageInfo { sampler, image_view, image_layout }])
        .collect();
    let block = [vk::DescriptorBufferInfo { buffer: m.buffer, offset: 0, range: MAX_BLOCK as u64 }];
    let at = UNIFORM_FIRST + slot;
    let kind = set0_type(b.pipe.layouts.dyn_ubos, at).unwrap_or(vk::DescriptorType::UNIFORM_BUFFER);
    let mut writes: ArrayVec<vk::WriteDescriptorSet<'_>, { MAX_IMAGES + 1 }> = ArrayVec::new();
    writes.push(vk::WriteDescriptorSet::default().dst_set(m.set).dst_binding(at).descriptor_type(kind).buffer_info(&block));
    for (k, i) in images.iter().enumerate() {
        let w = vk::WriteDescriptorSet::default().dst_set(m.set).dst_binding(k as u32);
        writes.push(w.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER).image_info(i));
    }
    // SAFETY: the set is the thread's own, no submit that reads it is pending (the caller drained them) and none is being
    // recorded (the caller holds the body); the infos live across the call and name live objects.
    unsafe { sh.gpu.device.update_descriptor_sets(&writes, &[]) };
}

/// The game thread draws again, or the window or the device's work is about to be taken from under the thread: it shows
/// nothing more until the next look is presented, and is inside no call when this returns.
pub(crate) fn rest(sh: &Shared, b: &mut Backend) {
    let it = &sh.interlude;
    it.take_back();
    if b.dev.interlude.ran && !b.dev.interlude.refused && it.body.lock().broken {
        // the image it holds comes back with a new chain
        b.dev.interlude.refused = true;
        b.dev.swap.stale = true;
    }
}

/// `handle` is about to be freed: when the thread's set or look names it, the look goes and the GPU is done with it first.
pub(crate) fn let_go(sh: &Shared, handle: u64) {
    let it = &sh.interlude;
    if handle == 0 || !it.names.iter().any(|n| n.load(Ordering::Acquire) == handle) {
        return;
    }
    it.take_back();
    let mut body = it.body.lock();
    if let Some(m) = body.made.as_mut() {
        it.drain(m);
        m.bound = None;
    }
    for n in &it.names {
        n.store(0, Ordering::Release);
    }
}

/// Says what the thread did since the last report, if anything.
fn report(sh: &Shared) {
    let it = &sh.interlude;
    let t = core::mem::take(&mut it.body.lock().tally);
    let waited = it.waited.swap(0, Ordering::Relaxed);
    if t.shown == 0 {
        return;
    }
    let mut l = LineBuf::new();
    let _ = write!(
        l,
        "VkBackend: {} frame(s) shown while the game was busy, none more than {:.0} ms after the last -- the game waited {:.2} ms for the thread, whose frames held the queue {:.2} ms in all and {:.2} ms at most",
        t.shown,
        ms(t.gap),
        ms(waited),
        ms(t.held),
        ms(t.longest)
    );
    cx_host::runtime::log::global_info(l.as_str());
}

/// Ends the thread. Close, before the device idles.
pub(crate) fn stop(sh: &Shared, b: &mut Backend) {
    rest(sh, b);
    b.dev.interlude.pending = None;
    if let Some(t) = b.dev.interlude.thread.take() {
        sh.interlude.quit.store(true, Ordering::Release);
        sh.interlude.work.post();
        t.join();
    }
    b.dev.interlude.refused = true;
}

/// Frees what the thread drew with. The thread has ended ([`stop`]) and the device is idle or lost.
pub(crate) fn destroy(sh: &Shared) {
    if let Some(m) = sh.interlude.body.lock().made.take() {
        unmake(sh, &m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terms_follow_the_clock_and_nothing_else_in_the_block_moves() {
        let m = Moving { at: 16, terms: [1.0, 2.0, 0.0, 4.0], since: 100, advance: |t, dt| [t[0] + dt, t[1], t[2], t[3]] };
        let mut block = [7u8; 48];
        m.put(&mut block, 100 + tick_frequency() / 2);
        assert_eq!(bytemuck::pod_read_unaligned::<[f32; 4]>(&block[16..32]), [1.5, 2.0, 0.0, 4.0]);
        assert!(block[..16].iter().chain(&block[32..]).all(|b| *b == 7));
        m.put(&mut block, 0);
        assert_eq!(bytemuck::pod_read_unaligned::<[f32; 4]>(&block[16..32])[0], 1.0, "a clock behind it moves nothing back");
        m.put(&mut block[..20], 200);
    }

    #[test]
    fn a_window_that_makes_a_present_wait_is_asked_less_often() {
        assert_eq!(next_due(1000, 16, 1), 1016);
        assert_eq!(next_due(1000, 16, 20), 1040);
    }

    #[test]
    fn the_thread_waits_longer_than_an_ordinary_frame() {
        assert!(GAP_MS * 60 > 1000 && GAP_MS * 60 < 2000, "past one frame at 60 a second, short of two");
        assert!(STEP_MS * 60 > 1000, "slower than the window shows them");
    }
}
