//! Host-side `Scene::HitCheck` raycast driver and Alloy DB raycast bridge
//! (`managed/Services/Camera/SceneRay.cs`).

use alloc::boxed::Box;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, Ordering};

use crate::engine::abi::{Vec3, VectorArg};
use crate::engine::builds;
use crate::platform::clock::{monotonic_ticks, tick_frequency};
use crate::engine::engine_gen::views::{CHitInfo, Gob, Scene};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::services::{read_trampoline, store_opt_fn};
use crate::engine::symbols::resolve_sym;
use crate::platform::sync::SpinMutex;

const HIT_INFO_BYTES: usize = 0x80;
const RESET_MASK: i64 = -0x4000_0001;
const GOB_KIND_PLACEABLE: i32 = 9;
/// `CHitInfo` mode that runs the area's static pass and stops before any object.
const HIT_MODE_STATICS: i32 = 1;
/// `CHitInfo` kind of a hit on static geometry.
const HIT_KIND_STATIC: i32 = 1;

/// What a cast may meet. The numbers are what the scene database's cast callback is told.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Meets {
    /// Objects and the tiles' walkmesh.
    Objects = 0,
    /// Those, and the static geometry of tiles and static placeables.
    All = 1,
    /// Static geometry alone: no creature, held or worn item, effect, door or placeable that is not static.
    Statics = 2,
}

const FLOOR_CACHE_SETS: usize = 512;
const FLOOR_CACHE_WAYS: usize = 4;
const FLOOR_CACHE_SLOTS: usize = FLOOR_CACHE_SETS * FLOOR_CACHE_WAYS;
const FLOOR_CELL_SIZE: f32 = 0.05;
const FLOOR_POS_EPS: f32 = 0.02;
const FLOOR_Z_EPS: f32 = 0.02;
const FLOOR_TTL_SECS: i64 = 1;

#[derive(Clone, Copy, Default)]
struct FloorCacheEntry {
    scene: isize,
    x: f32,
    y: f32,
    from_z: f32,
    to_z: f32,
    hit: Vec3,
    gob: isize,
    stamp: i64,
    is_hit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum FloorLookup {
    Hit(Option<(Vec3, isize)>),
    IgnoredMatch,
    Miss,
}

struct FloorRayCache {
    entries: Option<Box<[FloorCacheEntry]>>,
    last_scene: isize,
    hits: u64,
    misses: u64,
}

impl FloorRayCache {
    const fn new() -> Self {
        Self {
            entries: None,
            last_scene: 0,
            hits: 0,
            misses: 0,
        }
    }

    fn ensure(&mut self) -> &mut [FloorCacheEntry] {
        self.entries
            .get_or_insert_with(|| alloc::vec![FloorCacheEntry::default(); FLOOR_CACHE_SLOTS].into_boxed_slice())
    }

    fn clear(&mut self) {
        if let Some(entries) = self.entries.as_deref_mut() {
            for e in entries.iter_mut() {
                e.stamp = 0;
            }
        }
        self.last_scene = 0;
    }

