//! Pure-Rust camera feel layer (`managed/Services/Camera/CameraService.cs`).
//!
//! Chains `CAurBehaviorCameraFollow::Control` (or takes Alloy DB pre/post edges), hooks `TurnCamera`
//! to relocate predicted yaw impulses, eases position/rotation/zoom, applies pitch curve + shoulder offsets,
//! settles `CAMERA_FLAG_DISABLE_COLLISION`, and drives recenter + Tab-target aim pursuit.

use alloc::format;
use alloc::string::String;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::camera::drive::should_suppress_engine_chase;
use cx_core::camera::solve::{
    AIM_GAIN, AIM_RATE, CAMERA_FLAG_DISABLE_COLLISION, EASE_GAIN, GATE_ACTIVE, GATE_COUNT, GATE_NAMES, GATE_NO_MODULE,
    GATE_NOT_WORLD_CAMERA, GATE_OFF, HOLD_CENTERED, HOLD_COMBAT, HOLD_DEAD_ZONE, HOLD_GRACE,
    HOLD_IDLE, HOLD_LATERAL, HOLD_NAMES, HOLD_NO_CREATURE, HOLD_OFF, HOLD_ORBITING, HOLD_RECENTERING,
    JUMP_DEG, PITCH_CEIL, PITCH_FLOOR, Projector, TIE_ZONE, TYPE_CREATURE, YawWatchState, abs_f32,
    aim_pitch_bisect, classify_gate, facing_yaw, gate_blocks_mouse_look, is_locomotion_anim,
    pose_quat, quat_forward, rig_pos, settle_collision_flag, smooth_damp, smooth_damp_vec3,
    sqrt_f32, wrap_deg,
};
use cx_core::camera::spring_arm::{SpringArm, along, arm_ends, arm_part, floor_ray, over_floor, own_floor_ray};
use cx_core::camera::stature::fit_rise;
use cx_core::math::{quat_right, quat_transform};

use crate::engine::abi::{Quat, Vec3};
use crate::engine::builds;
use crate::engine::engine_gen::views::{
    CAurBehavior, CAurBehaviorCameraFollow, CClientExoApp, CNWCArea, CNWCCreature, CNWCModule,
    CNWCObject, Camera as EngCamera,
};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::camera::drive::CameraDriveCtx;
use crate::services::camera::scene_ray;
use crate::platform::sync::SpinMutex;

const REQUIRED_CLASSES: [&str; 7] = [
    "CAurBehavior",
    "CAurBehaviorCameraFollow",
    "CNWCModule",
    "CClientExoAppInternal",
    "CClientOptions",
    "Camera",
    "CNWCObject",
];

const MODE_COUNT: usize = 3;
const MODE_TOP_DOWN: i32 = 1;
/// Seconds the camera takes to rise or sink to another body's height.
const LIFT_EASE: f32 = 0.2;
const PHASE_POST_PRESENT: usize = 2;

pub struct ModeKnobs {
    pub enabled: KnobRef,
    pub pin_yaw: KnobRef,
    pub pin_pitch: KnobRef,
    pub pin_dist: KnobRef,
    pub fov: KnobRef,
    pub pitch_curve: KnobRef,
    pub pitch_ref: KnobRef,
    pub lag_pos: KnobRef,
    pub lag_rot: KnobRef,
    pub lag_zoom: KnobRef,
    pub offset_x: KnobRef,
    pub offset_y: KnobRef,
    pub offset_fit: KnobRef,
    pub drive: KnobRef,
    pub face: KnobRef,
    pub side_run: KnobRef,
    pub recenter: KnobRef,
    pub rate: KnobRef,
    pub dead_zone: KnobRef,
    pub idle: KnobRef,
    pub grace: KnobRef,
    pub idle_rate: KnobRef,
    pub key_turn: KnobRef,
    pub hz: KnobRef,
    pub turn: KnobRef,
    pub mouse_look: KnobRef,
    pub right: KnobRef,
    pub sens: KnobRef,
    pub invert: KnobRef,
    pub threshold: KnobRef,
    pub action: KnobRef,
    pub alt_toggle: KnobRef,
    pub assist: KnobRef,
    pub assist_px: KnobRef,
    pub auto_target: KnobRef,
    pub feedback: KnobRef,
    pub head_track: KnobRef,
    pub head_yaw: KnobRef,
    pub head_pitch: KnobRef,
}

macro_rules! mode_knobs {
    ($prefix:literal) => {
        ModeKnobs {
            enabled: KnobRef::new(concat!($prefix, ".enabled").as_bytes()),
            pin_yaw: KnobRef::new(concat!($prefix, ".pinyaw").as_bytes()),
            pin_pitch: KnobRef::new(concat!($prefix, ".pinpitch").as_bytes()),
            pin_dist: KnobRef::new(concat!($prefix, ".pindist").as_bytes()),
            fov: KnobRef::new(concat!($prefix, ".fov").as_bytes()),
            pitch_curve: KnobRef::new(concat!($prefix, ".pitchcurve").as_bytes()),
            pitch_ref: KnobRef::new(concat!($prefix, ".pitchref").as_bytes()),
            lag_pos: KnobRef::new(concat!($prefix, ".lagpos").as_bytes()),
            lag_rot: KnobRef::new(concat!($prefix, ".lagrot").as_bytes()),
            lag_zoom: KnobRef::new(concat!($prefix, ".lagzoom").as_bytes()),
            offset_x: KnobRef::new(concat!($prefix, ".offsetx").as_bytes()),
            offset_y: KnobRef::new(concat!($prefix, ".offsety").as_bytes()),
            offset_fit: KnobRef::new(concat!($prefix, ".offsetfit").as_bytes()),
            drive: KnobRef::new(concat!($prefix, ".drive").as_bytes()),
            face: KnobRef::new(concat!($prefix, ".face").as_bytes()),
            side_run: KnobRef::new(concat!($prefix, ".siderun").as_bytes()),
            recenter: KnobRef::new(concat!($prefix, ".recenter").as_bytes()),
            rate: KnobRef::new(concat!($prefix, ".rate").as_bytes()),
            dead_zone: KnobRef::new(concat!($prefix, ".deadzone").as_bytes()),
            idle: KnobRef::new(concat!($prefix, ".idle").as_bytes()),
            grace: KnobRef::new(concat!($prefix, ".grace").as_bytes()),
            idle_rate: KnobRef::new(concat!($prefix, ".idlerate").as_bytes()),
            key_turn: KnobRef::new(concat!($prefix, ".keyturn").as_bytes()),
            hz: KnobRef::new(concat!($prefix, ".hz").as_bytes()),
            turn: KnobRef::new(concat!($prefix, ".turn").as_bytes()),
            mouse_look: KnobRef::new(concat!($prefix, ".mouselook").as_bytes()),
            right: KnobRef::new(concat!($prefix, ".right").as_bytes()),
            sens: KnobRef::new(concat!($prefix, ".sens").as_bytes()),
            invert: KnobRef::new(concat!($prefix, ".invert").as_bytes()),
            threshold: KnobRef::new(concat!($prefix, ".threshold").as_bytes()),
            action: KnobRef::new(concat!($prefix, ".action").as_bytes()),
            alt_toggle: KnobRef::new(concat!($prefix, ".alttoggle").as_bytes()),
            assist: KnobRef::new(concat!($prefix, ".assist").as_bytes()),
            assist_px: KnobRef::new(concat!($prefix, ".assistpx").as_bytes()),
            auto_target: KnobRef::new(concat!($prefix, ".autotarget").as_bytes()),
            feedback: KnobRef::new(concat!($prefix, ".feedback").as_bytes()),
            head_track: KnobRef::new(concat!($prefix, ".headtrack").as_bytes()),
            head_yaw: KnobRef::new(concat!($prefix, ".headyaw").as_bytes()),
            head_pitch: KnobRef::new(concat!($prefix, ".headpitch").as_bytes()),
        }
    };
}

