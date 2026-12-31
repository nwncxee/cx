//! Shared managed UI and Alloy DB camera callbacks for the Slice 3 camera services.
//!
//! Keeps hot hooks allocation-free by caching cold managed callbacks once during init.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

pub type UiHitTestCb = unsafe extern "C" fn(x: i32, y: i32) -> u8;
pub type UiBoolCb = unsafe extern "C" fn() -> u8;
pub type VoidCb = unsafe extern "C" fn();
pub type DbCamFacadeCb = unsafe extern "C" fn(cam_ptr: isize, out_db: *mut u32) -> u8;
pub type DbCamReadCb = unsafe extern "C" fn(db: u32, out_pos3: *mut f32, out_fov: *mut f32);
pub type DbCamPlaceCb = unsafe extern "C" fn(db: u32, pos3: *const f32, rot_xyzw4: *const f32);
pub type DbCamSetFovCb = unsafe extern "C" fn(db: u32, fov: f32);
pub type FreeCamSpeedSyncCb = unsafe extern "C" fn(speed: f32);
/// The standing head height of a scene-database body, its scale included; 0 when it has none.
pub type DbStandingHeadCb = unsafe extern "C" fn(gob: isize, appearance: i32) -> f32;

static HIT_TEST_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ANY_KB_OWNER_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ANY_SUPPRESS_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ANY_BLOCKS_ACTION_CAM_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ANY_FREES_CURSOR_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CHAT_WANTS_KEY_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ALLOY_ON: AtomicBool = AtomicBool::new(false);
static CAMERA_CUT_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_FACADE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_READ_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_PLACE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_SET_FOV_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static FREE_SPEED_SYNC_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_STANDING_HEAD_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct CameraUiBridgeConfig {
    pub hit_test_cb: usize,
    pub any_kb_owner_cb: usize,
    pub any_suppress_cb: usize,
    pub any_blocks_action_cam_cb: usize,
    pub any_frees_cursor_cb: usize,
    pub chat_wants_key_cb: usize,
    pub camera_cut_cb: usize,
    pub db_facade_cb: usize,
    pub db_read_cb: usize,
    pub db_place_cb: usize,
    pub db_set_fov_cb: usize,
    pub free_speed_sync_cb: usize,
    pub db_standing_head_cb: usize,
    pub alloy_on: u8,
}

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || core::mem::size_of::<T>() != core::mem::size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

pub unsafe fn configure(cfg: &CameraUiBridgeConfig) {
    crate::services::store_opt_fn(&HIT_TEST_CB, unsafe { opt_fn::<UiHitTestCb>(cfg.hit_test_cb) });
    crate::services::store_opt_fn(&ANY_KB_OWNER_CB, unsafe { opt_fn::<UiBoolCb>(cfg.any_kb_owner_cb) });
    crate::services::store_opt_fn(&ANY_SUPPRESS_CB, unsafe { opt_fn::<UiBoolCb>(cfg.any_suppress_cb) });
    crate::services::store_opt_fn(
        &ANY_BLOCKS_ACTION_CAM_CB,
        unsafe { opt_fn::<UiBoolCb>(cfg.any_blocks_action_cam_cb) },
    );
    crate::services::store_opt_fn(&ANY_FREES_CURSOR_CB, unsafe { opt_fn::<UiBoolCb>(cfg.any_frees_cursor_cb) });
    crate::services::store_opt_fn(&CHAT_WANTS_KEY_CB, unsafe { opt_fn::<UiBoolCb>(cfg.chat_wants_key_cb) });
    crate::services::store_opt_fn(&CAMERA_CUT_CB, unsafe { opt_fn::<VoidCb>(cfg.camera_cut_cb) });
    crate::services::store_opt_fn(&DB_FACADE_CB, unsafe { opt_fn::<DbCamFacadeCb>(cfg.db_facade_cb) });
    crate::services::store_opt_fn(&DB_READ_CB, unsafe { opt_fn::<DbCamReadCb>(cfg.db_read_cb) });
    crate::services::store_opt_fn(&DB_PLACE_CB, unsafe { opt_fn::<DbCamPlaceCb>(cfg.db_place_cb) });
    crate::services::store_opt_fn(&DB_SET_FOV_CB, unsafe { opt_fn::<DbCamSetFovCb>(cfg.db_set_fov_cb) });
    crate::services::store_opt_fn(
        &FREE_SPEED_SYNC_CB,
        unsafe { opt_fn::<FreeCamSpeedSyncCb>(cfg.free_speed_sync_cb) },
    );
    crate::services::store_opt_fn(
        &DB_STANDING_HEAD_CB,
        unsafe { opt_fn::<DbStandingHeadCb>(cfg.db_standing_head_cb) },
    );
    ALLOY_ON.store(cfg.alloy_on != 0, Ordering::Release);
}

pub fn set_alloy_on(on: bool) {
    ALLOY_ON.store(on, Ordering::Release);
}

#[inline]
pub fn alloy_on() -> bool {
    ALLOY_ON.load(Ordering::Acquire)
}

#[inline]
pub fn ui_hit_test(x: i32, y: i32) -> bool {
    unsafe { crate::services::read_trampoline::<UiHitTestCb>(&HIT_TEST_CB) }.is_some_and(|f| unsafe { f(x, y) != 0 })
}

