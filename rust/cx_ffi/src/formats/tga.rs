use cx_core::formats::tga::{self, TgaInfo};

use crate::{bytes_from_raw, bytes_from_raw_mut};

/// Parse TGA header and validate RLE/colour-map streams into `*out`.
/// Returns `TgaVerdict` (`0` = Pixels, `1` = Rejects, `2` = Unchecked).
///
/// # Safety
/// `out` must be non-null and writable; when `raw_len > 0`, `raw` must be valid for `raw_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tga_parse(raw: *const u8, raw_len: usize, out: *mut TgaInfo) -> u8 {
    if out.is_null() {
        return tga::TgaVerdict::Unchecked as u8;
    }
    let bytes = unsafe { bytes_from_raw(raw, raw_len) };
    let info = tga::parse_tga(bytes);
    let v = info.verdict;
    unsafe { out.write(info) };
    v
}

/// Out-of-place TGA decode from `raw` into caller-owned `dst` (must NOT alias `raw`).
/// Returns `1` on success, `0` on invalid bounds/verdict.
///
/// # Safety
/// `info` must be non-null; `raw` and `dst` must not overlap and must be valid for their lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tga_decode(
    raw: *const u8,
    raw_len: usize,
    info: *const TgaInfo,
    dst: *mut u8,
    dst_len: usize,
) -> i32 {
    if info.is_null() {
        return 0;
    }
    let raw_slice = unsafe { bytes_from_raw(raw, raw_len) };
    let dst_slice = unsafe { bytes_from_raw_mut(dst, dst_len) };
    i32::from(tga::decode_tga(raw_slice, unsafe { &*info }, dst_slice))
}

/// In-place BGR<->RGB decode on an uncompressed, non-colour-mapped TGA's pixel slice.
/// Avoids Rust `noalias` UB when the caller decodes in place inside the resource buffer.
///
/// # Safety
/// `info` must be non-null; when `pixels_len > 0`, `pixels` must be valid for reads and writes of `pixels_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tga_decode_inplace(
    pixels: *mut u8,
    pixels_len: usize,
    info: *const TgaInfo,
) -> i32 {
    if info.is_null() {
        return 0;
    }
    let px_slice = unsafe { bytes_from_raw_mut(pixels, pixels_len) };
    i32::from(tga::decode_tga_in_place(px_slice, unsafe { &*info }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn ffi_tga_null_and_inplace_no_ub() {
        let mut info = TgaInfo::default();
        assert_eq!(unsafe { cxrs_tga_parse(ptr::null(), 0, &mut info) }, tga::TgaVerdict::Unchecked as u8);

        let mut buf = [0u8; tga::HEADER_LEN + 6];
        buf[2] = 2; // uncompressed RGB
        buf[12..14].copy_from_slice(&2u16.to_le_bytes());
        buf[14..16].copy_from_slice(&1u16.to_le_bytes());
        buf[16] = 24;
        buf[tga::HEADER_LEN..].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(unsafe { cxrs_tga_parse(buf.as_ptr(), buf.len(), &mut info) }, tga::TgaVerdict::Pixels as u8);
        let off = info.offset as usize;
        assert_eq!(
            unsafe { cxrs_tga_decode_inplace(buf[off..].as_mut_ptr(), 6, &info) },
            1
        );
        assert_eq!(&buf[off..], &[3, 2, 1, 6, 5, 4]);
    }
}
