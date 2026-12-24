//! C ABI of the textures that move (`cx_core::graphics::tex_motion`), C# side `managed/Alloy/Db/TexMotion.cs`.
//!
//! # Safety, for every call here
//! A sheet or a ripple is one [`cxrs_sheet_new`] or [`cxrs_ripple_new`] made and nobody let go of since, and one thread at a
//! time works on it. What a call answers is good until the next call on the same one.

use cx_core::graphics::tex_motion::{Held, NoMemory, Ripple, RippleView, RippleWords, Sheet, Texels, Trig, alive};

use crate::bytes_from_raw;

unsafe extern "C" {
    safe fn sinf(x: f32) -> f32;
    safe fn cosf(x: f32) -> f32;
}

/// The C library's, which Miri has not got.
const TRIG: Trig = if cfg!(miri) {
    Trig { sin: cx_core::math::scalar::sin_f32, cos: cx_core::math::scalar::cos_f32 }
} else {
    Trig { sin: |x| sinf(x), cos: |x| cosf(x) }
};

/// An answer for C#: the address, null for nothing, and whether the memory for it was there.
fn hand<T>(made: Result<Option<T>, NoMemory>, out: &mut *mut T) -> i32 {
    let held = made.and_then(|m| m.map(Held::new).transpose());
    *out = held.as_ref().ok().and_then(Option::as_ref).map_or(core::ptr::null_mut(), Held::at);
    let fine = i32::from(held.is_ok());
    core::mem::forget(held);
    fine
}

/// The sheet of a grid: `px` the whole picture `full_w` texels wide, `w` by `h` one cell. 0 when there is no memory.
///
/// # Safety
/// The module's; `px` has `len` bytes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_sheet_new(
    px: *const u8, len: usize, w: i32, h: i32, channels: i32, full_w: i32, num_x: i32, mip: i32, out: *mut *mut Sheet,
) -> i32 {
    // SAFETY: the caller's.
    let (px, out) = unsafe { (bytes_from_raw(px, len), &mut *out) };
    hand(Sheet::new(Texels { px, w, h, channels }, full_w, num_x, mip != 0).map(Some), out)
}

/// # Safety
/// The module's; null is nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sheet_free(sheet: *mut Sheet) {
    // SAFETY: the caller's.
    drop(unsafe { Held::from_raw(sheet) });
}

/// Bytes the sheet keeps.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sheet_bytes(sheet: *const Sheet) -> i64 {
    // SAFETY: the caller's.
    unsafe { (*sheet).bytes() as i64 }
}

/// Bytes the ripple keeps.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ripple_bytes(ripple: *const Ripple) -> i64 {
    // SAFETY: the caller's.
    unsafe { (*ripple).bytes() as i64 }
}

/// The whole picture, `len` bytes of it.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sheet_pixels(sheet: *const Sheet, len: *mut i32) -> *const u8 {
    // SAFETY: the caller's.
    unsafe {
        let px = (*sheet).pixels();
        len.write(px.len() as i32);
        px.as_ptr()
    }
}

/// Cell `frame` as the device takes it, `len` bytes, and whether its chain is to be made again.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sheet_cell(sheet: *mut Sheet, frame: i32, len: *mut i32, mip: *mut i32) -> *const u8 {
    // SAFETY: the caller's.
    unsafe {
        let sheet = &mut *sheet;
        mip.write(i32::from(sheet.mip));
        let cell = sheet.cell(frame);
        len.write(cell.len() as i32);
        cell.as_ptr()
    }
}

/// The ripple of slot `slot`'s picture. Null with a 1 for a picture that cannot ripple, 0 when there is no memory.
///
/// # Safety
/// The module's; `px` has `len` bytes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ripple_new(
    px: *const u8, len: usize, w: i32, h: i32, channels: i32, words: *const RippleWords, slot: i32, mip: i32,
    out: *mut *mut Ripple,
) -> i32 {
    // SAFETY: the caller's.
    let (px, words, out) = unsafe { (bytes_from_raw(px, len), &*words, &mut *out) };
    hand(Ripple::new(Texels { px, w, h, channels }, words, slot, mip != 0, TRIG), out)
}

/// # Safety
/// The module's; null is nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ripple_free(ripple: *mut Ripple) {
    // SAFETY: the caller's.
    drop(unsafe { Held::from_raw(ripple) });
}

/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ripple_wave(ripple: *mut Ripple) {
    // SAFETY: the caller's.
    unsafe { (*ripple).wave() };
}

/// The level the ripple shows now, as [`cxrs_sheet_cell`] answers a cell.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ripple_warp(ripple: *mut Ripple, len: *mut i32, mip: *mut i32) -> *const u8 {
    // SAFETY: the caller's.
    unsafe {
        let ripple = &mut *ripple;
        mip.write(i32::from(ripple.mip));
        let out = ripple.warp();
        len.write(out.len() as i32);
        out.as_ptr()
    }
}

/// For a check: where everything in it is.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ripple_view(ripple: *const Ripple, out: *mut RippleView) {
    // SAFETY: the caller's.
    unsafe { out.write((*ripple).view()) };
}

/// For a check: sets the clock.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ripple_pose(ripple: *mut Ripple, sub: i32, phase: f32) {
    // SAFETY: the caller's.
    unsafe { (*ripple).pose(sub, phase) };
}

/// How many sheets and ripples there are.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_motion_alive() -> i32 {
    alive()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_and_a_ripple_go_through_the_c_calls() {
        let px = [9u8; 64];
        let words = RippleWords { grid_w: 2, grid_h: 2, angle: 1, amplitude: 5.0, speed: 1.0 };
        // SAFETY: one thread, and every address is one just made.
        unsafe {
            let (mut len, mut mip) = (0, 0);
            let mut sheet = core::ptr::null_mut();
            assert_eq!(cxrs_sheet_new(px.as_ptr(), 64, 2, 2, 4, 4, 2, 1, &mut sheet), 1);
            let cell = cxrs_sheet_cell(sheet, 3, &mut len, &mut mip);
            assert_eq!((core::slice::from_raw_parts(cell, len as usize), mip), (&[9u8; 16][..], 1));
            cxrs_sheet_pixels(sheet, &mut len);
            assert_eq!(len, 64);
            cxrs_sheet_free(sheet);
            let mut ripple = core::ptr::null_mut();
            assert_eq!(cxrs_ripple_new(px.as_ptr(), 64, 4, 4, 4, &words, 5, 0, &mut ripple), 1);
            cxrs_ripple_pose(ripple, 1, 0.5);
            cxrs_ripple_wave(ripple);
            let out = cxrs_ripple_warp(ripple, &mut len, &mut mip);
            assert_eq!((core::slice::from_raw_parts(out, len as usize), mip), (&[9u8; 64][..], 0));
            let mut view = core::mem::MaybeUninit::uninit();
            cxrs_ripple_view(ripple, view.as_mut_ptr());
            let view = view.assume_init();
            assert_eq!((view.sub, view.phase, view.out), (1, 0.5, out));
            cxrs_ripple_free(ripple);
            assert_eq!(cxrs_ripple_new(px.as_ptr(), 64, 3, 4, 4, &words, 5, 0, &mut ripple), 1);
            assert!(ripple.is_null());
            cxrs_ripple_free(ripple);
        }
    }
}
