//! Verified warp-aware relative pointer delta tracker (`PointerTrack.cs`), XInput2 raw-motion
//! source gating + subpixel accumulator, capture release ordering, and `SDL_ShowCursor` hold
//! (`PointerCapture.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Events far from a warp target before that warp is judged lost and counting resumes from them.
/// Sized above a full 16 ms frame of 4000 Hz polling (or a 64 ms hitch at 1000 Hz) so high
/// polling rates never falsely time out an in-flight warp.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALE_LIMIT: i32 = 64;

/// Lost warps (timeout or unemulated snapback) in one look before warping stops for that look.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOST_LIMIT: i32 = 2;

/// Motions to wait after a verified unemulated snapback before retrying a warp, giving a Wayland
/// compositor time to settle an asynchronous pointer lock.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SNAPBACK_COOLDOWN: i32 = 8;

/// Initial events of a new drag guarded against a stale release-warp echo from the prior drag.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_FENCE_WINDOW: i32 = 16;

/// Pixel tolerance around a prior release-warp coordinate used to recognize its stale echo.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_ECHO_TOL: i64 = 2;

/// Warp phase machine states.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_IDLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_AWAITING: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_VERIFY: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_LATE: u8 = 3;

/// Fixed-point denominator for XInput2 subpixel accumulation (matches Wayland `wl_fixed_t` 1/256 px).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RAW_SCALE: i64 = 256;

/// Maximum single-event scaled raw delta accepted by `RawAccumState` (±1,000,000 px).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RAW_MAX_STEP: i64 = 256_000_000;

/// Fixed capacity for per-`sourceid` XI2 valuator mode tracking (zero heap allocation on hot path).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RAW_SOURCES: usize = 32;

/// XInput2 fake device IDs for `XISelectEvents` (`XI2.h`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_ALL_DEVICES: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_ALL_MASTER_DEVICES: i32 = 1;

/// XInput2 event type numbers (`XI2.h`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_HIERARCHY_CHANGED: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_RAW_MOTION: u8 = 17;

/// Bitmasks inside a 4-byte XI 2.2 event mask (`XIMaskLen(XI_RawTouchEnd) == 4`).
/// `XI_HierarchyChanged` (11) = byte 1 bit 3 (`0x08`).
/// `XI_RawMotion` (17) = byte 2 bit 1 (`0x02`).
/// All XI 2.2 raw events: 13..=15 (byte 1 `0xe0`), 16..=17 + 22..=23 (byte 2 `0xc3`), 24 (byte 3 `0x01`).
/// Reserved/unnegotiated bits in XI 2.2: event 0 (byte 0 `0x01`) and events 25..=31 (byte 3 `0xfe`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_MASK_BYTE1_HIERARCHY: u8 = 0x08;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_MASK_BYTE2_RAW_MOTION: u8 = 0x02;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_MASK_BYTE0_INVALID: u8 = 0x01;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_MASK_BYTE1_RAW_EVENTS: u8 = 0xe0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_MASK_BYTE2_RAW_EVENTS: u8 = 0xc3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_MASK_BYTE3_RAW_EVENTS: u8 = 0x01;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XI_MASK_BYTE3_INVALID_2_2: u8 = 0xfe;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerTrackState {
    pub last_x: i32,
    pub last_y: i32,
    pub w: i32,
    pub h: i32,
    pub target_x: i32,
    pub target_y: i32,
    pub from_x: i32,
    pub from_y: i32,
    pub release_x: i32,
    pub release_y: i32,
    pub release_ttl: i32,
    pub cooldown: i32,
    pub stale: i32,
    pub lost: i32,
    pub warps: i32,
    pub dropped: i32,
    pub lost_total: i32,
    pub snapbacks: i32,
    pub phase: u8,
    pub awaiting: u8,
    pub late: u8,
    pub warping: u8,
    pub release_pending: u8,
    pub reported: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerFeedResult {
    pub moved: u8,
    pub warp: u8,
    pub dx: i32,
    pub dy: i32,
    pub wx: i32,
    pub wy: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorHoldState {
    pub want: i32,
    pub held: u8,
}

/// Ordered release actions for ending a pointer capture on Linux vs Windows.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureEndPlan {
    /// Linux (`own_track`): warp to restore coordinates while cursor is still hidden & grabbed.
    pub warp_before_release: u8,
    /// Release window grab (Linux) or exit `SDL_SetRelativeMouseMode(0)` (Windows).
    pub release_grab: u8,
    /// Restore OS cursor visibility (1 iff capture was the sole remaining hold reason).
    pub restore_cursor: u8,
    /// Argument to pass to `SDL_ShowCursor` when `restore_cursor != 0`.
    pub show_value: i32,
    /// Windows (`!own_track`): warp to restore coordinates after exiting SDL relative mode.
    pub warp_after_release: u8,
}

/// Fixed-point subpixel accumulator for XInput2 `XI_RawMotion` relative deltas.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawAccumState {
    pub rem_x: i64,
    pub rem_y: i64,
    pub active: u8,
    pub events: i32,
}

/// Whole-pixel delta emitted by `RawAccumState::add_scaled`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawDeltaResult {
    pub moved: u8,
    pub dx: i32,
    pub dy: i32,
}

/// One per-`sourceid` entry recording whether axes 0 and 1 are `XIModeRelative`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawSourceEntry {
    pub id: i32,
    pub rel_axes: u8,
}

/// Fixed-capacity table keyed by `XIRawEvent.sourceid` (never by master `deviceid`, preventing
/// absolute/relative cross-contamination on XWayland between `xwayland-pointer` and
/// `xwayland-relative-pointer`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawSourceTable {
    pub len: usize,
    pub entries: [RawSourceEntry; MAX_RAW_SOURCES],
}

impl Default for RawSourceTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

/// One `XIEventMask` entry (`deviceid` + 4-byte XI 2.2 bitmask) for `XISelectEvents`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Xi2MaskEntry {
    pub deviceid: i32,
    pub mask: [u8; 4],
}

/// Complete root-window `XISelectEvents` plan for `X11RawPointer`.
///
/// Per the XI2 protocol (`Xi/xiselectev.c:ProcXISelectEvents`), `XI_HierarchyChanged` (11) may
/// only be selected on `XIAllDevices` (0); selecting it on `XIAllMasterDevices` (1) fails with
/// `BadValue (0xb)`. Keeping `XI_RawMotion` on `XIAllMasterDevices` and `XI_HierarchyChanged` on
/// `XIAllDevices` in two distinct entries satisfies the protocol on Xorg and XWayland.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Xi2SelectPlan {
    pub entries: [Xi2MaskEntry; 2],
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExPointerTrackState(PointerTrackState);

#[verifier::external_type_specification]
pub struct ExPointerFeedResult(PointerFeedResult);

#[verifier::external_type_specification]
pub struct ExCursorHoldState(CursorHoldState);

#[verifier::external_type_specification]
pub struct ExCaptureEndPlan(CaptureEndPlan);

#[verifier::external_type_specification]
pub struct ExRawAccumState(RawAccumState);

#[verifier::external_type_specification]
pub struct ExRawDeltaResult(RawDeltaResult);

#[verifier::external_type_specification]
pub struct ExRawSourceEntry(RawSourceEntry);

#[verifier::external_type_specification]
pub struct ExRawSourceTable(RawSourceTable);

#[verifier::external_type_specification]
pub struct ExXi2MaskEntry(Xi2MaskEntry);

#[verifier::external_type_specification]
pub struct ExXi2SelectPlan(Xi2SelectPlan);

pub open spec fn xi2_has_hierarchy_spec(mask: [u8; 4]) -> bool {
    (mask@[1] & XI_MASK_BYTE1_HIERARCHY) != 0
}

