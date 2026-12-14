//! Pure-Rust lighting diagnostics service (`managed/Services/LightTrace/LightTraceService.cs`).

use alloc::format;
use alloc::string::String;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use cx_core::services::day_night::DayNightPhase;
use cx_core::services::light_trace::{
    FOG_AMOUNT_MINOR, LightTraceSnapshot, SHADOW_EPS, due_fog, due_scalar, due_triple, fog_kept,
    light_trace_snapshot_new, minor_name,
};

use crate::engine::abi::VectorArg;
use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{
    AreaLoadAreaFn, AreaSetAreaLightColorFn, AreaSetAreaLightDirectionFn, AreaSetAsDawnFn,
    AreaSetAsDayFn, AreaSetAsDuskFn, AreaSetAsNightFn, AreaSetFogAmountFn, AreaSetFogColorsFn,
    AreaSetFogFn, AreaSetGlobalLightAmbientFn, AreaSetGlobalLightDiffuseFn,
    AreaSetGlobalLightDirectionFn, AreaUpdateFn, HandleServerToPlayerAreaFn,
    ModuleSetTimeOfDayStateFn,
};
use crate::engine::engine_gen::views::CNWCArea;
use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::{LazyGlobal, SpinMutex};

const TRACE_PRIORITY: i32 = 1000;
const SAMPLE_FRAME_PHASE: usize = 2; // PostPresent
const SAMPLE_FRAME_PRIORITY: i32 = 90;

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct AlloySample {
    pub has_area_ptr: u8,
    pub has_ambient: u8,
    pub has_diffuse: u8,
    pub has_sun: u8,
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub sun: [f32; 3],
}

pub type ReadAlloyCb = unsafe extern "C" fn(out: *mut AlloySample);

static READ_ALLOY_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ENABLED: AtomicBool = AtomicBool::new(false);
static ARMED: AtomicBool = AtomicBool::new(false);
static ON_GATE: AtomicBool = AtomicBool::new(false);
static IN_FOG_PACKET: AtomicBool = AtomicBool::new(false);
static LINES: AtomicU64 = AtomicU64::new(0);
static WHY: LazyGlobal<SpinMutex<String>> = LazyGlobal::new();
static SNAP: LazyGlobal<SpinMutex<LightTraceSnapshot>> = LazyGlobal::new();
static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SHADOW_ALPHA_PTR: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static SLOT_COLOUR: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_DIRECTION: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_FOG_COLOURS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_FOG_AMOUNT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_FOG_PUSH: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GLOBAL_AMBIENT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GLOBAL_DIFFUSE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_GLOBAL_DIRECTION: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_TIME_OF_DAY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_AS_DAWN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_AS_DUSK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_AS_DAY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_AS_NIGHT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_UPDATE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_LOAD_AREA: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_AREA_MSG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const REQUIRED_CLASSES: [&str; 2] = ["CNWCArea", "CNWCModule"];

const REQUIRED_SYMS: [SymId; 19] = [
    SymId::AppManager,
    SymId::GetModule,
    SymId::AreaSetAreaLightColor,
    SymId::AreaSetAreaLightDirection,
    SymId::AreaSetFogColors,
    SymId::AreaSetFogAmount,
    SymId::AreaSetFog,
    SymId::AreaSetGlobalLightAmbient,
    SymId::AreaSetGlobalLightDiffuse,
    SymId::AreaSetGlobalLightDirection,
    SymId::ModuleSetTimeOfDayState,
    SymId::AreaSetAsDawn,
    SymId::AreaSetAsDusk,
    SymId::AreaSetAsDay,
    SymId::AreaSetAsNight,
    SymId::AreaUpdate,
    SymId::AreaLoadArea,
    SymId::HandleServerToPlayerArea,
    SymId::ShadowAlpha,
];

#[inline]
fn why_lock() -> &'static SpinMutex<String> {
    WHY.get_or_init(|| SpinMutex::new(String::from("not initialised")))
}

#[inline]
fn snap_lock() -> &'static SpinMutex<LightTraceSnapshot> {
    SNAP.get_or_init(|| SpinMutex::new(light_trace_snapshot_new()))
}

