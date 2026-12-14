//! Retired invisible ghost collision guard (Linux + Windows).
//!
//! 1. Chains `CNWCObject::FadeObject` to unload a retired `CNWCPlaceable`'s `.pwk` walkmesh from
//!    `CNWArea` via `CNWArea::RemoveStaticObject` once its fade-out lands (`Retired != 0 &&
//!    FadeExpire != 0 && Visible == 0`, skipping `PlaceableHold`-held placeables whose `FadeExpire`
//!    is cleared), and restores the walkmesh via `CNWCPlaceable::UpdateWalkMesh` if the server
//!    re-adds the same placeable before the 45 s hold expires.
//! 2. Chains `CClientAIMaster::NoCreaturesOnLine` so that when a walk segment is blocked (`0`),
//!    retired invisible creatures (`Retired != 0 && FadeExpire != 0 && Visible == 0`) are
//!    temporarily partitioned to the tail of `CClientAIList`, the vanilla line check is re-run,
//!    and `CClientAIList` is restored bit-for-bit to its original order.
//!
//! Both hooks perform zero heap allocations and are main-thread only.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use cx_core::camera::ghost_guard::{
    MAX_AI_LIST_OBJECTS, MAX_CREATURE_GHOST_SWAPS, PlaceableWalkMeshAction, UnloadedWalkMeshSet,
    is_invisible_retired, partition_ghost_creatures, restore_ghost_creatures,
};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{
    AiMasterNoCreaturesOnLineFn, AreaRemoveStaticObjectFn, ObjFadeObjectFn,
    PlaceableUpdateWalkMeshFn,
};
use crate::engine::engine_gen::views::{CClientAIMaster, CClientExoApp, CNWCObject, CNWCPlaceable};
use crate::runtime::service::HostContext;
use crate::platform::sync::SpinMutex;

const CHAIN_PRIORITY: i32 = 50;
const OBJECT_TYPE_CREATURE: u8 = 5;
const OBJECT_TYPE_PLACEABLE: u8 = 9;

static SLOT_FADE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_NO_CREATURES: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static REMOVE_STATIC_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static UPDATE_WALKMESH_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static UNLOADED_PLACEABLES: SpinMutex<UnloadedWalkMeshSet> =
    SpinMutex::new(UnloadedWalkMeshSet::new());
static IN_CREATURE_LINE: AtomicBool = AtomicBool::new(false);

static PLACEABLE_UNLOADS: AtomicU64 = AtomicU64::new(0);
static PLACEABLE_RELOADS: AtomicU64 = AtomicU64::new(0);
static CREATURE_GHOSTS_BYPASSED: AtomicU64 = AtomicU64::new(0);

const PLACEABLE_CLASSES: [&str; 4] = ["CNWCObject", "CNWCPlaceable", "CNWCModule", "CNWCArea"];
const CREATURE_CLASSES: [&str; 4] = [
    "CClientAIMaster",
    "CClientExoApp",
    "CGameObject",
    "CNWCObject",
];

struct ReentryGuard;

impl Drop for ReentryGuard {
    #[inline]
    fn drop(&mut self) {
        IN_CREATURE_LINE.store(false, Ordering::Release);
    }
}

#[inline]
unsafe fn call_next_fade(obj: isize) -> i32 {
    if let Some(next) = unsafe { crate::services::read_slot::<ObjFadeObjectFn>(&SLOT_FADE) } {
        unsafe { next(obj) }
    } else {
        0
    }
}

#[inline]
unsafe fn call_next_no_creatures(
    master: isize,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    exclude_oid: u32,
    radius: f32,
) -> i32 {
    if let Some(next) =
        unsafe { crate::services::read_slot::<AiMasterNoCreaturesOnLineFn>(&SLOT_NO_CREATURES) }
    {
        unsafe { next(master, x1, y1, x2, y2, exclude_oid, radius) }
    } else {
        1
    }
}