static MODES: [ModeKnobs; MODE_COUNT] = [
    mode_knobs!("chase"),
    mode_knobs!("topdown"),
    mode_knobs!("driving"),
];

static TAB_TILT_KNOB: KnobRef = KnobRef::new(b"tabtarget.tilt");
static KEEP_CLEAR_KNOB: KnobRef = KnobRef::new(b"actioncam.keepclear");

/// `actioncam.keepclear`: the camera goes where it likes.
const KEEP_CLEAR_OFF: i32 = 0;
/// It stops at the walls as well as at the floor.
const KEEP_CLEAR_WALLS: i32 = 2;

struct CameraState {
    gate: u8,
    mode: i32,
    yaw: f32,
    pitch: f32,
    dist: f32,
    fov_read: f32,
    out_pitch: f32,
    pos: [f32; 3],
    offset_on: bool,
    /// What the character's height adds to the player's own height offset, and how fast it is changing.
    lift: f32,
    v_lift: f32,
    head: f32,
    want_no_collision: bool,
    we_set_flag: bool,
    arm: SpringArm,

    grace: f32,
    idle: f32,
    recenter_vel: f32,
    pursuing: bool,
    hold: u8,
    aim_base: f32,

    last_self: isize,
    last_mode: i32,
    welded: bool,
    s_yaw: f32,
    s_pitch: f32,
    v_yaw: f32,
    v_pitch: f32,
    s_dist: f32,
    v_dist: f32,
    s_focus: [f32; 3],
    v_focus: [f32; 3],

    calls_min: i32,
    calls_max: i32,
    frames: i32,
    fov_rewrites: i32,
    pull_ins: i32,
    pull_ins_offset: i32,
    dist_after: f32,
    yaw_watch: YawWatchState,
    fov_written: f32,
    fov_first: f32,
    live: bool,
    probe_ok: bool,
    no_sink_said: bool,
}

impl CameraState {
    const fn new() -> Self {
        Self {
            gate: GATE_NO_MODULE,
            mode: -1,
            yaw: 0.0,
            pitch: 0.0,
            dist: 0.0,
            fov_read: 0.0,
            out_pitch: 0.0,
            pos: [0.0; 3],
            offset_on: false,
            lift: 0.0,
            v_lift: 0.0,
            head: 0.0,
            want_no_collision: false,
            we_set_flag: false,
            arm: SpringArm::new(),

            grace: 0.0,
            idle: 0.0,
            recenter_vel: 0.0,
            pursuing: false,
            hold: HOLD_OFF,
            aim_base: f32::NAN,

            last_self: 0,
            last_mode: -1,
            welded: true,
            s_yaw: 0.0,
            s_pitch: 0.0,
            v_yaw: 0.0,
            v_pitch: 0.0,
            s_dist: 0.0,
            v_dist: 0.0,
            s_focus: [0.0; 3],
            v_focus: [0.0; 3],

            calls_min: i32::MAX,
            calls_max: 0,
            frames: 0,
            fov_rewrites: 0,
            pull_ins: 0,
            pull_ins_offset: 0,
            dist_after: f32::NAN,
            yaw_watch: YawWatchState::new(),
            fov_written: f32::NAN,
            fov_first: f32::NAN,
            live: false,
            probe_ok: false,
            no_sink_said: false,
        }
    }
}

static STATE: SpinMutex<CameraState> = SpinMutex::new(CameraState::new());
static APP_MGR_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NEXT_CONTROL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TURN_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CALLS_IN_FRAME: AtomicI32 = AtomicI32::new(0);
static LIVE_ATOMIC: AtomicBool = AtomicBool::new(false);
static PROBE_OK_ATOMIC: AtomicBool = AtomicBool::new(false);
static GATE_ATOMIC: AtomicI32 = AtomicI32::new(GATE_NO_MODULE as i32);
static MODE_ATOMIC: AtomicI32 = AtomicI32::new(-1);

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct CameraReportStats {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub out_pitch: f32,
    pub dist: f32,
    pub s_dist: f32,
    pub fov_read: f32,
    pub recenter_vel: f32,
    pub lift: f32,
    pub head: f32,
    pub gate: u8,
    pub hold: u8,
    pub mode: i32,
    pub offset_on: u8,
    pub live: u8,
    pub probe_ok: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct CameraPeriodStats {
    pub calls_min: i32,
    pub calls_max: i32,
    pub frames: i32,
    pub fov_first: f32,
    pub fov_rewrites: i32,
    pub gate: u8,
    pub mode: i32,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub offset_on: u8,
    pub pull_ins: i32,
    pub pull_ins_offset: i32,
    pub yaw_jumps: i32,
    pub yaw_max_step: f32,
}

#[inline]
pub fn modes_slice() -> &'static [ModeKnobs; MODE_COUNT] {
    &MODES
}

#[inline]
pub fn mode_ref(mode: i32) -> Option<&'static ModeKnobs> {
    if (0..MODE_COUNT as i32).contains(&mode) {
        Some(&MODES[mode as usize])
    } else {
        None
    }
}

#[inline]
pub fn mode_enabled(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.enabled.bool_or(true))
}

#[inline]
pub fn mode_mouse_look(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.mouse_look.bool_or(true))
}

#[inline]
pub fn mode_right_drag(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.right.bool_or(false))
}

#[inline]
pub fn mode_sens(mode: i32) -> f32 {
    mode_ref(mode).map_or(1.0, |m| m.sens.f32_or(1.0))
}

