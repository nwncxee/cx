//! The loose block of a world program: a batch's lit, unlit or content stage, and a content pair's caster. The shim gathers
//! the values into term structs and one call fills the block and stages it in the frame's arena ([`FillState::stage`]).
//!
//! **What a block follows.** Its bytes are a function of the four structs a fill is handed and of nothing else, so the shim
//! may keep a slice while they compare equal byte for byte: no struct here has padding ([`bytemuck::Pod`]). [`BindTerms`]
//! holds what can change from one bind of a pass to the next; [`FeatTerms`] and [`LitTerms`] what a pass shares.
//!
//! **Tolerance.** A name the program lacks takes nothing; one an author retyped takes the value converted, said once
//! ([`crate::reflect::Loose::of`]). A program without `uWeather` takes no weather term at all.
//!
//! **Lifetime.** A block's layout is handed over once per program ([`FillState::add`]) and goes with it
//! ([`FillState::remove`]) or with its device ([`FillState::forget`]); a handle that outlives either finds nothing.
//! **Thread:** the game's. Lock order: [`FILLS`] before [`super::arena::ARENAS`].

use alloc::boxed::Box;

use bytemuck::{Pod, Zeroable};
use cx_host::platform::sync::SpinMutex;

use super::arena::{ARENAS, ArenaHead};
use super::effect::{Call, Resolved};
use super::slots::{Handle, Slots};
use super::feat::{FeatLocs, FeatTerms, NativeLocs, NativeTerms};
use crate::reflect::{Block, Loc, Loose};

/// Which stage's terms a fill writes ([`BindTerms::kind`]).
pub mod kind {
    /// An unlit, depth, glow occluder or sky dome program.
    pub const UNLIT: u32 = 0;
    /// A lit world program or a content pair's.
    pub const LIT: u32 = 1;
    /// A content pair's caster: the feature terms at the map's size, and its dither.
    pub const CASTER: u32 = 2;
}

/// What one bind has of its own (C# mirror `RustAlloyBindTerms`, 144 bytes). A flag that moves inside a pass is here.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct BindTerms {
    /// `uVP`.
    pub vp: [f32; 16],
    /// `uLightVolMap`.
    pub light_vol_map: [f32; 4],
    /// `uHlColor`, written under [`Self::has_hl`].
    pub hl_colour: [f32; 4],
    /// `uMirrorZ`.
    pub mirror_z: f32,
    /// `uViz`.
    pub viz: i32,
    /// `uLightRecOn`, `uLightVolLive`, `uDisplayBlend`, `uFbBound`, `uOit`.
    pub light_rec: i32,
    pub light_vol_live: i32,
    pub display_blend: i32,
    pub fb_bound: i32,
    pub oit: i32,
    /// `uCapture`: 0 the screen, 1 the probe, 2 the planar mirror.
    pub capture: i32,
    /// `uLmMoverOff`.
    pub lm_mover_off: i32,
    /// `uCastDither`.
    pub cast_dither: i32,
    /// A [`kind`].
    pub kind: u32,
    pub has_hl: u32,
}

/// What a pass's lit binds share past the [`FeatTerms`] (C# mirror `RustAlloyLitTerms`, 448 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LitTerms {
    /// `uCoverVp`, `uSkyVp`.
    pub cover_vp: [f32; 16],
    pub sky_vp: [f32; 16],
    /// `uMaterial`, `uWeather`, `uWeatherLook`, `uSnowLook`, `uSnowLight`, `uSnowPom`.
    pub material: [f32; 4],
    pub weather: [f32; 4],
    pub weather_look: [f32; 4],
    pub snow_look: [f32; 4],
    pub snow_light: [f32; 4],
    pub snow_pom: [f32; 4],
    /// `uCoverLayer`, `uWxEdge`, `uWxRun`, `uTrackBounds`, `uCoverEsmP`.
    pub cover_layer: [f32; 4],
    pub wx_edge: [f32; 4],
    pub wx_run: [f32; 4],
    pub track_bounds: [f32; 4],
    pub cover_esm: [f32; 4],
    /// `uWxMapXf`, `uWxMapP`, `uSkyTerm`.
    pub wx_map_xf: [f32; 4],
    pub wx_map_p: [f32; 4],
    pub sky_term: [f32; 4],
    /// `uSnowArea`, `uSnowMapXf`, `uSnowForm`.
    pub snow_area: [f32; 4],
    pub snow_map: [f32; 4],
    pub snow_form: [f32; 4],
    /// `uDecalZ`, `uLightOcc`.
    pub decal_z: [f32; 2],
    pub light_occ: [f32; 2],
    /// `uAoCutout`, `uAoMapOff`, `uWxCache`.
    pub ao_cutout: f32,
    pub ao_map_off: f32,
    pub wx_cache: f32,
    /// `uSsaoHalf`, `uLocalCubes`, `uLmPages`, `uLmMovers`.
    pub ssao_half: i32,
    pub cubes: i32,
    pub lm_pages: i32,
    pub lm_movers: i32,
    pub _pad: i32,
}

