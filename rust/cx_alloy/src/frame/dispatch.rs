//! The compute stages that shade or light: the deferred walk, its film, sun, shadow records and mover debt, the blended
//! foliage's light, the baked tile lights' volume, the froxel table, and the fog's two; and the effects' ([`super::effect`]),
//! which bind as a draw does. One call fills a stage's loose
//! block, stages it and the pass block in the frame's arena, and resolves the stage's set 0 ([`DispatchState::stage`],
//! [`DispatchState::effect`]); the pass that dispatches it records over that set.
//!
//! **Tolerance.** As [`super::fill`]: a name the stage lacks takes nothing, a retyped one the value converted. A
//! [`kind`] writes its own terms alone, so a member an author adds under another kind's name stays zero.
//!
//! **Lifetime.** A stage is handed over at its first dispatch ([`DispatchState::add`]) and goes when the shim lets go of
//! its reflection ([`DispatchState::remove`]) or with its device ([`DispatchState::forget`]).
//! **Thread:** the game's. Lock order: [`DISPATCHES`] before [`super::arena::ARENAS`].

use alloc::boxed::Box;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::deferred::MAX_CUBES;
use cx_host::platform::sync::SpinMutex;
use cx_vk::types::{BufferBinding, BufferId, ImageBinding};

use super::arena::{ARENAS, ArenaHead};
use super::effect::{Call, Resolved};
use super::feat::{FeatLocs, FeatTerms};
use super::fill::LitTerms;
use super::slots::{Handle, Slots};
use crate::colour::plan::{self, FrameBinds, Own, SetScratch, ubo};
use crate::deferred::plan::{DispatchFrame, DispatchImages, DispatchPlan};
use crate::fog::FogTerms;
use crate::reflect::{Block, Loc, Loose};

/// The rows of dark tiles the fog's light reads.
pub const DARK_ROWS: usize = 32;

/// Which stage's terms a fill writes ([`DispatchTerms::kind`]).
pub mod kind {
    /// The deferred walk, its film, the sun, the mover debt.
    pub const SHADE: u32 = 0;
    /// The per-pixel shadow records, which bind no `CxDeferred`.
    pub const RECORD: u32 = 1;
    /// The blended foliage's light.
    pub const FOLIAGE: u32 = 2;
    /// The baked tile lights' volume.
    pub const VOLUME: u32 = 3;
    /// The froxel table's build.
    pub const TABLE: u32 = 4;
    pub const FOG_LIGHT: u32 = 5;
    pub const FOG_SUM: u32 = 6;
}

/// What a shading dispatch reads (C# mirror `RustAlloyDispatchTerms`, 312 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DispatchTerms {
    /// `uInvVp`, `uProj`, `uView`: [`kind::RECORD`].
    pub inv_vp: [f32; 16],
    pub proj: [f32; 16],
    pub view: [f32; 16],
    /// `uMaterial`.
    pub material: [f32; 4],
    /// `uLightVolMap`, and the volume's own `uLvMap`.
    pub light_vol_map: [f32; 4],
    /// `uRect`: [`kind::RECORD`].
    pub rect: [i32; 4],
    /// `uLightOcc`.
    pub light_occ: [f32; 2],
    /// `uLvRange`: [`kind::VOLUME`].
    pub range: [i32; 2],
    /// `uShSize`: [`kind::RECORD`].
    pub sh_size: [i32; 2],
    /// `uLocalCubes`, `uLmMovers`, `uBinCap`.
    pub cubes: i32,
    pub lm_movers: i32,
    pub bin_cap: i32,
    /// `uLightVolLive`, `uDisplayBlend`: [`kind::FOLIAGE`].
    pub light_vol_live: i32,
    pub display_blend: i32,
    /// `uWalkCount`, `uMoverOccOn`: [`kind::SHADE`].
    pub walk_count: i32,
    pub mover_occ: i32,
    /// `uShRes`, `uLightCount`, `uTiles`: [`kind::RECORD`].
    pub sh_res: i32,
    pub light_count: i32,
    pub tiles: i32,
    /// `uSunMedia`.
    pub sun_media: f32,
    /// A [`kind`].
    pub kind: u32,
}

