//! The Vulkan execution backend behind Alloy, in Rust: device, resources, pipelines, command-stream execution,
//! present and the toolchain (loader, shaderc, VMA). The C# `VkBackend`/`VulkanToolchain` are the shim over it.
//!
//! `#![no_std]` + `alloc`. It owns one thread, frame generation's pacer (`device::pacer`), and uses no
//! `std::sync`/`std::fs`: the C# shim keeps every worker it schedules (the link worker, FSR prewarm, warm compute, precompile) and calls the thread-safe entry
//! points below from them. Host facilities come from `cx_host` (log, `SpinMutex`/`LazyGlobal`, `fs_os`, clock);
//! the pure state machines come from `cx_core::graphics::{vk, rhi}` and are reused here, never copied.
//!
//! # Shape
//!
//! [`backend::Device`] is what the C ABI hands out (an opaque pointer). It holds:
//! - [`backend::Shared`]: what any thread may read (the opened GPU, caps, the job queues, the fault crumb),
//!   immutable after open or behind a `SpinMutex`;
//! - [`backend::Backend`]: the game-thread state, one sub-state per module (`dev`, `res`, `pipe`, `exec`),
//!   reached only through [`backend::Device::game`], which refuses another thread and re-entry.
//!
//! [`api`] is the Rust side of the contract: one function per `cxrs_vk_*` export, which takes the thread
//! guard and forwards to the module that owns the work. `cx_ffi::graphics::vk_device` only checks pointers and
//! lengths and calls `api`.
//!
//! # Thread model
//!
//! - **Game thread** (the thread that called `cxrs_vk_dev_create`): every create/destroy, submit, present,
//!   upload, readback, residency and timing call. Checked on every call ([`error::Refusal::OffThread`]).
//! - **The pacer** ([`device::pacer`]): presents frame generation's window images, each at its moment. It reaches
//!   neither state above, only the handles it was started with; the graphics queue and the swapchain, which the game
//!   thread uses beside it, are taken under [`backend::Shared`]'s `graphics` lock.
//! - **The interlude** ([`device::interlude`]): while the game thread is busy, draws the last frame's waiting picture onto
//!   window images of its own, on the same queue under the same lock, which it only ever tries. It draws with handles the
//!   game thread gave it, and whatever frees one of those takes them back first.
//! - **Any thread**: the toolchain ([`toolchain`]: compile, cache, precompile), job runners
//!   (`api::pipe_job_run`, `api::pipe_warm_compute_run`, `api::fx_fsr_prewarm_run`), caps/feature reads and the
//!   fault crumb. Worker calls register in [`backend::Shared::enter_worker`]; destroy waits for them to leave.
//! - Nothing in this crate calls back into C#. Work C# waits on (WhenDone, finished async transfers, finished
//!   jobs) is *drained* by the game thread, so no callback can re-enter a half-updated backend.
//!
//! # Invariants
//!
//! Each item below is a property the Rust code relies on and that is modelled in Verus inside `cx_core`
//! (zero-dependency `no_std`), in the module named. The executable code here calls the verified function
//! rather than restating its logic.
//!
//! 1. **Command-stream decode** (`cx_core::graphics::rhi::decode`, on `cmd`'s `reader_step`/`align8`): every
//!    read stays inside the span; every record and every trailing array starts 8-aligned; an array's byte length is
//!    `count * size_of::<T>()` computed with checked multiplication (no wrap to a small length); the opcode
//!    word maps to exactly one of [`types::Op`]'s 36 variants or the decode stops; enum bytes inside records
//!    are checked by `from_u8`, never transmuted. Proof obligation: decode of any byte string either yields
//!    a sequence of well-formed commands covering a prefix exactly, or a refusal, and never reads past `len`.
//! 2. **Handle generations** (`cx_core::graphics::rhi::handles::HandleTable`): an id resolves only while its
//!    slot's generation matches; destroy bumps the generation *at destroy time* for every kind (buffers
//!    too), so a stale id is refused before any Vulkan object behind it is touched. Generation wrap is
//!    `GEN_MAX` and retires the slot.
//! 3. **Retire past submit** (`cx_core::graphics::vk::retire::RetireLane`): a Vulkan object reachable
//!    from a submit is destroyed only after the lane value that submit signals has completed. Per-lane queues
//!    are pushed with monotonically non-decreasing stamps (asserted), so draining a prefix is complete. On
//!    device loss every queue drains at teardown after `vkDeviceWaitIdle` (or unconditionally once lost).
//! 4. **GPL refcounts** (`cx_core::graphics::vk::library::PartCount`): a library part is destroyed only when no
//!    linked pipeline, optimised-link job or cache entry holds it; refcounts never underflow; a job in flight
//!    pins every part it reads.
//! 5. **Barrier coalescing and layout undo** (`cx_core::graphics::vk::barriers::BarrierBatch`): the flushed
//!    batch transitions each subresource once from its tracked layout; an aborted recording (refused command,
//!    `vkEndCommandBuffer` failure, *or a failed `vkQueueSubmit2`*) restores every tracked layout it changed,
//!    in reverse order, and tells the alias group (`AliasGroupState::on_undo`).
//! 6. **Alias ownership** (`cx_core::graphics::vk::alias::AliasGroupState`): at most one member of a group
//!    owns the memory's contents; a claim by another member discards (layout UNDEFINED) and a member never
//!    reads contents written by another; memory is freed only behind the last submit that used any member.
//! 7. **Staging ring** (`cx_core::graphics::vk::staging::StagingModel`, on `backend::transfer`'s
//!    `vk_align_upload_cursor`/`vk_has_async_staging_room`): an allocation never overlaps a range still owned
//!    by an unfinished submit; cursor arithmetic is checked (`u64`, no wrap); in-flight bytes never underflow.
//! 8. **VRAM cap arithmetic** (`cx_core::graphics::vk::backend::residency::vk_compute_heap_limits`): the
//!    per-heap limits given to VMA's `pHeapSizeLimit` sum to at most the cap, each at most its heap's size,
//!    with MiB-to-byte conversion checked for overflow.
//! 9. **WhenDone exactly once** (`cx_core::graphics::vk::when_done::WhenDoneBook`, with
//!    `backend::transfer::vk_when_done_decision`): every token handed to [`api::exec_submit`] or
//!    [`api::exec_when_passed`] is drained exactly once, as ran or never-ran, including on refusal, device loss and destroy.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod api;
pub mod backend;
pub mod convert;
pub mod error;
pub mod types;

pub mod device;
pub mod execute;
pub mod pipeline;
pub mod resources;
pub mod toolchain;

pub use backend::Device;
pub use error::{Outcome, Refusal};
