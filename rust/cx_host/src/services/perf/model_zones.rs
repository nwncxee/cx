//! Pure-Rust model-load timing brackets (`managed/Services/Perf/ModelZonesService.cs`).

use alloc::format;
use alloc::string::String;
use core::ffi::{CStr, c_char, c_void};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::perf::cores::{
    MODEL_ZONES_DIAG_CAP, MODEL_ZONES_MAX_DEPTH, MODEL_ZONES_PRIORITY, ModelZoneFrame,
    ModelZonesCore, ModelZonesSnap,
};

use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::frame_zones;
use crate::runtime::service::HostContext;
use crate::services::{read_slot};
use crate::services::perf::engine_zones;
use crate::platform::sync::{LazyGlobal, SpinMutex};

static FIND_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static READ_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GET_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SPAWN_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ARMED: AtomicBool = AtomicBool::new(false);
static IN_TRANSITION: AtomicBool = AtomicBool::new(false);
static DIAG_OTHER: AtomicI32 = AtomicI32::new(0);

static CORE: LazyGlobal<SpinMutex<ModelZonesCore>> = LazyGlobal::new();

#[inline]
fn core_lock() -> &'static SpinMutex<ModelZonesCore> {
    CORE.get_or_init(|| SpinMutex::new(ModelZonesCore::new()))
}

#[inline]
pub fn is_armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

#[inline]
pub fn set_in_transition(active: bool) {
    IN_TRANSITION.store(active, Ordering::Release);
}

#[inline]
pub fn mark_load_start() {
    core_lock().lock().mark_load_start();
}

#[inline]
pub fn mark_load_end() {
    core_lock().lock().mark_load_end();
}

pub fn load_delta() -> (bool, ModelZonesSnap) {
    let armed = is_armed();
    let g = core_lock().lock();
    (armed, ModelZonesCore::snap_delta(g.at_start, g.at_end))
}

pub fn after_delta() -> (bool, ModelZonesSnap) {
    let armed = is_armed();
    let g = core_lock().lock();
    (armed, ModelZonesCore::snap_delta(g.at_end, g.take()))
}

pub fn init(ctx: &mut HostContext<'_>) -> bool {
    let _ = core_lock();
    let find = ctx.hooks.chain_sym(
        SymId::FindModel,
        on_find_model as *const () as usize as isize,
        MODEL_ZONES_PRIORITY,
    );
    let read = ctx.hooks.chain_sym(
        SymId::IoReadSync,
        on_read_sync as *const () as usize as isize,
        MODEL_ZONES_PRIORITY,
    );
    let get = ctx.hooks.chain_sym(
        SymId::AuroraGetResource,
        on_get_resource as *const () as usize as isize,
        MODEL_ZONES_PRIORITY,
    );
    let spawn = ctx.hooks.chain_sym(
        SymId::SpawnPartsForTile,
        on_spawn_parts as *const () as usize as isize,
        MODEL_ZONES_PRIORITY,
    );
    FIND_SLOT.store(find.cast::<c_void>(), Ordering::Release);
    READ_SLOT.store(read.cast::<c_void>(), Ordering::Release);
    GET_SLOT.store(get.cast::<c_void>(), Ordering::Release);
    SPAWN_SLOT.store(spawn.cast::<c_void>(), Ordering::Release);

    if find.is_null() || read.is_null() {
        ARMED.store(false, Ordering::Release);
        ctx.log.always(&format!(
            "ModelZones: REFUSED -- FindModel {}, IODispatcher::ReadSync {}; no model figures on the [load] line",
            if !find.is_null() { "ok" } else { "MISSING" },
            if !read.is_null() { "ok" } else { "MISSING" },
        ));
        return false;
    }

    ARMED.store(true, Ordering::Release);
    ctx.log.info(&format!(
        "ModelZones: timing the engine's model loads (FindModel hits/misses, the read, the parse and the texture demands nested in it) into the [load] line{}{}",
        if get.is_null() {
            " -- CAuroraInterface::GetResource unresolved: no read time and no binary/ASCII split"
        } else {
            ""
        },
        if spawn.is_null() {
            " -- SpawnPartsForTile unresolved: tile misses land in `other`"
        } else {
            ""
        },
    ));
    true
}

unsafe extern "C" fn on_find_model(name: *mut u8) -> isize {
    let (d, m0) = {
        let mut g = core_lock().lock();
        let d = g.find_depth;
        g.find_depth += 1;
        let m0 = g.counters.misses;
        if d == 0 {
            g.counters.calls += 1;
        }
        (d, m0)
    };
    let r = if let Some(slot) = unsafe { read_slot::<fns::FindModelFn>(&FIND_SLOT) } {
        unsafe { slot(name) }
    } else {
        0
    };
    let mut g = core_lock().lock();
    g.find_depth = g.find_depth.saturating_sub(1);
    if d == 0 && g.counters.misses == m0 {
        g.counters.hits += 1;
    }
    r
}

