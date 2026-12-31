//! Pure-Rust step-guard service (`managed/Services/Camera/StepGuardService.cs`).
//!
//! 1. Chains `CNWCCreature::WalkUpdateLocation` to test every sub-segment of the player's walked polyline
//!    (`before -> crossed waypoints -> after`) — closed/closing doors only via `CNWArea::NoNonWalkPolysInDoors`
//!    for normal click/server walks (eliminating corner-chord clipping and tile/placeable edge false positives)
//!    and `CNWCArea::TestDirectLine` at radius 0 for WASD drives. On refusal, rolls back position and ends the
//!    walk cleanly (`SetWayPoints(0)`, `driving = 0`, `speedFactor = 0`, stationary idle animation) so neither
//!    the waypoint cursor nor the server-stop skip branch can pin the player.
//! 2. Chains `CNWCMessage::HandleServerToPlayerCreatureUpdate_Update` for the player creature to clear stale
//!    `CNWCCreature::driving` on entry whenever no drive key is held (or free camera is active), preventing
//!    the vanilla drive sequence-echo gate from dropping server stops or click-to-move paths, while preserving
//!    `driving` afterwards across active drive tails (both forward walk/run, avoiding `ComputeSpeedFactor`
//!    deceleration glide, and sidestep/diagonal/backpedal, avoiding facing rotation) unless a stop cleared the
//!    walk or a non-drive server walk replaced the waypoints.

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use cx_core::camera::step_guard::{
    StepLedger, StepTestMode, WAYPOINT_STRIDE, WaypointSnapshot, crossed_waypoint_range,
    is_animation_stationary, is_step_2d, is_substep_2d, post_update_driving,
    should_clear_stale_driving, step_test_mode, stop_animation, waypoints_unchanged,
};

use crate::engine::abi::{Vec3, VectorArg};
use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{
    AreaNoNonWalkPolysInDoorsFn, CreatureSetWayPointsFn,
    HandleServerToPlayerCreatureUpdate_UpdateFn, ObjSetAnimationFn, TestDirectLineFn,
    WalkUpdateLocationFn,
};
use crate::engine::engine_gen::views::{CClientExoApp, CClientExoAppInternal, CNWCCreature, CNWCObject};
use crate::runtime::service::{HostContext, RustService};

const CHAIN_PRIORITY: i32 = 50;
const TRACE_FRAME_PHASE: usize = 2; // PostPresent
const TRACE_FRAME_PRIORITY: i32 = 52;
const SAMPLE_PERIOD_MS: u64 = 1000;
const OBJECT_TYPE_CREATURE: u8 = 5;
const DRIVE_KEY_COUNT: usize = 6;
const INVALID_OID: u32 = 0x7f00_0000;
const LINE_RADIUS: f32 = 0.0;
const NO_CREATURES: i32 = 0;

static SLOT_WALK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_CREATURE_UPDATE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TEST_LINE_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DOORS_LINE_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SET_WAYPOINTS_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SET_ANIM_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static LIVE: AtomicBool = AtomicBool::new(false);
static PROBED: AtomicBool = AtomicBool::new(false);
static PROBE_OK: AtomicBool = AtomicBool::new(false);
static STEPS: AtomicU64 = AtomicU64::new(0);
static WALK_REFUSALS: AtomicU64 = AtomicU64::new(0);
static DRIVE_REFUSALS: AtomicU64 = AtomicU64::new(0);
static NEXT_SAMPLE_MS: AtomicU64 = AtomicU64::new(0);

const REQUIRED_SYMS: [SymId; 9] = [
    SymId::WalkUpdateLocation,
    SymId::TestDirectLine,
    SymId::AreaNoNonWalkPolysInDoors,
    SymId::CreatureSetWayPoints,
    SymId::ObjSetAnimation,
    SymId::HandleServerToPlayerCreatureUpdate_Update,
    SymId::AppManager,
    SymId::GetModule,
    SymId::GetGameObject,
];

const REQUIRED_CLASSES: [&str; 7] = [
    "CClientExoApp",
    "CClientExoAppInternal",
    "CGameObject",
    "CNWCObject",
    "CNWCCreature",
    "CNWCModule",
    "CPathfindInformation",
];

pub fn ledger() -> StepLedger {
    StepLedger {
        live: LIVE.load(Ordering::Acquire),
        probe_ok: PROBE_OK.load(Ordering::Acquire),
        steps: STEPS.load(Ordering::Acquire),
        walk_refusals: WALK_REFUSALS.load(Ordering::Acquire),
        drive_refusals: DRIVE_REFUSALS.load(Ordering::Acquire),
        next_sample_ms: NEXT_SAMPLE_MS.load(Ordering::Acquire),
    }
}

