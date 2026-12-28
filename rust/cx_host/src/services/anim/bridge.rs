//! Hooks and runtime bridges for `Diagonal`, `Footfall`, and `UpperBody`
//! (`managed/Services/Anim/Diagonal.cs`, `Footfall.cs`, `UpperBody.cs`).

use alloc::format;
use alloc::string::String;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::alloy::sims::spill::wounds::Swing;
use cx_core::anim::upper::{MELEE_AIM, MAX_AIM, RESULT_CRIT, diagonal_straight, upper_is_attack, upper_magnitude};
use cx_core::camera::solve::{OBJECT_INVALID, TYPE_CREATURE, sqrt_f32};
use cx_core::anim::legs::{
    GAIT_CLIENT_PATH, GAIT_DRIVING, GAIT_NONE, GAIT_SERVER_PATH, GAIT_SIDESTEP_RATE, LegCounters,
    gait_rate_kind, skating_speed,
};
use cx_core::anim::pose_math::{
    atan2_f32, clamp_f32, max_f32, quat_wxyz_to_xyzw, quat_xyzw_to_wxyz, v3_sub,
};

use crate::engine::abi::{Quat, Vec3, VectorArg};
use crate::engine::engine_gen::views::{
    CGameObject, CNWCAnimBase, CNWCCombatAttackData, CNWCCreature, CNWCObject, Gob, Part,
};
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::alloy::spills;
use crate::services::{read_slot, read_trampoline, store_opt_fn};
use crate::services::camera::service as camera;
use crate::services::camera::scene_ray;
use crate::platform::sync::SpinMutex;

const ATTACK_RANGED: i32 = 0xc8;
/// `CNWCCombatAttackData`'s hand: the weapon in the right one, the one in the left, and the right one's extra attacks. The
/// others are a creature's own weapons and bare fists.
const HAND_MAIN: u8 = 1;
const HAND_OFF: u8 = 2;
const HAND_EXTRA: u8 = 6;

static K_ENABLED: KnobRef = KnobRef::new(b"anim.enabled");
static K_HIT: KnobRef = KnobRef::new(b"anim.hitreact");

pub type SwapsQueryCb = unsafe extern "C" fn(gob: isize) -> u8;
pub type WeatherFootstepCb = unsafe extern "C" fn(creature: isize) -> u8;
pub type UpperHitKickCb = unsafe extern "C" fn(creature: isize, push_x: f32, push_y: f32, mag: f32);
pub type GobOfCb = unsafe extern "C" fn(creature: isize) -> isize;

static DIAG_NAME_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DIAG_SWAPPED: AtomicI32 = AtomicI32::new(0);
static SWAPS_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static FOOT_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static FOOT_OURS: AtomicBool = AtomicBool::new(false);
static FOOT_STEPS: AtomicI32 = AtomicI32::new(0);
static WEATHER_FOOTSTEP_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static HIT_NEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HIT_COUNT: AtomicI32 = AtomicI32::new(0);
static LOOKED_COUNT: AtomicI32 = AtomicI32::new(0);
static AIMED_COUNT: AtomicI32 = AtomicI32::new(0);
static AIM_READY: AtomicBool = AtomicBool::new(false);
static UPPER_HIT_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GOB_OF_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

pub fn set_callbacks(
    swaps_cb: Option<SwapsQueryCb>,
    weather_footstep_cb: Option<WeatherFootstepCb>,
    upper_hit_cb: Option<UpperHitKickCb>,
    gob_of_cb: Option<GobOfCb>,
) {
    if swaps_cb.is_some() {
        store_opt_fn(&SWAPS_CB, swaps_cb);
    }
    if weather_footstep_cb.is_some() {
        store_opt_fn(&WEATHER_FOOTSTEP_CB, weather_footstep_cb);
    }
    if upper_hit_cb.is_some() {
        store_opt_fn(&UPPER_HIT_CB, upper_hit_cb);
    }
    if gob_of_cb.is_some() {
        store_opt_fn(&GOB_OF_CB, gob_of_cb);
    }
}

#[inline]
pub fn diagonal_hooked() -> bool {
    !DIAG_NAME_ORIG.load(Ordering::Acquire).is_null()
}