unsafe extern "C" fn on_fade_object(obj_ptr: isize) -> i32 {
    let expired = unsafe { call_next_fade(obj_ptr) };
    if obj_ptr == 0 {
        return expired;
    }

    let obj = CNWCObject::new(obj_ptr);
    if unsafe { obj.r#type() != OBJECT_TYPE_PLACEABLE } {
        return expired;
    }

    let module = unsafe { crate::services::live_module(&APP_MANAGER_SYM) };
    let area_ptr = if module.is_null() {
        0
    } else {
        unsafe { module.current_area().ptr }
    };
    if area_ptr == 0 {
        return expired;
    }

    let plc = CNWCPlaceable::new(obj_ptr);
    let oid = unsafe { obj.id() };
    let retired = unsafe { obj.retired() };
    let fade_expire = unsafe { obj.fade_expire() };
    let visible = unsafe { obj.visible() };
    let static_idx = unsafe { plc.static_object_index() };

    let action = {
        let mut set = UNLOADED_PLACEABLES.lock();
        set.sync_area(area_ptr as usize);
        set.step_fade(oid, expired != 0, retired, fade_expire, visible, static_idx)
    };

    match action {
        PlaceableWalkMeshAction::None => {}
        PlaceableWalkMeshAction::Unload => {
            if let Some(remove_fn) =
                unsafe { crate::services::read_trampoline::<AreaRemoveStaticObjectFn>(&REMOVE_STATIC_FN) }
            {
                unsafe {
                    remove_fn(area_ptr, static_idx);
                    plc.set_static_object_index(-1);
                }
                if PLACEABLE_UNLOADS.fetch_add(1, Ordering::Relaxed) == 0 {
                    crate::runtime::log::global_info(
                        "GhostGuard: unloaded first retired invisible placeable walkmesh",
                    );
                }
            }
        }
        PlaceableWalkMeshAction::Reload => {
            if let Some(update_fn) =
                unsafe { crate::services::read_trampoline::<PlaceableUpdateWalkMeshFn>(&UPDATE_WALKMESH_FN) }
            {
                unsafe { update_fn(obj_ptr) };
                PLACEABLE_RELOADS.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    expired
}

unsafe extern "C" fn on_no_creatures_on_line(
    master_ptr: isize,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    exclude_oid: u32,
    radius: f32,
) -> i32 {
    let r = unsafe { call_next_no_creatures(master_ptr, x1, y1, x2, y2, exclude_oid, radius) };
    if r != 0 || master_ptr == 0 {
        return r;
    }
    if IN_CREATURE_LINE.swap(true, Ordering::AcqRel) {
        return r;
    }
    let _guard = ReentryGuard;

    let exo_ptr = unsafe { crate::services::live_exo_app(&APP_MANAGER_SYM) };
    if exo_ptr == 0 {
        return 0;
    }
    let exo = CClientExoApp::new(exo_ptr);
    let master = CClientAIMaster::new(master_ptr);
    let orig_len = unsafe { master.ai_count() };
    let list_addr = unsafe { master.ai_objects() };
    if orig_len <= 0 || (orig_len as usize) > MAX_AI_LIST_OBJECTS || list_addr == 0 {
        return 0;
    }
    let list_ptr = core::ptr::with_exposed_provenance_mut::<u32>(list_addr as usize);
    let orig_cur = unsafe { master.ai_cursor() };
    let mut swaps = [(0usize, 0usize); MAX_CREATURE_GHOST_SWAPS];

    let (active_len, swap_count) = {
        let oids = unsafe { core::slice::from_raw_parts_mut(list_ptr, orig_len as usize) };
        partition_ghost_creatures(oids, orig_cur, &mut swaps, |oid| {
            if oid == exclude_oid {
                return false;
            }
            let Some(go) = (unsafe { exo.get_game_object(oid) }) else {
                return false;
            };
            if go.is_null() || unsafe { go.r#type() != OBJECT_TYPE_CREATURE } {
                return false;
            }
            let obj = unsafe { go.as_nwc_object() };
            if obj.is_null() {
                return false;
            }
            unsafe { is_invisible_retired(obj.retired(), obj.fade_expire(), obj.visible()) }
        })
    };

    if swap_count == 0 {
        return 0;
    }

    unsafe {
        master.set_ai_count(active_len as i32);
        master.set_ai_cursor(0);
    }
    let r2 = unsafe { call_next_no_creatures(master_ptr, x1, y1, x2, y2, exclude_oid, radius) };
    {
        let oids = unsafe { core::slice::from_raw_parts_mut(list_ptr, orig_len as usize) };
        restore_ghost_creatures(oids, &swaps[..swap_count]);
    }
    unsafe {
        master.set_ai_count(orig_len);
        master.set_ai_cursor(orig_cur);
    }

    if r2 != 0 && CREATURE_GHOSTS_BYPASSED.fetch_add(1, Ordering::Relaxed) == 0 {
        crate::runtime::log::global_info(
            "GhostGuard: bypassed first retired invisible creature ghost in NoCreaturesOnLine",
        );
    }
    r2
}

/// Initializes the retired-ghost collision hooks alongside `StepGuard`.
/// Fails softly per leg so a missing symbol never takes down `StepGuard`.
pub fn initialize(ctx: &mut HostContext<'_>) {
    let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
    if app_mgr == 0 {
        ctx.log
            .info("GhostGuard: AppManager unresolved -- retired ghost collision untouched");
        return;
    }
    APP_MANAGER_SYM.store(
        core::ptr::with_exposed_provenance_mut(app_mgr as usize),
        Ordering::Release,
    );

    let mut fade_ok = false;
    if ctx.builds.require_classes(&PLACEABLE_CLASSES) {
        let remove_static = ctx
            .symbols
            .resolve(ctx.builds, SymId::AreaRemoveStaticObject);
        let update_walk = ctx
            .symbols
            .resolve(ctx.builds, SymId::PlaceableUpdateWalkMesh);
        if remove_static != 0 && update_walk != 0 {
            REMOVE_STATIC_FN.store(
                core::ptr::with_exposed_provenance_mut(remove_static as usize),
                Ordering::Release,
            );
            UPDATE_WALKMESH_FN.store(
                core::ptr::with_exposed_provenance_mut(update_walk as usize),
                Ordering::Release,
            );
            let slot = unsafe { ctx.hooks.chain_obj_fade_object(on_fade_object, CHAIN_PRIORITY) };
            if !slot.is_null() {
                SLOT_FADE.store(slot.cast(), Ordering::Release);
                fade_ok = true;
            }
        }
    }

    let mut cre_ok = false;
    if ctx.builds.require_classes(&CREATURE_CLASSES) {
        let slot = unsafe {
            ctx.hooks
                .chain_ai_master_no_creatures_on_line(on_no_creatures_on_line, CHAIN_PRIORITY)
        };
        if !slot.is_null() {
            SLOT_NO_CREATURES.store(slot.cast(), Ordering::Release);
            cre_ok = true;
        }
    }

    if fade_ok && cre_ok {
        ctx.log.info(
            "GhostGuard: chained CNWCObject::FadeObject + CClientAIMaster::NoCreaturesOnLine",
        );
    } else if fade_ok {
        ctx.log.info(
            "GhostGuard: chained CNWCObject::FadeObject (NoCreaturesOnLine unavailable)",
        );
    } else if cre_ok {
        ctx.log.info(
            "GhostGuard: chained CClientAIMaster::NoCreaturesOnLine (FadeObject unavailable)",
        );
    } else {
        ctx.log
            .info("GhostGuard: standing down -- required symbols/offsets unavailable");
    }
}
