#![cfg_attr(not(any(test, kani, verus_keep_ghost)), no_std)]

extern crate alloc;

pub mod content_pool;
#[cfg(not(verus_keep_ghost))]
pub mod dds;
pub mod dirty_spans;
#[cfg(not(verus_keep_ghost))]
pub mod plt;
#[cfg(not(verus_keep_ghost))]
pub mod simplify;
#[cfg(not(verus_keep_ghost))]
pub mod sshsig;
pub mod tex_budget;
pub mod tex_table;
#[cfg(not(verus_keep_ghost))]
pub mod tga;
