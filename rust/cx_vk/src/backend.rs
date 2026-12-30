//! The device object the C ABI hands out, its thread guard, and the per-slice state it owns.
//!
//! [`Device`] = [`Shared`] (any thread) + [`Backend`] (game thread only, behind [`Device::game`]). Teardown is
//! [`Device::close`] (stop, drain, wait idle) then [`Device::destroy`] (free); destroy closes first if needed.

use alloc::boxed::Box;
use alloc::sync::Arc;
use core::cell::UnsafeCell;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use ash::vk;
use cx_host::platform::clock::current_tid;
use cx_host::platform::image::sleep_ms;
use cx_host::platform::sync::SpinMutex;
use cx_host::platform::window_wait::WindowMutex;

use crate::error::{FaultLog, LineBuf, Outcome, Refusal};
use crate::types::{DeviceCaps, DeviceFeatures, OpenParams};
use crate::{device, execute, pipeline, resources, toolchain};

/// A hash map keyed with FxHash (`rustc-hash`) over `hashbrown`: every map in this crate.
pub(crate) type FxMap<K, V> = hashbrown::HashMap<K, V, rustc_hash::FxBuildHasher>;

/// A new empty [`FxMap`].
pub(crate) const fn fx_map<K, V>() -> FxMap<K, V> {
    hashbrown::HashMap::with_hasher(rustc_hash::FxBuildHasher)
}

/// Misuse (off-thread or re-entered calls) logged before the rest are only counted.
const LOGGED_MISUSE: u32 = 16;

/// The opened GPU: every handle and function table, immutable from open to teardown, so any thread may read
/// it. Built by `device::open::open`; torn down by `device::open::destroy_gpu` after every slice's
/// teardown. Queues are submitted to from the game thread only (Vulkan requires external queue sync); the graphics
/// queue and the one for pairs, which the pacer and the interlude use too, under [`Shared::graphics`].
pub struct Gpu {
    /// The instance-level entry, from the toolchain's loader.
    pub(crate) entry: ash::Entry,
    pub(crate) instance: ash::Instance,
    pub(crate) phys: vk::PhysicalDevice,
    pub(crate) device: ash::Device,
    pub(crate) queues: device::open::Queues,
    /// Extension function tables (`None` where the extension is not enabled).
    pub(crate) ext: device::open::ExtFns,
    pub(crate) vma: toolchain::vma::Allocator,
    pub(crate) props: device::probe::DeviceProps,
    pub(crate) caps: DeviceCaps,
    pub(crate) features: DeviceFeatures,
    /// The `VK_PIPELINE_STAGE_2_TASK/MESH_SHADER_BIT_EXT` bits when mesh shaders are on, else 0
    /// (`BarrierBatch::new`'s argument).
    pub(crate) mesh_stages: u64,
    /// D32F copies are recorded as blits (`cx_core` `vk_d32_copies_blit`).
    pub(crate) d32_copies_blit: bool,
}

/// The device state any thread may touch: the GPU, and the few cross-thread books, each behind its own lock.
pub struct Shared {
    pub(crate) gpu: Gpu,
    /// Pipeline link jobs, warm-compute batches and the pending pipeline-cache save (`pipeline::jobs`).
    pub(crate) jobs: SpinMutex<pipeline::jobs::JobBook>,
    /// The FSR/DoF prewarm slot a worker fills (`execute::upscale`).
    pub(crate) warm: SpinMutex<execute::upscale::WarmSlot>,
    /// The GPU breadcrumb the fault report reads (`device::fault`).
    pub(crate) crumb: device::fault::Crumb,
    /// Set once the device is lost (a submit, wait or present returned `ERROR_DEVICE_LOST`). Never cleared.
    pub(crate) lost: AtomicBool,
    /// Held across every call on the graphics queue, the queue pairs are presented on or the swapchain: the game thread,
    /// the pacer (`device::pacer`) and the interlude (`device::interlude`) all make them.
    pub(crate) graphics: Arc<WindowMutex<()>>,
    /// What draws while the game thread is busy.
    pub(crate) interlude: Arc<device::interlude::Interlude>,
    /// Worker calls inside right now ([`Shared::enter_worker`]).
    workers: AtomicU32,
    /// Teardown began: new worker calls refuse.
    closing: AtomicBool,
    /// Off-thread and re-entered game-thread calls, counted.
    misuse: AtomicU32,
}

impl Shared {
    /// Registers a worker call (any thread). `None` once teardown began: the caller refuses with
    /// [`Refusal::Closing`]. While a guard lives, [`Device::close`] waits.
    pub fn enter_worker(&self) -> Option<WorkerGuard<'_>> {
        // Count first, then check: close sets `closing` and then waits for the count, so either this call sees
        // `closing` or close sees the count (both SeqCst).
        self.workers.fetch_add(1, Ordering::SeqCst);
        if self.closing.load(Ordering::SeqCst) {
            self.workers.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(WorkerGuard { shared: self })
    }