#[inline]
fn sync_gate() {
    ON_GATE.store(
        ENABLED.load(Ordering::Acquire) && ARMED.load(Ordering::Acquire),
        Ordering::Release,
    );
}

pub fn configure(enabled: bool, read_alloy: Option<ReadAlloyCb>) {
    ENABLED.store(enabled, Ordering::Release);
    crate::services::store_opt_fn(&READ_ALLOY_CB, read_alloy);
    sync_gate();
}

#[inline]
fn say(line: &str) {
    LINES.fetch_add(1, Ordering::Relaxed);
    crate::runtime::log::global_always(line);
}

pub fn set_enabled(on: bool, log_edge: bool) {
    ENABLED.store(on, Ordering::Release);
    sync_gate();
    snap_lock().lock().reset_on_arm();
    if !ARMED.load(Ordering::Acquire) {
        if log_edge {
            let reason = why_lock().lock().clone();
            crate::runtime::log::global_always(&format!("[lighttrace] unavailable -- {reason}"));
        }
        return;
    }
    if log_edge {
        say(if on {
            "[lighttrace] on -- every area-light change from here"
        } else {
            "[lighttrace] off"
        });
    }
}

pub fn status_snapshot() -> (bool, u64, String) {
    (
        ARMED.load(Ordering::Acquire),
        LINES.load(Ordering::Acquire),
        why_lock().lock().clone(),
    )
}

#[inline]
fn on() -> bool {
    ON_GATE.load(Ordering::Relaxed)
}

#[inline]
fn phase_name(p: DayNightPhase) -> &'static str {
    match p {
        DayNightPhase::Dawn => "dawn",
        DayNightPhase::Dusk => "dusk",
        DayNightPhase::None => "none",
    }
}

#[inline]
fn fmt_slot(slot: u32) -> String {
    match slot {
        0 => String::from("moon-ambient"),
        1 => String::from("moon-diffuse"),
        2 => String::from("sun-ambient"),
        3 => String::from("sun-diffuse"),
        _ => format!("slot{slot}"),
    }
}

#[inline]
fn fmt_dir_slot(slot: u32) -> String {
    match slot {
        0 => String::from("moon"),
        1 => String::from("sun"),
        _ => format!("slot{slot}"),
    }
}

#[inline]
fn fmt_state(state: u8) -> String {
    match state {
        1 => String::from("day"),
        2 => String::from("night"),
        3 => String::from("dawn"),
        4 => String::from("dusk"),
        _ => format!("state{state}"),
    }
}

#[inline]
fn fmt_v3(v: [f32; 3]) -> String {
    format!("({:.3},{:.3},{:.3})", v[0], v[1], v[2])
}

#[inline]
fn fmt_fog(v: [f32; 3]) -> String {
    if fog_kept(v[0], v[1], v[2]) {
        String::from("keep")
    } else {
        fmt_v3(v)
    }
}

#[inline]
fn area_phase(a: CNWCArea) -> DayNightPhase {
    if unsafe { a.dawn_running() != 0 } {
        DayNightPhase::Dawn
    } else if unsafe { a.dusk_running() != 0 } {
        DayNightPhase::Dusk
    } else {
        DayNightPhase::None
    }
}

unsafe extern "C" fn on_area_light_color(area: isize, slot: u32, colour: VectorArg, fade: f32) {
    if on() {
        let v = unsafe { colour.value() };
        let id = unsafe { CNWCArea::new(area).id() };
        say(&format!(
            "[lighttrace] packet colour slot={} rgb={} fade={:.2}s area=0x{id:08x}",
            fmt_slot(slot),
            fmt_v3([v.x, v.y, v.z]),
            fade
        ));
    }
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetAreaLightColorFn>(&SLOT_COLOUR) } {
        unsafe { next(area, slot, colour, fade) };
    }
}

unsafe extern "C" fn on_area_light_direction(area: isize, which: u32, dir: VectorArg, fade: f32) {
    if on() {
        let v = unsafe { dir.value() };
        let id = unsafe { CNWCArea::new(area).id() };
        say(&format!(
            "[lighttrace] packet direction slot={} dir={} fade={:.2}s area=0x{id:08x}",
            fmt_dir_slot(which),
            fmt_v3([v.x, v.y, v.z]),
            fade
        ));
    }
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetAreaLightDirectionFn>(&SLOT_DIRECTION) } {
        unsafe { next(area, which, dir, fade) };
    }
}

