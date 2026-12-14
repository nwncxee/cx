//! C ABI exports for `cx_core::policy_store` + `cx_host::policy`.

use alloc::boxed::Box;
use alloc::vec::Vec;

use cx_core::framework::policy_store::{
    PolicyLineSpan, PrefixMatcher, RefusalKind, parse_policy_route, prefix_matcher_build,
    refusal_kind_from_u8, refusal_kind_of, scan_policy_lines,
};
use cx_host::runtime::policy;

use crate::bytes_from_raw;

#[inline]
unsafe fn slice_or_empty<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { bytes_from_raw(ptr, len) }
    }
}

#[inline]
unsafe fn copy_out(src: &[u8], dst: *mut u8, cap: usize, out_len: *mut usize) {
    if !out_len.is_null() {
        unsafe { *out_len = src.len() };
    }
    if !dst.is_null() && cap > 0 && !src.is_empty() {
        let n = src.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, n) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_epoch() -> i32 {
    policy::epoch()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_session() -> i32 {
    policy::session()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_bump_epoch() -> i32 {
    policy::bump_epoch()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_bump_session() -> i32 {
    policy::bump_session()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_allow_knobs(pfx_ptr: *const u8, pfx_len: usize) {
    let pfx = unsafe { slice_or_empty(pfx_ptr, pfx_len) };
    policy::allow_knobs(pfx);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_forbid_knobs(pfx_ptr: *const u8, pfx_len: usize) {
    let pfx = unsafe { slice_or_empty(pfx_ptr, pfx_len) };
    policy::forbid_knobs(pfx);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_is_holdable(key_ptr: *const u8, key_len: usize) -> u8 {
    let key = unsafe { slice_or_empty(key_ptr, key_len) };
    u8::from(policy::is_holdable(key))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_set_prop(
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
) -> u8 {
    let key = unsafe { slice_or_empty(key_ptr, key_len) };
    let val = unsafe { slice_or_empty(val_ptr, val_len) };
    u8::from(policy::set_prop(key, val))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_release_prefix(pfx_ptr: *const u8, pfx_len: usize) {
    let pfx = unsafe { slice_or_empty(pfx_ptr, pfx_len) };
    policy::release_prefix(pfx);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_clear() {
    policy::clear();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_reset_props_and_epoch() {
    policy::reset_props_and_epoch();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_prop_count() -> usize {
    policy::prop_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_stamp_count() -> usize {
    policy::stamp_count()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_has_prefix(pfx_ptr: *const u8, pfx_len: usize) -> u8 {
    let pfx = unsafe { slice_or_empty(pfx_ptr, pfx_len) };
    u8::from(policy::has_prefix(pfx))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_try_get_prop(
    key_ptr: *const u8,
    key_len: usize,
    out_buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> u8 {
    let key = unsafe { slice_or_empty(key_ptr, key_len) };
    let Some(v) = policy::try_get_prop(key) else {
        if !out_len.is_null() {
            unsafe { *out_len = 0 };
        }
        return 0;
    };
    unsafe { copy_out(&v, out_buf, cap, out_len) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_prop_at(
    idx: usize,
    key_buf: *mut u8,
    key_cap: usize,
    out_key_len: *mut usize,
    val_buf: *mut u8,
    val_cap: usize,
    out_val_len: *mut usize,
) -> u8 {
    let Some((k, v)) = policy::prop_at(idx) else {
        return 0;
    };
    unsafe {
        copy_out(&k, key_buf, key_cap, out_key_len);
        copy_out(&v, val_buf, val_cap, out_val_len);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_stamp(key_ptr: *const u8, key_len: usize) -> i32 {
    let key = unsafe { slice_or_empty(key_ptr, key_len) };
    policy::stamp(key)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_get_bool(
    key_ptr: *const u8,
    key_len: usize,
    def: u8,
) -> u8 {
    let key = unsafe { slice_or_empty(key_ptr, key_len) };
    u8::from(policy::get_bool(key, def != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_parse_route(val_ptr: *const u8, val_len: usize) -> u8 {
    let val = unsafe { slice_or_empty(val_ptr, val_len) };
    parse_policy_route(val)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_scan_lines(
    payload_ptr: *const u8,
    payload_len: usize,
    out_spans: *mut PolicyLineSpan,
    cap: usize,
    out_total: *mut usize,
) -> u8 {
    let bytes = unsafe { slice_or_empty(payload_ptr, payload_len) };
    if bytes.len() > u32::MAX as usize {
        if !out_total.is_null() {
            unsafe { *out_total = 0 };
        }
        return 0;
    }
    match scan_policy_lines(bytes) {
        Ok(spans) => {
            if !out_total.is_null() {
                unsafe { *out_total = spans.len() };
            }
            if !out_spans.is_null() && cap > 0 && !spans.is_empty() {
                let n = spans.len().min(cap);
                unsafe { core::ptr::copy_nonoverlapping(spans.as_ptr(), out_spans, n) };
            }
            1
        }
        Err(total) => {
            if !out_total.is_null() {
                unsafe { *out_total = total };
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_refusal_last_seq() -> i32 {
    policy::last_refusal_seq()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_refusal_dropped() -> usize {
    policy::refusal_dropped()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_policy_refusal_count() -> usize {
    policy::refusal_count()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_refusal_kind_of(key_ptr: *const u8, key_len: usize) -> u8 {
    let key = unsafe { slice_or_empty(key_ptr, key_len) };
    refusal_kind_of(key) as u8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_refusal_add(
    kind: u8,
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    reason_ptr: *const u8,
    reason_len: usize,
    local_only: u8,
) -> u8 {
    let key = unsafe { slice_or_empty(key_ptr, key_len) };
    let val = unsafe { slice_or_empty(val_ptr, val_len) };
    let reason = unsafe { slice_or_empty(reason_ptr, reason_len) };
    let rk: RefusalKind = refusal_kind_from_u8(kind);
    u8::from(policy::refusal_add(rk, key, val, reason, local_only != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_refusal_forget(key_ptr: *const u8, key_len: usize) {
    let key = unsafe { slice_or_empty(key_ptr, key_len) };
    policy::refusal_forget(key);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_refusal_forget_prefix(pfx_ptr: *const u8, pfx_len: usize) {
    let pfx = unsafe { slice_or_empty(pfx_ptr, pfx_len) };
    policy::refusal_forget_prefix(pfx);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_policy_refusal_at(
    idx: usize,
    out_seq: *mut i32,
    out_kind: *mut u8,
    key_buf: *mut u8,
    key_cap: usize,
    out_klen: *mut usize,
    val_buf: *mut u8,
    val_cap: usize,
    out_vlen: *mut usize,
    reason_buf: *mut u8,
    reason_cap: usize,
    out_rlen: *mut usize,
) -> u8 {
    let all = policy::refusal_all();
    let Some(e) = all.get(idx) else {
        return 0;
    };
    if !out_seq.is_null() {
        unsafe { *out_seq = e.seq };
    }
    if !out_kind.is_null() {
        unsafe { *out_kind = e.kind as u8 };
    }
    unsafe {
        copy_out(&e.key, key_buf, key_cap, out_klen);
        copy_out(&e.value, val_buf, val_cap, out_vlen);
        copy_out(&e.reason, reason_buf, reason_cap, out_rlen);
    }
    1
}

/// Build a `PrefixMatcher` from packed UTF-8 key frames (`[u32 len][key bytes]` per slot index).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prefix_build(
    packed_ptr: *const u8,
    packed_len: usize,
) -> *mut PrefixMatcher {
    let raw = unsafe { slice_or_empty(packed_ptr, packed_len) };
    let mut entries: Vec<(&[u8], u32)> = Vec::new();
    let mut pos = 0usize;
    let mut slot = 0u32;
    while pos + 4 <= raw.len() {
        let len = u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) as usize;
        pos += 4;
        if pos + len > raw.len() {
            break;
        }
        entries.push((&raw[pos..pos + len], slot));
        pos += len;
        slot = slot.saturating_add(1);
    }
    Box::into_raw(Box::new(prefix_matcher_build(&entries)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prefix_free(h: *mut PrefixMatcher) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prefix_find(
    h: *const PrefixMatcher,
    id_ptr: *const u8,
    id_len: usize,
) -> i32 {
    if h.is_null() {
        return -1;
    }
    let id = unsafe { slice_or_empty(id_ptr, id_len) };
    match unsafe { &*h }.find(id) {
        Some(slot) => slot as i32,
        None => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_policy_and_prefix_are_null_safe_and_miri_clean() {
        unsafe {
            cxrs_policy_clear();
            cxrs_policy_allow_knobs(b"inv.".as_ptr(), 4);
            assert_eq!(cxrs_policy_is_holdable(b"inv.a".as_ptr(), 5), 1);
            assert_eq!(cxrs_policy_is_holdable(core::ptr::null(), 0), 0);
            cxrs_policy_forbid_knobs(b"inv.".as_ptr(), 4);

            assert_eq!(cxrs_policy_set_prop(b"a.b".as_ptr(), 3, b"true".as_ptr(), 4), 1);
            assert_eq!(cxrs_policy_get_bool(b"A.B".as_ptr(), 3, 0), 1);
            assert_eq!(cxrs_policy_prop_count(), 1);
            cxrs_policy_clear();
            assert_eq!(cxrs_policy_prop_count(), 0);

            assert_eq!(
                cxrs_policy_refusal_add(
                    6,
                    b"held.op".as_ptr(),
                    7,
                    b"bad".as_ptr(),
                    3,
                    b"not num".as_ptr(),
                    7,
                    0
                ),
                1
            );
            assert_eq!(cxrs_policy_refusal_count(), 1);
            let mut seq = 0;
            let mut kind = 0;
            let mut kbuf = [0u8; 32];
            let mut kl = 0;
            assert_eq!(
                cxrs_policy_refusal_at(
                    0,
                    &mut seq,
                    &mut kind,
                    kbuf.as_mut_ptr(),
                    32,
                    &mut kl,
                    core::ptr::null_mut(),
                    0,
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    0,
                    core::ptr::null_mut(),
                ),
                1
            );
            assert_eq!((kind, &kbuf[..kl]), (6, b"held.op".as_slice()));
            cxrs_policy_clear();

            assert_eq!(cxrs_prefix_find(core::ptr::null(), b"x".as_ptr(), 1), -1);
            let mut packed = Vec::new();
            packed.extend_from_slice(&4u32.to_le_bytes());
            packed.extend_from_slice(b"win*");
            packed.extend_from_slice(&6u32.to_le_bytes());
            packed.extend_from_slice(b"win.a*");
            let pm = cxrs_prefix_build(packed.as_ptr(), packed.len());
            assert_eq!(cxrs_prefix_find(pm, b"win.alpha".as_ptr(), 9), 1);
            assert_eq!(cxrs_prefix_find(pm, b"winbeta".as_ptr(), 7), 0);
            cxrs_prefix_free(pm);
        }
    }
}