#[inline]
pub fn mode_invert(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.invert.bool_or(false))
}

#[inline]
pub fn mode_threshold(mode: i32) -> i32 {
    mode_ref(mode).map_or(4, |m| m.threshold.i32_or(4))
}

#[inline]
pub fn mode_action(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.action.bool_or(false))
}

#[inline]
pub fn mode_action_allowed(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.enabled.bool_or(true) && m.action.bool_or(false))
}

#[inline]
pub fn mode_alt_toggle(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.alt_toggle.bool_or(false))
}

#[inline]
pub fn mode_assist(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.assist.bool_or(true))
}

#[inline]
pub fn mode_assist_px(mode: i32) -> i32 {
    mode_ref(mode).map_or(80, |m| m.assist_px.i32_or(80))
}

#[inline]
pub fn mode_auto_target(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.auto_target.bool_or(true))
}

#[inline]
pub fn mode_feedback(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.feedback.bool_or(true))
}

#[inline]
pub fn mode_head_track(mode: i32) -> bool {
    mode_ref(mode).is_some_and(|m| m.head_track.bool_or(true))
}

#[inline]
pub fn mode_head_yaw(mode: i32) -> f32 {
    mode_ref(mode).map_or(70.0, |m| m.head_yaw.f32_or(70.0))
}

#[inline]
pub fn mode_head_pitch(mode: i32) -> f32 {
    mode_ref(mode).map_or(30.0, |m| m.head_pitch.f32_or(30.0))
}

/// The eye kept off the floor and, with `walls`, on the character's side of what stands between them. Only tiles and
/// static placeables count (`scene_ray::cast_static`). Casts outside the state lock: the scene database answers from C#.
fn keep_clear(pivot: [f32; 3], eye: [f32; 3], q: [f32; 4], walls: bool, dt: f32, cut: bool) -> [f32; 3] {
    let scene = scene_ray::world_scene();
    if scene == 0 {
        return eye;
    }
    let vec = |p: [f32; 3]| Vec3 { x: p[0], y: p[1], z: p[2] };
    let meet = |from: [f32; 3], to: [f32; 3]| {
        scene_ray::cast_static(scene, vec(from), vec(to)).map(|h| [h.x, h.y, h.z])
    };
    // The floor differs where the eye comes to stand after moving in, so it is asked again there.
    let off_floor = |mut at: [f32; 3]| {
        for _ in 0..2 {
            let (from, to) = floor_ray(pivot, at);
            let under = meet(from, to).or_else(|| own_floor_ray(pivot, at).and_then(|(from, to)| meet(from, to)));
            let Some(floor) = under else { break };
            let next = over_floor(pivot, at, floor[2]);
            if next == at {
                break;
            }
            at = next;
        }
        at
    };
    let eye = off_floor(eye);
    if !walls {
        return eye;
    }
    let up = quat_transform(q, [0.0, 1.0, 0.0]);
    let hits = arm_ends(eye, quat_right(q), up).map(|end| meet(pivot, end));
    let part = STATE.lock().arm.step(arm_part(pivot, eye, &hits), dt, cut);
    if part < 1.0 { off_floor(along(pivot, eye, part)) } else { eye }
}

#[inline]
pub fn app() -> isize {
    unsafe { crate::services::live_exo_app(&APP_MGR_SYM) }
}

#[inline]
pub fn module() -> isize {
    unsafe { crate::services::live_module(&APP_MGR_SYM).ptr }
}

#[inline]
pub fn player_creature() -> isize {
    unsafe { crate::services::live_player_creature(&APP_MGR_SYM).ptr }
}

pub fn area_creatures() -> i32 {
    let a = app();
    let m = module();
    if a == 0 || m == 0 {
        return 0;
    }
    let area = unsafe { CNWCModule::new(m).current_area() };
    if area.is_null() {
        return 0;
    }
    let n = unsafe { CNWCArea::new(area.ptr).object_count() };
    let ids = unsafe { CNWCArea::new(area.ptr).object_ids() as *const u32 };
    if n <= 0 || ids.is_null() {
        return 0;
    }
    let mut count = 0i32;
    let app_view = CClientExoApp::new(a);
    for i in 0..(n as usize) {
        let oid = unsafe { *ids.add(i) };
        if let Some(go) = unsafe { app_view.get_game_object(oid) }
            && !go.is_null()
        {
            let obj = unsafe { go.as_nwc_object() };
            if !obj.is_null() && unsafe { obj.r#type() == TYPE_CREATURE } {
                count += 1;
            }
        }
    }
    count
}

#[inline]
pub fn live() -> bool {
    LIVE_ATOMIC.load(Ordering::Acquire) && PROBE_OK_ATOMIC.load(Ordering::Acquire)
}

#[inline]
pub fn gate() -> u8 {
    GATE_ATOMIC.load(Ordering::Acquire) as u8
}

#[inline]
pub fn gate_up() -> bool {
    live() && gate_blocks_mouse_look(gate())
}

#[inline]
pub fn mode() -> i32 {
    MODE_ATOMIC.load(Ordering::Acquire)
}

#[inline]
pub fn rendered() -> ([f32; 3], f32, f32, f32) {
    let s = STATE.lock();
    (s.pos, s.s_yaw, s.out_pitch, s.fov_read)
}

pub fn read_camera_projector(cam_ptr: isize) -> Option<(Projector, i32, i32)> {
    if cam_ptr == 0 {
        return None;
    }
    let (vw, vh) = crate::platform::sdl::viewport_size();
    let cx = vw / 2;
    let cy = vh / 2;
    let c = EngCamera::new(cam_ptr);
    let eye_v = unsafe { c.pos() };
    let rot_q = unsafe { c.rot() };
    let proj = Projector::from_camera(
        [eye_v.x, eye_v.y, eye_v.z],
        [rot_q.x, rot_q.y, rot_q.z, rot_q.w],
        unsafe { c.view_angle() },
        unsafe { c.view_w() },
        unsafe { c.view_h() },
        unsafe { c.near() },
        cx,
        cy,
    )?;
    Some((proj, cx, cy))
}

