//! C ABI exports for live pure-Rust `RustService` implementations (`DayNight`, `AreaSettings`) and pure step/GFF cores.

use alloc::vec::Vec;

use cx_core::area_settings::{GroupDial, HoldPair, expand_holds, read_git_vars};
use cx_core::day_night::{
    DayNightMemory, DayNightReading, DayNightStep, LightFrame, LightSet, Vec3, advance, mix,
    phase_from_u8, progress, steady, turn, vanilla,
};
use cx_host::frame::FrameHost;
use cx_host::hooks::HookManager;
use cx_host::log::{LogSink, global_always, global_info};
use cx_host::service::init_single_service;
use cx_host::services::area_settings::{AreaEnterCb, AreaSettingsRustService};
use cx_host::services::day_night::DayNightRustService;

use crate::bytes_from_raw;

struct GlobalLogSink;

impl LogSink for GlobalLogSink {
    fn info(&self, msg: &str) {
        global_info(msg);
    }

    fn always(&self, msg: &str) {
        global_always(msg);
    }
}

#[inline]
unsafe fn slice_or_empty<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { bytes_from_raw(ptr, len) }
    }
}

#[inline]
unsafe fn copy_out(src: &[u8], dst: *mut u8, cap: usize, out_len: *mut usize) -> usize {
    if !out_len.is_null() {
        unsafe { *out_len = src.len() };
    }
    if !dst.is_null() && cap > 0 && !src.is_empty() {
        let n = src.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, n) };
    }
    src.len()
}

fn push_len_bytes(dst: &mut Vec<u8>, bytes: &[u8]) {
    dst.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    dst.extend_from_slice(bytes);
}

fn read_len_bytes<'a>(raw: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    if *pos + 4 > raw.len() {
        return None;
    }
    let len = u32::from_le_bytes([raw[*pos], raw[*pos + 1], raw[*pos + 2], raw[*pos + 3]]) as usize;
    *pos += 4;
    if *pos + len > raw.len() {
        return None;
    }
    let s = &raw[*pos..*pos + len];
    *pos += len;
    Some(s)
}

