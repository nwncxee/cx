//! The `CxEngine` block (`cx_envblk.glsl`): the scene terms the engine hands every program by name and only a content
//! stage reads. The shim reads them out of the engine's memory into [`EngineTerms`]; what a stage reads is made here --
//! the noise texture's handle as its bindless index, and the block as the device lays blocks out ([`EngineTerms::write`]).
//!
//! **Thread:** the game's.

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::renderer_host::RENDERER_MAX_WIND_UNIFORMS;
use cx_host::services::alloy::owned_textures::vk_index_of_handle;

const WINDS: usize = RENDERER_MAX_WIND_UNIFORMS as usize;

/// What follows the wind: every member is four bytes aligned to four, so it is the same run in either layout.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct EngineTail {
    pub mouse: [i32; 2],
    /// The noise texture's handle, low word first; a stage reads its bindless index, then 0.
    pub noise: [u32; 2],
    pub mouse_buttons: i32,
    pub wind_count: i32,
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub dawn: i32,
    pub dusk: i32,
    pub minutes_per_hour: i32,
    pub frame: i32,
    pub weather_type: i32,
    pub into_transition: f32,
    pub transition_time: f32,
    pub weather_density: f32,
}

/// The block's terms (C# mirror `EngineBlockPacked`, 3848 bytes), which is also the block in the scalar layout.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct EngineTerms {
    pub proj: [f32; 16],
    pub view: [f32; 16],
    pub view_inv: [f32; 16],
    pub wind_pos: [[f32; 3]; WINDS],
    /// Radius, duration, intensity and time left, each an array of the block's.
    pub wind: [[f32; WINDS]; 4],
    pub tail: EngineTail,
}

const HEAD: usize = 3 * 64;
const VEC4: usize = 16;
const TAIL: usize = size_of::<EngineTail>();

/// The block in std140, which pads an array's elements to a whole vec4 each.
pub const STD140_BYTES: usize = HEAD + 5 * WINDS * VEC4 + TAIL;

/// The block's size in the layout the device's stages are built with.
pub const fn bytes(scalar: bool) -> usize {
    if scalar { size_of::<EngineTerms>() } else { STD140_BYTES }
}

impl EngineTerms {
    /// The noise handle as the bindless index a stage samples by: `null_index`'s, the black map's, when the texture has
    /// none now. Asking marks the texture drawn in `frame` (`None` with no device) and wanted when it is parked.
    pub fn index_noise(&mut self, null_index: u32, frame: Option<i64>) {
        let [lo, hi] = self.tail.noise;
        let handle = u64::from(hi) << 32 | u64::from(lo);
        let index = if handle == 0 { 0 } else { vk_index_of_handle(handle, frame) };
        self.tail.noise = [if index == 0 { null_index } else { index }, 0];
    }

    /// The block as a stage reads it, into `out`; [`bytes`] of it, or 0 when `out` is shorter.
    pub fn write(&self, scalar: bool, out: &mut [u8]) -> usize {
        let n = bytes(scalar);
        let Some(out) = out.get_mut(..n) else { return 0 };
        let me = bytemuck::bytes_of(self);
        if scalar {
            out.copy_from_slice(me);
            return n;
        }
        out.fill(0);
        out[..HEAD].copy_from_slice(&me[..HEAD]);
        let (lanes, tail) = out[HEAD..].split_at_mut(5 * WINDS * VEC4);
        let (pos, floats) = lanes.split_at_mut(WINDS * VEC4);
        for (to, from) in pos.chunks_exact_mut(VEC4).zip(&self.wind_pos) {
            to[..12].copy_from_slice(bytemuck::bytes_of(from));
        }
        for (to, from) in floats.chunks_exact_mut(VEC4).zip(self.wind.as_flattened()) {
            to[..4].copy_from_slice(&from.to_ne_bytes());
        }
        tail.copy_from_slice(&me[me.len() - TAIL..]);
        n
    }
}

#[cfg(test)]
mod tests;