/// What the froxel table's build reads (C# mirror `RustAlloyTableTerms`, 156 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct TableTerms {
    /// `uView`.
    pub view: [f32; 16],
    /// `uGrid`, `uLightCount`, `uBinCap`, `uTally`, `uVolLive`.
    pub grid: [i32; 3],
    pub light_count: i32,
    pub bin_cap: i32,
    pub tally: i32,
    pub vol_live: i32,
    /// `uProjXY`, `uZ`, `uReach`, `uLightFloor`, `uLightFar`.
    pub proj_xy: [f32; 2],
    pub z: [f32; 2],
    pub reach: f32,
    pub light_floor: [f32; 2],
    pub light_far: f32,
    /// `uAtten`, `uHot`, `uRel`, `uPad`.
    pub atten: [f32; 2],
    pub hot: [f32; 2],
    pub rel: [f32; 2],
    pub pad: [f32; 2],
}

/// Everything one fill reads. A fill that lacks what its kind needs is refused.
#[derive(Clone, Copy)]
pub struct Terms<'a> {
    pub of: &'a DispatchTerms,
    /// The fog half is read, by a stage that declares `uFogParams`: [`kind::SHADE`], [`kind::RECORD`], [`kind::FOLIAGE`].
    pub feat: Option<&'a FeatTerms>,
    /// The weather, cover, map and sky terms: [`kind::FOLIAGE`]; the cover view and layer: [`kind::FOG_LIGHT`].
    pub lit: Option<&'a LitTerms>,
    /// [`kind::TABLE`].
    pub table: Option<&'a TableTerms>,
    /// [`kind::FOG_LIGHT`], [`kind::FOG_SUM`].
    pub fog: Option<&'a FogTerms>,
    /// One float a cube slot: `uSlotLight`, or the table's `uDynPage`.
    pub slots: &'a [f32],
    /// `uVfHidden`, a row of tiles each.
    pub dark: &'a [i32],
}

/// The pass block a dispatch reads, staged with it ([`super::arena::ArenaHead::pass`]).
#[derive(Clone, Copy, Debug)]
pub struct PassIn<'a> {
    pub block: &'a [u8],
    pub stamp: i64,
    pub mips: f32,
    pub since: i32,
}

/// What set 0 is resolved against.
#[derive(Clone, Copy)]
pub struct SetIn<'a> {
    pub frame: &'a DispatchFrame,
    pub images: &'a DispatchImages,
    /// The images the shim finds by a declaration's name: the lightmap's pages, the weather's maps.
    pub named: &'a [ImageBinding],
    /// [`crate::device::PassDevice::frame`], what a texture bound by the engine's name is marked drawn in.
    pub now: i64,
}

/// Where a stage's blocks went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct Staged {
    pub loose: i32,
    /// -1 when no pass block was asked for.
    pub pass: i32,
}

/// The fog medium's members, which both fog stages declare.
struct FogLocs {
    grid: Loc,
    z: Loc,
    inv_vp: Loc,
    eye: Loc,
    fwd: Loc,
    med: Loc,
    origin: Loc,
    bank: Loc,
    aerial: Loc,
    height: Loc,
    noise: Loc,
    drift: Loc,
    ambient: Loc,
    sky: Loc,
    sun: Loc,
    local: Loc,
    phase: Loc,
    jitter: Loc,
    prev_vp: Loc,
    prev_z: Loc,
    rain: Loc,
    cover_vp: Loc,
    cover_layer: Loc,
    hidden: Loc,
    tiles: Loc,
    local_media: Loc,
}