pub open spec fn xi2_has_raw_motion_spec(mask: [u8; 4]) -> bool {
    (mask@[2] & XI_MASK_BYTE2_RAW_MOTION) != 0
}

pub open spec fn xi2_has_any_raw_spec(mask: [u8; 4]) -> bool {
    (mask@[1] & XI_MASK_BYTE1_RAW_EVENTS) != 0
        || (mask@[2] & XI_MASK_BYTE2_RAW_EVENTS) != 0
        || (mask@[3] & XI_MASK_BYTE3_RAW_EVENTS) != 0
}

pub open spec fn xi2_mask_is_zero_spec(mask: [u8; 4]) -> bool {
    mask@[0] == 0 && mask@[1] == 0 && mask@[2] == 0 && mask@[3] == 0
}

/// XInput 2.2 `ProcXISelectEvents` validity rules for a root-window `XIEventMask` entry.
pub open spec fn xi2_mask_entry_valid_spec(e: Xi2MaskEntry) -> bool {
    e.deviceid >= 0
        && (e.mask@[0] & XI_MASK_BYTE0_INVALID) == 0
        && (e.mask@[3] & XI_MASK_BYTE3_INVALID_2_2) == 0
        && (xi2_has_hierarchy_spec(e.mask) ==> e.deviceid == XI_ALL_DEVICES)
        && (xi2_has_any_raw_spec(e.mask)
            ==> (e.deviceid == XI_ALL_MASTER_DEVICES || e.deviceid == XI_ALL_DEVICES))
}

/// Validity of a two-entry `XISelectEvents` plan: every entry is protocol-valid and device IDs
/// are distinct so a later entry cannot overwrite an earlier entry's mask.
pub open spec fn xi2_select_plan_valid_spec(p: Xi2SelectPlan) -> bool {
    xi2_mask_entry_valid_spec(p.entries@[0])
        && xi2_mask_entry_valid_spec(p.entries@[1])
        && p.entries@[0].deviceid != p.entries@[1].deviceid
}

pub open spec fn abs_int(v: int) -> int {
    if v < 0 { -v } else { v }
}

pub open spec fn clamp_i32_spec(v: int) -> i32 {
    if v < (i32::MIN as int) {
        i32::MIN
    } else if v > (i32::MAX as int) {
        i32::MAX
    } else {
        v as i32
    }
}

pub open spec fn far_spec(w: i32, h: i32) -> int {
    let nw: int = if w >= 1 { w as int } else { 1 };
    let nh: int = if h >= 1 { h as int } else { 1 };
    let m: int = if nw < nh { nw } else { nh };
    m / 4
}

pub open spec fn near_point_spec(x: i32, y: i32, px: i32, py: i32, tol: int) -> bool {
    abs_int((x as int) - (px as int)) <= tol && abs_int((y as int) - (py as int)) <= tol
}

pub open spec fn track_well_formed(s: PointerTrackState) -> bool {
    s.w >= 1
        && s.h >= 1
        && s.phase <= PHASE_LATE
        && ((s.phase == PHASE_AWAITING) <==> (s.awaiting == 1))
        && (s.awaiting == 0 || s.awaiting == 1)
        && ((s.phase == PHASE_LATE) <==> (s.late == 1))
        && (s.late == 0 || s.late == 1)
        && (s.phase == PHASE_LATE ==> s.warping == 0)
        && s.cooldown >= 0
        && s.release_ttl >= 0
}

pub open spec fn raw_accum_wf(a: RawAccumState) -> bool {
    -RAW_SCALE < a.rem_x && a.rem_x < RAW_SCALE && -RAW_SCALE < a.rem_y && a.rem_y < RAW_SCALE
}

pub open spec fn raw_entry_at(entries: Seq<RawSourceEntry>, i: int) -> RawSourceEntry {
    entries[i]
}

pub open spec fn raw_table_wf(t: RawSourceTable) -> bool {
    t.len <= MAX_RAW_SOURCES
        && (forall|i: int| 0 <= i < (t.len as int) ==> (#[trigger] raw_entry_at(t.entries@, i)).id > 0)
        && (forall|i: int, j: int|
            0 <= i < j < (t.len as int) ==>
                (#[trigger] raw_entry_at(t.entries@, i)).id != (#[trigger] raw_entry_at(t.entries@, j)).id)
}

pub open spec fn raw_table_has_id(t: RawSourceTable, id: i32) -> bool {
    id > 0
        && exists|i: int| 0 <= i < (t.len as int) && (#[trigger] raw_entry_at(t.entries@, i)).id == id
}

pub open spec fn raw_table_rel_spec(t: RawSourceTable, id: i32) -> bool {
    id > 0
        && exists|i: int|
            0 <= i < (t.len as int)
                && (#[trigger] raw_entry_at(t.entries@, i)).id == id
                && raw_entry_at(t.entries@, i).rel_axes == 3
}

} // verus!

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == clamp_i32_spec((a as int) - (b as int)),
))]
fn clamp_i32_diff(a: i32, b: i32) -> i32 {
    let d: i64 = (a as i64) - (b as i64);
    if d < (i32::MIN as i64) {
        i32::MIN
    } else if d > (i32::MAX as i64) {
        i32::MAX
    } else {
        d as i32
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> near_point_spec(x, y, px, py, tol as int),
))]
fn near_point(x: i32, y: i32, px: i32, py: i32, tol: i64) -> bool {
    let dx: i64 = (x as i64) - (px as i64);
    let dy: i64 = (y as i64) - (py as i64);
    let adx: i64 = if dx < 0 { -dx } else { dx };
    let ady: i64 = if dy < 0 { -dy } else { dy };
    adx <= tol && ady <= tol
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.moved == 0 && r.warp == 0 && r.dx == 0 && r.dy == 0 && r.wx == 0 && r.wy == 0,
))]
fn zero_result() -> PointerFeedResult {
    PointerFeedResult {
        moved: 0,
        warp: 0,
        dx: 0,
        dy: 0,
        wx: 0,
        wy: 0,
    }
}

