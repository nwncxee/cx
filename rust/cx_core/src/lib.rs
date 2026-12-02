#![cfg_attr(not(any(test, kani, verus_keep_ghost)), no_std)]

extern crate alloc;

#[cfg(not(verus_keep_ghost))]
pub mod bcn;
pub mod anim_runs;
pub mod area_settings;
pub mod atlas_shelf;
pub mod bake_cache;
pub mod client_builds;
pub mod cmd_registry;
pub mod config_text;
pub mod content_pool;
pub mod day_night;
pub mod db_table;
pub mod dds;
pub mod dirty_spans;
pub mod draw_recipe;
pub mod emitter_pool;
pub mod frame_plan;
pub mod gff;
pub mod hit_grid;
pub mod hook_plan;
pub mod hotkey_store;
pub mod image_id;
pub mod knob_core;
pub mod knob_file;
pub mod lightmap_pack;
pub mod load_bar;
pub mod mdl_binary;
pub mod mesh_arena;
pub mod mesh_bvh;
pub mod mip_chain;
pub mod model_cache;
pub mod plt;
pub mod policy_store;
pub mod rhi_cmd;
pub mod server_ping;
pub mod rhi_handles;
#[cfg(not(verus_keep_ghost))]
pub mod simplify;
pub mod sshsig;
pub mod tex_budget;
pub mod tex_coverage;
pub mod tex_table;
pub mod tga;
pub mod uniform_grid;
pub mod update_notice;
pub mod var_font;
pub mod vk_alias;
pub mod vk_barriers;
pub mod vk_set_cache;
pub mod vk_spirv;
pub mod vk_sync;
pub mod vram_ladder;