unsafe extern "C" fn on_fog_colors(area: isize, sun: VectorArg, moon: VectorArg, fade: f32) {
    if on() {
        let sv = unsafe { sun.value() };
        let mv = unsafe { moon.value() };
        let id = unsafe { CNWCArea::new(area).id() };
        say(&format!(
            "[lighttrace] packet fog-colour sun={} moon={} fade={:.2}s area=0x{id:08x}",
            fmt_fog([sv.x, sv.y, sv.z]),
            fmt_fog([mv.x, mv.y, mv.z]),
            fade
        ));
    }
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetFogColorsFn>(&SLOT_FOG_COLOURS) } {
        unsafe { next(area, sun, moon, fade) };
    }
}

unsafe extern "C" fn on_fog_amount(area: isize, amount: i32) -> i32 {
    if on() {
        {
            let mut g = snap_lock().lock();
            g.fog = amount as f32;
            g.fog_seen = true;
        }
        if IN_FOG_PACKET.load(Ordering::Acquire) {
            let a = CNWCArea::new(area);
            let sun = unsafe { a.day_fog_amount() };
            let moon = unsafe { a.night_fog_amount() };
            let id = unsafe { a.id() };
            say(&format!(
                "[lighttrace] packet fog-amount sun={sun} moon={moon} area=0x{id:08x}"
            ));
        }
    }
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetFogAmountFn>(&SLOT_FOG_AMOUNT) } {
        unsafe { next(area, amount) }
    } else {
        0
    }
}

unsafe extern "C" fn on_fog_push(area: isize, amount: i32, colour: VectorArg) -> i32 {
    if on() {
        let v = unsafe { colour.value() };
        let mut g = snap_lock().lock();
        g.fog = amount as f32;
        g.fog_rgb = [v.x, v.y, v.z];
        g.fog_seen = true;
    }
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetFogFn>(&SLOT_FOG_PUSH) } {
        unsafe { next(area, amount, colour) }
    } else {
        0
    }
}

unsafe extern "C" fn on_global_ambient(area: isize, apply: i32, colour: VectorArg) -> i32 {
    if on() {
        let v = unsafe { colour.value() };
        let mut g = snap_lock().lock();
        g.applied_amb = [v.x, v.y, v.z];
        g.applied_seen = true;
    }
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetGlobalLightAmbientFn>(&SLOT_GLOBAL_AMBIENT) } {
        unsafe { next(area, apply, colour) }
    } else {
        0
    }
}

unsafe extern "C" fn on_global_diffuse(area: isize, apply: i32, colour: VectorArg) -> i32 {
    if on() {
        let rgb = if apply == 0 {
            [0.0; 3]
        } else {
            let v = unsafe { colour.value() };
            [v.x, v.y, v.z]
        };
        let mut g = snap_lock().lock();
        g.applied_dif = rgb;
        g.applied_seen = true;
    }
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetGlobalLightDiffuseFn>(&SLOT_GLOBAL_DIFFUSE) } {
        unsafe { next(area, apply, colour) }
    } else {
        0
    }
}

unsafe extern "C" fn on_global_direction(area: isize, dir: VectorArg, coarse: u8) -> i32 {
    if on() {
        let v = unsafe { dir.value() };
        let mut g = snap_lock().lock();
        g.applied_dir = [v.x, v.y, v.z];
        g.applied_seen = true;
    }
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetGlobalLightDirectionFn>(&SLOT_GLOBAL_DIRECTION) } {
        unsafe { next(area, dir, coarse) }
    } else {
        0
    }
}

unsafe extern "C" fn on_time_of_day_state(module: isize, state: u8, elapsed_ms: u32, force: i32) {
    if on() {
        say(&format!(
            "[lighttrace] time-of-day state={state} {} elapsed={elapsed_ms}ms force={force}",
            fmt_state(state)
        ));
    }
    if let Some(next) = unsafe { crate::services::read_slot::<ModuleSetTimeOfDayStateFn>(&SLOT_TIME_OF_DAY) } {
        unsafe { next(module, state, elapsed_ms, force) };
    }
}

