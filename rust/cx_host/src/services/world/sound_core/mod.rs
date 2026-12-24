//! The Steam Audio mixer behind the engine's OpenAL (docs/audio.md). The engine keeps deciding WHAT plays and keeps
//! its own AL sources; every positional (3D) one is muted in OpenAL and rendered here instead -- HRTF or speaker
//! panning, occlusion and transmission, simulated reflections and pathing through the area's own geometry -- into ONE
//! OpenAL source fed by an AL_SOFT_callback_buffer callback. The muted engine source keeps playing, so every
//! state/offset query the engine makes stays OpenAL's own answer.
//!
//! Threads: the AL shims run on whoever called AL (main thread, AsyncSoundStream); the render runs on "CX sound
//! render" and never calls AL; OpenAL's mixer thread only copies from the render's ring; the simulation runs on "CX
//! sound sim" and the pathing bake on "CX sound bake". One lock guards every table they share and is only ever held
//! for copies. After its first frame the render never waits on it: a frame that finds it taken replays its last
//! snapshot. Steam Audio objects the render touches are created up front, and it frees nothing, so it allocates
//! nothing either.
//!
//! The pure pieces (curves, filters, capture, the preset table) live in `cx_core::services::{sound_mix, sound_presets}`.

pub mod al;
pub mod api;
mod device;
pub mod ipl;
mod render;
mod shims;
mod sim;
mod state;
#[cfg(test)]
mod tests;

/// Calls a resolved entry point that returns nothing; a missing one is skipped.
macro_rules! call {
    ($table:expr, $f:ident ( $($a:expr),* $(,)? )) => {
        if let Some(f) = $table.$f {
            // SAFETY: the table holds the named export of the pinned library, called with its documented arguments.
            unsafe { f($($a),*) };
        }
    };
}

/// Calls a resolved entry point for its result; a missing one answers `$or`.
macro_rules! call_or {
    ($or:expr, $table:expr, $f:ident ( $($a:expr),* $(,)? )) => {
        match $table.$f {
            // SAFETY: as in call.
            Some(f) => unsafe { f($($a),*) },
            None => $or,
        }
    };
}

pub(self) use call;
pub(self) use call_or;

/// Seconds on the monotonic clock.
pub(self) fn now() -> f64 {
    // Not monotonic_secs_f64: on Windows that steps by the 10-16 ms system tick, longer than a whole render frame.
    use crate::platform::clock::{monotonic_ticks, tick_frequency};
    monotonic_ticks() as f64 / tick_frequency().max(1) as f64
}
