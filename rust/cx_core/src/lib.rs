#![cfg_attr(not(any(test, kani)), no_std)]

extern crate alloc;

pub mod dds;
pub mod plt;
pub mod simplify;
pub mod sshsig;
pub mod tga;