fn log_set_as(which: &str, area: isize) {
    if !on() {
        return;
    }
    let a = CNWCArea::new(area);
    let id = unsafe { a.id() };
    let cycle = unsafe { a.uses_day_night_cycle() };
    let night = unsafe { a.is_night() };
    say(&format!(
        "[lighttrace] set-as {which} area=0x{id:08x} cycle={cycle} night={night}"
    ));
}

unsafe extern "C" fn on_as_dawn(area: isize) {
    log_set_as("dawn", area);
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetAsDawnFn>(&SLOT_AS_DAWN) } {
        unsafe { next(area) };
    }
}

unsafe extern "C" fn on_as_dusk(area: isize) {
    log_set_as("dusk", area);
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetAsDuskFn>(&SLOT_AS_DUSK) } {
        unsafe { next(area) };
    }
}

unsafe extern "C" fn on_as_day(area: isize) {
    log_set_as("day", area);
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetAsDayFn>(&SLOT_AS_DAY) } {
        unsafe { next(area) };
    }
}

unsafe extern "C" fn on_as_night(area: isize) {
    log_set_as("night", area);
    if let Some(next) = unsafe { crate::services::read_slot::<AreaSetAsNightFn>(&SLOT_AS_NIGHT) } {
        unsafe { next(area) };
    }
}

unsafe extern "C" fn on_load_area(area: isize, camera: isize, loadscreen: isize) -> i32 {
    let r = if let Some(next) = unsafe { crate::services::read_slot::<AreaLoadAreaFn>(&SLOT_LOAD_AREA) } {
        unsafe { next(area, camera, loadscreen) }
    } else {
        0
    };
    if on() {
        let a = CNWCArea::new(area);
        let id = unsafe { a.id() };
        let cycle = unsafe { a.uses_day_night_cycle() };
        let night = unsafe { a.is_night() };
        say(&format!(
            "[lighttrace] area-loaded area=0x{id:08x} cycle={cycle} night={night}"
        ));
    }
    r
}

unsafe extern "C" fn on_area_message(msg: isize, minor: u8) -> i32 {
    let active = on();
    if active && let Some(name) = minor_name(minor) {
        say(&format!("[lighttrace] packet minor=0x{minor:02x} {name}"));
    }
    if !active || minor != FOG_AMOUNT_MINOR {
        return if let Some(next) = unsafe { crate::services::read_slot::<HandleServerToPlayerAreaFn>(&SLOT_AREA_MSG) } {
            unsafe { next(msg, minor) }
        } else {
            0
        };
    }
    IN_FOG_PACKET.store(true, Ordering::Release);
    let r = if let Some(next) = unsafe { crate::services::read_slot::<HandleServerToPlayerAreaFn>(&SLOT_AREA_MSG) } {
        unsafe { next(msg, minor) }
    } else {
        0
    };
    IN_FOG_PACKET.store(false, Ordering::Release);
    r
}

