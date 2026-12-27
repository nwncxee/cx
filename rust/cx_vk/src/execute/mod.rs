//! Execution: decoding the shim's command stream, recording it into Vulkan command buffers with a state cache
//! and coalesced barriers, submitting it, and the FidelityFX upscale, depth-of-field and frame-generation passes.
//!
//! This file only aggregates the per-file state of the modules below.

pub mod barriers;
pub mod dof;
pub mod encode;
pub mod frame_gen;
pub mod record;
pub mod state;
pub mod stream;
pub mod update;
pub mod upscale;

use crate::backend::{Backend, Shared};
use crate::error::{LineBuf, Outcome};
use crate::types::OpenParams;

/// The execute module's game-thread state.
pub struct ExecState {
    pub(crate) record: record::Recorder,
    pub(crate) state: state::StateCache,
    pub(crate) barriers: barriers::Barriers,
    pub(crate) update: update::Updates,
    pub(crate) upscale: upscale::Upscale,
    pub(crate) dof: dof::Dof,
    pub(crate) frame_gen: frame_gen::FrameGen,
}

impl ExecState {
    /// Nothing recorded; nothing Vulkan is created until [`open_slice`].
    pub fn new() -> Self {
        Self {
            record: record::Recorder::new(),
            state: state::StateCache::new(),
            barriers: barriers::Barriers::new(),
            update: update::Updates::new(),
            upscale: upscale::Upscale::new(),
            dof: dof::Dof::new(),
            frame_gen: frame_gen::FrameGen::new(),
        }
    }
}

impl Default for ExecState {
    fn default() -> Self {
        Self::new()
    }
}

/// Nothing to create up front: recording slots are made lazily by `device::sync::take_slot`. Runs last. The
/// parameters are the ones every module's open takes.
pub(crate) fn open_slice(_sh: &Shared, _b: &mut Backend, _params: &OpenParams, _why: &mut LineBuf) -> Outcome<()> {
    Ok(())
}

/// Destroys the command pools, the FSR, DoF and frame-generation contexts. Precondition: the GPU is idle. Runs first of the
/// four at close. Idempotent.
pub(crate) fn close_slice(sh: &Shared, b: &mut Backend) {
    record::close(sh, b);
    upscale::close(sh, b);
    dof::close(sh, b);
    frame_gen::close(sh, b);
}