pub fn drive_ctx() -> CameraDriveCtx {
    let m = mode();
    let mk = mode_ref(m);
    let mode_enabled_flag = mk.is_some_and(|k| k.enabled.bool_or(true));
    let mode_drive = mk.is_some_and(|k| k.drive.bool_or(false));
    let mode_face = mk.is_some_and(|k| k.face.bool_or(false));
    let mode_side_run = mk.is_some_and(|k| k.side_run.bool_or(false));
    let turn_rate = mk.map_or(540.0, |k| k.turn.f32_or(540.0));
    let hz = mk.map_or(10.0, |k| k.hz.f32_or(10.0));
    CameraDriveCtx {
        // a path that plays may leave the move keys to the character
        free_active: u8::from(
            crate::services::camera::free_cam::active() && !crate::services::camera::free_cam::walks(),
        ),
        mode: m,
        mode_enabled: u8::from(mode_enabled_flag),
        mode_drive: u8::from(mode_drive),
        mode_face: u8::from(mode_face),
        mode_side_run: u8::from(mode_side_run),
        locked_on: u8::from(crate::services::camera::tab_target::locked_on()),
        gate_up: u8::from(gate_up()),
        turn_rate,
        hz,
    }
}

#[derive(Copy, Clone)]
pub struct CamSink {
    pub cam: isize,
    db: Option<u32>,
}

impl CamSink {
    pub fn of(cam: isize) -> Self {
        let db = if crate::services::camera::bridge::alloy_on() {
            crate::services::camera::bridge::db_cam_resolve(cam)
        } else {
            None
        };
        Self { cam, db }
    }

    #[inline]
    pub fn ok(&self) -> bool {
        if crate::services::camera::bridge::alloy_on() {
            self.db.is_some()
        } else {
            self.cam != 0
        }
    }

    #[inline]
    pub fn pos(&self) -> [f32; 3] {
        if let Some(db) = self.db {
            crate::services::camera::bridge::db_cam_read(db).0
        } else if self.cam != 0 {
            let p = unsafe { EngCamera::new(self.cam).pos() };
            [p.x, p.y, p.z]
        } else {
            [0.0; 3]
        }
    }

    #[inline]
    pub fn view_angle(&self) -> f32 {
        if let Some(db) = self.db {
            crate::services::camera::bridge::db_cam_read(db).1
        } else if self.cam != 0 {
            unsafe { EngCamera::new(self.cam).view_angle() }
        } else {
            0.0
        }
    }

    #[inline]
    pub fn place(&self, pos: [f32; 3], rot_xyzw: [f32; 4]) {
        if let Some(db) = self.db {
            crate::services::camera::bridge::db_cam_place(db, pos, rot_xyzw);
            return;
        }
        if self.cam == 0 {
            return;
        }
        let c = EngCamera::new(self.cam);
        unsafe {
            c.set_rot(Quat {
                w: rot_xyzw[3],
                x: rot_xyzw[0],
                y: rot_xyzw[1],
                z: rot_xyzw[2],
            });
            c.set_pos(Vec3 {
                x: pos[0],
                y: pos[1],
                z: pos[2],
            });
        }
    }

    #[inline]
    pub fn set_view_angle(&self, deg: f32) {
        if let Some(db) = self.db {
            crate::services::camera::bridge::db_cam_set_fov(db, deg);
        } else if self.cam != 0 {
            unsafe { EngCamera::new(self.cam).set_view_angle(deg) };
        }
    }
}

#[inline]
fn behavior_owner_camera(behavior: isize) -> isize {
    if behavior == 0 {
        return 0;
    }
    let owner = unsafe { CAurBehavior::new(behavior).owner() };
    if owner == 0 {
        0
    } else {
        owner - builds::offset(LayoutId::SeamCameraGobSub)
    }
}

#[inline]
fn axis_locked(clamp: f32, range_ptr: *mut f32) -> bool {
    clamp != 0.0 && !range_ptr.is_null() && unsafe { *range_ptr >= *range_ptr.add(1) }
}

fn check_gate(self_ptr: isize, cam: isize) -> (u8, i32) {
    let mod_ptr = module();
    if mod_ptr == 0 {
        return (GATE_NO_MODULE, -1);
    }
    let mod_view = CNWCModule::new(mod_ptr);
    let a = app();
    let intern = if a != 0 {
        unsafe { CClientExoApp::new(a).internal() }
    } else {
        crate::engine::engine_gen::views::CClientExoAppInternal::new(0)
    };
    let mut mode = -1i32;
    if !intern.is_null() {
        let opts = unsafe { intern.client_options() };
        if !opts.is_null() {
            mode = unsafe { opts.camera_mode() } as i32;
        }
    }
    let world_cam = unsafe { mod_view.camera().ptr == cam };
    let dialog = unsafe { mod_view.dialog_camera() != 0 };
    let cutscene = unsafe { mod_view.cutscene_rate() != 0.0 };
    let clear_view = unsafe { mod_view.find_clear_view() != 0 };
    let attached_match = !intern.is_null()
        && unsafe { mod_view.camera_attached() == intern.player_creature_id() };
    let b = CAurBehaviorCameraFollow::new(self_ptr);
    let locked = unsafe {
        axis_locked(b.yaw_clamp(), b.yaw_min_ptr())
            || axis_locked(b.pitch_clamp(), b.pitch_min_ptr())
            || axis_locked(b.dist_clamp(), b.dist_min_ptr())
    };
    let mode_enabled = mode_enabled(mode);
    let g = classify_gate(
        true,
        world_cam,
        dialog,
        cutscene,
        clear_view,
        attached_match,
        locked,
        mode,
        mode_enabled,
    );
    (g, mode)
}

fn pursue(self_ptr: isize, target_yaw: f32, rate: f32, dead_zone: f32, gain: f32) -> bool {
    let b = CAurBehaviorCameraFollow::new(self_ptr);
    let mut delta = wrap_deg(target_yaw - unsafe { b.yaw() });
    let abs = abs_f32(delta);
    let mut s = STATE.lock();
    if abs > TIE_ZONE && s.recenter_vel != 0.0 {
        delta = if s.recenter_vel < 0.0 { -abs } else { abs };
    }
    if abs <= cx_core::camera::solve::SETTLED {
        s.pursuing = false;
        s.recenter_vel = 0.0;
        s.hold = HOLD_CENTERED;
        return true;
    }
    if !s.pursuing && abs < dead_zone {
        s.hold = HOLD_DEAD_ZONE;
        return false;
    }
    s.pursuing = true;
    let vel = (delta * gain).clamp(-rate, rate);
    s.recenter_vel = vel;
    s.hold = HOLD_RECENTERING;
    drop(s);
    unsafe { b.set_yaw_vel(vel) };
    false
}

fn pursue_pitch(self_ptr: isize, target_pitch: f32) -> bool {
    let b = CAurBehaviorCameraFollow::new(self_ptr);
    let delta = target_pitch - unsafe { b.pitch() };
    if abs_f32(delta) <= cx_core::camera::solve::SETTLED {
        return true;
    }
    let vel = (delta * AIM_GAIN).clamp(-AIM_RATE, AIM_RATE);
    unsafe { b.set_pitch_vel(vel) };
    false
}

