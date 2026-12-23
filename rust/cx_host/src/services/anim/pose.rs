//! Procedural creature pose runtime driver (`managed/Services/Anim/PoseService.cs`).
//! Owns the 1024-slot tracking table, attachment sync queue, Vanilla `Gob::Animate`
//! hook chain, and Alloy DB callbacks with zero hot-path heap allocation.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use cx_core::anim::upper::{
    BONE_COUNT, DEG, FOOTFALL_MIN_GAP, HIT_ZETA, LEAN_TIME, LOOK_TIME, NECK_PITCH, NECK_YAW,
    OMEGA, TORSO_PITCH, TORSO_YAW, bone_index, clamp_hit_vec2, footfall_due, is_denied_name,
    is_locomotion, upper_is_attack, upper_lean_target, upper_look_excess, upper_rotations,
    upper_turn_quat,
};
use cx_core::camera::solve::{OBJECT_INVALID, TYPE_CREATURE, quat_mul, quat_transform, sqrt_f32};
use cx_core::anim::legs::{
    FOLLOW_FORE_SHARE, FOLLOW_MIN_LAG, FOLLOW_SHOWN_LAG, FOLLOW_STEADY_SHARE, FOOT_AGREE,
    FP_MIN_LIFT, GAIT_FLOOR, GAIT_NONE, LegFrame, LegKnobs, LegPose, LegState, LegWalk,
    follow_advance, follow_in_world, follow_steady, foot_floor_disagree, foot_weight, gait_accel,
    legs_axes, legs_place, legs_placing, legs_stride, legs_targets, legs_tilting, legs_turn,
    mass_chest, pose_motion, settle_fade, settle_wants, stride_locked_time, transition_movement,
    transition_step_bone, transition_step_params, weight_cue,
};
use cx_core::anim::pose_math::{
    QUAT_ID_XYZW, abs_f32, atan2_f32, clamp_f32, cos_f32, max_f32, q_conj, q_from_axis_angle,
    q_norm, quat_exp, quat_log, quat_wxyz_to_xyzw, quat_xyzw_to_wxyz, sin_f32, smooth_cd,
    tip_quat, two_bone_ik, v3_add, v3_len, v3_len_sq, v3_scale, v3_sub, wobble_cd,
};

use crate::engine::abi::{Quat, Vec3};
use crate::platform::clock::{monotonic_ticks, tick_frequency};
use crate::engine::engine_gen::views::{
    AnimRun, CAurBehaviorAttach, CGameObject, CNWCCreature, CNWCObject, Gob, Part,
};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::hook_points::current_frame;
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_slot};
use crate::services::anim::bridge as anim_bridge;
use crate::services::camera::service as camera;
use crate::services::anim::rig_map;
use crate::services::camera::scene_ray;
use crate::platform::sync::SpinMutex;

const SLOT_COUNT: usize = 1024;
const PROBE: usize = 8;
const PENDING_COUNT: usize = 64;
const TRACKED_RUNS: usize = 4;
const MAX_DEPTH: usize = 64;
const MAX_ROOT_CHILDREN: usize = 32;

const TELEPORT: f32 = 2.0;
const MIN_TRAVEL: f32 = 0.3;
const PROBE_REACH: f32 = 0.1;
const TOE_REACH: f32 = PROBE_REACH;
const HEEL_REACH: f32 = -0.5 * PROBE_REACH;
const RECAST: f32 = 0.03;
const RECAST_HEIGHT: f32 = 0.02;
const RECAST_AGE: f32 = 0.5;
const POSE_CROWD_SOFT_START: i32 = 12;
const POSE_CROWD_FULL_AT: i32 = 40;
const POSE_CROWD_MIN_DIST: f32 = 16.0;
const POSE_HYSTERESIS: f32 = 1.5;
const POSE_MAX_ACTIVE_BODIES: usize = 12;
const POSE_RANK_CAP: usize = 128;

const GOB_KIND_CREATURE: i32 = 5;
const ANIM_RUN_QUEUED: u32 = 0x20;
const ANIM_RUN_FADING_OUT: u32 = 0x1;
const ANIM_RUN_LOOPING: u32 = 0x4;
const ATTACK_RANGED: i32 = 0xc8;
const TORSO_BONE: usize = 6;
const AIM_TIME: f32 = 0.15;
const AIM_FADE: f32 = 0.2;

static K_ENABLED: KnobRef = KnobRef::new(b"anim.enabled");
static K_DISTANCE: KnobRef = KnobRef::new(b"anim.distance");
static K_FOOTIK: KnobRef = KnobRef::new(b"anim.footik");
static K_MAX: KnobRef = KnobRef::new(b"anim.footik_max");
static K_TILT: KnobRef = KnobRef::new(b"anim.footik_tilt");
static K_LIFT: KnobRef = KnobRef::new(b"anim.footik_lift");
static K_STRIDE: KnobRef = KnobRef::new(b"anim.stride");
static K_FOOTSTEPS: KnobRef = KnobRef::new(b"anim.footsteps");
static K_SYNC_ATTACH: KnobRef = KnobRef::new(b"anim.syncattach");
static K_LOOK_BODY: KnobRef = KnobRef::new(b"anim.lookbody");
static K_DIAGONAL: KnobRef = KnobRef::new(b"anim.diagonal");
static K_BLEND: KnobRef = KnobRef::new(b"anim.blend");
static K_PIVOT: KnobRef = KnobRef::new(b"anim.pivot");
static K_FOLLOW: KnobRef = KnobRef::new(b"anim.follow");
static K_LEAN: KnobRef = KnobRef::new(b"anim.lean");
static K_MASS: KnobRef = KnobRef::new(b"anim.mass");
static K_AIM: KnobRef = KnobRef::new(b"anim.aim");
static K_HIT: KnobRef = KnobRef::new(b"anim.hitreact");
static K_RECORD: KnobRef = KnobRef::new(b"anim.record");

#[inline]
fn enabled() -> bool {
    K_ENABLED.bool_or(false)
}

#[inline]
fn gbool(k: &'static KnobRef) -> bool {
    enabled() && k.bool_or(false)
}

#[inline]
fn gf32(k: &'static KnobRef) -> f32 {
    if enabled() { k.f32_or(0.0) } else { 0.0 }
}

#[inline]
fn any_on() -> bool {
    if !enabled() {
        return false;
    }
    K_FOOTIK.bool_or(false)
        || K_STRIDE.bool_or(false)
        || K_FOOTSTEPS.bool_or(false)
        || K_SYNC_ATTACH.bool_or(false)
        || K_LOOK_BODY.bool_or(false)
        || K_LEAN.f32_or(0.0) > 0.0
        || K_AIM.bool_or(false)
        || K_HIT.f32_or(0.0) > 0.0
        || K_DIAGONAL.bool_or(false)
        || K_BLEND.bool_or(false)
        || K_MASS.bool_or(false)
        || K_PIVOT.bool_or(false)
        || K_FOLLOW.bool_or(false)
}

/// Alloy DB callbacks passed once on `cxrs_anim_pose_init` (all optional in Vanilla mode).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PoseDbVtable {
    pub object_shell: Option<unsafe extern "C" fn(obj_id: u32) -> isize>,
    pub root: Option<unsafe extern "C" fn(gob: isize) -> isize>,
    pub find_bones: Option<
        unsafe extern "C" fn(gob: isize, rig_ptrs16: *const *const u8, out_bones16: *mut isize),
    >,
    pub world:
        Option<unsafe extern "C" fn(part: isize, out_pos3: *mut f32, out_rot_xyzw4: *mut f32)>,
    pub local_rot: Option<unsafe extern "C" fn(part: isize, out_rot_xyzw4: *mut f32)>,
    pub set_local_rot: Option<unsafe extern "C" fn(part: isize, rot_xyzw4: *const f32)>,
    pub pos: Option<unsafe extern "C" fn(part: isize, out_pos3: *mut f32)>,
    pub set_pos: Option<unsafe extern "C" fn(part: isize, pos3: *const f32)>,
    pub parent: Option<unsafe extern "C" fn(part: isize) -> isize>,
    pub scale: Option<unsafe extern "C" fn(gob: isize) -> f32>,
    pub position: Option<unsafe extern "C" fn(gob: isize, out_pos3: *mut f32)>,
    pub in_view: Option<unsafe extern "C" fn(gob: isize) -> u8>,
    pub in_scene: Option<unsafe extern "C" fn(gob: isize, scene: isize) -> u8>,
    pub looking_at: Option<unsafe extern "C" fn(gob: isize) -> u8>,
    pub take_wrote: Option<unsafe extern "C" fn() -> u8>,
    pub run_count: Option<unsafe extern "C" fn(gob: isize) -> i32>,
    pub run_info: Option<
        unsafe extern "C" fn(
            gob: isize,
            idx: i32,
            out_rate: *mut f32,
            out_time: *mut f32,
            out_blend: *mut f32,
            out_blend_time: *mut f32,
            out_flags: *mut u32,
            out_length: *mut f32,
            out_id: *mut i64,
            out_denied: *mut u8,
        ) -> u8,
    >,
    pub run_set_rate: Option<unsafe extern "C" fn(gob: isize, idx: i32, rate: f32)>,
    pub run_set_clock: Option<
        unsafe extern "C" fn(
            gob: isize,
            idx: i32,
            set_time: u8,
            time: f32,
            set_blend: u8,
            blend: f32,
            blend_time: f32,
        ),
    >,
    pub run_same_name:
        Option<unsafe extern "C" fn(gob_a: isize, idx_a: i32, gob_b: isize, idx_b: i32) -> u8>,
    pub stride_gather: Option<
        unsafe extern "C" fn(
            gob: isize,
            bones16: *const isize,
            paced: u8,
            ground_scale: f32,
            mr3: *const f32,
            ml3: *const f32,
            rates4: *const RunRate,
            seeded: *mut i64,
            plant_clip: *mut usize,
            out_walk: *mut LegWalk,
            out_matched: *mut i32,
            out_started: *mut i32,
        ),
    >,
    pub settle_stance: Option<
        unsafe extern "C" fn(
            gob: isize,
            r_foot: isize,
            l_foot: isize,
            legs_xyzw4: *const f32,
            origin3: *const f32,
            scale: f32,
            out_r3: *mut f32,
            out_l3: *mut f32,
        ) -> u8,
    >,
    pub record_frame: Option<unsafe extern "C" fn(gob: isize, frame: *const LegFrame)>,
    pub root_children:
        Option<unsafe extern "C" fn(gob: isize, out_parts: *mut isize, cap: i32) -> i32>,
    pub attached_to_root:
        Option<unsafe extern "C" fn(gob: isize, body: isize, out_scale: *mut f32) -> u8>,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RunRate {
    pub id: i64,
    pub engine: f32,
    pub written: f32,
}

#[derive(Clone, Copy, Default)]
struct FootCast {
    at: [f32; 2],
    ref_z: f32,
    floor_z: f32,
    toe_z: f32,
    heel_z: f32,
    age: f32,
    valid: bool,
    slopes: i32,
    count: i32,
}

#[derive(Clone, Copy)]
struct PoseSlot {
    gob: isize,
    root: isize,
    stamp: i64,
    applied: bool,
    active: bool,
    root_pos: [f32; 3],
    last_pos: [f32; 3],
    speed: f32,
    accel: f32,
    yaw: f32,
    yaw_rate: f32,
    slope: f32,
    path_rate: f32,
    travel_yaw: f32,
    travel_known: u8,
    fwd: [f32; 3],
    right: [f32; 3],
    vel: [f32; 2],
    hips: bool,
    swapped: bool,
    last_anim: i32,
    blending: bool,
    blend_t: f32,
    out_q: [[f32; 4]; BONE_COUNT],
    spin: [[f32; 3]; BONE_COUNT],
    src_q: [[f32; 4]; BONE_COUNT],
    src_spin: [[f32; 3]; BONE_COUNT],
    out_parts: [isize; BONE_COUNT],
    grade: f32,
    moving: f32,
    gait: u8,
    gait_speed: f32,
    gait_accel: f32,
    gait_phase: f32,
    gait_cycle: f32,
    starting: bool,
    gait_factor: f32,
    gait_anim: i32,
    gait_seen: bool,
    cue: f32,
    leg: LegState,
    phase: i32,
    r_cast: FootCast,
    l_cast: FootCast,
    next_r_cast: FootCast,
    next_l_cast: FootCast,
    loco: bool,
    rate_next: f32,
    rates: [RunRate; TRACKED_RUNS],
    plant_clip: usize,
    seeded: i64,
    shuffling: bool,
    since_step: f32,
    touchdown: bool,
    unvoiced: bool,
    lean: [f32; 2],
    lean_v: [f32; 2],
    hit: [f32; 2],
    hit_v: [f32; 2],
    aim_pitch: f32,
    aim_v: f32,
    aim_w: f32,
    aim_wv: f32,
    look: [f32; 2],
    look_v: [f32; 2],
    torso_fix: [f32; 3],
    torso_fix_was: [f32; 3],
    torso_spin: [f32; 3],
    arm_r: [f32; 3],
    arm_rv: [f32; 3],
    arm_l: [f32; 3],
    arm_lv: [f32; 3],
    head_v: [f32; 3],
    head_q: [f32; 4],
    fix_known: bool,
    head_known: bool,
    follow_w: f32,
    follow_wv: f32,
    rot_q: [[f32; 4]; BONE_COUNT],
    parts: [isize; BONE_COUNT],
    kid_parts: [isize; MAX_ROOT_CHILDREN],
    kid_pos: [[f32; 3]; MAX_ROOT_CHILDREN],
    kid_count: usize,
    child_z: f32,
}