#[inline]
pub fn ui_any_keyboard_owner() -> bool {
    unsafe { crate::services::read_trampoline::<UiBoolCb>(&ANY_KB_OWNER_CB) }.is_some_and(|f| unsafe { f() != 0 })
}

#[inline]
pub fn ui_any_suppress_chords() -> bool {
    unsafe { crate::services::read_trampoline::<UiBoolCb>(&ANY_SUPPRESS_CB) }.is_some_and(|f| unsafe { f() != 0 })
}

#[inline]
pub fn keyboard_free() -> bool {
    !ui_any_keyboard_owner() && !ui_any_suppress_chords()
}

#[inline]
pub fn ui_any_blocks_action_camera() -> bool {
    if let Some(f) = unsafe { crate::services::read_trampoline::<UiBoolCb>(&ANY_BLOCKS_ACTION_CAM_CB) } {
        unsafe { f() != 0 }
    } else {
        ui_any_suppress_chords()
    }
}

/// Whether a CX window the player works in is open, so the action camera lets the pointer go.
#[inline]
pub fn ui_any_frees_cursor() -> bool {
    unsafe { crate::services::read_trampoline::<UiBoolCb>(&ANY_FREES_CURSOR_CB) }.is_some_and(|f| unsafe { f() != 0 })
}

#[inline]
pub fn action_camera_keyboard_free() -> bool {
    !ui_any_keyboard_owner() && !ui_any_blocks_action_camera()
}

#[inline]
pub fn chat_wants_key() -> bool {
    unsafe { crate::services::read_trampoline::<UiBoolCb>(&CHAT_WANTS_KEY_CB) }.is_some_and(|f| unsafe { f() != 0 })
}

#[inline]
pub fn notify_camera_cut() {
    if let Some(f) = unsafe { crate::services::read_trampoline::<VoidCb>(&CAMERA_CUT_CB) } {
        unsafe { f() };
    }
}

#[inline]
pub fn sync_free_cam_speed(speed: f32) {
    if let Some(f) = unsafe { crate::services::read_trampoline::<FreeCamSpeedSyncCb>(&FREE_SPEED_SYNC_CB) } {
        unsafe { f(speed) };
    }
}

#[inline]
pub fn db_standing_head(gob: isize, appearance: i32) -> f32 {
    unsafe { crate::services::read_trampoline::<DbStandingHeadCb>(&DB_STANDING_HEAD_CB) }
        .map_or(0.0, |f| unsafe { f(gob, appearance) })
}

#[inline]
pub fn db_cam_resolve(cam_ptr: isize) -> Option<u32> {
    let mut id = 0u32;
    let f = unsafe { crate::services::read_trampoline::<DbCamFacadeCb>(&DB_FACADE_CB) }?;
    if unsafe { f(cam_ptr, &mut id) != 0 } {
        Some(id)
    } else {
        None
    }
}

#[inline]
pub fn db_cam_read(db: u32) -> ([f32; 3], f32) {
    let mut pos = [0.0f32; 3];
    let mut fov = 0.0f32;
    if let Some(f) = unsafe { crate::services::read_trampoline::<DbCamReadCb>(&DB_READ_CB) } {
        unsafe { f(db, pos.as_mut_ptr(), &mut fov) };
    }
    (pos, fov)
}

#[inline]
pub fn db_cam_place(db: u32, pos: [f32; 3], rot_xyzw: [f32; 4]) {
    if let Some(f) = unsafe { crate::services::read_trampoline::<DbCamPlaceCb>(&DB_PLACE_CB) } {
        unsafe { f(db, pos.as_ptr(), rot_xyzw.as_ptr()) };
    }
}

#[inline]
pub fn db_cam_set_fov(db: u32, fov: f32) {
    if let Some(f) = unsafe { crate::services::read_trampoline::<DbCamSetFovCb>(&DB_SET_FOV_CB) } {
        unsafe { f(db, fov) };
    }
}

#[inline]
pub fn clear_for_test() {
    HIT_TEST_CB.store(core::ptr::null_mut(), Ordering::Release);
    ANY_KB_OWNER_CB.store(core::ptr::null_mut(), Ordering::Release);
    ANY_SUPPRESS_CB.store(core::ptr::null_mut(), Ordering::Release);
    ANY_BLOCKS_ACTION_CAM_CB.store(core::ptr::null_mut(), Ordering::Release);
    ANY_FREES_CURSOR_CB.store(core::ptr::null_mut(), Ordering::Release);
    CHAT_WANTS_KEY_CB.store(core::ptr::null_mut(), Ordering::Release);
    CAMERA_CUT_CB.store(core::ptr::null_mut(), Ordering::Release);
    DB_FACADE_CB.store(core::ptr::null_mut(), Ordering::Release);
    DB_READ_CB.store(core::ptr::null_mut(), Ordering::Release);
    DB_PLACE_CB.store(core::ptr::null_mut(), Ordering::Release);
    DB_SET_FOV_CB.store(core::ptr::null_mut(), Ordering::Release);
    FREE_SPEED_SYNC_CB.store(core::ptr::null_mut(), Ordering::Release);
    DB_STANDING_HEAD_CB.store(core::ptr::null_mut(), Ordering::Release);
    ALLOY_ON.store(false, Ordering::Release);
}