fn recenter(self_ptr: isize, dt: f32) {
    let b = CAurBehaviorCameraFollow::new(self_ptr);
    let (g, mode) = check_gate(self_ptr, behavior_owner_camera(self_ptr));
    if g != GATE_ACTIVE {
        let mut s = STATE.lock();
        if g != GATE_NOT_WORLD_CAMERA {
            s.pursuing = false;
            s.recenter_vel = 0.0;
        }
        if g == GATE_OFF {
            s.hold = HOLD_OFF;
        }
        return;
    }
    let Some(mk) = mode_ref(mode) else {
        return;
    };
    let pin_yaw = mk.pin_yaw.f32_or(-1.0);
    let pin_pitch = mk.pin_pitch.f32_or(-1.0);
    let pin_dist = mk.pin_dist.f32_or(-1.0);
    if pin_yaw >= 0.0 {
        unsafe {
            b.set_yaw(pin_yaw);
            b.set_yaw_vel(0.0);
            b.set_yaw_impulse(0.0);
        }
    }
    if pin_pitch >= 0.0 {
        unsafe { b.set_pitch(pin_pitch) };
    }
    if pin_dist >= 0.0 {
        unsafe {
            b.set_dist(pin_dist);
            b.set_zoom_vel(0.0);
        }
    }
    let aim = crate::services::camera::tab_target::aim_point();
    if aim.is_none() {
        STATE.lock().aim_base = f32::NAN;
    }
    let turn_axis = crate::services::camera::drive::turn_axis();
    if turn_axis != 0 {
        let key_turn = mk.key_turn.f32_or(180.0);
        let cur = unsafe { b.yaw_vel() };
        unsafe { b.set_yaw_vel(cur + turn_axis as f32 * key_turn) };
    }
    let recenter_on = mk.recenter.bool_or(false);
    if should_suppress_engine_chase(aim.is_some(), recenter_on, turn_axis) {
        let mod_ptr = module();
        if mod_ptr != 0 {
            let mod_view = CNWCModule::new(mod_ptr);
            unsafe {
                mod_view.set_chase_suppressed(1);
                mod_view.set_chase_was_idle(0);
            }
        }
    }
    if aim.is_none() && !recenter_on {
        let mut s = STATE.lock();
        s.hold = HOLD_OFF;
        s.pursuing = false;
        return;
    }
    let orbiting = unsafe { b.yaw_vel() != 0.0 || b.yaw_impulse() != 0.0 };
    if let Some([ax, ay, az]) = aim {
        let me = player_creature();
        if me == 0 {
            STATE.lock().hold = HOLD_NO_CREATURE;
            return;
        }
        let pp = unsafe { CNWCObject::new(me).position() };
        let dx = ax - pp.x;
        let dy = ay - pp.y;
        let settled = pursue(self_ptr, facing_yaw(dx, dy), AIM_RATE, 0.0, AIM_GAIN);
        let pitch_now = unsafe { b.pitch() };
        let pitch_impulse = unsafe { b.pitch_impulse() };
        let d = unsafe { b.dist() };
        let (lo_in, hi_in) = if unsafe { b.pitch_clamp() != 0.0 } {
            let ptr = b.pitch_min_ptr();
            if ptr.is_null() {
                (PITCH_FLOOR, PITCH_CEIL)
            } else {
                unsafe { (*ptr, *ptr.add(1)) }
            }
        } else {
            (PITCH_FLOOR, PITCH_CEIL)
        };
        let band = TAB_TILT_KNOB.f32_or(12.0);
        let mut base_pitch = {
            let s = STATE.lock();
            if s.aim_base.is_nan() {
                pitch_now
            } else {
                s.aim_base
            }
        };
        base_pitch += pitch_impulse;
        let r = sqrt_f32(dx * dx + dy * dy);
        let want_pitch = aim_pitch_bisect(d, r, az - pp.z, band, lo_in, hi_in, &mut base_pitch);
        STATE.lock().aim_base = base_pitch;
        let tilted = pursue_pitch(self_ptr, want_pitch);
        if settled && tilted {
            crate::services::camera::tab_target::aim_settled();
        }
        return;
    }
    if orbiting {
        let grace_sec = mk.grace.f32_or(1.5);
        let mut s = STATE.lock();
        s.grace = grace_sec;
        s.idle = 0.0;
        s.pursuing = false;
        s.recenter_vel = 0.0;
        s.hold = HOLD_ORBITING;
        return;
    }
    {
        let mut s = STATE.lock();
        if s.grace > 0.0 {
            s.grace -= dt;
            s.idle = 0.0;
            s.hold = HOLD_GRACE;
            return;
        }
    }
    let cre = player_creature();
    if cre == 0 {
        STATE.lock().hold = HOLD_NO_CREATURE;
        return;
    }
    let anim = unsafe { CNWCObject::new(cre).animation() };
    let rate_move = mk.rate.f32_or(360.0);
    let rate_idle = mk.idle_rate.f32_or(30.0);
    let idle_sec = mk.idle.f32_or(0.0);
    let dead_zone = mk.dead_zone.f32_or(0.0);
    let rate = if is_locomotion_anim(anim) {
        let combat = unsafe { CNWCCreature::new(cre).combat_state() != 0 };
        let drive_held = crate::services::camera::drive::held();
        let no_fwd = crate::services::camera::drive::no_forward();
        let mut s = STATE.lock();
        s.idle = 0.0;
        if combat && !drive_held {
            s.pursuing = false;
            s.hold = HOLD_COMBAT;
            return;
        }
        if no_fwd {
            s.pursuing = false;
            s.hold = HOLD_LATERAL;
            return;
        }
        rate_move
    } else {
        let mut s = STATE.lock();
        s.idle += dt;
        if idle_sec <= 0.0 || s.idle < idle_sec {
            s.pursuing = false;
            s.hold = HOLD_IDLE;
            return;
        }
        rate_idle
    };
    let ori = unsafe { CNWCObject::new(cre).orientation() };
    let dz = if rate == rate_move { dead_zone } else { 0.0 };
    pursue(self_ptr, facing_yaw(ori.x, ori.y), rate, dz, EASE_GAIN);
}

