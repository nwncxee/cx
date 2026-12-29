//! The resource slice: the id tables and the buffers, images and samplers behind them, memory queries,
//! residency (eviction and move-back), alias groups, background transfer, the staging ring, readback, and
//! the retire queues. This file only aggregates the slice's per-file state.
//!
//! **No-room protocol**: a create that finds no device-local room refuses with [`crate::Refusal::NoRoom`] and records
//! the bytes it wanted ([`residency::evict_wanted`]). The shim then asks its texture table to evict about that
//! much (calling `api::img_destroy_now`), and retries; when nothing was evictable, or the figure is below 0 because
//! the refused resource takes no room from the heaps the textures fill, it retries with
//! `last_try = 1`, which lets the overflow policy place the resource in system RAM. Nothing in Rust calls
//! back into C#.

pub mod alias;
pub mod buffers;
pub mod copy;
pub mod growing;
pub mod images;
pub mod memory;
pub mod readback;
pub mod residency;
pub mod retire;
pub mod samplers;
pub mod tables;
pub mod transfer;

use crate::backend::{Backend, Shared};
use crate::error::{LineBuf, Outcome};
use crate::types::OpenParams;

/// The resource slice's game-thread state.
pub struct ResourceState {
    pub(crate) buffers: tables::Table<buffers::VkBuf>,
    pub(crate) images: tables::Table<images::VkImg>,
    pub(crate) samplers: tables::Table<samplers::VkSampler>,
    pub(crate) bindless: images::Bindless,
    pub(crate) memory: memory::MemoryBook,
    pub(crate) residency: residency::Residency,
    pub(crate) alias: alias::AliasBook,
    pub(crate) transfer: transfer::Transfer,
    pub(crate) staging: copy::StagingRing,
    pub(crate) readback: readback::Readback,
    pub(crate) retire: retire::RetireQueues,
}

impl ResourceState {
    /// Empty tables; nothing Vulkan is created until [`open_slice`].
    pub fn new() -> Self {
        Self {
            buffers: tables::Table::new(),
            images: tables::Table::new(),
            samplers: tables::Table::new(),
            bindless: images::Bindless::new(),
            memory: memory::MemoryBook::new(),
            residency: residency::Residency::new(),
            alias: alias::AliasBook::new(),
            transfer: transfer::Transfer::new(),
            staging: copy::StagingRing::new(),
            readback: readback::Readback::new(),
            retire: retire::RetireQueues::new(),
        }
    }
}

impl Default for ResourceState {
    fn default() -> Self {
        Self::new()
    }
}

/// Creates the slice's Vulkan objects: the bindless array (its layout, pool, set, nearest sampler and zero
/// texel). The staging rings make their blocks on first use, and nothing else here exists before it is asked
/// for. Runs after the device slice. On `Err` it has released what it created and written the reason to
/// `why`. The open parameters this slice answers to are applied by the device slice (the VRAM cap at the
/// allocator's creation, the single-queue mode in the queues it picks).
pub(crate) fn open_slice(sh: &Shared, b: &mut Backend, _params: &OpenParams, why: &mut LineBuf) -> Outcome<()> {
    images::open_bindless(sh, b, why)
}

/// Destroys every live resource and retires every queue unconditionally. Precondition: the GPU is idle and
/// the execute and pipeline slices are closed. Idempotent. Order: what already waited on a stamp goes first,
/// then the transfer lane's open state, then every live image (alias members leave their groups) with the
/// bindless array, the samplers still in their table (the slots that referenced them went with the array),
/// the groups' memory, and last whatever those steps queued and the staging blocks.
pub(crate) fn close_slice(sh: &Shared, b: &mut Backend) {
    retire::retire_all(sh, &mut b.res.retire, &mut b.res.bindless);
    retire::close_buffers(sh, b);
    transfer::close(sh, b);
    images::close(sh, b);
    samplers::close(sh, b);
    alias::close(sh, b);
    residency::close(b);
    retire::retire_all(sh, &mut b.res.retire, &mut b.res.bindless);
    b.res.staging.destroy_all(sh);
}