#[inline]
unsafe fn ensure_probe(cre: isize, intern_ptr: isize) -> bool {
    if !PROBED.swap(true, Ordering::AcqRel) {
        let ok = unsafe {
            crate::engine::builds::global().probe_class("CNWCCreature", cre as usize)
                && crate::engine::builds::global().probe_class("CClientExoAppInternal", intern_ptr as usize)
        };
        PROBE_OK.store(ok, Ordering::Release);
        ok
    } else {
        PROBE_OK.load(Ordering::Acquire)
    }
}

#[inline]
unsafe fn call_next_walk(cre: isize) -> i32 {
    if let Some(next) = unsafe { crate::services::read_slot::<WalkUpdateLocationFn>(&SLOT_WALK) } {
        unsafe { next(cre) }
    } else {
        0
    }
}

#[inline]
unsafe fn call_next_creature_update(msg: isize, object_id: u32, flags: u32) -> i32 {
    if let Some(next) =
        unsafe { crate::services::read_slot::<HandleServerToPlayerCreatureUpdate_UpdateFn>(&SLOT_CREATURE_UPDATE) }
    {
        unsafe { next(msg, object_id, flags) }
    } else {
        0
    }
}

#[inline]
unsafe fn has_drive_input(intern: CClientExoAppInternal) -> bool {
    if unsafe { intern.drive_walk() != 0 } {
        return true;
    }
    let keys = intern.drive_keys_ptr();
    for i in 0..DRIVE_KEY_COUNT {
        if unsafe { *keys.add(i) != 0 } {
            return true;
        }
    }
    false
}

#[inline]
unsafe fn player_creature_by_id(exo: isize, object_id: u32) -> Option<CNWCCreature> {
    let go = unsafe { CClientExoApp::new(exo).get_game_object(object_id) }?;
    if go.is_null() {
        return None;
    }
    let obj = unsafe { go.as_nwc_object() };
    if obj.is_null() || unsafe { obj.r#type() != OBJECT_TYPE_CREATURE } {
        return None;
    }
    Some(CNWCCreature::new(obj.ptr))
}

#[inline]
unsafe fn read_waypoint(wp_base: usize, idx: usize) -> Vec3 {
    let ptr = core::ptr::with_exposed_provenance::<Vec3>(wp_base + idx * WAYPOINT_STRIDE);
    unsafe { core::ptr::read_unaligned(ptr) }
}

#[inline]
unsafe fn snapshot_waypoints(creature: CNWCCreature) -> WaypointSnapshot {
    let base = unsafe { creature.waypoints() } as usize;
    let cursor = unsafe { creature.waypoint_cursor() } as usize;
    let count = unsafe { creature.waypoint_count() };
    let path_from_server = unsafe { creature.path_from_server() };
    let (last_x_bits, last_y_bits, last_z_bits) = if base != 0 && count != 0 {
        let last = unsafe { read_waypoint(base, (count - 1) as usize) };
        (last.x.to_bits(), last.y.to_bits(), last.z.to_bits())
    } else {
        (0, 0, 0)
    };
    WaypointSnapshot {
        base,
        cursor,
        count,
        path_from_server,
        last_x_bits,
        last_y_bits,
        last_z_bits,
    }
}

