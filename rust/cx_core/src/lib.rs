#![cfg_attr(not(any(test, kani, verus_keep_ghost)), no_std)]

extern crate alloc;

#[cfg(not(verus_keep_ghost))]
pub mod bcn;
pub mod anim_runs;
pub mod content_pool;
pub mod db_table;
#[cfg(not(verus_keep_ghost))]
pub mod dds;
pub mod dirty_spans;
pub mod draw_recipe;
pub mod emitter_pool;
pub mod hit_grid;
pub mod lightmap_pack;
pub mod mesh_arena;
pub mod mesh_bvh;
pub mod mip_chain;
pub mod model_cache;
#[cfg(not(verus_keep_ghost))]
pub mod plt;
pub mod rhi_handles;
#[cfg(not(verus_keep_ghost))]
pub mod simplify;
#[cfg(not(verus_keep_ghost))]
pub mod sshsig;
pub mod tex_budget;
pub mod tex_coverage;
pub mod tex_table;
#[cfg(not(verus_keep_ghost))]
pub mod tga;
pub mod vk_alias;
pub mod vk_barriers;
pub mod vk_set_cache;
pub mod vk_spirv;
pub mod vk_sync;
