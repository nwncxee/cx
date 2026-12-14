use cx_core::formats::dds::{self, CopyState, DdsInfo};

use crate::{bytes_from_raw, bytes_from_raw_mut};

/// Parse DDS header and measure mip chain into `*out`.
/// Returns `1` on success, `0` on refusal (with `out.err` and `out.engine_reads` populated).
///
/// # Safety
/// `out` must be non-null and writable; when `raw_len > 0`, `raw` must be valid for `raw_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dds_parse(raw: *const u8, raw_len: usize, out: *mut DdsInfo) -> i32 {
    if out.is_null() {
        return 0;
    }
    let bytes = unsafe { bytes_from_raw(raw, raw_len) };
    let info = dds::parse_dds(bytes);
    let ok = info.err == dds::DdsErr::Ok as u8;
    unsafe { out.write(info) };
    i32::from(ok)
}

/// Copy `info.present` stored mip levels from `raw` into caller-owned `dst`.
/// Returns `1` on success (populating `*state`), `0` if buffers/info are invalid.
///
/// # Safety
/// `info` and `state` must be non-null; `raw` and `dst` must not overlap and must be valid for their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dds_copy_present(
    raw: *const u8,
    raw_len: usize,
    info: *const DdsInfo,
    dst: *mut u8,
    dst_len: usize,
    state: *mut CopyState,
) -> i32 {
    if info.is_null() || state.is_null() {
        return 0;
    }
    let raw_slice = unsafe { bytes_from_raw(raw, raw_len) };
    let dst_slice = unsafe { bytes_from_raw_mut(dst, dst_len) };
    let info_ref = unsafe { &*info };
    match dds::copy_present(raw_slice, info_ref, dst_slice) {
        Some(st) => {
            unsafe { state.write(st) };
            1
        }
        None => 0,
    }
}

/// Pad missing mip levels (`state.copied_levels..info.levels`) in `dst` by repeating the last present level's first block.
/// Returns `1` on success, `0` on invalid bounds.
///
/// # Safety
/// `info` and `state` must be non-null; `dst` must be valid for `dst_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dds_pad_repeat(
    info: *const DdsInfo,
    state: *const CopyState,
    dst: *mut u8,
    dst_len: usize,
) -> i32 {
    if info.is_null() || state.is_null() {
        return 0;
    }
    let dst_slice = unsafe { bytes_from_raw_mut(dst, dst_len) };
    let ok = dds::pad_repeat(unsafe { &*info }, unsafe { &*state }, dst_slice);
    i32::from(ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn ffi_handles_null_empty_span() {
        let mut info = DdsInfo::default();
        let rc = unsafe { cxrs_dds_parse(ptr::null(), 0, &mut info) };
        assert_eq!(rc, 0);
        assert_eq!(info.err, dds::DdsErr::TooShortHeader as u8);
    }

    #[test]
    fn ffi_copy_and_pad_roundtrip() {
        let mut ms = [0u8; dds::MS_HEADER + 32];
        ms[0..4].copy_from_slice(&0x2053_4444u32.to_le_bytes());
        ms[12..16].copy_from_slice(&4u32.to_le_bytes());
        ms[16..20].copy_from_slice(&8u32.to_le_bytes());
        ms[84..88].copy_from_slice(&0x3554_5844u32.to_le_bytes());
        for i in 0..32 {
            ms[dds::MS_HEADER + i] = (i + 1) as u8;
        }
        let mut info = DdsInfo::default();
        assert_eq!(unsafe { cxrs_dds_parse(ms.as_ptr(), ms.len(), &mut info) }, 1);
        let mut dst = [0u8; 80];
        let mut st = CopyState::default();
        assert_eq!(
            unsafe {
                cxrs_dds_copy_present(ms.as_ptr(), ms.len(), &info, dst.as_mut_ptr(), dst.len(), &mut st)
            },
            1
        );
        assert_eq!(
            unsafe { cxrs_dds_pad_repeat(&info, &st, dst.as_mut_ptr(), dst.len()) },
            1
        );
        assert_eq!(&dst[32..48], &ms[dds::MS_HEADER..dds::MS_HEADER + 16]);
    }
}