/// Plan the exact release sequence for ending a pointer capture.
///
/// On Linux (`own_track == true`), the restore warp **must** run while the cursor is still hidden
/// and confined so XWayland commits `zwp_locked_pointer_v1_set_cursor_position_hint(ox, oy)`
/// before ungrabbing/unhiding tears down the pointer lock. On Windows (`own_track == false`),
/// `SDL_SetRelativeMouseMode(0)` must exit first because it repositions the cursor itself.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !was_active ==> (r.warp_before_release == 0 && r.release_grab == 0 && r.restore_cursor == 0 && r.warp_after_release == 0),
        (was_active && own_track && has_restore_pos) ==> (r.warp_before_release == 1 && r.warp_after_release == 0),
        (was_active && !own_track && has_restore_pos) ==> (r.warp_before_release == 0 && r.warp_after_release == 1),
        (was_active && !has_restore_pos) ==> (r.warp_before_release == 0 && r.warp_after_release == 0),
        !(r.warp_before_release == 1 && r.warp_after_release == 1),
        was_active ==> r.release_grab == 1,
        (r.restore_cursor == 1) <==> (was_active && own_track && was_held && !still_held_after),
        (r.restore_cursor == 1) ==> r.show_value == want_shown,
))]
pub fn plan_capture_end(
    own_track: bool,
    was_active: bool,
    has_restore_pos: bool,
    still_held_after: bool,
    was_held: bool,
    want_shown: i32,
) -> CaptureEndPlan {
    if !was_active {
        return CaptureEndPlan {
            warp_before_release: 0,
            release_grab: 0,
            restore_cursor: 0,
            show_value: 0,
            warp_after_release: 0,
        };
    }
    let warp_before_release = if own_track && has_restore_pos { 1 } else { 0 };
    let warp_after_release = if !own_track && has_restore_pos { 1 } else { 0 };
    let restore = own_track && was_held && !still_held_after;
    CaptureEndPlan {
        warp_before_release,
        release_grab: 1,
        restore_cursor: if restore { 1 } else { 0 },
        show_value: if restore { want_shown } else { 0 },
        warp_after_release,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        track_well_formed(r),
        r.w == 1 && r.h == 1 && r.warps == 0 && r.dropped == 0 && r.lost_total == 0 && r.snapbacks == 0,
        r.phase == PHASE_IDLE && r.awaiting == 0 && r.late == 0 && r.warping == 0 && r.release_pending == 0 && r.reported == 0,
))]
pub fn pointer_track_new() -> PointerTrackState {
    PointerTrackState {
        last_x: 0,
        last_y: 0,
        w: 1,
        h: 1,
        target_x: 0,
        target_y: 0,
        from_x: 0,
        from_y: 0,
        release_x: 0,
        release_y: 0,
        release_ttl: 0,
        cooldown: 0,
        stale: 0,
        lost: 0,
        warps: 0,
        dropped: 0,
        lost_total: 0,
        snapbacks: 0,
        phase: PHASE_IDLE,
        awaiting: 0,
        late: 0,
        warping: 0,
        release_pending: 0,
        reported: 0,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.want == 0 && r.held == 0,
))]
pub fn cursor_hold_new() -> CursorHoldState {
    CursorHoldState { want: 0, held: 0 }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        raw_accum_wf(r),
        r.rem_x == 0 && r.rem_y == 0 && r.active == 0 && r.events == 0,
))]
pub fn raw_accum_new() -> RawAccumState {
    RawAccumState {
        rem_x: 0,
        rem_y: 0,
        active: 0,
        events: 0,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        raw_table_wf(r),
        r.len == 0,
))]
pub fn raw_source_table_new() -> RawSourceTable {
    RawSourceTable {
        len: 0,
        entries: [RawSourceEntry { id: 0, rel_axes: 0 }; MAX_RAW_SOURCES],
    }
}

/// Validate a single root-window `XIEventMask` entry against XI 2.2 `ProcXISelectEvents` rules.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> xi2_mask_entry_valid_spec(entry),
))]
pub fn xi2_mask_entry_valid(entry: Xi2MaskEntry) -> bool {
    if entry.deviceid < 0 {
        return false;
    }
    let m0 = entry.mask[0];
    let m1 = entry.mask[1];
    let m2 = entry.mask[2];
    let m3 = entry.mask[3];
    if (m0 & XI_MASK_BYTE0_INVALID) != 0 || (m3 & XI_MASK_BYTE3_INVALID_2_2) != 0 {
        return false;
    }
    if (m1 & XI_MASK_BYTE1_HIERARCHY) != 0 && entry.deviceid != XI_ALL_DEVICES {
        return false;
    }
    let any_raw = (m1 & XI_MASK_BYTE1_RAW_EVENTS) != 0
        || (m2 & XI_MASK_BYTE2_RAW_EVENTS) != 0
        || (m3 & XI_MASK_BYTE3_RAW_EVENTS) != 0;
    if any_raw && entry.deviceid != XI_ALL_MASTER_DEVICES && entry.deviceid != XI_ALL_DEVICES {
        return false;
    }
    true
}

/// Validate a two-entry `XISelectEvents` plan (all entries valid, distinct device IDs).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> xi2_select_plan_valid_spec(plan),
))]
pub fn xi2_select_plan_valid(plan: Xi2SelectPlan) -> bool {
    xi2_mask_entry_valid(plan.entries[0])
        && xi2_mask_entry_valid(plan.entries[1])
        && plan.entries[0].deviceid != plan.entries[1].deviceid
}

/// Build the verified root-window `XISelectEvents` mask plan for enabling (`on == true`) or
/// clearing (`on == false`) `XI_RawMotion` + `XI_HierarchyChanged`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        xi2_select_plan_valid_spec(r),
        r.entries@[0].deviceid == XI_ALL_MASTER_DEVICES,
        r.entries@[1].deviceid == XI_ALL_DEVICES,
        on ==> (xi2_has_raw_motion_spec(r.entries@[0].mask)
            && !xi2_has_hierarchy_spec(r.entries@[0].mask)
            && xi2_has_hierarchy_spec(r.entries@[1].mask)
            && !xi2_has_raw_motion_spec(r.entries@[1].mask)),
        !on ==> (xi2_mask_is_zero_spec(r.entries@[0].mask)
            && xi2_mask_is_zero_spec(r.entries@[1].mask)),
))]
pub fn xi2_select_plan(on: bool) -> Xi2SelectPlan {
    let master_mask = if on {
        [0u8, 0u8, XI_MASK_BYTE2_RAW_MOTION, 0u8]
    } else {
        [0u8, 0u8, 0u8, 0u8]
    };
    let all_mask = if on {
        [0u8, XI_MASK_BYTE1_HIERARCHY, 0u8, 0u8]
    } else {
        [0u8, 0u8, 0u8, 0u8]
    };
    let plan = Xi2SelectPlan {
        entries: [
            Xi2MaskEntry {
                deviceid: XI_ALL_MASTER_DEVICES,
                mask: master_mask,
            },
            Xi2MaskEntry {
                deviceid: XI_ALL_DEVICES,
                mask: all_mask,
            },
        ],
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(plan.entries@[0].deviceid == XI_ALL_MASTER_DEVICES);
        assert(plan.entries@[1].deviceid == XI_ALL_DEVICES);
        if on {
            assert((XI_MASK_BYTE2_RAW_MOTION & XI_MASK_BYTE2_RAW_MOTION) != 0) by (bit_vector);
            assert((0u8 & XI_MASK_BYTE1_HIERARCHY) == 0) by (bit_vector);
            assert((0u8 & XI_MASK_BYTE0_INVALID) == 0) by (bit_vector);
            assert((0u8 & XI_MASK_BYTE3_INVALID_2_2) == 0) by (bit_vector);
            assert((XI_MASK_BYTE1_HIERARCHY & XI_MASK_BYTE1_HIERARCHY) != 0) by (bit_vector);
            assert((0u8 & XI_MASK_BYTE2_RAW_MOTION) == 0) by (bit_vector);
        } else {
            assert((0u8 & XI_MASK_BYTE0_INVALID) == 0) by (bit_vector);
            assert((0u8 & XI_MASK_BYTE1_HIERARCHY) == 0) by (bit_vector);
            assert((0u8 & XI_MASK_BYTE1_RAW_EVENTS) == 0) by (bit_vector);
            assert((0u8 & XI_MASK_BYTE2_RAW_EVENTS) == 0) by (bit_vector);
            assert((0u8 & XI_MASK_BYTE3_RAW_EVENTS) == 0) by (bit_vector);
            assert((0u8 & XI_MASK_BYTE3_INVALID_2_2) == 0) by (bit_vector);
        }
    }
    plan
}

