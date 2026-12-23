//! The loose blocks of the effects: the sky, the storm, the sprites and what moves them. A stage's terms are one struct the
//! shim gathers whole, and [`effects!`] is the one list of what each term is called and written as: it makes the struct,
//! its names and its writer. One call fills a block ([`super::fill::FillState::effect`]).
//!
//! **Tolerance.** As [`super::fill`]: a name the program lacks takes nothing, one an author retyped the value converted, said
//! once. A term marked `if` a bit is written only under that bit of its struct's `has`.
//!
//! **Lifetime.** A kind's names are resolved at a program's first fill of that kind and go with the program.
//! **Thread:** the game's.

use alloc::format;
use alloc::vec::Vec;

use bytemuck::{Pod, Zeroable};

use super::feat::{FeatLocs, FeatTerms, NativeLocs, NativeTerms};
use crate::reflect::{Block, Loc, Loose};

/// Which of the engine's live world state a stage takes beside its own terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feat {
    None,
    /// The scene's fog alone.
    Fog,
    All,
}

/// One effect's terms (C# mirror `RustAlloy*Terms`): every struct [`effects!`] makes is one, and nothing else.
pub trait Effect: Pod {
    /// The kind the shim names it by.
    const KIND: u32;
    const FEAT: Feat;
    /// The members a draw has of its own, and the words of each ([`super::fill::FillState::effect_each`]).
    const OWN: &'static [(&'static str, usize)];

    /// Hands `each` the name of every place [`Self::write`] is given, in order.
    fn names(each: &mut dyn FnMut(&str));

    /// The terms into the zeroed block, `at` their places. Hot: allocates nothing.
    fn write(&self, b: &mut Block<'_>, at: &[Loc]);
}

/// A field's type by the writer it goes through.
macro_rules! lane {
    (f32) => { f32 };
    (vec2) => { [f32; 2] };
    (vec3) => { [f32; 3] };
    (vec4) => { [f32; 4] };
    (mat4) => { [f32; 16] };
    (i32) => { i32 };
    (ivec2) => { [i32; 2] };
    (ivec3) => { [i32; 3] };
    (ivec4) => { [i32; 4] };
    (each_vec4 $n:tt) => { [[f32; 4]; $n] };
    (each_i32 $n:tt) => { [i32; $n] };
    (u32) => { u32 };
    (u32 $n:tt) => { [u32; $n] };
}

/// The writes: a matrix and an array go by reference.
macro_rules! put {
    ($b:ident, $at:expr, $v:expr, mat4) => { $b.mat4($at, &$v) };
    ($b:ident, $at:expr, $v:expr, each_vec4 $n:tt) => { $b.each_vec4($at, &$v) };
    ($b:ident, $at:expr, $v:expr, each_i32 $n:tt) => { $b.each_i32($at, &$v) };
    ($b:ident, $at:expr, $v:expr, $w:ident) => { $b.$w($at, $v) };
}

