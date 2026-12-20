//! C ABI over `cx_core::ui::window_frame`: the window frame's grab, resize zones and geometry, snap and open fade for `CX.Ui.WindowFrame`,
//! `CX.Ui.WindowSnap` and `CX.Ui.WindowOpenFade`. A null or misaligned pointer leaves everything as it was
//! and answers 0 (or the no-op value named on the export).

use core::mem::size_of;

use cx_core::nui::window_place::PlaceRect;
use cx_core::ui::window_frame::{
    FrameGrab, FrameZones, RELEASE_NONE, STEP_IDLE, SnapSettings, anchor_of, clamp_span, drag_passed,
    ease_out_cubic, grid_line, open_fade, place_from_anchor, resize_axis, size_bounds, snap_far, snap_move,
    snap_rect, snap_resize_to_rects, snap_to_rects, square_fit, square_target, sync_snap_settings, zone_edges,
};

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn ptr_mut_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

/// `len` rects at `ptr`; none when `len` is 0, `None` when the span is unusable.
#[inline]
unsafe fn rect_slice<'a>(ptr: *const PlaceRect, len: i32) -> Option<&'a [PlaceRect]> {
    if len < 0 {
        return None;
    }
    if len == 0 {
        return Some(&[]);
    }
    let n = len as usize;
    if !ptr_ok(ptr) || n > (isize::MAX as usize) / size_of::<PlaceRect>() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, n) })
}

/// [`FrameGrab::press`]: 1 when a grab was taken.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_grab_press(
    g: *mut FrameGrab,
    edges: u8,
    locked: u8,
    pending: u8,
) -> u8 {
    if !ptr_mut_ok(g) {
        return 0;
    }
    unsafe { &mut *g }.press(edges, locked != 0, pending != 0) as u8
}

/// [`FrameGrab::motion`]: a `STEP_*` value, `STEP_IDLE` for a bad pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_grab_motion(
    g: *mut FrameGrab,
    passed: u8,
    locked: u8,
    cancel_on_lock: u8,
) -> u8 {
    if !ptr_mut_ok(g) {
        return STEP_IDLE;
    }
    unsafe { &mut *g }.motion(passed != 0, locked != 0, cancel_on_lock != 0)
}

/// [`FrameGrab::release`]: a `RELEASE_*` value, `RELEASE_NONE` for a bad pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_grab_release(g: *mut FrameGrab) -> u8 {
    if !ptr_mut_ok(g) {
        return RELEASE_NONE;
    }
    unsafe { &mut *g }.release()
}

/// [`FrameGrab::cancel`]: 1 when there was a grab to drop.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_grab_cancel(g: *mut FrameGrab) -> u8 {
    if !ptr_mut_ok(g) {
        return 0;
    }
    unsafe { &mut *g }.cancel() as u8
}

/// [`sync_snap_settings`]: 1 when `s` was written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_sync_snap(
    s: *mut SnapSettings,
    grid_on: u8,
    grid_px: i32,
    edge_on: u8,
    vp_w: i32,
    vp_h: i32,
) -> u8 {
    if !ptr_mut_ok(s) {
        return 0;
    }
    sync_snap_settings(unsafe { &mut *s }, grid_on != 0, grid_px, edge_on != 0, vp_w, vp_h);
    1
}

/// [`snap_rect`] on `*x`, `*y` in place: 1 when they were written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_snap_rect(
    s: *const SnapSettings,
    x: *mut f32,
    y: *mut f32,
    w: f32,
    h: f32,
) -> u8 {
    if !ptr_ok(s) || !ptr_mut_ok(x) || !ptr_mut_ok(y) {
        return 0;
    }
    let (nx, ny) = snap_rect(unsafe { &*s }, unsafe { *x }, unsafe { *y }, w, h);
    unsafe {
        *x = nx;
        *y = ny;
    }
    1
}