impl PointerTrackState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            last_x: 0,
            last_y: 0,
            w: 1,
            h: 1,
            target_x: 0,
            target_y: 0,
            from_x: 0,
            from_y: 0,
            release_x: 0,
            release_y: 0,
            release_ttl: 0,
            cooldown: 0,
            stale: 0,
            lost: 0,
            warps: 0,
            dropped: 0,
            lost_total: 0,
            snapbacks: 0,
            phase: PHASE_IDLE,
            awaiting: 0,
            late: 0,
            warping: 0,
            release_pending: 0,
            reported: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).w == if w >= 1 { w } else { 1 },
            final(self).h == if h >= 1 { h } else { 1 },
            final(self).w >= 1 && final(self).h >= 1,
            track_well_formed(*old(self)) ==> track_well_formed(*final(self)),
            final(self).last_x == old(self).last_x,
            final(self).last_y == old(self).last_y,
            final(self).target_x == old(self).target_x,
            final(self).target_y == old(self).target_y,
            final(self).from_x == old(self).from_x,
            final(self).from_y == old(self).from_y,
            final(self).release_x == old(self).release_x,
            final(self).release_y == old(self).release_y,
            final(self).release_ttl == old(self).release_ttl,
            final(self).release_pending == old(self).release_pending,
            final(self).cooldown == old(self).cooldown,
            final(self).stale == old(self).stale,
            final(self).lost == old(self).lost,
            final(self).phase == old(self).phase,
            final(self).late == old(self).late,
            final(self).awaiting == old(self).awaiting,
            final(self).warping == old(self).warping,
            final(self).warps == old(self).warps,
            final(self).dropped == old(self).dropped,
            final(self).lost_total == old(self).lost_total,
            final(self).snapbacks == old(self).snapbacks,
            final(self).reported == old(self).reported,
    ))]
    pub fn size(&mut self, w: i32, h: i32) {
        self.w = if w >= 1 { w } else { 1 };
        self.h = if h >= 1 { h } else { 1 };
    }

    /// Delay the first edge-band warp by `n` motions (e.g., to let a Wayland compositor settle
    /// an asynchronous pointer lock for `XI_RawMotion` before falling back to `XWarpPointer`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            track_well_formed(*old(self)),
        ensures
            track_well_formed(*final(self)),
            final(self).cooldown == if n > 0 { n } else { 0 },
            final(self).phase == old(self).phase,
            final(self).warping == old(self).warping,
    ))]
    pub fn set_warmup_cooldown(&mut self, n: i32) {
        self.cooldown = if n > 0 { n } else { 0 };
    }

    /// Record a release-warp emitted by `end_at(rx, ry)` so a new drag started before its
    /// synthetic `MotionNotify(rx, ry)` drains cannot interpret that echo as camera motion.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            track_well_formed(*old(self)) ==> track_well_formed(*final(self)),
            final(self).release_pending == 1,
            final(self).release_x == rx && final(self).release_y == ry,
            final(self).release_ttl == RELEASE_FENCE_WINDOW,
            final(self).warps == old(self).warps,
            final(self).dropped == old(self).dropped,
            final(self).lost_total == old(self).lost_total,
            final(self).snapbacks == old(self).snapbacks,
            final(self).reported == old(self).reported,
    ))]
    pub fn arm_release_warp(&mut self, rx: i32, ry: i32) {
        self.release_x = rx;
        self.release_y = ry;
        self.release_pending = 1;
        self.release_ttl = RELEASE_FENCE_WINDOW;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            track_well_formed(*final(self)),
            final(self).last_x == x && final(self).last_y == y,
            final(self).w >= 1 && final(self).h >= 1,
            final(self).lost == 0 && final(self).late == 0 && final(self).cooldown == 0 && final(self).warping == 1,
            warped ==> (final(self).phase == PHASE_AWAITING && final(self).awaiting == 1 && final(self).target_x == x && final(self).target_y == y && final(self).from_x == x && final(self).from_y == y && final(self).stale == 0 && final(self).release_pending == 0),
            !warped ==> (final(self).phase == PHASE_IDLE && final(self).awaiting == 0),
            (!warped && old(self).release_pending != 0 && !near_point_spec(x, y, old(self).release_x, old(self).release_y, far_spec(w, h)))
                ==> (final(self).release_pending == 1 && final(self).release_ttl == RELEASE_FENCE_WINDOW && final(self).release_x == old(self).release_x && final(self).release_y == old(self).release_y),
            (!warped && (old(self).release_pending == 0 || near_point_spec(x, y, old(self).release_x, old(self).release_y, far_spec(w, h))))
                ==> (final(self).release_pending == 0 && final(self).release_ttl == 0),
            final(self).warps == old(self).warps,
            final(self).dropped == old(self).dropped,
            final(self).lost_total == old(self).lost_total,
            final(self).snapbacks == old(self).snapbacks,
            final(self).reported == old(self).reported,
    ))]
    pub fn begin(&mut self, x: i32, y: i32, w: i32, h: i32, warped: bool) {
        self.size(w, h);
        let min_dim = if self.w < self.h { self.w } else { self.h };
        let far: i64 = (min_dim as i64) / 4;
        let keep_release =
            self.release_pending != 0 && !warped && !near_point(x, y, self.release_x, self.release_y, far);
        self.last_x = x;
        self.last_y = y;
        self.lost = 0;
        self.cooldown = 0;
        self.warping = 1;
        if keep_release {
            self.release_pending = 1;
            self.release_ttl = RELEASE_FENCE_WINDOW;
        } else {
            self.release_pending = 0;
            self.release_ttl = 0;
        }
        if warped {
            self.target_x = x;
            self.target_y = y;
            self.from_x = x;
            self.from_y = y;
            self.phase = PHASE_AWAITING;
            self.awaiting = 1;
            self.late = 0;
            self.stale = 0;
        } else {
            self.phase = PHASE_IDLE;
            self.awaiting = 0;
            self.late = 0;
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            track_well_formed(*old(self)),
        ensures
            track_well_formed(*final(self)),
            (r.moved == 0) <==> (r.dx == 0 && r.dy == 0),
            (old(self).warping == 0) ==> (r.warp == 0),
            (old(self).phase != PHASE_IDLE) ==> (r.warp == 0),
            (old(self).cooldown > 0) ==> (r.warp == 0),
            r.warp == 1 ==> (
                old(self).phase == PHASE_IDLE
                && old(self).warping != 0
                && old(self).cooldown == 0
                && final(self).phase == PHASE_AWAITING
                && final(self).awaiting == 1
                && final(self).target_x == r.wx
                && final(self).target_y == r.wy
                && final(self).from_x == x
                && final(self).from_y == y
            ),
            // Unemulated XWayland snapback immunity: after an echo lands at target, a jump far from
            // target and back near `from` emits only the incremental delta from `from`, never from `target`.
            (old(self).phase == PHASE_VERIFY
                && !near_point_spec(old(self).from_x, old(self).from_y, old(self).target_x, old(self).target_y, far_spec(old(self).w, old(self).h))
                && !near_point_spec(x, y, old(self).target_x, old(self).target_y, far_spec(old(self).w, old(self).h))
                && near_point_spec(x, y, old(self).from_x, old(self).from_y, far_spec(old(self).w, old(self).h)))
                ==> (
                    r.warp == 0
                    && r.dx == clamp_i32_spec((x as int) - (old(self).from_x as int))
                    && r.dy == clamp_i32_spec((y as int) - (old(self).from_y as int))
                    && final(self).phase == PHASE_IDLE
                    && final(self).cooldown == SNAPBACK_COOLDOWN
                ),
            // Cross-drag release-warp echo immunity: a stale echo landing on `(release_x, release_y)`
            // far from the new drag's cursor emits zero delta and disarms the fence.
            (old(self).phase == PHASE_IDLE
                && old(self).release_pending != 0
                && near_point_spec(x, y, old(self).release_x, old(self).release_y, RELEASE_ECHO_TOL as int)
                && !near_point_spec(old(self).last_x, old(self).last_y, old(self).release_x, old(self).release_y, far_spec(old(self).w, old(self).h)))
                ==> (
                    r.moved == 0 && r.dx == 0 && r.dy == 0 && r.warp == 0
                    && final(self).release_pending == 0
                    && final(self).phase == PHASE_VERIFY
                ),
    ))]
    pub fn feed(&mut self, x: i32, y: i32) -> PointerFeedResult {
        if self.w < 1 {
            self.w = 1;
        }
        if self.h < 1 {
            self.h = 1;
        }
        let min_dim = if self.w < self.h { self.w } else { self.h };
        let far: i64 = (min_dim as i64) / 4;
        let at_target = near_point(x, y, self.target_x, self.target_y, far);

        if self.phase == PHASE_AWAITING {
            if !at_target {
                if self.stale < i32::MAX {
                    self.stale += 1;
                }
                if self.stale < STALE_LIMIT {
                    if self.dropped < i32::MAX {
                        self.dropped += 1;
                    }
                    return zero_result();
                }
                // Timed out with echo still unaccounted for: pause warping (`PHASE_LATE`) so a
                // second warp can never overlap an in-flight echo.
                self.phase = PHASE_LATE;
                self.awaiting = 0;
                self.late = 1;
                self.warping = 0;
                if self.lost_total < i32::MAX {
                    self.lost_total += 1;
                }
                if self.lost < i32::MAX {
                    self.lost += 1;
                }
                self.last_x = x;
                self.last_y = y;
                return zero_result();
            }
            let dx = clamp_i32_diff(x, self.last_x);
            let dy = clamp_i32_diff(y, self.last_y);
            self.last_x = x;
            self.last_y = y;
            self.awaiting = 0;
            self.late = 0;
            let from_was_far = !near_point(self.from_x, self.from_y, self.target_x, self.target_y, far);
            if from_was_far {
                self.phase = PHASE_VERIFY;
            } else {
                self.phase = PHASE_IDLE;
                self.lost = 0;
            }
            let moved = if dx != 0 || dy != 0 { 1 } else { 0 };
            return PointerFeedResult {
                moved,
                warp: 0,
                dx,
                dy,
                wx: 0,
                wy: 0,
            };
        }

        if self.phase == PHASE_VERIFY {
            let from_was_far = !near_point(self.from_x, self.from_y, self.target_x, self.target_y, far);
            let near_from = near_point(x, y, self.from_x, self.from_y, far);
            if from_was_far && !at_target && near_from {
                // X11 DIX echoed target, but the Wayland compositor did not move the pointer:
                // recover the true incremental delta from `from` instead of jumping from `target`.
                let dx = clamp_i32_diff(x, self.from_x);
                let dy = clamp_i32_diff(y, self.from_y);
                self.last_x = x;
                self.last_y = y;
                self.phase = PHASE_IDLE;
                self.awaiting = 0;
                self.late = 0;
                if self.lost < i32::MAX {
                    self.lost += 1;
                }
                if self.lost_total < i32::MAX {
                    self.lost_total += 1;
                }
                if self.snapbacks < i32::MAX {
                    self.snapbacks += 1;
                }
                self.cooldown = SNAPBACK_COOLDOWN;
                if self.lost >= LOST_LIMIT {
                    self.warping = 0;
                }
                let moved = if dx != 0 || dy != 0 { 1 } else { 0 };
                return PointerFeedResult {
                    moved,
                    warp: 0,
                    dx,
                    dy,
                    wx: 0,
                    wy: 0,
                };
            }
            let dx = clamp_i32_diff(x, self.last_x);
            let dy = clamp_i32_diff(y, self.last_y);
            self.last_x = x;
            self.last_y = y;
            self.phase = PHASE_IDLE;
            self.awaiting = 0;
            self.late = 0;
            self.lost = 0;
            let moved = if dx != 0 || dy != 0 { 1 } else { 0 };
            return PointerFeedResult {
                moved,
                warp: 0,
                dx,
                dy,
                wx: 0,
                wy: 0,
            };
        }

        if self.phase == PHASE_LATE {
            let far_from_last = !near_point(x, y, self.last_x, self.last_y, far);
            if at_target && far_from_last {
                // Late echo finally landed: absorb with zero jump, enter VERIFY, and re-arm warping.
                self.from_x = self.last_x;
                self.from_y = self.last_y;
                self.last_x = x;
                self.last_y = y;
                self.late = 0;
                self.awaiting = 0;
                self.lost = 0;
                self.warping = 1;
                self.phase = PHASE_VERIFY;
                return zero_result();
            }
            let dx = clamp_i32_diff(x, self.last_x);
            let dy = clamp_i32_diff(y, self.last_y);
            self.last_x = x;
            self.last_y = y;
            let moved = if dx != 0 || dy != 0 { 1 } else { 0 };
            return PointerFeedResult {
                moved,
                warp: 0,
                dx,
                dy,
                wx: 0,
                wy: 0,
            };
        }

        // PHASE_IDLE: guard first against a stale release-warp echo from the prior drag.
        if self.release_pending != 0 {
            if self.release_ttl > 0 {
                self.release_ttl -= 1;
            }
            let hit_release = near_point(x, y, self.release_x, self.release_y, RELEASE_ECHO_TOL);
            let far_from_release = !near_point(self.last_x, self.last_y, self.release_x, self.release_y, far);
            if hit_release && far_from_release {
                self.release_pending = 0;
                self.release_ttl = 0;
                self.from_x = self.last_x;
                self.from_y = self.last_y;
                self.target_x = x;
                self.target_y = y;
                self.last_x = x;
                self.last_y = y;
                self.phase = PHASE_VERIFY;
                self.awaiting = 0;
                self.late = 0;
                return zero_result();
            }
            if self.release_ttl == 0 {
                self.release_pending = 0;
            }
        }

        let dx = clamp_i32_diff(x, self.last_x);
        let dy = clamp_i32_diff(y, self.last_y);
        self.last_x = x;
        self.last_y = y;

        let can_warp = if self.cooldown > 0 {
            self.cooldown -= 1;
            false
        } else {
            true
        };

        let mut warp = 0u8;
        let mut wx = 0i32;
        let mut wy = 0i32;
        let w64 = self.w as i64;
        let h64 = self.h as i64;
        let mx = if w64 / 8 > 16 { w64 / 8 } else { 16 };
        let my = if h64 / 8 > 16 { h64 / 8 } else { 16 };
        let near = (x as i64) < mx || (y as i64) < my || (x as i64) >= w64 - mx || (y as i64) >= h64 - my;
        if self.warping != 0 && can_warp && near {
            warp = 1;
            wx = (w64 / 2) as i32;
            wy = (h64 / 2) as i32;
            self.from_x = x;
            self.from_y = y;
            self.last_x = wx;
            self.last_y = wy;
            self.target_x = wx;
            self.target_y = wy;
            self.phase = PHASE_AWAITING;
            self.awaiting = 1;
            self.late = 0;
            self.stale = 0;
            if self.warps < i32::MAX {
                self.warps += 1;
            }
        }
        let moved = if dx != 0 || dy != 0 { 1 } else { 0 };
        PointerFeedResult {
            moved,
            warp,
            dx,
            dy,
            wx,
            wy,
        }
    }
}