/// `Name = KIND n, Feat [, also module] [, each [..]] { field: writer [n] = "uniform" [if bit], .. ; field: type, .. }`: the
/// terms, what each is called, and after the semicolon what the terms carry that is no uniform of its own. The module takes
/// the names and the writes a list cannot say; `each` names what a draw has of its own.
macro_rules! effects {
    ($( $(#[$m:meta])* $name:ident = $kind:ident $id:literal, $feat:ident $(, also $also:ident)? $(, each [ $( ($own:literal, $words:literal) ),* ])? {
        $( $f:ident : $w:ident $([$n:tt])? = $u:literal $(if $bit:literal)? ),* $(,)? $(; $( $(#[$xm:meta])* $x:ident : $xw:ident $([$xn:tt])? ),* $(,)? )?
    } )*) => {
        /// The kinds as the shim names them.
        pub mod kind {
            $( pub const $kind: u32 = $id; )*
        }
        $(
            $(#[$m])*
            #[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
            #[repr(C)]
            pub struct $name {
                $( pub $f: lane!($w $($n)?), )*
                $( $( $(#[$xm])* pub $x: lane!($xw $($xn)?), )* )?
            }

            impl Effect for $name {
                const KIND: u32 = $id;
                const FEAT: Feat = Feat::$feat;
                const OWN: &'static [(&'static str, usize)] = &[ $( $( ($own, $words) ),* )? ];

                fn names(each: &mut dyn FnMut(&str)) {
                    $( each($u); )*
                    $( $also::names(each); )?
                }

                fn write(&self, b: &mut Block<'_>, at: &[Loc]) {
                    let mut l = at.iter().copied();
                    let mut next = || l.next().unwrap_or_default();
                    $( {
                        let at = next();
                        $( if self.has & $bit != 0 )? { put!(b, at, self.$f, $w $($n)?); }
                    } )*
                    $( $also::write(self, b, &mut next); )?
                }
            }
        )*
        /// Every kind, by number.
        static KINDS: &[Kind] = &[$( Kind::of::<$name>() ),*];
    };
}

effects! {
    /// A sky dome.
    SkyTerms = SKY 0, All, also sky_lanes {
        vp: mat4 = "uVP",
        view_inv: mat4 = "uViewInv",
        global: vec4 = "globalColor",
        tint: vec3 = "uTint",
        sky_fog: f32 = "uSkyFog",
        viz: i32 = "uViz",
        capture: i32 = "uCapture",
        tex_mask: i32 = "uSkyTexMask",
        noise_bound: i32 = "uSkyNoiseBound";
        /// A bit a lane the pair's parameters fill, and one a lane the material sets.
        lanes_used: u32 [2], lanes_on: u32 [2], lanes: each_vec4 [64],
    }

    /// The storm's clouds and its flash over the scene.
    StormSkyTerms = STORM_SKY 1, None {
        inv_vp: mat4 = "uStormInvVp",
        proj: mat4 = "uProj",
        params: vec4 = "uStormParams",
        flash_dir: vec4 = "uFlashDir",
        sky_grade: vec4 = "uSkyGrade",
        eye: vec3 = "uEyePos",
        flash_color: vec3 = "uFlashColor",
        flash_tail: vec3 = "uFlashTail",
        wind_drift: vec2 = "uWindDrift",
        sky_tone: i32 = "uSkyTone",
        mode: i32 = "uStormMode",
    }

    /// The storm's bolts.
    StormBoltTerms = STORM_BOLT 2, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        params: vec4 = "uStormBolt",
        sky_grade: vec4 = "uSkyGrade",
        eye: vec3 = "uEyePos",
        flash_color: vec3 = "uFlashColor",
        flash_tail: vec3 = "uFlashTail",
        screen: vec2 = "uScreen",
        sky_tone: i32 = "uSkyTone",
        far: i32 = "uBoltFar",
    }

    /// One light shaft's volume.
    BeamTerms = BEAM 3, None {
        model: mat4 = "uModel",
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        src: vec4 = "uProjSrc",
        color: vec4 = "uColor",
        z_clip: f32 = "uZClip",
    }

    /// The light halos, with an authored flare or without.
    HaloTerms = HALO 4, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        gain: f32 = "uGain",
        viz: i32 = "uViz",
        textured: i32 = "uTextured",
    }

    /// The highlight's glow quads.
    GlowTerms = GLOW 5, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        view_rect: vec4 = "uViewRect",
        unjitter: vec2 = "uUnjitter",
        mask_on: f32 = "uMaskOn",
    }

    /// A highlighted group's mask.
    MaskTerms = MASK 6, None {
        vp: mat4 = "uVP",
        color: vec3 = "uColor",
    }

    /// The movers' velocity.
    MoverTerms = MOVER 7, None {
        vp: mat4 = "uVP",
        prev_vp: mat4 = "uPrevVP",
        jitter: vec2 = "uJitter",
        size: vec2 = "uSize",
        dangly: ivec2 = "uDangly",
    }

    /// A particle layer's groups. `uEmissive` is each group's own ([`super::fill::FillState::effect_each`]); the last three are a
    /// lit group's alone.
    ParticleTerms = PARTICLE 8, Fog, each [("uEmissive", 1)] {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        eye: vec3 = "uEye",
        emissive: f32 = "uEmissive",
        additive: i32 = "uAdditive",
        react: i32 = "uReactOn",
        lit: i32 = "uLit",
        viz: i32 = "uViz",
        soft: i32 = "uSoftOn",
        cubes: i32 = "uLocalCubes" if 1,
        sun_media: f32 = "uSunMedia" if 1,
        local_media: f32 = "uLocalMedia" if 1;
        has: u32,
    }

    /// The particles' velocity.
    ParticleMotionTerms = PARTICLE_MOTION 9, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        prev_vp: mat4 = "uPrevVP",
        eye: vec3 = "uEye",
        jitter: vec2 = "uJitter",
        size: vec2 = "uSize",
        additive: i32 = "uAdditive",
    }

    /// The precipitation's velocity: a drop, flake or drip as it is drawn, and where the camera stood.
    WeatherTerms = WEATHER 10, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        cover_vp: mat4 = "uCoverVp",
        vp: mat4 = "uVp",
        prev_vp: mat4 = "uPrevVP",
        eye: vec3 = "uEye",
        centre: vec3 = "uCentre",
        fall: vec3 = "uFall",
        tint: vec3 = "uTint",
        extent: vec2 = "uBox",
        quad: vec2 = "uQuad",
        jitter: vec2 = "uJitter",
        size: vec2 = "uSize",
        phase: f32 = "uPhase",
        time: f32 = "uTime",
        drift: f32 = "uDrift",
        alpha: f32 = "uAlpha",
        soft: f32 = "uSoft",
        back: f32 = "uBack",
        cover_layer: f32 = "uCoverLayer",
        cover_soft: f32 = "uCoverSoft",
        speed: f32 = "uSpeed",
        blur: f32 = "uBlur",
        px_scale: f32 = "uPxScale",
        kind: i32 = "uKind",
        viz: i32 = "uViz",
        lit: i32 = "uLit",
    }
}