unsafe extern "C" fn on_area_update(area: isize, dt: f32) {
    if let Some(next) = unsafe { crate::services::read_slot::<AreaUpdateFn>(&SLOT_UPDATE) } {
        unsafe { next(area, dt) };
    }
    if !on() {
        return;
    }

    let a = CNWCArea::new(area);
    let running = area_phase(a);
    let now = crate::platform::clock::monotonic_ms() as i64;
    let m = unsafe { crate::services::live_module(&APP_MANAGER_SYM) };
    let mod_len = if m.is_null() { 0.0 } else { unsafe { m.transition_length() } };
    let mod_t = if m.is_null() || mod_len <= 0.0 {
        if m.is_null() { 0.0 } else { 1.0 }
    } else {
        unsafe { m.transition_elapsed() / mod_len }
    };
    let flashing_now = unsafe { a.lightning_flash() > 0.0 };
    let sa_ptr = SHADOW_ALPHA_PTR.load(Ordering::Acquire).cast::<f32>();
    let alpha = if sa_ptr.is_null() { 0.0 } else { unsafe { *sa_ptr } };
    let opacity = unsafe { a.shadow_opacity() };

    let mut trans_line: Option<String> = None;
    let mut flash_line: Option<&'static str> = None;
    let mut shadow_line: Option<String> = None;
    {
        let mut g = snap_lock().lock();
        if running != g.transition {
            trans_line = Some(if running != DayNightPhase::None {
                format!(
                    "[lighttrace] transition {} start len={:.1}s",
                    phase_name(running),
                    mod_len
                )
            } else {
                let elapsed_s = (now - g.transition_at) as f32 / 1000.0;
                format!(
                    "[lighttrace] transition {} end after={:.1}s",
                    phase_name(g.transition),
                    elapsed_s
                )
            });
            g.transition = running;
            g.transition_at = now;
        }
        if flashing_now != g.flashing {
            g.flashing = flashing_now;
            flash_line = Some(if flashing_now {
                "[lighttrace] lightning flash -- shadows dimmed"
            } else {
                "[lighttrace] lightning done -- shadows restored"
            });
        }
        if due_scalar(now, g.shadow_at, g.shadow_sent, alpha, SHADOW_EPS) {
            g.shadow_sent = alpha;
            g.shadow_at = now;
            let cause = if flashing_now {
                String::from("lightning flash")
            } else if running != DayNightPhase::None {
                format!("transition {} t={mod_t:.2}", phase_name(running))
            } else {
                String::from("steady")
            };
            shadow_line = Some(format!(
                "[lighttrace] shadowalpha={alpha:.3} opacity={opacity} {cause}"
            ));
        }
    }

    if let Some(l) = trans_line {
        say(&l);
    }
    if let Some(l) = flash_line {
        say(l);
    }
    if let Some(l) = shadow_line {
        say(&l);
    }
}

unsafe extern "C" fn on_sample_frame(_ctx: usize) {
    if !on() {
        return;
    }
    let now = crate::platform::clock::monotonic_ms() as i64;
    let mut applied_line: Option<String> = None;
    let mut fog_line: Option<String> = None;
    {
        let mut g = snap_lock().lock();
        if g.applied_seen
            && due_triple(
                now,
                g.applied_at,
                g.sent_amb,
                g.sent_dif,
                g.sent_dir,
                g.applied_amb,
                g.applied_dif,
                g.applied_dir,
            )
        {
            g.sent_amb = g.applied_amb;
            g.sent_dif = g.applied_dif;
            g.sent_dir = g.applied_dir;
            g.applied_at = now;
            applied_line = Some(format!(
                "[lighttrace] applied amb={} dif={} dir={}",
                fmt_v3(g.sent_amb),
                fmt_v3(g.sent_dif),
                fmt_v3(g.sent_dir)
            ));
        }
        if g.fog_seen && due_fog(now, g.fog_at, g.fog_sent, g.fog, g.fog_rgb_sent, g.fog_rgb) {
            g.fog_sent = g.fog;
            g.fog_rgb_sent = g.fog_rgb;
            g.fog_at = now;
            fog_line = Some(format!(
                "[lighttrace] applied fog n={:.1} rgb={}",
                g.fog_sent,
                fmt_v3(g.fog_rgb_sent)
            ));
        }
    }
    if let Some(l) = applied_line {
        say(&l);
    }
    if let Some(l) = fog_line {
        say(&l);
    }

    let Some(read_alloy) = (unsafe { crate::services::read_trampoline::<ReadAlloyCb>(&READ_ALLOY_CB) }) else {
        return;
    };
    let mut sample = AlloySample::default();
    unsafe { read_alloy(&mut sample) };
    if sample.has_area_ptr == 0 {
        return;
    }
    let amb = if sample.has_ambient != 0 { sample.ambient } else { [0.0; 3] };
    let dif = if sample.has_diffuse != 0 { sample.diffuse } else { [0.0; 3] };
    let sun = if sample.has_sun != 0 { sample.sun } else { [0.0; 3] };

    let mut alloy_line: Option<String> = None;
    {
        let mut g = snap_lock().lock();
        if due_triple(now, g.alloy_at, g.alloy_amb, g.alloy_dif, g.alloy_dir, amb, dif, sun) {
            g.alloy_amb = amb;
            g.alloy_dif = dif;
            g.alloy_dir = sun;
            g.alloy_at = now;
            alloy_line = Some(format!(
                "[lighttrace] alloy linear amb={} dif={} sun={}",
                fmt_v3(amb),
                fmt_v3(dif),
                fmt_v3(sun)
            ));
        }
    }
    if let Some(l) = alloy_line {
        say(&l);
    }
}