impl RawAccumState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            rem_x: 0,
            rem_y: 0,
            active: 0,
            events: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            raw_accum_wf(*final(self)),
            final(self).rem_x == 0 && final(self).rem_y == 0 && final(self).active == 0,
            final(self).events == old(self).events,
    ))]
    pub fn reset(&mut self) {
        self.rem_x = 0;
        self.rem_y = 0;
        self.active = 0;
    }

    /// Accumulate one 1/256-pixel scaled relative motion step `(sx, sy)` and emit whole pixels
    /// with exact subpixel conservation.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            raw_accum_wf(*old(self)),
            -RAW_MAX_STEP <= sx && sx <= RAW_MAX_STEP,
            -RAW_MAX_STEP <= sy && sy <= RAW_MAX_STEP,
        ensures
            raw_accum_wf(*final(self)),
            (r.moved == 0) <==> (r.dx == 0 && r.dy == 0),
            (r.dx as int) * (RAW_SCALE as int) + (final(self).rem_x as int) == (old(self).rem_x as int) + (sx as int),
            (r.dy as int) * (RAW_SCALE as int) + (final(self).rem_y as int) == (old(self).rem_y as int) + (sy as int),
            (sx != 0 || sy != 0) ==> final(self).active == 1,
            (sx == 0 && sy == 0) ==> final(self).active == old(self).active,
    ))]
    pub fn add_scaled(&mut self, sx: i64, sy: i64) -> RawDeltaResult {
        let tx = self.rem_x + sx;
        let ty = self.rem_y + sy;
        let dx = (tx / RAW_SCALE) as i32;
        let dy = (ty / RAW_SCALE) as i32;
        self.rem_x = tx % RAW_SCALE;
        self.rem_y = ty % RAW_SCALE;
        if sx != 0 || sy != 0 {
            self.active = 1;
            if self.events < i32::MAX {
                self.events += 1;
            }
        }
        let moved = if dx != 0 || dy != 0 { 1 } else { 0 };
        RawDeltaResult { moved, dx, dy }
    }
}