    #[inline]
    fn set_base(scene: isize, x: f32, y: f32) -> usize {
        let cx = floor_cell(x) as u32;
        let cy = floor_cell(y) as u32;
        let mut h = (scene as usize as u64)
            ^ ((cx as u64).wrapping_mul(0x9E37_79B1_85EB_CA87))
            ^ ((cy as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
        h ^= h >> 33;
        h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        h ^= h >> 33;
        ((h as usize) & (FLOOR_CACHE_SETS - 1)) * FLOOR_CACHE_WAYS
    }

    fn lookup(
        &mut self,
        scene: isize,
        from: Vec3,
        to: Vec3,
        ignore: isize,
        now: i64,
        ttl: i64,
    ) -> FloorLookup {
        if scene == 0 {
            return FloorLookup::Miss;
        }
        if self.last_scene != scene {
            self.clear();
            self.last_scene = scene;
            return FloorLookup::Miss;
        }
        let base = Self::set_base(scene, from.x, from.y);
        let entries = self.ensure();
        for w in 0..FLOOR_CACHE_WAYS {
            let e = &entries[base + w];
            if e.stamp == 0 || e.scene != scene {
                continue;
            }
            if now.saturating_sub(e.stamp) > ttl {
                continue;
            }
            if (e.x - from.x).abs() <= FLOOR_POS_EPS
                && (e.y - from.y).abs() <= FLOOR_POS_EPS
                && (e.from_z - from.z).abs() <= FLOOR_Z_EPS
                && (e.to_z - to.z).abs() <= FLOOR_Z_EPS
            {
                if e.is_hit && ignore != 0 && e.gob == ignore {
                    return FloorLookup::IgnoredMatch;
                }
                // The gob may be freed by now, so it is only ever compared (above), never handed out to be read.
                let out = e.is_hit.then_some((e.hit, 0));
                self.hits += 1;
                return FloorLookup::Hit(out);
            }
        }
        FloorLookup::Miss
    }

    fn store(
        &mut self,
        scene: isize,
        from: Vec3,
        to: Vec3,
        result: Option<(Vec3, isize)>,
        now: i64,
    ) {
        if scene == 0 {
            return;
        }
        if self.last_scene != scene {
            self.clear();
            self.last_scene = scene;
        }
        let base = Self::set_base(scene, from.x, from.y);
        let entries = self.ensure();
        let mut victim = base;
        let mut oldest = i64::MAX;
        for w in 0..FLOOR_CACHE_WAYS {
            let idx = base + w;
            let e = &entries[idx];
            if e.stamp == 0
                || (e.scene == scene
                    && (e.x - from.x).abs() <= FLOOR_POS_EPS
                    && (e.y - from.y).abs() <= FLOOR_POS_EPS
                    && (e.from_z - from.z).abs() <= FLOOR_Z_EPS
                    && (e.to_z - to.z).abs() <= FLOOR_Z_EPS)
            {
                victim = idx;
                break;
            }
            if e.stamp < oldest {
                oldest = e.stamp;
                victim = idx;
            }
        }
        let (is_hit, hit, gob) = match result {
            Some((h, g)) => (true, h, g),
            None => (false, Vec3::default(), 0),
        };
        entries[victim] = FloorCacheEntry {
            scene,
            x: from.x,
            y: from.y,
            from_z: from.z,
            to_z: to.z,
            hit,
            gob,
            stamp: now,
            is_hit,
        };
    }
}

#[inline]
fn floor_cell(v: f32) -> i32 {
    let q = v / FLOOR_CELL_SIZE;
    let i = q as i32;
    if q < i as f32 { i - 1 } else { i }
}

#[inline]
fn is_vertical_floor_ray(from: Vec3, to: Vec3, statics: bool) -> bool {
    statics
        && from.x.is_finite()
        && from.y.is_finite()
        && from.z.is_finite()
        && to.z.is_finite()
        && from.x == to.x
        && from.y == to.y
        && from.z > to.z
}

static FLOOR_CACHE: SpinMutex<FloorRayCache> = SpinMutex::new(FloorRayCache::new());

pub fn clear_floor_cache() {
    FLOOR_CACHE.lock().clear();
}

#[repr(C, align(8))]
struct HitInfoBlock {
    info: [u8; HIT_INFO_BYTES],
    ignore_slot: isize,
}

pub type DbWorldSceneCb = unsafe extern "C" fn() -> isize;
pub type DbCastCb = unsafe extern "C" fn(
    scene: isize,
    from: *const Vec3,
    to: *const Vec3,
    ignore: isize,
    statics: u8,
    out_hit: *mut Vec3,
    out_gob: *mut isize,
) -> u8;
pub type DbIsTileCb = unsafe extern "C" fn(gob: isize) -> u8;

static DB_ON: AtomicBool = AtomicBool::new(false);
static ARMED_ENGINE: AtomicBool = AtomicBool::new(false);
static HIT_BLOCK: AtomicPtr<HitInfoBlock> = AtomicPtr::new(core::ptr::null_mut());
static SCENE_SYM: AtomicIsize = AtomicIsize::new(0);
static STATICS_SYM: AtomicIsize = AtomicIsize::new(0);

static DB_WORLD_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_CAST_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_IS_TILE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

pub fn set_db_callbacks(
    db_on: bool,
    world_cb: Option<DbWorldSceneCb>,
    cast_cb: Option<DbCastCb>,
    is_tile_cb: Option<DbIsTileCb>,
) {
    DB_ON.store(db_on, Ordering::Release);
    store_opt_fn(&DB_WORLD_CB, world_cb);
    store_opt_fn(&DB_CAST_CB, cast_cb);
    store_opt_fn(&DB_IS_TILE_CB, is_tile_cb);
    clear_floor_cache();
}

#[inline]
pub fn db_on() -> bool {
    DB_ON.load(Ordering::Acquire)
}

#[inline]
pub fn armed() -> bool {
    if db_on() {
        !DB_WORLD_CB.load(Ordering::Acquire).is_null()
            && !DB_CAST_CB.load(Ordering::Acquire).is_null()
    } else {
        ARMED_ENGINE.load(Ordering::Acquire)
    }
}

/// Resolve engine symbols and allocate the shared `CHitInfo` block once (vanilla mode).
pub fn init(alloy_on: bool) {
    if alloy_on {
        DB_ON.store(true, Ordering::Release);
        return;
    }
    DB_ON.store(false, Ordering::Release);
    if ARMED_ENGINE.load(Ordering::Acquire) {
        return;
    }
    if !builds::global().require_classes(&["CHitInfo", "Scene", "Gob"]) {
        return;
    }
    if fns::scene_hit_check().is_none() || fns::hit_info_reset().is_none() {
        return;
    }
    let scene = resolve_sym(SymId::CurrentScene);
    if scene == 0 {
        return;
    }
    let statics = resolve_sym(SymId::HitcheckStaticTrimesh);
    SCENE_SYM.store(scene, Ordering::Release);
    STATICS_SYM.store(statics, Ordering::Release);

    let block = Box::into_raw(Box::new(HitInfoBlock {
        info: [0u8; HIT_INFO_BYTES],
        ignore_slot: 0,
    }));
    HIT_BLOCK.store(block, Ordering::Release);
    ARMED_ENGINE.store(true, Ordering::Release);
}

pub fn world_scene() -> isize {
    if db_on() {
        if let Some(cb) = unsafe { read_trampoline::<DbWorldSceneCb>(&DB_WORLD_CB) } {
            return unsafe { cb() };
        }
        return 0;
    }
    let sym = SCENE_SYM.load(Ordering::Acquire);
    if sym == 0 {
        return 0;
    }
    let s = unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(sym as usize)) };
    if s == 0 {
        return 0;
    }
    let bsp = unsafe { Scene::new(s).bsp_root() };
    if bsp == 0 { 0 } else { s }
}

/// The first thing a segment meets in `scene` other than `ignore`: the point and its object.
///
/// A hit answered from the floor cache names no object (0), which every reader takes as plain ground: only tiles and
/// placeables are cached.
pub fn cast(
    scene: isize,
    from: Vec3,
    to: Vec3,
    ignore: isize,
    statics: bool,
) -> Option<(Vec3, isize)> {
    let cacheable = scene != 0 && is_vertical_floor_ray(from, to, statics);
    let mut now = 0i64;
    let mut ignored_match = false;
    if cacheable {
        now = monotonic_ticks();
        let ttl = tick_frequency().saturating_mul(FLOOR_TTL_SECS);
        match FLOOR_CACHE.lock().lookup(scene, from, to, ignore, now, ttl) {
            FloorLookup::Hit(res) => return res,
            FloorLookup::IgnoredMatch => ignored_match = true,
            FloorLookup::Miss => {}
        }
    }
    let meets = if statics { Meets::All } else { Meets::Objects };
    let result = cast_uncached(scene, from, to, ignore, meets);
    if cacheable {
        let can_store = !ignored_match
            && match result {
                Some((_, gob)) => gob == 0 || is_tile(gob) || is_placeable(gob),
                None => true,
            };
        let mut cache = FLOOR_CACHE.lock();
        cache.misses += 1;
        if can_store {
            cache.store(scene, from, to, result, now);
        }
    }
    result
}

/// The first tile or static placeable a segment meets. Nothing that moves, is held or is worn can stop it.
pub fn cast_static(scene: isize, from: Vec3, to: Vec3) -> Option<Vec3> {
    cast_uncached(scene, from, to, 0, Meets::Statics).map(|(hit, _)| hit)
}

fn cast_uncached(
    scene: isize,
    from: Vec3,
    to: Vec3,
    ignore: isize,
    meets: Meets,
) -> Option<(Vec3, isize)> {
    if db_on() {
        let cb = unsafe { read_trampoline::<DbCastCb>(&DB_CAST_CB) }?;
        let mut hit = Vec3::default();
        let mut gob = 0isize;
        let ok = unsafe {
            cb(
                scene,
                &from,
                &to,
                ignore,
                meets as u8,
                &mut hit,
                &mut gob,
            )
        };
        return (ok != 0).then_some((hit, gob));
    }
    let block_ptr = HIT_BLOCK.load(Ordering::Acquire);
    if block_ptr.is_null() {
        return None;
    }
    let hit_check = fns::scene_hit_check()?;
    let reset = fns::hit_info_reset()?;
    let info_ptr = block_ptr as usize as isize;
    unsafe {
        reset(info_ptr, 0, RESET_MASK, 0);
        let block = &mut *block_ptr;
        block.ignore_slot = ignore;
        let info = CHitInfo::new(info_ptr);
        info.set_ignore_list((&raw const block.ignore_slot) as usize as isize);
        // An ignore list, even of nothing, is also what keeps the engine's own z=0 ground plane out of the cast.
        info.set_ignore_count(1);
        if meets == Meets::Statics {
            info.set_mode(HIT_MODE_STATICS);
        }

        let a = from;
        let b = to;
        let mut h = Vec3::default();
        let sw = if meets != Meets::Objects {
            let s = STATICS_SYM.load(Ordering::Acquire);
            if s != 0 {
                core::ptr::with_exposed_provenance_mut::<i32>(s as usize)
            } else {
                core::ptr::null_mut()
            }
        } else {
            core::ptr::null_mut()
        };
        let was = if sw.is_null() { 0 } else { *sw };
        if !sw.is_null() {
            *sw = 1;
        }
        let r = hit_check(scene, VectorArg::of(&a), VectorArg::of(&b), &mut h, info_ptr);
        if !sw.is_null() {
            *sw = was;
        }
        if r == 0 || (meets == Meets::Statics && info.kind() != HIT_KIND_STATIC) {
            None
        } else {
            Some((h, info.gob()))
        }
    }
}

#[inline]
pub fn is_placeable(gob: isize) -> bool {
    if gob == 0 || !builds::global().has_offset(LayoutId::GobExternalType) {
        return false;
    }
    unsafe { Gob::new(gob).external_type() == GOB_KIND_PLACEABLE }
}

pub fn is_tile(gob: isize) -> bool {
    if gob == 0 {
        return false;
    }
    if db_on() {
        if let Some(cb) = unsafe { read_trampoline::<DbIsTileCb>(&DB_IS_TILE_CB) } {
            return unsafe { cb(gob) != 0 };
        }
        return false;
    }
    if !builds::global().has_offset(LayoutId::GobTileData) {
        return false;
    }
    unsafe { Gob::new(gob).tile_data().ptr != 0 }
}

pub fn release() {
    if db_on() {
        return;
    }
    let block_ptr = HIT_BLOCK.load(Ordering::Acquire);
    if block_ptr.is_null() {
        return;
    }
    if let Some(reset) = fns::hit_info_reset() {
        unsafe { reset(block_ptr as usize as isize, 0, RESET_MASK, 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn the_cast_callback_is_told_what_each_cast_may_meet() {
        // The C# side (SceneRay.DbCastCb) reads these numbers.
        assert_eq!([Meets::Objects as u8, Meets::All as u8, Meets::Statics as u8], [0, 1, 2]);
    }

    #[test]
    fn floor_cache_hits_and_respects_eps_and_ttl() {
        let mut c = FloorRayCache::new();
        let from = v(10.01, 20.02, 5.0);
        let to = v(10.01, 20.02, -5.0);
        let hit = Some((v(10.01, 20.02, 0.5), 42));
        assert_eq!(c.lookup(1, from, to, 99, 100, 1000), FloorLookup::Miss);
        c.store(1, from, to, hit, 100);
        assert_eq!(
            c.lookup(1, v(10.02, 20.01, 5.01), v(10.02, 20.01, -4.99), 99, 500, 1000),
            FloorLookup::Hit(Some((v(10.01, 20.02, 0.5), 0)))
        );
        assert_eq!(c.hits, 1);
        // Past TTL expires without incrementing hits.
        assert_eq!(c.lookup(1, from, to, 99, 1200, 1000), FloorLookup::Miss);
        assert_eq!(c.hits, 1);
    }

    #[test]
    fn floor_cache_ignore_does_not_poison_or_count_as_hit() {
        let mut c = FloorRayCache::new();
        let from = v(4.0, 5.0, 3.0);
        let to = v(4.0, 5.0, -3.0);
        let hit = Some((v(4.0, 5.0, 0.2), 77));
        c.store(1, from, to, hit, 100);
        assert_eq!(c.lookup(1, from, to, 77, 200, 1000), FloorLookup::IgnoredMatch);
        assert_eq!(c.hits, 0);
        // Other callers still receive the cached point, never the object, which may be gone.
        assert_eq!(c.lookup(1, from, to, 88, 250, 1000), FloorLookup::Hit(Some((v(4.0, 5.0, 0.2), 0))));
        assert_eq!(c.hits, 1);
    }

    #[test]
    fn floor_cache_clears_on_scene_change() {
        let mut c = FloorRayCache::new();
        let from = v(1.0, 2.0, 3.0);
        let to = v(1.0, 2.0, -3.0);
        c.store(1, from, to, Some((v(1.0, 2.0, 0.0), 11)), 100);
        assert_eq!(c.lookup(2, from, to, 0, 150, 1000), FloorLookup::Miss);
        assert_eq!(c.lookup(1, from, to, 0, 160, 1000), FloorLookup::Miss);
    }

    #[test]
    fn vertical_floor_ray_filter_rejects_slanted_and_non_static() {
        assert!(is_vertical_floor_ray(v(1.0, 2.0, 3.0), v(1.0, 2.0, -1.0), true));
        assert!(!is_vertical_floor_ray(v(1.0, 2.0, 3.0), v(1.0, 2.0, -1.0), false));
        assert!(!is_vertical_floor_ray(v(1.0, 2.0, 3.0), v(1.5, 2.0, -1.0), true));
        assert!(!is_vertical_floor_ray(v(1.0, 2.0, -1.0), v(1.0, 2.0, 3.0), true));
        assert!(!is_vertical_floor_ray(v(f32::NAN, 2.0, 3.0), v(f32::NAN, 2.0, -1.0), true));
    }
}
