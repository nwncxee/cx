#![cfg_attr(not(any(test, debug_assertions)), no_std)]

extern crate alloc;

pub mod engine;
pub mod platform;
pub mod runtime;
pub mod services;