/// [`snap_to_rects`] on `*x`, `*y` in place against `n` rects: 1 when they were written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_snap_to_rects(
    x: *mut f32,
    y: *mut f32,
    w: f32,
    h: f32,
    rects: *const PlaceRect,
    n: i32,
) -> u8 {
    if !ptr_mut_ok(x) || !ptr_mut_ok(y) {
        return 0;
    }
    let Some(others) = (unsafe { rect_slice(rects, n) }) else {
        return 0;
    };
    let (nx, ny) = snap_to_rects(unsafe { *x }, unsafe { *y }, w, h, others);
    unsafe {
        *x = nx;
        *y = ny;
    }
    1
}

/// [`snap_resize_to_rects`] on `*x`, `*y`, `*w`, `*h` in place against `n` rects: 1 when they were written.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_frame_snap_resize_to_rects(
    edges: u8,
    x: *mut f32,
    y: *mut f32,
    w: *mut f32,
    h: *mut f32,
    min_w: f32,
    max_w: f32,
    min_h: f32,
    max_h: f32,
    rects: *const PlaceRect,
    n: i32,
) -> u8 {
    if !ptr_mut_ok(x) || !ptr_mut_ok(y) || !ptr_mut_ok(w) || !ptr_mut_ok(h) {
        return 0;
    }
    let Some(others) = (unsafe { rect_slice(rects, n) }) else {
        return 0;
    };
    let (nx, ny, nw, nh) = snap_resize_to_rects(
        edges,
        unsafe { *x },
        unsafe { *y },
        unsafe { *w },
        unsafe { *h },
        min_w,
        max_w,
        min_h,
        max_h,
        others,
    );
    unsafe {
        *x = nx;
        *y = ny;
        *w = nw;
        *h = nh;
    }
    1
}

/// [`snap_move`] on `*x`, `*y` in place against `n` rects: 1 when they were written.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_frame_snap_move(
    s: *const SnapSettings,
    x: *mut f32,
    y: *mut f32,
    w: f32,
    h: f32,
    rects: *const PlaceRect,
    n: i32,
) -> u8 {
    if !ptr_ok(s) || !ptr_mut_ok(x) || !ptr_mut_ok(y) {
        return 0;
    }
    let Some(others) = (unsafe { rect_slice(rects, n) }) else {
        return 0;
    };
    let (nx, ny) = snap_move(unsafe { &*s }, unsafe { *x }, unsafe { *y }, w, h, others);
    unsafe {
        *x = nx;
        *y = ny;
    }
    1
}