/// Where a stage keeps every term, resolved by name once.
struct Locs {
    cubes: Loc,
    material: Loc,
    light_occ: Loc,
    lm_movers: Loc,
    bin_cap: Loc,
    light_vol_map: Loc,
    light_vol_live: Loc,
    walk_count: Loc,
    mover_occ: Loc,
    slot_light: Loc,
    sun_media: Loc,
    display_blend: Loc,
    rect: Loc,
    inv_vp: Loc,
    proj: Loc,
    view: Loc,
    sh_size: Loc,
    sh_res: Loc,
    light_count: Loc,
    tiles: Loc,
    feat: FeatLocs,
    sky_vp: Loc,
    sky_term: Loc,
    weather: Loc,
    weather_look: Loc,
    cover_vp: Loc,
    cover_layer: Loc,
    wx_edge: Loc,
    wx_map_xf: Loc,
    wx_map_p: Loc,
    lv_map: Loc,
    lv_range: Loc,
    grid: Loc,
    proj_xy: Loc,
    z: Loc,
    reach: Loc,
    light_floor: Loc,
    light_far: Loc,
    vol_live: Loc,
    atten: Loc,
    hot: Loc,
    rel: Loc,
    pad: Loc,
    tally: Loc,
    dyn_page: Loc,
    fog: FogLocs,
}

impl FogLocs {
    fn of(p: &Loose) -> Self {
        Self {
            grid: p.loc("uVfGrid"),
            z: p.loc("uVfZ"),
            inv_vp: p.loc("uVfInvVp"),
            eye: p.loc("uVfEye"),
            fwd: p.loc("uVfFwd"),
            med: p.loc("uVfMed"),
            origin: p.loc("uVfOrigin"),
            bank: p.loc("uVfBank"),
            aerial: p.loc("uVfAerial"),
            height: p.loc("uVfHeight"),
            noise: p.loc("uVfNoise"),
            drift: p.loc("uVfDrift"),
            ambient: p.loc("uVfAmbient"),
            sky: p.loc("uVfSky"),
            sun: p.loc("uVfSun"),
            local: p.loc("uVfLocal"),
            phase: p.loc("uVfPhase"),
            jitter: p.loc("uVfJitter"),
            prev_vp: p.loc("uVfPrevVp"),
            prev_z: p.loc("uVfPrevZ"),
            rain: p.loc("uVfRain"),
            cover_vp: p.loc("uVfCoverVp"),
            cover_layer: p.loc("uVfCoverLayer"),
            hidden: p.loc("uVfHidden"),
            tiles: p.loc("uVfTiles"),
            local_media: p.loc("uLocalMedia"),
        }
    }

    /// The grid and the medium, which both stages take.
    fn medium(&self, b: &mut Block<'_>, t: &FogTerms) {
        b.ivec3(self.grid, [t.w, t.h, t.d]);
        b.vec3(self.z, [t.near, t.far, t.log_z]);
        b.mat4(self.inv_vp, &t.inv_vp);
        b.vec3(self.eye, t.eye);
        b.vec3(self.fwd, t.fwd);
        b.vec4(self.med, t.medium);
        b.vec3(self.origin, t.origin);
        b.vec4(self.bank, t.bank);
        b.f32(self.aerial, t.aerial);
    }

    fn light(&self, b: &mut Block<'_>, t: &FogTerms, cover: &LitTerms, dark: &[i32]) {
        b.vec2(self.height, t.height);
        b.vec2(self.noise, t.noise);
        b.vec3(self.drift, t.drift);
        b.vec3(self.ambient, t.ambient);
        b.vec4(self.sky, t.sky_color);
        b.vec4(self.sun, t.sun);
        b.vec3(self.local, t.local);
        b.f32(self.phase, t.phase);
        b.vec3(self.jitter, t.jit);
        b.mat4(self.prev_vp, &t.prev_vp);
        b.vec4(self.prev_z, t.prev_z);
        b.vec2(self.rain, [t.rain, if t.veil != 0 { 0.0 } else { 1.0 }]);
        b.mat4(self.cover_vp, &cover.cover_vp);
        b.f32(self.cover_layer, cover.cover_layer[0]);
        b.each_i32(self.hidden, dark);
        b.ivec3(self.tiles, [t.tiles_w, t.tiles_h, i32::from(t.outside_dark != 0)]);
        b.f32(self.local_media, 1.0);
    }
}