fn refuse(ctx: &mut HostContext<'_>, what: &str) {
    ARMED.store(false, Ordering::Release);
    sync_gate();
    let msg = format!("{what} did not resolve on this client build");
    *why_lock().lock() = msg.clone();
    ctx.log.always(&format!("LightTrace: standing down -- {msg}"));
}

pub struct LightTraceRustService;

impl RustService for LightTraceRustService {
    fn name(&self) -> &'static str {
        "LightTrace"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let _ = ctx.frames.register_native(
            SAMPLE_FRAME_PHASE,
            SAMPLE_FRAME_PRIORITY,
            on_sample_frame,
            0,
            "LightTrace.sample",
        );

        if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
            refuse(ctx, "engine offsets");
            return Err("missing LightTrace layout offset");
        }
        for &sym in &REQUIRED_SYMS {
            if ctx.symbols.resolve(ctx.builds, sym) <= 0 {
                refuse(ctx, "engine symbols");
                return Err("missing LightTrace engine symbol");
            }
        }
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        let shadow_alpha = ctx.symbols.resolve(ctx.builds, SymId::ShadowAlpha);
        APP_MANAGER_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );
        SHADOW_ALPHA_PTR.store(
            core::ptr::with_exposed_provenance_mut(shadow_alpha as usize),
            Ordering::Release,
        );

        let slots: [(&AtomicPtr<c_void>, *mut c_void); 16] = unsafe {
            [
                (&SLOT_COLOUR, ctx.hooks.chain_area_set_area_light_color(on_area_light_color, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_DIRECTION, ctx.hooks.chain_area_set_area_light_direction(on_area_light_direction, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_FOG_COLOURS, ctx.hooks.chain_area_set_fog_colors(on_fog_colors, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_FOG_AMOUNT, ctx.hooks.chain_area_set_fog_amount(on_fog_amount, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_FOG_PUSH, ctx.hooks.chain_area_set_fog(on_fog_push, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_GLOBAL_AMBIENT, ctx.hooks.chain_area_set_global_light_ambient(on_global_ambient, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_GLOBAL_DIFFUSE, ctx.hooks.chain_area_set_global_light_diffuse(on_global_diffuse, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_GLOBAL_DIRECTION, ctx.hooks.chain_area_set_global_light_direction(on_global_direction, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_TIME_OF_DAY, ctx.hooks.chain_module_set_time_of_day_state(on_time_of_day_state, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_AS_DAWN, ctx.hooks.chain_area_set_as_dawn(on_as_dawn, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_AS_DUSK, ctx.hooks.chain_area_set_as_dusk(on_as_dusk, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_AS_DAY, ctx.hooks.chain_area_set_as_day(on_as_day, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_AS_NIGHT, ctx.hooks.chain_area_set_as_night(on_as_night, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_UPDATE, ctx.hooks.chain_area_update(on_area_update, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_LOAD_AREA, ctx.hooks.chain_area_load_area(on_load_area, TRACE_PRIORITY).cast::<c_void>()),
                (&SLOT_AREA_MSG, ctx.hooks.chain_handle_server_to_player_area(on_area_message, TRACE_PRIORITY).cast::<c_void>()),
            ]
        };

        for &(cell, ptr) in &slots {
            if ptr.is_null() {
                refuse(ctx, "a chain on the day/night machine");
                return Err("LightTrace hook chain refused");
            }
            cell.store(ptr.cast(), Ordering::Release);
        }

        ARMED.store(true, Ordering::Release);
        why_lock().lock().clear();
        sync_gate();
        ctx.log.info("LightTrace: chained the day/night machine's 16 leaves");
        Ok(())
    }
}
