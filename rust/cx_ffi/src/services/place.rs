//! Placing a model on the ground (`cx_core::services::place`): one handle for each `place.open`, held by
//! `managed/Services/Place/PlaceService.cs`.

use alloc::boxed::Box;
use alloc::string::String;

use cx_core::nui::overlay::TextBuf;
use cx_core::services::place::{Model, Placement};

use crate::host::services::slice_or_empty;

/// What the frame needs of a placement: `CX.Framework.RustPlaceView`.
#[repr(C)]
pub struct PlaceView {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Degrees, counter-clockwise seen from above.
    pub yaw: f32,
    pub scale: f32,
    /// 0 until the ghost has a place.
    pub placed: u32,
    pub in_range: u32,
}

/// Reads the value of `place.open`. Null when it is refused, with the reason in `reason` and its length in
/// `reason_len`; else a handle to free with [`cxrs_place_free`].
///
/// # Safety
/// `val` covers its length, `reason` is writable for `cap` bytes and `reason_len` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_place_open(
    val: *const u8,
    len: usize,
    reason: *mut u8,
    cap: usize,
    reason_len: *mut usize,
) -> *mut Placement {
    let read = match core::str::from_utf8(unsafe { slice_or_empty(val, len) }) {
        Ok(v) => Placement::parse(v),
        Err(_) => Err(String::from("not valid UTF-8")),
    };
    let why = match read {
        Ok(p) => return Box::into_raw(Box::new(p)),
        Err(why) => why,
    };
    let mut n = why.len().min(cap);
    while !why.is_char_boundary(n) {
        n -= 1;
    }
    if !reason.is_null() && !reason_len.is_null() {
        unsafe {
            core::ptr::copy_nonoverlapping(why.as_ptr(), reason, n);
            *reason_len = n;
        }
    }
    core::ptr::null_mut()
}

/// # Safety
/// `h` is null or a handle from [`cxrs_place_open`], freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_place_free(h: *mut Placement) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

/// The `placeables.2da` row the ghost is, or -1 when the server named a model, copied to `dst` with its length in `len`.
///
/// # Safety
/// `h` is null or a live handle; `dst` is writable for `cap` bytes and `len` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_place_model(h: *const Placement, dst: *mut u8, cap: usize, len: *mut usize) -> i32 {
    match unsafe { h.as_ref() }.map(|p| &p.model) {
        Some(Model::Appearance(row)) => i32::from(*row),
        Some(Model::Resref(name)) if !dst.is_null() && !len.is_null() && name.len() <= cap => {
            unsafe {
                core::ptr::copy_nonoverlapping(name.as_ptr(), dst, name.len());
                *len = name.len();
            }
            -1
        }
        _ => -1,
    }
}

/// Does the ghost follow the pointer, now at this pixel (`Placement::follows`)?
///
/// # Safety
/// `h` is null or a live handle no other call holds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_place_follows(h: *mut Placement, x: i32, y: i32) -> u8 {
    unsafe { h.as_mut() }.map_or(0, |p| u8::from(p.follows(x, y)))
}

/// The ground under the pointer.
///
/// # Safety
/// `h` is null or a live handle no other call holds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_place_ground(h: *mut Placement, x: f32, y: f32, z: f32) {
    if let Some(p) = unsafe { h.as_mut() } {
        p.move_to([x, y, z]);
    }
}

/// Where the player stands.
///
/// # Safety
/// `h` is null or a live handle no other call holds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_place_player(h: *mut Placement, x: f32, y: f32, z: f32) {
    if let Some(p) = unsafe { h.as_mut() } {
        p.player_at([x, y, z]);
    }
}

/// The wheel: turns, or lifts when `lift` is not 0.
///
/// # Safety
/// `h` is null or a live handle no other call holds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_place_wheel(h: *mut Placement, notches: i32, lift: u8) {
    match unsafe { h.as_mut() } {
        Some(p) if lift != 0 => p.raise(notches),
        Some(p) => p.turn(notches),
        None => {}
    }
}

/// Where the ghost stands now.
///
/// # Safety
/// `h` is null or a live handle; `out` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_place_view(h: *const Placement, out: *mut PlaceView) {
    let (Some(p), Some(out)) = (unsafe { h.as_ref() }, unsafe { out.as_mut() }) else {
        return;
    };
    let pose = p.pose();
    let ([x, y, z], yaw) = pose.map_or(([0.0; 3], 0.0), |s| (s.at, s.yaw));
    *out = PlaceView {
        x: x as f32,
        y: y as f32,
        z: z as f32,
        yaw: yaw as f32,
        scale: p.scale,
        placed: u32::from(pose.is_some()),
        in_range: u32::from(p.in_range()),
    };
}

/// A left click (`Placement::click`): the length of `<x>;<y>;<z>;<yaw>` written to `dst`, 0 when the click does nothing.
///
/// # Safety
/// `h` is null or a live handle; `dst` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_place_click(h: *const Placement, dst: *mut u8, cap: usize) -> usize {
    let mut line = TextBuf::new();
    let Some(p) = (unsafe { h.as_ref() }) else {
        return 0;
    };
    if dst.is_null() || !p.click(&mut line) || line.len > cap {
        return 0;
    }
    unsafe { core::ptr::copy_nonoverlapping(line.bytes.as_ptr(), dst, line.len) };
    line.len
}
