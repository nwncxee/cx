//! The pipeline module: shader modules, vertex layouts, pipeline layouts, graphics and compute pipelines, graphics
//! pipeline libraries and their optimised links, the pipeline cache, descriptor set caching, and the worker job book.
//!
//! This file only aggregates the module's per-file state.

pub mod cache;
pub(crate) mod compute_ahead;
pub mod jobs;
pub mod layout;
pub mod library;
pub(crate) mod parts_ahead;
pub mod pipeline;
pub mod refused;
pub mod set_cache;
pub mod shaders;

use crate::backend::{Backend, Shared};
use crate::error::{LineBuf, Outcome};
use crate::resources::tables::Table;
use crate::types::OpenParams;

/// The pipeline module's game-thread state.
pub struct PipelineState {
    pub(crate) shaders: Table<shaders::VkShader>,
    pub(crate) vertex_layouts: Table<layout::VertexLayout>,
    pub(crate) layouts: layout::Layouts,
    pub(crate) pipelines: Table<pipeline::VkPipe>,
    pub(crate) library: library::Libraries,
    /// The graphics pipelines the driver refused.
    pub(crate) refused: refused::RefusedPipes,
    /// The compute pipelines asked for ahead of their use.
    pub(crate) ahead: compute_ahead::ComputeAhead,
    /// The library parts asked for ahead of the first pipeline linked from them.
    pub(crate) parts_ahead: parts_ahead::PartsAhead,
    pub(crate) cache: cache::Cache,
    pub(crate) sets: set_cache::Sets,
    pub(crate) options: pipeline::Options,
}

impl PipelineState {
    /// Empty; nothing Vulkan is created until [`open_slice`].
    pub fn new() -> Self {
        Self {
            shaders: Table::new(),
            vertex_layouts: Table::new(),
            layouts: layout::Layouts::new(),
            pipelines: Table::new(),
            library: library::Libraries::new(),
            refused: refused::RefusedPipes::new(),
            ahead: compute_ahead::ComputeAhead::new(),
            parts_ahead: parts_ahead::PartsAhead::new(),
            cache: cache::Cache::new(),
            sets: set_cache::Sets::new(),
            options: pipeline::Options::new(),
        }
    }
}

impl Default for PipelineState {
    fn default() -> Self {
        Self::new()
    }
}

/// Creates the pipeline cache (seeded from disk), the shared pipeline layouts and the descriptor pools.
/// Runs after the resource module (needs the bindless set layout). On `Err` it has released what it created
/// and written the reason to `why`.
pub(crate) fn open_slice(sh: &Shared, b: &mut Backend, params: &OpenParams, why: &mut LineBuf) -> Outcome<()> {
    // SAFETY: `Device::create`'s params came through `cxrs_vk_dev_create`, which checked the folder pair, and
    // the folder is read here, inside that call.
    let dir = unsafe { params.pipeline_dir() };
    pipeline::open(sh, b, dir, why)
}

/// Waits out link jobs (workers are already stopped), destroys every pipeline, library, layout, module and
/// pool, and the pipeline cache (after the shim's last save). Idempotent.
pub(crate) fn close_slice(sh: &Shared, b: &mut Backend) {
    pipeline::close(sh, b);
}
