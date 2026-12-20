//! Verus-verified camera gate/collision/locomotion/feedback/debounce logic and pure `#![no_std]`
//! 3D camera, free-cam, head-tracking, and aim-assist projection math (`CameraService.cs`,
//! `FreeCameraService.cs`, `HeadTrackService.cs`, `ActionFeedback.cs`, `AimAssist.cs`).

use core::f32::consts::PI;

use crate::math::{
    atan2_f32, clamp_f32, cos_f32, max_f32, round_ties_even_f32, sin_f32,
};
pub use crate::math::{
    abs_f32, asin_f32, quat_forward, quat_mul, quat_right, quat_transform, quat_y_axis, sqrt_f32,
    tan_f32,
};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_ACTIVE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_NO_MODULE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_NOT_WORLD_CAMERA: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_DIALOG: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_CUTSCENE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_CLEAR_VIEW: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_ATTACHED: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_LOCKED: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_MODE: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_OFF: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_COUNT: usize = 10;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_RECENTERING: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_OFF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_NO_CREATURE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_ORBITING: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_GRACE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_LATERAL: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_DEAD_ZONE: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_IDLE: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_CENTERED: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_COMBAT: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_COUNT: usize = 10;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_USER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_GATE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_COMBAT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_NO_CREATURE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_LEASH: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_DISABLED: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_COUNT: usize = 7;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRIVE_ACTION_FIRST: u32 = 0x57;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRIVE_ACTION_LAST: u32 = 0x5d;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRIVE_ACTION_COUNT: usize = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRIVE_SLOT_FWD_WALK: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRIVE_SLOT_FWD_RUN: usize = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLIGHT_UP: usize = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLIGHT_DOWN: usize = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLIGHT_ROLL_L: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLIGHT_ROLL_R: usize = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLIGHT_KEY_COUNT: usize = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAMERA_FLAG_DISABLE_COLLISION: i32 = 0x02;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAJOR_INPUT: u8 = 0x06;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAJOR_GROUP_INPUT: u8 = 0x26;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MINOR_ATTACK: u8 = 0x02;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MINOR_USE_FEAT: u8 = 0x06;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MINOR_USE_SKILL: u8 = 0x07;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MINOR_CANCEL_ACTION: u8 = 0x09;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MINOR_DIALOG: u8 = 0x0d;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MINOR_USE_ITEM: u8 = 0x10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MINOR_USE_OBJECT: u8 = 0x11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MINOR_CAST_SPELL: u8 = 0x17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MINOR_TARGET_SELECTED: u8 = 0x1c;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HEADER_BYTES: u32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAST_SPELL_FLAGS_OFF: usize = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AI_STATE_ATTACKING: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOTKEY_DEBOUNCE_MS: u64 = 250;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_INVALID: u32 = 0x7f00_0000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_CREATURE: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_PLACEABLE: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_DOOR: u8 = 0x0a;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUND_TARGET_TYPE: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CURSOR_MAGIC: i32 = 0x1d;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CURSOR_HEAL: i32 = 0x37;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_BIT_SELF: u16 = 0x01;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_BIT_CREATURE: u16 = 0x02;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_BIT_GROUND: u16 = 0x04;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACTION_TARGET_LEAVE_UP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACTION_TARGET_FIRE_HOVERED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACTION_TARGET_FIRE_SELF: u8 = 2;

pub const GATE_NAMES: [&str; GATE_COUNT] = [
    "active",
    "no module",
    "not the world camera",
    "dialog camera",
    "cutscene",
    "clear-view pending",
    "attached elsewhere",
    "server lock",
    "unknown camera mode",
    "CX camera off for this mode",
];

pub const HOLD_NAMES: [&str; HOLD_COUNT] = [
    "recentering",
    "off for this mode",
    "no player creature",
    "orbiting",
    "orbit grace",
    "strafing or backing",
    "in the dead-zone",
    "idle",
    "centered",
    "in combat, moved by the game",
];

pub const WHY_NAMES: [&str; WHY_COUNT] = [
    "",
    "",
    "camera held down",
    "in combat",
    "no player creature",
    "at the leash",
    "disabled",
];

pub const DEG: f32 = PI / 180.0;
pub const PITCH_FLOOR: f32 = 0.5;
pub const PITCH_CEIL: f32 = 179.5;
pub const FREE_PITCH_FLOOR: f32 = 1.0;
pub const FREE_PITCH_CEIL: f32 = 179.0;
pub const FREE_FAST_MUL: f32 = 4.0;
pub const FREE_ROLL_RATE: f32 = 60.0;
pub const TIE_ZONE: f32 = 150.0;
pub const JUMP_DEG: f32 = 30.0;
pub const EASE_GAIN: f32 = 3.0;
pub const SETTLED: f32 = 1.0;
pub const AIM_RATE: f32 = 720.0;
pub const AIM_GAIN: f32 = 8.0;
pub const RELEASE_OVER: f32 = 20.0;
pub const RELEASE_HYSTERESIS: f32 = 10.0;
pub const HEAD_BLEND: f32 = 0.25;
pub const HEAD_REACH: f32 = 1.0e9;
pub const CREATURE_LIFT: f32 = 1.0;
pub const PLACEABLE_LIFT: f32 = 0.5;
pub const DOOR_LIFT: f32 = 1.0;
pub const ASSIST_DEPTH_PX_PER_M: f32 = 3.0;
pub const FOV_RADIAN_CEILING: f32 = 3.2;
pub const NO_POINT: i64 = -1;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct YawWatchState {
    pub prev: f32,
    pub max: f32,
    pub jumps: i32,
}

impl YawWatchState {
    pub const fn new() -> Self {
        Self {
            prev: f32::NAN,
            max: 0.0,
            jumps: 0,
        }
    }
}

