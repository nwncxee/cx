//! Pure-Rust owned day/night service (`managed/Services/DayNight/DayNightService.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::services::day_night::{
    CUT_FADE_SEC, DayNightMemory, DayNightPhase, DayNightReading, LightFrame, LightSet, Vec3,
    advance, phase_from_flags, phase_to_u8,
};

use crate::engine::abi::{Vec3 as AbiVec3, VectorArg};
use crate::engine::engine_gen::fns::{
    AreaLoadAreaFn, AreaSetAsDawnFn, AreaSetAsDayFn, AreaSetAsDuskFn, AreaSetAsNightFn,
    AreaUpdateDayNightCycleFn,
};
use crate::engine::engine_gen::views::{CClientExoApp, CNWCArea, CNWCModule};
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::log;
use crate::runtime::policy;
use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::SpinMutex;

const CHAIN_PRIORITY: i32 = 40;
const SAID_CUT: u8 = 1;
const SAID_RESTART: u8 = 2;
const SAID_FLIP: u8 = 4;

struct DayNightState {
    memory: DayNightMemory,
    said: u8,
    policy_epoch: i32,
    owned: bool,
}

impl DayNightState {
    const fn new() -> Self {
        Self {
            memory: DayNightMemory {
                area: 0,
                t_seen: 0.0,
                t0: 0.0,
                cut_left: 0.0,
                from: LightFrame {
                    light: LightSet {
                        ambient: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                        diffuse: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                        fog: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                        fog_amount: 0.0,
                    },
                    shadow_alpha: 0.0,
                    projection_alpha: 0.0,
                },
                from_dir: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                applied: LightFrame {
                    light: LightSet {
                        ambient: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                        diffuse: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                        fog: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                        fog_amount: 0.0,
                    },
                    shadow_alpha: 0.0,
                    projection_alpha: 0.0,
                },
                direction: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                running: 0,
                is_night: 0,
                have: 0,
                done: 0,
            },
            said: 0,
            policy_epoch: -1,
            owned: false,
        }
    }
}

static STATE: SpinMutex<DayNightState> = SpinMutex::new(DayNightState::new());
static IN_LOAD: AtomicBool = AtomicBool::new(false);
static EDGE: AtomicBool = AtomicBool::new(false);
static CUTTING: AtomicI32 = AtomicI32::new(0);

