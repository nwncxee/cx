//! Pure-Rust engine hooks for `managed/Services/Workshop/TilesetGuardService.cs`:
//! - `SymId::TileSetGetTileData` (priority 200 chain)
//! - `SymId::AreaLoadArea` (priority 50 chain)
//! - `SymId::TileSetGet` (priority 50 chain, optional)
//! - `SymId::AreaLoadBorder` and `SymId::AreaReloadBorder` (priority 200 chain): the border looks its neighbours' corners
//!   and edges up by the area's raw tile ids, in `CNWTileSet::GetCornerType` and `GetEdgeType`, which index the tileset
//!   with no range check of their own

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use cx_core::nui::tails::{
    ITEM_REF_LEN, TilesetMismatchStats, normalize_resref_ascii, should_substitute_tile0,
};

use crate::engine::builds;
use crate::engine::engine_gen::fns::{
    AreaLoadAreaFn, AreaLoadBorderFn, AreaReloadBorderFn, TileSetGetFn, TileSetGetTileDataFn,
};
use crate::engine::engine_gen::views::{CNWCArea, CNWTileSet};
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::service::HostContext;
use crate::services::{read_slot, read_trampoline, require_classes, require_syms, store_opt_fn};
use crate::platform::sync::{LazyGlobal, SpinMutex};

const TILE_SET_GET_PRIORITY: i32 = 50;
const AREA_LOAD_PRIORITY: i32 = 50;
const GET_TILE_DATA_PRIORITY: i32 = 200;
const AREA_BORDER_PRIORITY: i32 = 200;

/// Managed callback invoked to present the diagnostic modal and log the winning `.set` source.
pub type PresentMismatchCb = unsafe extern "C" fn(
    tileset_ptr: *const u8,
    tileset_len: usize,
    tile_count: i32,
    min_bad_id: i32,
    max_bad_id: i32,
    hits: i32,
);

static TILE_SET_GET_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static AREA_LOAD_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GET_TILE_DATA_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOAD_BORDER_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static RELOAD_BORDER_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static PRESENT_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

struct TilesetGuardState {
    tileset_names: BTreeMap<isize, String>,
    in_area_load: bool,
    pending: Option<(String, TilesetMismatchStats)>,
}