impl Default for YawWatchState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct HeadClampLatch {
    pub released: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub struct Projector {
    pub eye_x: f32,
    pub eye_y: f32,
    pub eye_z: f32,
    pub fwd_x: f32,
    pub fwd_y: f32,
    pub fwd_z: f32,
    pub right_x: f32,
    pub right_y: f32,
    pub right_z: f32,
    pub up_x: f32,
    pub up_y: f32,
    pub up_z: f32,
    pub cx: f32,
    pub cy: f32,
    pub tan_half: f32,
    pub aspect: f32,
    pub near: f32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExHeadClampLatch(HeadClampLatch);

    #[verifier::external_type_specification]
    pub struct ExYawWatchState(YawWatchState);

    #[verifier::external_type_specification]
    pub struct ExProjector(Projector);

    pub proof fn lemma_settle_flag_bits(flags: i32)
        by (bit_vector)
        ensures
            ((flags | 2i32) & !2i32) == (flags & !2i32),
            ((flags & !2i32) & !2i32) == (flags & !2i32),
    {}
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        rig_wants_off && (flags & CAMERA_FLAG_DISABLE_COLLISION) == 0 ==>
            r.0 == (flags | CAMERA_FLAG_DISABLE_COLLISION) && r.1,
        rig_wants_off && (flags & CAMERA_FLAG_DISABLE_COLLISION) != 0 ==>
            r.0 == flags && r.1 == we_set,
        !rig_wants_off && we_set ==>
            r.0 == (flags & !CAMERA_FLAG_DISABLE_COLLISION) && !r.1,
        !rig_wants_off && !we_set ==>
            r.0 == flags && !r.1,
))]
pub const fn settle_collision_flag(flags: i32, rig_wants_off: bool, we_set: bool) -> (i32, bool) {
    if rig_wants_off {
        if (flags & CAMERA_FLAG_DISABLE_COLLISION) == 0 {
            (flags | CAMERA_FLAG_DISABLE_COLLISION, true)
        } else {
            (flags, we_set)
        }
    } else if we_set {
        (flags & !CAMERA_FLAG_DISABLE_COLLISION, false)
    } else {
        (flags, false)
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (anim == 2 || anim == 3 || anim == 4 || anim == 0x4e || anim == 0x4f || (anim >= 0x54 && anim <= 0x57)),
))]
pub const fn is_locomotion_anim(anim: i16) -> bool {
    anim == 2
        || anim == 3
        || anim == 4
        || anim == 0x4e
        || anim == 0x4f
        || (anim >= 0x54 && anim <= 0x57)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (gate != GATE_ACTIVE && gate != GATE_NOT_WORLD_CAMERA && gate != GATE_OFF),
))]
pub const fn gate_blocks_mouse_look(gate: u8) -> bool {
    gate != GATE_ACTIVE && gate != GATE_NOT_WORLD_CAMERA && gate != GATE_OFF
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !has_module ==> r == GATE_NO_MODULE,
        has_module && !world_cam ==> r == GATE_NOT_WORLD_CAMERA,
        has_module && world_cam && dialog ==> r == GATE_DIALOG,
        has_module && world_cam && !dialog && cutscene ==> r == GATE_CUTSCENE,
        has_module && world_cam && !dialog && !cutscene && clear_view ==> r == GATE_CLEAR_VIEW,
        has_module && world_cam && !dialog && !cutscene && !clear_view && !attached_match ==> r == GATE_ATTACHED,
        has_module && world_cam && !dialog && !cutscene && !clear_view && attached_match && locked ==> r == GATE_LOCKED,
        has_module && world_cam && !dialog && !cutscene && !clear_view && attached_match && !locked && (mode < 0 || mode >= 3) ==> r == GATE_MODE,
        has_module && world_cam && !dialog && !cutscene && !clear_view && attached_match && !locked && mode >= 0 && mode < 3 && !mode_enabled ==> r == GATE_OFF,
        has_module && world_cam && !dialog && !cutscene && !clear_view && attached_match && !locked && mode >= 0 && mode < 3 && mode_enabled ==> r == GATE_ACTIVE,
        (r as usize) < GATE_COUNT,
))]
pub const fn classify_gate(
    has_module: bool,
    world_cam: bool,
    dialog: bool,
    cutscene: bool,
    clear_view: bool,
    attached_match: bool,
    locked: bool,
    mode: i32,
    mode_enabled: bool,
) -> u8 {
    if !has_module {
        return GATE_NO_MODULE;
    }
    if !world_cam {
        return GATE_NOT_WORLD_CAMERA;
    }
    if dialog {
        return GATE_DIALOG;
    }
    if cutscene {
        return GATE_CUTSCENE;
    }
    if clear_view {
        return GATE_CLEAR_VIEW;
    }
    if !attached_match {
        return GATE_ATTACHED;
    }
    if locked {
        return GATE_LOCKED;
    }
    if mode < 0 || mode >= 3 {
        return GATE_MODE;
    }
    if mode_enabled {
        GATE_ACTIVE
    } else {
        GATE_OFF
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (major == MAJOR_INPUT || major == MAJOR_GROUP_INPUT),
))]
pub const fn is_feedback_major(major: u8) -> bool {
    major == MAJOR_INPUT || major == MAJOR_GROUP_INPUT
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        bytes >= HEADER_BYTES,
    ensures
        (minor == MINOR_ATTACK || minor == MINOR_DIALOG || minor == MINOR_USE_OBJECT || minor == MINOR_TARGET_SELECTED) ==> r == 7,
        minor == MINOR_USE_SKILL ==> r == 9,
        minor == MINOR_USE_FEAT ==> r == 11,
        minor == MINOR_USE_ITEM && ((bytes - HEADER_BYTES) == 9 || (bytes - HEADER_BYTES) == 21) ==> r == 12,
        minor == MINOR_USE_ITEM && ((bytes - HEADER_BYTES) == 10 || (bytes - HEADER_BYTES) == 22) ==> r == 13,
        minor == MINOR_USE_ITEM && ((bytes - HEADER_BYTES) != 9 && (bytes - HEADER_BYTES) != 21 && (bytes - HEADER_BYTES) != 10 && (bytes - HEADER_BYTES) != 22) ==> r == 0,
        minor == MINOR_CAST_SPELL && (bytes as usize) > CAST_SPELL_FLAGS_OFF && (cast_flags & 1) != 0 ==> r == 15,
        minor == MINOR_CAST_SPELL && !((bytes as usize) > CAST_SPELL_FLAGS_OFF && (cast_flags & 1) != 0) ==> r == 0,
        r == -1 || r == 0 || r == 7 || r == 9 || r == 11 || r == 12 || r == 13 || r == 15,
))]
pub const fn feedback_target_offset(minor: u8, bytes: u32, cast_flags: u8) -> i32 {
    match minor {
        MINOR_ATTACK | MINOR_DIALOG | MINOR_USE_OBJECT | MINOR_TARGET_SELECTED => 7,
        MINOR_USE_SKILL => 9,
        MINOR_USE_FEAT => 11,
        MINOR_USE_ITEM => match bytes - HEADER_BYTES {
            9 | 21 => 12,
            10 | 22 => 13,
            _ => 0,
        },
        MINOR_CAST_SPELL => {
            if (bytes as usize) > CAST_SPELL_FLAGS_OFF && (cast_flags & 1) != 0 {
                15
            } else {
                0
            }
        }
        _ => -1,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !has_panel ==> r == 0i32,
        has_panel && queued_count <= 0 ==> r == if has_current { 1i32 } else { 0i32 },
        has_panel && queued_count > 0 && queued_count < i32::MAX ==> (r as int) == (queued_count as int) + (if has_current { 1int } else { 0int }),
        r >= 0i32,
))]
pub const fn feedback_pending_count(has_panel: bool, has_current: bool, queued_count: i32) -> i32 {
    if !has_panel {
        return 0;
    }
    let cur: i32 = if has_current { 1 } else { 0 };
    if queued_count <= 0 {
        cur
    } else if queued_count == i32::MAX {
        i32::MAX
    } else {
        queued_count + cur
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !has_prev ==> r,
        has_prev && window_ms == 0 ==> r,
        has_prev && window_ms > 0 && now_ms < last_ms ==> r,
        has_prev && window_ms > 0 && now_ms >= last_ms ==> (r <==> (now_ms - last_ms) >= window_ms),
))]
pub const fn debounce_allows(has_prev: bool, last_ms: u64, now_ms: u64, window_ms: u64) -> bool {
    if !has_prev || window_ms == 0 {
        return true;
    }
    if now_ms < last_ms {
        return true;
    }
    (now_ms - last_ms) >= window_ms
}