unsafe extern "C" fn on_read_sync(dispatcher: isize, name: *mut u8) -> isize {
    let mut diag_name: Option<String> = None;
    let (d, timed) = {
        let mut g = core_lock().lock();
        let d = g.depth;
        g.depth += 1;
        g.counters.misses += 1;
        if d > 0 {
            g.counters.super_model += 1;
        } else if g.tile_depth > 0 {
            g.counters.tile += 1;
        } else {
            g.counters.other += 1;
            if IN_TRANSITION.load(Ordering::Acquire)
                && DIAG_OTHER.fetch_add(1, Ordering::AcqRel) < MODEL_ZONES_DIAG_CAP
                && !name.is_null()
            {
                let s = unsafe { CStr::from_ptr(name as *const c_char) }.to_string_lossy();
                diag_name = Some(String::from(s.as_ref()));
            }
        }
        let timed = d < MODEL_ZONES_MAX_DEPTH;
        if timed {
            g.stack[d] = ModelZoneFrame {
                t0: frame_zones::now(),
                tex0: engine_zones::demand_tex_ticks(),
                ..ModelZoneFrame::default()
            };
        } else {
            g.counters.deep += 1;
        }
        (d, timed)
    };
    if let Some(s) = diag_name {
        crate::runtime::log::global_info(&format!(
            "ModelZones: [diag] model read outside a tile spawn: {s}"
        ));
    }

    let r = if let Some(slot) = unsafe { read_slot::<fns::IoReadSyncFn>(&READ_SLOT) } {
        unsafe { slot(dispatcher, name) }
    } else {
        0
    };

    if timed {
        let now = frame_zones::now();
        let tex_now = engine_zones::demand_tex_ticks();
        let mut g = core_lock().lock();
        g.depth = g.depth.saturating_sub(1);
        let el = now.saturating_sub(g.stack[d].t0);
        let tex_all = tex_now.saturating_sub(g.stack[d].tex0);
        g.close(d, el, tex_all);
    } else {
        let mut g = core_lock().lock();
        g.depth = g.depth.saturating_sub(1);
    }
    r
}

unsafe extern "C" fn on_get_resource(name: *mut u8, ext: *mut u8, size: *mut i32) -> *mut u8 {
    let mine = {
        let mut g = core_lock().lock();
        if g.depth == 0 || g.get_depth != 0 {
            false
        } else {
            g.get_depth += 1;
            true
        }
    };
    if !mine {
        return if let Some(slot) =
            unsafe { read_slot::<fns::AuroraGetResourceFn>(&GET_SLOT) }
        {
            unsafe { slot(name, ext, size) }
        } else {
            core::ptr::null_mut()
        };
    }

    let t = frame_zones::now();
    let r = if let Some(slot) = unsafe { read_slot::<fns::AuroraGetResourceFn>(&GET_SLOT) } {
        unsafe { slot(name, ext, size) }
    } else {
        core::ptr::null_mut()
    };
    let dt = frame_zones::now().saturating_sub(t);
    let mut g = core_lock().lock();
    g.get_depth = g.get_depth.saturating_sub(1);
    if g.depth > 0 {
        let d = g.depth - 1;
        if d < MODEL_ZONES_MAX_DEPTH {
            g.stack[d].read += dt;
            if !r.is_null() {
                g.stack[d].sniffed = true;
                g.stack[d].ascii = unsafe { *r } != 0;
            }
        }
    }
    r
}

unsafe extern "C" fn on_spawn_parts(
    resref: *mut u8,
    pos: isize,
    rot: isize,
    id: i32,
    orientation: i32,
    parts: isize,
) -> isize {
    {
        let mut g = core_lock().lock();
        g.tile_depth += 1;
    }
    let r = if let Some(slot) = unsafe { read_slot::<fns::SpawnPartsForTileFn>(&SPAWN_SLOT) } {
        unsafe { slot(resref, pos, rot, id, orientation, parts) }
    } else {
        0
    };
    let mut g = core_lock().lock();
    g.tile_depth = g.tile_depth.saturating_sub(1);
    r
}

/// Drive two nested `ReadSync` frames through `ModelZonesCore::close` on an isolated core.
pub fn selfcheck_nested_close(
    child_read: i64,
    child_elapsed: i64,
    child_tex: i64,
    parent_read: i64,
    parent_elapsed: i64,
    parent_self_tex: i64,
) -> (i64, i64, ModelZonesSnap) {
    let mut c = ModelZonesCore::new();
    c.stack[1] = ModelZoneFrame {
        read: child_read,
        ascii: true,
        sniffed: true,
        ..ModelZoneFrame::default()
    };
    c.close(1, child_elapsed, child_tex);
    let child_parse = c.counters.parse;

    c.stack[0].read = parent_read;
    c.close(0, parent_elapsed, parent_self_tex + child_tex);
    let outer_parse = c.counters.parse - child_parse;
    (child_parse, outer_parse, c.counters)
}