// ---- DayNight ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    if hooks.is_null() || frames.is_null() {
        return 0;
    }
    let mut svc = DayNightRustService;
    let log = GlobalLogSink;
    u8::from(init_single_service(&mut svc, unsafe { &mut *hooks }, unsafe { &mut *frames }, &log).is_ok())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_steady(
    live: *const LightSet,
    is_night: u8,
    opacity: u8,
    out: *mut LightFrame,
) {
    if live.is_null() || out.is_null() {
        return;
    }
    let res = steady(unsafe { *live }, is_night != 0, opacity);
    unsafe { core::ptr::write_unaligned(out, res) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_mix(
    from: *const LightFrame,
    to: *const LightFrame,
    t: f32,
    out: *mut LightFrame,
) {
    if from.is_null() || to.is_null() || out.is_null() {
        return;
    }
    let res = mix(unsafe { *from }, unsafe { *to }, t);
    unsafe { core::ptr::write_unaligned(out, res) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_vanilla(
    from: *const LightSet,
    to: *const LightSet,
    t: f32,
    phase: u8,
    opacity: u8,
    out: *mut LightFrame,
) {
    if from.is_null() || to.is_null() || out.is_null() {
        return;
    }
    let res = vanilla(unsafe { *from }, unsafe { *to }, t, phase_from_u8(phase), opacity);
    unsafe { core::ptr::write_unaligned(out, res) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_turn(
    from: *const Vec3,
    to: *const Vec3,
    t: f32,
    out: *mut Vec3,
) {
    if from.is_null() || to.is_null() || out.is_null() {
        return;
    }
    let res = turn(unsafe { *from }, unsafe { *to }, t);
    unsafe { core::ptr::write_unaligned(out, res) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_daynight_progress(t: f32, t0: f32) -> f32 {
    progress(t, t0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_advance(
    reading: *const DayNightReading,
    mem: *mut DayNightMemory,
    dt: f32,
    out_step: *mut DayNightStep,
) {
    if reading.is_null() || mem.is_null() || out_step.is_null() {
        return;
    }
    let mut m = unsafe { core::ptr::read_unaligned(mem) };
    let r = unsafe { core::ptr::read_unaligned(reading) };
    let step = advance(&r, &mut m, dt);
    unsafe {
        core::ptr::write_unaligned(mem, m);
        core::ptr::write_unaligned(out_step, step);
    }
}

// ---- AreaSettings ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    enter_cb: usize,
) -> u8 {
    if hooks.is_null() || frames.is_null() {
        return 0;
    }
    let cb = if enter_cb == 0 {
        None
    } else {
        let fp = core::ptr::with_exposed_provenance::<()>(enter_cb);
        Some(unsafe { core::mem::transmute::<*const (), AreaEnterCb>(fp) })
    };
    cx_host::services::area_settings::set_enter_callback(cb);
    let mut svc = AreaSettingsRustService;
    let log = GlobalLogSink;
    u8::from(init_single_service(&mut svc, unsafe { &mut *hooks }, unsafe { &mut *frames }, &log).is_ok())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_read_git(
    raw_ptr: *const u8,
    raw_len: usize,
    out_packed: *mut u8,
    cap: usize,
    out_err: *mut u8,
    err_cap: usize,
    out_err_len: *mut usize,
) -> isize {
    let raw = unsafe { slice_or_empty(raw_ptr, raw_len) };
    match read_git_vars(raw) {
        Ok(pairs) => {
            let mut packed = Vec::new();
            for p in pairs {
                push_len_bytes(&mut packed, &p.key);
                push_len_bytes(&mut packed, &p.value);
            }
            unsafe { copy_out(&packed, out_packed, cap, core::ptr::null_mut()) as isize }
        }
        Err(why) => {
            unsafe { copy_out(why.as_bytes(), out_err, err_cap, out_err_len) };
            -1
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_expand_holds(
    named_packed_ptr: *const u8,
    named_packed_len: usize,
    dials_packed_ptr: *const u8,
    dials_packed_len: usize,
    out_packed: *mut u8,
    cap: usize,
) -> usize {
    let named_raw = unsafe { slice_or_empty(named_packed_ptr, named_packed_len) };
    let dials_raw = unsafe { slice_or_empty(dials_packed_ptr, dials_packed_len) };
    let mut named = Vec::new();
    let mut pos = 0usize;
    while let Some(k) = read_len_bytes(named_raw, &mut pos) {
        let Some(v) = read_len_bytes(named_raw, &mut pos) else { break };
        named.push(HoldPair { key: k.to_vec(), value: v.to_vec() });
    }
    let mut dials = Vec::new();
    let mut dp = 0usize;
    while let Some(k) = read_len_bytes(dials_raw, &mut dp) {
        let Some(def) = read_len_bytes(dials_raw, &mut dp) else { break };
        if dp + 3 > dials_raw.len() {
            break;
        }
        let persisted = dials_raw[dp] != 0;
        let on_ladder = dials_raw[dp + 1] != 0;
        let is_master = dials_raw[dp + 2] != 0;
        dp += 3;
        dials.push(GroupDial {
            key: k.to_vec(),
            default_value: def.to_vec(),
            persisted,
            on_ladder,
            is_master,
        });
    }
    let out = expand_holds(&named, &dials);
    let mut packed = Vec::new();
    for p in out {
        push_len_bytes(&mut packed, &p.key);
        push_len_bytes(&mut packed, &p.value);
    }
    unsafe { copy_out(&packed, out_packed, cap, core::ptr::null_mut()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_replace_held(
    new_keys_ptr: *const u8,
    new_keys_len: usize,
    out_stale_ptr: *mut u8,
    cap: usize,
) -> usize {
    let raw = unsafe { slice_or_empty(new_keys_ptr, new_keys_len) };
    let mut keys = Vec::new();
    let mut pos = 0usize;
    while let Some(k) = read_len_bytes(raw, &mut pos) {
        keys.push(k.to_vec());
    }
    let stale = cx_host::services::area_settings::diff_held_keys(&keys);
    let mut packed = Vec::new();
    for s in stale {
        push_len_bytes(&mut packed, &s);
    }
    unsafe { copy_out(&packed, out_stale_ptr, cap, core::ptr::null_mut()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_record_held(
    held_keys_ptr: *const u8,
    held_keys_len: usize,
) {
    let raw = unsafe { slice_or_empty(held_keys_ptr, held_keys_len) };
    let mut keys = Vec::new();
    let mut pos = 0usize;
    while let Some(k) = read_len_bytes(raw, &mut pos) {
        keys.push(k.to_vec());
    }
    cx_host::services::area_settings::record_actually_held(keys);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services_ffi_daynight_and_areasettings_are_null_safe_and_miri_clean() {
        unsafe {
            assert_eq!(cxrs_daynight_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            assert_eq!(cxrs_areasettings_init(core::ptr::null_mut(), core::ptr::null_mut(), 0), 0);

            let ls = LightSet {
                ambient: Vec3 { x: 0.5, y: 0.6, z: 0.7 },
                diffuse: Vec3 { x: 0.8, y: 0.9, z: 1.0 },
                fog: Vec3 { x: 0.1, y: 0.2, z: 0.3 },
                fog_amount: 60.0,
            };
            let mut lf = LightFrame::default();
            cxrs_daynight_steady(&ls, 0, 80, &mut lf);
            assert!((lf.shadow_alpha - 0.8).abs() < 1e-6);
            assert!((lf.projection_alpha - 0.05).abs() < 1e-6);

            let v1 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
            let v2 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
            let mut vo = Vec3::default();
            cxrs_daynight_turn(&v1, &v2, 0.5, &mut vo);
            assert!((vo.x - 0.70710678).abs() < 1e-5);

            let mut ebuf = [0u8; 64];
            let mut elen = 0usize;
            assert_eq!(cxrs_areasettings_read_git(b"bad".as_ptr(), 3, core::ptr::null_mut(), 0, ebuf.as_mut_ptr(), 64, &mut elen), -1);
            assert!(elen > 0);

            let mut k1 = Vec::new();
            push_len_bytes(&mut k1, b"vfog.haze");
            push_len_bytes(&mut k1, b"vfog.top");
            cxrs_areasettings_record_held(k1.as_ptr(), k1.len());

            let mut k2 = Vec::new();
            push_len_bytes(&mut k2, b"vfog.haze");
            let mut stale = [0u8; 64];
            let stale_len = cxrs_areasettings_replace_held(k2.as_ptr(), k2.len(), stale.as_mut_ptr(), stale.len());
            let mut spos = 0usize;
            assert_eq!(read_len_bytes(&stale[..stale_len], &mut spos), Some(b"vfog.top".as_slice()));
            assert_eq!(read_len_bytes(&stale[..stale_len], &mut spos), None);

            // Re-calling replace_held (buffer resize retry) sees the same diff.
            let stale_len_2 = cxrs_areasettings_replace_held(k2.as_ptr(), k2.len(), core::ptr::null_mut(), 0);
            assert_eq!(stale_len_2, stale_len);

            let mut named_p = Vec::new();
            push_len_bytes(&mut named_p, b"vfog.haze");
            push_len_bytes(&mut named_p, b"0.25");
            let mut dials_p = Vec::new();
            push_len_bytes(&mut dials_p, b"vfog.haze");
            push_len_bytes(&mut dials_p, b"0.1");
            dials_p.extend_from_slice(&[1, 0, 0]);
            push_len_bytes(&mut dials_p, b"vfog.enabled");
            push_len_bytes(&mut dials_p, b"0");
            dials_p.extend_from_slice(&[1, 0, 1]);
            push_len_bytes(&mut dials_p, b"vfog.quality");
            push_len_bytes(&mut dials_p, b"medium");
            dials_p.extend_from_slice(&[1, 1, 0]);
            let mut exp_buf = [0u8; 256];
            let exp_len = cxrs_areasettings_expand_holds(
                named_p.as_ptr(),
                named_p.len(),
                dials_p.as_ptr(),
                dials_p.len(),
                exp_buf.as_mut_ptr(),
                exp_buf.len(),
            );
            let mut epos = 0usize;
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), Some(b"vfog.haze".as_slice()));
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), Some(b"0.25".as_slice()));
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), Some(b"vfog.enabled".as_slice()));
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), Some(b"1".as_slice()));
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), None);
        }
    }
}
