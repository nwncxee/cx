//! Pure-Rust action-camera head-tracking service (`managed/Services/Camera/HeadTrackService.cs`).
//!
//! Replaces `CNWCCreature::UpdateLookAt` for the local player with `BeginLookAtAnimate` on itself
//! and chains `LookAtAnimation::Control` (priority 50) to steer head yaw/pitch along `-camera_forward`.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicPtr, Ordering};

use cx_core::camera::solve::{
    DEG, HEAD_BLEND, HEAD_REACH, HeadClampLatch, asin_f32, head_clamp, pose_quat, quat_forward,
    quat_mul, quat_y_axis, rotation_arc, yaw_of_quat,
};

use crate::engine::abi::Vec3;
use crate::engine::builds;
use crate::engine::engine_gen::views::{CNWCCreature, Gob, LookAtAnimation, Part};
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::service::HostContext;
use crate::services::camera::service::{
    mode, mode_head_pitch, mode_head_track, mode_head_yaw, player_creature, rendered,
};
use crate::services::{read_slot, read_trampoline, store_opt_fn};
use crate::services::camera::mouse_look;
use crate::platform::sync::SpinMutex;

const REQUIRED_CLASSES: [&str; 3] = ["CNWCCreature", "LookAtAnimation", "Part"];
const DEFAULT_HEAD_BONE: &[u8] = b"head_g";

/// Cold/DB bridge implemented in C# `HeadTrackService`:
/// - `is_alloy`: when non-zero, `DriveDb` already ran in C# using `gob` + `creature` and returned 1 if aimed.
/// - Otherwise writes null-terminated bone name UTF-8 bytes into `out_bone[..cap]` and returns byte length.
pub type HeadRigLookupCb = unsafe extern "C" fn(
    creature: isize,
    gob: isize,
    out_bone: *mut u8,
    cap: usize,
    out_alloy_handled: *mut u8,
) -> usize;

pub type DbAimCb = unsafe extern "C" fn(
    gob: isize,
    bone: *const u8,
    bone_len: usize,
    arc_h: f32,
    arc_v: f32,
    blend: f32,
    reach: f32,
    want_yaw_out: *mut f32,
    want_pitch_out: *mut f32,
) -> u8;

pub type DbApplyAimCb = unsafe extern "C" fn(gob: isize, yaw: f32, pitch: f32);

struct HeadState {
    latch: HeadClampLatch,
}

static STATE: SpinMutex<HeadState> = SpinMutex::new(HeadState {
    latch: HeadClampLatch { released: false },
});

static GOB: AtomicIsize = AtomicIsize::new(0);
static ARMED: AtomicBool = AtomicBool::new(false);
static PROBED: AtomicBool = AtomicBool::new(false);
static ROT: AtomicBool = AtomicBool::new(false);
static DRIVES: AtomicI32 = AtomicI32::new(0);
static WRITES: AtomicI32 = AtomicI32::new(0);

static UPDATE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CONTROL_NEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static RIG_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_MEASURE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_AIM_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct HeadTrackStats {
    pub armed: u8,
    pub rot: u8,
    pub enabled: u8,
    pub drives: i32,
    pub writes: i32,
}

#[inline]
fn display_mode() -> i32 {
    let m = mode();
    if (0..3).contains(&m) { m } else { 0 }
}

#[inline]
fn wanted() -> bool {
    let m = mode();
    ARMED.load(Ordering::Acquire)
        && !ROT.load(Ordering::Acquire)
        && mode_head_track(m)
        && mouse_look::action_held()
}

fn normalize_bone_name(bone: &mut [u8; 64], raw_len: usize) -> usize {
    let cap = bone.len() - 1;
    let bounded = raw_len.min(cap);
    let mut len = 0usize;
    while len < bounded && bone[len] != 0 {
        len += 1;
    }
    if len == 0 {
        let n = DEFAULT_HEAD_BONE.len();
        bone[..n].copy_from_slice(DEFAULT_HEAD_BONE);
        bone[n] = 0;
        n
    } else {
        bone[len] = 0;
        len
    }
}

fn drive_db(gob: isize, bone: &[u8], arc_h: f32, arc_v: f32) -> bool {
    let (Some(meas), Some(apply)) = (
        unsafe { read_trampoline::<DbAimCb>(&DB_MEASURE_CB) },
        unsafe { read_trampoline::<DbApplyAimCb>(&DB_AIM_CB) },
    ) else {
        return false;
    };
    let mut want_yaw = 0.0f32;
    let mut want_pitch = 0.0f32;
    if unsafe {
        meas(
            gob,
            bone.as_ptr(),
            bone.len(),
            arc_h,
            arc_v,
            HEAD_BLEND,
            HEAD_REACH,
            &mut want_yaw,
            &mut want_pitch,
        )
    } == 0
    {
        return false;
    }
    let (yaw, pitch) = {
        let mut st = STATE.lock();
        head_clamp(&mut st.latch, want_yaw, want_pitch, arc_h, arc_v)
    };
    unsafe { apply(gob, yaw, pitch) };
    WRITES.fetch_add(1, Ordering::Relaxed);
    true
}