/// Tests every non-degenerate sub-segment of `before -> waypoints[start_idx..start_idx+crossed_len] -> after`
/// with zero heap allocation.
#[inline]
unsafe fn test_walk_polyline(
    mode: StepTestMode,
    area_ptr: isize,
    cre: isize,
    before: Vec3,
    after: Vec3,
    wp_base: usize,
    start_idx: usize,
    crossed_len: usize,
    height: f32,
) -> bool {
    match mode {
        StepTestMode::DoorsOnly => {
            let Some(doors_fn) =
                (unsafe { crate::services::read_trampoline::<AreaNoNonWalkPolysInDoorsFn>(&DOORS_LINE_FN) })
            else {
                return true;
            };
            let z_min = before.z.min(after.z) - 0.1;
            let z_max = before.z.max(after.z) + height + 0.1;
            let mut blocking_oid: u32 = INVALID_OID;
            let mut px = before.x;
            let mut py = before.y;
            for i in 0..crossed_len {
                let wp = unsafe { read_waypoint(wp_base, start_idx + i) };
                if is_substep_2d(px, py, wp.x, wp.y) {
                    let ok = unsafe {
                        doors_fn(
                            area_ptr,
                            px,
                            py,
                            wp.x,
                            wp.y,
                            z_min,
                            z_max,
                            LINE_RADIUS,
                            INVALID_OID,
                            &mut blocking_oid,
                            0,
                            0,
                            0,
                        )
                    };
                    if ok != 1 {
                        return false;
                    }
                }
                px = wp.x;
                py = wp.y;
            }
            if is_substep_2d(px, py, after.x, after.y) {
                let ok = unsafe {
                    doors_fn(
                        area_ptr,
                        px,
                        py,
                        after.x,
                        after.y,
                        z_min,
                        z_max,
                        LINE_RADIUS,
                        INVALID_OID,
                        &mut blocking_oid,
                        0,
                        0,
                        0,
                    )
                };
                if ok != 1 {
                    return false;
                }
            }
            true
        }
        StepTestMode::FullLine => {
            let Some(test_line) =
                (unsafe { crate::services::read_trampoline::<TestDirectLineFn>(&TEST_LINE_FN) })
            else {
                return true;
            };
            let n_segs = (crossed_len + 1) as f32;
            let dz = after.z - before.z;
            let mut prev = before;
            for i in 0..crossed_len {
                let wp = unsafe { read_waypoint(wp_base, start_idx + i) };
                let t = ((i + 1) as f32) / n_segs;
                let next = Vec3 {
                    x: wp.x,
                    y: wp.y,
                    z: before.z + dz * t,
                };
                if is_substep_2d(prev.x, prev.y, next.x, next.y) {
                    let ok = unsafe {
                        test_line(
                            area_ptr,
                            cre,
                            VectorArg::of(&prev),
                            VectorArg::of(&next),
                            LINE_RADIUS,
                            height,
                            NO_CREATURES,
                        )
                    };
                    if ok != 1 {
                        return false;
                    }
                }
                prev = next;
            }
            if is_substep_2d(prev.x, prev.y, after.x, after.y) {
                let ok = unsafe {
                    test_line(
                        area_ptr,
                        cre,
                        VectorArg::of(&prev),
                        VectorArg::of(&after),
                        LINE_RADIUS,
                        height,
                        NO_CREATURES,
                    )
                };
                if ok != 1 {
                    return false;
                }
            }
            true
        }
    }
}

/// Ends an active client walk after a refusal so the waypoint cursor cannot remain past a corner and the
/// server-stop skip branch cannot drop the server's next stationary update.
#[inline]
unsafe fn end_walk(cre: isize, creature: CNWCCreature, obj: CNWCObject) {
    if unsafe { creature.waypoint_count() != 0 } {
        if let Some(set_wps) =
            unsafe { crate::services::read_trampoline::<CreatureSetWayPointsFn>(&SET_WAYPOINTS_FN) }
        {
            unsafe { set_wps(cre, 0, 0) };
        }
    }
    unsafe {
        creature.set_driving(0);
        creature.set_speed_factor(0.0);
    }
    let cur_anim = unsafe { obj.animation() } as u16;
    if !is_animation_stationary(cur_anim) {
        if let Some(set_anim) =
            unsafe { crate::services::read_trampoline::<ObjSetAnimationFn>(&SET_ANIM_FN) }
        {
            let stop = stop_animation(unsafe { obj.looping_animation() });
            unsafe { set_anim(cre, stop) };
        }
    }
}