/// Decides how Action Camera resolves a newly activated `CActionTarget`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !takes_object ==> r == ACTION_TARGET_LEAVE_UP,
        takes_object && has_valid_hovered ==> r == ACTION_TARGET_FIRE_HOVERED,
        (r == ACTION_TARGET_FIRE_SELF) ==> (
            takes_object
            && !has_valid_hovered
            && has_player
            && (is_healers_kit
                || (has_spell
                    && !spell_hostile
                    && (spell_target_type & TARGET_BIT_SELF) != 0
                    && !allows_ground
                    && (spell_target_type & TARGET_BIT_GROUND) == 0))
        ),
        (takes_object && !has_valid_hovered && has_player && is_healers_kit) ==> r == ACTION_TARGET_FIRE_SELF,
        (takes_object
            && !has_valid_hovered
            && has_player
            && has_spell
            && !spell_hostile
            && (spell_target_type & TARGET_BIT_SELF) != 0
            && !allows_ground
            && (spell_target_type & TARGET_BIT_GROUND) == 0) ==> r == ACTION_TARGET_FIRE_SELF,
        spell_hostile && !is_healers_kit ==> r != ACTION_TARGET_FIRE_SELF,
        r == ACTION_TARGET_LEAVE_UP || r == ACTION_TARGET_FIRE_HOVERED || r == ACTION_TARGET_FIRE_SELF,
))]
pub const fn decide_action_target_activate(
    takes_object: bool,
    allows_ground: bool,
    has_valid_hovered: bool,
    has_spell: bool,
    spell_target_type: u16,
    spell_hostile: bool,
    is_healers_kit: bool,
    has_player: bool,
) -> u8 {
    if !takes_object {
        return ACTION_TARGET_LEAVE_UP;
    }
    if has_valid_hovered {
        return ACTION_TARGET_FIRE_HOVERED;
    }
    if !has_player {
        return ACTION_TARGET_LEAVE_UP;
    }
    if is_healers_kit {
        return ACTION_TARGET_FIRE_SELF;
    }
    if has_spell
        && !spell_hostile
        && (spell_target_type & TARGET_BIT_SELF) != 0
        && !allows_ground
        && (spell_target_type & TARGET_BIT_GROUND) == 0
    {
        return ACTION_TARGET_FIRE_SELF;
    }
    ACTION_TARGET_LEAVE_UP
}

/// Returns the first free-camera flight slot (`0..4`) bound to SDL keycode `sym`, or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        -1 <= r && r < FLIGHT_KEY_COUNT as i32,
        sym <= 0 ==> r == -1,
        r >= 0 ==> codes[r as int] == sym,
        r == 0 ==> sym > 0 && codes[0] == sym,
        r == 1 ==> sym > 0 && codes[0] != sym && codes[1] == sym,
        r == 2 ==> sym > 0 && codes[0] != sym && codes[1] != sym && codes[2] == sym,
        r == 3 ==> sym > 0 && codes[0] != sym && codes[1] != sym && codes[2] != sym && codes[3] == sym,
        r == -1 ==> sym <= 0 || (codes[0] != sym && codes[1] != sym && codes[2] != sym && codes[3] != sym),
))]
pub const fn free_cam_flight_slot(codes: [i32; FLIGHT_KEY_COUNT], sym: i32) -> i32 {
    if sym <= 0 {
        return -1;
    }
    if codes[FLIGHT_UP] == sym {
        FLIGHT_UP as i32
    } else if codes[FLIGHT_DOWN] == sym {
        FLIGHT_DOWN as i32
    } else if codes[FLIGHT_ROLL_L] == sym {
        FLIGHT_ROLL_L as i32
    } else if codes[FLIGHT_ROLL_R] == sym {
        FLIGHT_ROLL_R as i32
    } else {
        -1
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (s > 0 && (s == flight_scs[0] || s == flight_scs[1] || s == flight_scs[2] || s == flight_scs[3])),
))]
const fn sc_in_flight(s: i32, flight_scs: [i32; FLIGHT_KEY_COUNT]) -> bool {
    s > 0
        && (s == flight_scs[FLIGHT_UP]
            || s == flight_scs[FLIGHT_DOWN]
            || s == flight_scs[FLIGHT_ROLL_L]
            || s == flight_scs[FLIGHT_ROLL_R])
}