fn adjust(self_ptr: isize, dt: f32) {
    let b = CAurBehaviorCameraFollow::new(self_ptr);
    let cam = behavior_owner_camera(self_ptr);
    let sink = CamSink::of(cam);
    if !sink.ok() {
        let say = {
            let mut s = STATE.lock();
            if s.no_sink_said {
                false
            } else {
                s.no_sink_said = true;
                true
            }
        };
        if say {
            crate::runtime::log::global_always(
                "CameraService: the follow behaviour's owner is not a live camera -- the camera feel (ease, recenter, FOV, offsets) is NOT being applied",
            );
        }
        return;
    }
    let (g, mode) = check_gate(self_ptr, cam);
    let yaw = unsafe { b.yaw() };
    let pitch = unsafe { b.pitch() };
    let dist = unsafe { b.dist() };
    let fov_read = sink.view_angle();
    let cur_pos = sink.pos();

    {
        let mut s = STATE.lock();
        s.gate = g;
        s.mode = mode;
        s.yaw = yaw;
        s.pitch = pitch;
        s.dist = dist;
        s.fov_read = fov_read;
        s.pos = cur_pos;
    }
    GATE_ATOMIC.store(g as i32, Ordering::Release);
    MODE_ATOMIC.store(mode, Ordering::Release);

    crate::services::camera::mouse_look::sync_action();

    if crate::services::camera::free_cam::active() {
        crate::services::camera::free_cam::frame(&sink, g, dt);
        if crate::services::camera::free_cam::active() {
            let mut s = STATE.lock();
            s.welded = true;
            s.want_no_collision = true;
            s.offset_on = false;
            return;
        }
    }

    if g != GATE_ACTIVE {
        let restore_fov = {
            let mut s = STATE.lock();
            let rf = if g == GATE_OFF {
                let prev = if !s.fov_written.is_nan() {
                    let v = s.fov_first;
                    s.fov_written = f32::NAN;
                    Some(v)
                } else {
                    None
                };
                s.s_yaw = yaw;
                s.out_pitch = pitch;
                prev
            } else {
                None
            };
            s.welded = true;
            s.offset_on = false;
            s.want_no_collision = false;
            s.yaw_watch.prev = f32::NAN;
            rf
        };
        if let Some(fov_restore) = restore_fov {
            sink.set_view_angle(fov_restore);
            crate::services::camera::bridge::notify_camera_cut();
        }
        return;
    }

    let Some(mk) = mode_ref(mode) else {
        return;
    };
    let lag_pos = mk.lag_pos.f32_or(0.0);
    let lag_rot = mk.lag_rot.f32_or(0.0);
    let lag_zoom = mk.lag_zoom.f32_or(0.08);
    let pitch_curve = mk.pitch_curve.f32_or(0.0);
    let pitch_ref = mk.pitch_ref.f32_or(10.0);
    let off_x = mk.offset_x.f32_or(0.0);
    let off_y = mk.offset_y.f32_or(0.0);
    let offset_on = off_x != 0.0 || off_y != 0.0;
    let stature = if offset_on && mk.offset_fit.bool_or(false) {
        unsafe { crate::services::camera::stature::of(player_creature()) }
    } else {
        None
    };
    let want_lift = stature.map_or(0.0, |t| {
        fit_rise(off_y, unsafe { b.offset().z }, t.height, mode == MODE_TOP_DOWN, t.head) - off_y
    });
    let target_fov = mk.fov.f32_or(45.0);
    let focus_v = unsafe { b.focus() };
    let focus = [focus_v.x, focus_v.y, focus_v.z];
    let (lo, hi) = if unsafe { b.pitch_clamp() != 0.0 } {
        let ptr = b.pitch_min_ptr();
        if ptr.is_null() {
            (PITCH_FLOOR, PITCH_CEIL)
        } else {
            unsafe { (*ptr, *ptr.add(1)) }
        }
    } else {
        (PITCH_FLOOR, PITCH_CEIL)
    };

    let keep = if mode_action_allowed(mode) && scene_ray::armed() {
        KEEP_CLEAR_KNOB.i32_or(KEEP_CLEAR_OFF)
    } else {
        KEEP_CLEAR_OFF
    };
    let mod_ptr = module();
    let no_collision =
        mod_ptr != 0 && unsafe { CNWCModule::new(mod_ptr).camera_flags() } & CAMERA_FLAG_DISABLE_COLLISION != 0;

    let (mut pos, q, notify_cut, pivot, keep) = {
        let mut s = STATE.lock();
        // A server that turned camera collision off itself means it.
        let keep = if no_collision && !s.we_set_flag { KEEP_CLEAR_OFF } else { keep };
        if keep != KEEP_CLEAR_WALLS {
            s.arm = SpringArm::new();
        }
        if !s.fov_written.is_nan() && s.fov_read != s.fov_written {
            s.fov_rewrites += 1;
        }
        if s.fov_first.is_nan() {
            s.fov_first = s.fov_read;
        }
        let cut = self_ptr != s.last_self || s.welded || mode != s.last_mode;
        s.yaw_watch.watch(yaw, cut, JUMP_DEG);
        if mode != s.last_mode {
            s.last_mode = mode;
            s.welded = true;
        }
        let did_snap = self_ptr != s.last_self || s.welded;
        if did_snap {
            s.last_self = self_ptr;
            s.welded = false;
            s.s_yaw = yaw;
            s.s_pitch = pitch;
            s.s_dist = dist;
            s.s_focus = focus;
            s.v_yaw = 0.0;
            s.v_pitch = 0.0;
            s.v_dist = 0.0;
            s.v_focus = [0.0; 3];
        }
        let mut vf = s.v_focus;
        s.s_focus = if lag_pos > 0.0 {
            smooth_damp_vec3(s.s_focus, focus, &mut vf, lag_pos, dt)
        } else {
            focus
        };
        s.v_focus = vf;

        if lag_rot > 0.0 {
            let mut vy = s.v_yaw;
            let mut vp = s.v_pitch;
            let sy = s.s_yaw + wrap_deg(yaw - s.s_yaw);
            s.s_yaw = smooth_damp(s.s_yaw, sy, &mut vy, lag_rot, dt);
            s.s_pitch = smooth_damp(s.s_pitch, pitch, &mut vp, lag_rot, dt);
            s.v_yaw = vy;
            s.v_pitch = vp;
        } else {
            s.s_yaw = yaw;
            s.s_pitch = pitch;
        }
        let mut vd = s.v_dist;
        s.s_dist = if lag_zoom > 0.0 {
            smooth_damp(s.s_dist, dist, &mut vd, lag_zoom, dt)
        } else {
            dist
        };
        s.v_dist = vd;

        let out_p = (s.s_pitch + pitch_curve * (s.s_dist - pitch_ref)).clamp(lo, hi);
        s.out_pitch = out_p;
        let q = pose_quat(s.s_yaw, out_p);
        let fwd = quat_forward(q);
        let raw_pos = [
            s.s_focus[0] + s.s_dist * fwd[0],
            s.s_focus[1] + s.s_dist * fwd[1],
            s.s_focus[2] + s.s_dist * fwd[2],
        ];
        if did_snap || !offset_on {
            s.lift = want_lift;
            s.v_lift = 0.0;
        } else {
            let mut vl = s.v_lift;
            s.lift = smooth_damp(s.lift, want_lift, &mut vl, LIFT_EASE, dt);
            s.v_lift = vl;
        }
        s.head = stature.map_or(0.0, |t| t.head);
        let (pos, _) = rig_pos(raw_pos, q, off_x, off_y + s.lift);
        s.offset_on = offset_on;
        s.want_no_collision = offset_on || keep == KEEP_CLEAR_WALLS;
        s.pos = pos;
        s.fov_written = target_fov;
        (pos, q, did_snap, s.s_focus, keep)
    };
    if keep != KEEP_CLEAR_OFF {
        pos = keep_clear(pivot, pos, q, keep == KEEP_CLEAR_WALLS, dt, notify_cut);
        STATE.lock().pos = pos;
    }

    if notify_cut {
        crate::services::camera::bridge::notify_camera_cut();
    }
    sink.place(pos, q);
    sink.set_view_angle(target_fov);
}

