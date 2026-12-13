#![cfg_attr(not(any(test, debug_assertions)), no_std)]

extern crate alloc;

pub mod abi;
pub mod builds;
pub mod client_api;
pub mod clock;
pub mod engine_gen;
pub mod frame;
pub mod frame_zones;
pub mod fs_os;
pub mod game_gate;
pub mod hook_points;
pub mod hooks;
pub mod hotkey_store;
pub mod knobs;
pub mod log;
pub mod native;
pub mod os_random;
pub mod platform;
pub mod policy;
pub mod sdl;
pub mod seam_vtables_gen;
pub mod service;
pub mod services;
pub mod symbols;
pub mod sync;
