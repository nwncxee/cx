//! Shader programs by name. [`source`] is the live resource chain a program's text is resolved through; the text itself
//! is `cx_core::alloy::shader`'s. [`slots`] loads the full-screen and interface programs into the passes that draw them, over the
//! modules [`build`] makes.

pub mod build;
pub mod dispatch;
pub mod slots;
pub mod source;