unsafe extern "C" fn on_walk_update_location(cre: isize) -> i32 {
    let intern = unsafe { crate::services::live_internal(&APP_MANAGER_SYM) };
    if intern.is_null() || cre == 0 {
        return unsafe { call_next_walk(cre) };
    }
    let obj = CNWCObject::new(cre);
    if unsafe { obj.id() != intern.player_creature_id() } {
        return unsafe { call_next_walk(cre) };
    }

    let ok = unsafe { ensure_probe(cre, intern.ptr) };
    if !LIVE.swap(true, Ordering::AcqRel) {
        crate::runtime::log::global_info(if ok {
            "StepGuard: first player step -- hook is LIVE"
        } else {
            "StepGuard: layout probe failed -- engine walk untouched"
        });
    }

    let module = unsafe { crate::services::live_module(&APP_MANAGER_SYM) };
    let area = if module.is_null() {
        crate::engine::engine_gen::views::CNWCArea::new(0)
    } else {
        unsafe { module.current_area() }
    };
    let creature = CNWCCreature::new(cre);
    let pathfind = unsafe { creature.pathfind() };
    if !ok || area.is_null() || pathfind.is_null() {
        return unsafe { call_next_walk(cre) };
    }

    let before: Vec3 = unsafe { creature.desired_pos() };
    let wp_base_before = unsafe { creature.waypoints() } as usize;
    let wp_cursor_before = unsafe { creature.waypoint_cursor() } as usize;
    let wp_count_before = unsafe { creature.waypoint_count() };
    let driving_before = unsafe { creature.driving() != 0 };

    let r = unsafe { call_next_walk(cre) };

    let after: Vec3 = unsafe { creature.desired_pos() };
    if !is_step_2d(before.x, before.y, after.x, after.y)
        || unsafe { module.current_area().ptr != area.ptr }
    {
        return r;
    }

    let wp_base_after = unsafe { creature.waypoints() } as usize;
    let wp_cursor_after = unsafe { creature.waypoint_cursor() } as usize;
    let wp_count_after = unsafe { creature.waypoint_count() };
    let (start_idx, crossed_len) = crossed_waypoint_range(
        wp_base_before,
        wp_count_before,
        wp_cursor_before,
        wp_base_after,
        wp_count_after,
        wp_cursor_after,
    );

    let height = unsafe { *pathfind.space_args_ptr().add(1) };
    let mode = step_test_mode(driving_before);
    let clear = unsafe {
        test_walk_polyline(
            mode,
            area.ptr,
            cre,
            before,
            after,
            wp_base_after,
            start_idx,
            crossed_len,
            height,
        )
    };
    if clear {
        STEPS.fetch_add(1, Ordering::Relaxed);
        return r;
    }

    unsafe {
        creature.set_desired_pos(before);
        creature.set_position(VectorArg::of(&before));
        end_walk(cre, creature, obj);
    }
    if driving_before {
        DRIVE_REFUSALS.fetch_add(1, Ordering::Relaxed);
    } else {
        WALK_REFUSALS.fetch_add(1, Ordering::Relaxed);
    }
    r
}

unsafe extern "C" fn on_creature_update(msg: isize, object_id: u32, flags: u32) -> i32 {
    let exo = unsafe { crate::services::live_exo_app(&APP_MANAGER_SYM) };
    if exo == 0 {
        return unsafe { call_next_creature_update(msg, object_id, flags) };
    }
    let intern = unsafe { CClientExoApp::new(exo).internal() };
    if intern.is_null() || unsafe { object_id != intern.player_creature_id() } {
        return unsafe { call_next_creature_update(msg, object_id, flags) };
    }

    let mut was_driving = false;
    let mut saved_special_walk = 0.0f32;
    let mut wp_before = WaypointSnapshot::default();
    if let Some(creature) = unsafe { player_creature_by_id(exo, object_id) } {
        if unsafe { ensure_probe(creature.ptr, intern.ptr) } {
            was_driving = unsafe { creature.driving() != 0 };
            saved_special_walk = unsafe { creature.special_walk() };
            wp_before = unsafe { snapshot_waypoints(creature) };
            if should_clear_stale_driving(
                was_driving,
                unsafe { has_drive_input(intern) },
                crate::services::camera::free_cam::active(),
            ) {
                unsafe { creature.set_driving(0) };
            }
        }
    }

    let r = unsafe { call_next_creature_update(msg, object_id, flags) };

    if PROBE_OK.load(Ordering::Acquire) {
        if let Some(creature) = unsafe { player_creature_by_id(exo, object_id) } {
            let driving_after = unsafe { creature.driving() != 0 };
            let anim_after = unsafe { CNWCObject::new(creature.ptr).animation() } as u16;
            let wp_after = unsafe { snapshot_waypoints(creature) };
            let has_waypoints_after = wp_after.count != 0;
            let next_driving = post_update_driving(
                was_driving,
                driving_after,
                unsafe { has_drive_input(intern) },
                crate::services::camera::free_cam::active(),
                anim_after,
                has_waypoints_after,
                waypoints_unchanged(wp_before, wp_after),
            );
            if next_driving != driving_after {
                unsafe { creature.set_driving(i32::from(next_driving)) };
                if next_driving && !driving_after && saved_special_walk > 0.0 {
                    unsafe { creature.set_special_walk(saved_special_walk) };
                }
            }
        }
    }
    r
}

static STEP_LOG_KNOB: crate::runtime::knobs::KnobRef = crate::runtime::knobs::KnobRef::new(b"general.steplog");

