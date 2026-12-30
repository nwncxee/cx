//! Shader programs by name. [`source`] is the live resource chain a program's text is resolved through; the text itself
//! is `cx_core::alloy::shader`'s. [`slots`] loads the full-screen and interface programs into the passes that draw
//! them, over the modules [`build`] makes, [`dispatch`] the compute ones, and [`stage_pass`] a native stage's passes;
//! [`graphics`] holds the programs the shim fills and draws, a server's own [`content`] pairs among them, which a
//! [`worker`] compiles, as it does a whole native stage ([`stage_set`]). [`warm`] compiles all of them ahead of the first
//! frame.

pub mod build;
pub mod content;
pub mod dispatch;
pub mod graphics;
pub mod slots;
pub mod source;
pub mod stage_pass;
pub mod stage_set;
pub mod warm;
pub mod worker;