static SHADOW_ALPHA_PTR: AtomicPtr<f32> = AtomicPtr::new(core::ptr::null_mut());
static PROJECTION_ALPHA_PTR: AtomicPtr<f32> = AtomicPtr::new(core::ptr::null_mut());
static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static SLOT_NEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_LOAD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_DAWN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_DUSK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_DAY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_NIGHT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
unsafe fn read_slot<T: Copy>(slot: &AtomicPtr<c_void>) -> Option<T> {
    if core::mem::size_of::<T>() != core::mem::size_of::<isize>() {
        return None;
    }
    let p = slot.load(Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    let raw = unsafe { core::ptr::read_volatile(p.cast::<isize>()) };
    if raw == 0 {
        return None;
    }
    let fp = core::ptr::with_exposed_provenance::<()>(raw as usize);
    Some(unsafe { core::mem::transmute_copy::<*const (), T>(&fp) })
}

#[inline]
unsafe fn read_vec3(ptr: *mut f32) -> Vec3 {
    if ptr.is_null() {
        Vec3::default()
    } else {
        unsafe { Vec3 { x: *ptr, y: *ptr.add(1), z: *ptr.add(2) } }
    }
}

#[inline]
unsafe fn current_module() -> CNWCModule {
    let sym = APP_MANAGER_SYM.load(Ordering::Acquire);
    if sym.is_null() {
        return CNWCModule::new(0);
    }
    let mgr = unsafe { *(sym as *const isize) };
    if mgr == 0 {
        return CNWCModule::new(0);
    }
    let app = unsafe { *(mgr as *const isize) };
    if app == 0 {
        return CNWCModule::new(0);
    }
    unsafe { CClientExoApp::new(app).get_module() }.unwrap_or(CNWCModule::new(0))
}

fn check_owned() -> bool {
    let e = policy::epoch();
    {
        let g = STATE.lock();
        if g.policy_epoch == e {
            return g.owned;
        }
    }
    let now_owned = policy::get_bool(b"daynight.server", false);
    let log_msg = {
        let mut g = STATE.lock();
        let was = g.owned;
        g.policy_epoch = e;
        g.owned = now_owned;
        if now_owned != was { Some(now_owned) } else { None }
    };
    if let Some(held) = log_msg {
        if held {
            log::global_info("DayNight: 'daynight.server' held -- the server owns dawn and dusk (no midpoint dip, no re-cut)");
        } else {
            log::global_info("DayNight: 'daynight.server' released -- vanilla dawn/dusk shaping is back");
        }
    }
    now_owned
}

unsafe fn apply_frame(area: &CNWCArea, frame: &LightFrame, dir: Vec3, aim: bool, shade: bool) {
    let amb = AbiVec3 { x: frame.light.ambient.x, y: frame.light.ambient.y, z: frame.light.ambient.z };
    let dif = AbiVec3 { x: frame.light.diffuse.x, y: frame.light.diffuse.y, z: frame.light.diffuse.z };
    let fog = AbiVec3 { x: frame.light.fog.x, y: frame.light.fog.y, z: frame.light.fog.z };
    unsafe {
        area.area_set_global_light_ambient(1, VectorArg::of(&amb));
        area.area_set_global_light_diffuse(1, VectorArg::of(&dif));
        area.area_set_fog(frame.light.fog_amount as i32, VectorArg::of(&fog));
    }
    let proj_p = PROJECTION_ALPHA_PTR.load(Ordering::Acquire);
    if !proj_p.is_null() {
        unsafe { *proj_p = frame.projection_alpha };
    }
    if shade {
        let shad_p = SHADOW_ALPHA_PTR.load(Ordering::Acquire);
        if !shad_p.is_null() {
            unsafe { *shad_p = frame.shadow_alpha };
        }
    }
    if aim {
        let d = AbiVec3 { x: dir.x, y: dir.y, z: dir.z };
        unsafe { area.area_set_global_light_direction(VectorArg::of(&d), 1) };
    }
}

unsafe extern "C" fn on_update_day_night_cycle(area_ptr: isize, dt: f32) {
    if let Some(orig) = unsafe { read_slot::<AreaUpdateDayNightCycleFn>(&SLOT_NEXT) } {
        unsafe { orig(area_ptr, dt) };
    }
    if !check_owned() {
        let mut g = STATE.lock();
        g.memory.have = 0;
        g.said = 0;
        return;
    }
    if area_ptr == 0 || IN_LOAD.load(Ordering::Acquire) {
        return;
    }

    let area = CNWCArea::new(area_ptr);
    let phase = unsafe { phase_from_flags(area.dawn_running(), area.dusk_running()) };
    let mod_view = if phase == DayNightPhase::None {
        CNWCModule::new(0)
    } else {
        unsafe { current_module() }
    };
    if phase != DayNightPhase::None && mod_view.is_null() {
        return;
    }

    let t = if phase == DayNightPhase::None {
        0.0
    } else {
        let len = unsafe { mod_view.transition_length() };
        if len > 0.0 { (unsafe { mod_view.transition_elapsed() }) / len } else { 1.0 }
    };
    let reading = unsafe {
        DayNightReading {
            area: area_ptr,
            night: LightSet {
                ambient: read_vec3(area.night_ambient_ptr()),
                diffuse: read_vec3(area.night_diffuse_ptr()),
                fog: read_vec3(area.night_fog_ptr()),
                fog_amount: area.night_fog_amount() as f32,
            },
            day: LightSet {
                ambient: read_vec3(area.day_ambient_ptr()),
                diffuse: read_vec3(area.day_diffuse_ptr()),
                fog: read_vec3(area.day_fog_ptr()),
                fog_amount: area.day_fog_amount() as f32,
            },
            moon_dir: read_vec3(area.moon_direction_ptr()),
            sun_dir: read_vec3(area.sun_direction_ptr()),
            t,
            running: phase_to_u8(phase),
            edge: u8::from(EDGE.load(Ordering::Acquire)),
            is_night: u8::from(area.is_night() != 0),
            opacity: area.shadow_opacity(),
        }
    };

    let (step, say_cut, say_restart, say_flip) = {
        let mut g = STATE.lock();
        if EDGE.swap(false, Ordering::AcqRel) || g.memory.area != area_ptr {
            g.said = 0;
        }
        let s = advance(&reading, &mut g.memory, dt);
        let sc = s.cut != 0 && (g.said & SAID_CUT) == 0;
        let sr = s.restart != 0 && (g.said & SAID_RESTART) == 0;
        let sf = s.flip != 0 && (g.said & SAID_FLIP) == 0;
        if sc { g.said |= SAID_CUT; }
        if sr { g.said |= SAID_RESTART; }
        if sf { g.said |= SAID_FLIP; }
        (s, sc, sr, sf)
    };

    if step.hold_t >= 0.0 {
        let len = unsafe { mod_view.transition_length() };
        unsafe { mod_view.set_transition_elapsed(step.hold_t * len) };
    }
    if step.push != 0 {
        unsafe { apply_frame(&area, &step.frame, step.direction, step.aim != 0, step.shade != 0) };
    }
    if say_cut {
        log::global_info(&format!("DayNight: palette cut absorbed -- crossfading over {CUT_FADE_SEC:.2}s instead"));
    }
    if say_restart {
        log::global_info(&format!(
            "DayNight: transition clock rewound to t={:.3}, held at t={:.3} -- the server sends two day/night clocks",
            reading.t, step.hold_t
        ));
    }
    if say_flip {
        log::global_info("DayNight: time-of-day state flipped the area back mid-transition -- the blend ignored it");
    }
}

unsafe extern "C" fn on_load_area(area_ptr: isize, camera: isize, loadscreen: isize) -> i32 {
    EDGE.store(true, Ordering::Release);
    IN_LOAD.store(true, Ordering::Release);
    let r = if let Some(orig) = unsafe { read_slot::<AreaLoadAreaFn>(&SLOT_LOAD) } {
        unsafe { orig(area_ptr, camera, loadscreen) }
    } else {
        0
    };
    IN_LOAD.store(false, Ordering::Release);
    r
}

#[inline]
unsafe fn hold_area(area_ptr: isize) {
    if IN_LOAD.load(Ordering::Acquire)
        || CUTTING.load(Ordering::Acquire) > 0
        || EDGE.load(Ordering::Acquire)
        || area_ptr == 0
    {
        return;
    }
    if !check_owned() {
        return;
    }
    let snapshot = {
        let g = STATE.lock();
        if g.memory.have == 0 || g.memory.area != area_ptr {
            None
        } else {
            Some((g.memory.applied, g.memory.direction))
        }
    };
    if let Some((applied, dir)) = snapshot {
        let area = CNWCArea::new(area_ptr);
        let phase = unsafe { phase_from_flags(area.dawn_running(), area.dusk_running()) };
        unsafe { apply_frame(&area, &applied, dir, true, phase != DayNightPhase::None) };
    }
}

unsafe extern "C" fn on_set_as_dawn(area: isize) {
    CUTTING.fetch_add(1, Ordering::AcqRel);
    if let Some(orig) = unsafe { read_slot::<AreaSetAsDawnFn>(&SLOT_DAWN) } {
        unsafe { orig(area) };
    }
    CUTTING.fetch_sub(1, Ordering::AcqRel);
    unsafe { hold_area(area) };
}

unsafe extern "C" fn on_set_as_dusk(area: isize) {
    CUTTING.fetch_add(1, Ordering::AcqRel);
    if let Some(orig) = unsafe { read_slot::<AreaSetAsDuskFn>(&SLOT_DUSK) } {
        unsafe { orig(area) };
    }
    CUTTING.fetch_sub(1, Ordering::AcqRel);
    unsafe { hold_area(area) };
}

unsafe extern "C" fn on_set_as_day(area: isize) {
    CUTTING.fetch_add(1, Ordering::AcqRel);
    if let Some(orig) = unsafe { read_slot::<AreaSetAsDayFn>(&SLOT_DAY) } {
        unsafe { orig(area) };
    }
    CUTTING.fetch_sub(1, Ordering::AcqRel);
    unsafe { hold_area(area) };
}

unsafe extern "C" fn on_set_as_night(area: isize) {
    CUTTING.fetch_add(1, Ordering::AcqRel);
    if let Some(orig) = unsafe { read_slot::<AreaSetAsNightFn>(&SLOT_NIGHT) } {
        unsafe { orig(area) };
    }
    CUTTING.fetch_sub(1, Ordering::AcqRel);
    unsafe { hold_area(area) };
}

const REQUIRED_LAYOUTS: [LayoutId; 17] = [
    LayoutId::AreaDawnRunning,
    LayoutId::AreaDuskRunning,
    LayoutId::AreaShadowOpacity,
    LayoutId::AreaSunDirection,
    LayoutId::AreaMoonDirection,
    LayoutId::AreaIsNight,
    LayoutId::AreaNightAmbient,
    LayoutId::AreaNightDiffuse,
    LayoutId::AreaNightFog,
    LayoutId::AreaNightFogAmount,
    LayoutId::AreaDayAmbient,
    LayoutId::AreaDayDiffuse,
    LayoutId::AreaDayFog,
    LayoutId::AreaDayFogAmount,
    LayoutId::ModuleTransitionElapsed,
    LayoutId::ModuleTransitionLength,
    LayoutId::ExoAppInternal,
];

const REQUIRED_SYMS: [SymId; 12] = [
    SymId::AreaUpdateDayNightCycle,
    SymId::AreaLoadArea,
    SymId::AreaSetAsDawn,
    SymId::AreaSetAsDusk,
    SymId::AreaSetAsDay,
    SymId::AreaSetAsNight,
    SymId::AreaSetGlobalLightAmbient,
    SymId::AreaSetGlobalLightDiffuse,
    SymId::AreaSetGlobalLightDirection,
    SymId::AreaSetFog,
    SymId::AppManager,
    SymId::GetModule,
];

pub struct DayNightRustService;

impl RustService for DayNightRustService {
    fn name(&self) -> &'static str {
        "DayNightService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        for &lid in &REQUIRED_LAYOUTS {
            if !ctx.builds.has_offset(lid) {
                return Err("missing required layout offset");
            }
        }
        for &sym in &REQUIRED_SYMS {
            if ctx.symbols.resolve(ctx.builds, sym) <= 0 {
                return Err("missing required engine symbol");
            }
        }
        let shadow = ctx.symbols.resolve(ctx.builds, SymId::ShadowAlpha);
        let proj = ctx.symbols.resolve(ctx.builds, SymId::ProjectionAlpha);
        if shadow <= 0 || proj <= 0 {
            ctx.log.always(
                "DayNight: shadowalpha/projectionalpha did not resolve -- owned day/night stands down, vanilla shaping only",
            );
            return Err("shadowalpha/projectionalpha unresolved");
        }
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        SHADOW_ALPHA_PTR.store(core::ptr::with_exposed_provenance_mut(shadow as usize), Ordering::Release);
        PROJECTION_ALPHA_PTR.store(core::ptr::with_exposed_provenance_mut(proj as usize), Ordering::Release);
        APP_MANAGER_SYM.store(core::ptr::with_exposed_provenance_mut(app_mgr as usize), Ordering::Release);

        unsafe {
            let s_next = ctx.hooks.chain_area_update_day_night_cycle(on_update_day_night_cycle, CHAIN_PRIORITY);
            let s_load = ctx.hooks.chain_area_load_area(on_load_area, CHAIN_PRIORITY);
            let s_dawn = ctx.hooks.chain_area_set_as_dawn(on_set_as_dawn, CHAIN_PRIORITY);
            let s_dusk = ctx.hooks.chain_area_set_as_dusk(on_set_as_dusk, CHAIN_PRIORITY);
            let s_day = ctx.hooks.chain_area_set_as_day(on_set_as_day, CHAIN_PRIORITY);
            let s_night = ctx.hooks.chain_area_set_as_night(on_set_as_night, CHAIN_PRIORITY);
            if s_next.is_null()
                || s_load.is_null()
                || s_dawn.is_null()
                || s_dusk.is_null()
                || s_day.is_null()
                || s_night.is_null()
            {
                ctx.log.always(
                    "DayNight: a chain on the day/night machine was refused -- owned day/night stands down, vanilla shaping only",
                );
                return Err("daynight hook chain refused");
            }
            SLOT_NEXT.store(s_next.cast::<c_void>(), Ordering::Release);
            SLOT_LOAD.store(s_load.cast::<c_void>(), Ordering::Release);
            SLOT_DAWN.store(s_dawn.cast::<c_void>(), Ordering::Release);
            SLOT_DUSK.store(s_dusk.cast::<c_void>(), Ordering::Release);
            SLOT_DAY.store(s_day.cast::<c_void>(), Ordering::Release);
            SLOT_NIGHT.store(s_night.cast::<c_void>(), Ordering::Release);
        }
        ctx.log.info(
            "DayNight: chained UpdateDayNightCycle, LoadArea and the four SetAs*; a server owns dawn/dusk with 'daynight.server=1'",
        );
        Ok(())
    }
}
