//! Phase 12 Slice 3 FFI exports: Camera, FreeCam, MouseLook, AimAssist, TargetFire,
//! ActionFeedback, PointerCapture, HeadTrack, TabTarget, Interact, and HotkeyInput.

use cx_core::camera::solve::{
    pose_quat, pose_roll_quat, quat_forward, quat_right, quat_y_axis, rig_pos, rotation_arc,
    settle_collision_flag, wrap_deg, yaw_of_quat,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::camera::service as camera;
use cx_host::services::camera::service::{CameraPeriodStats, CameraReportStats};
use cx_host::services::camera::bridge as camera_bridge;
use cx_host::services::camera::bridge::{CameraUiBridgeConfig};
use cx_host::services::camera::free_cam::{
    self, FreeCamStats, FreeCamToggleResult, NoticeCb, ToggleCb,
};
use cx_host::services::camera::head_track::{self, DbAimCb, DbApplyAimCb, HeadRigLookupCb, HeadTrackStats};
use cx_host::services::hotkeys::input as hotkey_input;
use cx_host::services::world::interact::{self, AreaLoadedCb, InteractInitResult, KeyDownCb, KeyUpCb};
use cx_host::services::camera::mouse_look::{self, ActionFeedbackSample, CoverPickCb, MouseLookReportStats};
use cx_host::services::ui::pointer_capture::{self, PointerCaptureStats};
use cx_host::services::camera::tab_target::{self, TabTargetStats};

use crate::host::services::with_ffi_host_ctx;

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || core::mem::size_of::<T>() != core::mem::size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

// ---- Bridge ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_bridge_configure(cfg: *const CameraUiBridgeConfig) {
    if !cfg.is_null() {
        unsafe { camera_bridge::configure(&*cfg) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_bridge_set_alloy_on(on: u8) {
    camera_bridge::set_alloy_on(on != 0);
}

// ---- PointerCapture ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_pointer_capture_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| pointer_capture::init(ctx));
    }
    u8::from(!hooks.is_null() && !frames.is_null())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_pointer_capture_begin(x: i32, y: i32, warped: u8) {
    pointer_capture::begin(x, y, warped != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_pointer_capture_end() {
    pointer_capture::end();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_pointer_capture_end_at(x: i32, y: i32) {
    pointer_capture::end_at(x, y);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_pointer_capture_delta(
    ev: isize,
    out_dx: *mut i32,
    out_dy: *mut i32,
) -> u8 {
    let Some((dx, dy)) = pointer_capture::delta(ev) else {
        return 0;
    };
    if !out_dx.is_null() {
        unsafe { *out_dx = dx };
    }
    if !out_dy.is_null() {
        unsafe { *out_dy = dy };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_pointer_capture_stats(out: *mut PointerCaptureStats) {
    if !out.is_null() {
        unsafe { *out = pointer_capture::stats() };
    }
}

// ---- CameraService ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, camera::init) }.unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_db_before(self_ptr: isize, dt: f32) {
    camera::db_before(self_ptr, dt);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_db_after(self_ptr: isize, dt: f32) {
    camera::db_after(self_ptr, dt);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_app() -> isize {
    camera::app()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_module() -> isize {
    camera::module()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_player_creature() -> isize {
    camera::player_creature()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_area_creatures() -> i32 {
    camera::area_creatures()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_gate() -> u8 {
    camera::gate()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_gate_up() -> u8 {
    u8::from(camera::gate_up())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_live() -> u8 {
    u8::from(camera::live())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_mode() -> i32 {
    camera::mode()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_rendered(
    out_pos3: *mut f32,
    out_yaw: *mut f32,
    out_pitch: *mut f32,
    out_fov: *mut f32,
) {
    let (pos, yaw, pitch, fov) = camera::rendered();
    if !out_pos3.is_null() {
        unsafe {
            *out_pos3 = pos[0];
            *out_pos3.add(1) = pos[1];
            *out_pos3.add(2) = pos[2];
        }
    }
    if !out_yaw.is_null() {
        unsafe { *out_yaw = yaw };
    }
    if !out_pitch.is_null() {
        unsafe { *out_pitch = pitch };
    }
    if !out_fov.is_null() {
        unsafe { *out_fov = fov };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_settle_collision(mod_ptr: isize) {
    camera::settle_collision(mod_ptr);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_settle_flag(
    flags: *mut i32,
    rig_wants_off: u8,
    we_set: *mut u8,
) {
    if flags.is_null() || we_set.is_null() {
        return;
    }
    let (nf, nws) = unsafe { settle_collision_flag(*flags, rig_wants_off != 0, *we_set != 0) };
    unsafe {
        *flags = nf;
        *we_set = u8::from(nws);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_pose(yaw: f32, pitch: f32, out_xyzw4: *mut f32) {
    if out_xyzw4.is_null() {
        return;
    }
    let q = pose_quat(yaw, pitch);
    unsafe {
        *out_xyzw4 = q[0];
        *out_xyzw4.add(1) = q[1];
        *out_xyzw4.add(2) = q[2];
        *out_xyzw4.add(3) = q[3];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_forward(xyzw4: *const f32, out_xyz3: *mut f32) {
    if xyzw4.is_null() || out_xyz3.is_null() {
        return;
    }
    let f = unsafe { quat_forward([*xyzw4, *xyzw4.add(1), *xyzw4.add(2), *xyzw4.add(3)]) };
    unsafe {
        *out_xyz3 = f[0];
        *out_xyz3.add(1) = f[1];
        *out_xyz3.add(2) = f[2];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_right(xyzw4: *const f32, out_xyz3: *mut f32) {
    if xyzw4.is_null() || out_xyz3.is_null() {
        return;
    }
    let r = unsafe { quat_right([*xyzw4, *xyzw4.add(1), *xyzw4.add(2), *xyzw4.add(3)]) };
    unsafe {
        *out_xyz3 = r[0];
        *out_xyz3.add(1) = r[1];
        *out_xyz3.add(2) = r[2];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_rig(
    pos: *const f32,
    q_xyzw4: *const f32,
    off_x: f32,
    off_y: f32,
    out_pos3: *mut f32,
    out_on: *mut u8,
) {
    if pos.is_null() || q_xyzw4.is_null() || out_pos3.is_null() {
        return;
    }
    let (p, on) = unsafe {
        rig_pos(
            [*pos, *pos.add(1), *pos.add(2)],
            [*q_xyzw4, *q_xyzw4.add(1), *q_xyzw4.add(2), *q_xyzw4.add(3)],
            off_x,
            off_y,
        )
    };
    unsafe {
        *out_pos3 = p[0];
        *out_pos3.add(1) = p[1];
        *out_pos3.add(2) = p[2];
    }
    if !out_on.is_null() {
        unsafe { *out_on = u8::from(on) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_report(out: *mut CameraReportStats) {
    if !out.is_null() {
        unsafe { *out = camera::report_stats() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_take_period(offset_on: u8, out: *mut CameraPeriodStats) {
    let stats = camera::take_period_stats(offset_on != 0);
    if !out.is_null() {
        unsafe { *out = stats };
    }
}

// ---- PhotoModeService (photo mode's camera, formerly the free camera) ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_free_cam_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    notice_cb: usize,
    toggle_cb: usize,
) -> u8 {
    free_cam::set_notice_cb(unsafe { opt_fn::<NoticeCb>(notice_cb) });
    free_cam::set_toggle_cb(unsafe { opt_fn::<ToggleCb>(toggle_cb) });
    u8::from(unsafe { with_ffi_host_ctx(hooks, frames, free_cam::init) }.unwrap_or(false))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_active() -> u8 {
    u8::from(free_cam::active())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_free_cam_toggle(out: *mut FreeCamToggleResult) {
    let r = free_cam::toggle();
    if !out.is_null() {
        unsafe { *out = r };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_set_toggle_key(code: i32) {
    free_cam::set_toggle_key(code);
}

/// Binds `photo.panelkey`, the key that hides the photo mode toolset; 0 unbinds it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_set_panel_key(code: i32) {
    free_cam::set_panel_key(code);
}

/// Binds `photo.playkey`, the key that plays and pauses the sky animation; 0 unbinds it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_set_play_key(code: i32) {
    free_cam::set_play_key(code);
}

/// 1 while photo mode is on and its toolset is not hidden.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_panel_shown() -> u8 {
    u8::from(free_cam::panel_shown())
}

/// Hides (1) or shows (0) the photo mode toolset; the next entry shows it again.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_set_panel_hidden(hidden: u8) {
    free_cam::set_panel_hidden(hidden != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_set_flight_keys(up: i32, down: i32, roll_l: i32, roll_r: i32) {
    free_cam::set_flight_keys(up, down, roll_l, roll_r);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_fov_changed() {
    free_cam::fov_changed();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_enabled_changed() {
    free_cam::enabled_changed();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_roll_changed() {
    free_cam::roll_changed();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_free_cam_stats(out: *mut FreeCamStats) {
    if !out.is_null() {
        unsafe { *out = free_cam::stats() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_free_cam_pose_roll(
    yaw: f32,
    pitch: f32,
    roll: f32,
    out_xyzw4: *mut f32,
) {
    if out_xyzw4.is_null() {
        return;
    }
    let q = pose_roll_quat(yaw, pitch, roll);
    unsafe {
        *out_xyzw4 = q[0];
        *out_xyzw4.add(1) = q[1];
        *out_xyzw4.add(2) = q[2];
        *out_xyzw4.add(3) = q[3];
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_free_cam_wrap(deg: f32) -> f32 {
    wrap_deg(deg)
}

// ---- MouseLook / AimAssist / TargetFire / ActionFeedback ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mouse_look_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    u8::from(unsafe { with_ffi_host_ctx(hooks, frames, mouse_look::init) }.unwrap_or(false))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_action_held() -> u8 {
    u8::from(mouse_look::action_held())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_crosshair_visible() -> u8 {
    u8::from(mouse_look::crosshair_visible())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_picks_hooked() -> u8 {
    u8::from(mouse_look::picks_hooked())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_toggle_code_in(m: i32) -> i32 {
    mouse_look::toggle_code_in(m)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_action_allowed_in(m: i32) -> u8 {
    u8::from(camera::mode_action_allowed(m))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_action_toggle_wants(toggle: i32, key: i32) -> u8 {
    u8::from(mouse_look::action_toggle_wants(toggle, key))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_set_toggle_code(code: i32) {
    mouse_look::set_toggle_code(code);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_set_cursor_keys(mode_idx: i32, a: i32, b: i32) {
    if mode_idx >= 0 {
        mouse_look::set_cursor_keys(mode_idx as usize, a, b);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_reset_cursor_keys() {
    mouse_look::reset_cursor_keys();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_action_changed() {
    mouse_look::action_changed();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_master_changed() {
    mouse_look::master_changed();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_sync_action() {
    mouse_look::sync_action();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mouse_look_centre(out_x: *mut i32, out_y: *mut i32) {
    let (x, y) = mouse_look::centre();
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mouse_look_walk_past(
    app: isize,
    x: f32,
    y: f32,
    z: f32,
    flags: i32,
    obj: u32,
    extra: i32,
) -> i32 {
    mouse_look::walk_past_action_camera(app, x, y, z, flags, obj, extra)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mouse_look_report(out: *mut MouseLookReportStats) {
    if !out.is_null() {
        unsafe { *out = mouse_look::report_stats() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_aim_assist_ready() -> u8 {
    u8::from(mouse_look::aim_assist_ready())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_aim_assist_target() -> u32 {
    mouse_look::aim_assist_target()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_aim_assist_point(out_x: *mut i32, out_y: *mut i32) -> u8 {
    let Some((x, y)) = mouse_look::aim_assist_point() else {
        return 0;
    };
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_aim_assist_cursor_id() -> i32 {
    mouse_look::cursor_id()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_aim_assist_resolve(self_ptr: isize) {
    mouse_look::aim_assist_resolve(self_ptr);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_aim_assist_takes_object(self_ptr: isize) -> u8 {
    u8::from(mouse_look::takes_an_object(self_ptr))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_target_fire_ready() -> u8 {
    u8::from(mouse_look::target_fire_ready())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_target_fire_in_flight() -> u8 {
    u8::from(mouse_look::target_fire_in_flight())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_target_fire_set_cover(cb: usize) {
    mouse_look::set_cover_cb(unsafe { opt_fn::<CoverPickCb>(cb) });
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_target_fire_exec(mode_ptr: isize, obj_ptr: isize) -> u8 {
    u8::from(mouse_look::target_fire(mode_ptr, obj_ptr))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_target_fire_override_pick(
    obj: *mut isize,
    point: isize,
    out_verdict: *mut i32,
) -> u8 {
    let mut v = 0i32;
    let ok = unsafe { mouse_look::override_pick(obj, point, &mut v) };
    if !out_verdict.is_null() {
        unsafe { *out_verdict = v };
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_action_feedback_sample(out: *mut ActionFeedbackSample) {
    if !out.is_null() {
        unsafe { *out = mouse_look::sample_feedback() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_test_mouse_look_win_msg(ev: isize) -> i32 {
    unsafe { mouse_look::on_win_message(ev) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_test_mouse_look_feed_cursor(ev: isize, gate_open: u8, mode: i32) -> u8 {
    u8::from(mouse_look::feed_cursor_event(ev, gate_open != 0, mode))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_test_mouse_look_cursor_freed(mode: i32) -> u8 {
    u8::from(mouse_look::cursor_freed(mode))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_test_mouse_look_walk(
    app_internal: isize,
    x: f32,
    y: f32,
    z: f32,
    flags: i32,
    obj: u32,
    extra: i32,
) -> i32 {
    unsafe { mouse_look::on_walk_player_to_point(app_internal, x, y, z, flags, obj, extra) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_test_mouse_look_swap_next_win(slot: *mut isize) -> *mut isize {
    mouse_look::test_swap_next_win(slot)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_test_mouse_look_swap_walk_orig(fn_ptr: usize) -> usize {
    mouse_look::test_swap_walk_orig(fn_ptr)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_test_mouse_look_set_state(
    action: u8,
    crosshair: u8,
    drag_state: u8,
    walks_refused: i32,
) {
    mouse_look::test_set_action_state(action != 0, crosshair != 0, drag_state, walks_refused);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_test_mouse_look_get_state(
    out_action: *mut u8,
    out_crosshair: *mut u8,
    out_drag: *mut u8,
    out_walks_refused: *mut i32,
) {
    let (a, c, d, w) = mouse_look::test_get_action_state();
    if !out_action.is_null() {
        unsafe { *out_action = u8::from(a) };
    }
    if !out_crosshair.is_null() {
        unsafe { *out_crosshair = u8::from(c) };
    }
    if !out_drag.is_null() {
        unsafe { *out_drag = d };
    }
    if !out_walks_refused.is_null() {
        unsafe { *out_walks_refused = w };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_test_target_fire_set_state(grading: u8, at: isize) {
    mouse_look::test_set_target_fire_state(grading != 0, at);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_test_target_fire_get_state(
    out_grading: *mut u8,
    out_at: *mut isize,
    out_cover: *mut usize,
) {
    let (g, at, c) = mouse_look::test_get_target_fire_state();
    if !out_grading.is_null() {
        unsafe { *out_grading = u8::from(g) };
    }
    if !out_at.is_null() {
        unsafe { *out_at = at };
    }
    if !out_cover.is_null() {
        unsafe { *out_cover = c };
    }
}

// ---- HeadTrackService ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_head_track_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    rig_cb: usize,
    db_meas_cb: usize,
    db_aim_cb: usize,
) -> u8 {
    unsafe {
        head_track::set_callbacks(
            opt_fn::<HeadRigLookupCb>(rig_cb),
            opt_fn::<DbAimCb>(db_meas_cb),
            opt_fn::<DbApplyAimCb>(db_aim_cb),
        );
    }
    u8::from(unsafe { with_ffi_host_ctx(hooks, frames, head_track::init) }.unwrap_or(false))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_head_track_stats(out: *mut HeadTrackStats) {
    if !out.is_null() {
        unsafe { *out = head_track::stats() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_head_track_yaw_of(xyzw4: *const f32) -> f32 {
    if xyzw4.is_null() {
        return 0.0;
    }
    unsafe { yaw_of_quat([*xyzw4, *xyzw4.add(1), *xyzw4.add(2), *xyzw4.add(3)]) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_head_track_y_axis(xyzw4: *const f32, out_xyz3: *mut f32) {
    if xyzw4.is_null() || out_xyz3.is_null() {
        return;
    }
    let y = unsafe { quat_y_axis([*xyzw4, *xyzw4.add(1), *xyzw4.add(2), *xyzw4.add(3)]) };
    unsafe {
        *out_xyz3 = y[0];
        *out_xyz3.add(1) = y[1];
        *out_xyz3.add(2) = y[2];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_head_track_rotation_arc(
    a3: *const f32,
    b3: *const f32,
    out_xyzw4: *mut f32,
) {
    if a3.is_null() || b3.is_null() || out_xyzw4.is_null() {
        return;
    }
    let q = unsafe { rotation_arc([*a3, *a3.add(1), *a3.add(2)], [*b3, *b3.add(1), *b3.add(2)]) };
    unsafe {
        *out_xyzw4 = q[0];
        *out_xyzw4.add(1) = q[1];
        *out_xyzw4.add(2) = q[2];
        *out_xyzw4.add(3) = q[3];
    }
}

// ---- TabTargetService ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tab_target_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    u8::from(unsafe { with_ffi_host_ctx(hooks, frames, tab_target::init) }.unwrap_or(false))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_active() -> u8 {
    u8::from(tab_target::active())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_lock() -> u32 {
    tab_target::lock()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_locked_on() -> u8 {
    u8::from(tab_target::locked_on())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_live_idle_remaining() -> f32 {
    tab_target::idle_remaining()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_clear_from_ui() {
    tab_target::clear_from_ui();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tab_target_resolve_target(
    app: isize,
    id: u32,
    out_kind: *mut u8,
) -> isize {
    let (obj, kind) = tab_target::resolve_target_ptr(app, id);
    if !out_kind.is_null() {
        unsafe { *out_kind = kind };
    }
    obj
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_dead(obj: isize) -> u8 {
    u8::from(obj != 0 && tab_target::dead_of(obj))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_on_activate(self_ptr: isize) -> u8 {
    u8::from(tab_target::on_activate(self_ptr))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_consume_select_hold() -> u8 {
    u8::from(tab_target::consume_select_hold())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_vanilla_default_action(self_ptr: isize, obj_ptr: isize) -> i32 {
    tab_target::vanilla_default_action(self_ptr, obj_ptr)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_set_keys(
    cycle: i32,
    ally: i32,
    attack: i32,
    clear: i32,
    lock: i32,
) {
    tab_target::set_keys(cycle, ally, attack, clear, lock);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_master_changed() {
    tab_target::master_changed();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_set_frame_dragging(dragging: u8) {
    tab_target::set_frame_dragging(dragging != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tab_target_stats(out: *mut TabTargetStats) {
    if !out.is_null() {
        unsafe { *out = tab_target::stats() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_test_tab_target_swap_default_action_orig(fn_ptr: usize) -> usize {
    tab_target::test_swap_default_action_orig(fn_ptr)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_test_tab_target_set_lock(id: u32) {
    tab_target::test_set_lock(id);
}

// ---- InteractService ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_interact_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    key_down_cb: usize,
    key_up_cb: usize,
    area_loaded_cb: usize,
    out: *mut InteractInitResult,
) -> u8 {
    unsafe {
        interact::set_callbacks(
            opt_fn::<KeyDownCb>(key_down_cb),
            opt_fn::<KeyUpCb>(key_up_cb),
            opt_fn::<AreaLoadedCb>(area_loaded_cb),
        );
    }
    let res = unsafe { with_ffi_host_ctx(hooks, frames, interact::init) }.unwrap_or_default();
    if !out.is_null() {
        unsafe { *out = res };
    }
    res.ready
}

// ---- HotkeyInputService ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_input_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    chat_enabled: u8,
) -> u8 {
    let ok = unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| hotkey_input::init(ctx, chat_enabled != 0))
    }
    .unwrap_or(false);
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hotkey_input_typing() -> u8 {
    u8::from(hotkey_input::typing())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hotkey_input_wants_key(key: i32) -> u8 {
    u8::from(hotkey_input::wants_key(key))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hotkey_input_emit(code: i32) -> u8 {
    u8::from(hotkey_input::emit(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miri_safe_null_guards_and_state_roundtrips() {
        unsafe {
            cxrs_camera_bridge_configure(core::ptr::null());
            assert_eq!(cxrs_pointer_capture_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            cxrs_pointer_capture_end_at(0, 0);
            cxrs_pointer_capture_stats(core::ptr::null_mut());
            let mut pc_stats = PointerCaptureStats::default();
            cxrs_pointer_capture_stats(&mut pc_stats);
            assert_eq!(cxrs_pointer_capture_delta(0, core::ptr::null_mut(), core::ptr::null_mut()), 0);

            assert_eq!(cxrs_camera_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            cxrs_camera_rendered(core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut());
            cxrs_camera_report(core::ptr::null_mut());
            cxrs_camera_take_period(0, core::ptr::null_mut());
            let mut flags = 0x10i32;
            let mut we_set = 0u8;
            cxrs_camera_settle_flag(&mut flags, 1, &mut we_set);
            assert_eq!((flags, we_set), (0x12, 1));
            cxrs_camera_settle_flag(&mut flags, 0, &mut we_set);
            assert_eq!((flags, we_set), (0x10, 0));

            let mut fc_tog = FreeCamToggleResult::default();
            cxrs_free_cam_toggle(&mut fc_tog);
            assert_eq!(fc_tog.outcome, 2);
            cxrs_free_cam_set_flight_keys(b' ' as i32, b'c' as i32, b'z' as i32, b'x' as i32);
            free_cam::reset_for_test();
            cxrs_free_cam_enabled_changed();
            assert_eq!(cxrs_free_cam_wrap(370.0), 10.0);

            let mut a = 0u8;
            let mut c = 0u8;
            let mut d = 0u8;
            let mut w = 0i32;
            cxrs_test_mouse_look_set_state(1, 1, 0, 5);
            cxrs_test_mouse_look_get_state(&mut a, &mut c, &mut d, &mut w);
            assert_eq!((a, c, d, w), (1, 1, 0, 5));
            assert_eq!(cxrs_test_mouse_look_walk(0, 1.0, 2.0, 0.0, 0, 77, 1), 0);
            cxrs_test_mouse_look_get_state(&mut a, &mut c, &mut d, &mut w);
            assert_eq!(w, 6);

            let mut verdict = 0i32;
            let mut obj = 0isize;
            cxrs_test_target_fire_set_state(1, 0);
            assert_eq!(cxrs_target_fire_override_pick(&mut obj, 0, &mut verdict), 0);
            cxrs_test_target_fire_set_state(0, 0);
            mouse_look::reset_for_test();

            cxrs_test_tab_target_set_lock(7);
            assert_eq!(cxrs_tab_target_lock(), 7);
            assert_eq!(cxrs_tab_target_vanilla_default_action(0, 0), 0);
            tab_target::reset_for_test();

            let mut ires = InteractInitResult::default();
            assert_eq!(cxrs_interact_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0, 0, &mut ires), 0);
            assert_eq!(cxrs_hotkey_input_init(core::ptr::null_mut(), core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_hotkey_input_emit(42), 0);
            camera_bridge::clear_for_test();
        }
    }
}