impl Locs {
    fn of(p: &Loose) -> Self {
        Self {
            cubes: p.loc("uLocalCubes"),
            material: p.loc("uMaterial"),
            light_occ: p.loc("uLightOcc"),
            lm_movers: p.loc("uLmMovers"),
            bin_cap: p.loc("uBinCap"),
            light_vol_map: p.loc("uLightVolMap"),
            light_vol_live: p.loc("uLightVolLive"),
            walk_count: p.loc("uWalkCount"),
            mover_occ: p.loc("uMoverOccOn"),
            slot_light: p.loc("uSlotLight"),
            sun_media: p.loc("uSunMedia"),
            display_blend: p.loc("uDisplayBlend"),
            rect: p.loc("uRect"),
            inv_vp: p.loc("uInvVp"),
            proj: p.loc("uProj"),
            view: p.loc("uView"),
            sh_size: p.loc("uShSize"),
            sh_res: p.loc("uShRes"),
            light_count: p.loc("uLightCount"),
            tiles: p.loc("uTiles"),
            feat: FeatLocs::of(&|n: &str| p.loc(n)),
            sky_vp: p.loc("uSkyVp"),
            sky_term: p.loc("uSkyTerm"),
            weather: p.loc("uWeather"),
            weather_look: p.loc("uWeatherLook"),
            cover_vp: p.loc("uCoverVp"),
            cover_layer: p.loc("uCoverLayer"),
            wx_edge: p.loc("uWxEdge"),
            wx_map_xf: p.loc("uWxMapXf"),
            wx_map_p: p.loc("uWxMapP"),
            lv_map: p.loc("uLvMap"),
            lv_range: p.loc("uLvRange"),
            grid: p.loc("uGrid"),
            proj_xy: p.loc("uProjXY"),
            z: p.loc("uZ"),
            reach: p.loc("uReach"),
            light_floor: p.loc("uLightFloor"),
            light_far: p.loc("uLightFar"),
            vol_live: p.loc("uVolLive"),
            atten: p.loc("uAtten"),
            hot: p.loc("uHot"),
            rel: p.loc("uRel"),
            pad: p.loc("uPad"),
            tally: p.loc("uTally"),
            dyn_page: p.loc("uDynPage"),
            fog: FogLocs::of(p),
        }
    }

    /// `t` by name into the zeroed block; `None` when it lacks what its kind reads. Hot: allocates nothing.
    fn write(&self, b: &mut Block<'_>, t: &Terms<'_>) -> Option<()> {
        let d = t.of;
        match d.kind {
            kind::SHADE | kind::RECORD => {
                self.lamps(b, d);
                b.i32(self.lm_movers, d.lm_movers);
                b.i32(self.bin_cap, d.bin_cap);
                b.vec4(self.light_vol_map, d.light_vol_map);
                b.i32(self.walk_count, d.walk_count);
                b.i32(self.mover_occ, d.mover_occ);
                b.each_f32(self.slot_light, t.slots);
                self.fogged(b, t.feat)?;
                b.f32(self.sun_media, d.sun_media);
                if d.kind == kind::RECORD {
                    self.record(b, d);
                }
            }
            kind::FOLIAGE => {
                let l = t.lit?;
                self.lamps(b, d);
                b.vec4(self.light_vol_map, d.light_vol_map);
                b.i32(self.light_vol_live, d.light_vol_live);
                b.f32(self.sun_media, d.sun_media);
                b.i32(self.display_blend, d.display_blend);
                self.fogged(b, t.feat)?;
                self.under_sky(b, l);
            }
            kind::VOLUME => {
                b.i32(self.cubes, d.cubes);
                b.vec4(self.lv_map, d.light_vol_map);
                b.ivec2(self.lv_range, d.range);
            }
            kind::TABLE => self.table(b, t.table?, t.slots),
            kind::FOG_LIGHT => {
                let f = t.fog?;
                b.i32(self.cubes, d.cubes);
                self.fog.medium(b, f);
                self.fog.light(b, f, t.lit?, t.dark);
                b.f32(self.sun_media, d.sun_media);
            }
            kind::FOG_SUM => self.fog.medium(b, t.fog?),
            _ => return None,
        }
        Some(())
    }

