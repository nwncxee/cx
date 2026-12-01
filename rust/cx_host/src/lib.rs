#![cfg_attr(not(any(test, debug_assertions)), no_std)]

extern crate alloc;

pub mod abi;
pub mod builds;
pub mod engine_gen;
pub mod frame;
pub mod hooks;
pub mod log;
pub mod platform;
pub mod service;
pub mod symbols;