/// True when a free-camera flight key press on scancode `sc` must yield to the engine's drive
/// keybinds (`drive_scs` ordered for actions `0x57..=0x5d`: strafe L/R, fwd walk, fwd run, back,
/// turn L/R). Single-slot axes always yield; a forward key yields only when the sibling forward
/// key is unbound, shares the same scancode, or also collides with a flight key.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        sc <= 0 ==> !r,
        sc > 0 && (drive_scs[0] == sc || drive_scs[1] == sc || drive_scs[4] == sc || drive_scs[5] == sc || drive_scs[6] == sc) ==> r,
        sc > 0 && drive_scs[DRIVE_SLOT_FWD_WALK as int] == sc
            && (drive_scs[DRIVE_SLOT_FWD_RUN as int] <= 0
                || drive_scs[DRIVE_SLOT_FWD_RUN as int] == sc
                || (drive_scs[DRIVE_SLOT_FWD_RUN as int] > 0
                    && (drive_scs[DRIVE_SLOT_FWD_RUN as int] == flight_scs[0]
                        || drive_scs[DRIVE_SLOT_FWD_RUN as int] == flight_scs[1]
                        || drive_scs[DRIVE_SLOT_FWD_RUN as int] == flight_scs[2]
                        || drive_scs[DRIVE_SLOT_FWD_RUN as int] == flight_scs[3]))) ==> r,
        sc > 0 && drive_scs[DRIVE_SLOT_FWD_RUN as int] == sc
            && (drive_scs[DRIVE_SLOT_FWD_WALK as int] <= 0
                || drive_scs[DRIVE_SLOT_FWD_WALK as int] == sc
                || (drive_scs[DRIVE_SLOT_FWD_WALK as int] > 0
                    && (drive_scs[DRIVE_SLOT_FWD_WALK as int] == flight_scs[0]
                        || drive_scs[DRIVE_SLOT_FWD_WALK as int] == flight_scs[1]
                        || drive_scs[DRIVE_SLOT_FWD_WALK as int] == flight_scs[2]
                        || drive_scs[DRIVE_SLOT_FWD_WALK as int] == flight_scs[3]))) ==> r,
        sc > 0
            && drive_scs[0] != sc && drive_scs[1] != sc && drive_scs[4] != sc && drive_scs[5] != sc && drive_scs[6] != sc
            && drive_scs[DRIVE_SLOT_FWD_WALK as int] == sc
            && drive_scs[DRIVE_SLOT_FWD_RUN as int] != sc
            && drive_scs[DRIVE_SLOT_FWD_RUN as int] > 0
            && drive_scs[DRIVE_SLOT_FWD_RUN as int] != flight_scs[0]
            && drive_scs[DRIVE_SLOT_FWD_RUN as int] != flight_scs[1]
            && drive_scs[DRIVE_SLOT_FWD_RUN as int] != flight_scs[2]
            && drive_scs[DRIVE_SLOT_FWD_RUN as int] != flight_scs[3] ==> !r,
        sc > 0
            && drive_scs[0] != sc && drive_scs[1] != sc && drive_scs[4] != sc && drive_scs[5] != sc && drive_scs[6] != sc
            && drive_scs[DRIVE_SLOT_FWD_RUN as int] == sc
            && drive_scs[DRIVE_SLOT_FWD_WALK as int] != sc
            && drive_scs[DRIVE_SLOT_FWD_WALK as int] > 0
            && drive_scs[DRIVE_SLOT_FWD_WALK as int] != flight_scs[0]
            && drive_scs[DRIVE_SLOT_FWD_WALK as int] != flight_scs[1]
            && drive_scs[DRIVE_SLOT_FWD_WALK as int] != flight_scs[2]
            && drive_scs[DRIVE_SLOT_FWD_WALK as int] != flight_scs[3] ==> !r,
        (drive_scs[0] != sc && drive_scs[1] != sc && drive_scs[2] != sc && drive_scs[3] != sc
            && drive_scs[4] != sc && drive_scs[5] != sc && drive_scs[6] != sc) ==> !r,
))]
pub const fn free_cam_yields_to_drive(
    sc: i32,
    drive_scs: [i32; DRIVE_ACTION_COUNT],
    flight_scs: [i32; FLIGHT_KEY_COUNT],
) -> bool {
    if sc <= 0 {
        return false;
    }
    if drive_scs[0] == sc
        || drive_scs[1] == sc
        || drive_scs[4] == sc
        || drive_scs[5] == sc
        || drive_scs[6] == sc
    {
        return true;
    }
    if drive_scs[DRIVE_SLOT_FWD_WALK] == sc {
        let other = drive_scs[DRIVE_SLOT_FWD_RUN];
        if other <= 0 || other == sc || sc_in_flight(other, flight_scs) {
            return true;
        }
    }
    if drive_scs[DRIVE_SLOT_FWD_RUN] == sc {
        let other = drive_scs[DRIVE_SLOT_FWD_WALK];
        if other <= 0 || other == sc || sc_in_flight(other, flight_scs) {
            return true;
        }
    }
    false
}

/// Steps one free-camera flight key state transition, returning `(next_held, swallow)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        down && held ==> (r.0 && r.1),
        down && !held && yields_to_drive ==> (!r.0 && !r.1),
        down && !held && !yields_to_drive ==> (r.0 && r.1),
        !down && held ==> (!r.0 && r.1),
        !down && !held ==> (!r.0 && !r.1),
))]
pub const fn free_cam_flight_key_step(
    down: bool,
    held: bool,
    yields_to_drive: bool,
) -> (bool, bool) {
    if down {
        if held {
            (true, true)
        } else if yields_to_drive {
            (false, false)
        } else {
            (true, true)
        }
    } else if held {
        (false, true)
    } else {
        (false, false)
    }
}

