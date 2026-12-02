//! Pure-Rust camera-relative WASD drive service (`managed/Services/Camera/CameraDriveService.cs`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64, Ordering};

use cx_core::camera_drive::{
    DriveWhy, forward_slots, heading_deg, heading_dir_xy, key_axes, quat_right, resolve_face_mode,
    slew, tenths,
};

use crate::abi::Vec3;
use crate::engine_gen::SymId;
use crate::engine_gen::fns::{GetGameObjectFn, UpdateDriveModeFn};
use crate::engine_gen::views::{CClientExoAppInternal, CNWCCreature, CNWCObject, Camera};
use crate::service::{HostContext, RustService};

const FWD: usize = 0;
const BACK: usize = 1;
const TURN_L: usize = 2;
const TURN_R: usize = 3;
const STRAFE_L: usize = 4;
const STRAFE_R: usize = 5;
const KEY_COUNT: usize = 6;
const PLAYER_CONTROLLED: i16 = 2;
const OBJECT_TYPE_CREATURE: u8 = 5;
const MAJOR_INPUT: u8 = 6;
const MINOR_ABORT_DRIVE: u8 = 0x21;

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct CameraDriveCtx {
    pub free_active: u8,
    pub mode: i32,
    pub mode_enabled: u8,
    pub mode_drive: u8,
    pub mode_face: u8,
    pub mode_side_run: u8,
    pub locked_on: u8,
    pub gate_up: u8,
    pub turn_rate: f32,
    pub hz: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct CameraDriveStats {
    pub live: u8,
    pub probe_ok: u8,
    pub no_forward: u8,
    pub held: u8,
    pub why: u8,
    pub turn_axis: i32,
    pub tenths: i32,
    pub sends: i32,
    pub latches: i32,
    pub aborts: i32,
}

pub type ReadCtxCb = unsafe extern "C" fn(out: *mut CameraDriveCtx);

static ORIG_UPDATE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GET_GAME_OBJ_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static READ_CTX_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static LIVE: AtomicBool = AtomicBool::new(false);
static PROBE_OK: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ENGINE_ABORTS: AtomicBool = AtomicBool::new(false);
static NO_FORWARD: AtomicBool = AtomicBool::new(false);
static HELD: AtomicBool = AtomicBool::new(false);
static TURN_AXIS: AtomicI32 = AtomicI32::new(0);
static WHY: AtomicI32 = AtomicI32::new(DriveWhy::Idle as i32);
static SENT_TENTHS: AtomicI32 = AtomicI32::new(-1);
static TENTHS: AtomicI32 = AtomicI32::new(0);
static HEADING_BITS: AtomicU32 = AtomicU32::new(0);
static LAST_F_BITS: AtomicU32 = AtomicU32::new(0);
static LAST_S_BITS: AtomicU32 = AtomicU32::new(0);
static LAST_TICK_MS: AtomicU64 = AtomicU64::new(0);
static LAST_SEND_MS: AtomicU64 = AtomicU64::new(0);
static SENDS: AtomicI32 = AtomicI32::new(0);
static LATCHES: AtomicI32 = AtomicI32::new(0);
static ABORTS: AtomicI32 = AtomicI32::new(0);

const REQUIRED_CLASSES: [&str; 5] = [
    "CClientExoAppInternal",
    "CNWCObject",
    "CNWCCreature",
    "CNWCModule",
    "Camera",
];

const REQUIRED_SYMS: [SymId; 5] = [
    SymId::UpdateDriveMode,
    SymId::AppManager,
    SymId::GetGameObject,
    SymId::GetModule,
    SymId::SendPlayerToServerMessage,
];

pub fn set_read_ctx_cb(cb: Option<ReadCtxCb>) {
    super::store_opt_fn(&READ_CTX_CB, cb);
}

#[inline]
pub fn stats() -> CameraDriveStats {
    CameraDriveStats {
        live: u8::from(LIVE.load(Ordering::Acquire)),
        probe_ok: u8::from(PROBE_OK.load(Ordering::Acquire)),
        no_forward: u8::from(NO_FORWARD.load(Ordering::Acquire)),
        held: u8::from(HELD.load(Ordering::Acquire)),
        why: WHY.load(Ordering::Acquire) as u8,
        turn_axis: TURN_AXIS.load(Ordering::Acquire),
        tenths: TENTHS.load(Ordering::Acquire),
        sends: SENDS.load(Ordering::Acquire),
        latches: LATCHES.load(Ordering::Acquire),
        aborts: ABORTS.load(Ordering::Acquire),
    }
}

#[inline]
unsafe fn call_orig_step(app: isize, a: CClientExoAppInternal) {
    let keys_ptr = a.drive_keys_ptr();
    let held = (unsafe { a.drive_walk() }
        | unsafe { *keys_ptr.add(FWD) }
        | unsafe { *keys_ptr.add(BACK) }
        | unsafe { *keys_ptr.add(STRAFE_L) }
        | unsafe { *keys_ptr.add(STRAFE_R) })
        != 0;
    HELD.store(held, Ordering::Release);
    if let Some(orig) = unsafe { super::read_trampoline::<UpdateDriveModeFn>(&ORIG_UPDATE) } {
        unsafe { orig(app) };
    }
}

#[inline]
fn wanted(a: CClientExoAppInternal, ctx: &CameraDriveCtx) -> (DriveWhy, isize, isize, isize) {
    if ctx.mode < 0 {
        return (DriveWhy::NoMode, 0, 0, 0);
    }
    if ctx.mode_enabled == 0 {
        return (DriveWhy::Master, 0, 0, 0);
    }
    if ctx.mode_drive == 0 {
        return (DriveWhy::Off, 0, 0, 0);
    }
    if ctx.gate_up != 0 {
        return (DriveWhy::Gate, 0, 0, 0);
    }
    let module = unsafe { super::live_module(&APP_MANAGER_SYM) };
    if module.is_null() {
        return (DriveWhy::NoCamera, 0, 0, 0);
    }
    let cam = unsafe { module.camera().ptr };
    if cam == 0 {
        return (DriveWhy::NoCamera, 0, 0, 0);
    }
    let exo = unsafe { super::live_exo_app(&APP_MANAGER_SYM) };
    let cre = if exo == 0 {
        0
    } else if let Some(get_obj) =
        unsafe { super::read_trampoline::<GetGameObjectFn>(&GET_GAME_OBJ_FN) }
    {
        unsafe { get_obj(exo, a.player_creature_id()) }
    } else {
        0
    };
    if cre == 0 || unsafe { CNWCObject::new(cre).r#type() != OBJECT_TYPE_CREATURE } {
        return (DriveWhy::NoCreature, 0, cam, module.ptr);
    }
    let c = CNWCCreature::new(cre);
    if unsafe { (c.ai_flags() & PLAYER_CONTROLLED) == 0 || c.drive_enabled() == 0 } {
        return (DriveWhy::NotDrivable, cre, cam, module.ptr);
    }
    (DriveWhy::Active, cre, cam, module.ptr)
}

#[inline]
fn abort_drive() {
    let _ = unsafe { crate::client_api::send(MAJOR_INPUT, MINOR_ABORT_DRIVE, core::ptr::null(), 0) };
    ABORTS.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn on_update_drive_mode(app: isize) {
    if !LIVE.swap(true, Ordering::AcqRel) {
        let ok = unsafe {
            crate::builds::global().probe_class("CClientExoAppInternal", app as usize)
        };
        PROBE_OK.store(ok, Ordering::Release);
        crate::log::global_info(if ok {
            "CameraDrive: first UpdateDriveMode -- hook is LIVE"
        } else {
            "CameraDrive: layout probe failed -- engine drive untouched"
        });
    }

    let mut ctx = CameraDriveCtx::default();
    if let Some(read_ctx) = unsafe { super::read_trampoline::<ReadCtxCb>(&READ_CTX_CB) } {
        unsafe { read_ctx(&mut ctx) };
    }

    let a = CClientExoAppInternal::new(app);
    let keys_ptr = a.drive_keys_ptr();

    if ctx.free_active != 0 {
        WHY.store(DriveWhy::Free as i32, Ordering::Release);
        NO_FORWARD.store(false, Ordering::Release);
        TURN_AXIS.store(0, Ordering::Release);
        if ACTIVE.swap(false, Ordering::AcqRel) {
            abort_drive();
        }
        let walk0 = unsafe { a.drive_walk() };
        let mut saved = [0i32; KEY_COUNT];
        for (idx, dst) in saved.iter_mut().enumerate() {
            *dst = unsafe { *keys_ptr.add(idx) };
            unsafe { *keys_ptr.add(idx) = 0 };
        }
        unsafe { a.set_drive_walk(0) };
        unsafe { call_orig_step(app, a) };
        unsafe { a.set_drive_walk(walk0) };
        for (idx, &v) in saved.iter().enumerate() {
            unsafe { *keys_ptr.add(idx) = v };
        }
        return;
    }

    let walk0 = unsafe { a.drive_walk() };
    let mut keys = [0i32; KEY_COUNT];
    let mut any_key = walk0 != 0;
    for (idx, dst) in keys.iter_mut().enumerate() {
        let v = unsafe { *keys_ptr.add(idx) };
        *dst = v;
        any_key |= v != 0;
    }
    let engine_key = (walk0 | keys[FWD] | keys[BACK] | keys[STRAFE_L] | keys[STRAFE_R]) != 0;

    let (mut why, cre, cam, mod_ptr) = if !any_key {
        (DriveWhy::Idle, 0, 0, 0)
    } else if !PROBE_OK.load(Ordering::Acquire) {
        (DriveWhy::Probe, 0, 0, 0)
    } else {
        wanted(a, &ctx)
    };

    let side_run = ctx.mode_face != 0 && (ctx.locked_on != 0 || ctx.mode_side_run != 0);
    let face = resolve_face_mode(
        ctx.mode_face != 0,
        ctx.locked_on != 0,
        ctx.mode_side_run != 0,
        keys[TURN_L],
        keys[TURN_R],
        keys[STRAFE_L],
        keys[STRAFE_R],
    );

    let (mut f, mut s, mut turn_axis) = (0.0f32, 0.0f32, 0i32);
    if why == DriveWhy::Active {
        let (fs, ss, ta) = key_axes(
            face,
            keys[FWD],
            keys[BACK],
            keys[TURN_L],
            keys[TURN_R],
            keys[STRAFE_L],
            keys[STRAFE_R],
            walk0,
        );
        f = fs as f32;
        s = ss as f32;
        turn_axis = ta as i32;
        if fs == 0 && ss == 0 {
            why = if turn_axis != 0 {
                DriveWhy::TurnOnly
            } else {
                DriveWhy::Cancelled
            };
        }
    }

    TURN_AXIS.store(turn_axis, Ordering::Release);
    WHY.store(why as i32, Ordering::Release);
    NO_FORWARD.store(why == DriveWhy::Active && !face && f <= 0.0, Ordering::Release);

    if why != DriveWhy::Active {
        if ACTIVE.load(Ordering::Acquire) && !any_key {
            ACTIVE.store(false, Ordering::Release);
            if !ENGINE_ABORTS.load(Ordering::Acquire) {
                abort_drive();
            }
        }
        if why == DriveWhy::TurnOnly {
            let t2 = keys[TURN_L];
            let t3 = keys[TURN_R];
            unsafe {
                *keys_ptr.add(TURN_L) = 0;
                *keys_ptr.add(TURN_R) = 0;
                call_orig_step(app, a);
                *keys_ptr.add(TURN_L) = t2;
                *keys_ptr.add(TURN_R) = t3;
            }
            return;
        }
        unsafe { call_orig_step(app, a) };
        return;
    }

    let rot = unsafe { Camera::new(cam).rot() };
    let (rx, ry, _) = quat_right(rot.x, rot.y, rot.z, rot.w);
    let now = crate::clock::monotonic_ms();
    let want = if face {
        heading_deg(rx, ry, 1.0, 0.0)
    } else {
        heading_deg(rx, ry, f, s)
    };

    let mut heading = f32::from_bits(HEADING_BITS.load(Ordering::Acquire));
    let mut last_tick = LAST_TICK_MS.load(Ordering::Acquire);
    if !ACTIVE.load(Ordering::Acquire) {
        heading = want;
        last_tick = now;
    }
    let dt = ((now.saturating_sub(last_tick)) as f32 * 0.001).min(0.1);
    LAST_TICK_MS.store(now, Ordering::Release);
    heading = if side_run && f < 0.0 {
        want
    } else {
        slew(heading, want, ctx.turn_rate, dt)
    };
    HEADING_BITS.store(heading.to_bits(), Ordering::Release);

    let last_f = f32::from_bits(LAST_F_BITS.load(Ordering::Acquire));
    let last_s = f32::from_bits(LAST_S_BITS.load(Ordering::Acquire));
    let keys_changed = f != last_f || s != last_s;
    LAST_F_BITS.store(f.to_bits(), Ordering::Release);
    LAST_S_BITS.store(s.to_bits(), Ordering::Release);

    let t = tenths(heading);
    TENTHS.store(t, Ordering::Release);
    let (dx, dy) = heading_dir_xy(t);
    let dir = Vec3 { x: dx, y: dy, z: 0.0 };

    let obj = CNWCObject::new(cre);
    let creature = CNWCCreature::new(cre);
    let mod_view = crate::engine_gen::views::CNWCModule::new(mod_ptr);
    unsafe {
        obj.set_orientation(dir);
        creature.set_facing_target(dir);
        creature.set_facing_target_b(dir);
        mod_view.set_chase_suppressed(1);
        mod_view.set_chase_was_idle(0);
    }

    let hz_ms = if ctx.hz > 0.0 {
        (1000.0 / ctx.hz) as u64
    } else {
        0
    };
    if t != SENT_TENTHS.load(Ordering::Acquire)
        && unsafe { a.drive_changed() == 0 }
        && (keys_changed || now.saturating_sub(LAST_SEND_MS.load(Ordering::Acquire)) >= hz_ms)
    {
        unsafe { a.set_drive_changed(1) };
        LATCHES.fetch_add(1, Ordering::Relaxed);
    }

    let send_before = unsafe { a.drive_last_send() };
    let (fwd_run, fwd_walk) = forward_slots(face, f > 0.0, keys[FWD], walk0);
    unsafe {
        *keys_ptr.add(TURN_L) = 0;
        *keys_ptr.add(TURN_R) = 0;
        *keys_ptr.add(FWD) = fwd_run;
        a.set_drive_walk(fwd_walk);
        if face {
            *keys_ptr.add(BACK) = i32::from(f < 0.0);
            *keys_ptr.add(STRAFE_L) = i32::from(s < 0.0);
            *keys_ptr.add(STRAFE_R) = i32::from(s > 0.0);
        } else {
            *keys_ptr.add(BACK) = 0;
            *keys_ptr.add(STRAFE_L) = 0;
            *keys_ptr.add(STRAFE_R) = 0;
        }
        call_orig_step(app, a);
        a.set_drive_walk(walk0);
        for (idx, &v) in keys.iter().enumerate() {
            *keys_ptr.add(idx) = v;
        }
    }
    if unsafe { a.drive_last_send() != send_before } {
        SENT_TENTHS.store(t, Ordering::Release);
        LAST_SEND_MS.store(now, Ordering::Release);
        SENDS.fetch_add(1, Ordering::Relaxed);
    }
    ACTIVE.store(true, Ordering::Release);
    ENGINE_ABORTS.store(engine_key, Ordering::Release);
}

pub struct CameraDriveRustService;

impl RustService for CameraDriveRustService {
    fn name(&self) -> &'static str {
        "CameraDrive"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
            ctx.log.always("CameraDrive: standing down as a unit -- required engine layout offset missing");
            return Err("missing CameraDrive layout offset");
        }
        if !super::require_syms(ctx, &REQUIRED_SYMS, "CameraDrive") {
            return Err("missing CameraDrive engine symbol");
        }
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        let get_obj = ctx.symbols.resolve(ctx.builds, SymId::GetGameObject);
        APP_MANAGER_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );
        GET_GAME_OBJ_FN.store(
            core::ptr::with_exposed_provenance_mut(get_obj as usize),
            Ordering::Release,
        );
        let Some(orig) = (unsafe { ctx.hooks.install_update_drive_mode(on_update_drive_mode) }) else {
            ctx.log.info("CameraDrive: standing down (UpdateDriveMode hook refused)");
            return Err("UpdateDriveMode hook refused");
        };
        ORIG_UPDATE.store(orig as *const () as *mut c_void, Ordering::Release);
        ctx.log.info("CameraDrive: pre-hooked CClientExoAppInternal::UpdateDriveMode");
        Ok(())
    }
}