/// Everything one fill reads.
#[derive(Clone, Copy)]
pub struct Terms<'a> {
    pub bind: &'a BindTerms,
    pub feat: &'a FeatTerms,
    /// Read under [`kind::LIT`].
    pub lit: Option<&'a LitTerms>,
    /// A program built from a native stage takes that stage's frame terms.
    pub native: Option<&'a NativeTerms>,
}

/// The weather's own members in a lit stage, all written or none.
struct WeatherLocs {
    weather: Loc,
    look: Loc,
    snow_look: Loc,
    snow_light: Loc,
    snow_pom: Loc,
    snow_area: Loc,
    snow_map: Loc,
    snow_form: Loc,
    cover_vp: Loc,
    cover_layer: Loc,
    edge: Loc,
    cache: Loc,
    run: Loc,
    track_bounds: Loc,
}

/// Where a program keeps every term, resolved by name once.
struct Locs {
    vp: Loc,
    viz: Loc,
    tint: Loc,
    ao_cutout: Loc,
    ao_map_off: Loc,
    ssao_half: Loc,
    mirror_z: Loc,
    light_rec: Loc,
    light_vol_map: Loc,
    light_vol_live: Loc,
    display_blend: Loc,
    fb_bound: Loc,
    oit: Loc,
    capture: Loc,
    feat: FeatLocs,
    cubes: Loc,
    decal_z: Loc,
    light_occ: Loc,
    material: Loc,
    weather: WeatherLocs,
    cover_esm: Loc,
    wx_map_xf: Loc,
    wx_map_p: Loc,
    sky_vp: Loc,
    sky_term: Loc,
    lm_pages: Loc,
    lm_movers: Loc,
    lm_mover_off: Loc,
    hl_colour: Loc,
    cast_dither: Loc,
    native: NativeLocs,
}

impl Locs {
    fn of(p: &Loose) -> Self {
        Self {
            vp: p.loc("uVP"),
            viz: p.loc("uViz"),
            tint: p.loc("uTint"),
            ao_cutout: p.loc("uAoCutout"),
            ao_map_off: p.loc("uAoMapOff"),
            ssao_half: p.loc("uSsaoHalf"),
            mirror_z: p.loc("uMirrorZ"),
            light_rec: p.loc("uLightRecOn"),
            light_vol_map: p.loc("uLightVolMap"),
            light_vol_live: p.loc("uLightVolLive"),
            display_blend: p.loc("uDisplayBlend"),
            fb_bound: p.loc("uFbBound"),
            oit: p.loc("uOit"),
            capture: p.loc("uCapture"),
            feat: FeatLocs::of(&|n: &str| p.loc(n)),
            cubes: p.loc("uLocalCubes"),
            decal_z: p.loc("uDecalZ"),
            light_occ: p.loc("uLightOcc"),
            material: p.loc("uMaterial"),
            weather: WeatherLocs {
                weather: p.loc("uWeather"),
                look: p.loc("uWeatherLook"),
                snow_look: p.loc("uSnowLook"),
                snow_light: p.loc("uSnowLight"),
                snow_pom: p.loc("uSnowPom"),
                snow_area: p.loc("uSnowArea"),
                snow_map: p.loc("uSnowMapXf"),
                snow_form: p.loc("uSnowForm"),
                cover_vp: p.loc("uCoverVp"),
                cover_layer: p.loc("uCoverLayer"),
                edge: p.loc("uWxEdge"),
                cache: p.loc("uWxCache"),
                run: p.loc("uWxRun"),
                track_bounds: p.loc("uTrackBounds"),
            },
            cover_esm: p.loc("uCoverEsmP"),
            wx_map_xf: p.loc("uWxMapXf"),
            wx_map_p: p.loc("uWxMapP"),
            sky_vp: p.loc("uSkyVp"),
            sky_term: p.loc("uSkyTerm"),
            lm_pages: p.loc("uLmPages"),
            lm_movers: p.loc("uLmMovers"),
            lm_mover_off: p.loc("uLmMoverOff"),
            hl_colour: p.loc("uHlColor"),
            cast_dither: p.loc("uCastDither"),
            native: NativeLocs::of(&|n: &str| p.loc(n)),
        }
    }

