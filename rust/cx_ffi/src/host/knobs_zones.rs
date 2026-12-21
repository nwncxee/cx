//! Phase 12 Slice 1 FFI exports: lock-free live scalar knob store and `FrameZones` engine.

use cx_host::runtime::frame_zones::{self, FrameZonesSnapshot};
use cx_host::runtime::knobs;

#[inline]
unsafe fn slice_from_ptr<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    unsafe { crate::bytes_from_raw(ptr, len) }
}

// ---- Live Knob Store ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_knob_store_bind(
    key: *const u8,
    key_len: usize,
    kind: u8,
    live: u64,
    boot: u64,
) -> i32 {
    if key.is_null() || key_len == 0 {
        return -1;
    }
    let bytes = unsafe { slice_from_ptr(key, key_len) };
    knobs::bind_u8(bytes, kind, live, boot).map_or(-1, |s| s as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_knob_store_set_live(slot: i32, bits: u64) {
    if let Ok(s) = u16::try_from(slot) {
        let _ = knobs::set_live(s, bits);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_knob_store_set_boot(slot: i32, bits: u64) {
    if let Ok(s) = u16::try_from(slot) {
        let _ = knobs::set_boot(s, bits);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_knob_store_get_live(slot: i32, out_bits: *mut u64) -> u8 {
    if out_bits.is_null() {
        return 0;
    }
    let Ok(s) = u16::try_from(slot) else {
        return 0;
    };
    let Some(bits) = knobs::get_live_bits(s) else {
        return 0;
    };
    unsafe { *out_bits = bits };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_knob_store_get_boot(slot: i32, out_bits: *mut u64) -> u8 {
    if out_bits.is_null() {
        return 0;
    }
    let Ok(s) = u16::try_from(slot) else {
        return 0;
    };
    let Some(bits) = knobs::get_boot_bits(s) else {
        return 0;
    };
    unsafe { *out_bits = bits };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_knob_store_lookup(key: *const u8, key_len: usize) -> i32 {
    if key.is_null() || key_len == 0 {
        return -1;
    }
    let bytes = unsafe { slice_from_ptr(key, key_len) };
    knobs::lookup_slot(bytes).map_or(-1, |s| s as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_knob_store_count() -> u32 {
    knobs::count() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_knob_store_capacity() -> u32 {
    knobs::capacity() as u32
}

// ---- FrameZones ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_now() -> i64 {
    frame_zones::now()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_freq() -> i64 {
    frame_zones::freq()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_use_row(row: i32) {
    frame_zones::use_row(row);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_current_row() -> i32 {
    frame_zones::current_row() as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_ticks(zone: i32) -> i64 {
    usize::try_from(zone).map_or(0, frame_zones::ticks)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_top_level_ticks() -> i64 {
    frame_zones::top_level_ticks()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_add(zone: i32, t0: i64, minus: i64) {
    if let Ok(z) = usize::try_from(zone) {
        frame_zones::add(z, t0, minus);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_add_sampled(zone: i32, t0: i64, every: i32) {
    if let Ok(z) = usize::try_from(zone) {
        frame_zones::add_sampled(z, t0, every);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_count(ev: i32, n: i32) {
    if let Ok(e) = usize::try_from(ev) {
        frame_zones::count(e, n);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_mark_enroll_frame() {
    frame_zones::mark_enroll_frame();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_discard() {
    frame_zones::discard();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_end_frame(dt: i64, freq_hz: i64) -> u8 {
    u8::from(frame_zones::end_frame(dt, freq_hz))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_reset_period(freq_hz: i64) {
    frame_zones::reset_period(freq_hz);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_reset_all() {
    frame_zones::reset_all();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_set_frame(row: i32, zone: i32, val: i64) {
    if let (Ok(r), Ok(z)) = (usize::try_from(row), usize::try_from(zone)) {
        frame_zones::set_frame_zone(r, z, val);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_get_frame(row: i32, zone: i32) -> i64 {
    match (usize::try_from(row), usize::try_from(zone)) {
        (Ok(r), Ok(z)) => frame_zones::get_frame_zone(r, z),
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_set_hitch_ms(ms: f32) {
    frame_zones::set_hitch_ms(ms);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_fz_get_hitch_ms() -> f32 {
    frame_zones::get_hitch_ms()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fz_snapshot(out: *mut FrameZonesSnapshot) -> u8 {
    if out.is_null() {
        return 0;
    }
    unsafe { *out = frame_zones::snapshot() };
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::MaybeUninit;
    use core::ptr;
    use cx_core::framework::knob_store::{encode_bool, encode_f32};

    #[test]
    fn knob_and_frame_zones_ffi_null_safe_and_miri_clean() {
        // Null/invalid pointer checks
        assert_eq!(unsafe { cxrs_knob_store_bind(ptr::null(), 5, 0, 0, 0) }, -1);
        assert_eq!(unsafe { cxrs_knob_store_bind(b"a".as_ptr(), 1, 99, 0, 0) }, -1);
        assert_eq!(unsafe { cxrs_knob_store_get_live(0, ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_knob_store_get_boot(-1, ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_knob_store_lookup(ptr::null(), 0) }, -1);
        assert_eq!(unsafe { cxrs_fz_snapshot(ptr::null_mut()) }, 0);

        // Live knob bind/set/get/lookup roundtrip
        let key = b"ffi.test.steplog";
        let slot = unsafe {
            cxrs_knob_store_bind(key.as_ptr(), key.len(), 0, encode_bool(true), encode_bool(false))
        };
        assert!(slot >= 0);
        assert_eq!(unsafe { cxrs_knob_store_lookup(key.as_ptr(), key.len()) }, slot);

        let mut bits = 0u64;
        assert_eq!(unsafe { cxrs_knob_store_get_live(slot, &mut bits) }, 1);
        assert_eq!(bits, 1);
        cxrs_knob_store_set_live(slot, encode_bool(false));
        assert_eq!(unsafe { cxrs_knob_store_get_live(slot, &mut bits) }, 1);
        assert_eq!(bits, 0);

        let fkey = b"ffi.test.fov";
        let fslot = unsafe {
            cxrs_knob_store_bind(fkey.as_ptr(), fkey.len(), 2, encode_f32(60.0), encode_f32(55.0))
        };
        assert!(fslot >= 0);
        assert_eq!(unsafe { cxrs_knob_store_get_boot(fslot, &mut bits) }, 1);
        assert_eq!(bits, 55.0f32.to_bits() as u64);
        assert_eq!(cxrs_knob_store_capacity(), 4096);
        assert!(cxrs_knob_store_count() >= 2);

        // FrameZones FFI roundtrip
        cxrs_fz_reset_all();
        cxrs_fz_use_row(-1);
        assert_eq!(cxrs_fz_current_row(), 0);
        let freq = cxrs_fz_freq();
        assert!(freq > 0);
        cxrs_fz_set_frame(0, 3, 250);
        cxrs_fz_set_frame(-5, 999, 10);
        assert_eq!(cxrs_fz_get_frame(0, 3), 250);
        assert_eq!(cxrs_fz_get_frame(-1, 0), 0);
        assert_eq!(cxrs_fz_top_level_ticks(), 250);

        cxrs_fz_count(6, 2);
        cxrs_fz_mark_enroll_frame();
        assert_eq!(cxrs_fz_end_frame(freq / 50, freq), 1);

        let mut snap = MaybeUninit::<FrameZonesSnapshot>::uninit();
        assert_eq!(unsafe { cxrs_fz_snapshot(snap.as_mut_ptr()) }, 1);
        let snap = unsafe { snap.assume_init() };
        assert_eq!(snap.frames, 1);
        assert_eq!(snap.hitch_n, 1);
        assert_eq!(snap.sum[3], 250);
        assert_eq!(snap.hitch[3], 250);
        assert_eq!(snap.ev_sum[6], 3);
        assert_eq!(snap.enroll_n, 1);

        cxrs_fz_reset_all();
    }
}
