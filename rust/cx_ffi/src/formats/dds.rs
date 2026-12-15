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

/// Like `cxrs_dds_parse`, but only the header is resident. The stored length is metadata,
/// never a slice length. All formats use the same core parser as a full read.
///
/// # Safety
/// `out` must point to a writable DdsInfo. `header` must be readable for `header_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dds_parse_header(
    header: *const u8,
    header_len: usize,
    stored_len: usize,
    out: *mut DdsInfo,
) -> i32 {
    if out.is_null()
        || header.is_null()
        || header_len != dds::DX10_HEADER
        || stored_len < header_len
    {
        return 0;
    }
    let bytes = unsafe { bytes_from_raw(header, header_len) };
    let info = dds::parse_dds_with_len(bytes, stored_len);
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
    fn header_only_matches_full_resource() {
        let mut raw = vec![0u8; 8192];
        for ms in [false, true] {
            raw.fill(0);
            if ms {
                raw[..4].copy_from_slice(b"DDS ");
                raw[12..16].copy_from_slice(&64u32.to_le_bytes());
                raw[16..20].copy_from_slice(&64u32.to_le_bytes());
                raw[28..32].copy_from_slice(&7u32.to_le_bytes());
                raw[84..88].copy_from_slice(b"DXT5");
            } else {
                raw[..4].copy_from_slice(&64u32.to_le_bytes());
                raw[4..8].copy_from_slice(&64u32.to_le_bytes());
                raw[8..12].copy_from_slice(&3u32.to_le_bytes());
            }
            let hdr = &raw[..dds::DX10_HEADER];
            for n in [hdr.len(), 2068, 3200, 4224, 5600, raw.len()] {
                let mut out = DdsInfo::default();
                let result = unsafe { cxrs_dds_parse_header(hdr.as_ptr(), hdr.len(), n, &mut out) };
                let expected = dds::parse_dds(&raw[..n]);
                assert_eq!(result, i32::from(expected.err == 0));
                assert_eq!(out, expected);
            }
            let mut out = DdsInfo::default();
            for len in [0, hdr.len() - 1, hdr.len() + 1] {
                assert_eq!(
                    unsafe { cxrs_dds_parse_header(raw.as_ptr(), len, raw.len(), &mut out) },
                    0
                );
            }
            assert_eq!(
                unsafe { cxrs_dds_parse_header(hdr.as_ptr(), hdr.len(), 12, &mut out) },
                0
            );
        }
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