    /// Has the device been lost? Any thread.
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    /// Off-thread and re-entered calls so far. Any thread.
    pub fn misuse(&self) -> u32 {
        self.misuse.load(Ordering::Relaxed)
    }

    fn note_misuse(&self, kind: Refusal, what: &str) {
        let n = self.misuse.fetch_add(1, Ordering::Relaxed);
        if n < LOGGED_MISUSE {
            let mut line = LineBuf::new();
            let why = if kind == Refusal::OffThread { "off its thread" } else { "re-entered" };
            let _ = write!(line, "VkBackend: {what} called {why} -- refused");
            if n + 1 == LOGGED_MISUSE {
                let _ = line.write_str(" (further misuse is only counted)");
            }
            cx_host::runtime::log::global_always(line.as_str());
        }
    }
}

/// A registered worker call; dropping it lets teardown proceed.
pub struct WorkerGuard<'a> {
    shared: &'a Shared,
}

impl Drop for WorkerGuard<'_> {
    fn drop(&mut self) {
        self.shared.workers.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The game-thread state, one sub-state per slice. Reached only through [`Device::game`].
pub struct Backend {
    /// `device`: present, sync/timeline, timing, latency, fault, stall, tally, labels.
    pub(crate) dev: device::DeviceState,
    /// `resources`: the id tables and every resource behind them, residency, transfer, retire.
    pub(crate) res: resources::ResourceState,
    /// `pipeline`: shaders, layouts, pipelines, libraries, the pipeline cache, descriptor sets.
    pub(crate) pipe: pipeline::PipelineState,
    /// `execute`: the recorder and its state cache, barriers, upscale and DoF.
    pub(crate) exec: execute::ExecState,
    pub(crate) faults: FaultLog,
    /// [`Device::close`] ran: everything but the drain and read-only queries refuses.
    pub(crate) closed: bool,
}

/// The device handed to the C ABI: `Box::into_raw` at create, `Box::from_raw` at destroy.
pub struct Device {
    pub(crate) shared: Shared,
    local: UnsafeCell<Backend>,
    /// The OS thread id that created the device: the game thread.
    owner: u64,
    /// A game-thread call is running (re-entry guard).
    entered: AtomicBool,
}

// SAFETY: `local` is reached only through `game`/`game_closed`, which check that the caller is the owner thread
// and not re-entered, so at most one `&mut Backend` exists and only on that thread. Everything in `shared` is
// immutable after open or behind its own lock/atomic.
unsafe impl Sync for Device {}
// SAFETY: as above; the device is created and destroyed on the owner thread, the pointer only travels.
unsafe impl Send for Device {}

/// Resets the re-entry flag when a game-thread call ends.
struct Entered<'a>(&'a AtomicBool);

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Device {
    /// Opens the device on the calling thread, which becomes its game thread. `why` gets the refusal's text.
    /// Order: `device::open::open` (instance, device, queues, VMA) builds the [`Gpu`]; then each slice's
    /// `open` runs in the order dev, res, pipe, exec; a slice that refuses tears down those before it.
    pub fn create(params: &OpenParams, why: &mut LineBuf) -> Outcome<Box<Device>> {
        let gpu = device::open::open(params, why)?;
        let graphics = Arc::new(WindowMutex::new(()));
        graphics.init();
        let interlude = device::interlude::Interlude::new(&gpu, graphics.clone());
        let shared = Shared {
            gpu,
            jobs: SpinMutex::new(pipeline::jobs::JobBook::new()),
            warm: SpinMutex::new(execute::upscale::WarmSlot::new()),
            crumb: device::fault::Crumb::new(),
            lost: AtomicBool::new(false),
            graphics,
            interlude,
            workers: AtomicU32::new(0),
            closing: AtomicBool::new(false),
            misuse: AtomicU32::new(0),
        };
        let mut b = Backend {
            dev: device::DeviceState::new(),
            res: resources::ResourceState::new(),
            pipe: pipeline::PipelineState::new(),
            exec: execute::ExecState::new(),
            faults: FaultLog::new(),
            closed: false,
        };
        b.faults.reserve();
        if let Err(k) = open_slices(&shared, &mut b, params, why) {
            device::open::destroy_gpu(&shared.gpu);
            return Err(k);
        }
        device::open::say_live(&shared, &b);
        Ok(Box::new(Device {
            shared,
            local: UnsafeCell::new(b),
            owner: current_tid(),
            entered: AtomicBool::new(false),
        }))
    }

    /// Runs a game-thread call: refuses another thread ([`Refusal::OffThread`]), re-entry
    /// ([`Refusal::Reentered`]) and a closed device ([`Refusal::Closing`]); records any refusal `f` returns
    /// as the last refusal. `what` names the call in the misuse log.
    pub fn game<R>(&self, what: &str, f: impl FnOnce(&Shared, &mut Backend) -> Outcome<R>) -> Outcome<R> {
        self.game_inner(what, false, f)
    }

    /// As [`Device::game`], but also after [`Device::close`]: the drain, fault queries and destroy.
    pub fn game_closed<R>(&self, what: &str, f: impl FnOnce(&Shared, &mut Backend) -> Outcome<R>) -> Outcome<R> {
        self.game_inner(what, true, f)
    }

    fn game_inner<R>(
        &self,
        what: &str,
        closed_ok: bool,
        f: impl FnOnce(&Shared, &mut Backend) -> Outcome<R>,
    ) -> Outcome<R> {
        if current_tid() != self.owner {
            self.shared.note_misuse(Refusal::OffThread, what);
            return Err(Refusal::OffThread);
        }
        if self.entered.swap(true, Ordering::Acquire) {
            self.shared.note_misuse(Refusal::Reentered, what);
            return Err(Refusal::Reentered);
        }
        let _entered = Entered(&self.entered);
        // SAFETY: owner thread and not re-entered (checked above), so this is the only live reference.
        let b = unsafe { &mut *self.local.get() };
        if b.closed && !closed_ok {
            b.faults.set_last(Refusal::Closing);
            return Err(Refusal::Closing);
        }
        let r = f(&self.shared, b);
        if let Err(k) = &r {
            b.faults.set_last(*k);
        }
        r
    }

    /// The any-thread half.
    pub fn shared(&self) -> &Shared {
        &self.shared
    }

    /// Stops the device: refuses new worker calls and waits for running ones, waits for the GPU
    /// (`vkDeviceWaitIdle`, skipped once lost), completes every WhenDone token (ran when its submit
    /// finished, never-ran otherwise) so the shim's next drain delivers them, retires every queue, and tears
    /// the slices down in the order exec, pipe, res, dev. Idempotent. Game thread.
    pub fn close(&self) -> Outcome<()> {
        self.game_closed("close", |sh, b| {
            if b.closed {
                return Ok(());
            }
            sh.closing.store(true, Ordering::SeqCst);
            while sh.workers.load(Ordering::SeqCst) != 0 {
                sleep_ms(1);
            }
            close_slices(sh, b);
            b.closed = true;
            Ok(())
        })
    }

    /// Frees the device: closes it if needed, then destroys the GPU. Returns how many WhenDone tokens were
    /// never drained (0 when the shim drained after [`Device::close`]); those are lost and logged. Game thread;
    /// on any other thread the device is NOT freed and `Err` is returned with ownership unchanged.
    pub fn destroy(this: Box<Device>) -> Result<u32, (Box<Device>, Refusal)> {
        if let Err(k) = this.close() {
            return Err((this, k));
        }
        let undrained = this
            .game_closed("destroy", |sh, b| {
                let n = device::sync::undrained(b);
                device::open::destroy_gpu(&sh.gpu);
                Ok(n)
            })
            .unwrap_or(0);
        if undrained != 0 {
            let mut line = LineBuf::new();
            let _ = write!(line, "VkBackend: destroyed with {undrained} WhenDone completions never drained");
            cx_host::runtime::log::global_always(line.as_str());
        }
        drop(this);
        Ok(undrained)
    }
}

/// Opens the slices in dependency order; on a refusal, closes those already open.
fn open_slices(sh: &Shared, b: &mut Backend, params: &OpenParams, why: &mut LineBuf) -> Outcome<()> {
    device::open_slice(sh, b, params, why)?;
    if let Err(k) = resources::open_slice(sh, b, params, why) {
        device::close_slice(sh, b);
        return Err(k);
    }
    if let Err(k) = pipeline::open_slice(sh, b, params, why) {
        resources::close_slice(sh, b);
        device::close_slice(sh, b);
        return Err(k);
    }
    if let Err(k) = execute::open_slice(sh, b, params, why) {
        pipeline::close_slice(sh, b);
        resources::close_slice(sh, b);
        device::close_slice(sh, b);
        return Err(k);
    }
    Ok(())
}

/// Waits idle, settles WhenDone, and closes the slices in reverse order.
fn close_slices(sh: &Shared, b: &mut Backend) {
    device::sync::wait_idle_for_close(sh, b);
    execute::close_slice(sh, b);
    pipeline::close_slice(sh, b);
    resources::close_slice(sh, b);
    device::close_slice(sh, b);
}
