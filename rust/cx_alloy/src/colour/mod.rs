//! The colour-pass machinery a Rust pass draws world geometry with: the shim's colour programs and their
//! pipelines ([`program`]), the frame's uniform arena ([`crate::frame::arena`]), the shared bind plan and the frame's
//! resources ([`plan`]), and the draw recorder ([`draw`]).
//!
//! # What stays in the shim, and the seam
//!
//! - **Programs.** Their texts and modules are Rust's ([`crate::programs::graphics`]), and their loose blocks are
//!   filled here ([`crate::frame::fill`], [`crate::frame::effect`]) from terms the shim gathers. The shim has a
//!   built program registered once ([`program::register`], C# `AlloyRenderer.VkRustProg`) and removes it in `VkProgFree`;
//!   its pipelines are here from then.
//! - **Bind plan.** Built from the program's declarations ([`declared`]). The shim is handed the same entries with the
//!   declarations, so its binds and these never disagree.
//! - **Frame resources.** The images and buffers a frame binds by kind live in C# subsystems not yet ported (the
//!   shadow maps, the probe, water, fluid, the lightmap pages). The shim fills [`FrameBinds`] once per pass call
//!   with the kinds that call's programs read (`AlloyRenderer.VkRustBinds`), and resolves what only a draw knows
//!   (its textures by the engine's name, a page by name, a hosted stage's images) into the draw's [`Own`]
//!   lists. Both cross with the one record call: no crossing per draw.
//! - **Arena.** The bytes, the buffer and its rules are Rust's ([`crate::frame::arena`]); the shim reads the head it is lent and
//!   appends through a call. A record names where the range it uploads starts, and stages past it.
//!
//! # Drawing with it (the how-to)
//!
//! A pass that draws colour programs keeps a per-item input struct the shim fills (the sky's is
//! [`crate::sky::SkyDome`]: the program handle, layout and vertices, the draw, and where its loose block and own
//! bindings sit in the call's lists), and records in two phases, as [`crate::sky::SkyState::record`] does:
//! 1. **Ready each item** outside the encoder: [`ColourState::prog`] for the plan, [`ColourState::pipeline`] with
//!    a [`PipeState`] (a refusal is cached, so a refused variant costs one lookup a frame), [`plan::check`]
//!    against the frame's blocks, and [`Arena::stage`] for its loose block. An item that cannot draw sits out and
//!    is counted; nothing is half-recorded. Keep the ready list in the pass state so a warm record allocates nothing.
//! 2. **Record** in one [`crate::encoded::record`]: [`Arena::upload`] first (an update is illegal inside a render
//!    pass, and it must also carry any block the shim staged for this call), then [`Recorder::open`] (or
//!    [`Recorder::inside`] when the shim's own render pass is open around the splice), and per item
//!    [`plan::resolve`] into one [`SetScratch`], then `pipeline`, `vertex_buffer`, `bind`, `push` and `draw`.
//!    The recorder drops a repeated pipeline, vertex buffer or identical push; the draw is
//!    [`Draw::Indexed`] or [`Draw::Indirect`] (with a count buffer when `count` is not null).
//!
//! The shim's side (`AlloyRenderer.VkRustColour.cs`): `VkRustProg` registers each program it draws with,
//! [`Reads`] or'ed over the call's programs say what it reads, `VkRustStage` stages the pass and engine blocks before the
//! arena is lent, `VkRustBinds` fills [`FrameBinds`] and `VkRustOwn` lists a draw's own images (its textures go as names). The bridge hands
//! a record the arena's end as it was before staging, where the record's upload starts.
//!
//! **Porting the layered caster loop** (`CasterPass.Vk.cs` `VkDrawLayered`/`VkCastBind`): one render pass per
//! view chunk, opened with [`Recorder::open`] with no colours and the shadow array's depth at layer `-1` (every
//! layer, the stage picks its view), `LoadOp::Load`/`StoreOp::Store`; the pipeline's [`PipeState`] has no
//! colour target (`targets.color_count` 0, depth `D32F`), cull none and `depth_clamp` for a directional view.
//! Register the plain and masked depth programs (and each content caster twin) through [`program::register`]; their `ViewTbl` storage is not a frame kind, so it goes in [`Own::storage`]
//! (the gather's views buffer), and the cut block is the `loose` binding handed straight to
//! [`plan::resolve`] (the cut buffer at `cut * stride`), not staged. Per batch: the push at `CutPushAt` (four
//! bytes, the cut) and one [`Draw::Indirect`] from the gather's layer commands at
//! `start * views * CmdBytes` with `max_draws = len * views` and the layer counts buffer at `batch * 4`. The
//! gather dispatch that fills those buffers must be recorded before the render pass opens (it is a compute
//! dispatch), so the chunk loop stays one Rust record per chunk, or the gather moves into the same record.

pub mod declared;
pub mod draw;
pub mod plan;
pub mod program;

#[cfg(test)]
mod tests;

pub use crate::frame::arena::Arena;
pub use declared::Reads;
pub use draw::{Draw, Recorder};
pub use plan::{FrameBinds, Missing, Names, Own, PlanEntry, SetScratch};
pub use program::{Ahead, COLOUR, ColourState, PipeState, ProgHandle, Stages, Waits};

use cx_vk::types::BlendFactor;

/// The Vulkan factor of the engine's blend-mode index (C# `VkFactor`), as a [`BlendFactor`] byte: the engine's
/// 0 source alpha, 1 one minus source alpha, 2 one, 3 zero, 4 destination colour, 5 source colour, 6 one minus
/// destination alpha; anything else is source alpha, as the engine's default is.
pub const fn engine_factor(i: u8) -> u8 {
    (match i {
        1 => BlendFactor::OneMinusSrcAlpha,
        2 => BlendFactor::One,
        3 => BlendFactor::Zero,
        4 => BlendFactor::DstColor,
        5 => BlendFactor::SrcColor,
        6 => BlendFactor::OneMinusDstAlpha,
        _ => BlendFactor::SrcAlpha,
    }) as u8
}