pub const fn feedback_kind_name(minor: u8) -> &'static str {
    match minor {
        MINOR_ATTACK => "attack",
        MINOR_USE_FEAT => "feat",
        MINOR_USE_SKILL => "skill",
        MINOR_DIALOG => "talk",
        MINOR_USE_ITEM => "item",
        MINOR_USE_OBJECT => "use",
        MINOR_CAST_SPELL => "cast",
        MINOR_TARGET_SELECTED => "target",
        _ => "-",
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn pose_quat(yaw_deg: f32, pitch_deg: f32) -> [f32; 4] {
    let hy = yaw_deg * DEG * 0.5;
    let hp = pitch_deg * DEG * 0.5;
    let (sy, cy) = (sin_f32(hy), cos_f32(hy));
    let (sp, cp) = (sin_f32(hp), cos_f32(hp));
    [cy * sp, sy * sp, sy * cp, cy * cp]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn pose_roll_quat(yaw_deg: f32, pitch_deg: f32, roll_deg: f32) -> [f32; 4] {
    if roll_deg == 0.0 {
        return pose_quat(yaw_deg, pitch_deg);
    }
    let hr = roll_deg * DEG * 0.5;
    let (sr, cr) = (sin_f32(hr), cos_f32(hr));
    quat_mul(pose_quat(yaw_deg, pitch_deg), [0.0, 0.0, sr, cr])
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn yaw_of_quat(q: [f32; 4]) -> f32 {
    let x = 2.0 * (q[0] * q[1] - q[3] * q[2]);
    let y = 1.0 - 2.0 * (q[0] * q[0] + q[2] * q[2]);
    if x == 0.0 && y == 0.0 {
        0.0
    } else {
        atan2_f32(-x, y) / DEG
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn facing_yaw(x: f32, y: f32) -> f32 {
    if x == 0.0 && y == 0.0 {
        0.0
    } else {
        atan2_f32(-x, y) / DEG
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn rotation_arc(a: [f32; 3], b: [f32; 3]) -> [f32; 4] {
    let la = sqrt_f32(a[0] * a[0] + a[1] * a[1] + a[2] * a[2]);
    let lb = sqrt_f32(b[0] * b[0] + b[1] * b[1] + b[2] * b[2]);
    let ax = if la > 0.0 { a[0] / la } else { 0.0 };
    let ay = if la > 0.0 { a[1] / la } else { 0.0 };
    let az = if la > 0.0 { a[2] / la } else { 0.0 };
    let bx = if lb > 0.0 { b[0] / lb } else { 0.0 };
    let by = if lb > 0.0 { b[1] / lb } else { 0.0 };
    let bz = if lb > 0.0 { b[2] / lb } else { 0.0 };
    let d = ax * bx + ay * by + az * bz;
    if d <= -1.0 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let cx = ay * bz - az * by;
    let cy = az * bx - ax * bz;
    let cz = ax * by - ay * bx;
    let s = sqrt_f32((d + 1.0) * 2.0);
    [cx / s, cy / s, cz / s, s * 0.5]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn wrap_deg(deg: f32) -> f32 {
    deg - 360.0 * round_ties_even_f32(deg / 360.0)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn smooth_damp(cur: f32, target: f32, vel: &mut f32, smooth: f32, dt: f32) -> f32 {
    let omega = 2.0 / max_f32(smooth, 1e-4);
    let x = omega * dt;
    let exp = 1.0 / (1.0 + x + 0.48 * x * x + 0.235 * x * x * x);
    let change = cur - target;
    let temp = (*vel + omega * change) * dt;
    *vel = (*vel - omega * temp) * exp;
    target + (change + temp) * exp
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn smooth_damp_vec3(
    cur: [f32; 3],
    target: [f32; 3],
    vel: &mut [f32; 3],
    smooth: f32,
    dt: f32,
) -> [f32; 3] {
    [
        smooth_damp(cur[0], target[0], &mut vel[0], smooth, dt),
        smooth_damp(cur[1], target[1], &mut vel[1], smooth, dt),
        smooth_damp(cur[2], target[2], &mut vel[2], smooth, dt),
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn rig_pos(pos: [f32; 3], q: [f32; 4], off_x: f32, off_y: f32) -> ([f32; 3], bool) {
    let offset_on = off_x != 0.0 || off_y != 0.0;
    if !offset_on {
        return (pos, false);
    }
    let r = quat_right(q);
    (
        [
            pos[0] + off_x * r[0],
            pos[1] + off_x * r[1],
            pos[2] + off_x * r[2] + off_y,
        ],
        true,
    )
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn aim_pitch_bisect(
    d: f32,
    r: f32,
    h: f32,
    band: f32,
    lo_in: f32,
    hi_in: f32,
    base_pitch: &mut f32,
) -> f32 {
    let elev = |p: f32| -> f32 {
        let rad = p * DEG;
        let (sn, cs) = (sin_f32(rad), cos_f32(rad));
        atan2_f32(h - d * cs, r + d * sn) / DEG - (p - 90.0)
    };
    *base_pitch = clamp_f32(*base_pitch, lo_in, hi_in);
    let e = elev(*base_pitch);
    if abs_f32(e) <= band {
        return *base_pitch;
    }
    let (want, mut lo, mut hi) = if e > 0.0 {
        (band, *base_pitch, hi_in)
    } else {
        (-band, lo_in, *base_pitch)
    };
    if elev(lo) <= want {
        return lo;
    }
    if elev(hi) >= want {
        return hi;
    }
    for _ in 0..20 {
        let mid = 0.5 * (lo + hi);
        if elev(mid) > want {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn leash_clamp(want: [f32; 3], anchor: [f32; 3], leash_r: f32) -> ([f32; 3], bool) {
    let dx = want[0] - anchor[0];
    let dy = want[1] - anchor[1];
    let dz = want[2] - anchor[2];
    let len = sqrt_f32(dx * dx + dy * dy + dz * dz);
    if len > leash_r && len > 0.0 {
        let scale = leash_r / len;
        (
            [
                anchor[0] + dx * scale,
                anchor[1] + dy * scale,
                anchor[2] + dz * scale,
            ],
            true,
        )
    } else {
        (want, false)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn head_clamp(
    latch: &mut HeadClampLatch,
    want_yaw: f32,
    want_pitch: f32,
    arc_h: f32,
    arc_v: f32,
) -> (f32, f32) {
    let over = if arc_h > 0.0 {
        abs_f32(want_yaw) - arc_h
    } else {
        0.0
    };
    if over > RELEASE_OVER {
        latch.released = true;
    } else if over < RELEASE_OVER - RELEASE_HYSTERESIS {
        latch.released = false;
    }
    let yaw = if latch.released {
        0.0
    } else {
        clamp_f32(want_yaw, -arc_h, arc_h)
    };
    let pitch = clamp_f32(want_pitch, -arc_v, arc_v);
    (yaw, pitch)
}

impl YawWatchState {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn watch(&mut self, yaw: f32, cut: bool, jump_deg: f32) {
        let step = if cut || self.prev.is_nan() {
            0.0
        } else {
            abs_f32(wrap_deg(yaw - self.prev))
        };
        self.prev = yaw;
        if step > jump_deg {
            self.jumps += 1;
        }
        if step > self.max {
            self.max = step;
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn take_period(&mut self) -> (i32, f32) {
        let out = (self.jumps, self.max);
        self.jumps = 0;
        self.max = 0.0;
        out
    }
}

impl Projector {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn from_camera(
        eye: [f32; 3],
        rot_xyzw: [f32; 4],
        fov: f32,
        vw: f32,
        vh: f32,
        near: f32,
        cx: i32,
        cy: i32,
    ) -> Option<Self> {
        if cx <= 0 || cy <= 0 || !(fov > 0.0) {
            return None;
        }
        let fwd = quat_transform(rot_xyzw, [0.0, 0.0, -1.0]);
        let right = quat_transform(rot_xyzw, [1.0, 0.0, 0.0]);
        let up = quat_transform(rot_xyzw, [0.0, 1.0, 0.0]);
        let aspect = if vh > 0.0 {
            vw / vh
        } else {
            cx as f32 / cy as f32
        };
        let half = fov * if fov > FOV_RADIAN_CEILING { PI / 360.0 } else { 0.5 };
        Some(Self {
            eye_x: eye[0],
            eye_y: eye[1],
            eye_z: eye[2],
            fwd_x: fwd[0],
            fwd_y: fwd[1],
            fwd_z: fwd[2],
            right_x: right[0],
            right_y: right[1],
            right_z: right[2],
            up_x: up[0],
            up_y: up[1],
            up_z: up[2],
            cx: cx as f32,
            cy: cy as f32,
            tan_half: tan_f32(half),
            aspect,
            near: if near > 0.0 { near } else { 0.1 },
        })
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn screen(&self, world: [f32; 3]) -> Option<([f32; 2], f32)> {
        let dx = world[0] - self.eye_x;
        let dy = world[1] - self.eye_y;
        let dz = world[2] - self.eye_z;
        let ez = dx * self.fwd_x + dy * self.fwd_y + dz * self.fwd_z;
        if ez <= self.near {
            return None;
        }
        let rx = dx * self.right_x + dy * self.right_y + dz * self.right_z;
        let ry = dx * self.up_x + dy * self.up_y + dz * self.up_z;
        let sx = self.cx + rx / (ez * self.tan_half * self.aspect) * self.cx;
        let sy = self.cy - ry / (ez * self.tan_half) * self.cy;
        Some(([sx, sy], ez))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near3(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        let dz = a[2] - b[2];
        sqrt_f32(dx * dx + dy * dy + dz * dz) < tol
    }

    fn quat_len(q: [f32; 4]) -> f32 {
        sqrt_f32(q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3])
    }

    #[test]
    fn camera_service_selfcheck_math() {
        assert!(near3(quat_forward(pose_quat(0.0, 0.0)), [0.0, 0.0, 1.0], 1e-4));
        assert!(near3(quat_forward(pose_quat(0.0, 90.0)), [0.0, -1.0, 0.0], 1e-4));
        let fy = quat_forward(pose_quat(90.0, 90.0));
        assert!(near3(fy, [1.0, 0.0, 0.0], 1e-4) || near3(fy, [-1.0, 0.0, 0.0], 1e-4));
        assert!(abs_f32(quat_len(pose_quat(30.0, 45.0)) - 1.0) < 1e-5);
        assert!(near3(quat_right(pose_quat(0.0, 90.0)), [1.0, 0.0, 0.0], 1e-4));
        assert!(near3(quat_right(pose_quat(0.0, 30.0)), [1.0, 0.0, 0.0], 1e-4));
        let ry = quat_right(pose_quat(90.0, 60.0));
        assert!(near3(ry, [0.0, 1.0, 0.0], 1e-4) || near3(ry, [0.0, -1.0, 0.0], 1e-4));
        assert!(abs_f32(wrap_deg(350.0 - 10.0) + 20.0) < 1e-5);
        assert_eq!(facing_yaw(0.0, 1.0), 0.0);
        assert!(abs_f32(facing_yaw(1.0, 0.0) + 90.0) < 1e-4);
        assert!(abs_f32(facing_yaw(-1.0, 0.0) - 90.0) < 1e-4);
        assert!(is_locomotion_anim(2) && is_locomotion_anim(0x57) && !is_locomotion_anim(0) && !is_locomotion_anim(0x58));
        assert_eq!(GATE_OFF, 9);
        assert!(GATE_NAMES[GATE_OFF as usize].contains("off"));

        let mut watch = YawWatchState::new();
        watch.watch(350.0, false, JUMP_DEG);
        watch.watch(5.0, false, JUMP_DEG);
        watch.watch(-20.0, false, JUMP_DEG);
        assert_eq!(watch.jumps, 0);
        assert!(abs_f32(watch.max - 25.0) < 1e-3);
        watch.watch(70.0, false, JUMP_DEG);
        watch.watch(250.0, true, JUMP_DEG);
        assert_eq!(watch.jumps, 1);
        assert!(abs_f32(watch.max - 90.0) < 1e-3);

        let mut v = 0.0;
        let mut x = 0.0;
        for _ in 0..240 {
            x = smooth_damp(x, 1.0, &mut v, 0.2, 1.0 / 60.0);
        }
        assert!(abs_f32(x - 1.0) < 1e-3);
    }

    #[test]
    fn free_cam_and_head_track_selfcheck_math() {
        assert_eq!(pose_roll_quat(30.0, 60.0, 0.0), pose_quat(30.0, 60.0));
        let right = quat_right(pose_roll_quat(0.0, 90.0, 90.0));
        assert!(abs_f32(abs_f32(right[2]) - 1.0) < 1e-4 && abs_f32(right[0]) < 1e-4);
        let fwd = quat_forward(pose_roll_quat(0.0, 90.0, 90.0));
        assert!(near3([-fwd[0], -fwd[1], -fwd[2]], [0.0, 1.0, 0.0], 1e-4));
        assert!(abs_f32(quat_len(pose_roll_quat(45.0, 70.0, 33.0)) - 1.0) < 1e-5);
        assert_eq!(wrap_deg(370.0), 10.0);
        assert_eq!(wrap_deg(-190.0), 170.0);

        assert!(abs_f32(yaw_of_quat([0.0, 0.0, 0.0, 1.0])) < 0.01);
        assert!(abs_f32(yaw_of_quat(rotation_arc([0.0, 1.0, 0.0], [1.0, 0.0, 0.0])) + 90.0) < 0.01);
        assert!(abs_f32(yaw_of_quat(rotation_arc([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0])) - 90.0) < 0.01);
        assert!(abs_f32(yaw_of_quat(pose_quat(35.0, 0.0)) - 35.0) < 0.01);
        assert!(abs_f32(quat_y_axis([0.0, 0.0, 0.0, 1.0])[1] - 1.0) < 0.01);
        assert!(abs_f32(quat_y_axis(pose_quat(0.0, 30.0))[2] - 0.5) < 0.01);
    }

    #[test]
    fn settle_flag_and_feedback_and_projector_tests() {
        let server = CAMERA_FLAG_DISABLE_COLLISION | 0x40;
        let (f, w) = settle_collision_flag(server, true, false);
        assert_eq!(f, server);
        assert!(!w);
        let (f2, w2) = settle_collision_flag(server, false, false);
        assert_eq!(f2, server);
        assert!(!w2);

        let (f3, w3) = settle_collision_flag(0x10, true, false);
        assert_eq!(f3, 0x10 | CAMERA_FLAG_DISABLE_COLLISION);
        assert!(w3);
        let (f4, w4) = settle_collision_flag(f3, false, w3);
        assert_eq!(f4, 0x10);
        assert!(!w4);

        assert_eq!(feedback_target_offset(MINOR_ATTACK, 11, 0), 7);
        assert_eq!(feedback_target_offset(MINOR_USE_ITEM, 7 + 9, 0), 12);
        assert_eq!(feedback_target_offset(MINOR_USE_ITEM, 7 + 10, 0), 13);
        assert_eq!(feedback_target_offset(MINOR_CAST_SPELL, 20, 1), 15);
        assert_eq!(feedback_target_offset(MINOR_CAST_SPELL, 20, 0), 0);

        let proj = Projector::from_camera(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            90.0,
            1920.0,
            1080.0,
            0.1,
            960,
            540,
        )
        .unwrap();
        let (s, ez) = proj.screen([0.0, 0.0, -5.0]).unwrap();
        assert!(abs_f32(s[0] - 960.0) < 1e-3 && abs_f32(s[1] - 540.0) < 1e-3);
        assert!(abs_f32(ez - 5.0) < 1e-4);
        assert!(proj.screen([0.0, 0.0, 0.0]).is_none());

        assert!(debounce_allows(false, 0, 10, 250));
        assert!(!debounce_allows(true, 100, 349, 250));
        assert!(debounce_allows(true, 100, 350, 250));
    }

    #[test]
    fn action_target_self_cast_decisions() {
        // Cure Light Wounds / Aid / Barkskin / Bull's Strength / Haste (0x2B, non-hostile):
        // no hovered target -> self-cast; hovered valid target -> fire at hovered.
        assert_eq!(
            decide_action_target_activate(true, false, false, true, 0x2b, false, false, true),
            ACTION_TARGET_FIRE_SELF
        );
        assert_eq!(
            decide_action_target_activate(true, false, true, true, 0x2b, false, false, true),
            ACTION_TARGET_FIRE_HOVERED
        );
        // Lay on Hands (0x03, non-hostile): self-cast with no target.
        assert_eq!(
            decide_action_target_activate(true, false, false, true, 0x03, false, false, true),
            ACTION_TARGET_FIRE_SELF
        );
        // Healer's Kit (allows ground + creature with heal cursor): self-cast with no target.
        assert_eq!(
            decide_action_target_activate(true, true, false, false, 0, false, true, true),
            ACTION_TARGET_FIRE_SELF
        );
        assert_eq!(
            decide_action_target_activate(true, true, true, false, 0, false, true, true),
            ACTION_TARGET_FIRE_HOVERED
        );
        // Ground-targeted non-hostile spells (Dispel Magic / Darkness / Bless 0x2F, Player Tools 0x7F):
        // stay open for manual ground aiming when nothing is hovered.
        assert_eq!(
            decide_action_target_activate(true, true, false, true, 0x2f, false, false, true),
            ACTION_TARGET_LEAVE_UP
        );
        assert_eq!(
            decide_action_target_activate(true, true, false, true, 0x7f, false, false, true),
            ACTION_TARGET_LEAVE_UP
        );
        // Hostile spells (Magic Missile 0x3A, Fireball 0x3E, Mindblast 0x2B hostile=1): never self-cast.
        assert_eq!(
            decide_action_target_activate(true, false, false, true, 0x3a, true, false, true),
            ACTION_TARGET_LEAVE_UP
        );
        assert_eq!(
            decide_action_target_activate(true, false, false, true, 0x2b, true, false, true),
            ACTION_TARGET_LEAVE_UP
        );
        // Non-self friendly spells (Raise Dead / Resurrection 0x2A): never self-cast.
        assert_eq!(
            decide_action_target_activate(true, false, false, true, 0x2a, false, false, true),
            ACTION_TARGET_LEAVE_UP
        );
        // Non-spell non-kit target modes (Attack, Talk, Examine, Knockdown): never self-cast.
        assert_eq!(
            decide_action_target_activate(true, false, false, false, 0, false, false, true),
            ACTION_TARGET_LEAVE_UP
        );
        // Ground-only spell or missing player creature: stay open.
        assert_eq!(
            decide_action_target_activate(false, true, false, true, 0x05, false, false, true),
            ACTION_TARGET_LEAVE_UP
        );
        assert_eq!(
            decide_action_target_activate(true, false, false, true, 0x2b, false, false, false),
            ACTION_TARGET_LEAVE_UP
        );
    }

    #[test]
    fn free_cam_flight_slot_resolution() {
        let codes = [b' ' as i32, b'c' as i32, b'z' as i32, b'x' as i32];
        assert_eq!(free_cam_flight_slot(codes, 0), -1);
        assert_eq!(free_cam_flight_slot(codes, -4), -1);
        assert_eq!(free_cam_flight_slot(codes, b' ' as i32), FLIGHT_UP as i32);
        assert_eq!(free_cam_flight_slot(codes, b'c' as i32), FLIGHT_DOWN as i32);
        assert_eq!(free_cam_flight_slot(codes, b'z' as i32), FLIGHT_ROLL_L as i32);
        assert_eq!(free_cam_flight_slot(codes, b'x' as i32), FLIGHT_ROLL_R as i32);
        assert_eq!(free_cam_flight_slot(codes, b'w' as i32), -1);

        let dup = [b'r' as i32, b'r' as i32, 0, 0];
        assert_eq!(free_cam_flight_slot(dup, b'r' as i32), FLIGHT_UP as i32);
        assert_eq!(free_cam_flight_slot(dup, 0), -1);
    }

    #[test]
    fn free_cam_drive_conflict_yielding() {
        const SC_C: i32 = 6;
        const SC_W: i32 = 26;
        const SC_S: i32 = 22;
        const SC_Q: i32 = 20;
        const SC_E: i32 = 8;
        const SC_A: i32 = 4;
        const SC_D: i32 = 7;
        const SC_X: i32 = 27;
        const SC_Z: i32 = 29;
        const SC_SPACE: i32 = 44;

        let default_flight = [SC_SPACE, SC_C, SC_Z, SC_X];
        let default_drive = [SC_Q, SC_E, 0, SC_W, SC_S, SC_A, SC_D];
        for &sc in &default_flight {
            assert!(!free_cam_yields_to_drive(sc, default_drive, default_flight));
        }
        assert!(!free_cam_yields_to_drive(0, default_drive, default_flight));
        assert!(!free_cam_yields_to_drive(-1, default_drive, default_flight));

        // Reported setup: W = fwd_walk, Space = fwd_run. W stays unconflicted, so Space keeps Up.
        let reported_drive = [SC_Q, SC_E, SC_W, SC_SPACE, SC_S, SC_A, SC_D];
        assert!(!free_cam_yields_to_drive(SC_SPACE, reported_drive, default_flight));

        // Sole forward key on Space: yields so forward movement is not stranded.
        let sole_fwd_space = [SC_Q, SC_E, 0, SC_SPACE, SC_S, SC_A, SC_D];
        assert!(free_cam_yields_to_drive(SC_SPACE, sole_fwd_space, default_flight));

        // Same scancode on both forward slots: yields.
        let same_fwd = [SC_Q, SC_E, SC_SPACE, SC_SPACE, SC_S, SC_A, SC_D];
        assert!(free_cam_yields_to_drive(SC_SPACE, same_fwd, default_flight));

        // Both forward keys collide with flight keys: both yield.
        let both_fwd_conflict = [SC_Q, SC_E, SC_C, SC_SPACE, SC_S, SC_A, SC_D];
        assert!(free_cam_yields_to_drive(SC_SPACE, both_fwd_conflict, default_flight));
        assert!(free_cam_yields_to_drive(SC_C, both_fwd_conflict, default_flight));

        // Single-slot drive conflicts always yield.
        assert!(free_cam_yields_to_drive(
            SC_C,
            [SC_Q, SC_E, 0, SC_W, SC_C, SC_A, SC_D],
            default_flight
        ));
        assert!(free_cam_yields_to_drive(
            SC_Z,
            [SC_Z, SC_E, 0, SC_W, SC_S, SC_A, SC_D],
            default_flight
        ));
        assert!(free_cam_yields_to_drive(
            SC_X,
            [SC_Q, SC_X, 0, SC_W, SC_S, SC_A, SC_D],
            default_flight
        ));
        // AZERTY sole forward on Z (physical SC_W is unused on fwd; here fwd_run shares SC_Z).
        assert!(free_cam_yields_to_drive(
            SC_Z,
            [SC_Q, SC_E, 0, SC_Z, SC_S, SC_A, SC_D],
            default_flight
        ));
    }

    #[test]
    fn free_cam_flight_key_step_transitions() {
        assert_eq!(free_cam_flight_key_step(true, false, false), (true, true));
        assert_eq!(free_cam_flight_key_step(true, false, true), (false, false));
        assert_eq!(free_cam_flight_key_step(true, true, false), (true, true));
        assert_eq!(free_cam_flight_key_step(true, true, true), (true, true));
        assert_eq!(free_cam_flight_key_step(false, true, false), (false, true));
        assert_eq!(free_cam_flight_key_step(false, true, true), (false, true));
        assert_eq!(free_cam_flight_key_step(false, false, false), (false, false));
        assert_eq!(free_cam_flight_key_step(false, false, true), (false, false));
    }
}