impl RawSourceTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            len: 0,
            entries: [RawSourceEntry { id: 0, rel_axes: 0 }; MAX_RAW_SOURCES],
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            raw_table_wf(*final(self)),
            final(self).len == 0,
            forall|id: i32| !raw_table_rel_spec(*final(self), id),
    ))]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            raw_table_wf(*self),
        ensures
            match r {
                Some(idx) => id > 0 && idx < self.len && raw_entry_at(self.entries@, idx as int).id == id,
                None => !raw_table_has_id(*self, id),
            },
    ))]
    pub fn find_index(&self, id: i32) -> Option<usize> {
        if id <= 0 {
            return None;
        }
        let mut i: usize = 0;
        while i < self.len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    raw_table_wf(*self),
                    i <= self.len,
                    forall|k: int| 0 <= k < (i as int) ==> (#[trigger] raw_entry_at(self.entries@, k)).id != id,
                ]);
                verus_builtin::decreases(self.len - i);
            });
            if self.entries[i].id == id {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(raw_entry_at(self.entries@, i as int).id == id);
                }
                return Some(i);
            }
            i += 1;
        }
        None
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            raw_table_wf(*old(self)),
        ensures
            raw_table_wf(*final(self)),
            id <= 0 ==> (*final(self) == *old(self)),
            (id > 0 && (raw_table_has_id(*old(self), id) || old(self).len < MAX_RAW_SOURCES))
                ==> (raw_table_rel_spec(*final(self), id) <==> (rel_x && rel_y)),
    ))]
    pub fn set(&mut self, id: i32, rel_x: bool, rel_y: bool) {
        if id <= 0 {
            return;
        }
        let bits: u8 = if rel_x && rel_y {
            3
        } else if rel_x {
            1
        } else if rel_y {
            2
        } else {
            0
        };
        if let Some(i) = self.find_index(id) {
            self.entries[i] = RawSourceEntry { id, rel_axes: bits };
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(raw_entry_at(self.entries@, i as int).id == id);
                assert(raw_entry_at(self.entries@, i as int).rel_axes == bits);
                assert forall|k: int| 0 <= k < (self.len as int)
                    implies raw_entry_at(self.entries@, k).id > 0 by {
                    if k != (i as int) {
                        assert(raw_entry_at(self.entries@, k) == raw_entry_at(old(self).entries@, k));
                    }
                };
                assert forall|a: int, b: int| 0 <= a < b < (self.len as int)
                    implies raw_entry_at(self.entries@, a).id != raw_entry_at(self.entries@, b).id by {
                    assert(raw_entry_at(self.entries@, a).id == raw_entry_at(old(self).entries@, a).id);
                    assert(raw_entry_at(self.entries@, b).id == raw_entry_at(old(self).entries@, b).id);
                };
                if rel_x && rel_y {
                    assert(raw_table_rel_spec(*self, id));
                } else {
                    assert(!raw_table_rel_spec(*self, id)) by {
                        if raw_table_rel_spec(*self, id) {
                            let k = choose|k: int|
                                0 <= k < (self.len as int)
                                    && raw_entry_at(self.entries@, k).id == id
                                    && raw_entry_at(self.entries@, k).rel_axes == 3;
                            if k != (i as int) {
                                assert(raw_entry_at(self.entries@, k) == raw_entry_at(old(self).entries@, k));
                                if k < (i as int) {
                                    assert(raw_entry_at(old(self).entries@, k).id != raw_entry_at(old(self).entries@, i as int).id);
                                } else {
                                    assert(raw_entry_at(old(self).entries@, i as int).id != raw_entry_at(old(self).entries@, k).id);
                                }
                            }
                        }
                    };
                }
            }
            return;
        }
        if self.len < MAX_RAW_SOURCES {
            let idx = self.len;
            self.entries[idx] = RawSourceEntry { id, rel_axes: bits };
            self.len = idx + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(raw_entry_at(self.entries@, idx as int).id == id);
                assert(raw_entry_at(self.entries@, idx as int).rel_axes == bits);
                assert forall|k: int| 0 <= k < (self.len as int)
                    implies raw_entry_at(self.entries@, k).id > 0 by {
                    if k < (idx as int) {
                        assert(raw_entry_at(self.entries@, k) == raw_entry_at(old(self).entries@, k));
                    }
                };
                assert forall|a: int, b: int| 0 <= a < b < (self.len as int)
                    implies raw_entry_at(self.entries@, a).id != raw_entry_at(self.entries@, b).id by {
                    if b == (idx as int) {
                        assert(raw_entry_at(self.entries@, a) == raw_entry_at(old(self).entries@, a));
                        assert(raw_entry_at(old(self).entries@, a).id != id);
                    } else {
                        assert(raw_entry_at(self.entries@, a) == raw_entry_at(old(self).entries@, a));
                        assert(raw_entry_at(self.entries@, b) == raw_entry_at(old(self).entries@, b));
                    }
                };
                if rel_x && rel_y {
                    assert(raw_table_rel_spec(*self, id));
                } else {
                    assert(!raw_table_rel_spec(*self, id)) by {
                        if raw_table_rel_spec(*self, id) {
                            let k = choose|k: int|
                                0 <= k < (self.len as int)
                                    && raw_entry_at(self.entries@, k).id == id
                                    && raw_entry_at(self.entries@, k).rel_axes == 3;
                            if k < (idx as int) {
                                assert(raw_entry_at(self.entries@, k) == raw_entry_at(old(self).entries@, k));
                                assert(raw_entry_at(old(self).entries@, k).id != id);
                            }
                        }
                    };
                }
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            raw_table_wf(*self),
        ensures
            id <= 0 ==> !r,
            r <==> raw_table_rel_spec(*self, id),
    ))]
    pub fn is_relative(&self, id: i32) -> bool {
        if let Some(i) = self.find_index(id) {
            let ok = self.entries[i].rel_axes == 3;
            #[cfg(verus_keep_ghost)]
            proof! {
                if ok {
                    assert(raw_entry_at(self.entries@, i as int).id == id);
                    assert(raw_entry_at(self.entries@, i as int).rel_axes == 3);
                } else {
                    assert(!raw_table_rel_spec(*self, id)) by {
                        if raw_table_rel_spec(*self, id) {
                            let k = choose|k: int|
                                0 <= k < (self.len as int)
                                    && raw_entry_at(self.entries@, k).id == id
                                    && raw_entry_at(self.entries@, k).rel_axes == 3;
                            if k != (i as int) {
                                if k < (i as int) {
                                    assert(raw_entry_at(self.entries@, k).id != raw_entry_at(self.entries@, i as int).id);
                                } else {
                                    assert(raw_entry_at(self.entries@, i as int).id != raw_entry_at(self.entries@, k).id);
                                }
                            }
                        }
                    };
                }
            }
            ok
        } else {
            false
        }
    }
}