#[inline]
pub fn diagonal_swapped_count() -> i32 {
    DIAG_SWAPPED.load(Ordering::Relaxed)
}

#[inline]
pub fn set_diagonal_swapped(v: i32) {
    DIAG_SWAPPED.store(v, Ordering::Relaxed);
}

#[inline]
pub fn footfall_armed() -> bool {
    !FOOT_ORIG.load(Ordering::Acquire).is_null()
}

#[inline]
pub fn footfall_steps() -> i32 {
    FOOT_STEPS.load(Ordering::Relaxed)
}

#[inline]
pub fn set_footfall_steps(v: i32) {
    FOOT_STEPS.store(v, Ordering::Relaxed);
}

#[inline]
pub fn aim_ready() -> bool {
    AIM_READY.load(Ordering::Acquire)
}

#[inline]
pub fn looked_count() -> i32 {
    LOOKED_COUNT.load(Ordering::Relaxed)
}

#[inline]
pub fn set_looked_count(v: i32) {
    LOOKED_COUNT.store(v, Ordering::Relaxed);
}

#[inline]
pub fn add_looked() {
    LOOKED_COUNT.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn aimed_count() -> i32 {
    AIMED_COUNT.load(Ordering::Relaxed)
}

#[inline]
pub fn set_aimed_count(v: i32) {
    AIMED_COUNT.store(v, Ordering::Relaxed);
}

#[inline]
pub fn add_aimed() {
    AIMED_COUNT.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn hits_count() -> i32 {
    HIT_COUNT.load(Ordering::Relaxed)
}

#[inline]
pub fn set_hits_count(v: i32) {
    HIT_COUNT.store(v, Ordering::Relaxed);
}

unsafe extern "C" fn on_anim_get_name(a: isize, b: isize, anim: u32) -> isize {
    let Some(orig) = (unsafe {
        read_trampoline::<unsafe extern "C" fn(isize, isize, u32) -> isize>(&DIAG_NAME_ORIG)
    }) else {
        return 0;
    };
    let id = anim as u16;
    let to = diagonal_straight(id);
    if to != id {
        let this_ptr = if cfg!(target_os = "windows") { a } else { b };
        if this_ptr != 0 {
            let gob = unsafe { CNWCAnimBase::new(this_ptr).gob().ptr };
            let swapped = if crate::services::anim::pose::armed() {
                crate::services::anim::pose::swaps(gob)
            } else if let Some(cb) = unsafe { read_trampoline::<SwapsQueryCb>(&SWAPS_CB) } {
                unsafe { cb(gob) != 0 }
            } else {
                false
            };
            if swapped {
                DIAG_SWAPPED.fetch_add(1, Ordering::Relaxed);
                return unsafe { orig(a, b, to as u32) };
            }
        }
    }
    unsafe { orig(a, b, anim) }
}

pub fn install_diagonal(ctx: &mut HostContext<'_>) -> bool {
    if !crate::services::require_syms(ctx, &[SymId::AnimGetName], "Diagonal") {
        return false;
    }
    let orig = ctx
        .hooks
        .install_sym(SymId::AnimGetName, on_anim_get_name as *const () as usize as isize);
    if !crate::services::store_trampoline(&DIAG_NAME_ORIG, orig) {
        ctx.log
            .info("Diagonal: GetAnimationName did not hook -- diagonals keep the engine's animations");
        return false;
    }
    true
}

unsafe extern "C" fn on_play_footstep(creature: isize) {
    let Some(orig) = (unsafe { read_trampoline::<fns::PlayFootstepFn>(&FOOT_ORIG) }) else {
        return;
    };
    let handled_weather = if FOOT_OURS.load(Ordering::Relaxed) {
        false
    } else if let Some(cb) = unsafe { read_trampoline::<WeatherFootstepCb>(&WEATHER_FOOTSTEP_CB) } {
        unsafe { cb(creature) != 0 }
    } else {
        false
    };
    if !handled_weather {
        unsafe { orig(creature) };
    }
}

pub fn install_footfall(ctx: &mut HostContext<'_>) -> bool {
    if !crate::services::require_syms(ctx, &[SymId::PlayFootstep], "Footfall") {
        return false;
    }
    let Some(orig) = (unsafe { ctx.hooks.install_play_footstep(on_play_footstep) }) else {
        ctx.log
            .info("Footfall: PlayFootstep did not hook -- footsteps stay on the animation's events");
        return false;
    };
    FOOT_ORIG.store(orig as *mut c_void, Ordering::Release);
    true
}

/// Trigger `Weather.Footstep` or fallback `_orig(creature)` when a footstep is due.
pub fn play_footstep_for(creature: isize) -> bool {
    if creature == 0 || !footfall_armed() {
        return false;
    }
    if crate::engine::builds::global().has_offset(crate::engine::engine_gen::LayoutId::ObjFadeAlpha) {
        let shown = unsafe { CNWCObject::new(creature).fade_alpha() > 0.0 };
        if !shown {
            return false;
        }
    }
    FOOT_OURS.store(true, Ordering::Relaxed);
    let handled = if let Some(cb) = unsafe { read_trampoline::<WeatherFootstepCb>(&WEATHER_FOOTSTEP_CB) } {
        unsafe { cb(creature) != 0 }
    } else {
        false
    };
    if !handled {
        if let Some(orig) = unsafe { read_trampoline::<fns::PlayFootstepFn>(&FOOT_ORIG) } {
            unsafe { orig(creature) };
        }
    }
    FOOT_OURS.store(false, Ordering::Relaxed);
    FOOT_STEPS.fetch_add(1, Ordering::Relaxed);
    true
}

unsafe extern "C" fn on_spawn_hit_visuals(
    creature: isize,
    flag: u8,
    ad: isize,
    vec: VectorArg,
    text: isize,
) {
    // Win64: read before invoking orig, which owns the caller-made stack copy.
    let v = unsafe { vec.value() };
    // the blood that comes up meanwhile is this swing's; the record of a projectile names nobody
    let swing = (flag == 1 && ad != 0).then(|| CNWCCombatAttackData::new(ad)).and_then(|a| unsafe {
        let off = a.hand() == HAND_OFF;
        (a.attacker() != OBJECT_INVALID && (off || matches!(a.hand(), HAND_MAIN | HAND_EXTRA)))
            .then(|| Swing { who: a.attacker(), off })
    });
    if swing.is_some() {
        spills::swing(swing);
    }
    if let Some(next) = unsafe { read_slot::<fns::SpawnHitVisualsFn>(&HIT_NEXT) } {
        unsafe { next(creature, flag, ad, vec, text) };
    }
    if swing.is_some() {
        spills::swing(None);
    }
    let hit_pct = if K_ENABLED.bool_or(false) {
        K_HIT.f32_or(0.0)
    } else {
        0.0
    };
    if flag != 1 || ad == 0 || creature == 0 || !(hit_pct > 0.0) {
        return;
    }
    let atk = CNWCCombatAttackData::new(ad);
    let ranged = unsafe { atk.attacker() == OBJECT_INVALID };
    let px = if ranged { v.x } else { -v.x };
    let py = if ranged { v.y } else { -v.y };
    let len_sq = px * px + py * py;
    if len_sq < 1e-8 {
        return;
    }
    let inv = 1.0 / sqrt_f32(len_sq);
    let mag = upper_magnitude(unsafe { atk.damage() as i32 }, unsafe { atk.result() == RESULT_CRIT })
        * (hit_pct / 100.0);
    if crate::services::anim::pose::armed() {
        if crate::services::anim::pose::kick_creature(creature, [px * inv, py * inv, 0.0], mag) {
            HIT_COUNT.fetch_add(1, Ordering::Relaxed);
        }
    } else if let Some(cb) = unsafe { read_trampoline::<UpperHitKickCb>(&UPPER_HIT_CB) } {
        if gob_of_vanilla(creature) != 0 {
            unsafe { cb(creature, px * inv, py * inv, mag) };
            HIT_COUNT.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub fn install_upper_body(ctx: &mut HostContext<'_>) -> bool {
    if ctx
        .builds
        .require_classes(&["CNWCObject", "CNWCCreature", "CGameObject"])
        && crate::services::require_syms(ctx, &[SymId::GetGameObject, SymId::AppManager], "Pose.aim")
        && fns::get_game_object().is_some()
    {
        AIM_READY.store(true, Ordering::Release);
    }
    if !ctx
        .builds
        .require_classes(&["CNWCCombatAttackData", "CNWCCreature"])
        || !crate::services::require_syms(ctx, &[SymId::SpawnHitVisuals], "Pose.hit")
    {
        return false;
    }
    let next = unsafe { ctx.hooks.chain_spawn_hit_visuals(on_spawn_hit_visuals, 50) };
    HIT_NEXT.store(next.cast::<c_void>(), Ordering::Release);
    if next.is_null() {
        ctx.log
            .info("Pose: hit reactions standing down (SpawnHitVisuals chain refused)");
        false
    } else {
        ctx.log
            .info("Pose: chained CNWCCreature::SpawnHitVisuals (hit reactions)");
        true
    }
}

/// Resolve lock-target aim pitch for attacking `creature` in vanilla engine mode (or `None`).
pub fn upper_aim_pitch_vanilla(
    creature: isize,
    root_w: [f32; 3],
    hip: f32,
    scale: f32,
) -> Option<f32> {
    if !aim_ready() || creature == 0 {
        return None;
    }
    let anim = unsafe { CNWCObject::new(creature).animation() as i32 };
    if !upper_is_attack(anim) {
        return None;
    }
    let id = unsafe { CNWCCreature::new(creature).lock_target() };
    if id == OBJECT_INVALID {
        return None;
    }
    let app = camera::app();
    if app == 0 {
        return None;
    }
    let get_go = fns::get_game_object()?;
    let go = unsafe { get_go(app, id) };
    if go == 0 {
        return None;
    }
    let obj = unsafe { CGameObject::new(go).as_nwc_object().ptr };
    if obj == 0 || obj == creature {
        return None;
    }
    let mut at = None;
    if unsafe { CNWCObject::new(obj).r#type() == TYPE_CREATURE } {
        let g = if let Some(cb) = unsafe { read_trampoline::<GobOfCb>(&GOB_OF_CB) } {
            unsafe { cb(obj) }
        } else {
            gob_of_vanilla(obj)
        };
        let root = if g != 0 {
            unsafe { Gob::new(g).part_tree().ptr }
        } else {
            0
        };
        if root != 0 {
            if let Some((pos, _)) = part_world_vanilla(root) {
                at = Some(pos);
            }
        }
    }
    let target = at.unwrap_or_else(|| {
        let p = unsafe { CNWCObject::new(obj).position() };
        [p.x, p.y, p.z + hip]
    });
    let d = v3_sub(target, root_w);
    let flat = sqrt_f32(d[0] * d[0] + d[1] * d[1]);
    let raw = clamp_f32(atan2_f32(d[2], max_f32(flat, 0.3 * scale)), -MAX_AIM, MAX_AIM);
    let mul = if anim == ATTACK_RANGED { 1.0 } else { MELEE_AIM };
    AIMED_COUNT.fetch_add(1, Ordering::Relaxed);
    Some(raw * mul)
}

/// The creature the game knows by `id`.
pub fn creature_of(id: u32) -> Option<isize> {
    if !aim_ready() || id == OBJECT_INVALID {
        return None;
    }
    let app = camera::app();
    if app == 0 {
        return None;
    }
    let get_go = fns::get_game_object()?;
    // SAFETY: the game's own lookup, which answers null for an id it does not have.
    unsafe {
        let go = get_go(app, id);
        let obj = if go == 0 { 0 } else { CGameObject::new(go).as_nwc_object().ptr };
        (obj != 0 && CNWCObject::new(obj).r#type() == TYPE_CREATURE).then_some(obj)
    }
}

#[inline]
pub fn gob_of_vanilla(creature: isize) -> isize {
    if creature == 0 {
        return 0;
    }
    let vtbl = unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(creature as usize)) };
    if vtbl == 0 {
        return 0;
    }
    unsafe { CNWCCreature::new(creature).get_model(0xff, 1) }
}

#[inline]
pub fn part_world_vanilla(part: isize) -> Option<([f32; 3], [f32; 4])> {
    if part == 0 {
        return None;
    }
    let get_world = fns::part_get_world()?;
    let mut p = Vec3::default();
    let mut q = [0.0f32; 4];
    unsafe { get_world(part, &mut p, q.as_mut_ptr()) };
    Some(([p.x, p.y, p.z], quat_wxyz_to_xyzw(q)))
}

#[inline]
pub fn part_set_local_vanilla(part: isize, xyzw: [f32; 4]) {
    if part == 0 {
        return;
    }
    let n = cx_core::anim::pose_math::q_norm(xyzw);
    let wxyz = quat_xyzw_to_wxyz(n);
    unsafe {
        Part::new(part).set_rot(Quat {
            w: wxyz[0],
            x: wxyz[1],
            y: wxyz[2],
            z: wxyz[3],
        });
    }
}

// ---- Phase 13 Slice 4B period counters & engine helpers ----

const GAIT_MILLI: f32 = 1.0 / 1000.0;
const POINT_SIZE: isize = 12;
const MAX_POINTS: i32 = 256;
const FP_MAX_CASTS: usize = 3;
const RAY_NUDGE: f32 = 0.001;

static MASS_LOADED: AtomicI32 = AtomicI32::new(0);
static FOLLOW_TRAILED: AtomicI32 = AtomicI32::new(0);
static SETTLE_STEPS: AtomicI32 = AtomicI32::new(0);
static FP_RAYS: AtomicI32 = AtomicI32::new(0);
static FP_TILE: AtomicI32 = AtomicI32::new(0);
static FP_PLACEABLE: AtomicI32 = AtomicI32::new(0);
static FP_STAIRS: AtomicI32 = AtomicI32::new(0);
static STRIDE_STRIDED: AtomicI32 = AtomicI32::new(0);
static STRIDE_SYNCED: AtomicI32 = AtomicI32::new(0);
static STRIDE_UNLOCKED: AtomicI32 = AtomicI32::new(0);

struct StrideWarpStats {
    warped: i32,
    planted: i32,
    released: i32,
    matched: i32,
    started: i32,
    leftover: f32,
    max_drop: f32,
}

impl StrideWarpStats {
    const fn new() -> Self {
        Self {
            warped: 0,
            planted: 0,
            released: 0,
            matched: 0,
            started: 0,
            leftover: 0.0,
            max_drop: 0.0,
        }
    }
}

static STRIDE_WARP_STATS: SpinMutex<StrideWarpStats> = SpinMutex::new(StrideWarpStats::new());

pub fn merge_leg_counters(c: &LegCounters) {
    if c.settle_steps != 0 {
        SETTLE_STEPS.fetch_add(c.settle_steps, Ordering::Relaxed);
    }
    if c.stairs != 0 {
        FP_STAIRS.fetch_add(c.stairs, Ordering::Relaxed);
    }
    if c.mass_loaded != 0 {
        MASS_LOADED.fetch_add(c.mass_loaded, Ordering::Relaxed);
    }
    if c.warped != 0 || c.planted != 0 || c.released != 0 || c.leftover > 0.0 || c.max_drop > 0.0 {
        let mut s = STRIDE_WARP_STATS.lock();
        s.warped += c.warped;
        s.planted += c.planted;
        s.released += c.released;
        if c.leftover > s.leftover {
            s.leftover = c.leftover;
        }
        if c.max_drop > s.max_drop {
            s.max_drop = c.max_drop;
        }
    }
}

#[inline]
pub fn mass_loaded() -> i32 {
    MASS_LOADED.load(Ordering::Relaxed)
}

#[inline]
pub fn set_mass_loaded(v: i32) {
    MASS_LOADED.store(v, Ordering::Relaxed);
}

#[inline]
pub fn follow_trailed() -> i32 {
    FOLLOW_TRAILED.load(Ordering::Relaxed)
}

#[inline]
pub fn set_follow_trailed(v: i32) {
    FOLLOW_TRAILED.store(v, Ordering::Relaxed);
}

#[inline]
pub fn add_follow_trailed() {
    FOLLOW_TRAILED.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn settle_steps() -> i32 {
    SETTLE_STEPS.load(Ordering::Relaxed)
}

#[inline]
pub fn set_settle_steps(v: i32) {
    SETTLE_STEPS.store(v, Ordering::Relaxed);
}

#[inline]
pub fn fp_rays() -> i32 {
    FP_RAYS.load(Ordering::Relaxed)
}

#[inline]
pub fn set_fp_rays(v: i32) {
    FP_RAYS.store(v, Ordering::Relaxed);
}

#[inline]
pub fn fp_tile() -> i32 {
    FP_TILE.load(Ordering::Relaxed)
}

#[inline]
pub fn set_fp_tile(v: i32) {
    FP_TILE.store(v, Ordering::Relaxed);
}

#[inline]
pub fn fp_placeable() -> i32 {
    FP_PLACEABLE.load(Ordering::Relaxed)
}

#[inline]
pub fn set_fp_placeable(v: i32) {
    FP_PLACEABLE.store(v, Ordering::Relaxed);
}

#[inline]
pub fn fp_stairs() -> i32 {
    FP_STAIRS.load(Ordering::Relaxed)
}

#[inline]
pub fn set_fp_stairs(v: i32) {
    FP_STAIRS.store(v, Ordering::Relaxed);
}

#[inline]
pub fn stride_add_strided() {
    STRIDE_STRIDED.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn stride_add_synced() {
    STRIDE_SYNCED.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn stride_add_unlocked() {
    STRIDE_UNLOCKED.fetch_add(1, Ordering::Relaxed);
}

pub fn stride_period_take(frames: i32) -> (f32, f32, f32) {
    let f = frames as f32;
    let st = STRIDE_STRIDED.swap(0, Ordering::Relaxed) as f32 / f;
    let sy = STRIDE_SYNCED.swap(0, Ordering::Relaxed) as f32 / f;
    let un = STRIDE_UNLOCKED.swap(0, Ordering::Relaxed) as f32 / f;
    (st, sy, un)
}

pub fn stride_warp_dropped(drop: f32) {
    let mut s = STRIDE_WARP_STATS.lock();
    if drop > s.max_drop {
        s.max_drop = drop;
    }
}

pub fn stride_warp_add_matched() {
    STRIDE_WARP_STATS.lock().matched += 1;
}

pub fn stride_warp_add_started() {
    STRIDE_WARP_STATS.lock().started += 1;
}

pub fn stride_warp_period_take(frames: i32, walks: i32, others: i32) -> String {
    let mut s = STRIDE_WARP_STATS.lock();
    let f = frames as f32;
    let line = format!(
        "{:.1} stride-warped + {:.1} feet planted/f, {} holds let go, {} gait changes and {} starts put in step, largest lift-off offset {:.3}, deepest pelvis drop {:.3} ({} walk clips, {} not walks)",
        s.warped as f32 / f,
        s.planted as f32 / f,
        s.released,
        s.matched,
        s.started,
        s.leftover,
        s.max_drop,
        walks,
        others,
    );
    *s = StrideWarpStats::new();
    line
}

pub fn reset_4b_counters() {
    MASS_LOADED.store(0, Ordering::Relaxed);
    FOLLOW_TRAILED.store(0, Ordering::Relaxed);
    SETTLE_STEPS.store(0, Ordering::Relaxed);
    FP_RAYS.store(0, Ordering::Relaxed);
    FP_TILE.store(0, Ordering::Relaxed);
    FP_PLACEABLE.store(0, Ordering::Relaxed);
    FP_STAIRS.store(0, Ordering::Relaxed);
    STRIDE_STRIDED.store(0, Ordering::Relaxed);
    STRIDE_SYNCED.store(0, Ordering::Relaxed);
    STRIDE_UNLOCKED.store(0, Ordering::Relaxed);
    *STRIDE_WARP_STATS.lock() = StrideWarpStats::new();
}

pub fn skating_speed_engine(creature: isize, measured: f32) -> f32 {
    if creature == 0 {
        return measured;
    }
    let c = CNWCCreature::new(creature);
    let d = unsafe { c.desired_pos() };
    let o = unsafe { CNWCObject::new(creature).position() };
    let dx = d.x - o.x;
    let dy = d.y - o.y;
    let gap = sqrt_f32(dx * dx + dy * dy);
    let ms = unsafe { c.correction_ms() };
    skating_speed(gap, ms, measured)
}

pub fn gait_rate(anim: i32, creature: isize) -> f32 {
    if creature == 0 {
        return 0.0;
    }
    let c = CNWCCreature::new(creature);
    match gait_rate_kind(anim) {
        1 => unsafe { c.walk_rate() },
        2 => unsafe { c.run_rate() },
        3 => GAIT_SIDESTEP_RATE,
        _ => 0.0,
    }
}

pub fn gait_remaining(creature: isize) -> f32 {
    if creature == 0 {
        return 0.0;
    }
    let c = CNWCCreature::new(creature);
    let first = unsafe { c.waypoints() };
    let at = unsafe { c.waypoint_cursor() };
    let n = (unsafe { c.waypoint_count() } as i32).min(MAX_POINTS);
    if first == 0 || at == 0 || n <= 0 {
        return 0.0;
    }
    let k = at - first;
    if k < 0 || k >= (n as isize) * POINT_SIZE {
        return 0.0;
    }
    let p = unsafe { c.desired_pos() };
    let mut px = p.x;
    let mut py = p.y;
    let mut sum = 0.0f32;
    let start = k / POINT_SIZE;
    for i in start..(n as isize) {
        let ptr =
            core::ptr::with_exposed_provenance::<[f32; 3]>((first + i * POINT_SIZE) as usize);
        let q = unsafe { core::ptr::read_unaligned(ptr) };
        let dx = q[0] - px;
        let dy = q[1] - py;
        sum += sqrt_f32(dx * dx + dy * dy);
        px = q[0];
        py = q[1];
    }
    sum
}

/// Reads creature gait mode, speed, factor, and step ms (`(valid, mode, speed, factor, step_ms)`).
pub fn gait_read_creature(creature: isize, anim: i32) -> (bool, u8, f32, f32, u32) {
    if creature == 0 {
        return (false, GAIT_NONE, 0.0, 0.0, 0);
    }
    let c = CNWCCreature::new(creature);
    let rate = gait_rate(anim, creature);
    if !(rate > 0.0) || unsafe { c.waypoint_count() } == 0 {
        return (false, GAIT_NONE, 0.0, 0.0, 0);
    }
    let driving = unsafe { c.driving() != 0 };
    let mode = if driving {
        GAIT_DRIVING
    } else if unsafe { c.path_from_server() == 1 } {
        GAIT_SERVER_PATH
    } else {
        GAIT_CLIENT_PATH
    };
    let factor = if driving {
        unsafe { c.special_walk() }
    } else {
        unsafe { c.speed_factor() }
    };
    let ms = unsafe { CNWCObject::new(creature).step_ms() };
    (true, mode, rate * GAIT_MILLI * factor, factor, ms)
}

pub fn foot_floor_offset(
    scene: isize,
    self_gob: isize,
    ankle: [f32; 3],
    ref_z: f32,
    max: f32,
) -> Option<f32> {
    let mut from = Vec3 {
        x: ankle[0],
        y: ankle[1],
        z: ref_z + max,
    };
    let to = Vec3 {
        x: ankle[0],
        y: ankle[1],
        z: ref_z - max,
    };
    for _ in 0..FP_MAX_CASTS {
        if !(from.z > to.z) {
            break;
        }
        FP_RAYS.fetch_add(1, Ordering::Relaxed);
        let Some((hit, g)) = scene_ray::cast(scene, from, to, self_gob, true) else {
            break;
        };
        if g == 0 || scene_ray::is_tile(g) {
            FP_TILE.fetch_add(1, Ordering::Relaxed);
            scene_ray::release();
            return Some(hit.z - ref_z);
        }
        if scene_ray::is_placeable(g) {
            FP_PLACEABLE.fetch_add(1, Ordering::Relaxed);
            scene_ray::release();
            return Some(hit.z - ref_z);
        }
        from.z = hit.z - RAY_NUDGE;
    }
    scene_ray::release();
    None
}