pub fn set_callbacks(
    rig_cb: Option<HeadRigLookupCb>,
    db_measure_cb: Option<DbAimCb>,
    db_aim_cb: Option<DbApplyAimCb>,
) {
    store_opt_fn(&RIG_CB, rig_cb);
    store_opt_fn(&DB_MEASURE_CB, db_measure_cb);
    store_opt_fn(&DB_AIM_CB, db_aim_cb);
}

unsafe extern "C" fn on_update_look_at(creature: isize) {
    if creature == 0 {
        GOB.store(0, Ordering::Release);
        return;
    }
    let Some(orig) = (unsafe { read_slot::<fns::UpdateLookAtFn>(&UPDATE_ORIG) }) else {
        GOB.store(0, Ordering::Release);
        return;
    };
    if !wanted() {
        GOB.store(0, Ordering::Release);
        unsafe { orig(creature) };
        return;
    }
    if creature != player_creature() {
        unsafe { orig(creature) };
        return;
    }
    if !PROBED.swap(true, Ordering::AcqRel) {
        let ok = unsafe { builds::global().probe_class_ptr("CNWCCreature", creature as *const u8) };
        if !ok {
            ROT.store(true, Ordering::Release);
            GOB.store(0, Ordering::Release);
            crate::runtime::log::global_always("HeadTrack: CNWCCreature layout probe failed -- standing down");
            unsafe { orig(creature) };
            return;
        }
    } else if ROT.load(Ordering::Acquire) {
        GOB.store(0, Ordering::Release);
        unsafe { orig(creature) };
        return;
    }

    let vtbl = unsafe { *(creature as *const isize) };
    if vtbl == 0 {
        GOB.store(0, Ordering::Release);
        unsafe { orig(creature) };
        return;
    }
    let gob = unsafe { CNWCCreature::new(creature).get_model(0xff, 1) };
    if gob == 0 {
        GOB.store(0, Ordering::Release);
        unsafe { orig(creature) };
        return;
    }

    let mut bone = [0u8; 64];
    let mut alloy_handled = 0u8;
    let bone_len = if let Some(rig_cb) = unsafe { read_trampoline::<HeadRigLookupCb>(&RIG_CB) } {
        unsafe { rig_cb(creature, gob, bone.as_mut_ptr(), bone.len(), &mut alloy_handled) }
    } else {
        0
    };
    let name_len = normalize_bone_name(&mut bone, bone_len);

    GOB.store(gob, Ordering::Release);
    DRIVES.fetch_add(1, Ordering::Relaxed);

    let m = mode();
    let arc_h = mode_head_yaw(m);
    let arc_v = mode_head_pitch(m);

    if crate::services::camera::bridge::alloy_on() {
        let _ = drive_db(gob, &bone[..name_len], arc_h, arc_v);
        return;
    }

    let _ = alloy_handled;
    unsafe {
        Gob::new(gob).begin_look_at_animate(
            gob,
            bone.as_mut_ptr(),
            bone.as_mut_ptr(),
            arc_h,
            arc_v,
            HEAD_BLEND,
            HEAD_REACH,
        );
    }
}

unsafe extern "C" fn on_control(self_ptr: isize) {
    if let Some(next) = unsafe { read_slot::<fns::LookAtControlFn>(&CONTROL_NEXT) } {
        unsafe { next(self_ptr) };
    }
    let gob = GOB.load(Ordering::Acquire);
    if gob == 0 || self_ptr == 0 || !wanted() {
        return;
    }
    let anim = LookAtAnimation::new(self_ptr);
    if unsafe { anim.gob().ptr != gob || anim.finished() != 0 } {
        return;
    }
    let key = unsafe { anim.target_key() as *mut f32 };
    let head = unsafe { anim.head_part() };
    if key.is_null() || head.is_null() {
        return;
    }

    let (_, cam_yaw, cam_pitch, _) = rendered();
    let f = quat_forward(pose_quat(cam_yaw, cam_pitch));
    let dir = [-f[0], -f[1], -f[2]];
    let mut pos = Vec3::default();
    let mut world = [0.0f32; 4];
    unsafe { head.part_get_world(&mut pos, world.as_mut_ptr()) };
    // Engine world quaternion is (w, x, y, z) -> [x, y, z, w].
    let wq = [world[1], world[2], world[3], world[0]];
    let lq_v = unsafe { Part::new(head.ptr).rot() };
    let lq = [lq_v.x, lq_v.y, lq_v.z, lq_v.w];
    let fwd = quat_y_axis(wq);
    if fwd[0] * fwd[0] + fwd[1] * fwd[1] + fwd[2] * fwd[2] < 1e-12 {
        return;
    }
    let want_yaw = yaw_of_quat(quat_mul(rotation_arc(fwd, dir), lq));
    let want_pitch = asin_f32(dir[2]) / DEG;
    let m = mode();
    let (yaw, pitch) = {
        let mut st = STATE.lock();
        head_clamp(&mut st.latch, want_yaw, want_pitch, mode_head_yaw(m), mode_head_pitch(m))
    };
    let q = pose_quat(yaw, pitch);
    unsafe {
        *key.add(0) = q[0];
        *key.add(1) = q[1];
        *key.add(2) = q[2];
        *key.add(3) = q[3];
    }
    WRITES.fetch_add(1, Ordering::Relaxed);
}

pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
        return false;
    }
    if !crate::services::require_syms(
        ctx,
        &[
            SymId::UpdateLookAt,
            SymId::LookAtControl,
            SymId::BeginLookAtAnimate,
            SymId::PartGetWorld,
        ],
        "HeadTrack",
    ) {
        return false;
    }
    let next_update = ctx.hooks.chain_sym(
        SymId::UpdateLookAt,
        on_update_look_at as *const () as usize as isize,
        100,
    );
    UPDATE_ORIG.store(next_update.cast::<c_void>(), Ordering::Release);
    if next_update.is_null() {
        ctx.log.info("HeadTrack: standing down (UpdateLookAt chain refused)");
        return false;
    }
    let next = ctx.hooks.chain_sym(
        SymId::LookAtControl,
        on_control as *const () as usize as isize,
        50,
    );
    CONTROL_NEXT.store(next.cast::<c_void>(), Ordering::Release);
    if next.is_null() {
        ctx.log.info("HeadTrack: standing down (Control chain refused)");
        return false;
    }
    ARMED.store(true, Ordering::Release);
    let m = display_mode();
    let log_msg = alloc::format!(
        "HeadTrack: hooked CNWCCreature::UpdateLookAt + LookAtAnimation::Control (arcs {:.0}/{:.0} deg, {})",
        mode_head_yaw(m),
        mode_head_pitch(m),
        if mode_head_track(m) { "on" } else { "off" }
    );
    ctx.log.info(&log_msg);
    true
}

pub fn stats() -> HeadTrackStats {
    HeadTrackStats {
        armed: u8::from(ARMED.load(Ordering::Acquire)),
        rot: u8::from(ROT.load(Ordering::Acquire)),
        enabled: u8::from(mode_head_track(display_mode())),
        drives: DRIVES.load(Ordering::Relaxed),
        writes: WRITES.load(Ordering::Relaxed),
    }
}