    /// `t` by name into the zeroed block. Hot: allocates nothing.
    fn write(&self, b: &mut Block<'_>, t: &Terms<'_>) {
        let k = t.bind;
        match k.kind {
            kind::CASTER => {
                self.feature_terms(b, t.feat);
                b.i32(self.cast_dither, k.cast_dither);
            }
            kind::LIT => {
                if let Some(l) = t.lit {
                    self.lit_terms(b, k, t.feat, l);
                }
            }
            _ => {
                b.mat4(self.vp, &k.vp);
                b.i32(self.viz, k.viz);
                b.vec3(self.tint, [1.0; 3]);
                b.i32(self.oit, k.oit);
                b.i32(self.display_blend, k.display_blend);
                self.feature_terms(b, t.feat);
            }
        }
        if k.has_hl != 0 {
            b.vec4(self.hl_colour, k.hl_colour);
        }
        if let Some(n) = t.native {
            self.native.write(b, n);
        }
    }

    fn feature_terms(&self, b: &mut Block<'_>, f: &FeatTerms) {
        self.feat.write(b, f);
        self.feat.write_no_target(b, f);
    }

    fn lit_terms(&self, b: &mut Block<'_>, k: &BindTerms, f: &FeatTerms, l: &LitTerms) {
        b.mat4(self.vp, &k.vp);
        b.i32(self.viz, k.viz);
        b.f32(self.ao_cutout, l.ao_cutout);
        b.f32(self.ao_map_off, l.ao_map_off);
        b.i32(self.ssao_half, l.ssao_half);
        b.f32(self.mirror_z, k.mirror_z);
        b.i32(self.light_rec, k.light_rec);
        b.vec4(self.light_vol_map, k.light_vol_map);
        b.i32(self.light_vol_live, k.light_vol_live);
        b.i32(self.display_blend, k.display_blend);
        b.i32(self.fb_bound, k.fb_bound);
        b.i32(self.oit, k.oit);
        b.i32(self.capture, k.capture);
        self.feature_terms(b, f);
        b.i32(self.cubes, l.cubes);
        b.vec2(self.decal_z, l.decal_z);
        b.vec2(self.light_occ, l.light_occ);
        b.vec4(self.material, l.material);
        self.weather.write(b, l);
        b.vec4(self.cover_esm, l.cover_esm);
        b.vec4(self.wx_map_xf, l.wx_map_xf);
        b.vec4(self.wx_map_p, l.wx_map_p);
        b.mat4(self.sky_vp, &l.sky_vp);
        b.vec4(self.sky_term, l.sky_term);
        b.i32(self.lm_pages, l.lm_pages);
        b.i32(self.lm_movers, l.lm_movers);
        b.i32(self.lm_mover_off, k.lm_mover_off);
    }
}

impl WeatherLocs {
    fn write(&self, b: &mut Block<'_>, l: &LitTerms) {
        if !self.weather.found() {
            return;
        }
        b.vec4(self.weather, l.weather);
        b.vec4(self.look, l.weather_look);
        b.vec4(self.snow_look, l.snow_look);
        b.vec4(self.snow_light, l.snow_light);
        b.vec4(self.snow_pom, l.snow_pom);
        b.vec4(self.snow_area, l.snow_area);
        b.vec4(self.snow_map, l.snow_map);
        b.vec4(self.snow_form, l.snow_form);
        b.mat4(self.cover_vp, &l.cover_vp);
        b.vec4(self.cover_layer, l.cover_layer);
        b.vec4(self.edge, l.wx_edge);
        b.f32(self.cache, l.wx_cache);
        b.vec4(self.run, l.wx_run);
        b.vec4(self.track_bounds, l.track_bounds);
    }
}

struct Fill {
    loose: Loose,
    locs: Box<Locs>,
    /// An effect's program: where its terms sit, from its first fill on.
    effect: Option<Resolved>,
}

impl Fill {
    /// `c` into the zeroed block. `None` for a call its kind refuses.
    fn effect(&mut self, c: &Call<'_>) -> Option<&[u8]> {
        Resolved::fill(&mut self.effect, &mut self.loose, c)
    }

    /// Do `words` words make `draws` draws of the members an effect has of its own?
    fn owns(&self, words: usize, draws: usize) -> bool {
        self.effect.as_ref().is_some_and(|e| e.own_words() != 0 && words == draws * e.own_words())
    }
}

/// A block of `key` was not filled: noted, so that the pass sitting out is not said to lack room.
fn refused(key: usize) {
    ARENAS.lock().head(key, ArenaHead::refused);
}