/// A content sky's own parameters, a value and a switch a lane.
mod sky_lanes {
    use super::*;

    pub fn names(each: &mut dyn FnMut(&str)) {
        for i in 0..64 {
            each(&format!("cxSkyOn{i}"));
            each(&format!("cxSkyP{i}"));
        }
    }

    pub fn write(t: &SkyTerms, b: &mut Block<'_>, next: &mut dyn FnMut() -> Loc) {
        let bit = |m: &[u32; 2], i: usize| m[i / 32] >> (i % 32) & 1;
        for (i, v) in t.lanes.iter().enumerate() {
            let (on, val) = (next(), next());
            if bit(&t.lanes_used, i) != 0 {
                b.i32(on, bit(&t.lanes_on, i) as i32);
                b.vec4(val, *v);
            }
        }
    }
}

struct Kind {
    id: u32,
    bytes: usize,
    feat: Feat,
    own: &'static [(&'static str, usize)],
    names: fn(&mut dyn FnMut(&str)),
    write: fn(&[u8], &mut Block<'_>, &[Loc]),
}

impl Kind {
    const fn of<T: Effect>() -> Self {
        Self { id: T::KIND, bytes: size_of::<T>(), feat: T::FEAT, own: T::OWN, names: T::names, write: write_of::<T> }
    }
}

/// `terms` is `size_of::<T>()` bytes: [`Resolved::write`] checked it.
fn write_of<T: Effect>(terms: &[u8], b: &mut Block<'_>, at: &[Loc]) {
    bytemuck::pod_read_unaligned::<T>(terms).write(b, at);
}

/// The size of `kind`'s terms, 0 for none.
pub fn bytes_of(kind: u32) -> usize {
    KINDS.iter().find(|k| k.id == kind).map_or(0, |k| k.bytes)
}

/// What one fill reads.
#[derive(Clone, Copy)]
pub struct Call<'a> {
    pub kind: u32,
    /// The kind's struct, as bytes.
    pub terms: &'a [u8],
    /// Needed by a kind that takes any of it.
    pub feat: Option<&'a FeatTerms>,
    /// A program built from a native stage takes that stage's frame terms.
    pub native: Option<&'a NativeTerms>,
}

/// Where one program keeps a kind's terms.
pub struct Resolved {
    kind: &'static Kind,
    at: Vec<Loc>,
    /// Where [`Effect::OWN`] sits.
    own: Vec<Loc>,
}

impl Resolved {
    /// `None` for no kind. Cold: once per program and kind.
    pub fn of(kind: u32, p: &Loose) -> Option<Self> {
        let kind = KINDS.iter().find(|k| k.id == kind)?;
        let mut at = Vec::new();
        (kind.names)(&mut |n| at.push(p.loc(n)));
        Some(Self { kind, at, own: kind.own.iter().map(|(n, _)| p.loc(n)).collect() })
    }

    pub fn is(&self, kind: u32) -> bool {
        self.kind.id == kind
    }

    /// How many words a draw has of its own.
    pub fn own_words(&self) -> usize {
        self.kind.own.iter().map(|&(_, n)| n).sum()
    }

    /// One draw's own members, [`Self::own_words`] of them, over a block already filled.
    pub fn write_own(&self, b: &mut Block<'_>, mut words: &[f32]) {
        for (&at, &(_, n)) in self.own.iter().zip(self.kind.own) {
            let (v, rest) = words.split_at(n.min(words.len()));
            words = rest;
            if let &[x] = v {
                b.f32(at, x);
            } else if let Ok(v) = <[f32; 4]>::try_from(v) {
                b.vec4(at, v);
            }
        }
    }

    /// Is `c` everything the kind reads?
    pub fn takes(&self, c: &Call<'_>) -> bool {
        c.terms.len() == self.kind.bytes && (self.kind.feat == Feat::None || c.feat.is_some())
    }

    /// `c`, which the kind [`Self::takes`], into the zeroed block. Hot: allocates nothing.
    pub fn write(&self, b: &mut Block<'_>, c: &Call<'_>, feat: &FeatLocs, native: &NativeLocs) {
        (self.kind.write)(c.terms, b, &self.at);
        match (self.kind.feat, c.feat) {
            (Feat::All, Some(f)) => {
                feat.write(b, f);
                feat.write_no_target(b, f);
            }
            (Feat::Fog, Some(f)) => feat.write_fog(b, f),
            _ => {}
        }
        if let Some(n) = c.native {
            native.write(b, n);
        }
    }
}

#[cfg(test)]
mod tests;