/// [`snap_far`]; a bad `s` snaps nothing (the length is only floored).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_snap_far(
    s: *const SnapSettings,
    axis: u8,
    origin: f32,
    start_len: f32,
    delta: f32,
    min_len: f32,
) -> f32 {
    let off = SnapSettings::off();
    let s = if ptr_ok(s) { unsafe { &*s } } else { &off };
    snap_far(s, axis, origin, start_len, delta, min_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_frame_grid_line(v: f32, centre: f32, px: f32) -> f32 {
    grid_line(v, centre, px)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_frame_drag_passed(dx: f32, dy: f32, threshold: f32, inclusive: u8) -> u8 {
    drag_passed(dx, dy, threshold, inclusive != 0) as u8
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_frame_ease_out_cubic(t: f32) -> f32 {
    ease_out_cubic(t)
}

/// [`open_fade`]: writes the alpha to `*alpha` and answers 1 while the fade runs; a bad `alpha`
/// answers 0 and writes nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_open_fade(elapsed: f64, dur: f32, alpha: *mut f32) -> u8 {
    if !ptr_mut_ok(alpha) {
        return 0;
    }
    let (a, running) = open_fade(elapsed, dur);
    unsafe { *alpha = a };
    running as u8
}

/// [`zone_edges`]: the resize edges under the pointer, 0 for a bad pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_zone_edges(z: *const FrameZones, px: f32, py: f32) -> u8 {
    if !ptr_ok(z) {
        return 0;
    }
    zone_edges(unsafe { &*z }, px, py)
}

/// [`size_bounds`] on `*min`, `*max` in place: 1 when they were written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_frame_size_bounds(min: *mut f32, max: *mut f32, min_bounded_by_max: u8) -> u8 {
    if !ptr_mut_ok(min) || !ptr_mut_ok(max) {
        return 0;
    }
    let (lo, hi) = size_bounds(unsafe { *min }, unsafe { *max }, min_bounded_by_max != 0);
    unsafe {
        *min = lo;
        *max = hi;
    }
    1
}

/// [`resize_axis`]: writes the position and length, 1 when written; a bad `s` snaps nothing.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_frame_resize_axis(
    s: *const SnapSettings,
    axis: u8,
    mode: u8,
    far: u8,
    origin: f32,
    start_len: f32,
    delta: f32,
    min_len: f32,
    max_len: f32,
    pos: *mut f32,
    len: *mut f32,
) -> u8 {
    if !ptr_mut_ok(pos) || !ptr_mut_ok(len) {
        return 0;
    }
    let off = SnapSettings::off();
    let s = if ptr_ok(s) { unsafe { &*s } } else { &off };
    let (p, l) = resize_axis(s, axis, mode, far != 0, origin, start_len, delta, min_len, max_len);
    unsafe {
        *pos = p;
        *len = l;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_frame_clamp_span(pos: f32, size: f32, lo: f32, hi: f32, start: f32, len: f32) -> f32 {
    clamp_span(pos, size, lo, hi, start, len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_frame_anchor_of(pos: f32, len: f32, lo: f32, hi: f32, near_grip: u8) -> f32 {
    anchor_of(pos, len, lo, hi, near_grip != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_frame_place_from_anchor(anchor: f32, len: f32, lo: f32, hi: f32, near_grip: u8) -> f32 {
    place_from_anchor(anchor, len, lo, hi, near_grip != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_frame_square_target(
    start: f32,
    dx: f32,
    dy: f32,
    grip_left: u8,
    grip_top: u8,
    min: f32,
    max: f32,
) -> f32 {
    square_target(start, dx, dy, grip_left != 0, grip_top != 0, min, max)
}

/// [`square_fit`]; a bad `s` fits without the edge magnet.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_frame_square_fit(
    s: *const SnapSettings,
    next: f32,
    ax: f32,
    ay: f32,
    grip_left: u8,
    grip_top: u8,
    pad_w: f32,
    pad_h: f32,
    extra_h: f32,
    min: f32,
    max: f32,
    vw: f32,
    vh: f32,
) -> f32 {
    let off = SnapSettings::off();
    let s = if ptr_ok(s) { unsafe { &*s } } else { &off };
    square_fit(s, next, ax, ay, grip_left != 0, grip_top != 0, pad_w, pad_h, extra_h, min, max, vw, vh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::ui::window_frame::{EDGE_MAGNET, GRAB_MOVE, RELEASE_MOVED, STEP_APPLY};

    #[test]
    fn null_pointers_change_nothing() {
        unsafe {
            assert_eq!(cxrs_ui_frame_grab_press(core::ptr::null_mut(), 0, 0, 0), 0);
            assert_eq!(cxrs_ui_frame_grab_motion(core::ptr::null_mut(), 1, 0, 0), STEP_IDLE);
            assert_eq!(cxrs_ui_frame_grab_release(core::ptr::null_mut()), RELEASE_NONE);
            assert_eq!(cxrs_ui_frame_grab_cancel(core::ptr::null_mut()), 0);
            assert_eq!(cxrs_ui_frame_sync_snap(core::ptr::null_mut(), 1, 16, 1, 1920, 1080), 0);
            let mut x = 5.0f32;
            let mut y = 6.0f32;
            assert_eq!(cxrs_ui_frame_snap_rect(core::ptr::null(), &mut x, &mut y, 1.0, 1.0), 0);
            assert_eq!(
                cxrs_ui_frame_snap_to_rects(&mut x, &mut y, 1.0, 1.0, core::ptr::null(), 3),
                0
            );
            assert_eq!(
                cxrs_ui_frame_snap_to_rects(&mut x, &mut y, 1.0, 1.0, core::ptr::null(), -1),
                0
            );
            assert_eq!((x, y), (5.0, 6.0));
            assert_eq!(cxrs_ui_frame_snap_far(core::ptr::null(), 0, 0.0, 10.0, 5.0, 20.0), 20.0);
            assert_eq!(cxrs_ui_frame_open_fade(0.0, 0.12, core::ptr::null_mut()), 0);
        }
    }

    #[test]
    fn grab_and_snap_round_trip() {
        unsafe {
            let mut g = FrameGrab::new();
            assert_eq!(cxrs_ui_frame_grab_press(&mut g, 0, 0, 0), 1);
            assert_eq!(g.kind, GRAB_MOVE);
            assert_eq!(cxrs_ui_frame_grab_motion(&mut g, 1, 0, 0), STEP_APPLY);
            assert_eq!(cxrs_ui_frame_grab_release(&mut g), RELEASE_MOVED);

            let mut s = SnapSettings::off();
            assert_eq!(cxrs_ui_frame_sync_snap(&mut s, 0, 0, 1, 1920, 1080), 1);
            assert_eq!(s.edge_thresh, EDGE_MAGNET);
            let rects = [PlaceRect { x: 0.0, y: 90.0, w: 200.0, h: 80.0 }];
            let (mut x, mut y) = (205.0f32, 100.0f32);
            assert_eq!(cxrs_ui_frame_snap_move(&s, &mut x, &mut y, 100.0, 50.0, rects.as_ptr(), 1), 1);
            assert_eq!((x, y), (200.0, 90.0));
            // Zero rects needs no pointer.
            let (mut x, mut y) = (5.0f32, 100.0f32);
            assert_eq!(cxrs_ui_frame_snap_move(&s, &mut x, &mut y, 10.0, 10.0, core::ptr::null(), 0), 1);
            assert_eq!((x, y), (0.0, 100.0));

            let mut a = -1.0f32;
            assert_eq!(cxrs_ui_frame_open_fade(0.06, 0.12, &mut a), 1);
            assert!(a > 0.0 && a < 1.0);
            assert_eq!(cxrs_ui_frame_open_fade(1.0, 0.12, &mut a), 0);
            assert_eq!(a, 1.0);
        }
    }

    #[test]
    fn zones_resize_and_square_round_trip() {
        use cx_core::ui::window_frame::{EDGE_BOTTOM, EDGE_RIGHT, GRIP_BOTTOM_RIGHT, RESIZE_FREE, RESIZE_GRID};
        unsafe {
            assert_eq!(cxrs_ui_frame_zone_edges(core::ptr::null(), 0.0, 0.0), 0);
            let z = FrameZones {
                x: 100.0,
                y: 100.0,
                w: 300.0,
                h: 200.0,
                grip: 12.0,
                edge: 8.0,
                allowed: EDGE_RIGHT | EDGE_BOTTOM,
                grips: GRIP_BOTTOM_RIGHT,
                inclusive: 0,
                bounded: 0,
            };
            assert_eq!(cxrs_ui_frame_zone_edges(&z, 395.0, 150.0), EDGE_RIGHT);

            let (mut lo, mut hi) = (150.0f32, 100.0f32);
            assert_eq!(cxrs_ui_frame_size_bounds(&mut lo, &mut hi, 1), 1);
            assert_eq!((lo, hi), (100.0, 100.0));
            assert_eq!(cxrs_ui_frame_size_bounds(core::ptr::null_mut(), &mut hi, 1), 0);

            let (mut pos, mut len) = (0.0f32, 0.0f32);
            let s = SnapSettings { grid_px: 16.0, centre_x: 960.0, centre_y: 540.0, ..SnapSettings::off() };
            assert_eq!(
                cxrs_ui_frame_resize_axis(&s, 0, RESIZE_GRID, 0, 100.0, 400.0, 37.0, 300.0, f32::INFINITY, &mut pos, &mut len),
                1
            );
            assert_eq!((pos, len), (144.0, 356.0));
            // No settings: no grid, the floor only.
            assert_eq!(
                cxrs_ui_frame_resize_axis(core::ptr::null(), 0, RESIZE_GRID, 1, 100.0, 400.0, 23.5, 300.0, f32::INFINITY, &mut pos, &mut len),
                1
            );
            assert_eq!((pos, len), (100.0, 423.5));
            assert_eq!(
                cxrs_ui_frame_resize_axis(&s, 0, RESIZE_FREE, 1, 0.0, 1.0, 1.0, 0.0, 9.0, core::ptr::null_mut(), &mut len),
                0
            );

            assert_eq!(cxrs_ui_frame_clamp_span(1850.0, 200.0, 4.0, 4.0, 0.0, 1920.0), 1716.0);
            assert_eq!(cxrs_ui_frame_anchor_of(1700.0, 200.0, 4.0, 4.0, 1), 1904.0);
            assert_eq!(cxrs_ui_frame_place_from_anchor(1904.0, 250.0, 4.0, 4.0, 1), 1650.0);
            assert_eq!(cxrs_ui_frame_square_target(200.0, -50.0, 10.0, 1, 0, 100.0, 400.0), 250.0);
            assert_eq!(
                cxrs_ui_frame_square_fit(core::ptr::null(), 1950.0, 96.0, 36.0, 0, 0, 8.0, 8.0, 20.0, 100.0, 2000.0, 2000.0, 2000.0),
                1896.0
            );

            // Resize neighbour snap round-trip + invalid pointer / negative length guards.
            let lower = [PlaceRect { x: 0.0, y: 780.0, w: 520.0, h: 300.0 }];
            let (mut rx, mut ry, mut rw, mut rh) = (0.0f32, 400.0f32, 514.0f32, 375.0f32);
            assert_eq!(
                cxrs_ui_frame_snap_resize_to_rects(
                    EDGE_RIGHT | EDGE_BOTTOM,
                    &mut rx,
                    &mut ry,
                    &mut rw,
                    &mut rh,
                    200.0,
                    f32::INFINITY,
                    120.0,
                    f32::INFINITY,
                    lower.as_ptr(),
                    1,
                ),
                1
            );
            assert_eq!((rx, ry, rw, rh), (0.0, 400.0, 520.0, 380.0));
            assert_eq!(
                cxrs_ui_frame_snap_resize_to_rects(
                    EDGE_RIGHT,
                    core::ptr::null_mut(),
                    &mut ry,
                    &mut rw,
                    &mut rh,
                    0.0,
                    f32::INFINITY,
                    0.0,
                    f32::INFINITY,
                    lower.as_ptr(),
                    1,
                ),
                0
            );
            assert_eq!(
                cxrs_ui_frame_snap_resize_to_rects(
                    EDGE_RIGHT,
                    &mut rx,
                    &mut ry,
                    &mut rw,
                    &mut rh,
                    0.0,
                    f32::INFINITY,
                    0.0,
                    f32::INFINITY,
                    core::ptr::null(),
                    -1,
                ),
                0
            );
            #[repr(align(4))]
            struct Buf([u8; 8]);
            let mut unaligned = Buf([0; 8]);
            let bad = unaligned.0.as_mut_ptr().add(1) as *mut f32;
            assert_eq!(
                cxrs_ui_frame_snap_resize_to_rects(
                    EDGE_RIGHT,
                    bad,
                    &mut ry,
                    &mut rw,
                    &mut rh,
                    0.0,
                    f32::INFINITY,
                    0.0,
                    f32::INFINITY,
                    lower.as_ptr(),
                    1,
                ),
                0
            );
        }
    }
}