    /// What the shared lighting libraries read, whichever stage includes them.
    fn lamps(&self, b: &mut Block<'_>, d: &DispatchTerms) {
        b.i32(self.cubes, d.cubes);
        b.vec4(self.material, d.material);
        b.vec2(self.light_occ, d.light_occ);
    }

    fn fogged(&self, b: &mut Block<'_>, feat: Option<&FeatTerms>) -> Option<()> {
        if self.feat.fogs() {
            self.feat.write_fog(b, feat?);
        }
        Some(())
    }

    fn record(&self, b: &mut Block<'_>, d: &DispatchTerms) {
        b.ivec4(self.rect, d.rect);
        b.mat4(self.inv_vp, &d.inv_vp);
        b.mat4(self.proj, &d.proj);
        b.ivec2(self.sh_size, d.sh_size);
        b.i32(self.sh_res, d.sh_res);
        b.mat4(self.view, &d.view);
        b.i32(self.light_count, d.light_count);
        b.i32(self.tiles, d.tiles);
    }

    fn under_sky(&self, b: &mut Block<'_>, l: &LitTerms) {
        b.mat4(self.sky_vp, &l.sky_vp);
        b.vec4(self.sky_term, l.sky_term);
        // an override without `uWeather` predates the weather: it takes none of it
        if self.weather.found() {
            b.vec4(self.weather, l.weather);
            b.vec4(self.weather_look, l.weather_look);
            b.mat4(self.cover_vp, &l.cover_vp);
            b.vec4(self.cover_layer, l.cover_layer);
            b.vec4(self.wx_edge, l.wx_edge);
        }
        b.vec4(self.wx_map_xf, l.wx_map_xf);
        b.vec4(self.wx_map_p, l.wx_map_p);
    }

    fn table(&self, b: &mut Block<'_>, t: &TableTerms, dyn_page: &[f32]) {
        b.mat4(self.view, &t.view);
        b.ivec3(self.grid, t.grid);
        b.vec2(self.proj_xy, t.proj_xy);
        b.vec2(self.z, t.z);
        b.i32(self.light_count, t.light_count);
        b.f32(self.reach, t.reach);
        b.vec2(self.light_floor, t.light_floor);
        b.f32(self.light_far, t.light_far);
        b.i32(self.bin_cap, t.bin_cap);
        b.i32(self.vol_live, t.vol_live);
        b.vec2(self.atten, t.atten);
        b.vec2(self.hot, t.hot);
        b.vec2(self.rel, t.rel);
        b.vec2(self.pad, t.pad);
        b.i32(self.tally, t.tally);
        b.each_f32(self.dyn_page, dyn_page);
    }
}

struct Stage {
    loose: Loose,
    locs: Box<Locs>,
    plan: DispatchPlan,
    /// An effect's stage: where its terms sit, from its first dispatch on.
    effect: Option<Resolved>,
}

/// Stages `block` in the arena of `key`, then the pass block when `pass` is given: where they went and the arena's buffer.
/// `None` when it is full (said).
fn staged(key: usize, block: &[u8], pass: Option<&PassIn<'_>>) -> Option<(Staged, BufferId)> {
    ARENAS
        .lock()
        .head(key, |a| {
            let loose = a.stage(block);
            let pass = pass.map_or(-1, |p| a.pass(p.block, p.stamp, p.mips, p.since));
            (Staged { loose, pass }, a.buffer)
        })
        .filter(|(at, _)| at.loose >= 0 && (pass.is_none() || at.pass >= 0))
}

/// A block of `key` was not filled: noted, so that the pass sitting out is not said to lack room.
fn refused(key: usize) {
    ARENAS.lock().head(key, ArenaHead::refused);
}

/// The slices [`staged`] answered, as set 0 binds them.
fn slices(at: Staged, buffer: BufferId, loose: usize, pass: Option<&PassIn<'_>>) -> (BufferBinding, Option<BufferBinding>) {
    let of = |at: i32, bytes: usize| BufferBinding { slot: 0, buffer, offset: i64::from(at), bytes: bytes as i64 };
    (of(at.loose, loose), pass.map(|p| of(at.pass, p.block.len())))
}