impl Default for PoseSlot {
    fn default() -> Self {
        Self {
            gob: 0,
            root: 0,
            stamp: 0,
            applied: false,
            active: false,
            root_pos: [0.0; 3],
            last_pos: [0.0; 3],
            speed: 0.0,
            accel: 0.0,
            yaw: 0.0,
            yaw_rate: 0.0,
            slope: 0.0,
            path_rate: 0.0,
            travel_yaw: 0.0,
            travel_known: 0,
            fwd: [0.0; 3],
            right: [0.0; 3],
            vel: [0.0; 2],
            hips: false,
            swapped: false,
            last_anim: 0,
            blending: false,
            blend_t: 0.0,
            out_q: [QUAT_ID_XYZW; BONE_COUNT],
            spin: [[0.0; 3]; BONE_COUNT],
            src_q: [QUAT_ID_XYZW; BONE_COUNT],
            src_spin: [[0.0; 3]; BONE_COUNT],
            out_parts: [0; BONE_COUNT],
            grade: 0.0,
            moving: 0.0,
            gait: GAIT_NONE,
            gait_speed: 0.0,
            gait_accel: 0.0,
            gait_phase: 0.0,
            gait_cycle: 0.0,
            starting: false,
            gait_factor: 0.0,
            gait_anim: 0,
            gait_seen: false,
            cue: 0.0,
            leg: LegState::default(),
            phase: 0,
            r_cast: FootCast::default(),
            l_cast: FootCast::default(),
            next_r_cast: FootCast::default(),
            next_l_cast: FootCast::default(),
            loco: false,
            rate_next: 1.0,
            rates: [RunRate::default(); TRACKED_RUNS],
            plant_clip: 0,
            seeded: 0,
            shuffling: false,
            since_step: 0.0,
            touchdown: false,
            unvoiced: false,
            lean: [0.0; 2],
            lean_v: [0.0; 2],
            hit: [0.0; 2],
            hit_v: [0.0; 2],
            aim_pitch: 0.0,
            aim_v: 0.0,
            aim_w: 0.0,
            aim_wv: 0.0,
            look: [0.0; 2],
            look_v: [0.0; 2],
            torso_fix: [0.0; 3],
            torso_fix_was: [0.0; 3],
            torso_spin: [0.0; 3],
            arm_r: [0.0; 3],
            arm_rv: [0.0; 3],
            arm_l: [0.0; 3],
            arm_lv: [0.0; 3],
            head_v: [0.0; 3],
            head_q: QUAT_ID_XYZW,
            fix_known: false,
            head_known: false,
            follow_w: 0.0,
            follow_wv: 0.0,
            rot_q: [QUAT_ID_XYZW; BONE_COUNT],
            parts: [0; BONE_COUNT],
            kid_parts: [0; MAX_ROOT_CHILDREN],
            kid_pos: [[0.0; 3]; MAX_ROOT_CHILDREN],
            kid_count: 0,
            child_z: 0.0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct PendingAttach {
    body: isize,
    gob: isize,
    slot: usize,
    at: i64,
    frame: i64,
}

#[derive(Clone, Copy, Default)]
struct RunInfo {
    id: i64,
    rate: f32,
    time: f32,
    blend: f32,
    blend_time: f32,
    flags: u32,
    length: f32,
    denied: bool,
}

static ARMED: AtomicBool = AtomicBool::new(false);
static DB_MODE: AtomicBool = AtomicBool::new(false);
static CREATURES: AtomicBool = AtomicBool::new(false);
static ANIM_NEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_VTBL: SpinMutex<PoseDbVtable> = SpinMutex::new(PoseDbVtable {
    object_shell: None,
    root: None,
    find_bones: None,
    world: None,
    local_rot: None,
    set_local_rot: None,
    pos: None,
    set_pos: None,
    parent: None,
    scale: None,
    position: None,
    in_view: None,
    in_scene: None,
    looking_at: None,
    take_wrote: None,
    run_count: None,
    run_info: None,
    run_set_rate: None,
    run_set_clock: None,
    run_same_name: None,
    stride_gather: None,
    settle_stance: None,
    record_frame: None,
    root_children: None,
    attached_to_root: None,
});

struct PoseState {
    slots: Option<Box<[PoseSlot]>>,
    pending: [PendingAttach; PENDING_COUNT],
    pending_count: usize,
    player_pos: [f32; 3],
    player_gob: isize,
    crowd_count: i32,
    has_player: bool,
    player_at: i64,
    rank_gobs: [isize; POSE_RANK_CAP],
    rank_dist_sq: [f32; POSE_RANK_CAP],
    rank_count: usize,
    rank_cutoff_sq: f32,
    rank_at: i64,
    rank_scene: isize,
    gobs: i32,
    gated: i32,
    no_slot: i32,
    followed: i32,
    turned: i32,
    ticks: i64,
    last_db: bool,
    cached_vtbl: PoseDbVtable,
}

impl PoseState {
    const fn new() -> Self {
        Self {
            slots: None,
            pending: [PendingAttach {
                body: 0,
                gob: 0,
                slot: 0,
                at: 0,
                frame: 0,
            }; PENDING_COUNT],
            pending_count: 0,
            player_pos: [0.0; 3],
            player_gob: 0,
            crowd_count: 0,
            has_player: false,
            player_at: 0,
            rank_gobs: [0; POSE_RANK_CAP],
            rank_dist_sq: [0.0; POSE_RANK_CAP],
            rank_count: 0,
            rank_cutoff_sq: f32::INFINITY,
            rank_at: 0,
            rank_scene: 0,
            gobs: 0,
            gated: 0,
            no_slot: 0,
            followed: 0,
            turned: 0,
            ticks: 0,
            last_db: false,
            cached_vtbl: PoseDbVtable {
                object_shell: None,
                root: None,
                find_bones: None,
                world: None,
                local_rot: None,
                set_local_rot: None,
                pos: None,
                set_pos: None,
                parent: None,
                scale: None,
                position: None,
                in_view: None,
                in_scene: None,
                looking_at: None,
                take_wrote: None,
                run_count: None,
                run_info: None,
                run_set_rate: None,
                run_set_clock: None,
                run_same_name: None,
                stride_gather: None,
                settle_stance: None,
                record_frame: None,
                root_children: None,
                attached_to_root: None,
            },
        }
    }

    fn ensure_slots(&mut self) -> &mut [PoseSlot] {
        if self.slots.is_none() {
            let mut v = Vec::with_capacity(SLOT_COUNT);
            v.resize_with(SLOT_COUNT, PoseSlot::default);
            self.slots = Some(v.into_boxed_slice());
        }
        self.slots.as_deref_mut().unwrap()
    }

    #[inline]
    fn find(&self, gob: isize) -> Option<usize> {
        let slots = self.slots.as_deref()?;
        let h = gob_hash(gob);
        for i in 0..PROBE {
            let idx = (h + i) & (SLOT_COUNT - 1);
            if slots[idx].gob == gob {
                return Some(idx);
            }
        }
        None
    }

    fn claim(&mut self, gob: isize, now: i64, stale_ticks: i64) -> Option<usize> {
        let slots = self.ensure_slots();
        let h = gob_hash(gob);
        for i in 0..PROBE {
            let idx = (h + i) & (SLOT_COUNT - 1);
            let s = &mut slots[idx];
            if s.gob != 0 && now.saturating_sub(s.stamp) < stale_ticks {
                continue;
            }
            *s = PoseSlot {
                gob,
                stamp: now,
                rate_next: 1.0,
                ..PoseSlot::default()
            };
            return Some(idx);
        }
        None
    }
}

static STATE: SpinMutex<PoseState> = SpinMutex::new(PoseState::new());
static RECORD_GEN: AtomicU64 = AtomicU64::new(0);

#[inline]
fn gob_hash(gob: isize) -> usize {
    let u = gob as usize as u64;
    ((u >> 4 ^ u >> 14) as usize) & (SLOT_COUNT - 1)
}

#[inline]
pub fn armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

pub fn init(ctx: &mut HostContext<'_>, db_mode: bool, vtbl: PoseDbVtable) -> bool {
    let freq = tick_frequency();
    if freq <= 0 {
        return false;
    }
    if !ctx.builds.require_classes(&[
        "Gob",
        "Part",
        "MdlNode",
        "Model",
        "AnimRun",
        "Animation",
        "CHitInfo",
        "Scene",
    ]) {
        return false;
    }
    if !crate::services::require_syms(
        ctx,
        &[
            SymId::GobAnimate,
            SymId::PartGetWorld,
            SymId::GobGetAdjustedScale,
            SymId::SceneHitCheck,
            SymId::HitInfoReset,
            SymId::CurrentScene,
        ],
        "Pose",
    ) {
        return false;
    }
    scene_ray::init(db_mode);
    if !scene_ray::armed()
        || (!db_mode && (fns::part_get_world().is_none() || fns::gob_get_adjusted_scale().is_none()))
    {
        ctx.log.info("Pose: standing down (symbols unresolved)");
        return false;
    }
    let creatures = ctx.builds.require_classes(&["CNWCObject", "CNWCCreature"]);
    DB_MODE.store(db_mode, Ordering::Release);
    CREATURES.store(creatures, Ordering::Release);
    *DB_VTBL.lock() = vtbl;
    {
        let mut st = STATE.lock();
        st.ensure_slots();
        st.cached_vtbl = vtbl;
        st.last_db = db_mode;
        st.pending_count = 0;
        st.has_player = false;
        st.player_at = 0;
        st.rank_count = 0;
        st.rank_cutoff_sq = f32::INFINITY;
        st.rank_at = 0;
        st.gobs = 0;
        st.gated = 0;
        st.no_slot = 0;
        st.followed = 0;
        st.turned = 0;
        st.ticks = 0;
    }
    anim_bridge::reset_4b_counters();
    RECORD_GEN.fetch_add(1, Ordering::Relaxed);

    if db_mode {
        ctx.log
            .info("Pose: Alloy is active -- riding DbAnim's step");
    } else {
        ctx.log
            .info("Pose: Alloy is off -- stride warping needs the clips' own keys, so the engine paces every walk");
        let next = unsafe { ctx.hooks.chain_gob_animate(on_gob_animate, 50) };
        ANIM_NEXT.store(next.cast::<c_void>(), Ordering::Release);
        if next.is_null() {
            ctx.log
                .info("Pose: standing down (Gob::Animate chain refused)");
            ARMED.store(false, Ordering::Release);
            return false;
        }
    }
    ARMED.store(true, Ordering::Release);
    true
}

// ---- Rig accessors (unified DB / Vanilla) ----

#[inline]
fn rig_root(gob: isize, db: bool, v: &PoseDbVtable) -> isize {
    if gob == 0 {
        return 0;
    }
    if db {
        v.root.map_or(0, |f| unsafe { f(gob) })
    } else {
        unsafe { Gob::new(gob).part_tree().ptr }
    }
}

/// Fills up to `MAX_ROOT_CHILDREN` direct children of `root` and returns `(written, overflow)`.
fn rig_root_children(
    gob: isize,
    root: isize,
    out: &mut [isize; MAX_ROOT_CHILDREN],
    db: bool,
    v: &PoseDbVtable,
) -> (usize, bool) {
    if gob == 0 || root == 0 {
        return (0, false);
    }
    if db {
        let Some(f) = v.root_children else {
            return (0, true);
        };
        let total = unsafe { f(gob, out.as_mut_ptr(), MAX_ROOT_CHILDREN as i32) };
        if total < 0 {
            (0, true)
        } else {
            let n = total as usize;
            (n.min(MAX_ROOT_CHILDREN), n > MAX_ROOT_CHILDREN)
        }
    } else {
        let kids = unsafe { Part::new(root).children() };
        let n = unsafe { Part::new(root).child_count() };
        if kids == 0 || n <= 0 {
            return (0, false);
        }
        let base = core::ptr::with_exposed_provenance::<isize>(kids as usize);
        let mut count = 0usize;
        let mut overflow = false;
        for i in 0..(n as usize) {
            let child = unsafe { core::ptr::read_unaligned(base.add(i)) };
            if child == 0 {
                continue;
            }
            if count < MAX_ROOT_CHILDREN {
                out[count] = child;
                count += 1;
            } else {
                overflow = true;
                break;
            }
        }
        (count, overflow)
    }
}

/// Returns `gob`'s draw scale when `gob` attaches directly to `body`'s root part.
fn rig_attached_to_root(gob: isize, body: isize, db: bool, v: &PoseDbVtable) -> Option<f32> {
    if gob == 0 || body == 0 {
        return None;
    }
    if db {
        let f = v.attached_to_root?;
        let mut scale = 0.0f32;
        let ok = unsafe { f(gob, body, &mut scale) };
        if ok != 0 && scale > 1e-4 {
            Some(scale)
        } else {
            None
        }
    } else {
        let builds = crate::engine::builds::global();
        if !builds.has_offset(LayoutId::GobAttach)
            || !builds.has_offset(LayoutId::AttachPart)
            || !builds.has_offset(LayoutId::BehaviorTarget)
        {
            return None;
        }
        let broot = rig_root(body, false, v);
        let beh = unsafe { Gob::new(gob).attach() };
        if broot == 0 || beh.is_null() {
            return None;
        }
        if unsafe { beh.target().ptr != body || CAurBehaviorAttach::new(beh.ptr).part() != broot } {
            return None;
        }
        let s_gob = rig_scale(gob, false, v);
        let vis = if builds.has_offset(LayoutId::GobScaleBase) {
            let b_base = unsafe { Gob::new(body).scale_base() };
            let b_adj = rig_scale(body, false, v);
            if b_base > 1e-4 && b_adj > 1e-4 {
                b_adj / b_base
            } else {
                1.0
            }
        } else {
            1.0
        };
        let s = s_gob * vis;
        if s > 1e-4 { Some(s) } else { None }
    }
}

#[inline]
fn rig_world(part: isize, db: bool, v: &PoseDbVtable) -> Option<([f32; 3], [f32; 4])> {
    if part == 0 {
        return None;
    }
    if db {
        let f = v.world?;
        let mut p = [0.0f32; 3];
        let mut q = [0.0f32; 4];
        unsafe { f(part, p.as_mut_ptr(), q.as_mut_ptr()) };
        Some((p, q))
    } else {
        anim_bridge::part_world_vanilla(part)
    }
}

#[inline]
fn rig_local(part: isize, db: bool, v: &PoseDbVtable) -> [f32; 4] {
    if part == 0 {
        return QUAT_ID_XYZW;
    }
    if db {
        if let Some(f) = v.local_rot {
            let mut q = QUAT_ID_XYZW;
            unsafe { f(part, q.as_mut_ptr()) };
            return q;
        }
        QUAT_ID_XYZW
    } else {
        let r = unsafe { Part::new(part).rot() };
        quat_wxyz_to_xyzw([r.w, r.x, r.y, r.z])
    }
}

#[inline]
fn rig_set_local(part: isize, xyzw: [f32; 4], db: bool, v: &PoseDbVtable) {
    if part == 0 {
        return;
    }
    let n = q_norm(xyzw);
    if db {
        if let Some(f) = v.set_local_rot {
            unsafe { f(part, n.as_ptr()) };
        }
    } else {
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
}

#[inline]
fn rig_pos(part: isize, db: bool, v: &PoseDbVtable) -> [f32; 3] {
    if part == 0 {
        return [0.0; 3];
    }
    if db {
        if let Some(f) = v.pos {
            let mut p = [0.0f32; 3];
            unsafe { f(part, p.as_mut_ptr()) };
            return p;
        }
        [0.0; 3]
    } else {
        let p = unsafe { Part::new(part).pos() };
        [p.x, p.y, p.z]
    }
}

#[inline]
fn rig_set_pos(part: isize, p: [f32; 3], db: bool, v: &PoseDbVtable) {
    if part == 0 {
        return;
    }
    if db {
        if let Some(f) = v.set_pos {
            unsafe { f(part, p.as_ptr()) };
        }
    } else {
        unsafe {
            Part::new(part).set_pos(Vec3 {
                x: p[0],
                y: p[1],
                z: p[2],
            });
        }
    }
}

#[inline]
fn rig_parent(part: isize, db: bool, v: &PoseDbVtable) -> isize {
    if part == 0 {
        return 0;
    }
    if db {
        v.parent.map_or(0, |f| unsafe { f(part) })
    } else {
        unsafe { Part::new(part).parent().ptr }
    }
}

#[inline]
fn rig_scale(gob: isize, db: bool, v: &PoseDbVtable) -> f32 {
    if gob == 0 {
        return 0.0;
    }
    if db {
        v.scale.map_or(0.0, |f| unsafe { f(gob) })
    } else {
        unsafe { Gob::new(gob).gob_get_adjusted_scale().unwrap_or(0.0) }
    }
}

#[inline]
fn rig_position(gob: isize, db: bool, v: &PoseDbVtable) -> [f32; 3] {
    if gob == 0 {
        return [0.0; 3];
    }
    if db {
        if let Some(f) = v.position {
            let mut p = [0.0f32; 3];
            unsafe { f(gob, p.as_mut_ptr()) };
            return p;
        }
        [0.0; 3]
    } else {
        let p = unsafe { Gob::new(gob).position() };
        [p.x, p.y, p.z]
    }
}

#[inline]
fn rig_in_view(gob: isize, db: bool, v: &PoseDbVtable) -> bool {
    if gob == 0 {
        return false;
    }
    if db {
        v.in_view.is_some_and(|f| unsafe { f(gob) != 0 })
    } else {
        unsafe { Gob::new(gob).in_view() != 0 }
    }
}

#[inline]
fn rig_in_scene(gob: isize, scene: isize, db: bool, v: &PoseDbVtable) -> bool {
    if gob == 0 || scene == 0 {
        return false;
    }
    if db {
        v.in_scene.is_some_and(|f| unsafe { f(gob, scene) != 0 })
    } else {
        unsafe { Gob::new(gob).scene() == scene }
    }
}

#[inline]
fn rig_looking_at(gob: isize, db: bool, v: &PoseDbVtable) -> bool {
    if gob == 0 {
        return false;
    }
    if db {
        v.looking_at.is_some_and(|f| unsafe { f(gob) != 0 })
    } else {
        let look = unsafe { Gob::new(gob).look_at() };
        !look.is_null() && unsafe { look.finished() == 0 }
    }
}

#[inline]
fn rig_run_count(gob: isize, db: bool, v: &PoseDbVtable) -> i32 {
    if gob == 0 {
        return 0;
    }
    if db {
        v.run_count.map_or(0, |f| unsafe { f(gob) })
    } else {
        unsafe { Gob::new(gob).anim_run_count() }
    }
}

unsafe fn cstr_with_nul_bounded<'a>(p: *const u8, max_len: usize) -> &'a [u8] {
    if p.is_null() {
        return &[];
    }
    let mut n = 0usize;
    while n < max_len {
        let b = unsafe { *p.add(n) };
        n += 1;
        if b == 0 {
            break;
        }
    }
    unsafe { core::slice::from_raw_parts(p, n) }
}

fn rig_run_info(gob: isize, idx: i32, db: bool, v: &PoseDbVtable) -> Option<RunInfo> {
    if gob == 0 || idx < 0 {
        return None;
    }
    if db {
        let f = v.run_info?;
        let mut r = RunInfo::default();
        let mut denied = 0u8;
        let ok = unsafe {
            f(
                gob,
                idx,
                &mut r.rate,
                &mut r.time,
                &mut r.blend,
                &mut r.blend_time,
                &mut r.flags,
                &mut r.length,
                &mut r.id,
                &mut denied,
            )
        };
        if ok == 0 {
            return None;
        }
        r.denied = denied != 0;
        Some(r)
    } else {
        let n = unsafe { Gob::new(gob).anim_run_count() };
        if idx >= n {
            return None;
        }
        let runs = unsafe { Gob::new(gob).anim_runs() };
        if runs == 0 {
            return None;
        }
        let run_ptr = unsafe {
            core::ptr::read_unaligned(
                core::ptr::with_exposed_provenance::<isize>(runs as usize).add(idx as usize),
            )
        };
        if run_ptr == 0 {
            return None;
        }
        let r = AnimRun::new(run_ptr);
        let anim = unsafe { r.animation() };
        let (length, denied) = if anim.is_null() {
            (0.0, false)
        } else {
            let name = unsafe { cstr_with_nul_bounded(anim.name_ptr(), 64) };
            (unsafe { anim.length() }, is_denied_name(name))
        };
        Some(RunInfo {
            id: run_ptr as i64,
            rate: unsafe { r.rate() },
            time: unsafe { r.time() },
            blend: unsafe { r.blend() },
            blend_time: unsafe { r.blend_time() },
            flags: unsafe { r.flags() },
            length,
            denied,
        })
    }
}

fn rig_run_set_rate(gob: isize, idx: i32, rate: f32, db: bool, v: &PoseDbVtable) {
    if db {
        if let Some(f) = v.run_set_rate {
            unsafe { f(gob, idx, rate) };
        }
    } else {
        let runs = unsafe { Gob::new(gob).anim_runs() };
        if runs == 0 || idx < 0 {
            return;
        }
        let run_ptr = unsafe {
            core::ptr::read_unaligned(
                core::ptr::with_exposed_provenance::<isize>(runs as usize).add(idx as usize),
            )
        };
        if run_ptr != 0 {
            unsafe { AnimRun::new(run_ptr).set_rate(rate) };
        }
    }
}

fn rig_run_set_clock(
    gob: isize,
    idx: i32,
    set_time: bool,
    time: f32,
    set_blend: bool,
    blend: f32,
    blend_time: f32,
    db: bool,
    v: &PoseDbVtable,
) {
    if db {
        if let Some(f) = v.run_set_clock {
            unsafe { f(gob, idx, u8::from(set_time), time, u8::from(set_blend), blend, blend_time) };
        }
    } else {
        let runs = unsafe { Gob::new(gob).anim_runs() };
        if runs == 0 || idx < 0 {
            return;
        }
        let run_ptr = unsafe {
            core::ptr::read_unaligned(
                core::ptr::with_exposed_provenance::<isize>(runs as usize).add(idx as usize),
            )
        };
        if run_ptr == 0 {
            return;
        }
        let r = AnimRun::new(run_ptr);
        if set_time {
            unsafe { r.set_time(time) };
        }
        if set_blend {
            unsafe {
                r.set_blend(blend);
                r.set_blend_time(blend_time);
            }
        }
    }
}

fn rig_runs_same_name(
    gob_a: isize,
    idx_a: i32,
    gob_b: isize,
    idx_b: i32,
    db: bool,
    v: &PoseDbVtable,
) -> bool {
    if db {
        return v
            .run_same_name
            .is_some_and(|f| unsafe { f(gob_a, idx_a, gob_b, idx_b) != 0 });
    }
    let runs_a = unsafe { Gob::new(gob_a).anim_runs() };
    let runs_b = unsafe { Gob::new(gob_b).anim_runs() };
    if runs_a == 0 || runs_b == 0 || idx_a < 0 || idx_b < 0 {
        return false;
    }
    let pa = unsafe {
        core::ptr::read_unaligned(
            core::ptr::with_exposed_provenance::<isize>(runs_a as usize).add(idx_a as usize),
        )
    };
    let pb = unsafe {
        core::ptr::read_unaligned(
            core::ptr::with_exposed_provenance::<isize>(runs_b as usize).add(idx_b as usize),
        )
    };
    if pa == 0 || pb == 0 {
        return false;
    }
    let aa = unsafe { AnimRun::new(pa).animation() };
    let ab = unsafe { AnimRun::new(pb).animation() };
    if aa.is_null() || ab.is_null() {
        return false;
    }
    let p = aa.name_ptr();
    let q = ab.name_ptr();
    if p.is_null() || q.is_null() {
        return false;
    }
    for i in 0..64usize {
        let a = unsafe { *p.add(i) };
        let b = unsafe { *q.add(i) };
        if a != b {
            return false;
        }
        if a == 0 {
            return true;
        }
    }
    true
}

fn rig_gated(gob: isize, db: bool, v: &PoseDbVtable) -> bool {
    let n = rig_run_count(gob, db, v);
    let mut gated = false;
    for i in 0..n {
        if let Some(r) = rig_run_info(gob, i, db, v) {
            if r.denied {
                gated = true;
            }
        }
    }
    gated
}

fn find_bones_vanilla_rec(
    part: isize,
    rig: &[&[u8]; BONE_COUNT],
    bones: &mut [isize; BONE_COUNT],
    depth: usize,
) {
    if depth > MAX_DEPTH || part == 0 {
        return;
    }
    let node = unsafe { Part::new(part).node().ptr };
    if node != 0 {
        let name = unsafe {
            cstr_with_nul_bounded(crate::engine::engine_gen::views::MdlNode::new(node).name_ptr(), 32)
        };
        let bi = bone_index(name, rig);
        if bi >= 0 && bones[bi as usize] == 0 {
            bones[bi as usize] = part;
        }
    }
    let kids = unsafe { Part::new(part).children() };
    let n = unsafe { Part::new(part).child_count() };
    if kids != 0 && n > 0 {
        let base = core::ptr::with_exposed_provenance::<isize>(kids as usize);
        for i in 0..(n as usize) {
            let child = unsafe { core::ptr::read_unaligned(base.add(i)) };
            if child != 0 {
                find_bones_vanilla_rec(child, rig, bones, depth + 1);
            }
        }
    }
}

fn rig_find_bones(
    gob: isize,
    root: isize,
    owner: isize,
    db: bool,
    creatures: bool,
    v: &PoseDbVtable,
) -> [isize; BONE_COUNT] {
    let mut bones = [0isize; BONE_COUNT];
    if root == 0 {
        return bones;
    }
    let creature = if creatures {
        unsafe { Gob::new(gob).external_data() }
    } else {
        0
    };
    let row = if creature == 0 {
        -1
    } else {
        rig_map::appearance(creature)
    };
    let body = if owner != 0 { owner } else { gob };
    let rig = rig_map::rig_of(body, row, db);
    if db {
        if let Some(f) = v.find_bones {
            let ptrs: [*const u8; BONE_COUNT] = core::array::from_fn(|i| {
                if rig[i].is_empty() {
                    core::ptr::null()
                } else {
                    rig[i].as_ptr()
                }
            });
            unsafe { f(gob, ptrs.as_ptr(), bones.as_mut_ptr()) };
        }
    } else {
        let slices: [&[u8]; BONE_COUNT] = core::array::from_fn(|i| rig[i].as_slice());
        find_bones_vanilla_rec(root, &slices, &mut bones, 0);
    }
    bones
}

#[inline]
fn has_legs(bones: &[isize; BONE_COUNT]) -> bool {
    bones[0] != 0
        && bones[1] != 0
        && bones[2] != 0
        && bones[3] != 0
        && bones[4] != 0
        && bones[5] != 0
}

#[inline]
fn owner_of(gob: isize, creatures: bool) -> isize {
    if !creatures || gob == 0 {
        return 0;
    }
    let creature = unsafe { Gob::new(gob).external_data() };
    if creature == 0 {
        return 0;
    }
    let body = anim_bridge::gob_of_vanilla(creature);
    if body == gob { 0 } else { body }
}

/// Effective procedural pose radius for non-player creatures under crowd load:
/// holds `base` up to `POSE_CROWD_SOFT_START` area creatures and tightens smoothly
/// down to `min(base, POSE_CROWD_MIN_DIST)` by `POSE_CROWD_FULL_AT`.
#[inline]
fn effective_pose_distance(base: f32, creatures: i32) -> f32 {
    if !(base > 0.0) || creatures <= POSE_CROWD_SOFT_START {
        return base;
    }
    let min_d = if base < POSE_CROWD_MIN_DIST {
        base
    } else {
        POSE_CROWD_MIN_DIST
    };
    if creatures >= POSE_CROWD_FULL_AT {
        return min_d;
    }
    let t = (creatures - POSE_CROWD_SOFT_START) as f32
        / (POSE_CROWD_FULL_AT - POSE_CROWD_SOFT_START) as f32;
    base - t * (base - min_d)
}

/// Squared distance of the `max_active`-th closest non-player body seen in a pass,
/// or `f32::INFINITY` when the visible crowd fits within the budget. Pure.
fn rank_cutoff_dist_sq(dists_sq: &mut [f32], max_active: usize) -> f32 {
    if max_active == 0 {
        return 0.0;
    }
    if dists_sq.len() <= max_active {
        return f32::INFINITY;
    }
    let (_, nth, _) = dists_sq.select_nth_unstable_by(max_active - 1, f32::total_cmp);
    if nth.is_finite() && *nth >= 0.0 {
        *nth
    } else {
        f32::INFINITY
    }
}

/// Effective squared cutoff distance for a non-player body, combining the crowd-scaled
/// distance knob, the closest-N rank budget cutoff, and boundary hysteresis for active slots.
#[inline]
fn effective_pose_cutoff_sq(
    base_dist: f32,
    creatures: i32,
    rank_cutoff_sq: f32,
    active: bool,
) -> f32 {
    let dist_d = effective_pose_distance(base_dist, creatures);
    if !(dist_d > 0.0) {
        return 0.0;
    }
    let rank_clamped =
        rank_cutoff_sq.is_finite() && rank_cutoff_sq >= 0.0 && rank_cutoff_sq < dist_d * dist_d;
    let mut d = if rank_clamped {
        sqrt_f32(rank_cutoff_sq)
    } else {
        dist_d
    };
    if active {
        let hyst = if rank_clamped {
            clamp_f32(d * 0.2, 0.35, POSE_HYSTERESIS)
        } else {
            POSE_HYSTERESIS
        };
        d += hyst;
    }
    d * d
}

/// Records one non-player body's squared distance into the current rank window,
/// deduplicating by gob pointer so multi-frame windows never double-count one creature.
fn record_rank_body(st: &mut PoseState, gob: isize, dist_sq: f32) {
    if !dist_sq.is_finite() || dist_sq < 0.0 {
        return;
    }
    let n = st.rank_count;
    for i in 0..n {
        if st.rank_gobs[i] == gob {
            st.rank_dist_sq[i] = dist_sq;
            return;
        }
    }
    if n < POSE_RANK_CAP {
        st.rank_gobs[n] = gob;
        st.rank_dist_sq[n] = dist_sq;
        st.rank_count = n + 1;
    }
}

/// Removes a body from the current rank window (used when `db_after` discovers an
/// in-range creature has no legs so legless ambient/VFX bodies never claim a closest-N slot).
fn remove_rank_body(st: &mut PoseState, gob: isize) {
    let n = st.rank_count;
    for i in 0..n {
        if st.rank_gobs[i] == gob {
            let last = n - 1;
            st.rank_gobs[i] = st.rank_gobs[last];
            st.rank_dist_sq[i] = st.rank_dist_sq[last];
            st.rank_count = last;
            return;
        }
    }
}

/// Latches the closest-N rank distance cutoff once per ~33 ms window so both 1/1 and
/// rate-throttled 1/2 crowd bodies are sampled without single-frame parity wobble.
fn latch_rank_window(st: &mut PoseState, now: i64, freq: i64) {
    let rank_ticks = (freq / 30).max(1);
    if st.rank_at == 0 {
        st.rank_at = now;
    } else if now.saturating_sub(st.rank_at) > rank_ticks {
        st.rank_cutoff_sq = rank_cutoff_dist_sq(
            &mut st.rank_dist_sq[..st.rank_count],
            POSE_MAX_ACTIVE_BODIES,
        );
        st.rank_count = 0;
        st.rank_at = now;
    }
}

fn near_player(
    st: &mut PoseState,
    gob: isize,
    now: i64,
    record_body: bool,
    db: bool,
    v: &PoseDbVtable,
) -> bool {
    let cur_scene = scene_ray::world_scene();
    if cur_scene != st.rank_scene {
        st.rank_scene = cur_scene;
        st.rank_count = 0;
        st.rank_cutoff_sq = f32::INFINITY;
        st.rank_at = 0;
    }
    let freq = tick_frequency();
    let player_ticks = freq / 200;
    if now.saturating_sub(st.player_at) > player_ticks {
        st.player_at = now;
        let me = if anim_bridge::aim_ready() {
            camera::player_creature()
        } else {
            0
        };
        st.has_player = me != 0;
        st.player_gob = if me != 0 {
            anim_bridge::gob_of_vanilla(me)
        } else {
            0
        };
        st.crowd_count = if anim_bridge::aim_ready() {
            camera::area_creatures()
        } else {
            0
        };
        if st.has_player {
            let p = unsafe { CNWCObject::new(me).position() };
            st.player_pos = [p.x, p.y, p.z];
        } else {
            st.rank_count = 0;
            st.rank_cutoff_sq = f32::INFINITY;
        }
    }
    latch_rank_window(st, now, freq);
    if !st.has_player || (st.player_gob != 0 && gob == st.player_gob) {
        return true;
    }
    let pos = rig_position(gob, db, v);
    let dist_sq = v3_len_sq(v3_sub(pos, st.player_pos));
    if record_body {
        record_rank_body(st, gob, dist_sq);
    }
    let slot_idx = st.find(gob);
    let active = slot_idx.is_some_and(|si| {
        st.slots
            .as_deref()
            .is_some_and(|sl| sl[si].applied || sl[si].active)
    });
    let cutoff_sq = effective_pose_cutoff_sq(
        K_DISTANCE.f32_or(30.0),
        st.crowd_count,
        st.rank_cutoff_sq,
        active,
    );
    let pass = dist_sq <= cutoff_sq;
    if !pass {
        if let Some(si) = slot_idx {
            if let Some(sl) = st.slots.as_deref_mut() {
                sl[si].active = false;
            }
        }
    }
    pass
}

fn save_slot(
    s: &mut PoseSlot,
    root: isize,
    kids: &[isize],
    bones: &[isize; BONE_COUNT],
    db: bool,
    v: &PoseDbVtable,
) {
    s.root_pos = rig_pos(root, db, v);
    s.kid_count = kids.len().min(MAX_ROOT_CHILDREN);
    for i in 0..s.kid_count {
        s.kid_parts[i] = kids[i];
        s.kid_pos[i] = rig_pos(kids[i], db, v);
    }
    for i in 0..BONE_COUNT {
        s.parts[i] = bones[i];
        if bones[i] != 0 {
            s.rot_q[i] = rig_local(bones[i], db, v);
        }
    }
}

fn restore_slot(
    s: &mut PoseSlot,
    cur_kids: &[isize],
    bones: &[isize; BONE_COUNT],
    db: bool,
    v: &PoseDbVtable,
) {
    if rig_pos(s.root, db, v) != s.root_pos {
        rig_set_pos(s.root, s.root_pos, db, v);
    }
    for i in 0..s.kid_count {
        let kp = s.kid_parts[i];
        if kp != 0 && cur_kids.contains(&kp) && rig_pos(kp, db, v) != s.kid_pos[i] {
            rig_set_pos(kp, s.kid_pos[i], db, v);
        }
    }
    s.kid_count = 0;
    s.child_z = 0.0;
    for i in 0..BONE_COUNT {
        if bones[i] != 0 && bones[i] == s.parts[i] {
            rig_set_local(bones[i], s.rot_q[i], db, v);
        }
    }
}

fn restore_gob_slot(
    s: &mut PoseSlot,
    gob: isize,
    root: isize,
    bones: &[isize; BONE_COUNT],
    db: bool,
    v: &PoseDbVtable,
) {
    if !s.applied {
        return;
    }
    if s.root == root {
        let mut cur_kids = [0isize; MAX_ROOT_CHILDREN];
        let kids_slice: &[isize] = if s.kid_count > 0 {
            let (written, _) = rig_root_children(gob, root, &mut cur_kids, db, v);
            &cur_kids[..written]
        } else {
            &[]
        };
        restore_slot(s, kids_slice, bones, db, v);
    } else {
        s.kid_count = 0;
        s.child_z = 0.0;
    }
    s.applied = false;
}

/// Splits `p.body` into `(root_z, child_z)`: keeps node 0 (`"root"`) at `>= 0` above walkmesh
/// so root-attached ground effects never dip beneath the floor, while moving direct children
/// so the skeleton still reaches the full `p.body` height.
#[inline]
fn split_body_offset(body: f32, floor: f32, can_split: bool) -> (f32, f32) {
    if !can_split {
        (body, 0.0)
    } else {
        let root_z = max_f32(0.0, floor);
        (root_z, body - root_z)
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_body_offset(
    s: &mut PoseSlot,
    root: isize,
    root_l: [f32; 3],
    adj: [f32; 4],
    root_wq: [f32; 4],
    scale: f32,
    root_z: f32,
    child_z: f32,
    db: bool,
    v: &PoseDbVtable,
) {
    if abs_f32(root_z) >= FP_MIN_LIFT {
        let target = v3_add(root_l, quat_transform(q_conj(adj), [0.0, 0.0, root_z / scale]));
        if rig_pos(root, db, v) != target {
            rig_set_pos(root, target, db, v);
        }
    }
    if s.kid_count > 0 && abs_f32(child_z) >= FP_MIN_LIFT {
        let delta = quat_transform(q_conj(root_wq), [0.0, 0.0, child_z / scale]);
        for i in 0..s.kid_count {
            let target = v3_add(s.kid_pos[i], delta);
            if rig_pos(s.kid_parts[i], db, v) != target {
                rig_set_pos(s.kid_parts[i], target, db, v);
            }
        }
    }
    s.child_z = if s.kid_count > 0 { child_z } else { 0.0 };
}

fn apply_attach_child_z(
    root: isize,
    root_pos: [f32; 3],
    child_z: f32,
    attach_scale: f32,
    db: bool,
    v: &PoseDbVtable,
) {
    if root == 0 || !(attach_scale > 1e-4) {
        return;
    }
    let target = if abs_f32(child_z) < FP_MIN_LIFT {
        root_pos
    } else {
        let Some((_, wq)) = rig_world(root, db, v) else {
            return;
        };
        let adj = quat_mul(wq, q_conj(rig_local(root, db, v)));
        v3_add(
            root_pos,
            quat_transform(q_conj(adj), [0.0, 0.0, child_z / attach_scale]),
        )
    };
    if rig_pos(root, db, v) != target {
        rig_set_pos(root, target, db, v);
    }
}

fn queue_pending_attach(st: &mut PoseState, body: isize, gob: isize, slot: usize, now: i64, frame: i64) {
    let pending_ticks = tick_frequency() / 20;
    let mut n = st.pending_count;
    let mut i = n;
    while i > 0 {
        i -= 1;
        if st.pending[i].gob == gob || now.saturating_sub(st.pending[i].at) > pending_ticks {
            n -= 1;
            st.pending[i] = st.pending[n];
        }
    }
    if n < PENDING_COUNT {
        st.pending[n] = PendingAttach {
            body,
            gob,
            slot,
            at: now,
            frame,
        };
        n += 1;
    }
    st.pending_count = n;
}

/// Finish the attachments that animated before `body` in this `frame`. One queued in an earlier frame is dropped unread:
/// the game frees gobs between frames (an equipment change, an area load), and its cached parts would be written freed.
fn flush_pending_attachments(
    st: &mut PoseState,
    body: isize,
    bones: &[isize; BONE_COUNT],
    copy_bones: bool,
    db: bool,
    v: &PoseDbVtable,
    frame: i64,
) {
    if st.pending_count == 0 {
        return;
    }
    let body_child_z = st
        .find(body)
        .and_then(|si| {
            let b = &st.slots.as_deref().unwrap()[si];
            b.applied.then_some(b.child_z)
        })
        .unwrap_or(0.0);
    let now = monotonic_ticks();
    let pending_ticks = tick_frequency() / 20;
    let mut n = st.pending_count;
    let mut i = n;
    while i > 0 {
        i -= 1;
        let pend = st.pending[i];
        if pend.body != body {
            continue;
        }
        n -= 1;
        st.pending[i] = st.pending[n];
        if pend.frame != frame || now.saturating_sub(pend.at) > pending_ticks {
            continue;
        }
        let (s_gob, s_root, s_root_pos, s_applied, s_parts) = {
            let s = &st.slots.as_deref().unwrap()[pend.slot];
            (s.gob, s.root, s.root_pos, s.applied, s.parts)
        };
        if s_gob != pend.gob || !s_applied {
            continue;
        }
        if copy_bones {
            for k in 0..BONE_COUNT {
                if s_parts[k] != 0 && bones[k] != 0 {
                    rig_set_local(s_parts[k], rig_local(bones[k], db, v), db, v);
                }
            }
            st.followed += 1;
        }
        if s_root != 0 {
            if let Some(attach_scale) = rig_attached_to_root(pend.gob, body, db, v) {
                apply_attach_child_z(s_root, s_root_pos, body_child_z, attach_scale, db, v);
            }
        }
    }
    st.pending_count = n;
}

// ---- Per-module helpers inside Apply ----

fn stride_of(s: &PoseSlot) -> f32 {
    if gbool(&K_STRIDE) && (s.loco || s.shuffling) {
        s.rate_next
    } else {
        1.0
    }
}

fn stride_scale(s: &mut PoseSlot, gob: isize, f: f32, db: bool, v: &PoseDbVtable) {
    let n = rig_run_count(gob, db, v).min(TRACKED_RUNS as i32);
    let mut keep = [RunRate::default(); TRACKED_RUNS];
    let mut kept = 0usize;
    for i in 0..n {
        let Some(r) = rig_run_info(gob, i, db, v) else {
            continue;
        };
        let cur = r.rate;
        let mut base = cur;
        for k in 0..TRACKED_RUNS {
            if s.rates[k].id == r.id {
                if cur == s.rates[k].written {
                    base = s.rates[k].engine;
                }
                break;
            }
        }
        let want = base * f;
        if want != cur {
            rig_run_set_rate(gob, i, want, db, v);
        }
        keep[kept] = RunRate {
            id: r.id,
            engine: base,
            written: want,
        };
        kept += 1;
    }
    s.rates = keep;
}

#[inline]
fn has_warped_rates(rates: &[RunRate; TRACKED_RUNS]) -> bool {
    for r in rates {
        if r.id != 0 && r.written != r.engine {
            return true;
        }
    }
    false
}

fn reset_stride_rates(s: &mut PoseSlot, gob: isize, db: bool, v: &PoseDbVtable) {
    if has_warped_rates(&s.rates) {
        stride_scale(s, gob, 1.0, db, v);
    }
}

fn stride_pre(s: &mut PoseSlot, gob: isize, db: bool, v: &PoseDbVtable) {
    let f = stride_of(s);
    stride_scale(s, gob, f, db, v);
    if f != 1.0 {
        anim_bridge::stride_add_strided();
    }
}

fn stride_sync(
    gob: isize,
    body: isize,
    body_slot: Option<&PoseSlot>,
    f: f32,
    lead: f32,
    unwind: bool,
    db: bool,
    v: &PoseDbVtable,
) {
    let n = rig_run_count(gob, db, v);
    let bn = rig_run_count(body, db, v);
    if n <= 0 || bn <= 0 {
        return;
    }
    let phase = gbool(&K_SYNC_ATTACH);
    if !phase && f == 1.0 && !unwind {
        return;
    }
    for i in 0..n {
        let Some(r) = rig_run_info(gob, i, db, v) else {
            continue;
        };
        let mut match_idx = -1i32;
        if i < bn && rig_runs_same_name(gob, i, body, i, db, v) {
            match_idx = i;
        } else {
            for j in 0..bn {
                if j != i && rig_runs_same_name(gob, i, body, j, db, v) {
                    match_idx = j;
                    break;
                }
            }
        }
        if match_idx < 0 {
            continue;
        }
        let Some(br) = rig_run_info(body, match_idx, db, v) else {
            continue;
        };
        let mut rate = br.rate;
        if let Some(bs) = body_slot {
            for k in 0..TRACKED_RUNS {
                if bs.rates[k].id == br.id {
                    if rate == bs.rates[k].written {
                        rate = bs.rates[k].engine;
                    }
                    break;
                }
            }
        }
        let new_rate = rate * f;
        rig_run_set_rate(gob, i, new_rate, db, v);
        if !phase {
            continue;
        }
        if abs_f32(r.length - br.length) > 1e-3 {
            anim_bridge::stride_add_unlocked();
        }
        let nt = stride_locked_time(
            r.time,
            r.length,
            br.time,
            br.length,
            lead * new_rate,
            (r.flags & ANIM_RUN_LOOPING) != 0,
        );
        let sync_blend = ((r.flags ^ br.flags) & ANIM_RUN_FADING_OUT) == 0;
        rig_run_set_clock(gob, i, true, nt, sync_blend, br.blend, br.blend_time, db, v);
        anim_bridge::stride_add_synced();
    }
}

fn gait_driven(gob: isize, db: bool, v: &PoseDbVtable) -> Option<RunInfo> {
    let n = rig_run_count(gob, db, v);
    for i in (0..n).rev() {
        if let Some(r) = rig_run_info(gob, i, db, v) {
            if (r.flags & (ANIM_RUN_QUEUED | ANIM_RUN_FADING_OUT)) == 0 {
                return Some(r);
            }
        }
    }
    None
}

fn gait_read(s: &mut PoseSlot, creature: isize, gob: isize, anim: i32, tracked: bool, db: bool, v: &PoseDbVtable) {
    let seen = tracked && s.gait_seen;
    let was_anim = s.gait_anim;
    let was_factor = s.gait_factor;
    let was_speed = s.gait_speed;
    let was_moving = s.gait != GAIT_NONE;

    s.gait = GAIT_NONE;
    s.gait_speed = 0.0;
    s.gait_accel = 0.0;
    s.gait_phase = 0.0;
    s.gait_cycle = 0.0;
    s.gait_factor = 0.0;
    s.starting = false;
    s.gait_anim = anim;
    s.gait_seen = creature != 0;
    if creature == 0 {
        return;
    }
    let (valid, mode, speed, factor, ms) = anim_bridge::gait_read_creature(creature, anim);
    if !valid {
        return;
    }
    let driving = mode == cx_core::anim::legs::GAIT_DRIVING;
    s.gait = mode;
    s.gait_factor = factor;
    s.gait_speed = speed;
    s.gait_accel = if seen && was_moving {
        gait_accel(speed, was_speed, ms)
    } else {
        0.0
    };
    s.starting = seen
        && ((is_locomotion(anim) && !is_locomotion(was_anim))
            || (was_moving && !driving && factor >= GAIT_FLOOR && was_factor < GAIT_FLOOR));
    if let Some(run) = gait_driven(gob, db, v) {
        if run.length > 0.0 {
            s.gait_cycle = run.length;
            s.gait_phase = clamp_f32(run.time / run.length, 0.0, 1.0);
        }
    }
}

fn fp_stale(
    c: &mut FootCast,
    ankle: [f32; 3],
    ref_z: f32,
    scale: f32,
    snap: bool,
    dt: f32,
    force: bool,
) -> bool {
    c.age += dt;
    let ax = ankle[0];
    let ay = ankle[1];
    let mv = RECAST * scale;
    let dx = ax - c.at[0];
    let dy = ay - c.at[1];
    if !(force
        || snap
        || !c.valid
        || c.age > RECAST_AGE
        || dx * dx + dy * dy > mv * mv
        || abs_f32(ref_z - c.ref_z) > RECAST_HEIGHT * scale)
    {
        return false;
    }
    c.at = [ax, ay];
    c.ref_z = ref_z;
    c.age = 0.0;
    c.valid = true;
    c.slopes = 2;
    true
}

#[inline]
fn fp_sample(z: f32, ref_z: f32, max: f32) -> cx_core::anim::legs::FloorSample {
    let off = if z.is_nan() { 0.0 } else { z - ref_z };
    cx_core::anim::legs::FloorSample {
        hit: u8::from(!z.is_nan() && abs_f32(off) <= max),
        off,
    }
}

#[inline]
fn fp_cast_z(scene: isize, gob: isize, at: [f32; 3], ref_z: f32, max: f32) -> f32 {
    anim_bridge::foot_floor_offset(scene, gob, at, ref_z, max)
        .map_or(f32::NAN, |c| ref_z + c)
}

fn fp_sole(
    c: &mut FootCast,
    floor: &mut cx_core::anim::legs::FootFloor,
    scene: isize,
    gob: isize,
    ankle: [f32; 3],
    fwd: [f32; 3],
    swinging: bool,
    ref_z: f32,
    max: f32,
    scale: f32,
    tol: f32,
    snap: bool,
    dt: f32,
) {
    if fp_stale(c, ankle, ref_z, scale, snap, dt, !swinging && c.count == 1) {
        c.floor_z = fp_cast_z(scene, gob, ankle, ref_z, max);
        c.count = 1;
        if !swinging {
            c.toe_z = fp_cast_z(
                scene,
                gob,
                v3_add(ankle, v3_scale(fwd, TOE_REACH * scale)),
                ref_z,
                max,
            );
            c.count = 2;
            if foot_floor_disagree(fp_sample(c.floor_z, ref_z, max), fp_sample(c.toe_z, ref_z, max), tol)
            {
                c.heel_z = fp_cast_z(
                    scene,
                    gob,
                    v3_add(ankle, v3_scale(fwd, HEEL_REACH * scale)),
                    ref_z,
                    max,
                );
                c.count = 3;
            }
        }
    }
    floor_push(floor, fp_sample(c.floor_z, ref_z, max));
    if c.count > 1 {
        floor_push(floor, fp_sample(c.toe_z, ref_z, max));
    }
    if c.count > 2 {
        floor_push(floor, fp_sample(c.heel_z, ref_z, max));
    }
}

#[inline]
fn floor_push(floor: &mut cx_core::anim::legs::FootFloor, s: cx_core::anim::legs::FloorSample) {
    if (floor.count as usize) < cx_core::anim::legs::SAMPLES {
        floor.under[floor.count as usize] = s;
        floor.count += 1;
    }
}

fn fp_landing(
    cast: &mut FootCast,
    next: &cx_core::anim::legs::Ahead,
    scene: isize,
    gob: isize,
    ref_z: f32,
    max: f32,
    scale: f32,
    snap: bool,
    dt: f32,
) -> cx_core::anim::legs::FloorSample {
    if next.swing == 0 {
        return cx_core::anim::legs::FloorSample::default();
    }
    let ankle = [next.at[0], next.at[1], ref_z];
    if fp_stale(cast, ankle, ref_z, scale, snap, dt, false) {
        cast.floor_z = fp_cast_z(scene, gob, ankle, ref_z, max);
    }
    fp_sample(cast.floor_z, ref_z, max)
}

fn fp_slope(
    scene: isize,
    gob: isize,
    ankle: [f32; 3],
    dir: [f32; 3],
    hit: bool,
    z: f32,
    reach: f32,
    max_slope: f32,
) -> f32 {
    if !hit {
        return 0.0;
    }
    let at = v3_add(ankle, v3_scale(dir, reach));
    anim_bridge::foot_floor_offset(scene, gob, at, z, reach * max_slope)
        .map_or(0.0, |rise| clamp_f32(rise / reach, -max_slope, max_slope))
}

fn fp_cast(s: &mut PoseSlot, scene: isize, gob: isize, f: &mut LegFrame, p: &LegPose) {
    if !legs_placing(f) {
        return;
    }
    let ref_z = f.origin[2];
    let max = K_MAX.f32_or(0.5);
    let scale = f.scale;
    let tol = FOOT_AGREE * scale;
    fp_sole(
        &mut s.r_cast,
        &mut f.floor_r,
        scene,
        gob,
        p.foot_r,
        p.leg_fwd_h,
        p.ahead_r.swing != 0,
        ref_z,
        max,
        scale,
        tol,
        f.snap != 0,
        f.dt,
    );
    fp_sole(
        &mut s.l_cast,
        &mut f.floor_l,
        scene,
        gob,
        p.foot_l,
        p.leg_fwd_h,
        p.ahead_l.swing != 0,
        ref_z,
        max,
        scale,
        tol,
        f.snap != 0,
        f.dt,
    );
    f.floor_r.land = fp_landing(
        &mut s.next_r_cast,
        &p.ahead_r,
        scene,
        gob,
        ref_z,
        max,
        scale,
        f.snap != 0,
        f.dt,
    );
    f.floor_l.land = fp_landing(
        &mut s.next_l_cast,
        &p.ahead_l,
        scene,
        gob,
        ref_z,
        max,
        scale,
        f.snap != 0,
        f.dt,
    );
    if !legs_tilting(f) {
        return;
    }
    let (hr, tr, hl, tl) = legs_targets(f, p);
    let max_slope = f.knobs.max_slope;
    let reach = PROBE_REACH * scale;
    let phase = s.phase;
    s.phase = s.phase.wrapping_add(1);
    match phase & 3 {
        0 => {
            if s.r_cast.slopes > 0 {
                s.r_cast.slopes -= 1;
                f.floor_r.new_f = 1;
                f.floor_r.slope_f = fp_slope(scene, gob, p.foot_r, p.leg_fwd_h, hr, ref_z + tr, reach, max_slope);
            }
        }
        1 => {
            if s.r_cast.slopes > 0 {
                s.r_cast.slopes -= 1;
                f.floor_r.new_s = 1;
                f.floor_r.slope_s = fp_slope(scene, gob, p.foot_r, p.leg_right, hr, ref_z + tr, reach, max_slope);
            }
        }
        2 => {
            if s.l_cast.slopes > 0 {
                s.l_cast.slopes -= 1;
                f.floor_l.new_f = 1;
                f.floor_l.slope_f = fp_slope(scene, gob, p.foot_l, p.leg_fwd_h, hl, ref_z + tl, reach, max_slope);
            }
        }
        _ => {
            if s.l_cast.slopes > 0 {
                s.l_cast.slopes -= 1;
                f.floor_l.new_s = 1;
                f.floor_l.slope_s = fp_slope(scene, gob, p.foot_l, p.leg_right, hl, ref_z + tl, reach, max_slope);
            }
        }
    }
}

fn aim_pitch_unified(
    creature: isize,
    root_w: [f32; 3],
    hip: f32,
    scale: f32,
    db: bool,
    v: &PoseDbVtable,
) -> Option<f32> {
    if !anim_bridge::aim_ready() || creature == 0 {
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
        let g = anim_bridge::gob_of_vanilla(obj);
        let root = rig_root(g, db, v);
        if root != 0 {
            if let Some((pos, _)) = rig_world(root, db, v) {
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
    let raw = clamp_f32(
        atan2_f32(d[2], max_f32(flat, 0.3 * scale)),
        -cx_core::anim::upper::MAX_AIM,
        cx_core::anim::upper::MAX_AIM,
    );
    let mul = if anim == ATTACK_RANGED { 1.0 } else { cx_core::anim::upper::MELEE_AIM };
    anim_bridge::add_aimed();
    Some(raw * mul)
}

fn upper_step(
    s: &mut PoseSlot,
    creature: isize,
    root_w: [f32; 3],
    hip: f32,
    scale: f32,
    ground_speed: f32,
    gated: bool,
    snap: bool,
    dt: f32,
    db: bool,
    v: &PoseDbVtable,
) {
    let lean = gf32(&K_LEAN) / 100.0;
    let vlen = sqrt_f32(s.vel[0] * s.vel[0] + s.vel[1] * s.vel[1]);
    let travel = if vlen > MIN_TRAVEL {
        [
            (s.vel[0] * s.fwd[0] + s.vel[1] * s.fwd[1]) / vlen,
            (s.vel[0] * s.right[0] + s.vel[1] * s.right[1]) / vlen,
        ]
    } else {
        [0.0, 0.0]
    };
    let lean_t = if gated || !(lean > 0.0) {
        [0.0, 0.0]
    } else {
        let lt = upper_lean_target(ground_speed, s.path_rate, s.cue, s.slope, s.moving > 0.0, travel);
        [lt[0] * lean, lt[1] * lean]
    };
    let mut aim_t = s.aim_pitch;
    let mut aim_w = 0.0f32;
    if !gated && gbool(&K_AIM) && anim_bridge::aim_ready() && creature != 0 {
        if let Some(pitch) = aim_pitch_unified(creature, root_w, hip, scale, db, v) {
            aim_t = pitch;
            aim_w = 1.0;
        }
    }
    if snap {
        s.lean = lean_t;
        s.lean_v = [0.0, 0.0];
        s.aim_pitch = aim_t;
        s.aim_w = aim_w;
        s.aim_v = 0.0;
        s.aim_wv = 0.0;
        s.hit = [0.0, 0.0];
        s.hit_v = [0.0, 0.0];
    } else {
        if gbool(&K_MASS) {
            (s.lean, s.lean_v) = mass_chest(s.lean, s.lean_v, lean_t, dt);
        } else {
            (s.lean[0], s.lean_v[0]) = smooth_cd(s.lean[0], s.lean_v[0], lean_t[0], dt, LEAN_TIME);
            (s.lean[1], s.lean_v[1]) = smooth_cd(s.lean[1], s.lean_v[1], lean_t[1], dt, LEAN_TIME);
        }
        (s.aim_pitch, s.aim_v) = smooth_cd(s.aim_pitch, s.aim_v, aim_t, dt, AIM_TIME);
        (s.aim_w, s.aim_wv) = smooth_cd(s.aim_w, s.aim_wv, aim_w, dt, AIM_FADE);
        (s.hit[0], s.hit_v[0]) = wobble_cd(s.hit[0], s.hit_v[0], OMEGA, HIT_ZETA, dt);
        (s.hit[1], s.hit_v[1]) = wobble_cd(s.hit[1], s.hit_v[1], OMEGA, HIT_ZETA, dt);
        s.hit = clamp_hit_vec2(s.hit);
    }
}

fn look_chain(bones: &[isize; BONE_COUNT], db: bool, v: &PoseDbVtable) -> bool {
    let torso = bones[6];
    let neck = bones[7];
    let head = bones[8];
    torso != 0
        && neck != 0
        && head != 0
        && rig_parent(head, db, v) == neck
        && rig_parent(neck, db, v) == torso
}

fn look_step(
    s: &mut PoseSlot,
    bones: &[isize; BONE_COUNT],
    live: bool,
    snap: bool,
    dt: f32,
    db: bool,
    v: &PoseDbVtable,
) -> bool {
    if !look_chain(bones, db, v) {
        s.look = [0.0, 0.0];
        s.look_v = [0.0, 0.0];
        return false;
    }
    let mut target = [0.0f32; 2];
    if live {
        let (ok, yaw, pitch) = upper_look_excess(rig_local(bones[8], db, v));
        if ok {
            target = [yaw, pitch];
        }
    }
    if snap {
        s.look = target;
        s.look_v = [0.0, 0.0];
    } else {
        (s.look[0], s.look_v[0]) = smooth_cd(s.look[0], s.look_v[0], target[0], dt, LOOK_TIME);
        (s.look[1], s.look_v[1]) = smooth_cd(s.look[1], s.look_v[1], target[1], dt, LOOK_TIME);
    }
    s.look[0] * s.look[0] + s.look[1] * s.look[1] > 1e-8
}

fn follow_step(s: &mut PoseSlot, anim: i32, gated: bool, reset: bool, scale: f32, dt: f32) -> bool {
    let known = s.fix_known && !reset && dt > 0.0;
    s.fix_known = !reset;
    let fix_rate = if known {
        v3_scale(v3_sub(s.torso_fix, s.torso_fix_was), 1.0 / dt)
    } else {
        [0.0; 3]
    };
    s.torso_fix_was = s.torso_fix;
    s.torso_fix = [0.0; 3];
    let spin = [fix_rate[0], fix_rate[1], fix_rate[2] + s.path_rate];
    let mut write = false;
    let on = gbool(&K_FOLLOW);
    if !on && s.follow_w < FOLLOW_MIN_LAG {
        s.torso_spin = spin;
        s.arm_r = [0.0; 3];
        s.arm_rv = [0.0; 3];
        s.arm_l = [0.0; 3];
        s.arm_lv = [0.0; 3];
        s.follow_w = 0.0;
        s.follow_wv = 0.0;
    } else {
        let live = on && !gated && transition_movement(anim);
        let accel = [
            (-s.speed * s.path_rate) / scale,
            s.cue / scale,
            0.0,
        ];
        follow_advance(
            spin,
            accel,
            live,
            reset,
            dt,
            &mut s.torso_spin,
            &mut s.arm_r,
            &mut s.arm_rv,
            &mut s.arm_l,
            &mut s.arm_lv,
            &mut s.follow_w,
            &mut s.follow_wv,
        );
        write = s.follow_w > FOLLOW_MIN_LAG;
    }
    if !write || reset {
        s.head_known = false;
    }
    write
}

fn write_leg(
    thigh: isize,
    shin: isize,
    foot: isize,
    delta: [f32; 3],
    fwd: [f32; 3],
    tilt: [f32; 4],
    yaw: f32,
    db: bool,
    v: &PoseDbVtable,
) {
    let moves = v3_len_sq(delta) >= FP_MIN_LIFT * FP_MIN_LIFT;
    let turns = abs_f32(yaw) >= FP_MIN_LIFT;
    if !moves && !turns && tilt == QUAT_ID_XYZW {
        return;
    }
    let hip = rig_parent(thigh, db, v);
    if hip == 0 || rig_parent(shin, db, v) != thigh || rig_parent(foot, db, v) != shin {
        return;
    }
    let Some((k, mut qs)) = rig_world(shin, db, v) else {
        return;
    };
    let Some((a, qf)) = rig_world(foot, db, v) else {
        return;
    };
    if moves {
        let Some((_, qp)) = rig_world(hip, db, v) else {
            return;
        };
        let Some((h, qt)) = rig_world(thigh, db, v) else {
            return;
        };
        if let Some((r1, r2)) = two_bone_ik(h, k, a, v3_add(a, delta), fwd) {
            let qt2 = q_norm(quat_mul(r1, qt));
            qs = q_norm(quat_mul(r2, quat_mul(r1, qs)));
            rig_set_local(thigh, quat_mul(q_conj(qp), qt2), db, v);
            rig_set_local(shin, quat_mul(q_conj(qt2), qs), db, v);
        }
    }
    let mut tq = tilt;
    if turns {
        tq = quat_mul(tq, q_from_axis_angle([0.0, 0.0, 1.0], yaw));
    }
    rig_set_local(foot, quat_mul(q_conj(qs), quat_mul(tq, qf)), db, v);
}

fn write_diagonal(bones: &[isize; BONE_COUNT], turn: f32, db: bool, v: &PoseDbVtable) {
    let yaw = |part: isize, angle: f32| {
        let parent = if part == 0 { 0 } else { rig_parent(part, db, v) };
        if parent == 0 {
            return;
        }
        let Some((_, qp)) = rig_world(parent, db, v) else {
            return;
        };
        let Some((_, q)) = rig_world(part, db, v) else {
            return;
        };
        rig_set_local(
            part,
            quat_mul(q_conj(qp), quat_mul(q_from_axis_angle([0.0, 0.0, 1.0], angle), q)),
            db,
            v,
        );
    };
    yaw(bones[9], turn);
    yaw(bones[6], 0.2 * turn);
}

fn write_follow_arm(
    torso: isize,
    qt: [f32; 4],
    bicep: isize,
    forearm: isize,
    lag: [f32; 3],
    fwd_h: [f32; 3],
    right: [f32; 3],
    db: bool,
    v: &PoseDbVtable,
) {
    if bicep == 0 || rig_parent(bicep, db, v) != torso {
        return;
    }
    let r = follow_in_world(lag, fwd_h, right);
    let qb = q_norm(quat_mul(r, quat_mul(qt, rig_local(bicep, db, v))));
    rig_set_local(bicep, quat_mul(q_conj(qt), qb), db, v);
    if forearm != 0 && rig_parent(forearm, db, v) == bicep {
        let rf = follow_in_world(v3_scale(lag, FOLLOW_FORE_SHARE), fwd_h, right);
        let qf = q_norm(quat_mul(rf, quat_mul(qb, rig_local(forearm, db, v))));
        rig_set_local(forearm, quat_mul(q_conj(qb), qf), db, v);
    }
}

fn write_follow(
    s: &mut PoseSlot,
    bones: &[isize; BONE_COUNT],
    fwd_h: [f32; 3],
    right: [f32; 3],
    dt: f32,
    db: bool,
    v: &PoseDbVtable,
) {
    let torso = bones[6];
    if torso == 0 {
        return;
    }
    let Some((_, qt)) = rig_world(torso, db, v) else {
        return;
    };
    let w = clamp_f32(s.follow_w, 0.0, 1.0);
    write_follow_arm(
        torso,
        qt,
        bones[10],
        bones[11],
        v3_scale(s.arm_r, w),
        fwd_h,
        right,
        db,
        v,
    );
    write_follow_arm(
        torso,
        qt,
        bones[13],
        bones[14],
        v3_scale(s.arm_l, w),
        fwd_h,
        right,
        db,
        v,
    );
    let mut head = 0.0f32;
    let neck = bones[7];
    let head_p = bones[8];
    if neck != 0 && head_p != 0 && rig_parent(neck, db, v) == torso && rig_parent(head_p, db, v) == neck {
        let facing = q_from_axis_angle([0.0, 0.0, 1.0], atan2_f32(-fwd_h[0], fwd_h[1]));
        let qn = quat_mul(qt, rig_local(neck, db, v));
        let pose = quat_mul(q_conj(facing), quat_mul(qn, rig_local(head_p, db, v)));
        if !s.head_known {
            s.head_q = pose;
            s.head_v = [0.0; 3];
            s.head_known = true;
        }
        let lag = v3_scale(
            follow_steady(&mut s.head_q, &mut s.head_v, pose, dt),
            w * FOLLOW_STEADY_SHARE,
        );
        let r_h = quat_exp(quat_transform(facing, lag));
        let qh = q_norm(quat_mul(r_h, quat_mul(qn, rig_local(head_p, db, v))));
        rig_set_local(head_p, quat_mul(q_conj(qn), qh), db, v);
        head = v3_len(lag);
    }
    if max_f32(w * max_f32(v3_len(s.arm_r), v3_len(s.arm_l)), head) > FOLLOW_SHOWN_LAG {
        anim_bridge::add_follow_trailed();
    }
}

fn current_knobs(db: bool) -> LegKnobs {
    LegKnobs {
        stride: u8::from(gbool(&K_STRIDE) && db),
        foot_ik: u8::from(gbool(&K_FOOTIK)),
        max_slope: atan_tan_deg(K_TILT.f32_or(30.0)),
        lift: K_LIFT.f32_or(0.25),
        mass: u8::from(gbool(&K_MASS)),
        diagonal: u8::from(gbool(&K_DIAGONAL) && anim_bridge::diagonal_hooked()),
        pivot: u8::from(gbool(&K_PIVOT)),
    }
}

#[inline]
fn atan_tan_deg(deg: f32) -> f32 {
    let r = deg * DEG;
    sin_f32(r) / cos_f32(r)
}

#[allow(clippy::too_many_arguments)]
fn apply_gob(
    slot_idx: usize,
    gob: isize,
    root: isize,
    bones: &[isize; BONE_COUNT],
    scene: isize,
    dt: f32,
    db: bool,
    creatures: bool,
    v: &PoseDbVtable,
) -> (Option<isize>, Option<LegFrame>) {
    let scale = rig_scale(gob, db, v);
    if !(scale > 1e-4) {
        return (None, None);
    }
    let Some((root_w, root_wq)) = rig_world(root, db, v) else {
        return (None, None);
    };
    let root_l = rig_pos(root, db, v);
    let adj = quat_mul(root_wq, q_conj(rig_local(root, db, v)));
    let adj_pos = v3_sub(root_w, quat_transform(adj, v3_scale(root_l, scale)));
    let (_, fwd_h, right) = legs_axes(adj);
    let mut root_kids = [0isize; MAX_ROOT_CHILDREN];
    let (kid_written, kid_overflow) = rig_root_children(gob, root, &mut root_kids, db, v);
    let kids_slice: &[isize] = if !kid_overflow && kid_written > 0 {
        &root_kids[..kid_written]
    } else {
        &[]
    };
    let gated = rig_gated(gob, db, v);
    let creature = if creatures {
        unsafe { Gob::new(gob).external_data() }
    } else {
        0
    };
    let anim = if creature != 0 {
        unsafe { CNWCObject::new(creature).animation() as i32 }
    } else {
        0
    };

    let now = monotonic_ticks();
    let freq = tick_frequency();
    let track_ticks = freq / 10;

    let mut frame_for_gather;
    let mr;
    let ml;
    let gather_rates;
    let mut gather_seeded;
    let mut gather_plant;

    {
        let mut st = STATE.lock();
        if gated {
            st.gated += 1;
        }
        let s = &mut st.slots.as_deref_mut().unwrap()[slot_idx];
        let since = now.saturating_sub(s.stamp);
        s.stamp = now;
        let snap = s.root != root || v3_len_sq(v3_sub(adj_pos, s.last_pos)) > TELEPORT * TELEPORT;
        let moved = if snap {
            [0.0; 3]
        } else {
            v3_sub(adj_pos, s.last_pos)
        };
        let weight = foot_weight(&mut s.grade, &mut s.moving, moved, dt, scale);
        pose_motion(
            moved,
            fwd_h,
            snap,
            dt,
            &mut s.speed,
            &mut s.accel,
            &mut s.yaw,
            &mut s.yaw_rate,
            &mut s.slope,
            &mut s.path_rate,
            &mut s.travel_yaw,
            &mut s.travel_known,
            &mut s.vel,
        );
        s.last_pos = adj_pos;
        s.root = root;
        s.loco = !gated && s.moving > 0.0 && creature != 0 && is_locomotion(anim);
        s.shuffling = !gated && creature != 0 && cx_core::anim::legs::skating_is_shuffle(anim);
        s.fwd = fwd_h;
        s.right = right;
        let tracked = !snap && since < track_ticks;
        gait_read(s, creature, gob, anim, tracked, db, v);
        s.cue = weight_cue(s.gait, s.accel, s.gait_accel, !tracked, dt);
        let played = cx_core::anim::upper::diagonal_played(anim, s.swapped);
        let change = played != s.last_anim
            && is_locomotion(played)
            && is_locomotion(s.last_anim);
        s.last_anim = played;
        let blending = if gbool(&K_BLEND) && tracked {
            if change {
                s.blending = true;
                s.blend_t = 0.0;
                anim_bridge::add_transition_blend();
                s.src_q = s.out_q;
                s.src_spin = s.spin;
            }
            if s.blending {
                s.blend_t += dt;
                if s.blend_t >= cx_core::anim::legs::TRANSITION_BLEND_TIME {
                    s.blending = false;
                }
            }
            s.blending
        } else {
            s.blending = false;
            false
        };
        s.hips = bones[9] != 0;

        frame_for_gather = LegFrame {
            dt,
            snap: u8::from(snap),
            gated: u8::from(gated),
            tracked: u8::from(tracked),
            since: (since as f32) / (freq as f32),
            knobs: current_knobs(db),
            origin: adj_pos,
            facing: adj,
            fwd_h,
            right,
            scale,
            weight,
            cue: s.cue,
            rise: moved[2],
            vel: s.vel,
            anim,
            swapped: u8::from(s.swapped),
            hips: u8::from(s.hips),
            ..LegFrame::default()
        };

        let mut p = LegPose::default();
        legs_turn(&mut s.leg, &frame_for_gather, &mut p);
        let saved = blending || p.turned != 0;
        if saved {
            save_slot(s, root, kids_slice, bones, db, v);
        }
        let (tw, decay) = transition_step_params(s.blend_t, dt);
        for i in 0..BONE_COUNT {
            let bp = bones[i];
            let same = tracked && bp != 0 && s.out_parts[i] == bp;
            s.out_parts[i] = bp;
            if bp == 0 {
                continue;
            }
            let e = rig_local(bp, db, v);
            let (write, q) = transition_step_bone(
                blending,
                same,
                dt,
                tw,
                decay,
                e,
                &mut s.src_q[i],
                &mut s.src_spin[i],
                &mut s.out_q[i],
                &mut s.spin[i],
            );
            if write {
                rig_set_local(bp, q, db, v);
            }
        }
        if p.turned != 0 {
            write_diagonal(bones, p.turn, db, v);
            st.turned += 1;
        }
        let s = &mut st.slots.as_deref_mut().unwrap()[slot_idx];
        let (ra, _) = rig_world(bones[2], db, v).unwrap_or(([0.0; 3], QUAT_ID_XYZW));
        let (la, _) = rig_world(bones[5], db, v).unwrap_or(([0.0; 3], QUAT_ID_XYZW));
        let (rt, _) = rig_world(bones[0], db, v).unwrap_or(([0.0; 3], QUAT_ID_XYZW));
        let (lt, _) = rig_world(bones[3], db, v).unwrap_or(([0.0; 3], QUAT_ID_XYZW));
        frame_for_gather.r_ankle = ra;
        frame_for_gather.l_ankle = la;
        frame_for_gather.r_thigh = rt;
        frame_for_gather.l_thigh = lt;
        let to_model = q_conj(p.legs);
        mr = v3_scale(quat_transform(to_model, v3_sub(ra, adj_pos)), 1.0 / scale);
        ml = v3_scale(quat_transform(to_model, v3_sub(la, adj_pos)), 1.0 / scale);
        frame_for_gather.ground = if s.shuffling {
            anim_bridge::skating_speed_engine(creature, s.speed)
        } else if s.gait != GAIT_NONE {
            s.gait_speed
        } else {
            s.speed
        };
        frame_for_gather.loco = u8::from(s.loco);
        frame_for_gather.paced = u8::from(s.loco || s.shuffling);
        frame_for_gather.yaw_rate = s.yaw_rate;
        frame_for_gather.standing =
            u8::from(s.hips && s.moving <= 0.0 && !s.shuffling && transition_movement(anim) && !is_locomotion(anim));
        gather_rates = s.rates;
        gather_seeded = s.seeded;
        gather_plant = s.plant_clip;
        let settle_none = s.leg.settle_stage == cx_core::anim::legs::SETTLE_NONE;

        drop(st);

        if db
            && frame_for_gather.gated == 0
            && frame_for_gather.snap == 0
            && frame_for_gather.knobs.stride != 0
            && settle_none
        {
            if let Some(gather) = v.stride_gather {
                let mut walk = LegWalk::default();
                let mut matched = 0i32;
                let mut started = 0i32;
                unsafe {
                    gather(
                        gob,
                        bones.as_ptr(),
                        frame_for_gather.paced,
                        frame_for_gather.ground / scale,
                        mr.as_ptr(),
                        ml.as_ptr(),
                        gather_rates.as_ptr(),
                        &mut gather_seeded,
                        &mut gather_plant,
                        &mut walk,
                        &mut matched,
                        &mut started,
                    );
                }
                frame_for_gather.walk = walk;
                for _ in 0..matched {
                    anim_bridge::stride_warp_add_matched();
                }
                for _ in 0..started {
                    anim_bridge::stride_warp_add_started();
                }
            }
        } else {
            gather_plant = 0;
            gather_seeded = 0;
        }

        let mut st2 = STATE.lock();
        let s = &mut st2.slots.as_deref_mut().unwrap()[slot_idx];
        s.seeded = gather_seeded;
        s.plant_clip = gather_plant;

        if db
            && settle_wants(
                &s.leg,
                s.loco,
                frame_for_gather.standing != 0,
                s.yaw_rate,
            )
        {
            if let Some(stance_fn) = v.settle_stance {
                let mut sr = [0.0f32; 3];
                let mut sl = [0.0f32; 3];
                let has = unsafe {
                    stance_fn(
                        gob,
                        bones[2],
                        bones[5],
                        p.legs.as_ptr(),
                        adj_pos.as_ptr(),
                        scale,
                        sr.as_mut_ptr(),
                        sl.as_mut_ptr(),
                    )
                } != 0;
                frame_for_gather.has_stance = u8::from(has);
                frame_for_gather.stance_r = sr;
                frame_for_gather.stance_l = sl;
            }
        }
        frame_for_gather.fade = if let Some(run) = gait_driven(gob, db, v) {
            settle_fade(run.blend, run.blend_time, false)
        } else {
            0.0
        };

        let mut counters = cx_core::anim::legs::LegCounters::default();
        legs_stride(&mut s.leg, &frame_for_gather, &mut p, &mut counters);
        s.rate_next = p.rate_next;
        s.touchdown = p.touchdown != 0;
        s.unvoiced = p.unvoiced != 0;

        fp_cast(s, scene, gob, &mut frame_for_gather, &p);
        legs_place(&mut s.leg, &frame_for_gather, &mut p, &mut counters);
        anim_bridge::merge_leg_counters(&counters);

        let record_out = if gbool(&K_RECORD) && v.record_frame.is_some() {
            Some(frame_for_gather)
        } else {
            None
        };

        // Footfall decision
        let shown = creature != 0
            && (!crate::engine::builds::global().has_offset(LayoutId::ObjFadeAlpha)
                || unsafe { CNWCObject::new(creature).fade_alpha() > 0.0 });
        let stepping = anim_bridge::footfall_armed()
            && gbool(&K_FOOTSTEPS)
            && s.loco
            && s.unvoiced
            && frame_for_gather.snap == 0
            && shown;
        let play_footstep = if !stepping {
            s.since_step = FOOTFALL_MIN_GAP;
            None
        } else {
            let (ns, due) = footfall_due(s.since_step, s.touchdown, dt);
            s.since_step = ns;
            if due { Some(creature) } else { None }
        };

        let speed = s.speed;
        let snap_b = frame_for_gather.snap != 0;
        let tracked_b = frame_for_gather.tracked != 0;
        upper_step(
            s,
            creature,
            root_w,
            root_w[2] - adj_pos[2],
            scale,
            speed,
            gated,
            snap_b,
            dt,
            db,
            v,
        );
        let (torso_rot, neck_rot) = upper_rotations(s.lean, s.aim_pitch, s.aim_w, s.hit, gated);
        let upper = bones[6] != 0
            && torso_rot[0] * torso_rot[0]
                + torso_rot[1] * torso_rot[1]
                + neck_rot[0] * neck_rot[0]
                + neck_rot[1] * neck_rot[1]
                > 1e-8;
        let look = look_step(
            s,
            bones,
            !gated && gbool(&K_LOOK_BODY) && rig_looking_at(gob, db, v),
            snap_b,
            dt,
            db,
            v,
        );
        let follow = follow_step(s, anim, gated, !tracked_b, scale, dt);
        let (root_z, child_z) = split_body_offset(p.body, s.leg.floor, !kids_slice.is_empty());

        if !saved
            && abs_f32(root_z) < FP_MIN_LIFT
            && abs_f32(child_z) < FP_MIN_LIFT
            && p.ik == 0
            && !upper
            && !look
            && !follow
        {
            s.kid_count = 0;
            s.child_z = 0.0;
            return (play_footstep, record_out);
        }

        if !saved {
            save_slot(s, root, kids_slice, bones, db, v);
        }
        s.applied = true;
        s.active = true;

        apply_body_offset(
            s, root, root_l, adj, root_wq, scale, root_z, child_z, db, v,
        );
        if p.ik != 0 {
            write_leg(
                bones[0],
                bones[1],
                bones[2],
                p.delta_r,
                p.leg_fwd,
                p.tilt_r,
                p.yaw_r,
                db,
                v,
            );
            write_leg(
                bones[3],
                bones[4],
                bones[5],
                p.delta_l,
                p.leg_fwd,
                p.tilt_l,
                p.yaw_l,
                db,
                v,
            );
        }
        if look {
            let parent = rig_parent(bones[6], db, v);
            if parent != 0 {
                if let (Some((_, qp)), Some((_, qt)), Some((_, qn)), Some((_, qh))) = (
                    rig_world(parent, db, v),
                    rig_world(bones[6], db, v),
                    rig_world(bones[7], db, v),
                    rig_world(bones[8], db, v),
                ) {
                    let up = quat_transform(qn, [0.0, 0.0, 1.0]);
                    let side = quat_transform(qn, [1.0, 0.0, 0.0]);
                    let st_q = upper_turn_quat(up, side, s.look[0] * TORSO_YAW, s.look[1] * TORSO_PITCH);
                    let sn_q = upper_turn_quat(up, side, s.look[0] * NECK_YAW, s.look[1] * NECK_PITCH);
                    let qt2 = q_norm(quat_mul(st_q, qt));
                    let qn2 = q_norm(quat_mul(sn_q, quat_mul(st_q, qn)));
                    rig_set_local(bones[6], quat_mul(q_conj(qp), qt2), db, v);
                    rig_set_local(bones[7], quat_mul(q_conj(qt2), qn2), db, v);
                    rig_set_local(bones[8], quat_mul(q_conj(qn2), qh), db, v);
                    anim_bridge::add_looked();
                }
            }
        }
        if upper {
            let parent = rig_parent(bones[6], db, v);
            if parent != 0 {
                if let (Some((_, qp)), Some((_, qt))) =
                    (rig_world(parent, db, v), rig_world(bones[6], db, v))
                {
                    let has_neck = bones[7] != 0 && rig_parent(bones[7], db, v) == bones[6];
                    let qn = if has_neck {
                        rig_world(bones[7], db, v).map(|x| x.1)
                    } else {
                        None
                    };
                    let r = tip_quat(right, fwd_h, torso_rot[0], torso_rot[1]);
                    let qt2 = q_norm(quat_mul(r, qt));
                    rig_set_local(bones[6], quat_mul(q_conj(qp), qt2), db, v);
                    if let Some(qn_val) = qn {
                        let rn = tip_quat(right, fwd_h, neck_rot[0], neck_rot[1]);
                        rig_set_local(
                            bones[7],
                            quat_mul(q_conj(qt2), quat_mul(rn, quat_mul(r, qn_val))),
                            db,
                            v,
                        );
                    }
                }
            }
        }
        if bones[6] != 0 {
            s.torso_fix = quat_log(quat_mul(rig_local(bones[6], db, v), q_conj(s.out_q[TORSO_BONE])));
        }
        if follow {
            write_follow(s, bones, fwd_h, right, dt, db, v);
        }
        st2.gobs += 1;
        (play_footstep, record_out)
    }
}

fn post_apply_effects(
    gob: isize,
    play_footstep: Option<isize>,
    record_out: Option<LegFrame>,
    v: &PoseDbVtable,
) {
    if let Some(ref f) = record_out {
        if let Some(rec) = v.record_frame {
            unsafe { rec(gob, f) };
        }
    }
    if let Some(creature) = play_footstep {
        anim_bridge::play_footstep_for(creature);
    }
}

unsafe extern "C" fn on_gob_animate(gob: isize, dt: f32) {
    let Some(next) = (unsafe { read_slot::<fns::GobAnimateFn>(&ANIM_NEXT) }) else {
        return;
    };
    if !armed() || gob == 0 || unsafe { Gob::new(gob).external_type() != GOB_KIND_CREATURE } {
        unsafe { next(gob, dt) };
        return;
    }
    let t0 = monotonic_ticks();
    let v = *DB_VTBL.lock();
    let creatures = CREATURES.load(Ordering::Acquire);
    let root = rig_root(gob, false, &v);
    let body = owner_of(gob, creatures);
    let bones = rig_find_bones(gob, root, body, false, creatures, &v);
    let found = has_legs(&bones);

    if body != 0 {
        let mut attach_slot = None;
        let copy = {
            let mut st = STATE.lock();
            let mut was_applied = false;
            if let Some(slot_idx) = st.find(gob) {
                let s = &mut st.slots.as_deref_mut().unwrap()[slot_idx];
                was_applied = s.applied;
                restore_gob_slot(s, gob, root, &bones, false, &v);
                attach_slot = Some(slot_idx);
            }
            let bs = st.find(body);
            let body_active = any_on()
                && rig_in_view(body, false, &v)
                && near_player(&mut st, body, t0, false, false, &v);
            if body_active || was_applied {
                let mult = if body_active {
                    bs.map_or(1.0, |i| stride_of(&st.slots.as_deref().unwrap()[i]))
                } else {
                    1.0
                };
                let body_slot = bs.map(|i| st.slots.as_deref().unwrap()[i]);
                stride_sync(gob, body, body_slot.as_ref(), mult, 0.0, !body_active, false, &v);
            }
            let copy = root != 0 && body_active && (gbool(&K_SYNC_ATTACH) || bs.is_some());
            if attach_slot.is_none() && copy {
                let freq = tick_frequency();
                attach_slot = st.claim(gob, t0, freq * 30);
            }
            copy
        };
        let t1 = monotonic_ticks();
        unsafe { next(gob, dt) };
        let t2 = monotonic_ticks();
        if copy {
            if let Some(slot_idx) = attach_slot {
                let now = t2;
                let mut st = STATE.lock();
                let root_pos = {
                    let s = &mut st.slots.as_deref_mut().unwrap()[slot_idx];
                    s.stamp = now;
                    save_slot(s, root, &[], &bones, false, &v);
                    s.root = root;
                    s.applied = true;
                    s.root_pos
                };
                let body_child_z = st
                    .find(body)
                    .and_then(|bi| {
                        let b = &st.slots.as_deref().unwrap()[bi];
                        b.applied.then_some(b.child_z)
                    })
                    .unwrap_or(0.0);
                if let Some(attach_scale) = rig_attached_to_root(gob, body, false, &v) {
                    apply_attach_child_z(root, root_pos, body_child_z, attach_scale, false, &v);
                }
                queue_pending_attach(&mut st, body, gob, slot_idx, now, current_frame());
            }
        }
        let t3 = monotonic_ticks();
        STATE.lock().ticks += (t1 - t0) + (t3 - t2);
        return;
    }

    let (should_correct, slot_idx) = {
        let mut st = STATE.lock();
        let slot_idx = st.find(gob);
        if let Some(si) = slot_idx {
            let s = &mut st.slots.as_deref_mut().unwrap()[si];
            restore_gob_slot(s, gob, root, &bones, false, &v);
        }
        let in_range = found
            && any_on()
            && rig_in_view(gob, false, &v)
            && near_player(&mut st, gob, t0, true, false, &v);
        if let Some(si) = slot_idx {
            let s = &mut st.slots.as_deref_mut().unwrap()[si];
            if in_range {
                if s.root == root {
                    stride_pre(s, gob, false, &v);
                }
            } else {
                s.active = false;
                reset_stride_rates(s, gob, false, &v);
            }
        }
        (in_range, slot_idx)
    };

    let t1 = monotonic_ticks();
    unsafe { next(gob, dt) };
    let t2 = monotonic_ticks();

    if should_correct && any_on() {
        let scene = scene_ray::world_scene();
        if scene != 0 && rig_in_scene(gob, scene, false, &v) {
            let claim_idx = match slot_idx {
                Some(si) => Some(si),
                None => {
                    let freq = tick_frequency();
                    let c = STATE.lock().claim(gob, t2, freq * 30);
                    if c.is_none() {
                        STATE.lock().no_slot += 1;
                    }
                    c
                }
            };
            if let Some(si) = claim_idx {
                let (play_fs, rec_out) =
                    apply_gob(si, gob, root, &bones, scene, dt, false, creatures, &v);
                post_apply_effects(gob, play_fs, rec_out, &v);
            }
        }
    }

    {
        let mut st = STATE.lock();
        flush_pending_attachments(&mut st, gob, &bones, true, false, &v, current_frame());
        let t3 = monotonic_ticks();
        st.ticks += (t1 - t0) + (t3 - t2);
    }
}

pub fn db_before(obj_id: u32, dt: f32) -> bool {
    if !armed() {
        return false;
    }
    let v = *DB_VTBL.lock();
    let Some(obj_shell) = v.object_shell else {
        return false;
    };
    let gob = unsafe { obj_shell(obj_id) };
    if gob == 0 || unsafe { Gob::new(gob).external_type() != GOB_KIND_CREATURE } {
        return false;
    }
    let t0 = monotonic_ticks();
    let creatures = CREATURES.load(Ordering::Acquire);
    let root = rig_root(gob, true, &v);
    let body = owner_of(gob, creatures);
    {
        let mut st = STATE.lock();
        let slot_idx = st.find(gob);
        if body != 0 {
            let mut was_applied = false;
            if let Some(si) = slot_idx {
                let s = &mut st.slots.as_deref_mut().unwrap()[si];
                was_applied = s.applied;
                if was_applied {
                    let bones = rig_find_bones(gob, root, body, true, creatures, &v);
                    restore_gob_slot(s, gob, root, &bones, true, &v);
                }
            }
            let body_active = any_on()
                && rig_in_view(body, true, &v)
                && near_player(&mut st, body, t0, false, true, &v);
            if body_active || was_applied {
                let bs = st.find(body);
                let mult = if body_active {
                    bs.map_or(1.0, |i| stride_of(&st.slots.as_deref().unwrap()[i]))
                } else {
                    1.0
                };
                let body_slot = bs.map(|i| st.slots.as_deref().unwrap()[i]);
                stride_sync(gob, body, body_slot.as_ref(), mult, dt, !body_active, true, &v);
            }
        } else if let Some(si) = slot_idx {
            let was_applied = st.slots.as_deref().unwrap()[si].applied;
            if was_applied {
                let bones = rig_find_bones(gob, root, 0, true, creatures, &v);
                {
                    let s = &mut st.slots.as_deref_mut().unwrap()[si];
                    restore_gob_slot(s, gob, root, &bones, true, &v);
                }
                let in_range = any_on()
                    && has_legs(&bones)
                    && rig_in_view(gob, true, &v)
                    && near_player(&mut st, gob, t0, false, true, &v);
                let s = &mut st.slots.as_deref_mut().unwrap()[si];
                if in_range {
                    if s.root == root {
                        stride_pre(s, gob, true, &v);
                    }
                } else {
                    s.active = false;
                    reset_stride_rates(s, gob, true, &v);
                }
            } else {
                let in_range = any_on()
                    && rig_in_view(gob, true, &v)
                    && near_player(&mut st, gob, t0, false, true, &v);
                if in_range {
                    let bones = rig_find_bones(gob, root, 0, true, creatures, &v);
                    let s = &mut st.slots.as_deref_mut().unwrap()[si];
                    if has_legs(&bones) {
                        if s.root == root {
                            stride_pre(s, gob, true, &v);
                        }
                    } else {
                        s.active = false;
                        reset_stride_rates(s, gob, true, &v);
                    }
                } else {
                    let s = &mut st.slots.as_deref_mut().unwrap()[si];
                    s.active = false;
                    reset_stride_rates(s, gob, true, &v);
                }
            }
        }
        st.ticks += monotonic_ticks() - t0;
    }
    v.take_wrote.is_some_and(|f| unsafe { f() != 0 })
}

pub fn db_after(obj_id: u32, dt: f32) -> bool {
    if !armed() {
        return false;
    }
    let v = *DB_VTBL.lock();
    let Some(obj_shell) = v.object_shell else {
        return false;
    };
    let gob = unsafe { obj_shell(obj_id) };
    if gob == 0 || unsafe { Gob::new(gob).external_type() != GOB_KIND_CREATURE } {
        return false;
    }
    let t0 = monotonic_ticks();
    let creatures = CREATURES.load(Ordering::Acquire);
    let root = rig_root(gob, true, &v);
    let body = owner_of(gob, creatures);
    if body != 0 {
        let mut st = STATE.lock();
        let tracked = st.find(body).is_some();
        let copy = root != 0
            && any_on()
            && (gbool(&K_SYNC_ATTACH) || tracked)
            && rig_in_view(body, true, &v)
            && near_player(&mut st, body, t0, false, true, &v);
        if copy {
            let bones = rig_find_bones(gob, root, body, true, creatures, &v);
            let slot_idx = match st.find(gob) {
                Some(si) => Some(si),
                None => {
                    let freq = tick_frequency();
                    st.claim(gob, t0, freq * 30)
                }
            };
            if let Some(si) = slot_idx {
                let now = monotonic_ticks();
                let root_pos = {
                    let s = &mut st.slots.as_deref_mut().unwrap()[si];
                    s.stamp = now;
                    save_slot(s, root, &[], &bones, true, &v);
                    s.root = root;
                    s.applied = true;
                    s.root_pos
                };
                let broot = rig_root(body, true, &v);
                let from = rig_find_bones(body, broot, 0, true, creatures, &v);
                for k in 0..BONE_COUNT {
                    if bones[k] != 0 && from[k] != 0 {
                        rig_set_local(bones[k], rig_local(from[k], true, &v), true, &v);
                    }
                }
                st.followed += 1;
                let body_child_z = st
                    .find(body)
                    .and_then(|bi| {
                        let b = &st.slots.as_deref().unwrap()[bi];
                        b.applied.then_some(b.child_z)
                    })
                    .unwrap_or(0.0);
                if let Some(attach_scale) = rig_attached_to_root(gob, body, true, &v) {
                    apply_attach_child_z(root, root_pos, body_child_z, attach_scale, true, &v);
                    queue_pending_attach(&mut st, body, gob, si, now, current_frame());
                }
            }
        }
        st.ticks += monotonic_ticks() - t0;
    } else {
        let mut bones_opt: Option<[isize; BONE_COUNT]> = None;
        let scene = scene_ray::world_scene();
        if any_on() && scene != 0 && rig_in_view(gob, true, &v) && rig_in_scene(gob, scene, true, &v) {
            let in_range = {
                let mut st = STATE.lock();
                near_player(&mut st, gob, t0, true, true, &v)
            };
            if in_range {
                let bones = rig_find_bones(gob, root, 0, true, creatures, &v);
                if has_legs(&bones) {
                    let si = {
                        let mut st = STATE.lock();
                        match st.find(gob) {
                            Some(si) => Some(si),
                            None => {
                                let freq = tick_frequency();
                                let c = st.claim(gob, t0, freq * 30);
                                if c.is_none() {
                                    st.no_slot += 1;
                                }
                                c
                            }
                        }
                    };
                    if let Some(idx) = si {
                        let (play_fs, rec_out) =
                            apply_gob(idx, gob, root, &bones, scene, dt, true, creatures, &v);
                        post_apply_effects(gob, play_fs, rec_out, &v);
                    }
                } else {
                    remove_rank_body(&mut STATE.lock(), gob);
                }
                bones_opt = Some(bones);
            }
        }
        let mut st = STATE.lock();
        if st.pending_count > 0 {
            let bones = bones_opt.unwrap_or_else(|| rig_find_bones(gob, root, 0, true, creatures, &v));
            flush_pending_attachments(&mut st, gob, &bones, false, true, &v, current_frame());
        }
        st.ticks += monotonic_ticks() - t0;
    }
    v.take_wrote.is_some_and(|f| unsafe { f() != 0 })
}

pub fn swaps(gob: isize) -> bool {
    if !armed() || gob == 0 {
        return false;
    }
    let now = monotonic_ticks();
    let fresh = tick_frequency() / 4;
    let mut st = STATE.lock();
    let Some(si) = st.find(gob) else {
        return false;
    };
    let s = &mut st.slots.as_deref_mut().unwrap()[si];
    s.swapped = gbool(&K_DIAGONAL) && s.hips && now.saturating_sub(s.stamp) < fresh;
    s.swapped
}

pub fn kick(gob: isize, push: [f32; 3], peak: f32) {
    if !armed() || gob == 0 {
        return;
    }
    let mut st = STATE.lock();
    let Some(si) = st.find(gob) else {
        return;
    };
    let s = &mut st.slots.as_deref_mut().unwrap()[si];
    let v = cx_core::anim::upper::upper_launch(push, s.fwd, s.right, peak);
    s.hit_v[0] += v[0];
    s.hit_v[1] += v[1];
}

pub fn kick_creature(creature: isize, push: [f32; 3], peak: f32) -> bool {
    if !armed() || creature == 0 {
        return false;
    }
    let gob = anim_bridge::gob_of_vanilla(creature);
    if gob == 0 {
        return false;
    }
    kick(gob, push, peak);
    true
}

pub fn stats(frames: i32, walks: i32, others: i32) -> String {
    if !armed() || frames <= 0 {
        return String::new();
    }
    let f = frames as f32;
    let (gobs, gated, no_slot, followed, turned, ticks) = {
        let mut st = STATE.lock();
        let res = (st.gobs, st.gated, st.no_slot, st.followed, st.turned, st.ticks);
        st.gobs = 0;
        st.gated = 0;
        st.no_slot = 0;
        st.followed = 0;
        st.turned = 0;
        st.ticks = 0;
        res
    };
    let freq = tick_frequency().max(1) as f64;
    let ms_per_f = (ticks as f64 * 1000.0 / freq) / (frames as f64);
    let (strided, synced, unlocked) = anim_bridge::stride_period_take(frames);
    let warp_line = anim_bridge::stride_warp_period_take(frames, walks, others);
    let rays = anim_bridge::fp_rays();
    let tile = anim_bridge::fp_tile();
    let placeable = anim_bridge::fp_placeable();
    let stairs = anim_bridge::fp_stairs();
    let looked = anim_bridge::looked_count();
    let trailed = anim_bridge::follow_trailed();
    let aimed = anim_bridge::aimed_count();
    let loaded = anim_bridge::mass_loaded();
    let hits = anim_bridge::hits_count();
    let steps = anim_bridge::footfall_steps();
    let swapped = anim_bridge::diagonal_swapped_count();
    let blends = anim_bridge::transition_blends();
    let settle_steps = anim_bridge::settle_steps();

    anim_bridge::set_fp_rays(0);
    anim_bridge::set_fp_tile(0);
    anim_bridge::set_fp_placeable(0);
    anim_bridge::set_fp_stairs(0);
    anim_bridge::set_looked_count(0);
    anim_bridge::set_follow_trailed(0);
    anim_bridge::set_aimed_count(0);
    anim_bridge::set_mass_loaded(0);
    anim_bridge::set_hits_count(0);
    anim_bridge::set_footfall_steps(0);
    anim_bridge::set_diagonal_swapped(0);
    anim_bridge::set_transition_blends(0);
    anim_bridge::set_settle_steps(0);

    format!(
        "pose {:.2} ms/f, {:.1} gobs/f, {:.1} rays/f, hits {:.1} tile + {:.1} placeable/f, refused {:.1} gated + {:.1} no slot/f, {:.1} on stairs/f, {:.1} strided, {}, {:.1} attachment runs synced ({:.1}/f on their own clock, another length) + {:.1} attachments posed/f, {:.1} looking/f, {:.1} trailing/f, {:.1} aiming/f, {:.1} pelvis loaded/f, {} flinches, {} footsteps on contact, {:.1} turned into a diagonal/f + {} diagonal names swapped, {} movement changes blended, {} settle steps",
        ms_per_f,
        gobs as f32 / f,
        rays as f32 / f,
        tile as f32 / f,
        placeable as f32 / f,
        gated as f32 / f,
        no_slot as f32 / f,
        stairs as f32 / f,
        strided,
        warp_line,
        synced,
        unlocked,
        followed as f32 / f,
        looked as f32 / f,
        trailed as f32 / f,
        aimed as f32 / f,
        loaded as f32 / f,
        hits,
        steps,
        turned as f32 / f,
        swapped,
        blends,
        settle_steps,
    )
}

#[inline]
pub fn report() -> &'static str {
    if armed() {
        "pose layer on"
    } else {
        "pose layer unhooked"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicI32, AtomicU32};

    #[test]
    fn stride_sync_uses_body_run_id_not_attachment_run_id() {
        static SET_RATE_CALLS: AtomicI32 = AtomicI32::new(0);
        static WRITTEN_RATE_BITS: AtomicU32 = AtomicU32::new(0);

        const GOB_ATTACH: isize = 0x101;
        const GOB_BODY: isize = 0x202;
        const ATTACH_RUN_ID: i64 = 9001;
        const BODY_RUN_ID: i64 = 4004;

        unsafe extern "C" fn fake_run_count(_gob: isize) -> i32 {
            1
        }
        unsafe extern "C" fn fake_runs_same_name(
            _a: isize,
            _ai: i32,
            _b: isize,
            _bi: i32,
        ) -> u8 {
            1
        }
        unsafe extern "C" fn fake_run_info(
            gob: isize,
            idx: i32,
            out_rate: *mut f32,
            out_time: *mut f32,
            out_blend: *mut f32,
            out_blend_time: *mut f32,
            out_flags: *mut u32,
            out_length: *mut f32,
            out_id: *mut i64,
            out_denied: *mut u8,
        ) -> u8 {
            if idx != 0 {
                return 0;
            }
            unsafe {
                *out_rate = 1.5;
                *out_time = 0.2;
                *out_blend = 1.0;
                *out_blend_time = 0.0;
                *out_flags = ANIM_RUN_LOOPING;
                *out_length = 1.0;
                *out_id = if gob == GOB_BODY { BODY_RUN_ID } else { ATTACH_RUN_ID };
                *out_denied = 0;
            }
            1
        }
        unsafe extern "C" fn fake_run_set_rate(_gob: isize, _idx: i32, rate: f32) {
            WRITTEN_RATE_BITS.store(rate.to_bits(), Ordering::Release);
            SET_RATE_CALLS.fetch_add(1, Ordering::Relaxed);
        }

        SET_RATE_CALLS.store(0, Ordering::Release);
        WRITTEN_RATE_BITS.store(0, Ordering::Release);

        let mut v = PoseDbVtable::default();
        v.run_count = Some(fake_run_count);
        v.run_same_name = Some(fake_runs_same_name);
        v.run_info = Some(fake_run_info);
        v.run_set_rate = Some(fake_run_set_rate);

        let mut body_slot = PoseSlot::default();
        body_slot.rates[0] = RunRate {
            id: BODY_RUN_ID,
            engine: 1.0,
            written: 1.5,
        };

        stride_sync(GOB_ATTACH, GOB_BODY, Some(&body_slot), 1.5, 0.0, false, true, &v);

        assert_eq!(SET_RATE_CALLS.load(Ordering::Acquire), 1);
        let rate = f32::from_bits(WRITTEN_RATE_BITS.load(Ordering::Acquire));
        assert!((rate - 1.5).abs() < 1e-6, "expected 1.5, got {rate}");
    }

    #[test]
    fn cstr_with_nul_bounded_preserves_nul_without_overread() {
        #[repr(C)]
        struct FakeNodeName {
            name: [u8; 32],
            guard_non_zero: [u8; 16],
        }
        let mut fake = FakeNodeName {
            name: [b'A'; 32],
            guard_non_zero: [0x5Au8; 16],
        };
        fake.name[..8].copy_from_slice(b"Torso_G\0");

        let slice = unsafe { cstr_with_nul_bounded(fake.name.as_ptr(), 32) };
        assert_eq!(slice, b"Torso_G\0");

        let stock: [&[u8]; BONE_COUNT] = core::array::from_fn(|i| {
            rig_map::STOCK_NAMES[i].as_bytes()
        });
        let mut terminated: [Vec<u8>; BONE_COUNT] = core::array::from_fn(|i| {
            let mut v = stock[i].to_vec();
            v.push(0);
            v
        });
        let refs: [&[u8]; BONE_COUNT] = core::array::from_fn(|i| terminated[i].as_slice());
        assert_eq!(bone_index(slice, &refs), TORSO_BONE as i32);
        let _ = &mut terminated;

        // Unterminated 32-byte name must stop cleanly at index 32 without touching `guard_non_zero`.
        fake.name[..32].copy_from_slice(b"sitloop_without_nul_terminator_x");
        let bounded = unsafe { cstr_with_nul_bounded(fake.name.as_ptr(), 32) };
        assert_eq!(bounded.len(), 32);
        assert!(is_denied_name(bounded));
    }

    fn v3_approx(a: [f32; 3], b: [f32; 3], eps: f32) -> bool {
        abs_f32(a[0] - b[0]) < eps && abs_f32(a[1] - b[1]) < eps && abs_f32(a[2] - b[2]) < eps
    }

    #[test]
    fn split_body_offset_keeps_root_at_or_above_walkmesh() {
        let (rz, cz) = split_body_offset(-0.06, 0.0, true);
        assert!((rz - 0.0).abs() < 1e-6 && (cz - (-0.06)).abs() < 1e-6);

        let (rz, cz) = split_body_offset(0.015, 0.0, true);
        assert!((rz - 0.0).abs() < 1e-6 && (cz - 0.015).abs() < 1e-6);

        let (rz, cz) = split_body_offset(-0.14, -0.10, true);
        assert!((rz - 0.0).abs() < 1e-6 && (cz - (-0.14)).abs() < 1e-6);

        let (rz, cz) = split_body_offset(0.09, 0.15, true);
        assert!((rz - 0.15).abs() < 1e-6 && (cz - (-0.06)).abs() < 1e-6);

        let (rz, cz) = split_body_offset(0.16, 0.15, true);
        assert!((rz - 0.15).abs() < 1e-6 && (cz - 0.01).abs() < 1e-6);

        let (rz, cz) = split_body_offset(-0.06, 0.15, false);
        assert!((rz - (-0.06)).abs() < 1e-6 && (cz - 0.0).abs() < 1e-6);
    }

    #[test]
    fn apply_body_offset_and_restore_moves_root_children_not_root_on_dip() {
        const PART_ROOT: isize = 100;
        const PART_KID_A: isize = 101;
        const PART_KID_B: isize = 102;
        const SCALE: f32 = 1.5;

        #[derive(Clone, Copy)]
        struct RigMem {
            root_pos: [f32; 3],
            kid_a_pos: [f32; 3],
            kid_b_pos: [f32; 3],
            root_local_q: [f32; 4],
            adj_q: [f32; 4],
        }

        static RIG: SpinMutex<RigMem> = SpinMutex::new(RigMem {
            root_pos: [0.0; 3],
            kid_a_pos: [0.1, 0.0, 1.0],
            kid_b_pos: [-0.1, 0.0, 1.0],
            root_local_q: QUAT_ID_XYZW,
            adj_q: QUAT_ID_XYZW,
        });

        unsafe extern "C" fn fake_pos(part: isize, out3: *mut f32) {
            let r = RIG.lock();
            let v = match part {
                PART_ROOT => r.root_pos,
                PART_KID_A => r.kid_a_pos,
                PART_KID_B => r.kid_b_pos,
                _ => [0.0; 3],
            };
            unsafe {
                *out3 = v[0];
                *out3.add(1) = v[1];
                *out3.add(2) = v[2];
            }
        }
        unsafe extern "C" fn fake_set_pos(part: isize, pos3: *const f32) {
            let v = unsafe { [*pos3, *pos3.add(1), *pos3.add(2)] };
            let mut r = RIG.lock();
            match part {
                PART_ROOT => r.root_pos = v,
                PART_KID_A => r.kid_a_pos = v,
                PART_KID_B => r.kid_b_pos = v,
                _ => {}
            }
        }

        {
            let mut r = RIG.lock();
            r.root_pos = [0.0, 0.0, 0.0];
            r.kid_a_pos = [0.1, 0.0, 1.0];
            r.kid_b_pos = [-0.1, 0.0, 1.0];
            // Tilt root +90 deg about +X so child local axes rotate (+Z world -> -Y local).
            r.root_local_q = q_from_axis_angle([1.0, 0.0, 0.0], core::f32::consts::FRAC_PI_2);
            r.adj_q = QUAT_ID_XYZW;
        }

        let mut v = PoseDbVtable::default();
        v.pos = Some(fake_pos);
        v.set_pos = Some(fake_set_pos);

        let (adj, root_local_q, kid_a_rest, kid_b_rest) = {
            let r = RIG.lock();
            (r.adj_q, r.root_local_q, r.kid_a_pos, r.kid_b_pos)
        };
        let root_wq = quat_mul(adj, root_local_q);
        let kids = [PART_KID_A, PART_KID_B];
        let bones = [0isize; BONE_COUNT];

        let mut slot = PoseSlot::default();
        slot.root = PART_ROOT;
        save_slot(&mut slot, PART_ROOT, &kids, &bones, true, &v);

        // Flat-ground dip: root stays at [0,0,0], both children translate -0.06 in world Z.
        apply_body_offset(
            &mut slot, PART_ROOT, [0.0; 3], adj, root_wq, SCALE, 0.0, -0.06, true, &v,
        );
        {
            let r = RIG.lock();
            assert!(v3_approx(r.root_pos, [0.0, 0.0, 0.0], 1e-6));
            let world_delta_a = v3_scale(
                quat_transform(root_wq, v3_sub(r.kid_a_pos, kid_a_rest)),
                SCALE,
            );
            let world_delta_b = v3_scale(
                quat_transform(root_wq, v3_sub(r.kid_b_pos, kid_b_rest)),
                SCALE,
            );
            assert!(v3_approx(world_delta_a, [0.0, 0.0, -0.06], 1e-5));
            assert!(v3_approx(world_delta_b, [0.0, 0.0, -0.06], 1e-5));
            assert!((slot.child_z - (-0.06)).abs() < 1e-6);
        }

        // Raised floor (+0.15) + dip (-0.06): root lifts +0.15, children dip -0.06 -> net +0.09.
        apply_body_offset(
            &mut slot, PART_ROOT, [0.0; 3], adj, root_wq, SCALE, 0.15, -0.06, true, &v,
        );
        {
            let r = RIG.lock();
            let world_root = v3_scale(quat_transform(adj, r.root_pos), SCALE);
            let world_kid_a = v3_add(
                world_root,
                v3_scale(quat_transform(root_wq, v3_sub(r.kid_a_pos, kid_a_rest)), SCALE),
            );
            assert!(v3_approx(world_root, [0.0, 0.0, 0.15], 1e-5));
            assert!(v3_approx(world_kid_a, [0.0, 0.0, 0.09], 1e-5));
        }

        // Restore with only PART_KID_A still live: PART_ROOT and PART_KID_A restore, PART_KID_B stays untouched.
        let modified_b = RIG.lock().kid_b_pos;
        restore_slot(&mut slot, &[PART_KID_A], &bones, true, &v);
        {
            let r = RIG.lock();
            assert!(v3_approx(r.root_pos, [0.0, 0.0, 0.0], 1e-6));
            assert!(v3_approx(r.kid_a_pos, kid_a_rest, 1e-6));
            assert!(v3_approx(r.kid_b_pos, modified_b, 1e-6));
            assert_eq!(slot.kid_count, 0);
            assert_eq!(slot.child_z, 0.0);
        }
    }

    #[test]
    fn root_attached_subgob_receives_child_z_idempotently_and_non_root_does_not() {
        const GOB_BODY: isize = 0x1001;
        const GOB_CLOAK: isize = 0x1002;
        const GOB_WING: isize = 0x1003;
        const PART_CLOAK_ROOT: isize = 200;
        const PART_WING_ROOT: isize = 201;
        const CLOAK_SCALE: f32 = 1.25;

        #[derive(Clone, Copy)]
        struct AttachMem {
            cloak_pos: [f32; 3],
            wing_pos: [f32; 3],
            adj_q: [f32; 4],
        }

        static ATTACH: SpinMutex<AttachMem> = SpinMutex::new(AttachMem {
            cloak_pos: [0.0; 3],
            wing_pos: [0.0, 0.2, 0.5],
            adj_q: QUAT_ID_XYZW,
        });

        unsafe extern "C" fn fake_pos(part: isize, out3: *mut f32) {
            let a = ATTACH.lock();
            let v = if part == PART_CLOAK_ROOT {
                a.cloak_pos
            } else {
                a.wing_pos
            };
            unsafe {
                *out3 = v[0];
                *out3.add(1) = v[1];
                *out3.add(2) = v[2];
            }
        }
        unsafe extern "C" fn fake_set_pos(part: isize, pos3: *const f32) {
            let v = unsafe { [*pos3, *pos3.add(1), *pos3.add(2)] };
            let mut a = ATTACH.lock();
            if part == PART_CLOAK_ROOT {
                a.cloak_pos = v;
            } else if part == PART_WING_ROOT {
                a.wing_pos = v;
            }
        }
        unsafe extern "C" fn fake_local_rot(_part: isize, out4: *mut f32) {
            unsafe {
                *out4 = QUAT_ID_XYZW[0];
                *out4.add(1) = QUAT_ID_XYZW[1];
                *out4.add(2) = QUAT_ID_XYZW[2];
                *out4.add(3) = QUAT_ID_XYZW[3];
            }
        }
        unsafe extern "C" fn fake_world(_part: isize, out_pos3: *mut f32, out_rot4: *mut f32) {
            let q = ATTACH.lock().adj_q;
            unsafe {
                *out_pos3 = 0.0;
                *out_pos3.add(1) = 0.0;
                *out_pos3.add(2) = 0.0;
                *out_rot4 = q[0];
                *out_rot4.add(1) = q[1];
                *out_rot4.add(2) = q[2];
                *out_rot4.add(3) = q[3];
            }
        }
        unsafe extern "C" fn fake_attached_to_root(
            gob: isize,
            body: isize,
            out_scale: *mut f32,
        ) -> u8 {
            if body == GOB_BODY && gob == GOB_CLOAK {
                unsafe { *out_scale = CLOAK_SCALE };
                1
            } else {
                0
            }
        }

        {
            let mut a = ATTACH.lock();
            a.cloak_pos = [0.0, 0.0, 0.0];
            a.wing_pos = [0.0, 0.2, 0.5];
            a.adj_q = q_from_axis_angle([0.0, 1.0, 0.0], 0.35);
        }

        let mut v = PoseDbVtable::default();
        v.pos = Some(fake_pos);
        v.set_pos = Some(fake_set_pos);
        v.local_rot = Some(fake_local_rot);
        v.world = Some(fake_world);
        v.attached_to_root = Some(fake_attached_to_root);

        let now = monotonic_ticks();
        let bones = [0isize; BONE_COUNT];
        let mut st = PoseState::new();
        let bi = st.claim(GOB_BODY, now, i64::MAX).unwrap();
        let ci = st.claim(GOB_CLOAK, now, i64::MAX).unwrap();
        let wi = st.claim(GOB_WING, now, i64::MAX).unwrap();

        {
            let slots = st.ensure_slots();
            slots[bi].applied = true;
            slots[bi].child_z = -0.06;

            save_slot(&mut slots[ci], PART_CLOAK_ROOT, &[], &bones, true, &v);
            slots[ci].root = PART_CLOAK_ROOT;
            slots[ci].applied = true;

            save_slot(&mut slots[wi], PART_WING_ROOT, &[], &bones, true, &v);
            slots[wi].root = PART_WING_ROOT;
            slots[wi].applied = true;
        }
        queue_pending_attach(&mut st, GOB_BODY, GOB_CLOAK, ci, now, 1);
        queue_pending_attach(&mut st, GOB_BODY, GOB_WING, wi, now, 1);

        flush_pending_attachments(&mut st, GOB_BODY, &bones, false, true, &v, 1);

        let adj = ATTACH.lock().adj_q;
        let expected_cloak_world = [0.0, 0.0, -0.06];
        {
            let a = ATTACH.lock();
            let got_cloak_world = v3_scale(quat_transform(adj, a.cloak_pos), CLOAK_SCALE);
            assert!(v3_approx(got_cloak_world, expected_cloak_world, 1e-5));
            assert!(v3_approx(a.wing_pos, [0.0, 0.2, 0.5], 1e-6));
        }

        // Calling apply_attach_child_z again with the same child_z must be idempotent.
        apply_attach_child_z(PART_CLOAK_ROOT, [0.0; 3], -0.06, CLOAK_SCALE, true, &v);
        {
            let a = ATTACH.lock();
            let got_cloak_world = v3_scale(quat_transform(adj, a.cloak_pos), CLOAK_SCALE);
            assert!(v3_approx(got_cloak_world, expected_cloak_world, 1e-5));
        }

        // When body is no longer applied, flushing resets the root-attached cloak back to root_pos.
        st.ensure_slots()[bi].applied = false;
        st.ensure_slots()[bi].child_z = 0.0;
        queue_pending_attach(&mut st, GOB_BODY, GOB_CLOAK, ci, now, 1);
        flush_pending_attachments(&mut st, GOB_BODY, &bones, false, true, &v, 1);
        assert!(v3_approx(ATTACH.lock().cloak_pos, [0.0, 0.0, 0.0], 1e-6));

        // An attachment queued in an earlier frame may be freed by now: it is dropped and nothing of it is written.
        st.ensure_slots()[bi].applied = true;
        st.ensure_slots()[bi].child_z = -0.06;
        queue_pending_attach(&mut st, GOB_BODY, GOB_CLOAK, ci, now, 1);
        flush_pending_attachments(&mut st, GOB_BODY, &bones, false, true, &v, 2);
        assert!(v3_approx(ATTACH.lock().cloak_pos, [0.0, 0.0, 0.0], 1e-6));
        assert_eq!(st.pending_count, 0);
    }

    #[test]
    fn effective_pose_distance_scales_under_crowds() {
        assert!((effective_pose_distance(30.0, 0) - 30.0).abs() < 1e-5);
        assert!((effective_pose_distance(30.0, POSE_CROWD_SOFT_START) - 30.0).abs() < 1e-5);
        let mid = effective_pose_distance(30.0, (POSE_CROWD_SOFT_START + POSE_CROWD_FULL_AT) / 2);
        assert!((mid - 23.0).abs() < 1e-4);
        assert!((effective_pose_distance(30.0, POSE_CROWD_FULL_AT) - POSE_CROWD_MIN_DIST).abs() < 1e-5);
        assert!((effective_pose_distance(30.0, 100) - POSE_CROWD_MIN_DIST).abs() < 1e-5);
        // Never expands a user's smaller configured distance.
        assert!((effective_pose_distance(10.0, 60) - 10.0).abs() < 1e-5);
    }

    #[test]
    fn warped_rate_detector_distinguishes_clean_and_warped_slots() {
        let mut rates = [RunRate::default(); TRACKED_RUNS];
        assert!(!has_warped_rates(&rates));
        rates[0] = RunRate {
            id: 7,
            engine: 1.0,
            written: 1.0,
        };
        assert!(!has_warped_rates(&rates));
        rates[1] = RunRate {
            id: 9,
            engine: 1.0,
            written: 1.25,
        };
        assert!(has_warped_rates(&rates));
    }

    #[test]
    fn rank_cutoff_dist_sq_bounds_dense_crowds_and_ignores_order() {
        // Empty, under-budget, and exact-budget crowds have no rank cutoff.
        assert!(rank_cutoff_dist_sq(&mut [], POSE_MAX_ACTIVE_BODIES).is_infinite());
        let mut under = [1.0f32, 4.0, 9.0, 16.0, 25.0];
        assert!(rank_cutoff_dist_sq(&mut under, POSE_MAX_ACTIVE_BODIES).is_infinite());
        let mut exact = [0.0f32; POSE_MAX_ACTIVE_BODIES];
        for (i, d) in exact.iter_mut().enumerate() {
            let r = (i + 1) as f32;
            *d = r * r;
        }
        assert!(rank_cutoff_dist_sq(&mut exact, POSE_MAX_ACTIVE_BODIES).is_infinite());
        assert_eq!(rank_cutoff_dist_sq(&mut under, 0), 0.0);

        // Dense 60-creature crowd all within 10 m, in scrambled order.
        let mut dense = [0.0f32; 60];
        for i in 0..60usize {
            let perm = (i * 37 + 11) % 60;
            let dist = 0.5 + (perm as f32) * 0.15; // 0.50 m .. 9.35 m
            dense[i] = dist * dist;
        }
        let cutoff = rank_cutoff_dist_sq(&mut dense, POSE_MAX_ACTIVE_BODIES);
        let expected_d = 0.5 + ((POSE_MAX_ACTIVE_BODIES - 1) as f32) * 0.15;
        assert!(
            (cutoff - expected_d * expected_d).abs() < 1e-4,
            "expected {}, got {cutoff}",
            expected_d * expected_d
        );
        // Strictly inside 10 m and strictly tighter than POSE_CROWD_MIN_DIST (16 m).
        assert!(cutoff < 10.0 * 10.0);
        assert!(cutoff < POSE_CROWD_MIN_DIST * POSE_CROWD_MIN_DIST);
    }

    #[test]
    fn effective_pose_cutoff_combines_rank_distance_and_hysteresis() {
        // Under budget: behaves identically to crowd-scaled distance + full POSE_HYSTERESIS.
        let base_off = effective_pose_cutoff_sq(30.0, 0, f32::INFINITY, false);
        assert!((base_off - 900.0).abs() < 1e-3);
        let base_on = effective_pose_cutoff_sq(30.0, 0, f32::INFINITY, true);
        assert!((base_on - (30.0 + POSE_HYSTERESIS) * (30.0 + POSE_HYSTERESIS)).abs() < 1e-3);

        // Dense 60-creature crowd with 12th creature at 4.0 m (dist_sq = 16.0).
        let rank_off = effective_pose_cutoff_sq(30.0, 60, 16.0, false);
        assert!((rank_off - 16.0).abs() < 1e-4);
        let rank_on = effective_pose_cutoff_sq(30.0, 60, 16.0, true);
        // Active slot receives positive hysteresis (0.2 * 4.0 = 0.8 m -> 4.8 m) so boundary bodies do not flap.
        assert!(rank_on > 4.5 * 4.5 && rank_on < 5.0 * 5.0, "unexpected rank_on={rank_on}");

        // Never expands past a user's smaller configured distance knob.
        let user_small = effective_pose_cutoff_sq(3.0, 60, 25.0, false);
        assert!((user_small - 9.0).abs() < 1e-4);

        // Disabled distance knob (<= 0) yields 0 even when active.
        assert_eq!(effective_pose_cutoff_sq(0.0, 60, 16.0, true), 0.0);
    }

    #[test]
    fn near_player_exempts_pc_and_deduplicates_rank_bodies() {
        const GOB_PC: isize = 0x5000;
        const GOB_CLOSE: isize = 0x5001;
        const GOB_FAR: isize = 0x5002;

        unsafe extern "C" fn fake_position(gob: isize, out3: *mut f32) {
            let x = match gob {
                GOB_PC => 50.0, // even far from cached player_pos, PC must remain exempt
                GOB_CLOSE => 2.0,
                GOB_FAR => 8.0,
                _ => 5.0,
            };
            unsafe {
                *out3 = x;
                *out3.add(1) = 0.0;
                *out3.add(2) = 0.0;
            }
        }

        let mut v = PoseDbVtable::default();
        v.position = Some(fake_position);

        let now = monotonic_ticks();
        let freq = tick_frequency();
        let mut st = PoseState::new();
        st.has_player = true;
        st.player_gob = GOB_PC;
        st.player_pos = [0.0, 0.0, 0.0];
        st.player_at = now;
        st.rank_at = now;
        st.crowd_count = 60;
        st.rank_cutoff_sq = 16.0; // 4.0 m rank cutoff

        // PC is always allowed and never consumes a non-PC rank slot.
        assert!(near_player(&mut st, GOB_PC, now, true, true, &v));
        assert_eq!(st.rank_count, 0);

        // Close non-PC body passes and records once even when visited multiple times.
        assert!(near_player(&mut st, GOB_CLOSE, now, true, true, &v));
        assert!(near_player(&mut st, GOB_CLOSE, now, true, true, &v));
        assert_eq!(st.rank_count, 1);

        // Far non-PC body (8 m > 4 m rank cutoff) is rejected even though 8 m < 16 m distance min.
        assert!(!near_player(&mut st, GOB_FAR, now, true, true, &v));
        assert_eq!(st.rank_count, 2);

        // Advancing past the ~33 ms rank window latches an empty/small crowd back to INFINITY.
        let later = now + (freq / 30).max(1) + 1;
        st.player_at = later;
        assert!(near_player(&mut st, GOB_FAR, later, true, true, &v));
        assert!(st.rank_cutoff_sq.is_infinite());
    }
}