pub fn reset_for_test() {
    STATE.lock().latch.released = false;
    GOB.store(0, Ordering::Release);
    ARMED.store(false, Ordering::Release);
    PROBED.store(false, Ordering::Release);
    ROT.store(false, Ordering::Release);
    DRIVES.store(0, Ordering::Release);
    WRITES.store(0, Ordering::Release);
    UPDATE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    CONTROL_NEXT.store(core::ptr::null_mut(), Ordering::Release);
    RIG_CB.store(core::ptr::null_mut(), Ordering::Release);
    DB_MEASURE_CB.store(core::ptr::null_mut(), Ordering::Release);
    DB_AIM_CB.store(core::ptr::null_mut(), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicU32;

    static MEAS_CALLS: AtomicI32 = AtomicI32::new(0);
    static MEAS_RETURN: AtomicI32 = AtomicI32::new(1);
    static MEAS_YAW_BITS: AtomicU32 = AtomicU32::new(0);
    static MEAS_PITCH_BITS: AtomicU32 = AtomicU32::new(0);
    static MEAS_BONE_MATCHED: AtomicBool = AtomicBool::new(false);
    static APPLY_CALLS: AtomicI32 = AtomicI32::new(0);
    static APPLY_YAW_BITS: AtomicU32 = AtomicU32::new(0);
    static APPLY_PITCH_BITS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn fake_meas(
        _gob: isize,
        bone: *const u8,
        bone_len: usize,
        _arc_h: f32,
        _arc_v: f32,
        _blend: f32,
        _reach: f32,
        want_yaw_out: *mut f32,
        want_pitch_out: *mut f32,
    ) -> u8 {
        MEAS_CALLS.fetch_add(1, Ordering::Relaxed);
        let bytes = if bone.is_null() {
            &[]
        } else {
            unsafe { core::slice::from_raw_parts(bone, bone_len) }
        };
        MEAS_BONE_MATCHED.store(bytes == b"head_g", Ordering::Release);
        unsafe {
            *want_yaw_out = f32::from_bits(MEAS_YAW_BITS.load(Ordering::Acquire));
            *want_pitch_out = f32::from_bits(MEAS_PITCH_BITS.load(Ordering::Acquire));
        }
        MEAS_RETURN.load(Ordering::Acquire) as u8
    }

    unsafe extern "C" fn fake_apply(_gob: isize, yaw: f32, pitch: f32) {
        APPLY_CALLS.fetch_add(1, Ordering::Relaxed);
        APPLY_YAW_BITS.store(yaw.to_bits(), Ordering::Release);
        APPLY_PITCH_BITS.store(pitch.to_bits(), Ordering::Release);
    }

    #[test]
    fn normalize_bone_name_trims_nul_and_defaults_to_head_g() {
        let mut buf = [0u8; 64];
        buf[..7].copy_from_slice(b"head_g\0");
        assert_eq!(normalize_bone_name(&mut buf, 7), 6);
        assert_eq!(&buf[..7], b"head_g\0");

        let mut buf2 = [0u8; 64];
        buf2[..9].copy_from_slice(b"wolf_head");
        assert_eq!(normalize_bone_name(&mut buf2, 9), 9);
        assert_eq!(&buf2[..10], b"wolf_head\0");

        let mut buf3 = [0x55u8; 64];
        assert_eq!(normalize_bone_name(&mut buf3, 0), 6);
        assert_eq!(&buf3[..7], b"head_g\0");

        let mut buf4 = [0u8; 64];
        buf4[..4].copy_from_slice(b"\0abc");
        assert_eq!(normalize_bone_name(&mut buf4, 4), 6);
        assert_eq!(&buf4[..7], b"head_g\0");

        let mut buf5 = [b'x'; 64];
        assert_eq!(normalize_bone_name(&mut buf5, 999), 63);
        assert_eq!(buf5[63], 0);
    }

    #[test]
    fn drive_db_passes_trimmed_bone_clamps_and_counts_writes() {
        reset_for_test();
        MEAS_CALLS.store(0, Ordering::Release);
        APPLY_CALLS.store(0, Ordering::Release);
        MEAS_BONE_MATCHED.store(false, Ordering::Release);

        set_callbacks(None, Some(fake_meas), Some(fake_apply));

        let mut buf = [0u8; 64];
        buf[..7].copy_from_slice(b"head_g\0");
        let n = normalize_bone_name(&mut buf, 7);

        // Clamped within release threshold: 85 -> 70, 45 -> 30.
        MEAS_RETURN.store(1, Ordering::Release);
        MEAS_YAW_BITS.store(85.0f32.to_bits(), Ordering::Release);
        MEAS_PITCH_BITS.store(45.0f32.to_bits(), Ordering::Release);
        assert!(drive_db(123, &buf[..n], 70.0, 30.0));
        assert!(MEAS_BONE_MATCHED.load(Ordering::Acquire));
        assert_eq!(APPLY_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(WRITES.load(Ordering::Acquire), 1);
        assert!((f32::from_bits(APPLY_YAW_BITS.load(Ordering::Acquire)) - 70.0).abs() < 1e-5);
        assert!((f32::from_bits(APPLY_PITCH_BITS.load(Ordering::Acquire)) - 30.0).abs() < 1e-5);

        // Past arc_h + 20 triggers release latch (yaw becomes 0).
        MEAS_YAW_BITS.store(95.0f32.to_bits(), Ordering::Release);
        MEAS_PITCH_BITS.store((-10.0f32).to_bits(), Ordering::Release);
        assert!(drive_db(123, &buf[..n], 70.0, 30.0));
        assert_eq!(APPLY_CALLS.load(Ordering::Acquire), 2);
        assert_eq!(WRITES.load(Ordering::Acquire), 2);
        assert!((f32::from_bits(APPLY_YAW_BITS.load(Ordering::Acquire)) - 0.0).abs() < 1e-5);
        assert!((f32::from_bits(APPLY_PITCH_BITS.load(Ordering::Acquire)) + 10.0).abs() < 1e-5);

        // Measure returning 0 does not apply aim or increment writes.
        MEAS_RETURN.store(0, Ordering::Release);
        assert!(!drive_db(123, &buf[..n], 70.0, 30.0));
        assert_eq!(MEAS_CALLS.load(Ordering::Acquire), 3);
        assert_eq!(APPLY_CALLS.load(Ordering::Acquire), 2);
        assert_eq!(WRITES.load(Ordering::Acquire), 2);

        reset_for_test();
    }
}