/// Every dispatch's block and plan, by handle.
pub struct DispatchState {
    stages: Slots<Stage>,
}

impl DispatchState {
    pub const fn new() -> Self {
        Self { stages: Slots::new() }
    }

    /// Takes a stage of the device `key` (0 for a check's), its names resolved. Cold: once per stage loaded.
    pub fn add(&mut self, key: usize, loose: Loose, plan: DispatchPlan) -> Handle {
        self.stages.add(key, Stage { locs: Box::new(Locs::of(&loose)), loose, plan, effect: None })
    }

    /// The shim let go of the stage. False for a handle nothing answers to.
    pub fn remove(&mut self, key: usize, h: Handle) -> bool {
        self.stages.remove(key, h)
    }

    /// The device was destroyed, and its stages with it.
    pub fn forget(&mut self, key: usize) {
        self.stages.forget(key);
    }

    /// The plan of stage `h`.
    pub fn plan(&mut self, key: usize, h: Handle) -> Option<&DispatchPlan> {
        self.stages.get(key, h).map(|s| &s.plan)
    }

    /// Fills stage `h`'s block with `t` and stages it in the arena of `key`, then the pass block when `pass` is given, and
    /// resolves set 0 into `set`'s scratch over both. `None` when the arena is full (said), the terms lack what the kind
    /// reads, or `h` is no stage of `key`: the dispatch is not recorded. Hot: allocates nothing.
    pub fn stage(
        &mut self,
        key: usize,
        h: Handle,
        t: &Terms<'_>,
        pass: Option<&PassIn<'_>>,
        set: Option<(&SetIn<'_>, &mut SetScratch)>,
    ) -> Option<Staged> {
        let fits = t.slots.len() <= MAX_CUBES && t.dark.len() <= DARK_ROWS;
        let Some(Stage { loose, locs, plan, .. }) = self.stages.get(key, h).filter(|_| fits) else {
            refused(key);
            return None;
        };
        let mut whole = None;
        let block = loose.write(|b| whole = locs.write(b, t));
        if whole.is_none() {
            refused(key);
            return None;
        }
        let (at, buffer) = staged(key, block, pass)?;
        if let Some((s, out)) = set {
            let (own, shared) = slices(at, buffer, block.len(), pass);
            plan.resolve(s, own, shared, out);
        }
        Some(at)
    }

    /// The same for an effect's stage, `c` its terms. Its set is a draw's over the frame's `binds` and the caller's `own`
    /// ([`plan::resolve`]); with no `pass` a declared pass block is the zero buffer, and with no `set` it is its pass's to bind.
    /// `None` as [`Self::stage`]. Hot: allocates nothing past the stage's first.
    pub fn effect(
        &mut self,
        key: usize,
        h: Handle,
        c: &Call<'_>,
        pass: Option<&PassIn<'_>>,
        set: Option<(&FrameBinds, &Own<'_>, &mut SetScratch)>,
    ) -> Option<Staged> {
        let Some(Stage { loose, plan, effect, .. }) = self.stages.get(key, h) else {
            refused(key);
            return None;
        };
        let Some(block) = Resolved::fill(effect, loose, c) else {
            refused(key);
            return None;
        };
        let (at, buffer) = staged(key, block, pass)?;
        let Some((binds, own, out)) = set else { return Some(at) };
        let (loose, shared) = slices(at, buffer, block.len(), pass);
        let mut fb = *binds;
        let zero = fb.ubo[ubo::ZERO as usize];
        fb.ubo[ubo::PASS as usize] = shared.unwrap_or(zero);
        fb.ubo[ubo::ENGINE as usize] = zero;
        if plan::resolve(plan.entries(), &fb, Some(loose), own, out).is_err() {
            refused(key);
            return None;
        }
        Some(at)
    }
}

impl Default for DispatchState {
    fn default() -> Self {
        Self::new()
    }
}

/// The lifetime owner of every dispatch's block and plan.
pub static DISPATCHES: SpinMutex<DispatchState> = SpinMutex::new(DispatchState::new());

#[cfg(test)]
mod tests;