impl TilesetGuardState {
    const fn new() -> Self {
        Self {
            tileset_names: BTreeMap::new(),
            in_area_load: false,
            pending: None,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<TilesetGuardState>> = LazyGlobal::new();

#[inline]
fn state() -> &'static SpinMutex<TilesetGuardState> {
    STATE.get_or_init(|| SpinMutex::new(TilesetGuardState::new()))
}

fn invoke_present(tileset: &str, stats: TilesetMismatchStats) {
    if let Some(cb) = unsafe { read_trampoline::<PresentMismatchCb>(&PRESENT_CB) } {
        unsafe {
            cb(
                tileset.as_ptr(),
                tileset.len(),
                stats.tile_count,
                stats.min_bad_id,
                stats.max_bad_id,
                stats.hits,
            );
        }
    }
}

/// Chain `TileSetGetTileData`, `AreaLoadArea` and the area's two border builds, and optionally `TileSetGet`.
pub fn init(ctx: &mut HostContext<'_>, present_cb: Option<PresentMismatchCb>) -> bool {
    let _ = state();
    store_opt_fn(&PRESENT_CB, present_cb);

    if !require_syms(
        ctx,
        &[
            SymId::TileSetGetTileData,
            SymId::AreaLoadArea,
            SymId::AreaLoadBorder,
            SymId::AreaReloadBorder,
        ],
        "TilesetGuard",
    ) || !require_classes(ctx, &["CNWTileSet", "CNWCArea", "CNWTile"], "TilesetGuard")
    {
        return false;
    }

    let get_tile_slot = ctx.hooks.chain_sym(
        SymId::TileSetGetTileData,
        on_tile_get_data as *const () as usize as isize,
        GET_TILE_DATA_PRIORITY,
    );
    let area_load_slot = ctx.hooks.chain_sym(
        SymId::AreaLoadArea,
        on_load_area as *const () as usize as isize,
        AREA_LOAD_PRIORITY,
    );
    let load_border_slot = ctx.hooks.chain_sym(
        SymId::AreaLoadBorder,
        on_load_border as *const () as usize as isize,
        AREA_BORDER_PRIORITY,
    );
    let reload_border_slot = ctx.hooks.chain_sym(
        SymId::AreaReloadBorder,
        on_reload_border as *const () as usize as isize,
        AREA_BORDER_PRIORITY,
    );
    if ctx.symbols.resolve(ctx.builds, SymId::TileSetGet) > 0 {
        let ts_slot = ctx.hooks.chain_sym(
            SymId::TileSetGet,
            on_get_tileset as *const () as usize as isize,
            TILE_SET_GET_PRIORITY,
        );
        if ts_slot.is_null() {
            ctx.log.info(
                "TilesetGuard: optional TileSetGet hook chain refused -- mismatched tilesets will report as 'unknown'",
            );
        }
        TILE_SET_GET_SLOT.store(ts_slot.cast(), Ordering::Release);
    } else {
        ctx.log.info(
            "TilesetGuard: optional symbol TileSetGet did not resolve -- mismatched tilesets will report as 'unknown'",
        );
    }

    GET_TILE_DATA_SLOT.store(get_tile_slot.cast(), Ordering::Release);
    AREA_LOAD_SLOT.store(area_load_slot.cast(), Ordering::Release);
    LOAD_BORDER_SLOT.store(load_border_slot.cast(), Ordering::Release);
    RELOAD_BORDER_SLOT.store(reload_border_slot.cast(), Ordering::Release);

    if get_tile_slot.is_null()
        || area_load_slot.is_null()
        || load_border_slot.is_null()
        || reload_border_slot.is_null()
    {
        ctx.log.always(
            "TilesetGuard: hook chain refused -- out-of-range tile lookups will not be guarded",
        );
        return false;
    }

    ctx.log
        .info("TilesetGuard: guarding CNWTileSet::GetTileData against out-of-range TileID crashes");
    true
}

unsafe extern "C" fn on_get_tileset(mgr: isize, resref: isize) -> isize {
    let Some(next) = (unsafe { read_slot::<TileSetGetFn>(&TILE_SET_GET_SLOT) }) else {
        return 0;
    };
    let ts = unsafe { next(mgr, resref) };
    if ts != 0 && resref != 0 {
        let raw = unsafe {
            core::slice::from_raw_parts(
                core::ptr::with_exposed_provenance::<u8>(resref as usize),
                ITEM_REF_LEN,
            )
        };
        let mut buf = [0u8; ITEM_REF_LEN];
        let len = normalize_resref_ascii(raw, &mut buf);
        if len > 0
            && let Ok(name) = core::str::from_utf8(&buf[..len])
        {
            state().lock().tileset_names.insert(ts, String::from(name));
        }
    }
    ts
}

unsafe extern "C" fn on_load_area(area: isize, camera: isize, loadscreen: isize) -> i32 {
    let outer = {
        let mut g = state().lock();
        if !g.in_area_load {
            g.in_area_load = true;
            g.pending = None;
            true
        } else {
            false
        }
    };
    let res = if let Some(next) = unsafe { read_slot::<AreaLoadAreaFn>(&AREA_LOAD_SLOT) } {
        unsafe { next(area, camera, loadscreen) }
    } else {
        0
    };
    if outer {
        let pending = {
            let mut g = state().lock();
            g.in_area_load = false;
            g.pending.take()
        };
        if let Some((tileset, stats)) = pending {
            invoke_present(&tileset, stats);
        }
    }
    res
}

unsafe extern "C" fn on_load_border(area: isize, loadscreen: isize, progress: f32) -> i32 {
    let next = unsafe { read_slot::<AreaLoadBorderFn>(&LOAD_BORDER_SLOT) };
    match next {
        Some(next) if unsafe { repair_area(area) } => unsafe { next(area, loadscreen, progress) },
        // what the engine answers for a border table it cannot read; LoadArea goes on either way
        _ => 0,
    }
}

unsafe extern "C" fn on_reload_border(area: isize) {
    if let Some(next) = unsafe { read_slot::<AreaReloadBorderFn>(&RELOAD_BORDER_SLOT) }
        && unsafe { repair_area(area) }
    {
        unsafe { next(area) };
    }
}

/// Gives every tile of `area` whose id its tileset lacks tile 0's, the tile `GetTileData` answered for it, so the border
/// matches what stands there. False when there is no tile to index at all, and the border must not be built.
unsafe fn repair_area(area: isize) -> bool {
    if area == 0 {
        return false;
    }
    let a = CNWCArea::new(area);
    let (set, tiles) = unsafe { (a.tile_set(), a.tiles()) };
    if set.is_null() || tiles.is_null() {
        return false;
    }
    let (count, w, h) = unsafe { (set.tile_count(), a.tile_width(), a.tile_height()) };
    let stride = builds::offset(LayoutId::TileStride);
    let (Ok(n), Ok(stride)) = (usize::try_from(w.saturating_mul(h)), usize::try_from(stride)) else {
        return false;
    };
    if count <= 0 || n == 0 || stride == 0 {
        return false;
    }
    let first = core::ptr::with_exposed_provenance_mut::<u8>(tiles.id_ptr() as usize);
    let fixed = unsafe { repair_tile_ids(first, stride, n, count) };
    if fixed > 0 {
        crate::runtime::log::global_always(&format!(
            "TilesetGuard: {fixed} of the area's {n} tile(s) name an id outside TILES {count} -- its border is built from tile 0 there"
        ));
    }
    true
}

/// Sets each of the `n` ids that lie `stride` bytes apart from `first` to 0 where it is outside `0..count`, and counts them.
unsafe fn repair_tile_ids(first: *mut u8, stride: usize, n: usize, count: i32) -> usize {
    let mut fixed = 0;
    for i in 0..n {
        let p = unsafe { first.add(i * stride) }.cast::<i32>();
        if !(0..count).contains(&unsafe { p.read_unaligned() }) {
            unsafe { p.write_unaligned(0) };
            fixed += 1;
        }
    }
    fixed
}

unsafe extern "C" fn on_tile_get_data(tile_set: isize, id: i32) -> isize {
    let Some(next) = (unsafe { read_slot::<TileSetGetTileDataFn>(&GET_TILE_DATA_SLOT) }) else {
        return 0;
    };
    let td = unsafe { next(tile_set, id) };
    if tile_set == 0 || is_tile_data(td, id) {
        return td;
    }
    let tile_count = unsafe { CNWTileSet::new(tile_set).tile_count() };
    handle_missing_tile(tile_set, id, tile_count, next)
}

/// Whether `GetTileData`'s answer is a tile. It checks an id against the tile count only, so a negative one comes back as
/// an address before the array.
fn is_tile_data(td: isize, id: i32) -> bool {
    td != 0 && id >= 0
}

fn handle_missing_tile(
    tile_set: isize,
    id: i32,
    tile_count: i32,
    next: TileSetGetTileDataFn,
) -> isize {
    let (tileset_name, hits, immediate) = {
        let mut g = state().lock();
        let name = g
            .tileset_names
            .get(&tile_set)
            .cloned()
            .unwrap_or_else(|| String::from("unknown"));
        let hits = match g.pending {
            Some((_, ref mut stats)) => {
                stats.record(id);
                stats.hits
            }
            None => {
                g.pending = Some((name.clone(), TilesetMismatchStats::first(tile_count, id)));
                1
            }
        };
        let immediate = if !g.in_area_load { g.pending.take() } else { None };
        (name, hits, immediate)
    };

    let fallback = if should_substitute_tile0(tile_count, id) {
        unsafe { next(tile_set, 0) }
    } else {
        0
    };

    if hits == 1 {
        let action = if fallback != 0 {
            "substituted tile 0 to prevent crash"
        } else {
            "no fallback tile available"
        };
        crate::runtime::log::global_always(&format!(
            "TilesetGuard: intercepted a bad CNWTileSet::GetTileData for '{tileset_name}' (TileID {id} outside TILES {tile_count}) -- {action}"
        ));
    }

    if let Some((ts, stats)) = immediate {
        invoke_present(&ts, stats);
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicI32;

    static PRESENT_HITS: AtomicI32 = AtomicI32::new(0);
    static PRESENT_MIN: AtomicI32 = AtomicI32::new(0);
    static PRESENT_MAX: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn fake_get_tile_data(_ts: isize, id: i32) -> isize {
        if id == 0 { 0xCAFE } else { 0 }
    }

    unsafe extern "C" fn fake_present(
        _ptr: *const u8,
        _len: usize,
        _tc: i32,
        min_id: i32,
        max_id: i32,
        hits: i32,
    ) {
        PRESENT_MIN.store(min_id, Ordering::Relaxed);
        PRESENT_MAX.store(max_id, Ordering::Relaxed);
        PRESENT_HITS.store(hits, Ordering::Relaxed);
    }

    #[test]
    fn the_border_never_sees_an_id_the_tileset_lacks() {
        // five records of three words, the id in the middle one
        let mut tiles = [7, 2, 7, 7, 3, 7, 7, -1, 7, 7, 0, 7, 7, 900, 7_i32];
        let first = unsafe { tiles.as_mut_ptr().add(1) }.cast::<u8>();
        assert_eq!(unsafe { repair_tile_ids(first, 12, 5, 3) }, 3, "3, -1 and 900 of a set of 3");
        assert_eq!(tiles, [7, 2, 7, 7, 0, 7, 7, 0, 7, 7, 0, 7, 7, 0, 7], "and nothing beside an id");
        let first = unsafe { tiles.as_mut_ptr().add(1) }.cast::<u8>();
        assert_eq!(unsafe { repair_tile_ids(first, 12, 5, 3) }, 0, "a second build finds nothing left");
        assert!(!unsafe { repair_area(0) });
    }

    #[test]
    fn a_negative_tile_id_is_never_a_tile() {
        assert!(is_tile_data(0xCAFE, 0) && is_tile_data(0xCAFE, 12));
        assert!(!is_tile_data(0xCAFE, -1), "an address before the array");
        assert!(!is_tile_data(0, 12));
    }

    #[test]
    fn missing_tile_aggregates_during_load_and_substitutes_tile0() {
        PRESENT_HITS.store(0, Ordering::Relaxed);
        store_opt_fn(&PRESENT_CB, Some(fake_present as PresentMismatchCb));
        {
            let mut g = state().lock();
            g.tileset_names.clear();
            g.tileset_names.insert(0x42, String::from("tno01"));
            g.in_area_load = true;
            g.pending = None;
        }
        assert_eq!(handle_missing_tile(0x42, 1275, 1240, fake_get_tile_data), 0xCAFE);
        assert_eq!(handle_missing_tile(0x42, 1272, 1240, fake_get_tile_data), 0xCAFE);
        // Deferred until area load finishes
        assert_eq!(PRESENT_HITS.load(Ordering::Relaxed), 0);

        let pending = {
            let mut g = state().lock();
            g.in_area_load = false;
            g.pending.take()
        };
        let (ts, stats) = pending.unwrap();
        assert_eq!(ts, "tno01");
        invoke_present(&ts, stats);
        assert_eq!(PRESENT_HITS.load(Ordering::Relaxed), 2);
        assert_eq!(PRESENT_MIN.load(Ordering::Relaxed), 1272);
        assert_eq!(PRESENT_MAX.load(Ordering::Relaxed), 1275);

        // Outside area load: presents immediately
        assert_eq!(handle_missing_tile(0x42, 1300, 1240, fake_get_tile_data), 0xCAFE);
        assert_eq!(PRESENT_HITS.load(Ordering::Relaxed), 1);
        assert_eq!(PRESENT_MIN.load(Ordering::Relaxed), 1300);

        PRESENT_CB.store(core::ptr::null_mut(), Ordering::Release);
    }
}
