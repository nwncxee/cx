//! C-ABI FFI bridge for `cx_host::services::ui::native_panels`.

use core::mem::size_of;

use cx_core::nui::window_place::PlaceRect;
use cx_core::ui::native_panels::project_box_to_base_screen;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::ui::native_panels::{self, CxRectsCb, SavePosCb};

use crate::host::services::with_ffi_host_ctx;

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_native_panels_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cx_rects_cb: usize,
    save_pos_cb: usize,
) -> u8 {
    let rects = unsafe { opt_fn::<CxRectsCb>(cx_rects_cb) };
    let save = unsafe { opt_fn::<SavePosCb>(save_pos_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| native_panels::init(ctx, rects, save)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_native_panels_set_runtime(in_module: u8, in_game: u8, alloy_active: u8) {
    native_panels::set_runtime_flags(in_module != 0, in_game != 0, alloy_active != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_native_panels_set_enabled(on: u8) {
    native_panels::set_enabled(on != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_native_panels_load_positions(ptr: *const u8, len: usize) {
    if ptr.is_null() || len == 0 {
        native_panels::load_saved_positions("");
        return;
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    if let Ok(s) = core::str::from_utf8(bytes) {
        native_panels::load_saved_positions(s);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_native_panels_reset_positions() {
    native_panels::reset_saved_positions();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_native_panels_placing() -> u8 {
    u8::from(native_panels::placing())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_native_panels_has_offsets() -> u8 {
    u8::from(native_panels::has_offsets())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_native_panels_rects(out: *mut PlaceRect, cap: usize) -> usize {
    unsafe { native_panels::window_rects(out, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_native_panels_apply_upscale(
    cam_facade: isize,
    scene_facade: isize,
    vp: *const f32,
    cam_vp: *const f32,
    orig_valid: u8,
    out10: *mut f32,
    out_applied_dx: *mut f32,
    out_applied_dy_gl: *mut f32,
) -> u8 {
    if !out_applied_dx.is_null() {
        unsafe { *out_applied_dx = 0.0 };
    }
    if !out_applied_dy_gl.is_null() {
        unsafe { *out_applied_dy_gl = 0.0 };
    }
    if vp.is_null() || cam_vp.is_null() || out10.is_null() {
        return orig_valid;
    }
    let vp_arr = unsafe { [*vp, *vp.add(1), *vp.add(2), *vp.add(3)] };
    let cv_arr = unsafe { [*cam_vp, *cam_vp.add(1), *cam_vp.add(2), *cam_vp.add(3)] };
    let mut out_arr = [0.0f32; 10];
    if orig_valid != 0 {
        for i in 0..10 {
            out_arr[i] = unsafe { *out10.add(i) };
        }
    }
    let (ok, dx, dy_gl) = native_panels::apply_upscale_for_alloy(
        cam_facade,
        scene_facade,
        vp_arr,
        cv_arr,
        orig_valid != 0,
        &mut out_arr,
    );
    if !out_applied_dx.is_null() {
        unsafe { *out_applied_dx = dx };
    }
    if !out_applied_dy_gl.is_null() {
        unsafe { *out_applied_dy_gl = dy_gl };
    }
    if ok {
        for i in 0..10 {
            unsafe { *out10.add(i) = out_arr[i] };
        }
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_native_panels_scene_bounds_begin() {
    native_panels::scene_bounds_begin();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_native_panels_scene_bounds_add(
    scene_ptr: isize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    native_panels::scene_bounds_add(scene_ptr, x, y, w, h);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_native_panels_scene_bounds_commit() {
    native_panels::scene_bounds_commit();
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_native_panels_project_box(
    mvp16: *const f32,
    lo3: *const f32,
    hi3: *const f32,
    vx: f32,
    vy: f32,
    vw: f32,
    vh: f32,
    applied_dx: f32,
    applied_dy_gl: f32,
    base_vx: f32,
    base_vy: f32,
    base_vw: f32,
    base_vh: f32,
    screen_w: f32,
    screen_h: f32,
    out_rect: *mut PlaceRect,
) -> u8 {
    if mvp16.is_null() || lo3.is_null() || hi3.is_null() || out_rect.is_null() {
        return 0;
    }
    let mut m = [0.0f32; 16];
    for i in 0..16 {
        m[i] = unsafe { *mvp16.add(i) };
    }
    let lo = unsafe { [*lo3, *lo3.add(1), *lo3.add(2)] };
    let hi = unsafe { [*hi3, *hi3.add(1), *hi3.add(2)] };
    match project_box_to_base_screen(
        &m,
        lo,
        hi,
        vx,
        vy,
        vw,
        vh,
        applied_dx,
        applied_dy_gl,
        [base_vx, base_vy, base_vw, base_vh],
        screen_w,
        screen_h,
    ) {
        Some(r) => {
            unsafe { *out_rect = r };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_native_panels_debug_count() -> usize {
    native_panels::debug_live_count()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_native_panels_debug_entry(
    index: usize,
    key_out: *mut u8,
    key_cap: usize,
    rect_out: *mut PlaceRect,
) -> usize {
    if key_out.is_null() || key_cap == 0 || rect_out.is_null() {
        return 0;
    }
    let key_buf = unsafe { core::slice::from_raw_parts_mut(key_out, key_cap) };
    let mut r = PlaceRect::default();
    let n = native_panels::debug_live_panel(index, key_buf, &mut r);
    unsafe { *rect_out = r };
    n
}