/// Settle `CAMERA_FLAG_DISABLE_COLLISION` on `CNWCModule`.
pub fn settle_collision(mod_ptr: isize) {
    if mod_ptr == 0 {
        return;
    }
    let m = CNWCModule::new(mod_ptr);
    let flags = unsafe { m.camera_flags() };
    let (new_flags, new_we_set) = {
        let mut s = STATE.lock();
        let (nf, nws) = settle_collision_flag(flags, s.want_no_collision, s.we_set_flag);
        s.we_set_flag = nws;
        (nf, nws)
    };
    let _ = new_we_set;
    if new_flags != flags {
        unsafe { m.set_camera_flags(new_flags) };
    }
}

fn clear_predicted(mod_ptr: isize) {
    if mod_ptr == 0 || gate() == GATE_NOT_WORLD_CAMERA {
        return;
    }
    let m = CNWCModule::new(mod_ptr);
    unsafe {
        m.set_predict_yaw_impulse(0.0);
        m.set_predict_pitch_impulse(0.0);
    }
}

fn first_call() {
    let mut s = STATE.lock();
    if s.live {
        return;
    }
    s.live = true;
    LIVE_ATOMIC.store(true, Ordering::Release);
    let m = module();
    let ok = if m != 0 {
        unsafe { builds::global().probe_class_ptr("CNWCModule", m as *const u8) }
    } else {
        false
    };
    s.probe_ok = ok;
    PROBE_OK_ATOMIC.store(ok, Ordering::Release);
    drop(s);
    crate::runtime::log::global_info(if ok {
        "CameraService: first Control -- hook is LIVE"
    } else {
        "CameraService: layout probe failed -- passing the engine's answer through"
    });
}

fn record_pull_in(b: &CAurBehaviorCameraFollow) {
    let zoom_vel = unsafe { b.zoom_vel() };
    let dist = unsafe { b.dist() };
    let mut s = STATE.lock();
    if !s.dist_after.is_nan() && zoom_vel == 0.0 && dist < s.dist_after - 1e-4 {
        if s.offset_on {
            s.pull_ins_offset += 1;
        } else {
            s.pull_ins += 1;
        }
    }
}

/// Pre-solve edge called by `DbAnimCamera` when Alloy DB mode drives camera follow.
pub fn db_before(self_ptr: isize, dt: f32) {
    first_call();
    if self_ptr == 0 {
        return;
    }
    crate::services::camera::mouse_look::pump_raw();
    let b = CAurBehaviorCameraFollow::new(self_ptr);
    if unsafe { b.target() == 0 } {
        return;
    }
    record_pull_in(&b);
    if PROBE_OK_ATOMIC.load(Ordering::Acquire) && !crate::services::camera::free_cam::active() {
        recenter(self_ptr, dt);
    }
}

/// Post-solve edge called by `DbAnimCamera` when Alloy DB mode drives camera follow.
pub fn db_after(self_ptr: isize, dt: f32) {
    CALLS_IN_FRAME.fetch_add(1, Ordering::Relaxed);
    if self_ptr == 0 {
        STATE.lock().dist_after = f32::NAN;
        return;
    }
    let b = CAurBehaviorCameraFollow::new(self_ptr);
    if unsafe { b.target() == 0 } {
        STATE.lock().dist_after = f32::NAN;
        return;
    }
    STATE.lock().dist_after = unsafe { b.dist() };
    if !PROBE_OK_ATOMIC.load(Ordering::Acquire) {
        return;
    }
    adjust(self_ptr, dt);
    let m = module();
    settle_collision(m);
    clear_predicted(m);
}

unsafe extern "C" fn on_control(self_ptr: isize, dt: f32) -> i32 {
    crate::services::camera::mouse_look::pump_raw();
    let b = CAurBehaviorCameraFollow::new(self_ptr);
    let target = if self_ptr != 0 { unsafe { b.target() } } else { 0 };
    if target != 0 {
        record_pull_in(&b);
        if PROBE_OK_ATOMIC.load(Ordering::Acquire) && !crate::services::camera::free_cam::active() {
            recenter(self_ptr, dt);
        }
    }
    let r = if let Some(next) = unsafe { crate::services::read_slot::<fns::CameraFollowControlFn>(&NEXT_CONTROL) } {
        unsafe { next(self_ptr, dt) }
    } else {
        0
    };
    CALLS_IN_FRAME.fetch_add(1, Ordering::Relaxed);
    if target == 0 {
        STATE.lock().dist_after = f32::NAN;
        return r;
    }
    STATE.lock().dist_after = unsafe { b.dist() };
    first_call();
    if PROBE_OK_ATOMIC.load(Ordering::Acquire) {
        adjust(self_ptr, dt);
        let m = module();
        settle_collision(m);
        clear_predicted(m);
    }
    r
}

unsafe extern "C" fn on_turn_camera(mod_ptr: isize, deg: f32, impulse: i32) {
    let Some(orig) = (unsafe { crate::services::read_trampoline::<fns::TurnCameraFn>(&TURN_ORIG) }) else {
        return;
    };
    if impulse == 0 || mod_ptr == 0 {
        unsafe { orig(mod_ptr, deg, impulse) };
        return;
    }
    let m = CNWCModule::new(mod_ptr);
    let pitch = unsafe { m.predict_pitch_impulse() };
    unsafe { orig(mod_ptr, deg, impulse) };
    let wrote = unsafe { m.predict_pitch_impulse() };
    if wrote != pitch {
        unsafe {
            m.set_predict_yaw_impulse(wrote);
            m.set_predict_pitch_impulse(pitch);
        }
    }
}

