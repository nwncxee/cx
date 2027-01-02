//! C ABI for the snow in the area the player is in (`rust/cx_host/src/services/alloy/snow_area.rs`).
//!
//! **Thread:** every export is the game thread's.

use cx_core::alloy::pass::env::snow_area::{SnowAreaIn, SnowAreaNow};
use cx_host::services::alloy::snow_area::{snow_held, snow_load_table, snow_release, snow_set_line, snow_tick};

use super::sky_engine::line_in;
use crate::{bytes_from_raw, ranges_disjoint};

/// The size of record `which`: 0 what a frame asks with, 1 the answer.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_snow_area_abi_size(which: u32) -> usize {
    match which {
        0 => size_of::<SnowAreaIn>(),
        1 => size_of::<SnowAreaNow>(),
        _ => 0,
    }
}

/// The content's `cx_snow.2da`; no bytes where there is none. How many rows it gave.
///
/// # Safety
/// `ptr` must be valid for reads of `len` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_area_load(ptr: *const u8, len: usize) -> usize {
    snow_load_table(unsafe { bytes_from_raw(ptr, len) })
}

/// One of the server's `snow.*` lines (UTF-8 key and value), an empty value releasing the key. Returns 0 when it was
/// taken; otherwise the refusal's length in bytes, with as much of it as fits written to `err_buf`.
///
/// # Safety
/// `key_ptr`/`val_ptr` must be valid for reads of `key_len`/`val_len` bytes and `err_buf` (when not null) for
/// writes of `err_cap` bytes, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_area_line(
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    err_buf: *mut u8,
    err_cap: usize,
) -> usize {
    unsafe { line_in(key_ptr, key_len, val_ptr, val_len, err_buf, err_cap, snow_set_line) }
}

/// Release every `snow.*` line under the UTF-8 `prefix` (ASCII case ignored; empty releases all). Not UTF-8: nothing.
///
/// # Safety
/// `prefix_ptr` must be valid for reads of `prefix_len` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_area_release(prefix_ptr: *const u8, prefix_len: usize) {
    if let Ok(prefix) = core::str::from_utf8(unsafe { bytes_from_raw(prefix_ptr, prefix_len) }) {
        snow_release(prefix);
    }
}

/// How many `snow.*` lines are held.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_snow_area_held() -> usize {
    snow_held()
}

/// The snow this frame. 0 (nothing written) for a pointer it cannot use. Allocates nothing.
///
/// # Safety
/// `ask` must be valid for a read and `out` for a write of one record, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_area_tick(ask: *const SnowAreaIn, out: *mut SnowAreaNow) -> u8 {
    if ask.is_null() || !ask.is_aligned() || out.is_null() || !out.is_aligned() || !ranges_disjoint(ask, 1, out, 1) {
        return 0;
    }
    unsafe { out.write(snow_tick(&*ask)) };
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_asks_and_a_line_is_refused_with_its_reason() {
        let mut out = SnowAreaNow::default();
        let ask = SnowAreaIn { dt: 0.1, melt_sec: 150.0, snowing: 1, ..Default::default() };
        assert_eq!(unsafe { cxrs_snow_area_tick(&ask, &mut out) }, 1);
        assert!(out.lies == 1 && out.cover > 0.3 && out.cover < 1.0);
        assert_eq!(unsafe { cxrs_snow_area_tick(core::ptr::null(), &mut out) }, 0);
        assert_eq!(unsafe { cxrs_snow_area_tick(&ask, core::ptr::null_mut()) }, 0);

        let (key, val) = (b"snow.ground", br#"{"cover":7}"#);
        let mut err = [0u8; 64];
        let n = unsafe { cxrs_snow_area_line(key.as_ptr(), key.len(), val.as_ptr(), val.len(), err.as_mut_ptr(), err.len()) };
        assert_eq!(&err[..n], b"snow.ground: cover 7 is outside 0..1");
        assert_eq!((cxrs_snow_area_held(), cxrs_snow_area_abi_size(2)), (0, 0));
    }
}
