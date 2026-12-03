//! Host-side `Scene::HitCheck` raycast driver and Alloy DB raycast bridge
//! (`managed/Services/Camera/SceneRay.cs`).

use alloc::boxed::Box;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, Ordering};

use crate::abi::{Vec3, VectorArg};
use crate::builds;
use crate::engine_gen::views::{CHitInfo, Gob, Scene};
use crate::engine_gen::{LayoutId, SymId, fns};
use crate::services::{read_trampoline, store_opt_fn};
use crate::symbols::resolve_sym;

const HIT_INFO_BYTES: usize = 0x80;
const RESET_MASK: i64 = -0x4000_0001;
const GOB_KIND_PLACEABLE: i32 = 9;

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

pub fn cast(
    scene: isize,
    from: Vec3,
    to: Vec3,
    ignore: isize,
    statics: bool,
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
                u8::from(statics),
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
        info.set_ignore_count(1);

        let a = from;
        let b = to;
        let mut h = Vec3::default();
        let sw = if statics {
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
        if r == 0 {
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
