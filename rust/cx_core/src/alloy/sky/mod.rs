//! The sky engine: the CxSky uniform block's schema and the state that fills it. A server configures the
//! engine over `sky.*` policy lines; [`SkyEngine`] keeps what arrived and packs the whole block once a frame: two
//! profiles blended field by field (each field by its schema blend, each layer by its own weight), and the live state
//! (sun, moon and star frame, weather, flash, comet, Tears, engine time) resolved for that frame. No astronomy: the
//! server decides where things are and how fast they move, the engine only rotates and eases.
//!
//! The block's layout is generated: `tools/sky/schema.tsv` is the source, `tools/sky/gen.py` writes [`schema_gen`]
//! and `managed/Alloy/Shaders/cx_se_block.glsl` from it. The looks (named profiles every client holds) are data, not
//! code: [`looks`] reads them from `cx_skylooks.2da`.

mod engine;
pub mod lightning;
pub mod looks;
pub mod photo;
#[rustfmt::skip]
mod photo_ui_gen;
mod session;
pub mod world;
pub mod timeline;
#[rustfmt::skip]
pub mod schema_gen;
#[cfg(test)]
mod carry_tests;
#[cfg(test)]
mod lightning_tests;
#[cfg(test)]
mod looks_tests;
#[cfg(test)]
mod photo_tests;
#[cfg(test)]
mod saved_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod timeline_tests;
#[cfg(test)]
mod animate_tests;

pub use engine::{DirectSky, MAX_OVERLAYS, MAX_PROFILE_ID, MAX_PROFILES, SceneNow, SkyEngine};
pub use session::{MODE_AUTO, MODE_OFF, MODE_ON, Report, SkySession};
pub use world::World;
pub use looks::{LookSet, LooksFrom};
pub use schema_gen::{FIELDS, SKY_FLOATS, SKY_VEC4S, off};

/// How a field blends between the two drawn profiles.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Blend {
    /// `mix(a, b, w)`, per lane.
    Lerp,
    /// `mix` in decoded gamma-2.2 space, re-encoded: the shader writes these straight to the frame.
    Colour,
    /// The first profile's below weight 0.5, else the second's: named values and arrays.
    Pick,
    /// `mix`, the first lane an angle in degrees that goes the short way round.
    Bearing,
}

/// Which weight blends a field: the engine writes `State`, `Global` and `Atmosphere` take the profile weight, a
/// layer's values take that layer's weight, and a feature of its own (`Veins`, `Tears`, `Motes`, `Nebula`,
/// `Nebulae`, `Aurora`, `Suns`, `Moons`, `Planets`, `Eclipse`, `Optics`, `Fogbank`, `Shafts`, `Lightning`,
/// `Strays`) takes the profile weight.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Group {
    State,
    Global,
    Atmosphere,
    Clouds,
    Sun,
    Moon,
    Stars,
    Horizon,
    Veins,
    Tears,
    Motes,
    Nebula,
    Nebulae,
    Aurora,
    Suns,
    Moons,
    Planets,
    Eclipse,
    Optics,
    Fogbank,
    Shafts,
    Lightning,
    Strays,
}

/// One field of the block: `width` floats from float `offset`.
#[derive(Copy, Clone, Debug)]
pub struct Field {
    /// The shader's name for it (the GLSL accessor's name).
    pub name: &'static str,
    /// Its first float in the block.
    pub offset: usize,
    /// Its float count.
    pub width: usize,
    /// A `float[N]` array (GLSL `NAME(i)`), not a scalar or vector.
    pub array: bool,
    /// One default per float.
    pub defaults: &'static [f32],
    /// Inclusive bounds every float must keep, or `None` for any finite value.
    pub range: Option<(f32, f32)>,
    pub blend: Blend,
    pub group: Group,
    /// In a group of several features (`Nebulae`, `Suns`, `Moons`, `Planets`), the first float of the amount that fades
    /// this field: its own for an amount, `None` for a field they all share and in every other group.
    pub amount: Option<usize>,
}

/// The field named `name`, if the block has one. ASCII case is ignored: chat lowercases what a player types, and
/// the schema's names differ by more than case.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn field(name: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}