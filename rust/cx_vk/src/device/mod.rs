//! The device slice: probing and opening the GPU, the swapchain, timeline sync and WhenDone, GPU timing,
//! low latency, the thread that shows frame generation's pairs, the one that keeps a waiting picture moving, device-fault reports,
//! stall, slow-present and tally checks, and debug labels.
//!
//! This file only aggregates the slice's per-file state.

pub mod fault;
pub mod interlude;
pub mod labels;
pub mod latency;
pub mod open;
pub mod pacer;
pub mod present;
pub mod probe;
pub mod slow;
pub mod stall;
pub mod sync;
pub mod tally;
pub mod timing;

use crate::backend::{Backend, Shared};
use crate::error::{LineBuf, Outcome};
use crate::types::OpenParams;

/// The device slice's game-thread state.
pub struct DeviceState {
    pub(crate) swap: present::SwapState,
    pub(crate) sync: sync::SyncState,
    pub(crate) timing: timing::Timing,
    pub(crate) latency: latency::Latency,
    pub(crate) pacer: pacer::PacerState,
    pub(crate) interlude: interlude::InterludeState,
    pub(crate) fault: fault::FaultState,
    pub(crate) stall: stall::StallCheck,
    pub(crate) slow: slow::SlowPresents,
    pub(crate) tally: tally::Tally,
    pub(crate) labels: labels::Labels,
    pub(crate) probe: probe::ProbeNotes,
}

impl DeviceState {
    /// Empty state; nothing Vulkan is created until [`open_slice`].
    pub fn new() -> Self {
        Self {
            swap: present::SwapState::new(),
            sync: sync::SyncState::new(),
            timing: timing::Timing::new(),
            latency: latency::Latency::new(),
            pacer: pacer::PacerState::default(),
            interlude: interlude::InterludeState::default(),
            fault: fault::FaultState::new(),
            stall: stall::StallCheck::new(),
            slow: slow::SlowPresents::new(),
            tally: tally::Tally::new(),
            labels: labels::Labels::new(),
            probe: probe::ProbeNotes::new(),
        }
    }
}

impl Default for DeviceState {
    fn default() -> Self {
        Self::new()
    }
}

/// Creates the slice's Vulkan objects after the [`crate::backend::Gpu`] exists: timeline semaphores, frame
/// slots and command pools' fences, timestamp pools, the latency mode, the fault crumb buffer. Runs first of
/// the four slices. On `Err` it has released whatever it created and written the reason to `why`.
pub(crate) fn open_slice(sh: &Shared, b: &mut Backend, params: &OpenParams, why: &mut LineBuf) -> Outcome<()> {
    open::open_state(sh, b, params, why)
}

/// Releases what [`open_slice`] created. Precondition: the GPU is idle ([`sync::wait_idle_for_close`] ran)
/// and the other three slices are closed. Idempotent.
pub(crate) fn close_slice(sh: &Shared, b: &mut Backend) {
    open::close_state(sh, b);
}