unsafe extern "C" fn on_trace_frame(_ctx: usize) {
    if !STEP_LOG_KNOB.bool_or(false) {
        return;
    }
    let now = crate::platform::clock::monotonic_ms();
    if now < NEXT_SAMPLE_MS.load(Ordering::Acquire) {
        return;
    }
    NEXT_SAMPLE_MS.store(now.saturating_add(SAMPLE_PERIOD_MS), Ordering::Release);

    let app = unsafe { crate::services::live_exo_app(&APP_MANAGER_SYM) };
    if app == 0 {
        return;
    }
    let exo = CClientExoApp::new(app);
    let intern = unsafe { exo.internal() };
    if intern.is_null() {
        return;
    }
    let pid = unsafe { intern.player_creature_id() };
    let Some(go) = (unsafe { exo.get_game_object(pid) }) else {
        return;
    };
    if go.is_null() {
        return;
    }
    let cre = unsafe { go.as_nwc_object() };
    if cre.is_null() || unsafe { cre.r#type() != OBJECT_TYPE_CREATURE } {
        return;
    }
    let v = unsafe { cre.position() };
    let refused = WALK_REFUSALS.load(Ordering::Acquire) + DRIVE_REFUSALS.load(Ordering::Acquire);
    crate::runtime::log::global_info(&format!(
        "StepGuard: at ({:.2},{:.2},{:.2}) refused={refused}",
        v.x, v.y, v.z
    ));
    // Its own line: `tools/live/step_guard_grade.py` matches the one above to its end.
    if PROBE_OK.load(Ordering::Acquire) {
        let creature = CNWCCreature::new(cre.ptr);
        crate::runtime::log::global_info(&unsafe {
            format!(
                "StepGuard: gait driving={} keys={} anim={} factor={:.2} special={:.2} walk={:.0} run={:.0} \
                 server-path={} waypoints={} refused-drive={}",
                creature.driving(),
                i32::from(has_drive_input(intern)),
                cre.animation(),
                creature.speed_factor(),
                creature.special_walk(),
                creature.walk_rate(),
                creature.run_rate(),
                creature.path_from_server(),
                creature.waypoint_count(),
                DRIVE_REFUSALS.load(Ordering::Acquire),
            )
        });
    }
}

pub struct StepGuardRustService;

impl RustService for StepGuardRustService {
    fn name(&self) -> &'static str {
        "StepGuard"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
            ctx.log
                .always("StepGuard: standing down as a unit -- required engine layout offset missing");
            return Err("missing StepGuard layout offset");
        }
        if !crate::services::require_syms(ctx, &REQUIRED_SYMS, "StepGuard") {
            return Err("missing StepGuard engine symbol");
        }
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        let test_line = ctx.symbols.resolve(ctx.builds, SymId::TestDirectLine);
        let doors_line = ctx
            .symbols
            .resolve(ctx.builds, SymId::AreaNoNonWalkPolysInDoors);
        let set_wps = ctx.symbols.resolve(ctx.builds, SymId::CreatureSetWayPoints);
        let set_anim = ctx.symbols.resolve(ctx.builds, SymId::ObjSetAnimation);
        APP_MANAGER_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );
        TEST_LINE_FN.store(
            core::ptr::with_exposed_provenance_mut(test_line as usize),
            Ordering::Release,
        );
        DOORS_LINE_FN.store(
            core::ptr::with_exposed_provenance_mut(doors_line as usize),
            Ordering::Release,
        );
        SET_WAYPOINTS_FN.store(
            core::ptr::with_exposed_provenance_mut(set_wps as usize),
            Ordering::Release,
        );
        SET_ANIM_FN.store(
            core::ptr::with_exposed_provenance_mut(set_anim as usize),
            Ordering::Release,
        );

        let slot = unsafe {
            ctx.hooks
                .chain_walk_update_location(on_walk_update_location, CHAIN_PRIORITY)
        };
        if slot.is_null() {
            ctx.log
                .info("StepGuard: standing down (WalkUpdateLocation chain refused)");
            return Err("WalkUpdateLocation chain refused");
        }
        SLOT_WALK.store(slot.cast(), Ordering::Release);

        let update_slot = unsafe {
            ctx.hooks
                .chain_handle_server_to_player_creature_update_update(
                    on_creature_update,
                    CHAIN_PRIORITY,
                )
        };
        if update_slot.is_null() {
            ctx.log.info(
                "StepGuard: HandleServerToPlayerCreatureUpdate_Update chain refused (continuing with walk guard)",
            );
        } else {
            SLOT_CREATURE_UPDATE.store(update_slot.cast(), Ordering::Release);
        }

        let _ = ctx.frames.register_native(
            TRACE_FRAME_PHASE,
            TRACE_FRAME_PRIORITY,
            on_trace_frame,
            0,
            "StepGuard.trace",
        );
        crate::services::camera::ghost_guard::initialize(ctx);
        ctx.log
            .info("StepGuard: chained CNWCCreature::WalkUpdateLocation + HandleServerToPlayerCreatureUpdate_Update");
        Ok(())
    }
}
