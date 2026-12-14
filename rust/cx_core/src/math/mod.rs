//! Pure `#![no_std]` scalar, vector, and quaternion math primitives shared across `cx_core`.
//!
//! Single canonical home for floating-point math helpers so domain modules (`alloy`, `anim`,
//! `camera`, `nui`, `ui`, `services`) never import math primitives from unrelated feature modules.

pub mod geom;
pub mod scalar;

pub use geom::*;
pub use scalar::*;
