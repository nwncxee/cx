//! What can lie on the surfaces of a frame, and the text of a deferred lit program without the rest.
//!
//! A deferred lit program has the code for everything a surface can wear: rain, snow, spilled fluid, blood, the wet of a
//! swim. A driver gives a program the registers of its longest path whether a pixel takes it or not, so what no surface of
//! a frame wears costs that frame on every pixel. [`Surfaces::cut`] is the same text without it, and [`Surfaces::on`] names
//! the cut a frame may draw with. The picture may not tell: a cut is named only while every term it lacks is exactly zero,
//! and otherwise it is [`Surfaces::Any`], the whole text.
//!
//! What a define takes out, and how a frame shows that it has none of it:
//!
//! - `CX_NO_RAIN`: wet surfaces, puddles, ripples, run-off. `uWeather` x and z are 0: once the rain is over they fall to 0
//!   in a straight line (`surface_tick_step`).
//! - `CX_NO_SNOW`: snow, its light, the tracks in it. `uWeather.y` is 0, which falls the same way.
//! - Either of them: the `/weather viz` views. `uWeather.w` is 0.
//! - `CX_NO_STAINS`: fluid on the ground, blood on a blade, skin and things wet from a swim. No page of fluid is in the
//!   decal layer, so `uDecal` is under 5, and the word in the draw's record (`CxDraw::ext2.y`) is the material's own
//!   ([`stained`]).
//!
//! Ground that fluid water has wetted and footprints stay in every cut: the first is there for as long as one stays in an
//! area with such water, the second for minutes after a walk, and both cost little.

use alloc::string::String;

use super::edits::after_version;

/// What lies on a frame's surfaces, by the text that is enough for it. Numbered as the shim's `Surfaces`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Surfaces {
    /// Anything: the whole text.
    #[default]
    Any,
    Dry,
    /// Wet from rain, and no snow.
    Rain,
    /// Under snow, and no rain.
    Snow,
}

/// What the lit pass of a frame is told of its surfaces.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    /// `uWeather`: how wet, how much snow, how full of puddles, and which `/weather viz` view.
    pub weather: [f32; 4],
    /// The decal layer has pages of fluid in it, which `uDecal` 5 and 6 say.
    pub spills: bool,
}

impl Surfaces {
    /// Every one there is a cut for.
    pub const CUTS: [Self; 3] = [Self::Dry, Self::Rain, Self::Snow];

    pub const fn of(n: u32) -> Option<Self> {
        match n {
            0 => Some(Self::Any),
            1 => Some(Self::Dry),
            2 => Some(Self::Rain),
            3 => Some(Self::Snow),
            _ => None,
        }
    }

    /// The cut that lacks nothing frame `f` has. A term that is not a number counts as there.
    pub fn on(f: &Frame) -> Self {
        let [wet, snow, puddles, view] = f.weather.map(|t| t != 0.0);
        match (wet || puddles, snow) {
            _ if view || f.spills => Self::Any,
            (false, false) => Self::Dry,
            (true, false) => Self::Rain,
            (false, true) => Self::Snow,
            (true, true) => Self::Any,
        }
    }

    /// Deferred lit fragment stage `fs` without what these surfaces do not wear. An author's stage takes the same defines: what
    /// it reads of the weather is 0 where it is cut, as it is in the frames that draw it.
    pub fn cut(self, fs: &str) -> String {
        after_version(
            fs,
            match self {
                Self::Any => "",
                Self::Dry => "#define CX_NO_RAIN 1\n#define CX_NO_SNOW 1\n#define CX_NO_STAINS 1\n",
                Self::Rain => "#define CX_NO_SNOW 1\n#define CX_NO_STAINS 1\n",
                Self::Snow => "#define CX_NO_RAIN 1\n#define CX_NO_STAINS 1\n",
            },
        )
    }
}

/// Does the word of a draw's record that says how wet or bloody it is (`CxDraw::ext2.y`) say so? The low four bits are the
/// material's; water writes above them, blood below zero. Such a draw takes the whole text.
pub fn stained(word: f32) -> bool {
    !(0.0..16.0).contains(&word)
}
