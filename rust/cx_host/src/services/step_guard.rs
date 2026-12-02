//! Pure-Rust step-guard service (`managed/Services/Camera/StepGuardService.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use cx_core::step_guard::{StepLedger, is_step_2d};

use crate::abi::{Vec3, VectorArg};
use crate::engine_gen::SymId;
use crate::engine_gen::fns::{TestDirectLineFn, WalkUpdateLocationFn};
use crate::engine_gen::views::{CNWCCreature, CNWCObject};
use crate::service::{HostContext, RustService};

const CHAIN_PRIORITY: i32 = 50;
const TRACE_FRAME_PHASE: usize = 2; // PostPresent
const TRACE_FRAME_PRIORITY: i32 = 52;
const SAMPLE_PERIOD_MS: u64 = 1000;
const OBJECT_TYPE_CREATURE: u8 = 5;
const LINE_RADIUS: f32 = 0.0;
const NO_CREATURES: i32 = 0;

pub type StepLogEnabledCb = unsafe extern "C" fn() -> u8;

static SLOT_WALK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TEST_LINE_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static STEP_LOG_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static LIVE: AtomicBool = AtomicBool::new(false);
static PROBE_OK: AtomicBool = AtomicBool::new(false);
static STEPS: AtomicU64 = AtomicU64::new(0);
static WALK_REFUSALS: AtomicU64 = AtomicU64::new(0);
static DRIVE_REFUSALS: AtomicU64 = AtomicU64::new(0);
static NEXT_SAMPLE_MS: AtomicU64 = AtomicU64::new(0);

const REQUIRED_SYMS: [SymId; 4] = [
    SymId::WalkUpdateLocation,
    SymId::TestDirectLine,
    SymId::AppManager,
    SymId::GetModule,
];

const REQUIRED_CLASSES: [&str; 6] = [
    "CClientExoApp",
    "CClientExoAppInternal",
    "CNWCObject",
    "CNWCCreature",
    "CNWCModule",
    "CPathfindInformation",
];

pub fn set_step_log_cb(cb: Option<StepLogEnabledCb>) {
    super::store_opt_fn(&STEP_LOG_CB, cb);
}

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
unsafe fn call_next_walk(cre: isize) -> i32 {
    if let Some(next) = unsafe { super::read_slot::<WalkUpdateLocationFn>(&SLOT_WALK) } {
        unsafe { next(cre) }
    } else {
        0
    }
}

unsafe extern "C" fn on_walk_update_location(cre: isize) -> i32 {
    let intern = unsafe { super::live_internal(&APP_MANAGER_SYM) };
    if intern.is_null() || cre == 0 {
        return unsafe { call_next_walk(cre) };
    }
    let obj = CNWCObject::new(cre);
    if unsafe { obj.id() != intern.player_creature_id() } {
        return unsafe { call_next_walk(cre) };
    }

    if !LIVE.swap(true, Ordering::AcqRel) {
        let ok = unsafe { crate::builds::global().probe_class("CNWCCreature", cre as usize) };
        PROBE_OK.store(ok, Ordering::Release);
        crate::log::global_info(if ok {
            "StepGuard: first player step -- hook is LIVE"
        } else {
            "StepGuard: layout probe failed -- engine walk untouched"
        });
    }

    let module = unsafe { super::live_module(&APP_MANAGER_SYM) };
    let area = if module.is_null() {
        crate::engine_gen::views::CNWCArea::new(0)
    } else {
        unsafe { module.current_area() }
    };
    let creature = CNWCCreature::new(cre);
    let pathfind = unsafe { creature.pathfind() };
    if !PROBE_OK.load(Ordering::Acquire) || area.is_null() || pathfind.is_null() {
        return unsafe { call_next_walk(cre) };
    }

    let before: Vec3 = unsafe { creature.desired_pos() };
    let r = unsafe { call_next_walk(cre) };
    let after: Vec3 = unsafe { creature.desired_pos() };
    if !is_step_2d(before.x, before.y, after.x, after.y)
        || unsafe { module.current_area().ptr != area.ptr }
    {
        return r;
    }

    let Some(test_line) = (unsafe { super::read_trampoline::<TestDirectLineFn>(&TEST_LINE_FN) }) else {
        return r;
    };
    let space_arg = unsafe { *pathfind.space_args_ptr().add(1) };
    let from = unsafe { VectorArg::of(&before) };
    let to = unsafe { VectorArg::of(&after) };
    let clear = unsafe { test_line(area.ptr, cre, from, to, LINE_RADIUS, space_arg, NO_CREATURES) };
    if clear == 1 {
        STEPS.fetch_add(1, Ordering::Relaxed);
        return r;
    }

    unsafe {
        creature.set_desired_pos(before);
        creature.set_position(VectorArg::of(&before));
    }
    if unsafe { creature.driving() != 0 } {
        DRIVE_REFUSALS.fetch_add(1, Ordering::Relaxed);
    } else {
        WALK_REFUSALS.fetch_add(1, Ordering::Relaxed);
    }
    r
}

unsafe extern "C" fn on_trace_frame(_ctx: usize) {
    let enabled = unsafe { super::read_trampoline::<StepLogEnabledCb>(&STEP_LOG_CB) }
        .is_some_and(|cb| unsafe { cb() } != 0);
    if !enabled {
        return;
    }
    let now = crate::clock::monotonic_ms();
    if now < NEXT_SAMPLE_MS.load(Ordering::Acquire) {
        return;
    }
    NEXT_SAMPLE_MS.store(now.saturating_add(SAMPLE_PERIOD_MS), Ordering::Release);

    let app = unsafe { super::live_exo_app(&APP_MANAGER_SYM) };
    if app == 0 {
        return;
    }
    let exo = crate::engine_gen::views::CClientExoApp::new(app);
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
    crate::log::global_info(&format!(
        "StepGuard: at ({:.2},{:.2},{:.2}) refused={refused}",
        v.x, v.y, v.z
    ));
}

pub struct StepGuardRustService;

impl RustService for StepGuardRustService {
    fn name(&self) -> &'static str {
        "StepGuard"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
            ctx.log.always("StepGuard: standing down as a unit -- required engine layout offset missing");
            return Err("missing StepGuard layout offset");
        }
        if !super::require_syms(ctx, &REQUIRED_SYMS, "StepGuard") {
            return Err("missing StepGuard engine symbol");
        }
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        let test_line = ctx.symbols.resolve(ctx.builds, SymId::TestDirectLine);
        APP_MANAGER_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );
        TEST_LINE_FN.store(
            core::ptr::with_exposed_provenance_mut(test_line as usize),
            Ordering::Release,
        );

        let slot = unsafe { ctx.hooks.chain_walk_update_location(on_walk_update_location, CHAIN_PRIORITY) };
        if slot.is_null() {
            ctx.log.info("StepGuard: standing down (WalkUpdateLocation chain refused)");
            return Err("WalkUpdateLocation chain refused");
        }
        SLOT_WALK.store(slot.cast(), Ordering::Release);
        let _ = ctx.frames.register_native(
            TRACE_FRAME_PHASE,
            TRACE_FRAME_PRIORITY,
            on_trace_frame,
            0,
            "StepGuard.trace",
        );
        ctx.log.info("StepGuard: chained CNWCCreature::WalkUpdateLocation");
        Ok(())
    }
}