unsafe extern "C" fn on_frame_end(_ctx: usize) {
    if let Some(line) = tick_period_line() {
        crate::runtime::log::global_info(&line);
    }
}

fn tick_period_line() -> Option<String> {
    let c = CALLS_IN_FRAME.swap(0, Ordering::Relaxed);
    let (stats, off_on, lift, head) = {
        let mut s = STATE.lock();
        if c < s.calls_min {
            s.calls_min = c;
        }
        if c > s.calls_max {
            s.calls_max = c;
        }
        s.frames += 1;
        if s.frames < 600 {
            return None;
        }
        let off_on = s.offset_on;
        let ps = extract_period_locked(&mut s, off_on);
        (ps, off_on, s.lift, s.head)
    };
    let _ = off_on;
    let g_idx = (stats.gate as usize).min(GATE_COUNT - 1);
    Some(format!(
        "[camera] Control {}..{} call(s)/present over {} presents; view angle first read {:.2}, {} rewrite(s) between ours; gate: {}, mode {}, yaw {:.1} pitch {:.1} dist {:.1}, offset {}; engine pull-ins {} (offset off) / {} (offset on); yaw jumps {} (largest step {:.1} deg); offset fit {:+.2} m for a head at {:.2} m",
        stats.calls_min,
        stats.calls_max,
        stats.frames,
        stats.fov_first,
        stats.fov_rewrites,
        GATE_NAMES[g_idx],
        stats.mode,
        stats.yaw,
        stats.pitch,
        stats.dist,
        if stats.offset_on != 0 { "on" } else { "off" },
        stats.pull_ins,
        stats.pull_ins_offset,
        stats.yaw_jumps,
        stats.yaw_max_step,
        lift,
        head,
    ))
}

fn extract_period_locked(s: &mut CameraState, offset_on: bool) -> CameraPeriodStats {
    let (jumps, max_step) = s.yaw_watch.take_period();
    let out = CameraPeriodStats {
        calls_min: s.calls_min,
        calls_max: s.calls_max,
        frames: s.frames,
        fov_first: s.fov_first,
        fov_rewrites: s.fov_rewrites,
        gate: s.gate,
        mode: s.mode,
        yaw: s.yaw,
        pitch: s.pitch,
        dist: s.dist,
        offset_on: u8::from(offset_on),
        pull_ins: s.pull_ins,
        pull_ins_offset: s.pull_ins_offset,
        yaw_jumps: jumps,
        yaw_max_step: max_step,
    };
    s.frames = 0;
    s.calls_min = i32::MAX;
    s.calls_max = 0;
    s.pull_ins = 0;
    s.pull_ins_offset = 0;
    out
}

pub fn take_period_stats(offset_on: bool) -> CameraPeriodStats {
    let mut s = STATE.lock();
    extract_period_locked(&mut s, offset_on)
}

pub fn report_stats() -> CameraReportStats {
    let s = STATE.lock();
    CameraReportStats {
        pos: s.pos,
        yaw: s.yaw,
        pitch: s.pitch,
        out_pitch: s.out_pitch,
        dist: s.dist,
        s_dist: s.s_dist,
        fov_read: s.fov_read,
        recenter_vel: s.recenter_vel,
        lift: s.lift,
        head: s.head,
        gate: s.gate,
        hold: s.hold,
        mode: s.mode,
        offset_on: u8::from(s.offset_on),
        live: u8::from(s.live),
        probe_ok: u8::from(s.probe_ok),
    }
}

pub fn gate_name(g: u8) -> &'static str {
    let idx = (g as usize).min(GATE_NAMES.len() - 1);
    GATE_NAMES[idx]
}

pub fn hold_name(h: u8) -> &'static str {
    let idx = (h as usize).min(HOLD_NAMES.len() - 1);
    HOLD_NAMES[idx]
}

pub fn init(ctx: &mut HostContext<'_>) -> u8 {
    if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
        return 0;
    }
    if !crate::services::require_syms(
        ctx,
        &[
            SymId::CameraFollowControl,
            SymId::AppManager,
            SymId::GetModule,
            SymId::GetGameObject,
        ],
        "CameraService",
    ) {
        return 0;
    }
    let sym = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
    APP_MGR_SYM.store(core::ptr::with_exposed_provenance_mut(sym as usize), Ordering::Release);

    crate::services::camera::stature::init(ctx);
    let alloy = crate::services::camera::bridge::alloy_on();
    if alloy {
        ctx.log
            .info("CameraService: layered on the scene database's own camera-follow solve (CX-120)");
    } else {
        let next = ctx.hooks.chain_sym(
            SymId::CameraFollowControl,
            on_control as *const () as usize as isize,
            10,
        );
        NEXT_CONTROL.store(next.cast::<c_void>(), Ordering::Release);
        if next.is_null() {
            ctx.log.info("CameraService: standing down (Control chain refused)");
            return 0;
        }
        ctx.log.info("CameraService: chained on CAurBehaviorCameraFollow::Control");
    }

    if ctx.symbols.resolve(ctx.builds, SymId::TurnCamera) > 0 {
        let orig = ctx
            .hooks
            .install_sym(SymId::TurnCamera, on_turn_camera as *const () as usize as isize);
        TURN_ORIG.store(core::ptr::with_exposed_provenance_mut(orig as usize), Ordering::Release);
        if orig == 0 {
            ctx.log.info("CameraService: TurnCamera hook refused -- the pull-in keeps predicting a drag's turn as a tilt");
        } else {
            ctx.log.info("CameraService: hooked CNWCModule::TurnCamera (the pull-in's predicted impulses)");
        }
    } else {
        ctx.log.info("CameraService: TurnCamera unresolved -- standing down TurnCamera");
    }

    let _ = ctx.frames.register_native(
        PHASE_POST_PRESENT,
        50,
        on_frame_end,
        0,
        "CameraService",
    );
    if alloy { 2 } else { 1 }
}

#[cfg(test)]
pub fn set_mode_for_test(mode: i32) {
    MODE_ATOMIC.store(mode, Ordering::Release);
}

pub fn reset_for_test() {
    *STATE.lock() = CameraState::new();
    crate::services::camera::stature::reset_for_test();
    CALLS_IN_FRAME.store(0, Ordering::Release);
    LIVE_ATOMIC.store(false, Ordering::Release);
    PROBE_OK_ATOMIC.store(false, Ordering::Release);
    GATE_ATOMIC.store(GATE_NO_MODULE as i32, Ordering::Release);
    MODE_ATOMIC.store(-1, Ordering::Release);
    APP_MGR_SYM.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_CONTROL.store(core::ptr::null_mut(), Ordering::Release);
    TURN_ORIG.store(core::ptr::null_mut(), Ordering::Release);
}