impl CursorHoldState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self { want: 0, held: 0 }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).held == 1,
            final(self).want == if shown > 0 { 1i32 } else { 0i32 },
    ))]
    pub fn begin(&mut self, shown: i32) {
        self.held = 1;
        self.want = if shown > 0 { 1 } else { 0 };
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == 0,
            final(self).held == old(self).held,
            final(self).want == if toggle >= 0 { if toggle > 0 { 1i32 } else { 0i32 } } else { old(self).want },
    ))]
    pub fn ask(&mut self, toggle: i32) -> i32 {
        if toggle >= 0 {
            self.want = if toggle > 0 { 1 } else { 0 };
        }
        0
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).held == 0,
            r == old(self).want,
            final(self).want == old(self).want,
    ))]
    pub fn end(&mut self) -> i32 {
        self.held = 0;
        self.want
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_end_plan_enforces_os_warp_order() {
        // Linux: warp BEFORE releasing grab/cursor so XWayland commits cursor_position_hint first.
        let lin = plan_capture_end(true, true, true, false, true, 1);
        assert_eq!(lin.warp_before_release, 1);
        assert_eq!(lin.release_grab, 1);
        assert_eq!(lin.restore_cursor, 1);
        assert_eq!(lin.show_value, 1);
        assert_eq!(lin.warp_after_release, 0);

        // Linux with software cursor or HUD hide still active: warp before ungrab, keep cursor hidden.
        let lin_held = plan_capture_end(true, true, true, true, true, 1);
        assert_eq!(lin_held.warp_before_release, 1);
        assert_eq!(lin_held.release_grab, 1);
        assert_eq!(lin_held.restore_cursor, 0);
        assert_eq!(lin_held.warp_after_release, 0);

        // Windows: exit SDL relative mode FIRST, then warp.
        let win = plan_capture_end(false, true, true, false, false, 1);
        assert_eq!(win.warp_before_release, 0);
        assert_eq!(win.release_grab, 1);
        assert_eq!(win.restore_cursor, 0);
        assert_eq!(win.warp_after_release, 1);

        // Inactive capture: no-op.
        let idle = plan_capture_end(true, false, true, false, false, 1);
        assert_eq!(idle, CaptureEndPlan::default());
    }

    #[test]
    fn pointer_track_prevents_double_warp_echo_snapback() {
        // Reproduces Defect 2: dragging in the left edge band (outside the CX Settings Panel on
        // 1920x1042) with >STALE_LIMIT buffered pre-warp events must NEVER fire a second warp while
        // Warp #1 is unresolved, and Echo #1 arriving late must absorb cleanly with zero snapback.
        let mut t = pointer_track_new();
        t.begin(150, 500, 1920, 1042, false);
        let w1 = t.feed(155, 500);
        assert_eq!((w1.moved, w1.dx, w1.warp, w1.wx, w1.wy), (1, 5, 1, 960, 521));
        assert_eq!(t.warps, 1);

        // Flood STALE_LIMIT + 10 pre-warp edge events: none may trigger a second warp.
        for i in 1..=(STALE_LIMIT + 10) {
            let r = t.feed(155 + (i % 40), 500);
            assert_eq!(r.warp, 0, "must never issue overlapping warp at i={i}");
        }
        assert_eq!(t.warps, 1);
        assert_eq!(t.phase, PHASE_LATE);
        assert_eq!(t.warping, 0);

        // Late Echo #1 lands at center: absorbed with zero delta, transitions to VERIFY.
        let echo = t.feed(960, 521);
        assert_eq!((echo.moved, echo.dx, echo.dy, echo.warp), (0, 0, 0, 0));
        assert_eq!(t.phase, PHASE_VERIFY);

        // Subsequent real drag motion right by +300 px (no Echo #2 exists!).
        let m1 = t.feed(1060, 521);
        assert_eq!((m1.moved, m1.dx, m1.dy), (1, 100, 0));
        let m2 = t.feed(1260, 521);
        assert_eq!((m2.moved, m2.dx, m2.dy), (1, 200, 0));
    }

    #[test]
    fn pointer_track_recovers_xwayland_unemulated_snapback() {
        // Reproduces Defect 4: X11 DIX echoes (960, 521) immediately, then KWin delivers absolute
        // wl_pointer.motion at the pre-warp edge (158, 500). Must emit (+3, 0), NOT (-802, 0)!
        let mut t = pointer_track_new();
        t.begin(150, 500, 1920, 1042, false);
        let w1 = t.feed(155, 500);
        assert_eq!((w1.dx, w1.warp, w1.wx, w1.wy), (5, 1, 960, 521));

        // X11 DIX synthetic echo at center:
        let echo = t.feed(960, 521);
        assert_eq!((echo.moved, echo.dx, echo.warp, t.phase), (0, 0, 0, PHASE_VERIFY));

        // Unemulated Wayland motion right back at the edge:
        let snap = t.feed(158, 500);
        assert_eq!((snap.moved, snap.dx, snap.dy, snap.warp), (1, 3, 0, 0));
        assert_eq!((t.lost, t.lost_total, t.snapbacks, t.warping), (1, 1, 1, 1));

        // Cooldown holds off retrying for SNAPBACK_COOLDOWN motions.
        for i in 1..=SNAPBACK_COOLDOWN {
            let c = t.feed(158 + i, 500);
            assert_eq!((c.dx, c.warp), (1, 0));
        }

        // Next edge motion retries Warp #2; second snapback disables warping cleanly with zero jump.
        let w2 = t.feed(158 + SNAPBACK_COOLDOWN + 1, 500);
        assert_eq!((w2.dx, w2.warp), (1, 1));
        assert_eq!(t.feed(960, 521).moved, 0);
        let snap2 = t.feed(158 + SNAPBACK_COOLDOWN + 4, 500);
        assert_eq!((snap2.moved, snap2.dx, snap2.warp), (1, 3, 0));
        assert_eq!((t.lost, t.warping, t.snapbacks), (2, 0, 2));
        assert_eq!(t.feed(158 + SNAPBACK_COOLDOWN + 5, 500).warp, 0);
    }

    #[test]
    fn pointer_track_fences_stale_release_warp_echo_across_drags() {
        // Reproduces Defect 3: Drag 1 releases with warp to (150, 500); Drag 2 starts at (960, 521)
        // ahead of that synthetic MotionNotify(150, 500). Must absorb (150, 500) with zero snap.
        let mut t = pointer_track_new();
        t.begin(150, 500, 1920, 1042, false);
        t.arm_release_warp(150, 500);

        // Drag 2 starts far from (150, 500): fence remains armed.
        t.begin(960, 521, 1920, 1042, false);
        assert_eq!(t.release_pending, 1);
        let stale_echo = t.feed(150, 500);
        assert_eq!((stale_echo.moved, stale_echo.dx, stale_echo.dy, stale_echo.warp), (0, 0, 0, 0));
        assert_eq!(t.release_pending, 0);

        // Case A: subsequent motion comes from (150, 500) -> (+4, 0).
        let after = t.feed(154, 500);
        assert_eq!((after.moved, after.dx, after.dy), (1, 4, 0));

        // Case B: Wayland ignored release warp so subsequent motion comes from (960, 521) -> (+4, 0).
        t.arm_release_warp(150, 500);
        t.begin(960, 521, 1920, 1042, false);
        assert_eq!(t.feed(150, 500).moved, 0);
        let snap = t.feed(964, 521);
        assert_eq!((snap.moved, snap.dx, snap.dy), (1, 4, 0));
    }

    #[test]
    fn raw_accum_conserves_subpixel_deltas_and_source_table_gates_absolute() {
        let mut acc = raw_accum_new();
        let mut total_x = 0i32;
        let mut total_y = 0i32;
        // 10 steps of +0.4 px (102/256) and -0.3 px (-77/256): exact conservation.
        for _ in 0..10 {
            let r = acc.add_scaled(102, -77);
            total_x += r.dx;
            total_y += r.dy;
            assert!(-RAW_SCALE < acc.rem_x && acc.rem_x < RAW_SCALE);
            assert!(-RAW_SCALE < acc.rem_y && acc.rem_y < RAW_SCALE);
        }
        assert_eq!(total_x as i64 * RAW_SCALE + acc.rem_x, 1020);
        assert_eq!(total_y as i64 * RAW_SCALE + acc.rem_y, -770);
        assert_eq!((acc.active, acc.events), (1, 10));

        acc.reset();
        assert_eq!((acc.rem_x, acc.rem_y, acc.active, acc.events), (0, 0, 0, 10));

        let mut tbl = raw_source_table_new();
        tbl.set(6, false, false); // xwayland-pointer:1 (XIModeAbsolute)
        tbl.set(7, true, true);   // xwayland-relative-pointer:1 (XIModeRelative)
        assert!(!tbl.is_relative(0));
        assert!(!tbl.is_relative(6));
        assert!(tbl.is_relative(7));
        assert!(!tbl.is_relative(99));
        tbl.set(7, true, false);  // single-axis relative is rejected
        assert!(!tbl.is_relative(7));
        tbl.clear();
        assert!(!tbl.is_relative(7));
    }

    #[test]
    fn pointer_track_and_cursor_hold_match_selfcheck() {
        let mut t = pointer_track_new();
        t.begin(960, 540, 1920, 1080, false);
        let r1 = t.feed(975, 530);
        assert_eq!((r1.moved, r1.dx, r1.dy, r1.warp), (1, 15, -10, 0));

        // Edge triggers warp to window center and subsequent stale events drop up to STALE_LIMIT - 1.
        let r_edge = t.feed(10, 540);
        assert_eq!((r_edge.moved, r_edge.warp, r_edge.wx, r_edge.wy), (1, 1, 960, 540));
        assert_eq!(t.warps, 1);

        let mut any = false;
        for i in 1..STALE_LIMIT {
            any |= t.feed(1700 + i, 502).moved != 0;
        }
        assert!(!any && t.dropped == STALE_LIMIT - 1 && t.lost_total == 0);

        // Hitting STALE_LIMIT marks warp lost and pauses warping; arriving at center late resyncs without jump.
        let r_lost = t.feed(1720, 502);
        assert_eq!((r_lost.moved, t.lost_total, t.late, t.warping), (0, 1, 1, 0));
        let r_resync = t.feed(960, 540);
        assert_eq!((r_resync.moved, t.late, t.warping), (0, 0, 1));

        let mut h = cursor_hold_new();
        h.begin(1);
        assert_eq!((h.held, h.ask(-1), h.ask(0), h.ask(1)), (1, 0, 0, 0));
        assert_eq!(h.end(), 1);
        assert_eq!(h.held, 0);
    }

    #[test]
    fn xi2_select_plan_satisfies_protocol_and_rejects_badvalue_variants() {
        // Constant sanity against XISetMask(ptr, event) = ptr[event >> 3] |= 1 << (event & 7).
        assert_eq!((XI_HIERARCHY_CHANGED >> 3, 1u8 << (XI_HIERARCHY_CHANGED & 7)), (1, XI_MASK_BYTE1_HIERARCHY));
        assert_eq!((XI_RAW_MOTION >> 3, 1u8 << (XI_RAW_MOTION & 7)), (2, XI_MASK_BYTE2_RAW_MOTION));

        // Verified plan passes both when enabling and clearing.
        let on = xi2_select_plan(true);
        assert!(xi2_select_plan_valid(on));
        assert_eq!(on.entries[0], Xi2MaskEntry { deviceid: XI_ALL_MASTER_DEVICES, mask: [0, 0, 0x02, 0] });
        assert_eq!(on.entries[1], Xi2MaskEntry { deviceid: XI_ALL_DEVICES, mask: [0, 0x08, 0, 0] });

        let off = xi2_select_plan(false);
        assert!(xi2_select_plan_valid(off));
        assert_eq!(off.entries[0], Xi2MaskEntry { deviceid: XI_ALL_MASTER_DEVICES, mask: [0, 0, 0, 0] });
        assert_eq!(off.entries[1], Xi2MaskEntry { deviceid: XI_ALL_DEVICES, mask: [0, 0, 0, 0] });

        // Exact reported crash: XI_HierarchyChanged + XI_RawMotion on XIAllMasterDevices -> BadValue 0xb.
        let old_buggy = Xi2MaskEntry {
            deviceid: XI_ALL_MASTER_DEVICES,
            mask: [0, XI_MASK_BYTE1_HIERARCHY, XI_MASK_BYTE2_RAW_MOTION, 0],
        };
        assert!(!xi2_mask_entry_valid(old_buggy));

        // Unseen variants rejected by the same protocol validator:
        // 1. XI_HierarchyChanged alone on XIAllMasterDevices or a specific device ID (2).
        assert!(!xi2_mask_entry_valid(Xi2MaskEntry { deviceid: XI_ALL_MASTER_DEVICES, mask: [0, 0x08, 0, 0] }));
        assert!(!xi2_mask_entry_valid(Xi2MaskEntry { deviceid: 2, mask: [0, 0x08, 0, 0] }));
        // 2. XI_RawMotion or XI_RawKeyPress on a slave/specific device ID (7).
        assert!(!xi2_mask_entry_valid(Xi2MaskEntry { deviceid: 7, mask: [0, 0, 0x02, 0] }));
        assert!(!xi2_mask_entry_valid(Xi2MaskEntry { deviceid: 7, mask: [0, 0x20, 0, 0] }));
        // 3. Event 0 (not an XI2 event) or XI 2.3+ / unknown bit (25..31) when negotiating XI 2.2.
        assert!(!xi2_mask_entry_valid(Xi2MaskEntry { deviceid: XI_ALL_DEVICES, mask: [0x01, 0, 0, 0] }));
        assert!(!xi2_mask_entry_valid(Xi2MaskEntry { deviceid: XI_ALL_DEVICES, mask: [0, 0, 0, 0x02] }));
        // 4. Negative device ID.
        assert!(!xi2_mask_entry_valid(Xi2MaskEntry { deviceid: -1, mask: [0, 0, 0, 0] }));
        // 5. Duplicate device IDs in one XISelectEvents plan (second entry overwrites first).
        assert!(!xi2_select_plan_valid(Xi2SelectPlan {
            entries: [
                Xi2MaskEntry { deviceid: XI_ALL_DEVICES, mask: [0, 0x08, 0, 0] },
                Xi2MaskEntry { deviceid: XI_ALL_DEVICES, mask: [0, 0, 0x02, 0] },
            ],
        }));
    }
}