/// Every world program's block, by handle.
pub struct FillState {
    fills: Slots<Fill>,
}

impl FillState {
    pub const fn new() -> Self {
        Self { fills: Slots::new() }
    }

    /// Takes program `loose` of the device `key` (0 for a check's), its names resolved. Cold: once per program.
    pub fn add(&mut self, key: usize, loose: Loose) -> Handle {
        self.fills.add(key, Fill { locs: Box::new(Locs::of(&loose)), loose, effect: None })
    }

    /// The block of program `h`: its members and its size, for a check or a line of the log.
    pub fn loose(&mut self, key: usize, h: Handle) -> Option<&Loose> {
        self.fills.get(key, h).map(|f| &f.loose)
    }

    /// The program was freed. False for a handle nothing answers to.
    pub fn remove(&mut self, key: usize, h: Handle) -> bool {
        self.fills.remove(key, h)
    }

    /// The device was destroyed, and its programs with it.
    pub fn forget(&mut self, key: usize) {
        self.fills.forget(key);
    }

    /// Fills program `h`'s block with `t` and stages it in the arena of `key`: at `reuse` when the slice there, the one the
    /// program staged last this frame (negative for none), holds the same bytes. Its offset, or -1: the arena is full
    /// (said), or `h` is no program of `key`. Hot: allocates nothing.
    pub fn stage(&mut self, key: usize, h: Handle, t: &Terms<'_>, reuse: i32) -> i32 {
        let Some(Fill { loose, locs, .. }) = self.fills.get(key, h).filter(|_| t.bind.kind != kind::LIT || t.lit.is_some()) else {
            refused(key);
            return -1;
        };
        let block = loose.write(|b| locs.write(b, t));
        ARENAS.lock().head(key, |a| a.stage_or(block, reuse)).unwrap_or(-1)
    }

    /// Fills program `h`'s block with an effect's terms and stages it in the arena of `key`, or finds it at `reuse` as
    /// [`Self::stage`] does. Its offset, or -1: the arena is full (said), `h` is no program of `key`, or the call lacks what
    /// its kind reads. Hot: allocates nothing past the program's first.
    pub fn effect(&mut self, key: usize, h: Handle, c: &Call<'_>, reuse: i32) -> i32 {
        let Some(block) = self.fills.get(key, h).and_then(|f| f.effect(c)) else {
            refused(key);
            return -1;
        };
        ARENAS.lock().head(key, |a| a.stage_or(block, reuse)).unwrap_or(-1)
    }

    /// [`Self::effect`] into `out`, for a pass that stages its own blocks as it records. False when refused, or `out` is not
    /// the block's length.
    pub fn effect_into(&mut self, key: usize, h: Handle, c: &Call<'_>, out: &mut [u8]) -> bool {
        match self.fills.get(key, h).and_then(|f| f.effect(c)) {
            Some(block) if block.len() == out.len() => {
                out.copy_from_slice(block);
                true
            }
            _ => false,
        }
    }

    /// The blocks of a run of draws that differ in their own members alone ([`super::effect::Effect::OWN`]): `own` holds
    /// each draw's, one after the other, `at` takes their offsets. A draw like the one before it takes its slice; so does a
    /// plain one (a single member of 1) after the first of them. False when refused or the arena is full (said).
    pub fn effect_each(&mut self, key: usize, h: Handle, c: &Call<'_>, own: &[f32], at: &mut [i32]) -> bool {
        let filled = self.fills.get(key, h).and_then(|f| f.effect(c).is_some().then_some(f));
        let Some(Fill { loose, effect: Some(e), .. }) = filled.filter(|f| f.owns(own.len(), at.len())) else {
            refused(key);
            return false;
        };
        let n = e.own_words();
        let (mut last, mut plain): (Option<(&[f32], i32)>, Option<i32>) = (None, None);
        for (own, at) in own.chunks_exact(n).zip(at) {
            *at = match (last, plain) {
                (Some((was, at)), _) if was == own => at,
                (_, Some(at)) if own == [1.0] => at,
                _ => {
                    let block = loose.rewrite(|b| e.write_own(b, own));
                    let at = ARENAS.lock().head(key, |a| a.stage(block)).unwrap_or(-1);
                    if at < 0 {
                        return false;
                    }
                    at
                }
            };
            last = Some((own, *at));
            if own == [1.0] {
                plain = Some(*at);
            }
        }
        true
    }
}

impl Default for FillState {
    fn default() -> Self {
        Self::new()
    }
}

/// The lifetime owner of every world program's block.
pub static FILLS: SpinMutex<FillState> = SpinMutex::new(FillState::new());

#[cfg(test)]
mod tests;
